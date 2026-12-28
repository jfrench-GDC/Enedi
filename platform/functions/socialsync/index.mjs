// Pulls recent posts from the enabled rows of social_accounts into
// social_posts. Callers: the hourly Neon schedule trigger, or a signed-in
// platform admin ("Sync now" in Studio) with a Neon Auth JWT.
// Parsers, skip messages, token restoration, and auth rejection reasons come
// from Rust. This adapter keeps jose JWKS, Postgres, and live social HTTP.
import { attachDatabasePool } from '@neon/functions';
import { createRemoteJWKSet, jwtVerify } from 'jose';
import pg from 'pg';
import { fetchPlatform, SyncSkip } from './adapter.mjs';
import { loadRust, rustCall } from './rust.mjs';

export { fetchPlatform, SyncSkip };

const pool = new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 3 });
attachDatabasePool(pool);

const authBase = process.env.NEON_AUTH_BASE_URL || process.env.AUTH_BASE_URL || '';
const jwksUrl = process.env.NEON_AUTH_JWKS_URL || (authBase && `${authBase}/.well-known/jwks.json`);
const jwks = jwksUrl ? createRemoteJWKSet(new URL(jwksUrl)) : null;
const issuer = authBase ? new URL(authBase).origin : undefined;
if (!jwks) console.warn('socialsync: no Neon Auth URL; admin "Sync now" is disabled until AUTH_BASE_URL is set');

const tokens = {
  async get(key) {
    const { rows } = await pool.query('select value, updated_at from platform_secrets where key = $1', [key]);
    return rows[0] ?? null;
  },
  async set(key, value) {
    await pool.query(
      `insert into platform_secrets (key, value) values ($1, $2)
       on conflict (key) do update set value = excluded.value, updated_at = now()`,
      [key, value],
    );
  },
};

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

// Neon strips client-set X-Neon-* headers, so this one attests a trigger call.
// Returns { caller } or { reason } for the 401 body.
async function authorize(request) {
  const trigger = request.headers.get('x-neon-trigger-invocation-id');
  const authorization = request.headers.get('authorization') ?? '';
  const jwt = trigger ? { status: 'invalid' } : await jwtReport(authorization);
  let role = '';
  let banned = false;
  if (!trigger && jwt.status === 'ok' && jwt.sub) {
    const { rows } = await pool.query('select public.account_facts($1) as facts', [jwt.sub]);
    const facts = rows[0]?.facts ?? {};
    role = facts.role ?? '';
    banned = Boolean(facts.banned);
  }
  try {
    return await rustCall('social.decide_caller', {
      trigger_invocation_id: trigger,
      authorization,
      jwks_configured: Boolean(jwks),
      jwt,
      role,
      banned,
    });
  } catch (err) {
    return { reason: err.reason || 'invalid token' };
  }
}

async function upsert(platform, posts) {
  for (const p of posts) {
    const identity = await rustCall('social.upsert_identity', {
      platform,
      external_id: p.external_id,
    }).catch((err) => {
      throw new Error(err.message);
    });
    await pool.query(
      `insert into social_posts (platform, external_id, author, text, url, media_url, posted_at)
       values ($1, $2, $3, $4, $5, $6, $7)
       on conflict (platform, external_id) do update set
         author = excluded.author, text = excluded.text, url = excluded.url,
         media_url = excluded.media_url, posted_at = excluded.posted_at`,
      [identity.platform, identity.external_id, p.author, p.text, p.url, p.media_url, p.posted_at],
    );
  }
}

export async function syncAll({ fetchImpl = fetch, env = process.env, only = null } = {}) {
  const { rows } = await pool.query('select * from social_accounts where enabled order by platform');
  const report = {};
  for (const account of rows) {
    if (!(await rustCall('social.include_account', { only, platform: account.platform }))) continue;
    const learned = {};
    try {
      const posts = await fetchPlatform(account, {
        fetchImpl,
        env,
        tokenStore: tokens,
        remember: (fields) => Object.assign(learned, fields),
      });
      await upsert(account.platform, posts);
      await pool.query(
        `update social_accounts set last_synced_at = now(), last_error = '',
           source_id = coalesce(nullif($2, ''), source_id) where platform = $1`,
        [account.platform, learned.source_id ?? ''],
      );
      report[account.platform] = await rustCall('social.sync_ok_report', { posts: posts.length });
    } catch (err) {
      const message = await rustCall('social.sync_error', {
        skip: err instanceof SyncSkip,
        message: String(err.message ?? err),
      });
      await pool.query('update social_accounts set last_error = $2 where platform = $1', [account.platform, message]);
      report[account.platform] = await rustCall('social.sync_fail_report', { error: message });
      if (!(err instanceof SyncSkip)) console.error(`socialsync ${account.platform}:`, err);
    }
  }
  return report;
}

export default {
  async fetch(request) {
    await loadRust();
    try {
      await rustCall('social.route', { method: request.method });
    } catch (err) {
      return Response.json({ error: err.message }, { status: err.status || 405 });
    }
    const { caller, reason } = await authorize(request);
    if (!caller) {
      return Response.json(await rustCall('social.unauthorized', { reason }), { status: 401 });
    }
    const body = await request.json().catch(() => ({}));
    const only = (await rustCall('social.only_platform', { body })).only;
    const report = await syncAll({ only });
    console.log(`socialsync by ${caller} at ${body.data?.scheduled_at ?? new Date().toISOString()}:`, JSON.stringify(report));
    return Response.json({ ok: true, report });
  },
};

export { authorize, jwtReport };
