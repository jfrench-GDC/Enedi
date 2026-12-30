import assert from 'node:assert/strict';
import { createHash, randomBytes } from 'node:crypto';
import { test } from 'node:test';
import { strToU8, zipSync } from 'fflate';
import UPNG from 'upng-js';
import { b64, loadRust, rustCall } from './rust.mjs';

const PROSE = Array.from({ length: 60 }, (_, i) =>
  `  - The lantern keeper of Vestry ${i} hums an old song while the fog rolls over the drowned chapel steps.`).join('\n');

function pack(files, manifest = { kind: 'scenario', item_id: 'fog-chapel', main: Object.keys(files).find((f) => f.endsWith('.yaml')), cover: 'art/cover.png' }) {
  return zipSync({ 'enedi.json': strToU8(JSON.stringify(manifest)), ...files });
}

function png(seed) {
  const w = 64;
  const h = 64;
  const rgba = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const v = (x * x * seed + y * (seed + 3) + ((x * 7919 + y * 104729) % 13)) % 256;
      rgba.set([v, 255 - v, (v * 3) % 256, 255], (y * w + x) * 4);
    }
  }
  return new Uint8Array(UPNG.encode([rgba.buffer], w, h, 0));
}

const declared = { owns_rights: true, ai_use: 'none', credits_sources: true, accepts_terms: true };

async function rejects(op, input) {
  await assert.rejects(() => rustCall(op, input), (err) => err.rejected || err.status === 422);
}

test('declarations must cover rights, AI use and sources', async () => {
  await rejects('shop.clean_declarations', { ...declared, owns_rights: false });
  await rejects('shop.clean_declarations', { ...declared, ai_use: 'maybe' });
  await rejects('shop.clean_declarations', { ...declared, ai_use: 'assisted', ai_details: '' });
  await rejects('shop.clean_declarations', { ...declared, accepts_terms: false });
  const ok = await rustCall('shop.clean_declarations', { ...declared, ai_use: 'assisted', ai_details: 'Cover sketch upscaled' });
  assert.equal(ok.ai_use, 'assisted');
});

test('packages need a matching manifest, YAML and safe file types', async () => {
  const item = { kind: 'scenario', item_id: 'fog-chapel' };
  await assert.rejects(() => rustCall('shop.read_package', { bytes_b64: b64(Uint8Array.from([1, 2, 3])), ...item }), /readable zip/);
  await assert.rejects(() => rustCall('shop.read_package', { bytes_b64: b64(zipSync({ 'a.yaml': strToU8('x: 1') })), ...item }), /manifest/);
  await assert.rejects(() => rustCall('shop.read_package', { bytes_b64: b64(pack({ 'a.yaml': strToU8('x: 1') }, { kind: 'ruleset', item_id: 'x' })), ...item }), /does not match/);
  await assert.rejects(() => rustCall('shop.read_package', { bytes_b64: b64(pack({ 'a.yaml': strToU8('x: 1'), 'run.sh': strToU8('rm') })), ...item }), /\.sh are not allowed/);
  await assert.rejects(() => rustCall('shop.read_package', { bytes_b64: b64(pack({ 'notes.txt': strToU8('hi') })), ...item }), /no scenario YAML/);
  const ok = await rustCall('shop.read_package', { bytes_b64: b64(pack({ 'scenario.yaml': strToU8(PROSE), 'art/cover.png': png(5) })), ...item });
  assert.equal(ok.files.length, 2);
  assert.equal(ok.cover.path, 'art/cover.png');

  const rules = { kind: 'ruleset', item_id: 'fog-rules' };
  const book = JSON.stringify({ id: 'fog-rules', says: 'Roll a pool of fog dice and keep the highest when the lantern burns low.' });
  await assert.rejects(() => rustCall('shop.read_package', { bytes_b64: b64(pack({ 'fog-rules.yaml': strToU8('x: 1') }, { ...rules, main: 'fog-rules.yaml' })), ...rules }), /rule set JSON/);
  const parsed = await rustCall('shop.fingerprint', { bytes_b64: b64(pack({ 'fog-rules.json': strToU8(book) }, { ...rules, main: 'fog-rules.json' })), ...rules });
  assert.match(parsed.preview, /lantern burns low/);
});

test('copied text, files and images are caught; unrelated work is not', async () => {
  const item = { kind: 'scenario', item_id: 'fog-chapel' };
  const original = await rustCall('shop.fingerprint', { bytes_b64: b64(pack({ 'scenario.yaml': strToU8(PROSE), 'art/cover.png': png(5) })), ...item });
  const copy = await rustCall('shop.fingerprint', { bytes_b64: b64(pack({ 'renamed.yaml': strToU8(PROSE.replaceAll('Vestry', 'Vestri')), 'art/cover.png': png(5) })), ...item });
  const other = await rustCall('shop.fingerprint', { bytes_b64: b64(pack({
    'scenario.yaml': strToU8(Array.from({ length: 60 }, (_, i) => `  - Brass engines grind beneath market ${i} as couriers argue about stolen ledgers and rain.`).join('\n')),
    'art/cover.png': png(41),
  })), ...item });
  assert.ok(original.minhash && original.images.length === 1);

  const dupes = await rustCall('shop.find_duplicates', {
    fingerprint: copy,
    others: [{ source: 'catalog', key: 'scenario:vestry', title: 'Vestry Lamp', fingerprint: original }],
  });
  assert.equal(dupes.length, 1);
  assert.ok(dupes[0].text_similarity >= 0.25, `similarity ${dupes[0].text_similarity}`);
  assert.deepEqual(dupes[0].same_files, ['art/cover.png']);
  const flags = await rustCall('shop.duplicate_flags', { duplicates: dupes });
  assert.equal(await rustCall('shop.risk_of', { flags }), 'high');

  assert.deepEqual(await rustCall('shop.find_duplicates', {
    fingerprint: other,
    others: [{ source: 'catalog', key: 'k', title: 'Vestry Lamp', fingerprint: original }],
  }), []);
});

test('image hashes survive re-encoding but separate different pictures', async () => {
  const a = await rustCall('shop.dhash', { path: 'a.png', ext: 'png', data_b64: b64(png(5)) });
  const b = await rustCall('shop.dhash', { path: 'b.png', ext: 'png', data_b64: b64(png(41)) });
  assert.match(a, /^[0-9a-f]{16}$/);
  assert.equal(await rustCall('shop.hamming', { a, b: a }), 0);
  assert.ok(await rustCall('shop.hamming', { a, b }) > 6);
});

test('new sellers, AI notes and undeclared AI raise the right flags', async () => {
  const now = Date.parse('2026-12-10T00:00:00Z');
  const fresh = await rustCall('shop.seller_flags', {
    seller: { created_at: '2026-12-08T00:00:00Z', approved: 0, rejected: 1, reports: 0 },
    now_ms: now,
  });
  assert.equal(fresh.days, 2);
  assert.deepEqual(fresh.flags.map((f) => f.code), ['new_account', 'first_listing', 'past_rejections']);
  assert.equal(await rustCall('shop.risk_of', { flags: fresh.flags }), 'medium');

  const ai = await rustCall('shop.parse_ai_reply', {
    content: '```json\n{"summary":"x","originality":"likely_copied","known_ip":["Warhammer"],"ai_generated":"high","quality":1,"red_flags":["Rules text pasted"],"recommendation":"reject"}\n```',
  });
  const codes = (await rustCall('shop.ai_flags', { ai, declarations: { ai_use: 'none' } })).map((f) => f.code);
  assert.deepEqual(codes, ['ai_copied', 'known_ip', 'undeclared_ai', 'low_quality', 'ai_red_flag']);
  assert.equal((await rustCall('shop.ai_flags', { ai: { error: 'down' }, declarations: declared }))[0].code, 'ai_unavailable');
  assert.equal((await rustCall('shop.parse_ai_reply', { content: [{ type: 'text', text: '{"originality":"bogus","quality":9}' }] })).originality, 'unclear');
  assert.equal(await rustCall('shop.risk_of', { flags: [{ level: 'info' }] }), 'low');
});

const MB = 1024 * 1024;
const book = { kind: 'ruleset', item_id: 'big' };

function submission(zip) {
  return {
    row: {
      id: '00000000-0000-4000-8000-000000000001',
      owner_id: 'seller',
      ...book,
      title: 'Big',
      declarations: declared,
      package_sha256: createHash('sha256').update(zip).digest('hex'),
      package_bytes: zip.length,
      status: 'draft',
    },
    catalog: [],
    peers: [],
    same_package: [],
    seller: { created_at: '2026-01-01T00:00:00Z', approved: 1, rejected: 0, reports: 0 },
    now_ms: Date.parse('2026-12-10T00:00:00Z'),
    ai: {},
  };
}

function bigBook(sound) {
  return zipSync({
    'enedi.json': strToU8(JSON.stringify({ ...book, main: 'big.json', cover: 'cover.png' })),
    'big.json': strToU8('{"id":"big"}'),
    'cover.png': png(5),
    'theme.ogg': sound,
  }, { level: 0 });
}

test('a package handed over as bytes gets the same answers as one inside the JSON', async () => {
  const zip = bigBook(randomBytes(1000));
  const inside = { ...book, bytes_b64: b64(zip) };
  for (const op of ['shop.read_package', 'shop.package_needs', 'shop.fingerprint']) {
    assert.deepEqual(await rustCall(op, book, zip), await rustCall(op, inside), op);
  }
  const checks = submission(zip);
  const record = await rustCall('shop.assemble_checks', checks, zip);
  assert.ok(record.cover_b64);
  assert.deepEqual(record, await rustCall('shop.assemble_checks', { ...checks, package_b64: b64(zip) }));
  const claim = { bytes: zip.length, sha256: checks.row.package_sha256 };
  await rustCall('shop.verify_package_bytes', claim, zip);
  await assert.rejects(() => rustCall('shop.verify_package_bytes', claim, zip.slice(1)), /does not match its checksum/);
  await assert.rejects(() => rustCall('shop.read_package', book, new Uint8Array(0)), /readable zip/);
});

test('a package near the 100 MB limit leaves room in the 2 GB Neon gives a function', async () => {
  const zip = bigBook(randomBytes(96 * MB));
  const checks = submission(zip);
  await rustCall('shop.verify_package_bytes', { bytes: zip.length, sha256: checks.row.package_sha256 }, zip);
  await rustCall('shop.package_needs', book, zip);
  await rustCall('shop.fingerprint', book, zip);
  await rustCall('shop.assemble_checks', checks, zip);
  // WebAssembly memory only grows, so this is the most any of the calls held.
  const held = (await loadRust()).memory.buffer.byteLength / MB;
  assert.ok(held < 300, `the rules held ${Math.round(held)} MB`);
});
