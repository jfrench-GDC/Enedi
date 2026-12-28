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
      const vision = Number((((state || {}).pc || {}).pool || {}).Vision) || 0;
      const look = labels.look || "Look harder";
      const waiting = String((state || {}).waiting || ((state || {}).authored || {}).waiting || "").trim();
      const held = !!waiting;
      // Look harder is an engine spend + Vision check — not a free prompt.
      const chips = [
        held ? null : P.chip("Roll", "", { act: { type: "roll_round" } }),
        vision < 1
          ? P.chip(`${look} · needs Vision 1`, "", { disabled: true, hint: "Spend Vision from the pool" })
          : P.chip(look, "", { act: { type: "look" }, hint: "Vision 1", disabled: held }),
      ];
      ((state || {}).places || []).forEach((place) => {
        if (!place || !place.closer || !place.id) return;
        const name = place.name || place.id;
        const hint = place.hint || "";
        const affordable = place.affordable !== false;
        const label = hint ? `${name} · ${hint}` : name;
        chips.push(P.chip(
          affordable ? label : `Needs ${hint || name}`,
          "",
          affordable && !held
            ? { act: { type: "examine", feature: place.id }, hint: hint || "Open" }
            : { disabled: true, hint: held ? waiting : (hint || "Missing tool or pool") },
        ));
      });
      chips.push(P.chip(
        labels.strike || "Bare fist",
        "I strike with a bare fist.",
        held ? { disabled: true, hint: waiting } : undefined,
      ));
      const waitLine = waiting
        ? `<p class="wait-line" role="status" aria-live="polite">${P.esc(waiting)}</p>`
        : "";
      const proceed = waiting === "Waiting for the roll" && state.roll_continue !== false
        ? P.chip("Continue", "", { act: { type: "continue_roll" } })
        : "";
      return P.appendPlays(parts, proceed + waitLine + P.playsBlock(chips.filter(Boolean)));
    },
  });
})();
