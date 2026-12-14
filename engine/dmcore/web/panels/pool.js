/* RHSP panels for family: pool (attribute + skill success pools). */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const DEFAULT_ATTRS = ["Strength", "Agility", "Wits", "Empathy"];

  function attrNames(pc, system) {
    if (system && system.attributes && system.attributes.length) return system.attributes;
    const keys = Object.keys(pc.attributes || pc.stats || {});
    return keys.length ? keys : DEFAULT_ATTRS;
  }

  function skillPairs(pc) {
    return P.pairs(pc.skills || {})
      .sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
  }

  function skillAttr(system, skill, attrs) {
    const map = (system && system.skill_attributes) || {};
    return map[skill] || attrs[0] || "Attribute";
  }

  P.register("pool", {
    youReplace: false,
    you(pc) {
      pc = pc || {};
      const skills = skillPairs(pc);
      return skills.length ? P.section("Skills", P.ratings(skills)) : "";
    },
    pack(items, state) {
      return P.framedPack(P.packLabel(state, "Gear"), items);
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state || {}).pc || {};
      const system = (state || {}).system || {};
      const attrs = attrNames(pc, system);
      const chips = [];
      skillPairs(pc).filter(([, v]) => Number(v) > 0).slice(0, 10).forEach(([skill, rank]) => {
        const attr = skillAttr(system, skill, attrs);
        const dice = (Number((pc.attributes || {})[attr] ?? 0) || 0) + (Number(rank) || 0);
        chips.push(P.chip(`${attr}+${skill}`, `I roll ${attr}+${skill} to …`, {
          hint: `${dice || rank} dice`,
        }));
      });
      if (!chips.length) {
        attrs.forEach((attr) => {
          chips.push(P.chip(attr, `I roll ${attr} to …`, {
            hint: `${(pc.attributes || {})[attr] ?? "?"} dice`,
          }));
        });
      }
      return P.appendPlays(parts, P.playsBlock(chips));
    },
  });
})();
