// Pure helpers for store submissions: package reading, fingerprints,
// duplicate detection, declaration rules and risk scoring.
import { createHash } from 'node:crypto';
import { unzipSync, strFromU8 } from 'fflate';
import UPNG from 'upng-js';
import jpeg from 'jpeg-js';

export const MAX_PACKAGE_BYTES = 100 * 1024 * 1024;
const MAX_UNPACKED_BYTES = 300 * 1024 * 1024;
const MAX_FILES = 2000;
const TEXT = new Set(['yaml', 'yml', 'json', 'md', 'txt']);
const IMAGES = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif']);
const AUDIO = new Set(['ogg', 'mp3', 'wav', 'm4a', 'aac', 'flac', 'webm']);
export const ALLOWED = new Set([...TEXT, ...IMAGES, ...AUDIO]);
export const KINDS = new Set(['scenario', 'ruleset']);
export const AI_USE = new Set(['none', 'assisted', 'generated']);

export class Rejected extends Error {}

export const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex');
const ext = (path) => (path.match(/\.([a-z0-9]+)$/i)?.[1] ?? '').toLowerCase();

// Seller-facing declaration rules. Returns the cleaned declarations or throws Rejected.
export function cleanDeclarations(d = {}) {
  const out = {
    owns_rights: d.owns_rights === true,
    ai_use: String(d.ai_use ?? ''),
    ai_details: String(d.ai_details ?? '').trim().slice(0, 2000),
    sources: String(d.sources ?? '').trim().slice(0, 4000),
    credits_sources: d.credits_sources === true,
    accepts_terms: d.accepts_terms === true,
  };
  if (!out.owns_rights) throw new Rejected('Confirm you made this work or hold the rights to sell it.');
  if (!AI_USE.has(out.ai_use)) throw new Rejected('Say whether AI tools were used.');
  if (out.ai_use !== 'none' && out.ai_details.length < 10) throw new Rejected('Describe how AI tools were used.');
  if (!out.credits_sources) throw new Rejected('Confirm third-party material is credited under Sources.');
  if (!out.accepts_terms) throw new Rejected('Accept the store content rules.');
  return out;
}

export function cleanCredits(c = {}) {
  const pick = (k) => String(c[k] ?? '').trim().slice(0, 200);
  return { designer: pick('designer'), author: pick('author'), publisher: pick('publisher'), developer: pick('developer') };
}

// Opens an uploaded package. Throws Rejected for anything a seller must fix.
export function readPackage(bytes, { kind, item_id }) {
  let sizes = 0;
  let count = 0;
  let entries;
  try {
    entries = unzipSync(bytes, {
      filter(f) {
        count += 1;
        sizes += f.originalSize;
        if (count > MAX_FILES) throw new Rejected(`Packages hold at most ${MAX_FILES} files.`);
        if (sizes > MAX_UNPACKED_BYTES) throw new Rejected('The package is too large once unpacked.');
        return !f.name.endsWith('/');
      },
    });
  } catch (err) {
    if (err instanceof Rejected) throw err;
    throw new Rejected('The package is not a readable zip file.');
  }
  const manifestBytes = entries['enedi.json'];
  if (!manifestBytes) throw new Rejected('The package has no enedi.json manifest.');
  let manifest;
  try {
    manifest = JSON.parse(strFromU8(manifestBytes));
  } catch {
    throw new Rejected('enedi.json is not valid JSON.');
  }
  if (manifest.kind !== kind || manifest.item_id !== item_id) {
    throw new Rejected('The package does not match the item being submitted.');
  }
  const files = [];
  for (const [path, data] of Object.entries(entries)) {
    if (path === 'enedi.json') continue;
    if (path.startsWith('/') || path.split('/').some((p) => p === '..' || p === '')) {
      throw new Rejected(`Unsafe path in package: ${path}`);
    }
    const e = ext(path);
    if (!ALLOWED.has(e)) throw new Rejected(`Files of type .${e || '(none)'} are not allowed (${path}).`);
    files.push({ path, data, ext: e });
  }
  const main = files.find((f) => f.path === manifest.main && !f.path.includes('/'));
  const mainExt = kind === 'scenario' ? ['yaml', 'yml'] : ['json'];
  if (!main || !mainExt.includes(main.ext)) {
    throw new Rejected(kind === 'scenario' ? 'The package has no scenario YAML.' : 'The package has no rule set JSON.');
  }
  const cover = typeof manifest.cover === 'string' ? files.find((f) => f.path === manifest.cover) : undefined;
  return { manifest, files, cover };
}

// --- Fingerprints -------------------------------------------------------------

const PERMS = 64;
function fnv(str, seed) {
  let h = (0x811c9dc5 ^ seed) >>> 0;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h;
}

export function words(text) {
  return text.toLowerCase().normalize('NFKD').replace(/[^a-z0-9\s]+/g, ' ').split(/\s+/).filter((w) => w.length > 1);
}

// Prose only: YAML keys and short tokens are shared by every scenario.
export function proseOf(text, extension) {
  if (extension === 'json') {
    const out = [];
    const walk = (v) => {
      if (typeof v === 'string') {
        if (v.split(/\s+/).length >= 4) out.push(v);
      } else if (Array.isArray(v)) v.forEach(walk);
      else if (v && typeof v === 'object') Object.values(v).forEach(walk);
    };
    try {
      walk(JSON.parse(text));
    } catch {
      return '';
    }
    return out.join('\n');
  }
  if (extension !== 'yaml' && extension !== 'yml') return text;
  return text
    .split('\n')
    .map((line) => line.replace(/^\s*(-\s+)?[A-Za-z_][\w-]*:\s*/, '').replace(/^\s*-\s+/, ''))
    .filter((line) => line.split(/\s+/).length >= 4)
    .join('\n');
}

export function minhash(tokens, k = 3) {
  if (tokens.length < k + 10) return null;
  const sig = new Array(PERMS).fill(0xffffffff);
  for (let i = 0; i + k <= tokens.length; i++) {
    const shingle = tokens.slice(i, i + k).join(' ');
    for (let p = 0; p < PERMS; p++) {
      const h = fnv(shingle, p * 0x9e3779b1);
      if (h < sig[p]) sig[p] = h;
    }
  }
  return sig;
}

export function similarity(a, b) {
  if (!a || !b || a.length !== b.length) return 0;
  let same = 0;
  for (let i = 0; i < a.length; i++) if (a[i] === b[i]) same++;
  return same / a.length;
}

function decodeImage(file) {
  if (file.ext === 'png') {
    const img = UPNG.decode(file.data.buffer.slice(file.data.byteOffset, file.data.byteOffset + file.data.byteLength));
    return { width: img.width, height: img.height, rgba: new Uint8Array(UPNG.toRGBA8(img)[0]) };
  }
  if (file.ext === 'jpg' || file.ext === 'jpeg') {
    const img = jpeg.decode(file.data, { useTArray: true, maxMemoryUsageInMB: 512, formatAsRGBA: true });
    return { width: img.width, height: img.height, rgba: img.data };
  }
  return null;
}

// 64-bit difference hash as 16 hex chars; null when the format can't be decoded here.
export function dhash(file) {
  let img;
  try {
    img = decodeImage(file);
  } catch {
    return null;
  }
  if (!img || img.width < 9 || img.height < 8) return null;
  const cells = new Float64Array(9 * 8);
  for (let cy = 0; cy < 8; cy++) {
    const y0 = Math.floor((cy * img.height) / 8);
    const y1 = Math.max(y0 + 1, Math.floor(((cy + 1) * img.height) / 8));
    for (let cx = 0; cx < 9; cx++) {
      const x0 = Math.floor((cx * img.width) / 9);
      const x1 = Math.max(x0 + 1, Math.floor(((cx + 1) * img.width) / 9));
      const stepY = Math.max(1, Math.floor((y1 - y0) / 16));
      const stepX = Math.max(1, Math.floor((x1 - x0) / 16));
      let sum = 0;
      let n = 0;
      for (let y = y0; y < y1; y += stepY) {
        for (let x = x0; x < x1; x += stepX) {
          const i = (y * img.width + x) * 4;
          sum += 0.299 * img.rgba[i] + 0.587 * img.rgba[i + 1] + 0.114 * img.rgba[i + 2];
          n++;
        }
      }
      cells[cy * 9 + cx] = sum / n;
    }
  }
  let bits = 0n;
  for (let y = 0; y < 8; y++) {
    for (let x = 0; x < 8; x++) bits = (bits << 1n) | (cells[y * 9 + x] > cells[y * 9 + x + 1] ? 1n : 0n);
  }
  return bits.toString(16).padStart(16, '0');
}

export function hamming(a, b) {
  let x = BigInt(`0x${a}`) ^ BigInt(`0x${b}`);
  let n = 0;
  while (x) {
    n += Number(x & 1n);
    x >>= 1n;
  }
  return n;
}

const IGNORED_SMALL_FILE = 256;

export function fingerprint(pkg) {
  const files = [];
  const images = [];
  let prose = '';
  for (const f of pkg.files) {
    const hash = sha256(f.data);
    files.push({ path: f.path, sha256: hash, bytes: f.data.byteLength });
    if (IMAGES.has(f.ext)) {
      const h = dhash(f);
      if (h) images.push({ path: f.path, dhash: h });
    } else if (TEXT.has(f.ext)) {
      prose += `${proseOf(strFromU8(f.data), f.ext)}\n`;
    }
  }
  const tokens = words(prose);
  return {
    files,
    images,
    minhash: minhash(tokens),
    words: tokens.length,
    preview: prose.slice(0, 8000),
  };
}

// Compare one fingerprint against others ({ key, title, owner?, fingerprint }).
export function findDuplicates(fp, others) {
  const out = [];
  const mine = new Map(fp.files.filter((f) => f.bytes >= IGNORED_SMALL_FILE).map((f) => [f.sha256, f.path]));
  for (const other of others) {
    const o = other.fingerprint ?? {};
    const sameFiles = (o.files ?? []).filter((f) => mine.has(f.sha256)).map((f) => mine.get(f.sha256));
    const sameImages = [];
    for (const a of fp.images) {
      for (const b of o.images ?? []) {
        if (hamming(a.dhash, b.dhash) <= 6) {
          sameImages.push(a.path);
          break;
        }
      }
    }
    const text = similarity(fp.minhash, o.minhash);
    if (sameFiles.length || sameImages.length || text >= 0.25) {
      out.push({
        source: other.source,
        key: other.key,
        title: other.title,
        same_files: [...new Set(sameFiles)].slice(0, 20),
        similar_images: [...new Set(sameImages)].slice(0, 20),
        text_similarity: Math.round(text * 100) / 100,
      });
    }
  }
  return out.sort((a, b) => b.text_similarity - a.text_similarity || b.same_files.length - a.same_files.length);
}

const DAY = 24 * 60 * 60 * 1000;

export function sellerFlags(seller, now = Date.now()) {
  const flags = [];
  const days = Math.floor((now - new Date(seller.created_at).getTime()) / DAY);
  if (days < 14) flags.push({ level: 'medium', code: 'new_account', message: `Account is ${days} day${days === 1 ? '' : 's'} old.` });
  if (!seller.approved) flags.push({ level: 'info', code: 'first_listing', message: 'No approved listings yet.' });
  if (seller.rejected) flags.push({ level: 'medium', code: 'past_rejections', message: `${seller.rejected} earlier submission(s) rejected or removed.` });
  if (seller.reports) flags.push({ level: 'medium', code: 'past_reports', message: `${seller.reports} player report(s) on their listings.` });
  return { days, flags };
}

export function duplicateFlags(dupes) {
  const flags = [];
  for (const d of dupes) {
    const where = d.source === 'catalog' ? `the built-in catalog (${d.title})` : `another seller's submission "${d.title}"`;
    if (d.text_similarity >= 0.5) flags.push({ level: 'high', code: 'copied_text', message: `Text closely matches ${where} (${Math.round(d.text_similarity * 100)}%).` });
    else if (d.text_similarity >= 0.25) flags.push({ level: 'medium', code: 'similar_text', message: `Text overlaps ${where} (${Math.round(d.text_similarity * 100)}%).` });
    if (d.same_files.length) flags.push({ level: 'high', code: 'same_files', message: `${d.same_files.length} file(s) identical to ${where}.` });
    if (d.similar_images.length) flags.push({ level: 'high', code: 'same_images', message: `${d.similar_images.length} image(s) look like ${where}.` });
  }
  return flags;
}

export function aiFlags(ai, declarations) {
  if (!ai || ai.error) return [{ level: 'info', code: 'ai_unavailable', message: 'AI review notes unavailable; review by hand.' }];
  const flags = [];
  if (ai.originality === 'likely_copied') flags.push({ level: 'high', code: 'ai_copied', message: 'AI review thinks this copies existing published work.' });
  else if (ai.originality === 'derivative') flags.push({ level: 'medium', code: 'ai_derivative', message: 'AI review thinks this is derivative of existing work.' });
  if ((ai.known_ip ?? []).length) flags.push({ level: 'high', code: 'known_ip', message: `Mentions protected IP: ${ai.known_ip.slice(0, 5).join(', ')}.` });
  if (ai.ai_generated === 'high' && declarations.ai_use === 'none') {
    flags.push({ level: 'high', code: 'undeclared_ai', message: 'Reads as AI-generated but the seller declared no AI use.' });
  } else if (ai.ai_generated === 'high') {
    flags.push({ level: 'medium', code: 'ai_generated', message: 'Reads as largely AI-generated.' });
  }
  if (typeof ai.quality === 'number' && ai.quality <= 2) flags.push({ level: 'medium', code: 'low_quality', message: `Quality rated ${ai.quality}/5.` });
  for (const r of (ai.red_flags ?? []).slice(0, 5)) flags.push({ level: 'medium', code: 'ai_red_flag', message: String(r).slice(0, 300) });
  return flags;
}

export function riskOf(flags) {
  if (flags.some((f) => f.level === 'high')) return 'high';
  if (flags.some((f) => f.level === 'medium')) return 'medium';
  return 'low';
}

export const AI_PROMPT = `You review community uploads for a tabletop RPG store. Sellers upload scenarios (adventures) or rule sets as YAML.
Your notes help a human moderator; you never decide alone. Watch for: copyrighted or trademarked settings, characters and rules text
(e.g. D&D, Warhammer, Call of Cthulhu, Pathfinder, Star Wars, Tolkien, published modules), content lifted from other works,
low-effort or incoherent AI-generated filler ("slop"), and broken or empty content. Original homages using generic fantasy tropes are fine.
Reply with JSON only: {"summary": string (2 sentences), "originality": "original"|"derivative"|"likely_copied"|"unclear",
"known_ip": string[] (protected names/works it uses), "ai_generated": "low"|"medium"|"high", "quality": 1-5,
"red_flags": string[] (short), "recommendation": "approve"|"review"|"reject"}`;

export function parseAiReply(content) {
  const text = Array.isArray(content) ? content.map((c) => c.text ?? '').join('') : String(content ?? '');
  const json = text.slice(text.indexOf('{'), text.lastIndexOf('}') + 1);
  const raw = JSON.parse(json);
  const oneOf = (v, set, d) => (set.includes(v) ? v : d);
  return {
    summary: String(raw.summary ?? '').slice(0, 800),
    originality: oneOf(raw.originality, ['original', 'derivative', 'likely_copied', 'unclear'], 'unclear'),
    known_ip: (Array.isArray(raw.known_ip) ? raw.known_ip : []).map(String).slice(0, 10),
    ai_generated: oneOf(raw.ai_generated, ['low', 'medium', 'high'], 'medium'),
    quality: Math.min(5, Math.max(1, Math.round(Number(raw.quality) || 3))),
    red_flags: (Array.isArray(raw.red_flags) ? raw.red_flags : []).map(String).slice(0, 8),
    recommendation: oneOf(raw.recommendation, ['approve', 'review', 'reject'], 'review'),
  };
}
