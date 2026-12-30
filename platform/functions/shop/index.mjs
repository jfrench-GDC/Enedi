// Community store: seller uploads, automatic checks, downloads and admin
// review. Every route is POST with a Neon Auth JWT; reads that RLS can serve
// (listings, own submissions, the review queue) go through the Data API.
// Decisions (checks, auth rejection reasons, route gates) come from Rust.
// This adapter keeps jose JWKS, Postgres, S3, and the live AI HTTP call.
import { attachDatabasePool } from '@neon/functions';
import { GetObjectCommand, PutObjectCommand, S3Client } from '@aws-sdk/client-s3';
import { getSignedUrl } from '@aws-sdk/s3-request-presigner';
import { createRemoteJWKSet, jwtVerify } from 'jose';
import pg from 'pg';
import { loadRust, rustCall } from './rust.mjs';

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

class Rejected extends Error {}

async function decide(op, input, bytes) {
  try {
    return await rustCall(op, input, bytes);
  } catch (err) {
    if (err.rejected) throw new Rejected(err.message);
    if (err.status) throw new HttpError(err.status, err.message);
    throw err;
  }
}

async function jwtReport(authorization) {
  if (!authorization.toLowerCase().startsWith('bearer ') || !jwks) {
    return { status: 'invalid' };
  }
  try {
    const { payload } = await jwtVerify(authorization.slice(7), jwks, { issuer });
    return { status: 'ok', sub: payload.sub };
  } catch (err) {
    return { status: err.code === 'ERR_JWT_EXPIRED' ? 'expired' : 'invalid' };
  }
}

async function caller(request) {
  const authorization = request.headers.get('authorization') ?? '';
  const jwt = await jwtReport(authorization);
  let profile = null;
  if (jwt.status === 'ok' && jwt.sub) {
    const { rows } = await pool.query('select public.seller_profile($1) as p', [jwt.sub]);
    profile = rows[0]?.p ?? null;
  }
  return decide('shop.decide_caller', {
    authorization,
    jwks_configured: Boolean(jwks),
    jwt,
    profile,
  });
}

async function submission(id) {
  await decide('shop.require_submission_id', { id: String(id ?? '') });
  const { rows } = await pool.query('select * from shop_submissions where id = $1', [id]);
  await decide('shop.require_submission_row', { row: rows[0] ? asSubmission(rows[0]) : null });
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

function asSubmission(row) {
  return {
    ...row,
    package_bytes: Number(row.package_bytes),
    version: Number(row.version),
    declarations: row.declarations ?? {},
    credits: row.credits ?? {},
  };
}

// --- Seller routes ------------------------------------------------------------

async function start(who, body) {
  const plan = await decide('shop.decide_start', { caller: who, body });
  const prior = await pool.query(
    `select version, status from shop_submissions where owner_id = $1 and kind = $2 and item_id = $3`,
    [who.id, plan.kind, plan.item_id],
  );
  let maxVersion = 0;
  for (const row of prior.rows) {
    if (await rustCall('shop.version_counts', { status: row.status })) {
      maxVersion = Math.max(maxVersion, Number(row.version));
    }
  }
  const version = await rustCall('shop.next_version', { max_version: maxVersion });
  const { rows } = await pool.query(
    `insert into shop_submissions (owner_id, owner_name, kind, item_id, title, summary, credits, declarations,
       version, package_sha256, package_bytes, price_minor, price_currency)
     values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
     returning id, version`,
    [who.id, who.name ?? '', plan.kind, plan.item_id, plan.title, plan.summary, plan.credits, plan.declarations, version, plan.hash, plan.bytes, plan.price_minor, plan.price_currency],
  );
  const { id } = rows[0];
  const stored = await rustCall('shop.package_key', { owner_id: who.id, id });
  await pool.query('update shop_submissions set package_key = $2 where id = $1', [id, stored.key]);
  const upload_url = await getSignedUrl(
    s3,
    new PutObjectCommand({ Bucket: BUCKET, Key: stored.key, ContentType: 'application/zip' }),
    { expiresIn: stored.expires_in },
  );
  return { id, version, price_minor: plan.price_minor, price_currency: plan.price_currency, upload_url };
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
  const plan = await rustCall('shop.ai_review_plan', {
    configured: Boolean(base && token),
    row: asSubmission(row),
    fingerprint: fp,
    declarations,
  });
  if (plan.skip) return plan.unavailable;
  try {
    const res = await fetch(`${base.replace(/\/$/, '')}/v1/chat/completions`, {
      method: 'POST',
      headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' },
      body: JSON.stringify({
        model: AI_MODEL,
        messages: [{ role: 'system', content: plan.system }, { role: 'user', content: plan.user }],
        response_format: { type: 'json_object' },
      }),
      signal: AbortSignal.timeout(90_000),
    });
    if (!res.ok) return { error: `AI Gateway ${res.status}: ${(await res.text()).slice(0, 200)}` };
    const data = await res.json();
    return { model: AI_MODEL, content: data.choices?.[0]?.message?.content };
  } catch (err) {
    return { error: String(err.message ?? err).slice(0, 200) };
  }
}

// The uploaded package, once it is known to be the one the seller described.
async function uploaded(row) {
  const bytes = await readObject(row.package_key).catch(async () => {
    await decide('shop.missing_upload', {});
  });
  await decide('shop.verify_package_bytes', {
    bytes: Number(row.package_bytes),
    sha256: row.package_sha256,
  }, bytes);
  return bytes;
}

// The listings a package needs, or a refusal naming one the shop lacks.
async function neededListings(row, bytes) {
  const needs = await decide('shop.package_needs', { kind: row.kind, item_id: row.item_id }, bytes);
  if (!needs.listing_keys.length) return [];
  const { rows } = await pool.query(
    `select id, owner_id, kind, item_id, title, version, status from shop_submissions
     where status = 'approved' and md5(owner_id || '/' || kind || '/' || item_id) = any($1::text[])`,
    [needs.listing_keys],
  );
  return decide('shop.needed_listings', { manifest: needs.manifest, listings: rows });
}

async function runChecks(row, bytes, reviewer = reviewAi) {
  const preview = await decide('shop.fingerprint', {
    kind: row.kind,
    item_id: row.item_id,
  }, bytes);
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
  const seller = await pool.query('select public.seller_profile($1) as p', [row.owner_id]).then((r) => r.rows[0].p);
  const ai = await reviewer(row, preview, row.declarations);
  const record = await decide('shop.assemble_checks', {
    row: asSubmission(row),
    catalog: catalog.map((c) => ({ ...c, source: 'catalog' })),
    peers: peers.map((p) => ({ ...p, source: 'submission' })),
    same_package: samePackage,
    seller,
    now_ms: Date.now(),
    ai,
  }, bytes);

  if (record.cover_key && record.cover_b64) {
    await s3.send(new PutObjectCommand({
      Bucket: BUCKET,
      Key: record.cover_key,
      Body: Buffer.from(record.cover_b64, 'base64'),
    }));
  }

  await pool.query(
    `insert into shop_checks (submission_id, flags, duplicates, ai, seller, fingerprint, ran_at)
     values ($1, $2, $3, $4, $5, $6, now())
     on conflict (submission_id) do update set flags = excluded.flags, duplicates = excluded.duplicates,
       ai = excluded.ai, seller = excluded.seller, fingerprint = excluded.fingerprint, ran_at = now()`,
    [
      row.id,
      JSON.stringify(record.flags),
      JSON.stringify(record.duplicates),
      { model: ai.model, ...record.ai },
      record.seller,
      record.fingerprint,
    ],
  );
  return {
    risk: record.risk,
    coverKey: record.cover_key,
    files: record.files,
  };
}

async function finish(who, body) {
  const row = await submission(body.id);
  await decide('shop.decide_finish_gate', { caller: who, row: asSubmission(row) });
  let result;
  try {
    const bytes = await uploaded(row);
    await neededListings(row, bytes);
    result = await runChecks(row, bytes);
  } catch (err) {
    if (err instanceof Rejected) throw new HttpError(422, err.message);
    throw err;
  }
  const plan = await rustCall('shop.finish_plan', { id: row.id });
  await pool.query(
    `update shop_submissions set status = 'withdrawn'
     where owner_id = $1 and kind = $2 and item_id = $3 and id <> $4 and status = any($5::text[])`,
    [row.owner_id, row.kind, row.item_id, row.id, plan.withdraw_sibling_statuses],
  );
  await pool.query(
    `update shop_submissions set status = 'pending', risk = $2, cover_key = $3, files = $4, submitted_at = now(), review_note = ''
     where id = $1`,
    [row.id, result.risk, result.coverKey, JSON.stringify(result.files)],
  );
  await event(row.id, who.id, 'submitted', `v${row.version}`);
  return plan.response;
}

async function withdraw(who, body) {
  const row = await submission(body.id);
  return decide('shop.decide_withdraw', { caller: who, row: asSubmission(row) }).then(async (decision) => {
    await pool.query(`update shop_submissions set status = 'withdrawn' where id = $1`, [row.id]);
    await event(row.id, who.id, 'withdrawn');
    return decision;
  });
}

// Whether this account has installed some version of the listing `row` is in.
async function owns(who, row) {
  const { rows } = await pool.query(
    `select 1 from shop_events e join shop_submissions s on s.id = e.submission_id
     where e.action = 'installed' and e.actor_id = $1 and s.owner_id = $2 and s.kind = $3 and s.item_id = $4 limit 1`,
    [who.id, row.owner_id, row.kind, row.item_id],
  );
  return rows.length > 0;
}

async function download(who, body) {
  const row = await submission(body.id);
  const owned = row.status === 'superseded' && (await owns(who, row));
  const decision = await decide('shop.decide_download', { caller: who, row: asSubmission(row), owned });
  const sign = await rustCall('shop.download_sign');
  return { ...decision, url: await signGet(row.package_key, sign.expires_in) };
}

// A download that also records who has the listing, so they can fetch this
// version again after a newer one replaces it.
async function install(who, body) {
  const info = await download(who, body);
  const row = await submission(body.id);
  let dependencies;
  try {
    dependencies = await neededListings(row, await uploaded(row));
  } catch (err) {
    if (err instanceof Rejected) throw new HttpError(422, err.message);
    throw err;
  }
  await pool.query(
    `insert into shop_events (submission_id, actor_id, action, note) select $1, $2, 'installed', $3
     where not exists (select 1 from shop_events where submission_id = $1 and actor_id = $2 and action = 'installed')`,
    [row.id, who.id, `v${row.version}`],
  );
  return { ...info, dependencies };
}

async function covers(who, body) {
  const ids = await rustCall('shop.cover_ids', { ids: body.ids });
  const sign = await rustCall('shop.cover_sign');
  const { rows } = await pool.query(
    `select * from shop_submissions where id = any($1::uuid[]) and cover_key <> ''`,
    [ids],
  );
  const out = {};
  for (const r of rows) {
    if (await rustCall('shop.cover_visible', { caller: who, row: asSubmission(r) })) {
      out[r.id] = await signGet(r.cover_key, sign.expires_in);
    }
  }
  return { covers: out };
}

// --- Admin routes -------------------------------------------------------------

async function review(who, body) {
  const row = await submission(body.id);
  const decision = await decide('shop.decide_review', { caller: who, body, row: asSubmission(row) });
  if (decision.supersede) {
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
    [row.id, decision.status, decision.note, who.id],
  );
  if (decision.resolve_reports) {
    await pool.query(
      `update shop_reports set status = 'resolved', resolution = $2, resolved_by = $3, resolved_at = now()
       where submission_id = $1 and status = 'open'`,
      [row.id, decision.note, who.id],
    );
  }
  await event(row.id, who.id, body.action, decision.note);
  return { id: row.id, status: decision.status };
}

async function recheck(who, body) {
  const row = await submission(body.id);
  await decide('shop.decide_recheck_gate', { caller: who, row: asSubmission(row) });
  const result = await uploaded(row).then((bytes) => runChecks(row, bytes)).catch((err) => {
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
  '/install': install,
  '/covers': covers,
  '/admin/review': review,
  '/admin/recheck': recheck,
};

export default {
  async fetch(request) {
    await loadRust();
    try {
      await decide('shop.route', { method: request.method, path: new URL(request.url).pathname });
    } catch (err) {
      if (err instanceof HttpError) return Response.json({ error: err.message }, { status: err.status });
      throw err;
    }
    const route = ROUTES[new URL(request.url).pathname];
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

export { caller, jwtReport, runChecks, Rejected };
