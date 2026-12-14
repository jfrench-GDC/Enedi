/* RHSP panels for family: brp (covers coc7 + brp). */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const PLAY_SKILLS = [
    "Spot Hidden", "Listen", "Library Use", "Psychology", "Persuade", "Charm",
    "Intimidate", "Fast Talk", "Stealth", "Fighting", "Fighting (Brawl)",
    "Firearms (Handgun)", "Firearms (Rifle/Shotgun)", "Dodge", "First Aid",
    "Medicine", "Occult", "History", "Navigate", "Track",
  ];
  const BACKSTORY_KEYS = [
    "personal", "ideology", "people", "locations", "possessions", "traits",
    "injuries", "phobias", "arcane", "encounters",
  ];
  const BASE_BACKSTORY = new Set(["personal", "traits", "injuries", "phobias"]);

  function skillMap(pc) {
    const out = Object.create(null);
    P.pairs(pc.skills || {}).forEach(([k, v]) => { out[k] = Number(v); });
    return out;
  }

  function findSkill(skills, name) {
    if (skills[name] != null && Number.isFinite(Number(skills[name]))) {
      return { name, value: Number(skills[name]) };
    }
    const lower = String(name).toLowerCase();
    const exact = Object.keys(skills).find((k) => k.toLowerCase() === lower);
    if (exact && Number.isFinite(Number(skills[exact]))) {
      return { name: exact, value: Number(skills[exact]) };
    }
    if (lower === "fighting" || lower === "firearms") {
      let best = null;
      Object.keys(skills).forEach((k) => {
        const kl = k.toLowerCase();
        if (!(kl === lower || kl.startsWith(lower + " ") || kl.startsWith(lower + "(")
            || kl.startsWith(lower + " ("))) return;
        const v = Number(skills[k]);
        if (!Number.isFinite(v)) return;
        if (!best || v > best.value) best = { name: k, value: v };
      });
      return best;
    }
    return null;
  }

  function weaponRows(pc) {
    return (pc.weapons || []).map((w) => {
      if (w == null) return null;
      if (typeof w === "string") return w;
      if (!w.name) return null;
      const bits = [w.name];
      if (w.skill) bits.push(w.skill);
      if (w.damage) bits.push(w.damage);
      if (w.range) bits.push(`rng ${w.range}`);
      if (w.ammo != null && w.ammo !== "") bits.push(`ammo ${w.ammo}`);
      return bits.join(" · ");
    }).filter(Boolean);
  }

  function gearNotes(pc) {
    const gear = pc.gear;
    if (!gear) return [];
    if (typeof gear === "string") return gear.trim() ? [gear.trim()] : [];
    if (!Array.isArray(gear)) return [];
    return gear.map((g) => {
      if (g == null) return null;
      if (typeof g === "string") return g;
      if (g.name) {
        const note = g.note || g.notes || g.detail || "";
        return note ? `${g.name} — ${note}` : String(g.name);
      }
      return String(g);
    }).filter(Boolean);
  }

  P.register("brp", {
    youReplace: false,
    you(pc) {
      pc = pc || {};
      const bits = [];
      if (pc.luck == null && pc.Luck != null) bits.push(P.stat("Luck", pc.Luck));
      if (pc.magic_points == null && (pc.mp != null || pc.MP != null)) {
        const alt = pc.mp != null ? pc.mp : pc.MP;
        const altMax = pc.max_mp != null ? pc.max_mp : pc.max_MP;
        bits.push(P.track("Magic", alt, altMax != null ? altMax : alt, "mind"));
      }
      const occSkills = (pc.occupation_skills || []).filter(Boolean);
      if (occSkills.length) {
        const skills = skillMap(pc);
        bits.push(P.section("Occupation skills", P.ratings(
          occSkills.map((name) => {
            const hit = findSkill(skills, name);
            return [name, hit ? hit.value : "—"];
          }),
        )));
      }
      const weapons = weaponRows(pc);
      if (weapons.length) bits.push(P.section("Weapons", P.listBlock("", weapons)));
      const story = pc.backstory || {};
      const storyExtra = [];
      BACKSTORY_KEYS.forEach((k) => {
        if (BASE_BACKSTORY.has(k) || story[k] == null || story[k] === "") return;
        storyExtra.push(`${k.charAt(0).toUpperCase() + k.slice(1)}: ${story[k]}`);
      });
      Object.keys(story).forEach((k) => {
        if (BACKSTORY_KEYS.includes(k) || story[k] == null || story[k] === "") return;
        storyExtra.push(`${k}: ${story[k]}`);
      });
      if (storyExtra.length) {
        bits.push(`<details class="skill-more"><summary>Background</summary>${
          P.listBlock("", storyExtra)}</details>`);
      }
      return bits.join("");
    },
    pack(items, state) {
      const pc = (state && state.pc) || {};
      const label = P.packLabel(state, "Kit");
      const inv = items || [];
      const notes = gearNotes(pc);
      if (!inv.length && !notes.length) {
        return `<div class="seen"><div class="who">${P.esc(label)}</div>
          <div class="empty-state"><b>Empty kit</b>No carried gear or sheet notes yet.</div></div>`;
      }
      if (!inv.length) {
        return `<div class="seen"><div class="who">${P.esc(label)}</div>
          <p class="empty-line">Sheet gear (not yet in the pack inventory).</p>
          ${P.listBlock("", notes)}</div>`;
      }
      let html = `<div class="seen"><div class="who">${P.esc(label)}</div>${P.packCards(inv)}`;
      if (notes.length) html += `<p class="empty-line">Sheet notes</p>${P.listBlock("", notes)}`;
      return html + `</div>`;
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state && state.pc) || {};
      const skills = skillMap(pc);
      const chips = [];
      const seen = new Set();
      function addSkill(name, value) {
        const key = String(name).toLowerCase();
        if (seen.has(key)) return;
        seen.add(key);
        const pct = Number.isFinite(value) ? ` · ${value}%` : "";
        chips.push(P.chip(`${name}${pct}`, `I use ${name} to …`, {
          hint: "Percentile check",
          act: { type: "check", ability: name, difficulty: "regular" },
        }));
      }
      PLAY_SKILLS.forEach((name) => {
        const hit = findSkill(skills, name);
        if (hit) addSkill(hit.name, hit.value);
      });
      if (chips.length < 4) {
        P.pairs(skills)
          .filter(([, v]) => Number.isFinite(Number(v)) && Number(v) > 0)
          .sort((a, b) => Number(b[1]) - Number(a[1]))
          .forEach(([name, value]) => {
            if (chips.length >= 8) return;
            addSkill(name, Number(value));
          });
      }
      const luck = pc.luck != null ? pc.luck : pc.Luck;
      if (luck != null) {
        chips.push(P.chip(`Luck · ${luck}%`, "I push my Luck to …", {
          hint: "Luck roll",
          act: { type: "check", ability: "Luck", difficulty: "regular" },
        }));
      }
      const san = pc.sanity;
      const sanHint = (san != null && pc.max_sanity != null)
        ? `${san}/${pc.max_sanity}` : (san != null ? String(san) : "Sanity");
      // Fiction-facing Sanity stays a suggest; cost needs scene context.
      chips.push(P.chip("Face the unnatural",
        "I steady myself against the unnatural and take the Sanity cost if it comes.",
        { hint: `Sanity ${sanHint}` }));
      if (!chips.length) return parts;
      const block = `<div class="seen"><div class="who">Checks</div>${P.playsBlock(chips)}</div>`;
      return P.appendPlays(parts, block, "before");
    },
  });
})();
