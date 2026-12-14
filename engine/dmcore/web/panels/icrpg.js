/* RHSP panels for family: icrpg. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const STAT_ORDER = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
  const EFFORT_ORDER = ["Basic", "Weapons", "Guns", "Magic", "Ultimate"];

  function lootLabel(entry) {
    if (entry == null) return "";
    if (typeof entry === "string") return entry;
    return entry.name || entry.id || entry.title || "";
  }

  function effortPairs(effort) {
    const map = effort || {};
    const seen = new Set();
    const pairs = [];
    EFFORT_ORDER.forEach((key) => {
      if (map[key] == null) return;
      seen.add(key);
      pairs.push([key, `d${map[key]}`]);
    });
    P.pairs(map).forEach(([k, v]) => {
      if (!seen.has(k)) pairs.push([k, `d${v}`]);
    });
    return pairs;
  }

  function lootItems(pc, items) {
    const list = [];
    (pc.loot || []).forEach((entry) => {
      const name = lootLabel(entry);
      if (!name) return;
      list.push(typeof entry === "string" ? { name, kind: "loot" }
        : { ...entry, name, kind: entry.kind || "loot" });
    });
    (items || []).forEach((c) => {
      list.push(typeof c === "string" ? { name: c, kind: "loot" }
        : { ...c, kind: (c && c.kind) || "loot" });
    });
    return list;
  }

  P.register("icrpg", {
    youReplace: true,
    you(pc, system) {
      pc = pc || {};
      system = system || {};
      const hp = Number(pc.hp ?? 0);
      const max = Number(pc.max_hp ?? 0) || 1;
      const hearts = Math.max(1, Math.ceil(max / 10));
      let html = `<div class="hero-name">${P.esc(pc.name || "Hero")}</div>`;
      html += P.track("Hearts", hp, max);
      html += `<div class="ratings"><div class="rate"><span>Hearts</span><b>${P.esc(hearts)}</b></div></div>`;
      const mods = pc.stats || pc.modifiers || {};
      const names = (system.attributes && system.attributes.length) ? system.attributes : STAT_ORDER;
      const tiles = names.filter((k) => mods[k] != null).map((k) => P.stat(k, mods[k])).join("")
        || P.pairs(mods).map(([k, v]) => P.stat(k, v)).join("");
      if (tiles) html += `<div class="stats">${tiles}</div>`;
      const effort = effortPairs(pc.effort);
      if (effort.length) html += P.section("Effort dice", P.ratings(effort));
      const loot = (pc.loot || []).map(lootLabel).filter(Boolean);
      if (loot.length) html += P.section("Loot cards", P.listBlock("", loot));
      return html;
    },
    pack(items, state) {
      return P.framedPack("Loot", lootItems((state && state.pc) || {}, items),
        `<div class="empty-state"><b>No loot</b>Most of what you can do comes from loot cards.</div>`);
    },
    hands() { return null; },
    play(state, parts) {
      const pc = (state && state.pc) || {};
      const sys = (state && state.system) || {};
      const mods = pc.stats || pc.modifiers || {};
      const names = (sys.attributes && sys.attributes.length) ? sys.attributes : STAT_ORDER;
      const chips = [];
      const used = new Set();
      names.forEach((key) => {
        if (mods[key] == null) return;
        used.add(key);
        const bonus = Number(mods[key]) || 0;
        chips.push(P.chip(`Attempt ${key}`, `I attempt with ${key}`, {
          hint: `d20 ${bonus >= 0 ? `+${bonus}` : String(bonus)}`,
        }));
      });
      P.pairs(mods).forEach(([key, val]) => {
        if (used.has(key)) return;
        const bonus = Number(val) || 0;
        chips.push(P.chip(`Attempt ${key}`, `I attempt with ${key}`, {
          hint: `d20 ${bonus >= 0 ? `+${bonus}` : String(bonus)}`,
        }));
      });
      if (!chips.length) {
        chips.push(P.chip("Attempt", "I attempt", { hint: "d20 + stat vs room target" }));
      }
      chips.push(
        P.chip("Easy attempt", "I attempt easy", { hint: "Target − 3" }),
        P.chip("Hard attempt", "I attempt hard", { hint: "Target + 3" }),
        P.chip("Roll effort", "I roll effort", { hint: "Effort die vs hearts" }),
      );
      const block = `<div class="seen"><div class="who">Attempts</div>${P.playsBlock(chips)}</div>`;
      return P.appendPlays(parts, block, "before");
    },
  });
})();