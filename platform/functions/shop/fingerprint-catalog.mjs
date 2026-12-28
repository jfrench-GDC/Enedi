// Loads fingerprints of the shipped catalog into catalog_fingerprints so the
// store flags uploads that copy built-in scenarios, rule sets or art.
//   DATABASE_URL=<owner connection string> node fingerprint-catalog.mjs [engine dir]
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';
import pg from 'pg';
import { b64, rustCall } from './rust.mjs';

const ALLOWED = new Set(['yaml', 'yml', 'json', 'md', 'txt', 'png', 'jpg', 'jpeg', 'webp', 'gif', 'ogg', 'mp3', 'wav', 'm4a', 'aac', 'flac', 'webm']);

const root = resolve(process.argv[2] ?? new URL('../../../engine', import.meta.url).pathname);
const scenarios = join(root, 'scenarios');
const rulesets = join(root, 'rulesets');
const ext = (p) => (p.match(/\.([a-z0-9]+)$/i)?.[1] ?? '').toLowerCase();

function walk(dir, prefix, out) {
  for (const name of readdirSync(dir)) {
    if (name.startsWith('.')) continue;
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walk(path, `${prefix}${name}/`, out);
    else if (ALLOWED.has(ext(name))) out.push({ path: `${prefix}${name}`, data: new Uint8Array(readFileSync(path)), ext: ext(name) });
  }
  return out;
}

const items = [];
for (const name of readdirSync(scenarios)) {
  if (!/\.ya?ml$/.test(name)) continue;
  const stem = name.replace(/\.ya?ml$/, '');
  const text = readFileSync(join(scenarios, name), 'utf8');
  const title = text.match(/^title:\s*["']?(.+?)["']?\s*$/m)?.[1] ?? stem;
  const files = [{ path: name, data: new Uint8Array(Buffer.from(text)), ext: 'yaml' }];
  for (const side of readdirSync(scenarios)) {
    if (side.startsWith(`${stem}.`) && side !== name && statSync(join(scenarios, side)).isDirectory()) walk(join(scenarios, side), `${side}/`, files);
  }
  items.push({ key: `scenario:${stem}`, title, files });
}
for (const name of readdirSync(rulesets)) {
  if (!name.endsWith('.json')) continue;
  const data = new Uint8Array(readFileSync(join(rulesets, name)));
  items.push({ key: `ruleset:${name.replace(/\.json$/, '')}`, title: name.replace(/\.json$/, ''), files: [{ path: name, data, ext: 'json' }] });
}
for (const shelf of ['library.art', 'library.icons']) {
  const dir = join(scenarios, shelf);
  try {
    items.push({ key: `art:${shelf}`, title: `Built-in ${shelf.replace('library.', '')}`, files: walk(dir, `${shelf}/`, []) });
  } catch {}
}

const pool = new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 2 });
for (const item of items) {
  const fp = await rustCall('shop.fingerprint_files', {
    files: item.files.map((f) => ({ path: f.path, ext: f.ext, data_b64: b64(f.data) })),
  });
  delete fp.preview;
  await pool.query(
    `insert into catalog_fingerprints (item_key, title, fingerprint, updated_at) values ($1, $2, $3, now())
     on conflict (item_key) do update set title = excluded.title, fingerprint = excluded.fingerprint, updated_at = now()`,
    [item.key, item.title, fp],
  );
  console.log(`${item.key}: ${fp.files.length} files, ${fp.images.length} images, ${fp.words} words`);
}
await pool.end();
