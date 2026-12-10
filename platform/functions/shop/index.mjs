// Community store: seller uploads, automatic checks, downloads and admin
// review. Every route is POST with a Neon Auth JWT; reads that RLS can serve
// (listings, own submissions, the review queue) go through the Data API.
import { attachDatabasePool } from '@neon/functions';
import { GetObjectCommand, PutObjectCommand, S3Client } from '@aws-sdk/client-s3';
import { getSignedUrl } from '@aws-sdk/s3-request-presigner';
import { createRemoteJWKSet, jwtVerify } from 'jose';
import pg from 'pg';
import {
  AI_PROMPT, KINDS, MAX_PACKAGE_BYTES, Rejected, aiFlags, cleanCredits, cleanDeclarations, duplicateFlags,
  findDuplicates, fingerprint, parseAiReply, readPackage, riskOf, sellerFlags, sha256,
} from './checks.mjs';

const pool = new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 4 });
attachDatabasePool(pool);

const BUCKET = process.env.SHOP_BUCKET || 'shop-packages';
const s3 = new S3Client({ forcePathStyle: true });
const authBase = process.env.NEON_AUTH_BASE_URL || process.env.AUTH_BASE_URL || '';
const jwksUrl = process.env.NEON_AUTH_JWKS_URL || (authBase && `${authBase}/.well-known/jwks.json`);
const jwks = jwksUrl ? createRemoteJWKSet(new URL(jwksUrl)) : null;
const issuer = authBase ? new URL(authBase).origin : undefined;
const AI_MODEL = process.env.SHOP_AI_MODEL || 'gpt-5-mini';

class HttpError extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

async function caller(request) {
  const auth = request.headers.get('authorization') ?? '';
  if (!auth.toLowerCase().startsWith('bearer ') || !jwks) throw new HttpError(401, 'Sign in to use the store.');
  let sub;
  try {
    ({ payload: { sub } } = await jwtVerify(auth.slice(7), jwks, { issuer }));
  } catch (err) {
    throw new HttpError(401, err.code === 'ERR_JWT_EXPIRED' ? 'Session expired.' : 'Invalid session.');
  }
  if (!sub) throw new HttpError(401, 'Invalid session.');
  const { rows } = await pool.query('select public.seller_profile($1) as p', [sub]);
  const profile = rows[0]?.p;
  if (!profile) throw new HttpError(401, 'Account not found.');
  if (profile.banned) throw new HttpError(403, 'This account is banned.');
  return { id: sub, ...profile };
}

const requireAdmin = (who) => {
  if (!who.admin) throw new HttpError(403, 'Admins only.');
};

async function submission(id) {
  if (!/^[0-9a-f-]{36}$/i.test(String(id ?? ''))) throw new HttpError(400, 'Missing submission id.');
  const { rows } = await pool.query('select * from shop_submissions where id = $1', [id]);
  if (!rows[0]) throw new HttpError(404, 'Submission not found.');
  return rows[0];
}

async function event(id, actor, action, note = '') {
  await pool.query('insert into shop_events (submission_id, actor_id, action, note) values ($1, $2, $3, $4)', [id, actor, action, note]);
}

const signGet = (key, seconds = 900) => getSignedUrl(s3, new GetObjectCommand({ Bucket: BUCKET, Key: key }), { expiresIn: seconds });

async function readObject(key) {
  const out = await s3.send(new GetObjectCommand({ Bucket: BUCKET, Key: key }));
  return new Uint8Array(await out.Body.transformToByteArray());
}

// --- Seller routes ------------------------------------------------------------

async function start(who, body) {
  if (!who.email_verified) throw new HttpError(403, 'Verify your email before submitting to the store.');
  const kind = String(body.kind ?? '');
  const itemId = String(body.item_id ?? '').trim();
  const title = String(body.title ?? '').trim();
  const bytes = Number(body.package?.bytes);
  const hash = String(body.package?.sha256 ?? '').toLowerCase();
  if (!KINDS.has(kind)) throw new HttpError(400, 'Only scenarios and rule sets can be submitted.');
  if (!itemId || !title) throw new HttpError(400, 'A title is required.');
  if (!(bytes > 0 && bytes <= MAX_PACKAGE_BYTES)) throw new HttpError(400, 'Packages must be under 100 MB.');
  if (!/^[0-9a-f]{64}$/.test(hash)) throw new HttpError(400, 'Missing package checksum.');
  const declarations = cleanDeclarations(body.declarations);
  const credits = cleanCredits(body.credits);
  const { rows } = await pool.query(
    `insert into shop_submissions (owner_id, owner_name, kind, item_id, title, summary, credits, declarations,
       version, package_sha256, package_bytes)
     values ($1, $2, $3, $4, $5, $6, $7, $8,
       coalesce((select max(version) from shop_submissions where owner_id = $1 and kind = $3 and item_id = $4 and status <> 'draft'), 0) + 1,
       $9, $10)
     returning id, version`,
    [who.id, who.name ?? '', kind, itemId, title.slice(0, 200), String(body.summary ?? '').slice(0, 4000), credits, declarations, hash, bytes],
  );
  const { id, version } = rows[0];
  const key = `submissions/${who.id}/${id}/package.zip`;
  await pool.query('update shop_submissions set package_key = $2 where id = $1', [id, key]);
  const upload_url = await getSignedUrl(
    s3,
    new PutObjectCommand({ Bucket: BUCKET, Key: key, ContentType: 'application/zip' }),
    { expiresIn: 1800 },
  );
  return { id, version, upload_url };
}

// The Neon AI Gateway when the plan includes it; otherwise any
// OpenAI-compatible endpoint set as SHOP_AI_BASE_URL / SHOP_AI_KEY secrets.
function aiEndpoint() {
  if (process.env.SHOP_AI_KEY) {
    return { base: process.env.SHOP_AI_BASE_URL || 'https://api.openai.com', token: process.env.SHOP_AI_KEY };
  }
  return { base: process.env.NEON_AI_GATEWAY_BASE_URL, token: process.env.NEON_AI_GATEWAY_TOKEN };
}

async function reviewAi(row, fp, declarations) {
  const { base, token } = aiEndpoint();
  if (!base || !token) return { error: 'No AI reviewer is configured.' };
  const user = [
    `Kind: ${row.kind}`,
    `Title: ${row.title}`,
    `Summary: ${row.summary}`,
    `Credits: ${JSON.stringify(row.credits)}`,
    `Seller declarations: ${JSON.stringify(declarations)}`,
    `Files: ${fp.files.length} (${fp.images.length} images)`,
    'Content excerpt:',
    fp.preview.slice(0, 12000),
  ].join('\n');
  try {
    const res = await fetch(`${base.replace(/\/$/, '')}/v1/chat/completions`, {
      method: 'POST',
      headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' },
      body: JSON.stringify({
        model: AI_MODEL,
        messages: [{ role: 'system', content: AI_PROMPT }, { role: 'user', content: user }],
        response_format: { type: 'json_object' },
      }),
      signal: AbortSignal.timeout(90_000),
    });
    if (!res.ok) return { error: `AI Gateway ${res.status}: ${(await res.text()).slice(0, 200)}` };
    const data = await res.json();
    return { model: AI_MODEL, ...parseAiReply(data.choices?.[0]?.message?.content) };
  } catch (err) {
    return { error: String(err.message ?? err).slice(0, 200) };
  }
}

async function runChecks(row) {
  const bytes = await readObject(row.package_key).catch(() => {
    throw new Rejected('The package upload did not arrive. Try submitting again.');
  });
  if (bytes.byteLength !== Number(row.package_bytes) || sha256(bytes) !== row.package_sha256) {
    throw new Rejected('The uploaded package does not match its checksum. Try submitting again.');
  }
  const pkg = readPackage(bytes, row);
  const fp = fingerprint(pkg);

  let coverKey = '';
  if (pkg.cover) {
    coverKey = `submissions/${row.owner_id}/${row.id}/cover.${pkg.cover.ext}`;
    await s3.send(new PutObjectCommand({ Bucket: BUCKET, Key: coverKey, Body: pkg.cover.data }));
  }

  const { rows: catalog } = await pool.query('select item_key as key, title, fingerprint from catalog_fingerprints');
  const { rows: peers } = await pool.query(
    `select s.id as key, s.title, c.fingerprint from shop_submissions s join shop_checks c on c.submission_id = s.id
     where s.owner_id <> $1 and s.status not in ('draft', 'withdrawn') order by s.created_at desc limit 2000`,
    [row.owner_id],
  );
  const { rows: samePackage } = await pool.query(
    `select id, title from shop_submissions where package_sha256 = $1 and owner_id <> $2 and status <> 'draft' limit 5`,
    [row.package_sha256, row.owner_id],
  );
  const duplicates = findDuplicates(fp, [
    ...catalog.map((c) => ({ ...c, source: 'catalog' })),
    ...peers.map((p) => ({ ...p, source: 'submission' })),
  ]);

  const seller = await pool.query('select public.seller_profile($1) as p', [row.owner_id]).then((r) => r.rows[0].p);
  const sellerCheck = sellerFlags(seller);
  const ai = await reviewAi(row, fp, row.declarations);
  const flags = [
    ...samePackage.map((p) => ({ level: 'high', code: 'same_package', message: `Byte-for-byte the same package as "${p.title}" from another seller.` })),
    ...duplicateFlags(duplicates),
    ...aiFlags(ai, row.declarations),
    ...sellerCheck.flags,
  ];
  if (row.declarations.ai_use !== 'none') {
    flags.push({ level: 'info', code: 'declared_ai', message: `Seller declared AI use (${row.declarations.ai_use}): ${row.declarations.ai_details}` });
  }
  if (fp.words < 150) flags.push({ level: 'medium', code: 'thin_content', message: `Only ${fp.words} words of prose.` });

  await pool.query(
    `insert into shop_checks (submission_id, flags, duplicates, ai, seller, fingerprint, ran_at)
     values ($1, $2, $3, $4, $5, $6, now())
     on conflict (submission_id) do update set flags = excluded.flags, duplicates = excluded.duplicates,
       ai = excluded.ai, seller = excluded.seller, fingerprint = excluded.fingerprint, ran_at = now()`,
    [row.id, JSON.stringify(flags), JSON.stringify(duplicates), ai, { ...seller, days: sellerCheck.days }, fp],
  );
  return {
    risk: riskOf(flags),
    coverKey,
    files: fp.files.map(({ path, bytes: size }) => ({ path, bytes: size })),
  };
}

async function finish(who, body) {
  const row = await submission(body.id);
  if (row.owner_id !== who.id) throw new HttpError(403, 'Not your submission.');
  if (row.status !== 'draft') throw new HttpError(409, 'This submission was already sent.');
  let result;
  try {
    result = await runChecks(row);
  } catch (err) {
    if (err instanceof Rejected) throw new HttpError(422, err.message);
    throw err;
  }
  await pool.query(
    `update shop_submissions set status = 'withdrawn'
     where owner_id = $1 and kind = $2 and item_id = $3 and id <> $4 and status in ('draft', 'pending', 'changes_requested')`,
    [row.owner_id, row.kind, row.item_id, row.id],
  );
  await pool.query(
    `update shop_submissions set status = 'pending', risk = $2, cover_key = $3, files = $4, submitted_at = now(), review_note = ''
     where id = $1`,
    [row.id, result.risk, result.coverKey, JSON.stringify(result.files)],
  );
  await event(row.id, who.id, 'submitted', `v${row.version}`);
  return { id: row.id, status: 'pending' };
}

async function withdraw(who, body) {
  const row = await submission(body.id);
  if (row.owner_id !== who.id) throw new HttpError(403, 'Not your submission.');
  if (!['draft', 'pending', 'changes_requested', 'approved'].includes(row.status)) {
    throw new HttpError(409, `A ${row.status.replace('_', ' ')} submission can't be withdrawn.`);
  }
  await pool.query(`update shop_submissions set status = 'withdrawn' where id = $1`, [row.id]);
  await event(row.id, who.id, 'withdrawn');
  return { id: row.id, status: 'withdrawn' };
}

async function download(who, body) {
  const row = await submission(body.id);
  if (row.status !== 'approved' && row.owner_id !== who.id && !who.admin) throw new HttpError(404, 'Not available.');
  return {
    id: row.id, kind: row.kind, item_id: row.item_id, title: row.title, version: row.version,
    sha256: row.package_sha256, bytes: Number(row.package_bytes), url: await signGet(row.package_key),
  };
}

async function covers(who, body) {
  const ids = (Array.isArray(body.ids) ? body.ids : []).slice(0, 100).map(String);
  const { rows } = await pool.query(
    `select id, cover_key from shop_submissions where id = any($1::uuid[]) and cover_key <> ''
       and (status = 'approved' or owner_id = $2 or $3)`,
    [ids, who.id, Boolean(who.admin)],
  );
  const out = {};
  for (const r of rows) out[r.id] = await signGet(r.cover_key, 3600);
  return { covers: out };
}

// --- Admin routes -------------------------------------------------------------

const TRANSITIONS = {
  approve: { from: ['pending', 'changes_requested', 'rejected', 'removed'], to: 'approved', note: false },
  request_changes: { from: ['pending'], to: 'changes_requested', note: true },
  reject: { from: ['pending', 'changes_requested'], to: 'rejected', note: true },
  remove: { from: ['approved'], to: 'removed', note: true },
};

async function review(who, body) {
  requireAdmin(who);
  const action = TRANSITIONS[body.action];
  if (!action) throw new HttpError(400, 'Unknown review action.');
  const note = String(body.note ?? '').trim().slice(0, 4000);
  if (action.note && note.length < 5) throw new HttpError(400, 'Write a note the seller will see.');
  const row = await submission(body.id);
  if (!action.from.includes(row.status)) throw new HttpError(409, `Can't ${body.action.replace('_', ' ')} a ${row.status.replace('_', ' ')} submission.`);
  if (action.to === 'approved') {
    await pool.query(
      `update shop_submissions set status = 'superseded'
       where owner_id = $1 and kind = $2 and item_id = $3 and id <> $4 and status = 'approved'`,
      [row.owner_id, row.kind, row.item_id, row.id],
    );
  }
  await pool.query(
    `update shop_submissions set status = $2, review_note = $3, reviewed_by = $4, reviewed_at = now(),
       approved_at = case when $2 = 'approved' then now() else approved_at end
     where id = $1`,
    [row.id, action.to, note, who.id],
  );
  if (action.to === 'removed') {
    await pool.query(
      `update shop_reports set status = 'resolved', resolution = $2, resolved_by = $3, resolved_at = now()
       where submission_id = $1 and status = 'open'`,
      [row.id, note, who.id],
    );
  }
  await event(row.id, who.id, body.action, note);
  return { id: row.id, status: action.to };
}

async function recheck(who, body) {
  requireAdmin(who);
  const row = await submission(body.id);
  if (row.status === 'draft') throw new HttpError(409, 'Not submitted yet.');
  const result = await runChecks(row).catch((err) => {
    if (err instanceof Rejected) throw new HttpError(422, err.message);
    throw err;
  });
  await pool.query('update shop_submissions set risk = $2 where id = $1', [row.id, result.risk]);
  await event(row.id, who.id, 'rechecked', result.risk);
  return { id: row.id, risk: result.risk };
}

const ROUTES = {
  '/submit/start': start,
  '/submit/finish': finish,
  '/submit/withdraw': withdraw,
  '/download': download,
  '/covers': covers,
  '/admin/review': review,
  '/admin/recheck': recheck,
};

export default {
  async fetch(request) {
    const route = ROUTES[new URL(request.url).pathname];
    if (!route) return Response.json({ error: 'Not found.' }, { status: 404 });
    if (request.method !== 'POST') return Response.json({ error: 'POST only.' }, { status: 405 });
    try {
      const who = await caller(request);
      const body = await request.json().catch(() => ({}));
      return Response.json(await route(who, body));
    } catch (err) {
      if (err instanceof HttpError) return Response.json({ error: err.message }, { status: err.status });
      if (err instanceof Rejected) return Response.json({ error: err.message }, { status: 422 });
      console.error('shop:', err);
      return Response.json({ error: 'The store hit an error. Try again shortly.' }, { status: 500 });
    }
  },
};
