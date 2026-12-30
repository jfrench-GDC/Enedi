import assert from 'node:assert/strict';
import { test } from 'node:test';
import { SignJWT, createLocalJWKSet, exportJWK, generateKeyPair, jwtVerify } from 'jose';
import { strToU8, zipSync } from 'fflate';
import { b64, rustCall } from './rust.mjs';

async function keys() {
  const pair = await generateKeyPair('RS256');
  const jwk = await exportJWK(pair.publicKey);
  jwk.kid = 'shop-test';
  jwk.alg = 'RS256';
  return { ...pair, jwks: createLocalJWKSet({ keys: [jwk] }) };
}

async function mint(privateKey, { sub = 'seller', exp }) {
  let jwt = new SignJWT({ sub }).setProtectedHeader({ alg: 'RS256', kid: 'shop-test' }).setIssuedAt();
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

const profile = {
  name: 'Ada',
  email_verified: true,
  created_at: '2026-01-01T00:00:00Z',
  banned: false,
  admin: false,
  approved: 1,
  rejected: 0,
  reports: 0,
};

test('shop JWT matrix rejects missing, expired, and invalid sessions', async () => {
  const { privateKey, jwks } = await keys();

  await assert.rejects(
    () => rustCall('shop.decide_caller', {
      authorization: '',
      jwks_configured: true,
      jwt: { status: 'invalid' },
      profile,
    }),
    (err) => err.status === 401 && err.message === 'Sign in to use the store.',
  );

  const expired = `Bearer ${await mint(privateKey, { exp: Math.floor(Date.now() / 1000) - 30 })}`;
  const expiredJwt = await report(expired, jwks);
  assert.equal(expiredJwt.status, 'expired');
  await assert.rejects(
    () => rustCall('shop.decide_caller', {
      authorization: expired,
      jwks_configured: true,
      jwt: expiredJwt,
      profile,
    }),
    (err) => err.status === 401 && err.message === 'Session expired.',
  );

  const invalid = 'Bearer not-a-jwt';
  const invalidJwt = await report(invalid, jwks);
  assert.equal(invalidJwt.status, 'invalid');
  await assert.rejects(
    () => rustCall('shop.decide_caller', {
      authorization: invalid,
      jwks_configured: true,
      jwt: invalidJwt,
      profile,
    }),
    (err) => err.status === 401 && err.message === 'Invalid session.',
  );

  const good = `Bearer ${await mint(privateKey, {})}`;
  const okJwt = await report(good, jwks);
  const caller = await rustCall('shop.decide_caller', {
    authorization: good,
    jwks_configured: true,
    jwt: okJwt,
    profile,
  });
  assert.equal(caller.id, 'seller');
});

test('rejected shop requests keep the deployed status and message', async () => {
  const who = { id: 'seller', ...profile };
  await assert.rejects(
    () => rustCall('shop.decide_start', {
      caller: who,
      body: {
        kind: 'scenario',
        item_id: 'fog-chapel',
        title: 'Fog',
        package: { bytes: 12, sha256: 'ab'.repeat(32) },
        declarations: { owns_rights: false, ai_use: 'none', credits_sources: true, accepts_terms: true },
      },
    }),
    (err) => err.status === 422 && /rights/.test(err.message),
  );

  await assert.rejects(
    () => rustCall('shop.route', { method: 'GET', path: '/submit/start' }),
    (err) => err.status === 405 && err.message === 'POST only.',
  );
  await assert.rejects(
    () => rustCall('shop.route', { method: 'POST', path: '/nope' }),
    (err) => err.status === 404 && err.message === 'Not found.',
  );

  const zip = zipSync({
    'enedi.json': strToU8(JSON.stringify({ kind: 'scenario', item_id: 'fog-chapel', main: 'scenario.yaml' })),
    'scenario.yaml': strToU8('title: Fog\nsummary: A drowned chapel waits under the fog while the keeper hums.\n'),
  });
  await assert.rejects(
    () => rustCall('shop.verify_package_bytes', {
      bytes_b64: b64(zip),
      bytes: zip.length,
      sha256: '00'.repeat(32),
    }),
    (err) => /checksum/.test(err.message),
  );

  await assert.rejects(
    () => rustCall('shop.decide_review', {
      caller: { id: 'admin', ...profile, admin: true },
      body: { action: 'publish_now' },
      row: {
        id: '00000000-0000-4000-8000-000000000001',
        owner_id: 'seller',
        status: 'pending',
        kind: 'scenario',
        item_id: 'fog-chapel',
        title: 'Fog',
      },
    }),
    (err) => err.status === 400 && err.message === 'Unknown review action.',
  );

  const need = { kind: 'ruleset', item_id: 'harbour', title: 'Harbour', version: 2, listing_key: 'ab'.repeat(16) };
  await assert.rejects(
    () => rustCall('shop.needed_listings', { manifest: { format: 2, dependencies: [need] }, listings: [] }),
    (err) => err.status === 409 && err.message === 'This needs Harbour version 2 or later, which is not in the Shop.',
  );
  const old = { id: 'x', owner_id: 'seller', kind: 'scenario', item_id: 'fog', title: 'Fog', status: 'superseded' };
  const buyer = { id: 'buyer', ...profile };
  assert.equal((await rustCall('shop.decide_download', { caller: buyer, row: old, owned: true })).id, 'x');
  await assert.rejects(
    () => rustCall('shop.decide_download', { caller: buyer, row: old, owned: false }),
    (err) => err.status === 404,
  );
});

test('banned and unverified sellers are rejected by the WASM decision path', async () => {
  const { privateKey, jwks } = await keys();
  const good = `Bearer ${await mint(privateKey, {})}`;
  const okJwt = await report(good, jwks);

  await assert.rejects(
    () => rustCall('shop.decide_caller', {
      authorization: good,
      jwks_configured: true,
      jwt: okJwt,
      profile: { ...profile, banned: true },
    }),
    (err) => err.status === 403 && err.message === 'This account is banned.',
  );

  const unverified = await rustCall('shop.decide_caller', {
    authorization: good,
    jwks_configured: true,
    jwt: okJwt,
    profile: { ...profile, email_verified: false },
  });
  await assert.rejects(
    () => rustCall('shop.decide_start', {
      caller: unverified,
      body: {
        kind: 'scenario',
        item_id: 'fog-chapel',
        title: 'Fog',
        package: { bytes: 12, sha256: 'ab'.repeat(32) },
        declarations: { owns_rights: true, ai_use: 'none', credits_sources: true, accepts_terms: true },
      },
    }),
    (err) => err.status === 403 && /Verify your email/.test(err.message),
  );
});

test('a planned price is kept, and one out of range is refused', async () => {
  const start = (price, currency) => rustCall('shop.decide_start', {
    caller: { id: 'seller', ...profile },
    body: {
      kind: 'scenario',
      item_id: 'fog-chapel',
      title: 'Fog',
      price_minor: price,
      price_currency: currency,
      package: { bytes: 12, sha256: 'ab'.repeat(32) },
      declarations: { owns_rights: true, ai_use: 'none', credits_sources: true, accepts_terms: true },
    },
  });
  const plan = await start(450, 'GBP');
  assert.deepEqual([plan.price_minor, plan.price_currency], [450, 'GBP']);
  assert.equal((await start(undefined)).price_minor, 0);
  await assert.rejects(() => start(450, 'gold'), (err) => err.status === 422 && /currency/.test(err.message));
  await assert.rejects(() => start(-1), (err) => err.status === 422 && /planned price/.test(err.message));
});

test('assemble_checks uses a test AI reviewer and does not need a live gateway', async () => {
  const zip = zipSync({
    'enedi.json': strToU8(JSON.stringify({ kind: 'scenario', item_id: 'fog-chapel', main: 'scenario.yaml' })),
    'scenario.yaml': strToU8(Array.from({ length: 60 }, (_, i) =>
      `  - The lantern keeper of Vestry ${i} hums an old song while the fog rolls over the drowned chapel steps.`).join('\n')),
  });
  const hash = await rustCall('shop.sha256', { bytes_b64: b64(zip) });
  const record = await rustCall('shop.assemble_checks', {
    row: {
      id: '00000000-0000-4000-8000-000000000001',
      owner_id: 'seller',
      kind: 'scenario',
      item_id: 'fog-chapel',
      title: 'Fog',
      summary: '',
      credits: {},
      declarations: { owns_rights: true, ai_use: 'none', credits_sources: true, accepts_terms: true },
      package_sha256: hash,
      package_bytes: zip.length,
      status: 'draft',
    },
    package_b64: b64(zip),
    catalog: [],
    peers: [],
    same_package: [],
    seller: { created_at: '2026-01-01T00:00:00Z', approved: 1, rejected: 0, reports: 0 },
    now_ms: Date.parse('2026-12-10T00:00:00Z'),
    ai: {
      originality: 'likely_copied',
      known_ip: ['Warhammer'],
      ai_generated: 'high',
      quality: 1,
      red_flags: ['Rules text pasted'],
      recommendation: 'reject',
      summary: 'x',
    },
  });
  assert.equal(record.risk, 'high');
  assert.ok(record.flags.some((f) => f.code === 'ai_copied'));
});
