import assert from 'node:assert/strict';
import test from 'node:test';
import { SignJWT, createLocalJWKSet, exportJWK, generateKeyPair, jwtVerify } from 'jose';
import { rustCall } from './rust.mjs';
import { fetchPlatform } from './adapter.mjs';

async function keys() {
  const pair = await generateKeyPair('RS256');
  const jwk = await exportJWK(pair.publicKey);
  jwk.kid = 'social-test';
  jwk.alg = 'RS256';
  return { ...pair, jwks: createLocalJWKSet({ keys: [jwk] }) };
}

async function mint(privateKey, { sub = 'admin', exp }) {
  let jwt = new SignJWT({ sub }).setProtectedHeader({ alg: 'RS256', kid: 'social-test' }).setIssuedAt();
  if (exp !== undefined) jwt = jwt.setExpirationTime(exp);
  else jwt = jwt.setExpirationTime('2h');
  return jwt.sign(privateKey);
}

async function report(authorization, jwks) {
  if (!authorization.toLowerCase().startsWith('bearer ')) return { status: 'invalid' };
  try {
    const { payload } = await jwtVerify(authorization.slice(7), jwks);
    return { status: 'ok', sub: payload.sub };
  } catch (err) {
    return { status: err.code === 'ERR_JWT_EXPIRED' ? 'expired' : 'invalid' };
  }
}

test('socialsync JWT matrix keeps the unauthorized JSON shape', async () => {
  const { privateKey, jwks } = await keys();

  await assert.rejects(
    () => rustCall('social.decide_caller', {
      authorization: '',
      jwks_configured: true,
      jwt: { status: 'invalid' },
      is_admin: true,
    }),
    (err) => err.status === 401 && err.reason === 'sign in as a platform admin',
  );

  const expired = `Bearer ${await mint(privateKey, { exp: Math.floor(Date.now() / 1000) - 30 })}`;
  const expiredJwt = await report(expired, jwks);
  await assert.rejects(
    () => rustCall('social.decide_caller', {
      authorization: expired,
      jwks_configured: true,
      jwt: expiredJwt,
      is_admin: true,
    }),
    (err) => err.status === 401 && err.reason === 'session expired',
  );

  await assert.rejects(
    () => rustCall('social.decide_caller', {
      authorization: 'Bearer nope',
      jwks_configured: true,
      jwt: { status: 'invalid' },
      is_admin: true,
    }),
    (err) => err.status === 401 && err.reason === 'invalid token',
  );

  const missingJwks = `Bearer ${await mint(privateKey, {})}`;
  await assert.rejects(
    () => rustCall('social.decide_caller', {
      authorization: missingJwks,
      jwks_configured: false,
      jwt: { status: 'ok', sub: 'admin' },
      is_admin: true,
    }),
    (err) => err.reason === 'AUTH_BASE_URL is not set on this function',
  );

  const schedule = await rustCall('social.decide_caller', {
    trigger_invocation_id: 'sched-1',
    authorization: '',
    jwks_configured: false,
  });
  assert.equal(schedule.caller, 'schedule');
});

test('duplicate social callbacks update one row', async () => {
  const rows = new Map();
  const upsert = async (platform, posts) => {
    for (const p of posts) {
      const identity = await rustCall('social.upsert_identity', { platform, external_id: p.external_id });
      rows.set(`${identity.platform}:${identity.external_id}`, p);
    }
  };
  const fetchImpl = async () => ({
    status: 200,
    text: async () => JSON.stringify({
      feed: [{
        post: {
          uri: 'at://did:plc:abc/app.bsky.feed.post/3kxyz',
          author: { handle: 'enedi.bsky.social', displayName: 'Enedi' },
          record: { text: 'Dicebound is live', createdAt: '2026-12-01T10:00:00Z' },
        },
      }],
    }),
  });
  const account = { platform: 'bluesky', handle: 'enedi.bsky.social', source_id: '' };
  await upsert('bluesky', await fetchPlatform(account, { fetchImpl, env: {}, tokenStore: { get: async () => null, set: async () => {} } }));
  assert.equal(rows.size, 1);
  const again = async () => ({
    status: 200,
    text: async () => JSON.stringify({
      feed: [{
        post: {
          uri: 'at://did:plc:abc/app.bsky.feed.post/3kxyz',
          author: { handle: 'enedi.bsky.social', displayName: 'Enedi Desk' },
          record: { text: 'Dicebound is live, again', createdAt: '2026-12-01T10:00:00Z' },
        },
      }],
    }),
  });
  await upsert('bluesky', await fetchPlatform(account, { fetchImpl: again, env: {}, tokenStore: { get: async () => null, set: async () => {} } }));
  assert.equal(rows.size, 1);
  const row = rows.get('bluesky:at://did:plc:abc/app.bsky.feed.post/3kxyz');
  assert.equal(row.author, 'Enedi Desk');
  assert.equal(row.text, 'Dicebound is live, again');
});

test('instagram and tiktok restore refreshed tokens', async () => {
  const stored = new Map();
  const tokenStore = {
    get: async (key) => stored.get(key) ?? null,
    set: async (key, value) => stored.set(key, { value, updated_at_ms: Date.now() }),
  };
  const seen = [];
  const fetchImpl = async (url, init = {}) => {
    seen.push({ url, body: init.body });
    if (String(url).includes('refresh_access_token')) {
      return { status: 200, text: async () => JSON.stringify({ access_token: 'ig-fresh' }) };
    }
    if (String(url).includes('/media?')) {
      return {
        status: 200,
        text: async () => JSON.stringify({
          data: [{
            id: 'a', caption: 'pic', media_type: 'IMAGE', media_url: 'https://ig/a.jpg',
            permalink: 'https://instagram.com/p/a', timestamp: '2026-12-04T00:00:00+0000', username: 'enedi',
          }],
        }),
      };
    }
    if (String(url).includes('oauth/token')) {
      return { status: 200, text: async () => JSON.stringify({ access_token: 'tt-access', refresh_token: 'tt-refresh-2' }) };
    }
    if (String(url).includes('video/list')) {
      return {
        status: 200,
        text: async () => JSON.stringify({
          data: { videos: [{ id: 'v', title: 'Roll', create_time: 1764547200, share_url: 'https://tiktok.com/v', cover_image_url: 'https://c' }] },
          error: { code: 'ok' },
        }),
      };
    }
    return { status: 404, text: async () => 'missing' };
  };

  await fetchPlatform(
    { platform: 'instagram', handle: 'enedi', source_id: '' },
    { fetchImpl, env: { INSTAGRAM_TOKEN: 'ig-old' }, tokenStore },
  );
  assert.equal(stored.get('instagram_token').value, 'ig-fresh');

  stored.set('instagram_token', { value: 'ig-fresh', updated_at_ms: Date.now() });
  await fetchPlatform(
    { platform: 'instagram', handle: 'enedi', source_id: '' },
    { fetchImpl, env: {}, tokenStore },
  );
  assert.ok(seen.filter((s) => s.url.includes('/media?')).at(-1).url.includes('ig-fresh'));

  await fetchPlatform(
    { platform: 'tiktok', handle: 'enedi', source_id: '' },
    {
      fetchImpl,
      env: { TIKTOK_CLIENT_KEY: 'key', TIKTOK_CLIENT_SECRET: 'secret', TIKTOK_REFRESH_TOKEN: 'tt-refresh-1' },
      tokenStore,
    },
  );
  assert.equal(stored.get('tiktok_refresh_token').value, 'tt-refresh-2');

  await fetchPlatform(
    { platform: 'tiktok', handle: 'enedi', source_id: '' },
    {
      fetchImpl,
      env: { TIKTOK_CLIENT_KEY: 'key', TIKTOK_CLIENT_SECRET: 'secret' },
      tokenStore,
    },
  );
  assert.ok(seen.filter((s) => s.url.includes('oauth/token')).at(-1).body.includes('tt-refresh-2'));
});
