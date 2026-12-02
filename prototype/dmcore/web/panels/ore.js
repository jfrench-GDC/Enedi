/* RHSP panels for family: ore. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const HIT_NOTE = [
    "Height 1 Left leg · 2 Right leg · 3–4 Left arm · 5–6 Right arm · 7–9 Torso · 10 Head.",
    "Shock fills a box; killing crosses it out. A full location turns further shock into killing.",
  ];

  function skillPairs(pc) {
    return P.pairs(pc.skills || pc.abilities || {})
      .sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
  }

  function locationRows(pc) {
    const locs = pc.locations;
    if (!locs || typeof locs !== "object") return [];
    return P.pairs(locs).map(([name, row]) => {
      if (row == null) return "";
      if (typeof row === "string" || typeof row === "number") return `${name}: ${row}`;
      const shock = Number(row.shock ?? 0) || 0;
      const killing = Number(row.killing ?? 0) || 0;
      const boxes = row.boxes != null ? Number(row.boxes) : null;
      const cap = boxes != null && Number.isFinite(boxes) ? `/${boxes}` : "";
      return `${name}: shock ${shock}, killing ${killing} (${shock + killing}${cap})`;
    }).filter(Boolean);
  }

  P.register("ore", {
    youReplace: false,
    you(pc) {
      pc = pc || {};
      let body = "";
      const skills = skillPairs(pc);
      if (skills.length) body += P.section("Skills", P.ratings(skills));
      const locs = locationRows(pc);
      if (locs.length) body += P.section("Wound locations", P.listBlock("", locs));
      else body += P.section("Wound locations", P.listBlock("", HIT_NOTE));
      return body;
    },
    pack(items, state) {
      return P.framedPack(P.packLabel(state, "Gear"), items);
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state || {}).pc || {};
      const chips = [
        P.chip("Declare set", "I declare a set: …", { hint: "Width × height" }),
        P.chip("Strike", "I Strike with …", { hint: "Width damage · height location" }),
      ];
      skillPairs(pc).filter(([, v]) => Number(v) > 0).slice(0, 8).forEach(([name, n]) => {
        chips.push(P.chip(`Declare · ${name}`, `I declare ${name} (${n}d) to …`, { hint: "Pool" }));
      });
      return P.appendPlays(parts, P.playsBlock(chips));
    },
  });
})();
