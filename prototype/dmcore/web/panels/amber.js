/* RHSP panels for family: amber. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const ATTRIBUTES = ["Psyche", "Strength", "Endurance", "Warfare"];
  const FOOTING = [
    ["attribute", "I change the footing — test a different attribute …"],
    ["help", "I change the footing by getting help …"],
    ["cheat", "I change the footing by cheating …"],
    ["leave", "I leave the contest …"],
  ];

  function rankMap(pc, system) {
    const raw = pc.ranks || pc.attributes || pc.stats || {};
    const names = (system && system.attributes && system.attributes.length)
      ? system.attributes : ATTRIBUTES;
    const rows = names.map((n) => [n, raw[n] ?? "—"]);
    Object.keys(raw).forEach((n) => {
      if (!names.includes(n)) rows.push([n, raw[n]]);
    });
    return rows;
  }

  function powerList(pc) {
    const powers = pc.powers;
    if (Array.isArray(powers)) return powers.map((p) => String(p)).filter(Boolean);
    if (powers) return [String(powers)];
    return [];
  }

  function stuffNote(stuff) {
    if (stuff == null || stuff === "") return "";
    const n = Number(stuff);
    if (!Number.isFinite(n)) return String(stuff);
    if (n > 0) return `Good stuff ${n}`;
    if (n < 0) return `Bad stuff ${Math.abs(n)}`;
    return "Stuff 0";
  }

  P.register("amber", {
    youReplace: false,
    you(pc, system) {
      pc = pc || {};
      system = system || {};
      let body = "";
      const ranks = rankMap(pc, system);
      if (ranks.length) body += P.section("Ranks", P.ratings(ranks));
      const powers = powerList(pc);
      if (powers.length) body += P.section("Powers", P.listBlock("", powers));
      const stuff = stuffNote(pc.stuff);
      if (stuff) body += P.section("Stuff", P.listBlock("", [stuff]));
      return body;
    },
    pack(items, state) {
      const pc = (state || {}).pc || {};
      const powers = powerList(pc);
      const label = P.packLabel(state, "Powers");
      let body = "";
      if (powers.length) body += P.listBlock("", powers);
      if ((items || []).length) body += P.packCards(items);
      if (!body) {
        return `<div class="empty-state"><b>${P.esc(label)}</b>No powers or gear on the sheet yet.</div>`;
      }
      return P.section(label, body);
    },
    hands() { return null; },
    play(state, parts) {
      const system = (state || {}).system || {};
      const names = (system.attributes && system.attributes.length)
        ? system.attributes : ATTRIBUTES;
      const chips = names.map((attr) =>
        P.chip(`Contest · ${attr}`, `I contest ${attr} …`, { hint: "Rank compare" }));
      FOOTING.forEach(([tactic, text]) => {
        chips.push(P.chip(`Footing · ${tactic}`, text, { hint: "Change the footing" }));
      });
      return P.appendPlays(parts, P.playsBlock(chips));
    },
  });
})();
