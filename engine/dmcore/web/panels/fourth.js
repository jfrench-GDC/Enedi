/* RHSP panels for family: fourth. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const DEFENSE_ORDER = ["AC", "Armor Class", "Fortitude", "Fort", "Reflex", "Ref", "Will"];

  function powerNames(pc) {
    const out = [];
    const seen = new Set();
    function add(v) {
      if (v == null || v === "") return;
      if (typeof v === "object") {
        add(v.name || v.id || v.power || v.title || "");
        return;
      }
      const s = String(v).trim();
      if (!s) return;
      const key = s.toLowerCase();
      if (seen.has(key)) return;
      seen.add(key);
      out.push(s);
    }
    (pc.traits || []).forEach(add);
    (pc.powers || []).forEach(add);
    return out;
  }

  function defensePairs(pc) {
    const stats = pc.stats || {};
    const pairs = [];
    const used = new Set();
    function push(label, value) {
      if (value == null || value === "") return;
      const key = String(label).toLowerCase();
      if (used.has(key)) return;
      used.add(key);
      pairs.push([label, value]);
    }
    DEFENSE_ORDER.forEach((k) => {
      if (stats[k] == null) return;
      const label = k === "Armor Class" ? "AC"
        : k === "Fort" ? "Fortitude"
          : k === "Ref" ? "Reflex" : k;
      push(label, stats[k]);
    });
    P.pairs(stats).forEach(([k, v]) => {
      if (/^(ac|armor|fort|reflex|will|defen)/i.test(k)) push(k, v);
    });
    return pairs;
  }

  function surgeCounts(pc) {
    const maxHp = Number(pc.max_hp ?? pc.hp ?? 0);
    const fallback = (Number.isFinite(maxHp) && maxHp > 0)
      ? Math.max(1, Math.floor(maxHp / 6)) : 6;
    const max = pc.max_surges != null && pc.max_surges !== ""
      ? Number(pc.max_surges) : fallback;
    const maxSafe = Number.isFinite(max) && max > 0 ? max : fallback;
    const cur = pc.surges != null && pc.surges !== ""
      ? Number(pc.surges) : maxSafe;
    return {
      surges: Number.isFinite(cur) ? Math.max(0, cur) : maxSafe,
      maxSurges: maxSafe,
    };
  }

  P.register("fourth", {
    youReplace: false,
    you(pc) {
      pc = pc || {};
      let html = "";
      const defs = defensePairs(pc);
      if (defs.length) html += P.section("Defenses", P.ratings(defs));
      if (pc.background) html += P.section("Class / role", P.listBlock("", [pc.background]));
      const powers = powerNames(pc);
      if (powers.length) html += P.section("Powers", P.listBlock("", powers));
      const skills = P.pairs(pc.skills || {}).sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
      if (skills.length) html += P.section("Skills", P.ratings(skills));
      return html;
    },
    pack(items) {
      return P.framedPack("Gear", items,
        `<div class="empty-state"><b>No gear</b>Arms, implements, and kit will show here.</div>`);
    },
    hands(state) {
      const pc = ((state || {}).pc) || {};
      const sys = ((state || {}).system) || {};
      const label = (sys.labels && sys.labels.hands) || "Surges";
      const { surges, maxSurges } = surgeCounts(pc);
      let body = P.track("Healing surges", surges, maxSurges);
      const chips = [
        P.chip("Spend healing surge", "Spend a healing surge to regain hit points.",
          surges > 0 ? undefined : { disabled: true, hint: "No surges left" }),
      ];
      const powers = powerNames(pc);
      if (powers.length) {
        powers.forEach((name) => {
          chips.push(P.chip(`Use encounter power · ${name}`, `Use encounter power ${name}.`));
        });
      } else {
        chips.push(P.chip("Use encounter power …", "Use encounter power …"));
      }
      body += `<div class="hand">${chips.join("")}</div>`;
      return P.section(label, body);
    },
    play(state, parts) {
      const powers = powerNames(((state || {}).pc) || {});
      if (!powers.length) return parts;
      return P.appendPlays(parts, P.playsBlock(
        powers.map((name) => P.chip(name, `I use ${name}.`)),
      ), "before");
    },
  });
})();
