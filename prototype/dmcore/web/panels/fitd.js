/* RHSP panels for family: fitd. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const ATTR_ACTIONS = {
    Insight: ["Hunt", "Study", "Survey", "Tinker"],
    Prowess: ["Finesse", "Prowl", "Skirmish", "Wreck"],
    Resolve: ["Attune", "Command", "Consort", "Sway"],
  };

  function actionMap(pc, system) {
    const raw = pc.actions || pc.skills || {};
    const names = (system && system.attributes && system.attributes.length)
      ? system.attributes : Object.keys(raw);
    const map = Object.create(null);
    names.forEach((n) => { map[n] = Number(raw[n] ?? 0) || 0; });
    Object.keys(raw).forEach((n) => {
      if (!(n in map)) map[n] = Number(raw[n] ?? 0) || 0;
    });
    return map;
  }

  function attributeDots(actions) {
    return Object.entries(ATTR_ACTIONS).map(([attr, row]) => {
      const n = row.reduce((sum, name) => sum + ((Number(actions[name]) || 0) >= 1 ? 1 : 0), 0);
      return [attr, n];
    });
  }

  function harmLines(harm) {
    if (harm == null || harm === "") return [];
    if (Array.isArray(harm)) {
      return harm.map((h) => {
        if (h == null) return "";
        if (typeof h === "string") return h;
        if (typeof h === "object") {
          const level = h.level != null ? `L${h.level}` : "";
          const text = h.text || h.name || h.injury || h.description || "";
          return [level, text].filter(Boolean).join(" — ");
        }
        return String(h);
      }).filter(Boolean);
    }
    if (typeof harm === "object") {
      return P.pairs(harm).map(([k, v]) => {
        if (v == null || v === "") return "";
        if (typeof v === "object") return `${k}: ${v.text || v.name || ""}`;
        return `${k}: ${v}`;
      }).filter(Boolean);
    }
    return [String(harm)];
  }

  function specialRows(pc) {
    const rows = [];
    (pc.traits || []).forEach((t) => { if (t) rows.push(String(t)); });
    (pc.specials || []).forEach((t) => { if (t) rows.push(String(t)); });
    const powers = pc.powers;
    if (Array.isArray(powers)) powers.forEach((t) => { if (t) rows.push(String(t)); });
    else if (powers) rows.push(String(powers));
    return [...new Set(rows)];
  }

  P.register("fitd", {
    youReplace: false,
    you(pc, system) {
      pc = pc || {};
      system = system || {};
      const actions = actionMap(pc, system);
      const pairs = Object.entries(actions);
      let body = "";
      const attrs = attributeDots(actions);
      if (attrs.some(([, n]) => n > 0)) body += P.section("Attributes", P.ratings(attrs));
      if (pairs.length) body += P.section("Actions", P.ratings(pairs));
      body += P.track("Stress", Number(pc.stress ?? pc.sanity ?? 0),
        Number(pc.max_stress ?? pc.max_sanity ?? 9) || 9, "mind");
      if (pc.trauma != null) {
        body += P.track("Trauma", Number(pc.trauma), Number(pc.max_trauma ?? 4) || 4, "mind");
      }
      const harm = harmLines(pc.harm);
      if (harm.length) body += P.section("Harm", P.listBlock("", harm));
      const specials = specialRows(pc);
      if (specials.length) body += P.section("Specials", P.listBlock("", specials));
      if (pc.background) body += P.section("Playbook", P.listBlock("", [pc.background]));
      return body;
    },
    pack(items, state) {
      return P.framedPack(P.packLabel(state, "Load"), items,
        `<div class="empty-state"><b>${P.esc(P.packLabel(state, "Load"))}</b>`
        + `Nothing on your load yet — mark light, normal, or heavy when you gear up.</div>`);
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state || {}).pc || {};
      const system = (state || {}).system || {};
      const actions = actionMap(pc, system);
      const chips = Object.entries(actions)
        .filter(([, v]) => Number(v) > 0)
        .map(([name]) => P.chip(name, `I ${name} to …`));
      chips.push(P.chip("Resist", "I resist with …"), P.chip("Push", "I push myself to …"));
      return P.appendPlays(parts, P.playsBlock(chips));
    },
  });
})();
