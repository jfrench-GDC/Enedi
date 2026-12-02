/* RHSP panels for family: d20. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const SAVE_NAMES = ["Fortitude", "Reflex", "Will"];
  const SAVE_LOOKUP = Object.create(null);
  SAVE_NAMES.forEach((n) => { SAVE_LOOKUP[n.toLowerCase()] = n; });

  function poolMap(pc) {
    const out = Object.create(null);
    [pc.saves, pc.stats, pc.skills, pc.pools].forEach((src) => {
      if (!src || typeof src !== "object") return;
      P.pairs(src).forEach(([k, v]) => {
        if (out[k] == null) out[k] = v;
      });
    });
    return out;
  }

  function savePairs(pc) {
    const pools = poolMap(pc);
    return SAVE_NAMES.map((name) => {
      const key = Object.keys(pools).find((k) => SAVE_LOOKUP[k.toLowerCase()] === name);
      return key != null ? [name, pools[key]] : null;
    }).filter(Boolean);
  }

  function skillPairs(pc) {
    return P.pairs(pc.skills || {})
      .filter(([k]) => !SAVE_LOOKUP[String(k).toLowerCase()])
      .sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
  }

  function fmtBonus(v) {
    const n = Number(v);
    return Number.isFinite(n) ? P.signed(n) : String(v ?? "—");
  }

  P.register("d20", {
    youReplace: false,
    you(pc) {
      pc = pc || {};
      let html = "";
      const combat = [];
      if (pc.to_hit != null && pc.to_hit !== "") combat.push(P.stat("BAB", fmtBonus(pc.to_hit)));
      if (pc.ac != null && pc.ac !== "") combat.push(P.stat("AC", pc.ac));
      if (pc.damage != null && pc.damage !== "") combat.push(P.stat("Damage", pc.damage));
      const cls = String(pc.class || pc.background || pc.occupation || "").trim();
      if (cls) combat.push(P.stat("Class", cls));
      if (pc.level != null) combat.push(P.stat("Level", pc.level));
      if (combat.length) html += P.section("Combat", `<div class="stats">${combat.join("")}</div>`);
      const saves = savePairs(pc);
      if (saves.length) {
        html += P.section("Saves", P.ratings(saves.map(([k, v]) => [k, fmtBonus(v)])));
      }
      const skills = skillPairs(pc).slice(0, 10);
      if (skills.length) {
        html += P.section("Skills", P.ratings(skills.map(([k, v]) => [k, fmtBonus(v)])));
      }
      return html;
    },
    pack(items) {
      return P.framedPack("Gear", items,
        `<div class="empty-state"><b>Gear</b>Nothing on the belt yet.</div>`);
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state && state.pc) || {};
      const chips = [];
      const bab = pc.to_hit != null ? fmtBonus(pc.to_hit) : null;
      chips.push(P.chip(bab != null ? `Attack (${bab})` : "Attack", "Attack …",
        { hint: bab != null ? `BAB ${bab}` : "Attack roll" }));
      savePairs(pc).forEach(([name, raw]) => {
        chips.push(P.chip(`Save · ${name}`, `Save ${name} …`, { hint: fmtBonus(raw) }));
      });
      skillPairs(pc).slice(0, 12).forEach(([name, raw]) => {
        chips.push(P.chip(name, `Check ${name} …`, { hint: fmtBonus(raw) }));
      });
      if (!chips.length) return parts;
      return P.appendPlays(parts, P.playsBlock(chips), "before");
    },
  });
})();
