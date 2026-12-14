/* DMDice — rollable dice, in three layers (the same three Studio draws with, in studio/src/dice):
 *
 *   geometry    the solid: vertices, faces, orientation, the reading face
 *   appearance  ink, fill, rim, engraving (pattern), wear (cracked / dulled / cursed), spend
 *   content     what is printed on the reading face: a number, a Fate mark, attribute marks
 *
 * The engine settles the result first; the renderer only turns the die toward it. Studio and
 * this file are held to one fixture (prototype/tests/fixtures/dice-golden.json), so a change
 * to either one fails until the other agrees. Everything is drawn in a 100x100 box.
 */
(function (root) {
  "use strict";

  // ---- geometry -----------------------------------------------------------------------
  const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
  const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
  const mul = (a, s) => [a[0] * s, a[1] * s, a[2] * s];
  const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const norm = (a) => Math.sqrt(dot(a, a));
  const unit = (a) => mul(a, 1 / Math.max(norm(a), 1e-12));
  const mean = (vs) => mul(vs.reduce(add, [0, 0, 0]), 1 / vs.length);

  const qmul = (a, b) => [
    a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
    a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
    a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
    a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
  ];
  const qaxis = (axis, angle) => {
    const a = mul(unit(axis), Math.sin(angle / 2));
    return [Math.cos(angle / 2), a[0], a[1], a[2]];
  };
  const rot = (q, v) => qmul(qmul(q, [0, v[0], v[1], v[2]]), [q[0], -q[1], -q[2], -q[3]]).slice(1);
  const qnorm = (q) => {
    const n = Math.sqrt(q.reduce((s, x) => s + x * x, 0));
    return q.map((x) => x / n);
  };
  function align(a, b) {
    const d = dot(a, b);
    if (d < -0.99999) return qaxis(cross(a, Math.abs(a[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]), Math.PI);
    const c = cross(a, b);
    return qnorm([1 + d, c[0], c[1], c[2]]);
  }
  function slerp(a, b, t) {
    let d = a.reduce((s, x, i) => s + x * b[i], 0);
    if (d < 0) { b = b.map((x) => -x); d = -d; }
    const blend = (x, y) => a.map((v, i) => v * x + b[i] * y);
    if (d > 0.9995) return qnorm(blend(1 - t, t));
    const theta = Math.acos(Math.min(1, d));
    return blend(Math.sin((1 - t) * theta) / Math.sin(theta), Math.sin(t * theta) / Math.sin(theta));
  }

  // Every face of the convex solid with these corners: each plane through three corners that
  // has all the others on one side, with the corners lying on it gathered in order.
  function hull(v) {
    const seen = new Set();
    const out = [];
    for (let i = 0; i < v.length; i++) for (let j = i + 1; j < v.length; j++) for (let k = j + 1; k < v.length; k++) {
      const raw = cross(sub(v[j], v[i]), sub(v[k], v[i]));
      if (norm(raw) < 1e-6) continue;
      let n = unit(raw);
      const ds = v.map((x) => dot(n, sub(x, v[i])));
      const above = ds.some((d) => d > 1e-5);
      if (above && ds.some((d) => d < -1e-5)) continue;
      if (above) n = mul(n, -1);
      const ids = [];
      ds.forEach((d, l) => { if (Math.abs(d) < 1e-5) ids.push(l); });
      const key = ids.join(",");
      if (seen.has(key)) continue;
      seen.add(key);
      const c = mean(ids.map((q) => v[q]));
      const u = unit(sub(v[ids[0]], c));
      const w = cross(n, u);
      const angle = (q) => { const d = sub(v[q], c); return Math.atan2(dot(d, w), dot(d, u)); };
      ids.sort((a, b) => angle(a) - angle(b));
      out.push({ ids, n, c });
    }
    return out;
  }
  function mesh(v) {
    const c = mean(v);
    v = v.map((x) => sub(x, c));
    const far = Math.max(...v.map(norm));
    v = v.map((x) => mul(x, 1 / far));
    return { v, faces: hull(v) };
  }
  const dual = (m) => mesh(m.faces.map((f) => mul(f.n, 1 / dot(f.n, f.c))));

  let MESHES = null;
  function meshes() {
    if (MESHES) return MESHES;
    const phi = (1 + Math.sqrt(5)) / 2;
    const ico = [];
    for (const a of [-1, 1]) for (const b of [-phi, phi]) ico.push([0, a, b], [a, b, 0], [b, 0, a]);
    const cube = [];
    for (const x of [-1, 1]) for (const y of [-1, 1]) for (const z of [-1, 1]) cube.push([x, y, z]);
    // A pentagonal antiprism; its dual is the pentagonal trapezohedron (the d10).
    const anti = [];
    for (let j = 0; j < 5; j++) for (const z of [-1, 1]) {
      const t = 2 * Math.PI * j / 5 + (z > 0 ? Math.PI / 5 : 0);
      anti.push([Math.cos(t), Math.sin(t), z * 0.46]);
    }
    const icoMesh = mesh(ico);
    MESHES = [
      mesh([[1, 1, 1], [-1, -1, 1], [-1, 1, -1], [1, -1, -1]]),
      mesh(cube),
      mesh([[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]]),
      dual(mesh(anti)),
      dual(icoMesh),
      icoMesh,
    ];
    return MESHES;
  }

  // Odd side counts borrow the nearest real die; the number printed on the face is what counts.
  function family(sides) {
    sides = Number(sides) || 20;
    if (sides <= 2) return "coin";
    if (sides === 3 || sides === 6) return "d6";
    if (sides === 4) return "d4";
    if (sides === 5 || sides === 9 || sides === 10) return "d10";
    if (sides === 7 || sides === 8) return "d8";
    if (sides === 11 || sides === 12) return "d12";
    return "d20";
  }
  const FAMILY_INDEX = { d4: 0, d6: 1, d8: 2, d10: 3, d12: 4, d20: 5 };

  const centroid = (pts) => [
    pts.reduce((s, p) => s + p[0], 0) / Math.max(pts.length, 1),
    pts.reduce((s, p) => s + p[1], 0) / Math.max(pts.length, 1),
  ];
  const lerp2 = (a, b, t) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
  const polar = (cx, cy, r, deg) => [cx + r * Math.cos(deg * Math.PI / 180), cy + r * Math.sin(deg * Math.PI / 180)];
  function area(pts) {
    let sum = 0;
    for (let i = 0; i < pts.length; i++) {
      const a = pts[i], b = pts[(i + 1) % pts.length];
      sum += a[0] * b[1] - b[0] * a[1];
    }
    return Math.abs(sum / 2);
  }

  // Reading face to the camera with its longest corner pointing up (a kite's pole, a
  // triangle's tip; a cube stays square), turned a little so neighbouring faces show.
  function resting(fam, m, face) {
    const [yaw, pitch] = fam === "d20" ? [0.17, -0.12] : fam === "d4" ? [0.64, -0.43] : [0.30, -0.24];
    let flat = align(face.n, [0, 0, 1]);
    if (fam !== "d6") {
      let best = [-1, [0, 1]];
      for (const k of face.ids) {
        const d = rot(flat, sub(m.v[k], face.c));
        const len = Math.sqrt(d[0] * d[0] + d[1] * d[1]);
        if (len > best[0] + 1e-6) best = [len, [d[0], d[1]]];
      }
      const roll = Math.PI / 2 - Math.atan2(best[1][1], best[1][0]);
      flat = qmul(qaxis([0, 0, 1], roll), flat);
    }
    return qmul(qaxis([0, 1, 0], yaw), qmul(qaxis([1, 0, 0], pitch), flat));
  }

  function hull2d(points) {
    const pts = points.map((p) => p.slice()).sort((a, b) => a[0] - b[0] || a[1] - b[1]);
    const dedup = [];
    for (const p of pts) {
      const last = dedup[dedup.length - 1];
      if (last && Math.abs(last[0] - p[0]) < 1e-4 && Math.abs(last[1] - p[1]) < 1e-4) continue;
      dedup.push(p);
    }
    if (dedup.length < 3) return dedup;
    const turn = (o, a, b) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    const lower = [];
    for (const p of dedup) {
      while (lower.length >= 2 && turn(lower[lower.length - 2], lower[lower.length - 1], p) <= 1e-4) lower.pop();
      lower.push(p);
    }
    const upper = [];
    for (const p of dedup.slice().reverse()) {
      while (upper.length >= 2 && turn(upper[upper.length - 2], upper[upper.length - 1], p) <= 1e-4) upper.pop();
      upper.push(p);
    }
    lower.pop(); upper.pop();
    return lower.concat(upper);
  }

  function coin() {
    const rim = [];
    for (let k = 0; k < 28; k++) rim.push(polar(50, 50, 44, -90 + 360 / 28 * k));
    return { outline: rim, facets: [{ pts: rim, reading: true, bevel: false }], reading: [50, 50], ring: [[50, 50], 35] };
  }

  // plant 0 is in flight, the solid turned away from you; 1 is at rest, the reading face
  // square on. The reading face never changes in between.
  function model(fam, plant) {
    if (fam === "coin") return coin();
    const m = meshes()[FAMILY_INDEX[fam]];
    const reading = m.faces[0];
    const land = resting(fam, m, reading);
    const air = qmul(qaxis([0.7, 1.0, 0.35], 0.95), land);
    const q = slerp(air, land, Math.min(1, Math.max(0, plant)));
    const corners = m.v.map((v) => rot(q, v));
    const project = (v) => [50 + v[0] * 46, 50 - v[1] * 46];
    const facets = [];
    m.faces.forEach((face, index) => {
      if (rot(q, face.n)[2] <= 0.001) return;
      const pts = face.ids.map((k) => project(corners[k]));
      if (index !== 0 && area(pts) < 0.3) return;
      facets.push({ pts, reading: index === 0, bevel: index !== 0 });
    });
    const all = facets.flatMap((f) => f.pts);
    const at = centroid(facets.find((f) => f.reading).pts);
    return { outline: hull2d(all), facets, reading: at, ring: null };
  }

  function readingOffset(sides, plant, tile) {
    const [cx, cy] = model(family(sides), plant).reading;
    return [(cx - 50) / 100 * tile, (cy - 50) / 100 * tile];
  }

  // ---- appearance ---------------------------------------------------------------------
  const clamp = (x, lo, hi) => Math.min(hi, Math.max(lo, x));

  function parseColor(text) {
    if (Array.isArray(text)) return text.slice();
    const t = String(text || "").trim();
    let m = /^#([0-9a-f]{3})$/i.exec(t);
    if (m) return [...m[1]].map((h) => parseInt(h + h, 16) / 255).concat(1);
    m = /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(t);
    if (m) {
      const n = parseInt(m[1], 16);
      return [(n >> 16 & 255) / 255, (n >> 8 & 255) / 255, (n & 255) / 255, m[2] ? parseInt(m[2], 16) / 255 : 1];
    }
    m = /^rgba?\(([^)]+)\)$/i.exec(t);
    if (m) {
      const p = m[1].split(",").map((x) => parseFloat(x));
      return [p[0] / 255, p[1] / 255, p[2] / 255, p.length > 3 ? p[3] : 1];
    }
    return [0, 0, 0, 1];
  }
  const css = (c) => `rgba(${Math.round(c[0] * 255)},${Math.round(c[1] * 255)},${Math.round(c[2] * 255)},${+c[3].toFixed(3)})`;
  const withAlpha = (c, a) => [c[0], c[1], c[2], a];
  const mix = (a, b, t) => a.map((x, i) => x + (b[i] - x) * t);
  const hexColor = (hex, alpha) => withAlpha(parseColor(hex), alpha == null ? 1 : alpha);

  // Which engraving a die kind is cut with. Purely a look: it never touches the rules.
  const PATTERNS = {
    solid: { angles: [35], spacing: 1, weight: 1, stipple: false, ruled: false },
    gold: { angles: [35], spacing: 0.65, weight: 0.8, stipple: false, ruled: true },
    obsidian: { angles: [35, 125], spacing: 1.35, weight: 0.9, stipple: false, ruled: false },
    blood: { angles: [78], spacing: 0.85, weight: 1.2, stipple: false, ruled: false },
    bone: { angles: [], spacing: 1, weight: 1, stipple: true, ruled: false },
  };
  const parsePattern = (text) => {
    const key = String(text || "").trim().toLowerCase();
    return Object.prototype.hasOwnProperty.call(PATTERNS, key) ? key : "solid";
  };

  function tone(fill, stroke, facet) {
    if (facet.reading) return fill;
    const [cx, cy] = centroid(facet.pts);
    const toward = -(0.5 * (cx - 50) + 0.8 * (cy - 50)) / 55;
    const amount = clamp(0.24 - 0.2 * toward, 0.08, 0.46);
    const shaded = mix(fill, withAlpha(stroke, 1), amount);
    shaded[3] = fill[3];
    return shaded;
  }

  function inside(point, poly) {
    let hit = false;
    let j = poly.length - 1;
    for (let i = 0; i < poly.length; i++) {
      const a = poly[i], b = poly[j];
      if ((a[1] > point[1]) !== (b[1] > point[1]) &&
          point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0]) hit = !hit;
      j = i;
    }
    return hit;
  }
  function inradius(poly, c) {
    let best = Infinity;
    for (let i = 0; i < poly.length; i++) {
      const a = poly[i], b = poly[(i + 1) % poly.length];
      const dx = b[0] - a[0], dy = b[1] - a[1];
      const len = Math.max(Math.sqrt(dx * dx + dy * dy), 1e-3);
      best = Math.min(best, Math.abs((c[0] - a[0]) * dy - (c[1] - a[1]) * dx) / len);
    }
    return best;
  }

  // Parallel lines across a convex polygon at `degrees`, `spacing` apart.
  function ruling(pts, degrees, spacing) {
    if (pts.length < 3) return [];
    const angle = degrees * Math.PI / 180;
    const dir = [Math.cos(angle), Math.sin(angle)];
    const across = [-dir[1], dir[0]];
    const along = (p, axis) => p[0] * axis[0] + p[1] * axis[1];
    const lo = Math.min(...pts.map((p) => along(p, across)));
    const hi = Math.max(...pts.map((p) => along(p, across)));
    const out = [];
    for (let at = lo + spacing * 0.5; at < hi; at += spacing) {
      const hits = [];
      for (let i = 0; i < pts.length; i++) {
        const p = pts[i], q = pts[(i + 1) % pts.length];
        const sp = along(p, across), sq = along(q, across);
        if ((sp - at) * (sq - at) < 0) hits.push(lerp2(p, q, (at - sp) / (sq - sp)));
      }
      if (hits.length >= 2) {
        hits.sort((a, b) => along(a, dir) - along(b, dir));
        out.push([hits[0], hits[hits.length - 1]]);
      }
    }
    return out;
  }
  // Stipple a polygon on a staggered grid, `spacing` apart.
  function stipple(pts, spacing) {
    const lo = [Infinity, Infinity], hi = [-Infinity, -Infinity];
    for (const p of pts) for (let a = 0; a < 2; a++) { lo[a] = Math.min(lo[a], p[a]); hi[a] = Math.max(hi[a], p[a]); }
    const out = [];
    let row = 0;
    for (let y = lo[1] + spacing * 0.5; y < hi[1]; y += spacing * 0.85) {
      for (let x = lo[0] + spacing * (row % 2 === 0 ? 0.5 : 1); x < hi[0]; x += spacing) {
        if (inside([x, y], pts)) out.push([x, y]);
      }
      row += 1;
    }
    return out;
  }
  // What is cut into a face away from you, denser where it turns from the light.
  function engrave(facet, pattern) {
    if (facet.reading || facet.pts.length < 3) return { lines: [], dots: [], weight: 0 };
    const [cx, cy] = centroid(facet.pts);
    const light = -(0.5 * (cx - 50) + 0.8 * (cy - 50)) / 55;
    const base = light > 0.3 ? 4.6 : light > -0.2 ? 3.4 : 2.6;
    const cut = PATTERNS[parsePattern(pattern)];
    const spacing = base * cut.spacing;
    if (cut.stipple) return { lines: [], dots: stipple(facet.pts, spacing * 0.9), weight: 1 };
    const lines = cut.angles.flatMap((angle) => ruling(facet.pts, angle, spacing));
    return { lines, dots: [], weight: cut.weight };
  }
  function ruledFace(facet, pattern) {
    if (!facet.reading || !PATTERNS[parsePattern(pattern)].ruled) return [];
    return ruling(facet.pts, 35, 5.2);
  }

  // A fracture from one edge of the face to another, with a branch.
  function crack(face) {
    const n = face.length;
    const start = lerp2(face[0], face[1], 0.62);
    const k = Math.floor(n / 2);
    const end = lerp2(face[k], face[(k + 1) % n], 0.5);
    const along = [end[0] - start[0], end[1] - start[1]];
    const len = Math.max(Math.sqrt(along[0] * along[0] + along[1] * along[1]), 1e-3);
    const side = [-along[1] / len * 3.2, along[0] / len * 3.2];
    const p = (t, kink) => {
      const q = lerp2(start, end, t);
      return [q[0] + side[0] * kink, q[1] + side[1] * kink];
    };
    const main = [start, p(0.22, 1.0), p(0.42, -1.0), p(0.62, 1.2), p(0.8, -0.8), end];
    const from = p(0.42, -1.0);
    const target = lerp2(face[n - 1], face[0], 0.5);
    return [main, [from, lerp2(from, target, 0.5), lerp2(from, target, 0.92)]];
  }
  // Specks scattered over the face, the same every time for the same face.
  function specks(face, count) {
    const lo = [Infinity, Infinity], hi = [-Infinity, -Infinity];
    for (const p of face) for (let a = 0; a < 2; a++) { lo[a] = Math.min(lo[a], p[a]); hi[a] = Math.max(hi[a], p[a]); }
    let state = 0x9E3779B9 >>> 0;
    const next = () => {
      state = (state ^ (state << 13)) >>> 0;
      state = (state ^ (state >>> 17)) >>> 0;
      state = (state ^ (state << 5)) >>> 0;
      return (state % 10000) / 10000;
    };
    const out = [];
    let tries = 0;
    while (out.length < count && tries < count * 40) {
      tries += 1;
      const point = [lo[0] + (hi[0] - lo[0]) * next(), lo[1] + (hi[1] - lo[1]) * next()];
      if (inside(point, face)) out.push(point);
    }
    return out;
  }
  // Thorns leaning in from every edge of the face: zig-zag lines, one per edge.
  function thorns(face) {
    const c = centroid(face);
    const n = face.length;
    const out = [];
    for (let i = 0; i < n; i++) {
      const a = face[i], b = face[(i + 1) % n];
      const line = [a];
      const spikes = 4;
      for (let k = 0; k < spikes; k++) {
        const base = lerp2(a, b, (k + 0.5) / spikes);
        const tip = lerp2(base, c, 0.2);
        const lean = lerp2(a, b, (k + 0.85) / spikes);
        line.push(base, lerp2(tip, lean, 0.25), lerp2(base, b, 0.18));
      }
      line.push(b);
      out.push(line);
    }
    return out;
  }
  // Rays around the result.
  function burstRays(face, c) {
    const r = inradius(face, c);
    const out = [];
    for (let k = 0; k < 12; k++) {
      const angle = (30 * k + 15) * Math.PI / 180;
      const dir = [Math.cos(angle), Math.sin(angle)];
      out.push([[c[0] + dir[0] * r * 0.98, c[1] + dir[1] * r * 0.98], [c[0] + dir[0] * r * 1.38, c[1] + dir[1] * r * 1.38]]);
    }
    return out;
  }

  // How much of a rolled die's face has been paid out of the pool. The same table Studio
  // keeps (dice/appearance.rs): [hex, opacity] for each colour.
  const SPEND = {
    spent: { fill: ["#B7AA9A", 1], rim: ["#5c5146", 0.75], caption: "Used", caption_tint: ["#8a8074", 1], content_opacity: 0.4, burst: null },
    spending: { fill: ["#F3E6C8", 1], rim: ["#A8322A", 1], caption: "Spending", caption_tint: ["#D2685A", 1], content_opacity: 1, burst: ["#A8322A", 1] },
    partial: { fill: ["#D9CBB6", 1], rim: ["#A8322A", 0.85], caption: "Part used", caption_tint: ["#D2685A", 1], content_opacity: 0.72, burst: null },
    open: { fill: ["#E8DCC8", 1], rim: ["#1B2838", 0.55], caption: "", caption_tint: ["#E8DCC8", 1], content_opacity: 1, burst: null },
  };
  const swatches = (spend) => SPEND[Object.prototype.hasOwnProperty.call(SPEND, spend) ? spend : "open"];
  function paintFor(spend) {
    const s = swatches(spend);
    const c = (sw) => hexColor(sw[0], sw[1]);
    return { fill: c(s.fill), rim: c(s.rim), caption: s.caption, caption_tint: c(s.caption_tint),
      content_opacity: s.content_opacity, burst: s.burst ? c(s.burst) : null };
  }

  // ---- content ------------------------------------------------------------------------
  const ICONS = {"brawn": "M10.45,6.33 10.28,6.37 10.03,6.31 9.34,5.99 8.82,5.90 8.22,5.57 7.79,5.52 7.55,5.35 7.54,5.18 7.77,4.40 8.17,3.72 8.35,3.12 8.81,2.43 9.00,2.29 9.51,2.18 9.85,2.24 10.54,2.54 10.97,2.55 11.57,2.85 11.68,3.03 11.70,3.29 11.55,3.63 11.49,3.97 11.09,4.66 10.97,5.26 10.45,6.33ZM12.26,10.17 11.91,10.20 11.57,10.09 11.52,9.98 11.83,9.55 12.10,9.04 12.43,8.09 12.45,7.75 12.26,7.30 11.83,7.01 11.48,6.94 11.14,6.75 11.02,6.64 11.01,6.55 11.67,5.00 11.78,4.58 12.20,3.55 12.34,3.36 12.52,3.26 12.94,3.24 13.80,3.43 14.23,3.73 14.75,3.93 14.94,4.15 15.02,4.40 14.85,4.92 14.28,5.95 13.98,6.89 13.68,7.41 13.03,8.93 12.81,9.30 12.69,9.72 12.52,10.00 12.26,10.17ZM14.92,11.21 14.75,11.24 14.40,11.15 13.97,10.90 13.37,10.69 13.16,10.50 13.09,10.24 13.27,9.73 13.57,9.21 13.77,8.61 14.16,7.92 14.37,7.24 14.86,6.29 15.40,5.00 15.52,4.85 15.78,4.72 16.03,4.72 16.64,4.96 16.98,5.29 17.80,5.78 17.97,6.12 17.95,6.46 17.59,7.15 17.14,7.75 16.83,8.44 16.18,9.30 15.88,9.98 15.18,11.06 14.92,11.21ZM15.69,21.75 14.58,21.60 12.86,21.61 11.57,21.69 10.71,21.46 10.03,21.58 9.51,21.59 8.91,21.75 8.39,21.69 7.19,21.72 7.02,21.69 6.86,21.57 6.83,21.06 7.09,20.20 7.21,18.82 7.52,17.88 7.53,16.76 6.98,15.99 6.72,15.73 6.54,15.39 6.03,14.70 5.28,14.02 4.57,12.82 3.98,12.13 3.81,11.61 3.57,11.18 3.54,10.93 3.56,10.76 3.88,10.15 4.00,9.73 4.53,8.95 5.11,7.75 5.70,6.98 5.99,6.38 6.42,6.02 6.76,5.91 7.02,5.91 7.88,6.25 8.22,6.28 9.34,6.83 9.60,6.91 10.03,6.94 10.45,7.18 11.40,7.56 11.64,7.75 11.73,7.92 11.76,8.18 11.44,8.78 11.40,9.07 10.80,9.92 10.37,10.12 9.68,10.20 8.91,10.03 8.65,9.89 8.39,9.84 7.95,9.47 7.79,9.42 7.71,9.48 7.67,9.64 7.77,9.98 7.74,10.15 7.61,10.41 7.33,10.67 7.25,10.84 7.36,10.94 7.54,10.97 8.57,10.75 9.41,10.93 10.28,11.36 10.84,11.79 11.15,12.39 11.51,12.82 12.01,14.10 12.07,14.53 11.85,15.91 11.83,17.16 11.61,17.97 11.74,18.50 11.93,18.22 11.96,17.62 12.36,16.68 12.47,15.91 12.80,15.05 12.96,14.36 12.62,12.99 12.17,12.39 12.00,11.96 11.34,11.18 11.29,11.10 11.33,11.01 11.48,10.96 12.09,11.15 12.69,11.16 13.72,11.81 14.23,11.86 14.92,12.19 15.35,12.19 16.29,12.74 16.72,12.79 17.15,12.94 17.41,12.91 17.58,12.83 18.01,12.53 19.23,11.44 19.30,11.40 19.37,11.44 19.39,11.53 19.26,11.96 19.24,12.39 18.76,13.42 18.65,14.10 18.53,14.45 17.96,15.39 17.52,16.33 17.18,16.76 16.89,17.00 16.51,17.45 16.44,18.31 16.64,19.51 16.58,20.54 16.68,21.57 16.55,21.69 15.69,21.75ZM17.32,12.22 16.89,12.09 16.52,11.87 16.03,11.74 15.78,11.44 15.81,11.10 16.68,9.81 16.87,9.30 17.97,7.58 18.35,7.12 18.78,7.10 19.94,8.09 20.36,8.87 20.35,9.04 19.82,9.90 19.30,10.33 19.05,10.76 18.44,11.38 18.09,11.63 17.75,12.06 17.58,12.17 17.32,12.22Z", "finesse": "M16.02,9.81 15.79,9.77 15.33,9.47 14.95,9.37 14.42,9.11 13.89,9.08 13.29,8.86 12.76,8.85 12.38,8.91 11.70,8.81 10.86,8.87 10.48,8.93 10.11,9.09 9.73,9.11 9.35,9.23 9.05,9.25 8.52,9.48 7.91,9.82 7.68,9.77 7.44,9.58 7.26,9.27 7.34,8.67 7.43,8.44 7.76,8.10 8.59,7.75 9.42,7.79 10.18,7.53 10.56,7.50 10.60,7.45 10.68,6.85 10.58,6.17 10.70,5.56 10.68,4.80 10.26,4.59 9.94,4.35 9.77,3.97 9.75,3.74 9.78,3.44 9.92,3.14 10.11,2.89 10.56,2.50 11.02,2.27 11.32,2.19 11.77,2.11 12.38,2.13 13.29,2.43 13.85,2.98 14.08,3.52 14.07,3.97 13.86,4.35 13.20,4.80 13.18,5.03 13.31,5.56 13.19,6.47 13.28,7.45 13.52,7.55 14.05,7.58 14.35,7.70 14.73,7.76 15.48,7.74 16.19,8.06 16.50,8.44 16.61,8.74 16.60,9.05 16.39,9.57 16.02,9.81ZM11.92,21.78 11.77,21.55 11.56,20.94 11.31,20.41 11.05,19.42 10.77,18.82 10.64,18.06 10.39,17.45 10.33,17.15 10.36,16.62 10.24,16.24 10.15,15.48 9.99,14.88 10.04,13.82 9.88,12.76 9.96,11.62 9.86,10.71 9.91,9.88 9.98,9.73 10.56,9.56 10.94,9.60 11.92,9.45 13.59,9.62 13.89,9.73 14.01,9.95 13.95,10.26 14.00,10.94 13.87,11.70 13.94,12.53 13.73,14.27 13.77,14.95 13.54,15.71 13.55,16.32 13.41,16.77 13.32,17.61 13.12,18.06 13.01,18.89 12.66,19.80 12.41,20.79 12.13,21.39 12.08,21.62 11.92,21.78ZM11.99,19.73 12.21,17.15 12.15,15.94 12.27,14.95 12.19,13.82 12.26,12.08 12.20,11.55 12.18,10.64 12.13,10.41 11.92,10.29 11.76,10.41 11.68,10.79 11.70,11.70 11.59,12.38 11.67,13.59 11.59,14.88 11.69,16.02 11.65,17.08 11.77,17.91 11.76,18.67 11.92,19.80 11.99,19.73Z", "vision": "M12.40,18.08 12.00,18.12 11.52,18.04 11.05,18.08 10.57,18.03 10.01,17.83 9.30,17.77 8.83,17.51 8.03,17.38 7.63,17.21 7.16,16.85 6.68,16.65 6.37,16.30 5.57,15.95 4.70,15.24 3.91,14.50 3.66,14.10 3.27,13.78 3.07,13.39 2.54,12.91 2.38,12.60 2.15,12.36 2.11,12.20 3.66,10.06 4.30,9.42 4.62,8.94 5.41,8.41 6.13,7.80 7.56,6.86 8.11,6.74 9.14,6.26 9.62,6.23 10.57,6.03 11.21,5.81 11.76,5.89 12.48,5.81 13.50,6.01 13.83,6.14 14.54,6.19 16.21,6.97 16.52,7.01 16.75,7.12 17.16,7.47 17.63,7.70 17.97,8.07 18.27,8.19 18.67,8.46 19.01,8.79 19.24,9.10 20.02,9.71 20.49,10.22 20.83,10.77 21.40,11.33 21.79,11.96 21.42,12.36 21.13,12.82 20.33,13.78 19.89,14.18 19.68,14.50 19.30,14.84 18.83,15.13 18.27,15.80 17.63,16.14 16.76,16.75 16.44,16.90 16.21,16.93 15.65,17.29 15.25,17.34 14.46,17.71 13.98,17.85 13.03,17.88 12.40,18.08ZM12.41,16.17 13.03,15.98 13.75,15.95 14.62,15.66 15.17,15.56 15.81,15.19 16.84,14.74 17.40,14.38 17.87,13.87 18.83,13.25 20.03,12.04 19.30,11.41 18.83,10.89 17.95,10.39 17.40,9.87 16.60,9.52 16.05,9.11 15.49,8.90 14.94,8.82 14.46,8.59 13.98,8.44 13.40,8.47 14.05,8.87 14.49,9.26 14.87,9.74 15.27,10.45 15.53,11.80 15.52,12.36 15.35,12.99 14.71,14.26 13.98,14.95 13.67,15.16 12.87,15.42 12.63,15.55 12.24,15.62 11.13,15.56 10.73,15.46 9.95,15.06 8.85,14.02 8.64,13.63 8.30,12.20 8.31,11.80 8.46,10.93 8.89,9.90 9.19,9.58 9.39,9.26 9.78,8.91 10.51,8.47 10.41,8.45 9.86,8.50 9.54,8.65 8.98,8.81 8.51,8.82 7.54,9.34 6.92,9.55 4.94,11.06 3.76,12.20 3.76,12.28 4.27,12.83 4.52,12.99 4.78,13.25 5.48,13.71 5.97,14.21 6.44,14.53 7.24,14.86 7.87,15.33 10.02,16.04 10.89,16.01 11.84,16.18 12.41,16.17ZM13.15,11.09 13.51,10.96 13.79,10.69 13.93,10.37 13.96,10.06 13.87,9.74 13.59,9.40 13.03,9.20 12.87,9.20 12.49,9.34 12.21,9.58 12.10,9.74 11.98,10.21 12.27,10.85 12.79,11.11 13.15,11.09Z", "insight": "M12.04,21.77 11.88,21.77 11.56,21.65 11.23,21.36 10.67,21.08 9.87,20.37 9.39,20.12 8.96,19.75 8.77,19.43 8.27,18.91 7.94,18.74 7.55,18.39 7.28,18.06 7.10,17.74 6.15,16.78 5.96,16.38 5.68,15.98 5.56,15.65 4.93,14.85 4.62,14.13 4.43,13.33 4.07,12.44 3.96,12.04 3.95,11.16 3.68,10.35 3.71,9.63 3.57,8.99 3.54,8.51 3.61,7.46 3.47,6.34 3.73,4.33 3.85,4.15 4.33,4.09 4.89,4.22 6.18,4.19 7.06,3.91 7.62,3.94 8.10,3.87 8.59,3.70 9.07,3.44 9.87,3.23 10.43,2.88 11.00,2.75 12.20,2.14 13.65,2.87 14.29,3.31 15.09,3.51 15.57,3.80 15.90,3.89 17.82,4.22 18.55,4.11 19.19,4.13 19.75,3.98 20.23,4.04 20.31,4.17 20.34,5.69 20.42,5.94 20.28,6.42 20.36,7.22 20.18,8.35 20.20,9.39 19.92,11.00 19.81,11.32 19.76,12.04 19.40,13.08 19.36,13.57 18.93,14.21 18.77,14.53 18.69,14.85 18.10,15.73 17.59,16.70 17.18,17.20 16.57,17.74 16.38,18.06 15.73,18.57 15.45,18.87 15.09,19.38 14.18,20.07 13.73,20.60 12.52,21.54 12.04,21.77ZM10.04,17.82 10.51,17.79 11.48,17.56 12.04,17.63 12.92,17.55 13.41,17.68 13.97,17.75 14.08,17.66 13.56,17.02 13.18,16.14 13.06,14.85 13.09,13.89 13.02,13.16 13.11,12.60 13.02,11.80 13.03,11.48 13.08,11.40 13.57,11.33 14.61,11.48 15.65,11.42 16.38,11.68 17.10,12.18 17.17,12.12 17.04,11.24 17.12,10.51 17.01,9.95 17.22,8.75 17.16,8.51 17.10,8.48 16.46,8.95 15.82,9.21 14.85,9.34 14.05,9.26 13.16,9.38 13.02,9.31 13.02,8.91 13.10,8.27 13.04,7.78 13.10,6.66 13.32,6.10 13.90,5.37 13.81,5.30 12.44,5.44 11.72,5.39 10.92,5.45 10.19,5.29 9.94,5.37 10.01,5.53 10.47,6.02 10.86,6.98 10.89,7.38 10.80,8.10 10.92,9.15 10.84,9.41 10.27,9.42 9.63,9.34 8.99,9.41 8.27,9.39 7.54,9.14 6.82,8.64 6.75,8.75 6.86,9.63 6.78,10.35 6.89,11.24 6.82,12.12 6.90,12.19 7.54,11.76 8.51,11.44 8.99,11.43 9.63,11.51 10.76,11.41 10.92,11.48 10.94,12.12 10.85,12.92 10.96,13.65 10.88,14.37 10.86,15.90 10.71,16.62 10.48,17.02 9.95,17.70 9.95,17.79 10.04,17.82Z", "empty": "M12.26,21.75 11.66,21.77 11.14,21.64 10.37,21.74 8.65,21.14 8.05,21.00 7.28,20.43 6.51,20.07 6.16,19.76 5.90,19.42 4.96,18.68 3.70,17.02 3.06,15.82 2.84,14.88 2.51,14.10 2.49,13.07 2.24,11.96 2.68,9.38 3.09,8.52 3.32,7.84 4.51,5.95 5.60,4.92 5.99,4.42 6.43,4.06 7.62,3.51 8.48,2.94 9.08,2.81 10.63,2.25 12.09,2.17 13.12,2.32 14.40,2.36 14.66,2.44 15.09,2.71 16.00,2.94 16.34,3.12 16.89,3.59 17.75,4.02 18.52,4.63 19.36,5.78 20.03,6.38 20.28,6.72 20.89,8.27 21.27,8.95 21.41,9.73 21.63,10.41 21.68,10.76 21.58,11.53 21.53,12.73 21.58,13.16 21.17,14.53 21.12,14.96 20.64,15.73 20.40,16.51 20.17,16.94 19.95,17.28 19.10,18.22 18.87,18.61 18.59,18.91 18.01,19.36 17.41,19.98 16.81,20.42 16.29,20.67 15.35,21.09 14.83,21.20 14.23,21.53 12.26,21.75ZM13.34,19.85 13.63,19.79 14.15,19.53 14.83,19.38 15.61,18.93 17.23,17.71 17.73,17.02 18.13,16.68 18.43,16.25 18.75,15.39 19.26,14.62 19.63,13.24 19.59,12.47 19.75,11.18 19.58,10.50 19.54,9.98 19.33,9.38 18.92,8.78 18.65,7.92 18.31,7.49 18.09,7.08 17.75,6.68 17.10,6.21 16.66,5.61 16.21,5.24 15.18,4.73 14.75,4.61 14.06,4.31 13.29,4.23 12.69,4.04 12.26,4.02 10.28,4.26 10.03,4.33 9.17,4.78 8.65,4.89 8.39,5.02 7.54,5.72 6.80,6.21 6.25,6.72 5.50,7.92 5.02,8.52 4.75,9.12 4.63,9.81 4.32,10.50 4.24,10.84 4.16,12.13 4.37,13.07 4.39,13.85 4.73,14.62 4.92,15.30 5.30,15.77 5.68,16.59 5.91,16.87 6.29,17.19 6.71,17.79 7.60,18.39 8.05,18.87 8.57,19.13 9.42,19.40 10.03,19.72 10.54,19.87 11.40,19.81 12.94,19.90 13.34,19.85Z"};
  const ATTR_ICON = { brawn: "brawn", finesse: "finesse", vision: "vision", insight: "insight", resolve: "insight" };
  const READING_SCALE = { coin: 1, d4: 0.78, d6: 0.95, d8: 0.8, d10: 0.62, d12: 0.95, d20: 0.78 };

  // A face as the engine states it: a number, "+" / "-", "blank", or an object of attribute counts.
  function faceContent(face) {
    if (typeof face === "number") return { kind: "number", value: face, text: String(face) };
    if (typeof face === "string") {
      const t = face.trim();
      if (t === "+") return { kind: "fate", value: 1, text: "+" };
      if (t === "-" || t === "\u2212") return { kind: "fate", value: -1, text: "\u2212" };
      if (/^\d+$/.test(t)) return { kind: "number", value: Number(t), text: t };
      return { kind: "blank" };
    }
    if (face && typeof face === "object") {
      const marks = Object.entries(face).filter(([k, v]) => k !== "raw" && Number(v) > 0).map(([k, v]) => [k, Number(v)]);
      return marks.length ? { kind: "marks", marks } : { kind: "blank" };
    }
    return { kind: "blank" };
  }

  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
  const pt = (p) => `${+p[0].toFixed(2)},${+p[1].toFixed(2)}`;
  const poly = (pts) => pts.map(pt).join(" ");

  function markIcon(attr, x, y, size, ink) {
    const key = ATTR_ICON[String(attr).toLowerCase()] || "empty";
    return `<g transform="translate(${+(x - size / 2).toFixed(2)} ${+(y - size / 2).toFixed(2)}) scale(${+(size / 24).toFixed(4)})" fill="${ink}"><path fill-rule="evenodd" d="${ICONS[key]}"/></g>`;
  }

  // What sits on the reading face. `.face` is the element the roll animation rewrites.
  function contentSvg(body, content, ink, opacity, fam) {
    if (!content) return "";
    const face = body.facets.find((f) => f.reading).pts;
    const c = body.reading;
    const room = inradius(face, c);
    const attrs = `class="face" opacity="${opacity}"`;
    if (content.kind === "marks") {
      const marks = [];
      for (const [attr, n] of content.marks) for (let i = 0; i < Math.min(n, 3); i++) marks.push(attr);
      const size = clamp(room * 1.5 / Math.max(1, Math.min(marks.length, 3) * 0.72), 7, 34);
      const gap = size * 0.78;
      const x0 = c[0] - gap * (marks.length - 1) / 2;
      return `<g ${attrs}>${marks.map((a, i) => markIcon(a, x0 + gap * i, c[1], size, ink)).join("")}</g>`;
    }
    if (content.kind === "blank") return `<g ${attrs}>${markIcon("empty", c[0], c[1], clamp(room * 1.2, 7, 26), ink)}</g>`;
    const text = content.text == null ? "" : String(content.text);
    const scale = READING_SCALE[fam] || 1;
    const size = clamp(room * 1.5 * scale, 8, 44) / (1 + 0.32 * Math.max(0, text.length - 1));
    return `<text ${attrs} x="${+c[0].toFixed(2)}" y="${+c[1].toFixed(2)}" text-anchor="middle" dominant-baseline="central" fill="${ink}" font-size="${+size.toFixed(2)}" font-weight="750" font-family="var(--font-sans, Outfit, sans-serif)" data-final="${esc(content.text == null ? "" : content.text)}">${esc(text)}</text>`;
  }

  // ---- drawing ------------------------------------------------------------------------
  // Everything the page needs for one die, as an SVG string.
  //   sides, fill, rim (colour of the outline), rimWidth, plant (0 flying .. 1 at rest),
  //   pattern, wear ("none" | "cracked" | "dulled" | "cursed"), burst (colour | null),
  //   curse (colour), small (icon-sized: no engraving), ink, content (faceContent()), opacity
  function build(o) {
    o = o || {};
    const fam = family(o.sides);
    const body = model(fam, o.plant == null ? 1 : o.plant);
    const fill = parseColor(o.fill || "#E8DCC8");
    const stroke = parseColor(o.rim || "rgba(27,40,56,.55)");
    const rimWidth = o.rimWidth || 1.75;
    const seam = Math.max(rimWidth * 0.55, 0.8);
    const seamColor = css(withAlpha(stroke, stroke[3] * 0.75));
    const small = !!o.small;
    const pattern = parsePattern(o.pattern);
    let out = "";
    for (const f of body.facets) out += `<polygon points="${poly(f.pts)}" fill="${css(tone(fill, stroke, f))}"/>`;
    if (!small) {
      const ink = css(withAlpha(stroke, stroke[3] * 0.45));
      for (const f of body.facets.filter((x) => x.bevel)) {
        const cut = engrave(f, pattern);
        const w = Math.max(seam * 0.6 * cut.weight, 0.5);
        for (const [a, b] of cut.lines) out += `<line x1="${+a[0].toFixed(2)}" y1="${+a[1].toFixed(2)}" x2="${+b[0].toFixed(2)}" y2="${+b[1].toFixed(2)}" stroke="${ink}" stroke-width="${+w.toFixed(2)}" stroke-linecap="round"/>`;
        for (const p of cut.dots) out += `<polygon points="${poly([[p[0], p[1] - 0.55], [p[0] + 0.55, p[1]], [p[0], p[1] + 0.55], [p[0] - 0.55, p[1]]])}" fill="${ink}"/>`;
      }
      for (const f of body.facets.filter((x) => x.reading)) {
        for (const [a, b] of ruledFace(f, pattern)) {
          out += `<line x1="${+a[0].toFixed(2)}" y1="${+a[1].toFixed(2)}" x2="${+b[0].toFixed(2)}" y2="${+b[1].toFixed(2)}" stroke="${css(withAlpha(stroke, stroke[3] * 0.16))}" stroke-width="${+Math.max(seam * 0.4, 0.4).toFixed(2)}" stroke-linecap="round"/>`;
        }
      }
    }
    if (body.facets.length > 1) {
      for (const f of body.facets) out += `<polygon points="${poly(f.pts)}" fill="none" stroke="${seamColor}" stroke-width="${+seam.toFixed(2)}" stroke-linejoin="round"/>`;
    }
    if (body.ring) {
      const ring = [];
      for (let k = 0; k < 28; k++) ring.push(polar(body.ring[0][0], body.ring[0][1], body.ring[1], 360 / 28 * k));
      out += `<polygon points="${poly(ring)}" fill="none" stroke="${seamColor}" stroke-width="${+seam.toFixed(2)}"/>`;
    }
    const face = body.facets.find((f) => f.reading).pts;
    const line = (pts, closed, w, color) =>
      `<polyline points="${poly(closed ? pts.concat([pts[0]]) : pts)}" fill="none" stroke="${color}" stroke-width="${+w.toFixed(2)}" stroke-linecap="round" stroke-linejoin="round"/>`;
    if (o.burst) {
      const burst = css(parseColor(o.burst));
      for (const [a, b] of burstRays(face, body.reading)) out += line([a, b], false, Math.max(seam, 1.1), burst);
    }
    const strokeCss = css(stroke);
    const wear = o.wear || "none";
    if (wear === "cracked") {
      for (const l of crack(face)) out += line(l, false, Math.max(seam, 1.0), strokeCss);
    } else if (wear === "dulled") {
      const r = small ? 1.6 : 1.1;
      for (const p of specks(face, small ? 8 : 22)) {
        out += `<polygon points="${poly([[p[0], p[1] - r], [p[0] + r, p[1]], [p[0], p[1] + r], [p[0] - r, p[1]]])}" fill="${css(withAlpha(stroke, stroke[3] * 0.45))}"/>`;
      }
    } else if (wear === "cursed") {
      const curse = css(parseColor(o.curse || "#8a1c1c"));
      out += line(face, true, seam * 1.6, curse);
      if (!small) for (const l of thorns(face)) out += line(l, false, seam, curse);
    }
    out += line(body.outline, true, rimWidth, strokeCss);
    const content = o.content ? contentSvg(body, o.content, o.ink || "#1a1206", o.opacity == null ? 1 : o.opacity, fam) : "";
    return { shape: out, content, reading: body.reading };
  }

  const svg = (o) => {
    const b = build(o);
    return `<svg class="dsolid-body" viewBox="0 0 100 100" aria-hidden="true" focusable="false"><g class="dsolid-shape">${b.shape}</g>${b.content}</svg>`;
  };

  // What an omen has done to a face of a die: "curse-blank" or "damage-face:<attrs>".
  function faceWear(ailment) {
    const does = String((ailment && ailment.does) || "");
    if (does === "curse-blank") return "cursed";
    if (does.startsWith("damage-face:")) {
      return ["Vision", "Resolve", "Insight"].some((n) => does.includes(n)) ? "dulled" : "cracked";
    }
    return "none";
  }

  // ---- motion -------------------------------------------------------------------------
  // Paint a die into a host element. With `keep`, only the body is redrawn: the face the
  // roll animation is rewriting stays where it is (moved to the new reading face).
  function draw(host, o, keep) {
    const old = host.querySelector(":scope > svg.dsolid-body");
    if (keep && old) {
      const b = build(Object.assign({}, o, { content: null }));
      old.querySelector(".dsolid-shape").innerHTML = b.shape;
      const text = old.querySelector("text.face");
      if (text) { text.setAttribute("x", +b.reading[0].toFixed(2)); text.setAttribute("y", +b.reading[1].toFixed(2)); }
      return host;
    }
    const body = svg(o);
    if (old) old.outerHTML = body; else host.insertAdjacentHTML("afterbegin", body);
    return host;
  }
  // Remember what a die looks like at rest, then paint it.
  function mount(host, o) {
    host._solid = o;
    host.classList.add("dsolid");
    return draw(host, o);
  }
  // Pick up dice that were written into the page as markup: `data-solid` holds the look.
  function adopt(root) {
    (root || document).querySelectorAll("[data-solid]").forEach((host) => {
      if (host._solid) return;
      try { host._solid = JSON.parse(host.getAttribute("data-solid")); } catch (e) { return; }
      host.classList.add("dsolid");
    });
  }

  // Turn a die toward the result the engine already settled: `plant` runs 0 -> 1 (Studio's curve: plant = t squared), redrawing the body each frame. `reveal` (0..1) holds back the
  // face until that share of the roll has passed. Returns a cancel function.
  function roll(host, ms, delay, opts) {
    adopt(host.parentNode || document);
    const base = host && host._solid;
    const o = opts || {};
    if (!base) { if (o.done) o.done(); return () => {}; }
    let live = true;
    const born = performance.now();
    const face = () => host.querySelector("svg .face");
    const step = (now) => {
      if (!live || !host.isConnected) return;
      const t = clamp((now - born - (delay || 0)) / (ms || 1500), 0, 1);
      const plant = t * t;
      draw(host, Object.assign({}, base, { plant }), true);
      if (o.reveal != null) {
        const f = face();
        if (f) f.setAttribute("opacity", t < o.reveal ? 0 : (base.opacity == null ? 1 : base.opacity));
      }
      if (t < 1) requestAnimationFrame(step);
      else {
        draw(host, base, true);
        if (o.done) o.done();
      }
    };
    const first = face();
    if (first && o.reveal != null) first.setAttribute("opacity", 0);
    requestAnimationFrame(step);
    return () => { live = false; };
  }

  const api = {
    family, model, readingOffset, parsePattern, PATTERNS, engrave, ruledFace, crack, specks, thorns, burstRays,
    tone: (fill, stroke, facet) => tone(parseColor(fill), parseColor(stroke), facet),
    paint: paintFor, swatches, faceContent, faceWear, svg, draw, mount, roll,
    color: { parse: parseColor, css, hex: hexColor },
    build, adopt, faceCount: (fam) => meshes()[FAMILY_INDEX[fam]].faces.length,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  root.DMDice = api;
})(typeof window !== "undefined" ? window : globalThis);
