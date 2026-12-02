/* RHSP panels for family: gumshoe. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const TRACK_KEYS = { Health: true, Stability: true };

  function investigative(pc) {
    return P.sortedPairs(pc.investigative || pc.skills || {});
  }

  function general(pc) {
    return P.sortedPairs(pc.general || pc.pools || {});
  }

  function poolChips(pc) {
    const chips = [];
    investigative(pc).forEach(([name, raw]) => {
      const n = Number(raw) || 0;
      chips.push(P.chip(n > 0 ? `${name} (${n})` : name, `Spend 1 ${name} to …`, {
        disabled: n <= 0,
        hint: n > 0 ? "Investigative spend" : "Pool empty",
      }));
    });
    general(pc).forEach(([name, raw]) => {
      const n = Number(raw) || 0;
      chips.push(P.chip(n > 0 ? `${name} (${n})` : name, `Test ${name} difficulty …`, {
        hint: TRACK_KEYS[name] ? "General / track" : "General test (0 spend ok)",
      }));
    });
    return chips.join("");
  }

  P.register("gumshoe", {
    youReplace: false,
    you(pc) {
      let html = "";
      const inv = investigative(pc);
      const gen = general(pc).filter(([k]) => !TRACK_KEYS[k]);
      if (inv.length) html += P.section("Investigative", P.ratings(inv));
      if (gen.length) html += P.section("General pools", P.ratings(gen));
      return html;
    },
    pack(items) {
      return P.framedPack("Gear", items,
        `<div class="empty-state"><b>Gear</b>Nothing packed for the case.</div>`);
    },
    hands(state) {
      const sys = (state && state.system) || {};
      const pc = (state && state.pc) || {};
      const label = (sys.labels && sys.labels.hands) || "Pools";
      const chips = poolChips(pc);
      const body = chips
        || `<p class="empty-line">No investigative or general pools on the sheet yet.</p>`;
      return P.section(label, `<div class="hand">${body}</div>`);
    },
    play(state, parts) {
      const pc = (state && state.pc) || {};
      const chips = [];
      investigative(pc).forEach(([name, raw]) => {
        const n = Number(raw) || 0;
        chips.push(P.chip(
          n > 0 ? `Investigate · ${name}` : name,
          n > 0 ? `Spend 1 ${name} to …` : `Look with ${name}`,
          { hint: "Investigative" },
        ));
      });
      general(pc).forEach(([name]) => {
        if (TRACK_KEYS[name]) return;
        chips.push(P.chip(`Test · ${name}`, `Test ${name} difficulty …`, { hint: "General" }));
      });
      if (!chips.length) return parts;
      return P.appendPlays(parts, P.playsBlock(chips), "before");
    },
  });
})();
