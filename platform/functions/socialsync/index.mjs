// Pulls recent posts from the enabled rows of social_accounts into
// social_posts. Callers: the hourly Neon schedule trigger, or a signed-in
// platform admin ("Sync now" in Studio) with a Neon Auth JWT.
import { attachDatabasePool } from '@neon/functions';
import { createRemoteJWKSet, jwtVerify } from 'jose';
import pg from 'pg';
import { SOURCES, SyncSkip } from './sources.mjs';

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

// Neon strips client-set X-Neon-* headers, so this one attests a trigger call.
// Returns { caller } or { reason } for the 401 body.
async function authorize(request) {
  if (request.headers.get('x-neon-trigger-invocation-id')) return { caller: 'schedule' };
  const auth = request.headers.get('authorization') ?? '';
  if (!auth.toLowerCase().startsWith('bearer ')) return { reason: 'sign in as a platform admin' };
  if (!jwks) return { reason: 'AUTH_BASE_URL is not set on this function' };
  let sub;
  try {
    ({ payload: { sub } } = await jwtVerify(auth.slice(7), jwks, { issuer }));
  } catch (err) {
    return { reason: err.code === 'ERR_JWT_EXPIRED' ? 'session expired' : 'invalid token' };
  }
  if (!sub) return { reason: 'invalid token' };
  const { rows } = await pool.query('select public.is_admin_user($1) as admin', [sub]);
  return rows[0]?.admin ? { caller: `admin:${sub}` } : { reason: 'not a platform admin' };
}

async function upsert(platform, posts) {
  for (const p of posts) {
    await pool.query(
      `insert into social_posts (platform, external_id, author, text, url, media_url, posted_at)
       values ($1, $2, $3, $4, $5, $6, $7)
       on conflict (platform, external_id) do update set
         author = excluded.author, text = excluded.text, url = excluded.url,
         media_url = excluded.media_url, posted_at = excluded.posted_at`,
      [platform, p.external_id, p.author, p.text, p.url, p.media_url, p.posted_at],
    );
  }
}

export async function syncAll({ fetchImpl = fetch, env = process.env, only = null } = {}) {
  const { rows } = await pool.query('select * from social_accounts where enabled order by platform');
  const report = {};
  for (const account of rows) {
    if (only && account.platform !== only) continue;
    const learned = {};
    const ctx = { fetchImpl, env, tokens, remember: (fields) => Object.assign(learned, fields) };
    try {
      const posts = await SOURCES[account.platform](account, ctx);
      await upsert(account.platform, posts);
      await pool.query(
        `update social_accounts set last_synced_at = now(), last_error = '',
           source_id = coalesce(nullif($2, ''), source_id) where platform = $1`,
        [account.platform, learned.source_id ?? ''],
      );
      report[account.platform] = { ok: true, posts: posts.length };
    } catch (err) {
      const message = String(err instanceof SyncSkip ? err.message : `Sync failed: ${err.message}`).slice(0, 500);
      await pool.query('update social_accounts set last_error = $2 where platform = $1', [account.platform, message]);
      report[account.platform] = { ok: false, error: message };
      if (!(err instanceof SyncSkip)) console.error(`socialsync ${account.platform}:`, err);
    }
  }
  return report;
}

export default {
  async fetch(request) {
    if (request.method !== 'POST') return Response.json({ error: 'POST only' }, { status: 405 });
    const { caller, reason } = await authorize(request);
    if (!caller) return Response.json({ error: 'unauthorized', reason }, { status: 401 });
    const body = await request.json().catch(() => ({}));
    const only = typeof body.platform === 'string' ? body.platform : null;
    const report = await syncAll({ only });
    console.log(`socialsync by ${caller} at ${body.data?.scheduled_at ?? new Date().toISOString()}:`, JSON.stringify(report));
    return Response.json({ ok: true, report });
  },
};
