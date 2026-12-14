// Holds the web player's dice (dmcore/web/dice.js) to the fixture Studio's renderer is also
// held to. Run: node prototype/tests/js/dice_golden.test.mjs
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";

const here = dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const D = require(join(here, "../../dmcore/web/dice.js"));
const golden = JSON.parse(readFileSync(join(here, "../fixtures/dice-golden.json"), "utf8"));

const r2 = (x) => Math.round(x * 100) / 100;
const pts = (list) => list.map((p) => [r2(p[0]), r2(p[1])]);
const q3 = (x) => Math.round(x * 1000) / 1000;
const rgba = (c) => c.map(q3);

function ours() {
  const geometry = {}, wear = {}, engraving = {}, paint = {};
  for (const name of ["d4", "d6", "d8", "d10", "d12", "d20"]) {
    geometry[name] = {};
    for (const plant of [0, 0.5, 1]) {
      const body = D.model(name, plant);
      geometry[name][String(plant)] = {
        outline: pts(body.outline),
        reading: pts([body.reading]),
        facets: body.facets.map((f) => ({ reading: f.reading, pts: pts(f.pts) })),
      };
    }
    const body = D.model(name, 1);
    const face = body.facets.find((f) => f.reading).pts;
    wear[name] = {
      crack: D.crack(face).map(pts),
      thorns: D.thorns(face).map((l) => l.length),
      specks: pts(D.specks(face, 22)),
      burst: D.burstRays(face, body.reading).map(([a, b]) => pts([a, b])),
    };
  }
  const cream = [0.91, 0.86, 0.78, 1], navy = [0.11, 0.16, 0.22, 0.9];
  for (const key of Object.keys(D.PATTERNS)) {
    const body = D.model("d20", 1);
    engraving[key] = body.facets.map((f) => {
      const cut = D.engrave(f, key);
      return {
        lines: cut.lines.length,
        dots: cut.dots.length,
        first: cut.lines.length ? pts([cut.lines[0][0], cut.lines[0][1]]) : null,
        weight: r2(cut.weight),
        ruled: D.ruledFace(f, key).length,
        tone: rgba(D.tone(cream, navy, f)),
      };
    });
  }
  for (const spend of ["open", "partial", "spending", "spent"]) {
    const p = D.swatches(spend);
    paint[spend] = {
      fill: p.fill, rim: p.rim, caption: p.caption, caption_tint: p.caption_tint,
      content_opacity: r2(p.content_opacity), burst: p.burst,
    };
  }
  return { geometry, wear, engraving, paint };
}

const off = [];
function close(path, a, b) {
  if (typeof a === "number" && typeof b === "number") {
    if (Math.abs(a - b) > 0.06) off.push(`${path}: ${a} vs ${b}`);
  } else if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) { off.push(`${path}: ${a.length} items vs ${b.length}`); return; }
    a.forEach((x, i) => close(`${path}[${i}]`, x, b[i]));
  } else if (a && b && typeof a === "object" && typeof b === "object") {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
      if (!(k in a) || !(k in b)) off.push(`${path}.${k}: missing on one side`);
      else close(`${path}.${k}`, a[k], b[k]);
    }
  } else if (a !== b) off.push(`${path}: ${JSON.stringify(a)} vs ${JSON.stringify(b)}`);
}

close("$", ours(), golden);
assert.equal(off.length, 0, `web dice drifted from the fixture Studio also checks:\n${off.slice(0, 12).join("\n")}`);

// The drawing itself: one reading face, states and patterns change the markup.
const markup = (o) => D.svg(o);
assert.ok(markup({ sides: 20 }).includes("<svg"));
assert.notEqual(markup({ sides: 20, wear: "cracked" }), markup({ sides: 20 }));
assert.notEqual(markup({ sides: 20, pattern: "bone" }), markup({ sides: 20, pattern: "solid" }));
assert.ok(markup({ sides: 4, content: D.faceContent({ Brawn: 1 }) }).includes('class="face"'));
assert.ok(markup({ sides: 20, content: D.faceContent(17) }).includes(">17<"));
assert.equal(D.parsePattern("sparkles"), "solid");
assert.equal(D.faceWear({ does: "curse-blank" }), "cursed");
assert.equal(D.faceWear({ does: "damage-face:Brawn" }), "cracked");
assert.equal(D.faceWear({ does: "damage-face:Vision" }), "dulled");
assert.equal(D.faceWear({ does: "d20-1" }), "none");
console.log("web dice match the fixture");
