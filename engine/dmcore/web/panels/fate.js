/* RHSP panels for family: fate. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  const CONSEQUENCE_SLOTS = [["mild", 2], ["moderate", 4], ["severe", 6]];
  const LADDER = {
    8: "Legendary", 7: "Epic", 6: "Fantastic", 5: "Superb", 4: "Great",
    3: "Good", 2: "Fair", 1: "Average", 0: "Mediocre",
    "-1": "Poor", "-2": "Terrible",
  };
  const ACTIONS = [
    ["Create advantage", "create"],
    ["Overcome", "overcome"],
    ["Attack", "attack"],
    ["Defend", "defend"],
  ];

  function shortAspect(text, max) {
    const s = String(text || "").trim();
    const lim = max || 28;
    return s.length <= lim ? s : s.slice(0, lim - 1) + "…";
  }

  function aspectList(pc) {
    return (pc.aspects || []).map((a) => {
      if (a && typeof a === "object") {
        return Object.entries(a).map(([k, v]) => `${k}: ${v}`).join(" · ").trim();
      }
      return String(a || "").trim();
    }).filter(Boolean);
  }

  function stuntList(pc) {
    return (pc.stunts || []).map((a) => String(a || "").trim()).filter(Boolean);
  }

  function ladderLabel(bonus) {
    const n = Number(bonus) || 0;
    const name = LADDER[String(n)] || LADDER[n];
    return name ? `${name} (${P.signed(n)})` : P.signed(n);
  }

  function stressBoxes(label, boxes) {
    if (!Array.isArray(boxes) || !boxes.length) return "";
    return P.stat(label, boxes.map((b) => `[${b}]`).join(" ") || "—");
  }

  function topSkill(pc) {
    let best = null;
    P.pairs(pc.skills || {}).forEach(([name, v]) => {
      const n = Number(v) || 0;
      if (!best || n > best.value) best = { name, value: n };
    });
    return best || { name: "Athletics", value: 0 };
  }

  P.register("fate", {
    youReplace: false,
    you(pc) {
      pc = pc || {};
      let html = "";
      const phys = stressBoxes("Physical stress", pc.physical_stress);
      const ment = stressBoxes("Mental stress", pc.mental_stress);
      if (phys || ment) html += `<div class="stats">${phys}${ment}</div>`;
      const byRank = Object.create(null);
      P.pairs(pc.skills || {}).forEach(([name, v]) => {
        const bonus = Number(v) || 0;
        (byRank[String(bonus)] = byRank[String(bonus)] || []).push(name);
      });
      const ranks = Object.keys(byRank).map(Number).sort((a, b) => b - a);
      if (ranks.length) {
        html += P.section("Skill pyramid", P.listBlock("", ranks.map((rank) =>
          `${ladderLabel(rank)}: ${(byRank[String(rank)] || []).slice().sort().join(", ")}`)));
      }
      const cons = (pc.consequences && typeof pc.consequences === "object")
        ? pc.consequences : {};
      html += P.section("Consequences", P.listBlock("", CONSEQUENCE_SLOTS.map(([sev, absorb]) => {
        const raw = cons[sev];
        const title = sev.charAt(0).toUpperCase() + sev.slice(1);
        const filled = raw != null && String(raw).trim() !== "";
        return filled ? `${title} (−${absorb}): ${String(raw).trim()}`
          : `${title} (−${absorb}): free`;
      })));
      return html;
    },
    pack(items, state) {
      const pc = ((state || {}).pc) || {};
      const stunts = stuntList(pc);
      let html = stunts.length
        ? P.section("Stunts", P.listBlock("", stunts))
        : P.section("Stunts", `<p class="empty-line">No stunts on the sheet yet.</p>`);
      const list = items || [];
      html += list.length
        ? P.section("Inventory", P.packCards(list))
        : P.section("Inventory", `<p class="empty-line">Nothing carried.</p>`);
      return html;
    },
    hands(state) {
      const pc = (state || {}).pc || {};
      const sys = (state || {}).system || {};
      const label = (sys.labels && sys.labels.hands) || "Fate points";
      const fp = Number(pc.fate_points ?? pc.pool ?? 3);
      const refresh = Number(pc.refresh ?? 3) || 3;
      const aspects = aspectList(pc);
      const skill = topSkill(pc);
      let body = P.track("Fate points", fp, refresh, "mind");
      body += `<p class="empty-line">Spend to invoke; gain one when you accept a compel.</p><div class="plays">`;
      if (aspects.length) {
        aspects.forEach((a) => {
          const short = shortAspect(a);
          const canInvoke = fp > 0;
          body += P.chip(`Invoke ${short}`, `Invoke ${a} for +2`, {
            hint: canInvoke ? `${skill.name} +2` : "No fate points",
            disabled: !canInvoke,
            act: canInvoke ? {
              type: "check", ability: skill.name, invokes: 1, purpose: "invoke",
              dc: 0,
            } : undefined,
          });
          body += P.chip(`Compel: ${short}`, `Accept a compel on ${a}`);
        });
      } else {
        body += P.chip("Invoke an aspect", "Invoke an aspect for +2", {
          hint: fp > 0 ? `${skill.name} +2` : "No fate points",
          disabled: fp <= 0,
          act: fp > 0 ? {
            type: "check", ability: skill.name, invokes: 1, purpose: "invoke",
            dc: 0,
          } : undefined,
        });
        body += P.chip("Accept a compel", "Accept a compel");
      }
      body += `</div>`;
      return P.section(label, body);
    },
    play(state, parts) {
      const pc = (state || {}).pc || {};
      const skill = topSkill(pc);
      const aspects = aspectList(pc);
      const chips = ACTIONS.map(([label, purpose]) =>
        P.chip(label, label, {
          hint: `${skill.name} ${P.signed(skill.value)}`,
          act: { type: "check", ability: skill.name, purpose, dc: 0 },
        }));
      aspects.forEach((a) => {
        const fp = Number(pc.fate_points ?? pc.pool ?? 0);
        chips.push(P.chip(`Invoke ${shortAspect(a)}`, `Invoke ${a}`, {
          hint: fp > 0 ? "Spend fate point" : "No fate points",
          disabled: fp <= 0,
          act: fp > 0 ? {
            type: "check", ability: skill.name, invokes: 1, purpose: "invoke",
            dc: 0,
          } : undefined,
        }));
      });
      const block = `<div class="seen"><div class="who">Four actions</div>${P.playsBlock(chips)}</div>`;
      return P.appendPlays(parts, block, "before");
    },
  });
})();
