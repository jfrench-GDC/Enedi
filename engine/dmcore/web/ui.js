/* Shared table widgets.
   The player screen is the developed set: a body track, stat tiles, a rating
   list, a pack card, and a way out. The GM screen draws the same sheet from
   here instead of keeping a second copy. */
(function (global) {
  const DICE_ATTRS = ["Brawn", "Finesse", "Vision", "Resolve"];

  function esc(s) {
    return String(s ?? "").replace(/[&<>"']/g, (c) => (
      { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]
    ));
  }

  function initials(name) {
    const parts = String(name || "").trim().split(/\s+/).filter(Boolean);
    if (!parts.length) return "?";
    if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
    return (parts[0][0] + parts[parts.length - 1][0]).toUpperCase();
  }

  function signed(n) {
    return (Number(n) >= 0 ? "+" : "") + Number(n);
  }

  function track(label, current, max, kind) {
    const top = Number(max);
    const span = Number.isFinite(top) && top > 0 ? top : 1;
    const now = Number(current);
    const pct = Number.isFinite(now) ? Math.max(0, Math.min(100, (now / span) * 100)) : 0;
    const bar = kind === "mind" ? "bar mind" : "bar";
    return `<div class="track"><span>${esc(label)}</span><div class="${bar}"><i style="width:${pct}%"></i></div><b>${esc(current)}/${esc(max)}</b></div>`;
  }

  function stat(label, value, note) {
    const extra = note ? `<em>${esc(note)}</em>` : "";
    return `<div class="stat"><div class="k">${esc(label)}</div><div class="v">${esc(value)}${extra}</div></div>`;
  }

  function ratings(pairs) {
    if (!pairs || !pairs.length) return "";
    return `<div class="ratings">${pairs.map(([k, v]) =>
      `<div class="rate"><span>${esc(k)}</span><b>${esc(v)}</b></div>`).join("")}</div>`;
  }

  function facePts(face) {
    if (!face || typeof face !== "object") return 0;
    return Object.values(face).reduce((n, v) => n + Number(v || 0), 0);
  }

  function faceLabel(face) {
    if (!face || typeof face !== "object") return "blank";
    const parts = Object.entries(face)
      .filter(([, v]) => Number(v) > 0)
      .map(([k, v]) => `${k} ${v}`);
    return parts.length ? parts.join(" · ") : "blank";
  }

  function progressPanel(pc) {
    const points = Number(pc.face_points || 0);
    // Spend UI only after a level-up / award — hide the die chart at 0 points.
    if (points <= 0) return "";
    const unlocked = Number(pc.dice_unlocked || 2);
    const dice = Array.isArray(pc.dice) ? pc.dice : [];
    if (!dice.length) return "";
    let html = `<div class="progress">
      <div class="progress-head">
        <span>Face-points</span>
        <b>${esc(points)}</b>
      </div>`;
    html += `<div class="progress-dice">${dice.map((die, di) => {
      const id = die.id || `die-${di}`;
      const faces = die.faces || [];
      const slotLocked = di >= unlocked;
      return `<div class="progress-die${slotLocked ? " locked" : ""}">
        <div class="progress-die-id">Die ${di + 1}${slotLocked ? " · locked" : ""}</div>
        <div class="progress-faces">${faces.map((face, fi) => {
          const pts = facePts(face);
          const room = Math.max(0, 3 - pts);
          const canSpend = !slotLocked && points > 0 && room > 0;
          const attrs = DICE_ATTRS.map((a) =>
            `<button type="button" class="pip-spend" data-die="${esc(di)}" data-face="${esc(fi)}"
              data-attribute="${esc(a)}" ${canSpend ? "" : "disabled"} title="Spend 1 on ${esc(a)}">${esc(a[0])}</button>`
          ).join("");
          return `<div class="progress-face">
            <div class="progress-face-label"><b>${esc(fi + 1)}</b> ${esc(faceLabel(face))}</div>
            <div class="progress-face-spend">${attrs}</div>
          </div>`;
        }).join("")}</div>
      </div>`;
    }).join("")}</div></div>`;
    return html;
  }

  function documentHtml(title, body) {
    const raw = String(body || "").trim();
    if (!raw) return "";
    const chunks = raw.split(/\n\s*\n/).map((p) => p.trim()).filter(Boolean);
    const paras = (chunks.length ? chunks : [raw])
      .map((p) => `<p>${esc(p.replace(/\n/g, " "))}</p>`)
      .join("");
    return `<aside class="document" aria-label="${esc(title || "Document")}">`
      + `<div class="document-title">${esc(title || "Document")}</div>`
      + `<div class="document-body">${paras}</div>`
      + `</aside>`;
  }

  function journalEntryRow(e, opts) {
    opts = opts || {};
    const id = esc(e.id || e.title || "entry");
    const status = String(e.status || "").toLowerCase();
    const mark = (status === "new" || status === "updated")
      ? `<i class="journal-mark ${esc(status)}" title="${esc(status)}"></i>`
      : "";
    const kind = e.kind ? `<span class="journal-kind">${esc(e.kind)}</span>` : "";
    const parts = [];
    // Page ink first (same layout as reading in play), then Charles' note.
    if (e.page) {
      parts.push(documentHtml(e.page_name || e.title || "Document", e.page));
    }
    if (e.text) parts.push(`<p>${esc(e.text)}</p>`);
    (e.expansions || []).forEach((x) => {
      if (x && x.text) parts.push(`<p class="journal-expand">${esc(x.text)}</p>`);
    });
    if (opts.extraBody) {
      // Default: text. Pass extraTrustedHtml:true only for pre-escaped HTML.
      parts.push(opts.extraTrustedHtml
        ? opts.extraBody
        : `<p>${esc(String(opts.extraBody))}</p>`);
    }
    const body = parts.length
      ? `<div class="journal-body">${parts.join("")}</div>`
      : `<div class="journal-body"><p class="empty-line">Nothing written yet.</p></div>`;
    const open = opts.open ? " open" : "";
    const gearKind = e.kind ? ` data-gear-kind="${esc(e.kind)}"` : "";
    return `<details class="journal-entry status-${esc(status || "reviewed")}" data-journal-id="${id}"${gearKind}${open}>`
      + `<summary>${mark}<span class="journal-title">${esc(e.title || "Entry")}</span>${kind}</summary>`
      + `${body}</details>`;
  }

  function journalSectionEmpty(label) {
    return `<div class="empty-state"><b>${esc(label)}</b>Nothing written for this port yet.</div>`;
  }

  function helpSection(title, rows) {
    const list = (rows || []).filter((e) => e && (e.title || e.text));
    if (!list.length) return "";
    return `<div class="journal-block"><div class="who">${esc(title)}</div>${list.map((e) => {
      const body = e.text
        ? `<div class="journal-body"><p>${esc(e.text)}</p></div>`
        : `<div class="journal-body"><p class="empty-line">No further note.</p></div>`;
      return `<details class="journal-entry" data-journal-id="help:${esc(e.id || e.title || "entry")}">`
        + `<summary><span class="journal-title">${esc(e.title || "Help")}</span>`
        + `<span class="journal-kind">help</span></summary>${body}</details>`;
    }).join("")}</div>`;
  }

  function journalPanel(objectives, journal, codex, system) {
    const aims = (objectives || []).filter((o) => o && o.name);
    const notes = ((codex && codex.scenario) || journal || [])
      .filter((e) => e && (e.title || e.text));
    const locations = (codex && codex.locations) || [];
    const evidence = (codex && codex.evidence) || [];
    const enemies = (codex && codex.enemies) || [];
    const gear = (codex && codex.gear) || [];
    const help = (system && system.help) || {};
    const helpPlay = help.play || [];
    const helpRun = help.run || [];
    const helpCount = helpPlay.length + helpRun.length;
    const counts = {
      scenario: notes.length + aims.length,
      locations: locations.length,
      evidence: evidence.length,
      enemies: enemies.length,
      gear: gear.length,
      help: helpCount,
    };
    const catalog = [
      ["scenario", "Scenario"],
      ["locations", "Locations"],
      ["evidence", "Evidence"],
      ["enemies", "Enemies"],
      ["gear", "Gear"],
      ["help", "Help"],
    ];
    const allowed = Array.isArray(system && system.journal) && system.journal.length
      ? system.journal.map((id) => String(id || "").trim()).filter(Boolean)
      : catalog.map(([id]) => id);
    const tabs = catalog.filter(([id]) => allowed.includes(id));
    if (!tabs.length) tabs.push(["scenario", "Scenario"], ["help", "Help"]);
    const tabIcon = (id) => {
      const common = `class="journal-tab-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"`;
      if (id === "scenario") {
        return `<svg ${common}><path d="M5 20V5.8l7-2.3 7 2.3V20"/><path d="M12 3.5v16.5"/><path d="M8 9h2.2M8 12h2.2M13.8 9H16M13.8 12H16"/></svg>`;
      }
      if (id === "locations") {
        return `<svg ${common}><path d="M5 20V10.2L12 4l7 6.2V20"/><path d="M9.2 20v-5.2c0-1.6 1.1-2.6 2.8-2.6s2.8 1 2.8 2.6V20"/><path d="M5 10.2h14"/></svg>`;
      }
      if (id === "evidence") {
        return `<svg ${common}><circle cx="10.5" cy="10.5" r="5.2"/><path d="M14.4 14.4 19 19"/><path d="M8.4 10.5h4.2M10.5 8.4v4.2"/></svg>`;
      }
      if (id === "enemies") {
        return `<svg ${common}><path d="M8.2 4.5 5.5 7.2l5.8 5.8 1.4-1.4z"/><path d="M15.8 4.5 18.5 7.2l-5.8 5.8-1.4-1.4z"/><path d="M12 13.5v6M9.5 19.5h5"/></svg>`;
      }
      if (id === "gear") {
        return `<svg ${common}><path d="M5.4 10.6h13.2l1.1 10H4.3z"/><path d="M5.4 10.6c.2-1.3 1.8-2.5 3.4-2.5h6.4c1.6 0 3.2 1.2 3.4 2.5"/><path d="M8.2 8.1V6.5c0-2.1 1.7-3.5 3.8-3.5s3.8 1.4 3.8 3.5v1.6"/></svg>`;
      }
      return `<svg ${common}><circle cx="12" cy="12" r="8.2"/><path d="M12 10.8v5.2"/><circle cx="12" cy="7.8" r=".9" fill="currentColor" stroke="none"/></svg>`;
    };
    const show = (id) => tabs.some(([tabId]) => tabId === id);
    let html = `<div class="journal" data-journal-root="1">`;
    html += `<div class="journal-nav" role="tablist">`;
    tabs.forEach(([id, label], i) => {
      const on = i === 0;
      const n = counts[id] || 0;
      const countClass = n ? " has-count" : "";
      const onClass = on ? " journal-tab-on" : "";
      const badge = n ? `<em>${n}</em>` : "";
      html += `<button type="button" class="journal-tab${onClass}${countClass}" data-journal-tab="${id}" role="tab" aria-selected="${on ? "true" : "false"}" aria-label="${esc(label)}${n ? ` (${n})` : ""}">`
        + tabIcon(id)
        + `<span class="journal-tab-label">${esc(label)}</span>${badge}</button>`;
    });
    html += `</div>`;

    if (show("scenario")) {
      html += `<div class="journal-pane journal-pane-on" data-journal-pane="scenario">`;
      if (!aims.length && !notes.length) {
        html += journalSectionEmpty("Scenario");
      } else {
        if (aims.length) {
          html += `<div class="journal-block"><div class="who">Aims</div>${aims.map((o) => {
            const body = o.description
              ? `<div class="journal-body"><p>${esc(o.description)}</p></div>`
              : `<div class="journal-body"><p class="empty-line">No further note.</p></div>`;
            return `<details class="journal-entry journal-aim" data-journal-id="aim:${esc(o.name)}">`
              + `<summary><span class="journal-title">${esc(o.name)}</span>`
              + `<span class="journal-kind">${esc(o.status || "open")}</span></summary>${body}</details>`;
          }).join("")}</div>`;
        }
        if (notes.length) {
          html += `<div class="journal-block"><div class="who">Entries</div>${notes.map((e) =>
            journalEntryRow(e)).join("")}</div>`;
        }
      }
      html += `</div>`;
    }

    if (show("locations")) {
      html += `<div class="journal-pane" data-journal-pane="locations" hidden>`;
      html += locations.length
        ? `<div class="journal-block">${locations.map((e) => journalEntryRow(e)).join("")}</div>`
        : journalSectionEmpty("Locations");
      html += `</div>`;
    }

    if (show("evidence")) {
      html += `<div class="journal-pane" data-journal-pane="evidence" hidden>`;
      html += evidence.length
        ? `<div class="journal-block">${evidence.map((e) => journalEntryRow(e)).join("")}</div>`
        : journalSectionEmpty("Evidence");
      html += `</div>`;
    }

    if (show("enemies")) {
      html += `<div class="journal-pane" data-journal-pane="enemies" hidden>`;
      html += enemies.length
        ? `<div class="journal-block">${enemies.map((e) => journalEntryRow(e)).join("")}</div>`
        : journalSectionEmpty("Enemies");
      html += `</div>`;
    }

    if (show("gear")) {
      html += `<div class="journal-pane" data-journal-pane="gear" hidden>`;
      if (!gear.length) {
        html += journalSectionEmpty("Gear");
      } else {
        const kinds = [];
        gear.forEach((e) => {
          const k = String(e.kind || "item");
          if (!kinds.includes(k)) kinds.push(k);
        });
        html += `<div class="journal-filters">`
          + `<button type="button" class="journal-chip journal-chip-on" data-gear-filter="all">All</button>`
          + kinds.map((k) =>
            `<button type="button" class="journal-chip" data-gear-filter="${esc(k)}">${esc(k)}</button>`
          ).join("")
          + `</div>`;
        html += `<div class="journal-block">${gear.map((e) => journalEntryRow(e)).join("")}</div>`;
      }
      html += `</div>`;
    }

    if (show("help")) {
      html += `<div class="journal-pane" data-journal-pane="help" hidden>`;
      if (!helpCount) {
        html += `<div class="empty-state"><b>Help</b>No play/run guide for this ruleset yet.</div>`;
      } else {
        const sysName = (system && (system.name || system.id)) || "This ruleset";
        html += `<div class="journal-block"><div class="who">${esc(sysName)}</div>`
          + `<p class="empty-line">How to play and run these procedures at this table.</p></div>`;
        html += helpSection("How to play", helpPlay);
        html += helpSection("How to run", helpRun);
      }
      html += `</div>`;
    }

    html += `</div>`;
    return html;
  }

  function sheet(pc, system) {
    pc = pc || {};
    system = system || {};
    const hp = Number(pc.hp ?? 0);
    const max = Number(pc.max_hp ?? 0) || 1;
    let tiles = "";
    let extra = "";
    const sheetKind = system.sheet || "dice";
    if (sheetKind === "percentile") {
      const order = ["STR", "CON", "SIZ", "DEX", "APP", "INT", "POW", "EDU"];
      const chars = pc.characteristics || {};
      tiles = order.filter((k) => chars[k] != null).map((k) => stat(k, chars[k])).join("")
        || Object.entries(chars).map(([k, v]) => stat(k, v)).join("");
      if (pc.mov != null) tiles += stat("MOV", pc.mov);
      if (pc.build != null) tiles += stat("Build", pc.build);
      if (pc.damage_bonus != null) tiles += stat("DB", pc.damage_bonus);
      if (pc.luck != null) tiles += stat("Luck", pc.luck);
      if (pc.magic_points != null) {
        extra += track("Magic", pc.magic_points, pc.max_magic_points ?? pc.magic_points, "mind");
      }
      if (pc.occupation) {
        extra += `<div class="ratings"><div class="rating"><span>${esc(pc.occupation)}</span></div></div>`;
      }
      const skills = Object.entries(pc.skills || {})
        .sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
      const top = skills.slice(0, 10);
      extra += ratings(top);
      if (skills.length > top.length) {
        extra += `<details class="skill-more"><summary>All skills (${skills.length})</summary>${
          ratings(skills)}</details>`;
      }
      const weapons = (pc.weapons || []).filter((w) => w && w.name);
      if (weapons.length) {
        extra += `<div class="ratings">${weapons.map((w) =>
          `<div class="rating"><span>${esc(w.name)}${w.damage ? ` — ${esc(w.damage)}` : ""}</span></div>`
        ).join("")}</div>`;
      }
      const story = pc.backstory || {};
      const storyBits = ["personal", "traits", "injuries", "phobias"]
        .map((k) => story[k]).filter(Boolean);
      if (storyBits.length) {
        extra += `<details class="skill-more"><summary>Backstory</summary><div class="ratings">${
          storyBits.map((t) => `<div class="rating"><span>${esc(t)}</span></div>`).join("")
        }</div></details>`;
      }
    } else if (sheetKind === "dice") {
      tiles = DICE_ATTRS.map((a) => {
        const pts = Number((pc.stats || {})[a] || 0);
        const profN = Number((pc.proficiency || {})[a] || 0);
        return stat(a, pts, profN ? signed(profN) : "");
      }).join("");
    } else if (sheetKind === "highest") {
      const actions = Object.entries(pc.actions || pc.skills || {})
        .filter(([, v]) => Number(v) > 0);
      tiles = actions.map(([k, v]) => stat(k, v)).join("");
      const stress = Number(pc.stress ?? pc.sanity ?? 0);
      const stressMax = Number(pc.max_stress ?? pc.max_sanity ?? 9) || 9;
      extra = track("Stress", stress, stressMax, "mind");
      if (pc.trauma != null) extra += track("Trauma", pc.trauma, 4, "mind");
      if (pc.harm) extra += `<div class="ratings">${esc(String(pc.harm))}</div>`;
      const specials = (pc.traits || []).map((a) =>
        `<div class="rating"><span>${esc(a)}</span></div>`).join("");
      if (specials) extra += `<div class="ratings">${specials}</div>`;
    } else if (sheetKind === "spend") {
      const inv = Object.entries(pc.investigative || pc.skills || {});
      const gen = Object.entries(pc.general || pc.pools || {});
      tiles = gen.map(([k, v]) => stat(k, v)).join("");
      extra = ratings(inv.slice(0, 12));
    } else if (sheetKind === "fudge") {
      const aspects = (pc.aspects || []).map((a) => {
        const label = (a && typeof a === "object")
          ? Object.entries(a).map(([k, v]) => `${k}: ${v}`).join(" · ")
          : a;
        return `<div class="rating"><span>${esc(label)}</span></div>`;
      }).join("");
      const skills = Object.entries(pc.skills || {})
        .filter(([, v]) => Number(v) !== 0)
        .sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0));
      tiles = skills.map(([k, v]) => stat(k, signed(Number(v) || 0))).join("");
      extra = aspects ? `<div class="ratings">${aspects}</div>` : "";
      const stunts = (pc.stunts || []).map((a) =>
        `<div class="rating"><span>${esc(a)}</span></div>`).join("");
      if (stunts) extra += `<div class="ratings">${stunts}</div>`;
      const fp = Number(pc.fate_points ?? pc.pool ?? 3);
      extra += track("Fate points", fp, Number(pc.refresh ?? 3) || 3, "mind");
    } else if (sheetKind === "rank") {
      const ranks = pc.ranks || pc.attributes || pc.stats || {};
      const names = (system.attributes && system.attributes.length)
        ? system.attributes : Object.keys(ranks);
      tiles = names.map((a) => stat(a, ranks[a] ?? "—")).join("");
      const powers = (pc.powers || []).map((a) =>
        `<div class="rating"><span>${esc(a)}</span></div>`).join("");
      if (powers) extra = `<div class="ratings">${powers}</div>`;
      if (pc.stuff != null) extra += stat("Stuff", pc.stuff);
    } else if (sheetKind === "hits") {
      tiles = "";
      if (pc.heritage) tiles += stat("Heritage", pc.heritage);
      if (pc.weapon_group) tiles += stat("Weapons", pc.weapon_group);
      const traits = (pc.traits || []).map((a) =>
        `<div class="rating"><span>${esc(a)}</span></div>`).join("");
      if (traits) extra = `<div class="ratings">${traits}</div>`;
    } else if (sheetKind === "storyteller" || sheetKind === "set") {
      const attrs = pc.attributes || pc.stats || pc.characteristics || {};
      const names = (system.attributes && system.attributes.length)
        ? system.attributes : Object.keys(attrs);
      tiles = names.map((a) => stat(a, attrs[a] ?? 0)).join("");
      const skills = Object.entries(pc.skills || pc.abilities || {});
      if (skills.length) extra = ratings(skills.slice(0, 12));
    } else if (sheetKind === "icrpg") {
      const mods = pc.stats || pc.modifiers || {};
      tiles = Object.entries(mods).map(([k, v]) => stat(k, v)).join("");
      const effort = Object.entries(pc.effort || {});
      if (effort.length) extra = ratings(effort);
      const loot = (pc.loot || []).map((a) =>
        `<div class="rating"><span>${esc(a)}</span></div>`).join("");
      if (loot) extra += `<div class="ratings">${loot}</div>`;
    } else if (sheetKind === "under3d6") {
      const attrs = pc.attributes || {};
      tiles = Object.entries(attrs).map(([k, v]) => stat(k, v)).join("");
      const secondary = Object.entries(pc.stats || {});
      if (secondary.length) extra = ratings(secondary.slice(0, 8));
      const skills = Object.entries(pc.skills || {});
      if (skills.length) extra += ratings(skills.slice(0, 8));
      if (pc.fp != null) extra += track("FP", pc.fp, pc.fp, "mind");
    } else if (sheetKind === "quorum") {
      // Protocol seat: Attention + role. No D&D ability dump, AC, or Body track.
      tiles = "";
      extra = "";
    } else {
      // d20 / fifth / fourth / osr / written
      const mods = pc.modifiers || pc.abilities || pc.attributes || pc.stats || {};
      const names = (system.attributes && system.attributes.length)
        ? system.attributes : Object.keys(mods);
      tiles = names.map((a) => stat(a, mods[a] ?? 0)).join("");
      const skills = Object.entries(pc.skills || {});
      if (skills.length) {
        const top = skills.sort((a, b) => Number(b[1] || 0) - Number(a[1] || 0)).slice(0, 8);
        extra = ratings(top);
      }
      if (pc.background) {
        extra += `<div class="ratings"><div class="rating"><span>${esc(pc.background)}</span></div></div>`;
      }
    }
    if (sheetKind !== "percentile" && sheetKind !== "fudge" && sheetKind !== "rank"
        && sheetKind !== "highest" && sheetKind !== "quorum" && pc.ac != null) {
      tiles += stat("AC", pc.ac);
    }
    const mindLabel = (system.labels && system.labels.sanity) || "Sanity";
    const mind = system.sanity === false || sheetKind === "highest" || sheetKind === "fudge"
      || sheetKind === "quorum"
      ? ""
      : track(mindLabel, pc.sanity ?? "—", pc.max_sanity ?? "—", "mind");
    const bodyLabel = sheetKind === "highest" ? "Harm" : (sheetKind === "fudge" ? "Stress" : "Body");
    const progress = system.pool ? progressPanel(pc) : "";
    const bodyTrack = (sheetKind === "highest" || sheetKind === "fudge" || sheetKind === "rank"
        || sheetKind === "quorum")
      ? ""
      : track(bodyLabel, hp, max);
    const who = pc.name || "You";
    const portrait = String(pc.portrait || "").trim();
    const portraitHtml = portrait
      ? `<div class="sheet-portrait"><img src="${esc(portrait)}" alt=""></div>`
      : `<div class="sheet-portrait" aria-hidden="true"><div class="mono">${esc(initials(who))}</div></div>`;
    const head = `<div class="sheet-hero">${portraitHtml}<div class="hero-name">${esc(who)}</div></div>`;
    const base = sheetKind === "quorum"
      ? head
      : (head
        + bodyTrack
        + mind
        + `<div class="stats">${tiles}</div>`
        + extra
        + progress);
    if (global.DMPanels && typeof global.DMPanels.you === "function") {
      return global.DMPanels.you(pc, system, base);
    }
    return base;
  }

  function pack(items, state) {
    if (global.DMPanels && typeof global.DMPanels.pack === "function") {
      const custom = global.DMPanels.pack(items || [], state || {});
      if (custom != null) return custom;
    }
    if (!items || !items.length) {
      return `<div class="empty-state"><b>Empty</b>You stepped off with nothing.</div>`;
    }
    return items.map((c) => {
      const kind = esc(c.kind || "item");
      const name = esc(c.name);
      const unread = !!c.unread;
      const mark = unread
        ? `<span class="pack-unread" title="Not yet looked at" aria-label="Unread">?</span>`
        : "";
      const unreadClass = unread ? " unread" : "";
      if (c.readable && c.id) {
        return `<button type="button" class="pack-card readable${unreadClass}" data-read="${esc(c.id)}"
          title="${unread ? "Unread — tap to read " : "Read "}${name}">
          ${mark}
          <div class="k">${kind}</div>
          <div class="n">${name}</div>
          <div class="hint">${unread ? "Unread — tap to read" : "Tap to read"}</div>
        </button>`;
      }
      return `<div class="pack-card${unreadClass}">${mark}<div class="k">${kind}</div><div class="n">${name}</div></div>`;
    }).join("");
  }

  function ways(exits, opts) {
    if (!exits || !exits.length) return "";
    const disabled = opts && opts.disabled ? "disabled" : "";
    const buttons = exits.map((e) => {
      const locked = !!e.locked;
      const force = e.force || null;
      if (locked && force) {
        const forceOff = disabled || force.affordable === false ? "disabled" : "";
        const label = force.label || `Force ${e.name}`;
        return `<button class="way force" data-force-exit="${esc(e.id)}" ${forceOff}>${esc(label)}</button>`;
      }
      const title = locked && e.hint ? ` title="${esc(e.hint)}"` : "";
      const lockOff = locked ? "disabled" : disabled;
      return `<button class="way" data-location="${esc(e.id)}"${title} ${lockOff}>${esc(e.name)}</button>`;
    }).join("");
    return `<div class="ways"><div class="who">Ways out</div><div class="way-row">${buttons}</div></div>`;
  }

  global.DMUI = { esc, signed, track, stat, ratings, sheet, pack, ways, journal: journalPanel };
})(window);
