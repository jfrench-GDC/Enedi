/* RHSP panels for family: osr. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const SAVE_ORDER = ["Death", "Wands", "Paralysis", "Breath", "Spells"];
  const SAVE_LOOKUP = Object.create(null);
  SAVE_ORDER.forEach((n) => { SAVE_LOOKUP[n.toLowerCase()] = n; });
  const THIEF_HINTS = [
    "open locks", "remove traps", "find traps", "climb walls", "hear noise",
    "move silently", "hide in shadows", "pick pockets", "climb", "sneak",
    "hide", "locks", "traps", "pick pocket",
  ];

  function savePairs(pc) {
    const pools = Object.assign({}, pc.saves || {}, pc.stats || {}, pc.pools || {});
    const found = [];
    const seen = Object.create(null);
    SAVE_ORDER.forEach((name) => {
      const key = Object.keys(pools).find((k) => SAVE_LOOKUP[String(k).toLowerCase()] === name);
      if (key != null) {
        found.push([name, pools[key]]);
        seen[String(key).toLowerCase()] = true;
      }
    });
    return found;
  }

  function isThiefSkill(name) {
    const n = String(name || "").toLowerCase();
    if (n === "attack" || SAVE_LOOKUP[n]) return false;
    return THIEF_HINTS.some((h) => n.includes(h) || h.includes(n));
  }

  function thiefPairs(pc) {
    return P.pairs(pc.skills || pc.pools || {})
      .filter(([k]) => isThiefSkill(k))
      .sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
  }

  function fmtTarget(v) {
    const n = Number(v);
    return Number.isFinite(n) ? String(n) : String(v ?? "—");
  }

  function fmtPct(v) {
    const n = Number(v);
    return Number.isFinite(n) ? `${n}%` : String(v ?? "—");
  }

  P.register("osr", {
    youReplace: false,
    you(pc) {
      pc = pc || {};
      let html = "";
      const identity = [];
      const cls = String(pc.class || pc.background || pc.occupation || "").trim();
      if (cls) identity.push(P.stat("Class", cls));
      if (pc.level != null) identity.push(P.stat("Level", pc.level));
      if (pc.to_hit != null && pc.to_hit !== "") {
        identity.push(P.stat("To hit", P.signed(Number(pc.to_hit) || 0)));
      }
      if (pc.ac != null && pc.ac !== "") identity.push(P.stat("AC", pc.ac));
      if (pc.damage != null && pc.damage !== "") identity.push(P.stat("Damage", pc.damage));
      if (identity.length) {
        html += P.section("Adventurer", `<div class="stats">${identity.join("")}</div>`);
      }
      const saves = savePairs(pc);
      if (saves.length) {
        html += P.section("Saving throws", P.ratings(saves.map(([k, v]) => [k, fmtTarget(v)])));
      }
      const thief = thiefPairs(pc);
      if (thief.length) {
        html += P.section("Thief skills", P.ratings(thief.map(([k, v]) => [k, fmtPct(v)])));
      }
      return html;
    },
    pack(items) {
      return P.framedPack("Gear", items,
        `<div class="empty-state"><b>Gear</b>Empty pack — torches, rations, and rope wait elsewhere.</div>`);
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state && state.pc) || {};
      const th = pc.to_hit != null ? P.signed(Number(pc.to_hit) || 0) : null;
      const chips = [
        P.chip(th != null ? `Attack (${th})` : "Attack", "Attack …", { hint: "To-hit" }),
        P.chip("Search", "Search the room …", { hint: "1-in-6 chance" }),
        P.chip("Listen", "Listen at the door …", { hint: "1-in-6 chance" }),
        P.chip("Force door", "Force the door …", { hint: "Dungeon chance" }),
      ];
      savePairs(pc).forEach(([name, raw]) => {
        chips.push(P.chip(`Save · ${name}`, `Save ${name} …`, { hint: `Target ${fmtTarget(raw)}` }));
      });
      thiefPairs(pc).slice(0, 8).forEach(([name, raw]) => {
        chips.push(P.chip(name, `Use ${name} …`, { hint: fmtPct(raw) }));
      });
      return P.appendPlays(parts, P.playsBlock(chips), "before");
    },
  });
})();
