import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { loadRust, rustCall } from './rust.mjs';

const here = dirname(fileURLToPath(import.meta.url));

test('production socialsync handler loads WASM and does not import the old Node sources', async () => {
  const index = readFileSync(join(here, 'index.mjs'), 'utf8');
  const adapter = readFileSync(join(here, 'adapter.mjs'), 'utf8');
  const rust = readFileSync(join(here, 'rust.mjs'), 'utf8');
  assert.match(index, /from '\.\/rust\.mjs'/);
  assert.match(index, /loadRust\(/);
  assert.match(index, /account_facts/);
  assert.doesNotMatch(index, /is_admin_user/);
  assert.doesNotMatch(index, /sources\.mjs/);
  assert.doesNotMatch(adapter, /sources\.mjs/);
  assert.doesNotMatch(rust, /sources\.mjs/);
  assert.match(rust, /enedi_platform\.wasm is missing/);

  const exp = await loadRust();
  assert.equal(typeof exp.enedi_call, 'function');
  assert.deepEqual(await rustCall('ping'), { pong: true });
});

test('socialsync adapter decisions stay on the WASM module', async () => {
  const only = await rustCall('social.only_platform', { body: { platform: 'bluesky' } });
  assert.equal(only.only, 'bluesky');
  assert.equal(await rustCall('social.include_account', { only: 'bluesky', platform: 'x' }), false);
  assert.equal(
    await rustCall('social.sync_error', { skip: false, message: 'timeout' }),
    'Sync failed: timeout',
  );
  assert.deepEqual(
    await rustCall('social.unauthorized', { reason: 'invalid token' }),
    { error: 'unauthorized', reason: 'invalid token' },
  );
});
