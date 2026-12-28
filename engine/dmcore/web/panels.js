/* Per-family RHSP panel registry.
   Family files call DMPanels.register(id, api). The desk resolves by
   system.id, then system.family, then system.sheet. */
(function (global) {
  const registry = Object.create(null);

  function esc(s) {
    return String(s ?? "").replace(/[&<>"']/g, (c) => (
      { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]
    ));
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

  function listBlock(title, rows) {
    const items = (rows || []).filter(Boolean);
    if (!items.length) return "";
    const head = title
      ? `<div class="who">${esc(title)}</div>`
      : "";
    return `${head}<div class="stack-list">${items.map((t) =>
      `<div class="stack-line">${esc(t)}</div>`).join("")}</div>`;
  }

  function section(who, body) {
    if (!body) return "";
    const head = who ? `<div class="who">${esc(who)}</div>` : "";
    return `<div class="seen">${head}${body}</div>`;
  }

  function suggest(text) {
    const input = document.getElementById("input");
    if (!input) return;
    input.value = String(text || "");
    input.focus();
    try {
      input.dispatchEvent(new Event("input", { bubbles: true }));
    } catch (_) { /* ignore */ }
  }

  function act(spec) {
    const payload = spec && typeof spec === "object" ? spec : null;
    if (!payload || !payload.type) return Promise.reject(new Error("act needs a type"));
    const stamped = global.DMCommands ? global.DMCommands.stamp("/api/act", payload) : payload;
    const runner = global.DMUI && typeof global.DMUI.fastAct === "function"
      ? global.DMUI.fastAct
      : null;
    if (runner) return runner(stamped);
    return fetch("/api/act", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(stamped),
    }).then(async (res) => {
      let data = null;
      try { data = await res.json(); } catch (_) { /* ignore */ }
      if (global.DMCommands && res.status < 500) global.DMCommands.settle("/api/act", stamped);
      if (!res.ok) {
        const err = new Error((data && data.error) || res.statusText || "act failed");
        err.data = data;
        throw err;
      }
      return data;
    });
  }

  function chip(label, text, opts) {
    const disabled = opts && opts.disabled ? "disabled" : "";
    const hint = opts && opts.hint ? `<div class="hint">${esc(opts.hint)}</div>` : "";
    const actSpec = opts && opts.act && typeof opts.act === "object" ? opts.act : null;
    if (actSpec && actSpec.type) {
      const encoded = esc(JSON.stringify(actSpec));
      const kernelReady = actSpec.type === "kernel_action" && !disabled ? " data-kernel-ready" : "";
      return `<button type="button" class="skill panel-chip" data-act="${encoded}"${kernelReady} ${disabled}>
        <div class="skill-name">${esc(label)}</div>${hint}</button>`;
    }
    return `<button type="button" class="skill panel-chip" data-suggest="${esc(text)}" ${disabled}>
      <div class="skill-name">${esc(label)}</div>${hint}</button>`;
  }

  function pairs(obj) {
    return Object.entries(obj || {}).filter(([k]) => k);
  }

  function sortedPairs(obj, cmp) {
    const rows = pairs(obj);
    if (typeof cmp === "function") return rows.sort(cmp);
    return rows.sort((a, b) => String(a[0]).localeCompare(String(b[0])));
  }

  function packCards(items) {
    return (items || []).map((c) => {
      if (!c) return "";
      const kind = esc(c.kind || "item");
      const name = esc(c.name || "Item");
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

  function framedPack(label, items, emptyHtml) {
    const title = label || "Pack";
    const list = items || [];
    if (!list.length) {
      return emptyHtml != null
        ? emptyHtml
        : `<div class="empty-state"><b>${esc(title)}</b>Nothing carried yet.</div>`;
    }
    return section(title, packCards(list));
  }

  function packLabel(state, fallback) {
    const sys = (state || {}).system || {};
    return (sys.rail && sys.rail.pack) || (sys.labels && sys.labels.pack) || fallback || "Pack";
  }

  function appendPlays(parts, html, where) {
    parts = parts || {};
    if (!html) return parts;
    const block = String(html);
    const actions = String(parts.actions || "");
    // Prefer merging into the existing .plays strip so chips stay above the dice well.
    const open = '<div class="plays">';
    const close = "</div>";
    const at = actions.indexOf(open);
    if (at >= 0) {
      const end = actions.indexOf(close, at);
      if (end > at) {
        const inner = block.includes(open)
          ? block.slice(block.indexOf(open) + open.length, block.lastIndexOf(close))
          : block;
        if (where === "before") {
          parts.actions = actions.slice(0, at + open.length) + inner + actions.slice(at + open.length);
        } else {
          parts.actions = actions.slice(0, end) + inner + actions.slice(end);
        }
        return parts;
      }
    }
    if (where === "before") {
      parts.actions = block + actions;
    } else {
      // Keep play chips above the dice well even when appending late.
      const well = actions.indexOf('<div class="dice-well">');
      if (well >= 0) parts.actions = actions.slice(0, well) + block + actions.slice(well);
      else parts.actions = actions ? actions + block : block;
    }
    return parts;
  }

  function playsBlock(chips) {
    const body = Array.isArray(chips) ? chips.join("") : (chips || "");
    if (!body) return "";
    return `<div class="plays">${body}</div>`;
  }

  function resolve(system) {
    system = system || {};
    return registry[system.id]
      || registry[system.family]
      || registry[system.sheet]
      || null;
  }

  function register(id, api) {
    if (!id || !api) return;
    registry[String(id)] = api;
  }

  function you(pc, system, baseHtml) {
    const mod = resolve(system);
    if (!mod || typeof mod.you !== "function") return baseHtml;
    const extra = mod.you(pc || {}, system || {}) || "";
    if (mod.youReplace) return extra || baseHtml;
    return (baseHtml || "") + extra;
  }

  function pack(items, state) {
    const mod = resolve((state || {}).system);
    if (mod && typeof mod.pack === "function") {
      const html = mod.pack(items || [], state || {});
      if (html != null) return html;
    }
    return null;
  }

  function hands(state) {
    const sys = (state || {}).system || {};
    if (!sys.hands) return null;
    const mod = resolve(sys);
    if (mod && typeof mod.hands === "function") {
      const html = mod.hands(state || {});
      if (html != null) return html;
    }
    // Dicebound / default slot UI stays in index.html when this returns null.
    if (sys.pool || sys.sheet === "dice") return null;
    return section(sys.labels && sys.labels.hands || "Hands",
      `<p class="empty-line">No hands panel for this ruleset yet.</p>`);
  }

  function iconLabel(id) {
    return ({ skull: "Skull", elder_sign: "Elder Sign", tentacle: "Tentacle", scroll: "Scroll" })[id] || id;
  }

  function authoredPlay(state, showActions = true) {
    const authored = state.authored;
    if (!authored || state.seated === false || Object.hasOwn(state, "party_sheets")) return {};
    const resources = authored.resources || [];
    const labels = new Map(resources.map((r) => [r.id, r.label || r.id]));
    const meters = resources.map((r) => track(labels.get(r.id), r.current, r.maximum)).join("");
    const tracks = (authored.tracks || []).map((r) => {
      const clock = r.kind === "clock";
      const kind = clock ? (r.filled === true ? "Clock · Filled" : "Clock") : "Track";
      return `<div class="authored-track"><div class="hint">${kind}</div>
        ${track(r.label || r.id, r.current, r.maximum, clock ? "mind" : "")}</div>`;
    }).join("");
    const readouts = section("Resources", meters) + section("Tracks & clocks", tracks);
    if (!showActions) return { authored_resources: readouts };

    const waiting = String(authored.waiting || state.waiting || "").trim();
    const waitLine = waiting
      ? `<p class="wait-line" role="status" aria-live="polite">${esc(waiting)}</p>`
      : "";
    const proceed = waiting === "Waiting for the roll" && state.roll_continue !== false
      ? chip("Continue", "", { act: { type: "continue_roll" } })
      : "";

    const hand = new Map((authored.hand || []).map((card) => [card.id, card.label || card.id]));
    const actionLabels = new Map((authored.actions || []).map((a) => [a.id, a.label || a.id]));
    const icons = authored.icons || [];
    const vocabulary = listBlock("Icons", icons.length ? [icons.map(iconLabel).join(" · ")] : []);
    const cards = Array.isArray(authored.hand) ? section("Hand", authored.hand.length
      ? `<div class="hand">${authored.hand.map((card) => {
        const counts = icons.filter((icon) => Object.hasOwn(card.icons || {}, icon))
          .map((icon) => `${card.icons[icon]} ${iconLabel(icon)}`).join(" · ");
        const plays = (card.plays || []).map((id) => actionLabels.get(id) || id).join(" · ");
        return `<div class="skill"><div class="skill-name">${esc(hand.get(card.id))}</div>
          ${counts ? `<div class="hint">${esc(counts)}</div>` : ""}
          ${plays ? `<div class="hint">Plays: ${esc(plays)}</div>` : ""}</div>`;
      }).join("")}</div>` : `<p class="empty-line">No cards in hand.</p>`) : "";
    const actions = (authored.actions || []).filter((a) => a.id).map((a) => {
      const label = a.label || a.id;
      const cost = Object.entries(a.cost || {}).map(([id, amount]) =>
        `${amount} ${labels.get(id) || id}`).join(", ");
      const spec = { type: "kernel_action", action: a.id };
      const targeted = a.target === "actor";
      const targets = (a.targets || []).filter((t) => t.id);
      const blocked = a.blocked || waiting || (targeted && !targets.length ? "No available target" : "");
      const hint = blocked && blocked !== waiting ? blocked : "";
      const buttons = targeted ? targets.map((t) => chip(`${label} · ${t.name || t.id}`, "", {
        act: { ...spec, target: t.id }, hint: t.kind, disabled: !!blocked,
      })).join("") : a.target === "self" ? chip(label, "", { act: spec, disabled: !!blocked }) : "";
      const card = a.card ? `Card: ${hand.get(a.card) || a.card} · ${a.icon_cost} ${iconLabel(a.icon)}` : "";
      const bands = (a.roll?.outcomes || []).map((b) =>
        `${b.min === b.max ? b.min : `${b.min}–${b.max}`} ${b.label || b.id}`);
      const details = [cost || "Free", card, bands.length ? `d${a.roll.sides} · ${bands.join(" · ")}` : "", hint];
      return `<div class="seen"><div class="skill-name">${esc(label)}</div>
        ${details.filter(Boolean).map((line) => `<div class="hint">${esc(line)}</div>`).join("")}${buttons}</div>`;
    }).join("");
    return {
      authored_resources: readouts,
      authored_actions: proceed + waitLine + vocabulary + cards + section("Actions", actions ? `<div class="hand">${actions}</div>` : ""),
    };
  }

  function play(state, parts) {
    const mod = resolve((state || {}).system);
    if (mod && typeof mod.play === "function") {
      return mod.play(state || {}, parts || {}) || parts;
    }
    return parts;
  }

  function bindChips(root) {
    if (!root) return;
    root.querySelectorAll("[data-act]").forEach((btn) => {
      btn.onclick = () => {
        if (btn.disabled) return;
        let spec = null;
        try { spec = JSON.parse(btn.getAttribute("data-act") || "{}"); } catch (_) { spec = null; }
        if (!spec || !spec.type) return;
        act(spec).catch((err) => {
          const msg = (err && err.message) || "act failed";
          if (global.DMUI && typeof global.DMUI.showError === "function") {
            global.DMUI.showError(msg);
          }
        });
      };
    });
    root.querySelectorAll("[data-suggest]").forEach((btn) => {
      btn.onclick = () => suggest(btn.dataset.suggest || "");
    });
  }

  global.DMPanels = {
    register, resolve, you, pack, hands, play, authoredPlay, bindChips, act,
    esc, signed, track, stat, ratings, listBlock, section, suggest, chip,
    pairs, sortedPairs, packCards, framedPack, packLabel, appendPlays, playsBlock,
    _registry: registry,
  };
})(window);
