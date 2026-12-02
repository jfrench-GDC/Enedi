/* RHSP panels for family: storyteller. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const DEFAULT_ATTRS = [
    "Strength", "Dexterity", "Stamina", "Charisma", "Manipulation",
    "Appearance", "Perception", "Intelligence", "Wits",
  ];

  const ABILITY_ATTR = {
    Athletics: "Strength", Brawl: "Strength", Intimidation: "Strength",
    Drive: "Dexterity", Firearms: "Dexterity", Larceny: "Dexterity", Stealth: "Dexterity",
    Survival: "Stamina",
    AnimalKen: "Charisma", Empathy: "Charisma", Expression: "Charisma",
    Persuasion: "Manipulation", Subterfuge: "Manipulation",
    Streetwise: "Wits", Awareness: "Perception", Investigation: "Perception",
    Academics: "Intelligence", Computer: "Intelligence", Crafts: "Intelligence",
    Medicine: "Intelligence", Occult: "Intelligence", Politics: "Intelligence",
    Science: "Intelligence", Technology: "Intelligence",
  };

  function pools(pc) {
    return pc.pools && typeof pc.pools === "object" ? pc.pools : {};
  }

  function willpower(pc) {
    const p = pools(pc);
    if (p.willpower != null) return Number(p.willpower);
    if (pc.fp != null) return Number(pc.fp);
    if (pc.willpower != null) return Number(pc.willpower);
    return null;
  }

  function bloodFuel(pc) {
    const p = pools(pc);
    if (p.blood != null) return Number(p.blood);
    if (p.fuel != null) return Number(p.fuel);
    if (pc.luck != null) return Number(pc.luck);
    if (pc.blood != null) return Number(pc.blood);
    return null;
  }

  function abilityPairs(pc) {
    return P.pairs(pc.skills || pc.abilities || {})
      .sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
  }

  function attrNames(pc, system) {
    if (system && system.attributes && system.attributes.length) return system.attributes;
    const keys = Object.keys(pc.attributes || pc.stats || {});
    return keys.length ? keys : DEFAULT_ATTRS;
  }

  P.register("storyteller", {
    youReplace: false,
    you(pc) {
      pc = pc || {};
      let body = "";
      const wp = willpower(pc);
      if (wp != null && Number.isFinite(wp)) {
        body += P.track("Willpower", wp,
          Number(pools(pc).max_willpower ?? pc.max_fp ?? Math.max(wp, 10)) || 10, "mind");
      }
      const blood = bloodFuel(pc);
      if (blood != null && Number.isFinite(blood)) {
        body += P.track("Blood / fuel", blood,
          Number(pools(pc).max_blood ?? Math.max(blood, 10)) || 10);
      }
      const hum = pools(pc).humanity != null ? Number(pools(pc).humanity)
        : (pc.humanity != null ? Number(pc.humanity) : null);
      if (hum != null && Number.isFinite(hum)) body += P.track("Humanity", hum, 10, "mind");
      const abilities = abilityPairs(pc);
      if (abilities.length) body += P.section("Abilities", P.ratings(abilities));
      return body;
    },
    pack(items, state) {
      return P.framedPack(P.packLabel(state, "Gear"), items);
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state || {}).pc || {};
      const system = (state || {}).system || {};
      const attrs = attrNames(pc, system);
      const abilities = abilityPairs(pc).filter(([, v]) => Number(v) > 0);
      const chips = [];
      abilities.slice(0, 10).forEach(([ability, dots]) => {
        const attr = ABILITY_ATTR[ability]
          || ABILITY_ATTR[ability.replace(/\s+/g, "")]
          || attrs[0]
          || "Attribute";
        const pool = (Number((pc.attributes || {})[attr] ?? 0) || 0) + (Number(dots) || 0);
        chips.push(P.chip(`${attr}+${ability}`, `I roll ${attr}+${ability} to …`, {
          hint: `${pool || dots} dice`,
        }));
      });
      if (!abilities.length) {
        attrs.forEach((attr) => {
          chips.push(P.chip(attr, `I roll ${attr}+Ability to …`, {
            hint: String((pc.attributes || {})[attr] ?? "Pool"),
          }));
        });
      }
      const wp = willpower(pc);
      if (wp != null && wp > 0) {
        chips.push(P.chip("Spend Willpower",
          "I spend Willpower for an automatic success …", { hint: `${wp} left` }));
      }
      if (!chips.length) return parts;
      return P.appendPlays(parts, P.playsBlock(chips));
    },
  });
})();