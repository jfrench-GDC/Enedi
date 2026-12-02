/* RHSP panels for family: tiny. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  P.register("tiny", {
    youReplace: true,
    you(pc) {
      pc = pc || {};
      let html = `<div class="hero-name">${P.esc(pc.name || "Hero")}</div>`;
      html += P.track("Hit points", Number(pc.hp ?? 0), Number(pc.max_hp ?? 0) || 1);
      let tiles = "";
      if (pc.heritage) tiles += P.stat("Heritage", pc.heritage);
      if (pc.weapon_group) tiles += P.stat("Weapon group", pc.weapon_group);
      if (tiles) html += `<div class="stats">${tiles}</div>`;
      const traits = (pc.traits || []).filter(Boolean);
      if (traits.length) html += P.section("Traits", P.listBlock("", traits));
      return html;
    },
    pack(items) {
      const list = (items || []).map((c) => (
        typeof c === "string" ? { name: c, kind: "weapon" } : { ...c, kind: (c && c.kind) || "weapon" }
      ));
      return P.framedPack("Weapons", list,
        `<div class="empty-state"><b>No weapons</b>Pick a weapon group on the sheet, then take gear from the scene.</div>`);
    },
    hands() { return null; },
    play(state, parts) {
      const chips = [
        P.chip("Test", "I make a test", { hint: "2d6 — any 5–6 succeeds" }),
        P.chip("Attack", "I attack", { hint: "Strike with my weapon group" }),
        P.chip("Test + Advantage", "I make a test with advantage", { hint: "3d6" }),
        P.chip("Attack + Advantage", "I attack with advantage", { hint: "3d6" }),
        P.chip("Focus", "I focus", { hint: "Next test succeeds on 4+" }),
        P.chip("Evade", "I evade", { hint: "Test to avoid each hit" }),
      ];
      const block = `<div class="seen"><div class="who">Actions</div>${P.playsBlock(chips)}</div>`;
      return P.appendPlays(parts, block, "before");
    },
  });
})();
