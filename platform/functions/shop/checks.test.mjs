import assert from 'node:assert/strict';
import { test } from 'node:test';
import { strToU8, zipSync } from 'fflate';
import UPNG from 'upng-js';
import {
  Rejected, aiFlags, cleanDeclarations, dhash, duplicateFlags, findDuplicates, fingerprint, hamming, parseAiReply,
  readPackage, riskOf, sellerFlags,
} from './checks.mjs';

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

test('declarations must cover rights, AI use and sources', () => {
  assert.throws(() => cleanDeclarations({ ...declared, owns_rights: false }), Rejected);
  assert.throws(() => cleanDeclarations({ ...declared, ai_use: 'maybe' }), Rejected);
  assert.throws(() => cleanDeclarations({ ...declared, ai_use: 'assisted', ai_details: '' }), Rejected);
  assert.throws(() => cleanDeclarations({ ...declared, accepts_terms: false }), Rejected);
  assert.equal(cleanDeclarations({ ...declared, ai_use: 'assisted', ai_details: 'Cover sketch upscaled' }).ai_use, 'assisted');
});

test('packages need a matching manifest, YAML and safe file types', () => {
  const item = { kind: 'scenario', item_id: 'fog-chapel' };
  assert.throws(() => readPackage(new Uint8Array([1, 2, 3]), item), /readable zip/);
  assert.throws(() => readPackage(zipSync({ 'a.yaml': strToU8('x: 1') }), item), /manifest/);
  assert.throws(() => readPackage(pack({ 'a.yaml': strToU8('x: 1') }, { kind: 'ruleset', item_id: 'x' }), item), /does not match/);
  assert.throws(() => readPackage(pack({ 'a.yaml': strToU8('x: 1'), 'run.sh': strToU8('rm') }), item), /\.sh are not allowed/);
  assert.throws(() => readPackage(pack({ 'notes.txt': strToU8('hi') }), item), /no scenario YAML/);
  const ok = readPackage(pack({ 'scenario.yaml': strToU8(PROSE), 'art/cover.png': png(5) }), item);
  assert.equal(ok.files.length, 2);
  assert.equal(ok.cover.path, 'art/cover.png');

  const rules = { kind: 'ruleset', item_id: 'fog-rules' };
  const book = JSON.stringify({ id: 'fog-rules', says: 'Roll a pool of fog dice and keep the highest when the lantern burns low.' });
  assert.throws(() => readPackage(pack({ 'fog-rules.yaml': strToU8('x: 1') }, { ...rules, main: 'fog-rules.yaml' }), rules), /rule set JSON/);
  const parsed = readPackage(pack({ 'fog-rules.json': strToU8(book) }, { ...rules, main: 'fog-rules.json' }), rules);
  assert.match(fingerprint(parsed).preview, /lantern burns low/);
});

test('copied text, files and images are caught; unrelated work is not', () => {
  const item = { kind: 'scenario', item_id: 'fog-chapel' };
  const original = fingerprint(readPackage(pack({ 'scenario.yaml': strToU8(PROSE), 'art/cover.png': png(5) }), item));
  const copy = fingerprint(readPackage(pack({ 'renamed.yaml': strToU8(PROSE.replaceAll('Vestry', 'Vestri')), 'art/cover.png': png(5) }), item));
  const other = fingerprint(readPackage(pack({
    'scenario.yaml': strToU8(Array.from({ length: 60 }, (_, i) => `  - Brass engines grind beneath market ${i} as couriers argue about stolen ledgers and rain.`).join('\n')),
    'art/cover.png': png(41),
  }), item));
  assert.ok(original.minhash && original.images.length === 1);

  const dupes = findDuplicates(copy, [{ source: 'catalog', key: 'scenario:vestry', title: 'Vestry Lamp', fingerprint: original }]);
  assert.equal(dupes.length, 1);
  assert.ok(dupes[0].text_similarity >= 0.25, `similarity ${dupes[0].text_similarity}`);
  assert.deepEqual(dupes[0].same_files, ['art/cover.png']);
  assert.equal(riskOf(duplicateFlags(dupes)), 'high');

  assert.deepEqual(findDuplicates(other, [{ source: 'catalog', key: 'k', title: 'Vestry Lamp', fingerprint: original }]), []);
});

test('image hashes survive re-encoding but separate different pictures', () => {
  const a = dhash({ ext: 'png', data: png(5) });
  const b = dhash({ ext: 'png', data: png(41) });
  assert.match(a, /^[0-9a-f]{16}$/);
  assert.equal(hamming(a, a), 0);
  assert.ok(hamming(a, b) > 6);
});

test('new sellers, AI notes and undeclared AI raise the right flags', () => {
  const now = Date.parse('2026-12-10T00:00:00Z');
  const fresh = sellerFlags({ created_at: '2026-12-08T00:00:00Z', approved: 0, rejected: 1, reports: 0 }, now);
  assert.equal(fresh.days, 2);
  assert.deepEqual(fresh.flags.map((f) => f.code), ['new_account', 'first_listing', 'past_rejections']);
  assert.equal(riskOf(fresh.flags), 'medium');

  const ai = parseAiReply('```json\n{"summary":"x","originality":"likely_copied","known_ip":["Warhammer"],"ai_generated":"high","quality":1,"red_flags":["Rules text pasted"],"recommendation":"reject"}\n```');
  const codes = aiFlags(ai, { ai_use: 'none' }).map((f) => f.code);
  assert.deepEqual(codes, ['ai_copied', 'known_ip', 'undeclared_ai', 'low_quality', 'ai_red_flag']);
  assert.equal(aiFlags({ error: 'down' }, declared)[0].code, 'ai_unavailable');
  assert.equal(parseAiReply([{ type: 'text', text: '{"originality":"bogus","quality":9}' }]).originality, 'unclear');
  assert.equal(riskOf([{ level: 'info' }]), 'low');
});
