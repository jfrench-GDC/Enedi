import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { loadRust, rustCall } from './rust.mjs';

const here = dirname(fileURLToPath(import.meta.url));

test('production shop handler loads WASM and does not import the old Node checks', async () => {
  const index = readFileSync(join(here, 'index.mjs'), 'utf8');
  const rust = readFileSync(join(here, 'rust.mjs'), 'utf8');
  assert.match(index, /from '\.\/rust\.mjs'/);
  assert.match(index, /loadRust\(/);
  assert.doesNotMatch(index, /checks\.mjs/);
  assert.match(index, /shop\.decide_publication/);
  assert.match(index, /published = \(version = \$4\)/);
  assert.doesNotMatch(rust, /checks\.mjs/);
  assert.match(rust, /enedi_platform\.wasm is missing/);

  const exp = await loadRust();
  assert.equal(typeof exp.enedi_call, 'function');
  assert.deepEqual(await rustCall('ping'), { pong: true });
});

test('shop adapter decisions stay on the WASM module', async () => {
  await assert.rejects(
    () => rustCall('shop.require_submission_id', { id: 'nope' }),
    (err) => err.status === 400 && err.message === 'Missing submission id.',
  );
  await assert.rejects(
    () => rustCall('shop.missing_upload', {}),
    (err) => err.rejected && /did not arrive/.test(err.message),
  );
  const plan = await rustCall('shop.ai_review_plan', { configured: false });
  assert.equal(plan.skip, true);
  assert.equal(plan.unavailable.error, 'No AI reviewer is configured.');
});
