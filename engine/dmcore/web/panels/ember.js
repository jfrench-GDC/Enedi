/* RHSP panels for family: ember (ember-lite). */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  function abilityMap(pc, system) {
    const mods = pc.abilities || pc.modifiers || pc.attributes || pc.stats || {};
    const names = (system.attributes && system.attributes.length)
      ? system.attributes : Object.keys(mods);
    const out = {};
    names.forEach((n) => { out[n] = Number(mods[n] ?? 0) || 0; });
    return out;
  }

  function primaryEnemy(state) {
    const list = (state && state.enemies) || [];
    const live = list.find((e) => e && e.id && (e.hp == null || Number(e.hp) > 0));
    return live || list[0] || null;
  }

  P.register("ember", {
    youReplace: false,
    you(pc, system) {
      pc = pc || {};
      system = system || {};
      let body = "";
      const mods = abilityMap(pc, system);
      const pairs = Object.keys(mods).map((k) => [k, P.signed(mods[k])]);
      if (pairs.length) body += P.section("Ability modifiers", P.ratings(pairs));
      const combat = [];
      if (pc.to_hit != null) combat.push(["To hit", P.signed(Number(pc.to_hit) || 0)]);
      if (pc.damage != null && pc.damage !== "") combat.push(["Damage", pc.damage]);
      if (pc.ac != null) combat.push(["AC", pc.ac]);
      if (combat.length) body += P.section("Combat", P.ratings(combat));
      return body;
    },
    pack(items) {
      return P.framedPack("Gear", items,
        `<div class="empty-state"><b>No gear</b>Weapons, tools, and kit will show here.</div>`);
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state || {}).pc || {};
      const system = (state || {}).system || {};
      const mods = abilityMap(pc, system);
      const chips = Object.keys(mods).map((name) =>
        P.chip(`${name} ${P.signed(mods[name])}`, `I make a ${name} check.`, {
          hint: "d20 check",
          act: { type: "check", ability: name, difficulty: "medium" },
        }));
      const hit = pc.to_hit != null ? P.signed(Number(pc.to_hit) || 0) : null;
      const dmg = pc.damage != null && pc.damage !== "" ? String(pc.damage) : null;
      let attackLabel = "Attack";
      let attackHint = "Attack roll";
      if (hit != null || dmg) {
        const bits = [hit, dmg].filter((x) => x != null);
        attackLabel = `Attack (${bits.join(" / ")})`;
        attackHint = hit != null && dmg ? `d20 ${hit}, damage ${dmg}`
          : (hit != null ? `d20 ${hit}` : `Damage ${dmg}`);
      }
      const foe = primaryEnemy(state);
      if (foe && foe.id) {
        chips.push(P.chip(attackLabel, `I attack ${foe.name || foe.id}.`, {
          hint: attackHint,
          act: { type: "attack", target: foe.id },
        }));
      } else {
        chips.push(P.chip(attackLabel, "I attack …", { hint: attackHint }));
      }
      chips.push(P.chip((system.labels && system.labels.look) || "Search", "I search the area."));
      return P.appendPlays(parts, P.playsBlock(chips), "before");
    },
  });
})();
