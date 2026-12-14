/* RHSP panels for family: gurps. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const ATTR_ORDER = ["ST", "DX", "IQ", "HT"];
  const SECONDARY = [
    "Will", "Per", "Basic Speed", "Basic Move", "Dodge", "Parry", "Block", "DR",
  ];
  const MANEUVERS = [
    ["Attack", "I attack", "One strike"],
    ["All-Out Attack", "I all-out attack", "No active defense"],
    ["All-Out Defense", "I all-out defend", "Better defenses"],
    ["Move", "I move", "Change position"],
    ["Aim", "I aim", "Prepare a shot"],
    ["Ready", "I ready", "Draw or prepare"],
  ];

  function fpValue(pc) {
    if (pc.fp != null) return Number(pc.fp);
    if (pc.stats && pc.stats.FP != null) return Number(pc.stats.FP);
    return null;
  }

  function gearList(items, pc) {
    const list = [];
    (pc.gear || []).forEach((g) => {
      if (!g) return;
      list.push(typeof g === "string" ? { name: g, kind: "gear" }
        : { ...g, name: g.name || g.id, kind: g.kind || "gear" });
    });
    (items || []).forEach((c) => {
      list.push(typeof c === "string" ? { name: c, kind: "gear" }
        : { ...c, kind: (c && c.kind) || "gear" });
    });
    return list;
  }

  P.register("gurps", {
    youReplace: true,
    you(pc) {
      pc = pc || {};
      const hp = Number(pc.hp ?? (pc.stats && pc.stats.HP) ?? 0);
      const max = Number(pc.max_hp ?? (pc.stats && pc.stats.HP) ?? 0) || 1;
      let html = `<div class="hero-name">${P.esc(pc.name || "Character")}</div>`;
      html += P.track("HP", hp, max);
      const attrs = pc.attributes || {};
      const attrTiles = ATTR_ORDER.filter((k) => attrs[k] != null).map((k) => P.stat(k, attrs[k])).join("")
        || P.pairs(attrs).map(([k, v]) => P.stat(k, v)).join("");
      if (attrTiles) html += `<div class="stats">${attrTiles}</div>`;
      const stats = pc.stats || {};
      const secondary = [];
      const seen = new Set();
      SECONDARY.forEach((key) => {
        if (stats[key] == null) return;
        seen.add(key);
        secondary.push([key, stats[key]]);
      });
      P.pairs(stats).forEach(([k, v]) => {
        if (seen.has(k) || k === "FP" || k === "HP") return;
        secondary.push([k, v]);
      });
      if (secondary.length) html += P.section("Secondary", P.ratings(secondary));
      const fp = fpValue(pc);
      if (fp != null) {
        html += P.track("FP", fp, Number((pc.stats && pc.stats.FP) ?? fp) || fp, "mind");
      }
      const skills = P.pairs(pc.skills || {}).sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
      if (skills.length) html += P.section("Skills", P.ratings(skills));
      return html;
    },
    pack(items, state) {
      return P.framedPack("Gear", gearList(items, (state && state.pc) || {}));
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state && state.pc) || {};
      const stats = pc.stats || {};
      const skills = P.pairs(pc.skills || {}).sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
      let block = "";
      if (skills.length) {
        block += `<div class="seen"><div class="who">Skills</div>${P.playsBlock(
          skills.slice(0, 12).map(([name, level]) =>
            P.chip(name, `I use ${name}`, { hint: `3d6 ≤ ${level}` })),
        )}</div>`;
      }
      block += `<div class="seen"><div class="who">Maneuvers</div>${P.playsBlock(
        MANEUVERS.map(([label, text, hint]) => P.chip(label, text, { hint })),
      )}</div>`;
      const defenses = [["Dodge", stats.Dodge], ["Parry", stats.Parry], ["Block", stats.Block]]
        .filter(([, v]) => v != null);
      const defRows = defenses.length ? defenses
        : [["Dodge", null], ["Parry", null], ["Block", null]];
      block += `<div class="seen"><div class="who">Active defense</div>${P.playsBlock(
        defRows.map(([label, score]) => P.chip(label, `I ${label.toLowerCase()}`, {
          hint: score != null ? `3d6 ≤ ${score}` : "Active defense",
        })),
      )}</div>`;
      return P.appendPlays(parts, block, "before");
    },
  });
})();
