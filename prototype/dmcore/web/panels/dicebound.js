/* RHSP panels for family: dicebound.
   Defaults own Play (Roll + cards) and Hands (ready slots). */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const ATTRS = ["Brawn", "Finesse", "Vision", "Resolve"];

  function faceLabel(face) {
    if (!face || typeof face !== "object") return "";
    return P.pairs(face)
      .filter(([, v]) => Number(v) > 0)
      .map(([k, v]) => `${k} ${v}`)
      .join(" · ");
  }

  function dieFaceRows(pc) {
    const rows = [];
    (pc.dice || []).forEach((die, di) => {
      const id = (die && die.id) || `die-${di + 1}`;
      const marked = ((die && die.faces) || []).map(faceLabel).filter(Boolean);
      if (marked.length) rows.push(`${id}: ${marked.join("; ")}`);
    });
    return rows;
  }

  P.register("dicebound", {
    youReplace: false,
    you(pc) {
      pc = pc || {};
      let body = "";
      const prof = ATTRS
        .filter((a) => Number((pc.proficiency || {})[a]) || 0)
        .map((a) => [a, P.signed(Number(pc.proficiency[a]) || 0)]);
      if (prof.length) body += P.section("Proficiency", P.ratings(prof));
      const faces = dieFaceRows(pc);
      if (faces.length) body += P.section("Die faces", P.listBlock("", faces));
      return body;
    },
    pack() { return null; },
    hands() { return null; },
    play(state, parts) {
      const labels = ((state || {}).system || {}).labels || {};
      const chips = [
        P.chip(labels.look || "Look harder", "I look harder at …"),
        P.chip(labels.strike || "Bare fist", "I strike with a bare fist."),
      ];
      return P.appendPlays(parts, P.playsBlock(chips));
    },
  });
})();
