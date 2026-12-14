/* RHSP panels for family: fifth. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const ABILITY_KEYS = {
    str: true, dex: true, con: true, int: true, wis: true, cha: true,
    strength: true, dexterity: true, constitution: true,
    intelligence: true, wisdom: true, charisma: true,
  };
  const SAVE_HINT = /save|fortitude|reflex|will/i;

  function skillPairs(pc) {
    return P.pairs(pc.skills || {})
      .filter(([k]) => {
        const low = String(k).toLowerCase();
        return !ABILITY_KEYS[low] && low !== "attack";
      })
      .sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
  }

  function attackBonus(pc) {
    if (pc.to_hit != null && pc.to_hit !== "") return pc.to_hit;
    const skills = pc.skills || {};
    return skills.Attack ?? skills.attack ?? null;
  }

  function fmtBonus(v) {
    const n = Number(v);
    return Number.isFinite(n) ? P.signed(n) : String(v ?? "—");
  }

  P.register("fifth", {
    youReplace: false,
    you(pc) {
      pc = pc || {};
      let html = "";
      const identity = [];
      const cls = String(pc.class || pc.background || pc.occupation || "").trim();
      const species = String(pc.species || pc.heritage || pc.race || "").trim();
      if (cls) identity.push(P.stat("Class", cls));
      if (species) identity.push(P.stat("Species", species));
      if (pc.level != null) identity.push(P.stat("Level", pc.level));
      const atk = attackBonus(pc);
      if (atk != null) identity.push(P.stat("Attack", fmtBonus(atk)));
      if (pc.damage != null && pc.damage !== "") identity.push(P.stat("Damage", pc.damage));
      if (pc.ac != null && pc.ac !== "") identity.push(P.stat("AC", pc.ac));
      if (identity.length) {
        html += P.section("Character", `<div class="stats">${identity.join("")}</div>`);
      }
      const skills = skillPairs(pc);
      if (skills.length) {
        html += P.section("Skills", P.ratings(skills.map(([k, v]) => [k, fmtBonus(v)])));
      }
      return html;
    },
    pack(items) {
      return P.framedPack("Inventory", items,
        `<div class="empty-state"><b>Inventory</b>Nothing carried.</div>`);
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state && state.pc) || {};
      const atk = attackBonus(pc);
      const chips = [
        P.chip("Check", "Check …", { hint: "Ability or skill" }),
        P.chip(atk != null ? `Attack (${fmtBonus(atk)})` : "Attack", "Attack …",
          { hint: atk != null ? fmtBonus(atk) : "Attack roll" }),
        P.chip("Save", "Save …", { hint: "Saving throw" }),
      ];
      const skills = skillPairs(pc);
      const perception = skills.find(([k]) => /perception/i.test(k));
      if (perception) {
        chips.push(P.chip(`Perception (${fmtBonus(perception[1])})`,
          "Make a Perception check …", { hint: fmtBonus(perception[1]) }));
      } else {
        chips.push(P.chip("Perception", "Make a Perception check …", { hint: "Look / notice" }));
      }
      skills.slice(0, 10).forEach(([name, raw]) => {
        if (/perception/i.test(name)) return;
        if (SAVE_HINT.test(name)) {
          chips.push(P.chip(`Save · ${name}`, `Save ${name} …`, { hint: fmtBonus(raw) }));
          return;
        }
        chips.push(P.chip(name, `Check ${name} …`, { hint: fmtBonus(raw) }));
      });
      return P.appendPlays(parts, P.playsBlock(chips), "before");
    },
  });
})();
