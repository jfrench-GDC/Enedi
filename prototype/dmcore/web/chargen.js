// "Who are you": the start of a run on the phone / web player.
//
// The table sends `character_choice` while the player character is still open:
// the ruleset's sheet (sections, ranges, budgets), the premade cast, and the
// character the scenario wrote. The player takes one, or builds one on the same
// sheet. Every rule runs on the table (/api/character/check); this file draws
// what the rules say and sends the player's choices.
(function () {
  "use strict";

  const LONG_LIST = 20;
  const S = { key: "", building: false, pick: "", draft: {}, rev: 0, adopted: 0, timer: null, busy: false };
  let hooks = { api: null, apply: null, error: null };
  let choice = null;
  let pcState = null;

  // ---------------------------------------------------------------- reading

  const rows = (value, key) => (value && Array.isArray(value[key]) ? value[key] : []);
  const at = (sheet, path) => String(path || "").split(".").reduce(
    (value, part) => (value && typeof value === "object" ? value[part] : undefined), sheet);
  function shown(value) {
    if (value === null || value === undefined) return "";
    if (Array.isArray(value)) return value.map(shown).filter(Boolean).join(", ");
    if (typeof value === "object") return Object.entries(value).map(([k, v]) => `${k} ${shown(v)}`).join(", ");
    if (value === true) return "Yes";
    if (value === false) return "No";
    return String(value);
  }
  const num = (value) => {
    const n = Number(String(value ?? "").replace(/^\+/, ""));
    return Number.isFinite(n) && String(value ?? "") !== "" ? Math.round(n) : null;
  };
  function applies(when, sheet) {
    if (!when || typeof when !== "object") return true;
    return Object.entries(when).every(([key, allowed]) => {
      const have = shown(at(sheet, key));
      return Array.isArray(allowed) ? allowed.some((v) => shown(v) === have) : shown(allowed) === have;
    });
  }
  const schema = () => (choice && choice.schema) || {};
  function echo() {
    const d = choice && choice.draft;
    return d && typeof d === "object" ? d : null;
  }

  function writtenSheet() {
    const pc = Object.assign({}, pcState || {});
    return Object.assign(pc, pc.details || {});
  }

  function picked() {
    if (S.pick !== "written") {
      const row = rows(choice, "premades").find((r) => r.id === S.pick);
      if (row) return { name: row.name, concept: row.concept, sheet: row.sheet || {}, draft: row.draft || {} };
    }
    const w = (choice && choice.written) || {};
    const sheet = writtenSheet();
    return { name: w.name, concept: w.concept, sheet, draft: sheet };
  }

  // ---------------------------------------------------------------- dom

  function h(tag, cls, text) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }
  function kids(node, ...children) {
    children.flat().forEach((c) => { if (c) node.appendChild(c); });
    return node;
  }
  const root = () => document.getElementById("chargen");

  // ---------------------------------------------------------------- acting

  function put(path, value) {
    const parts = String(path).split(".");
    let here = S.draft;
    parts.slice(0, -1).forEach((part) => {
      if (!here[part] || typeof here[part] !== "object" || Array.isArray(here[part])) here[part] = {};
      here = here[part];
    });
    const last = parts[parts.length - 1];
    if (value === undefined) delete here[last];
    else here[last] = value;
  }

  function set(path, value, rerender) {
    put(path, value);
    if (rerender) paintForm();
    clearTimeout(S.timer);
    S.timer = setTimeout(() => send(null), 260);
  }

  async function send(roll) {
    clearTimeout(S.timer);
    S.rev += 1;
    const body = { sheet: S.draft, rev: S.rev };
    if (roll) body.roll = roll;
    try {
      hooks.apply(await hooks.api("/api/character/check", body));
    } catch (e) {
      if (hooks.error) hooks.error(e.message);
    }
  }

  async function choose(body) {
    if (S.busy) return;
    S.busy = true;
    paintActions();
    try {
      hooks.apply(await hooks.api("/api/character/choose", body));
    } catch (e) {
      if (e.data && e.data.state) hooks.apply(e.data.state);
      if (hooks.error) hooks.error(e.message);
    } finally {
      S.busy = false;
      paintActions();
    }
  }

  function startFrom(draft) {
    const copy = JSON.parse(JSON.stringify(draft && typeof draft === "object" ? draft : {}));
    delete copy.id;
    S.draft = copy;
    S.building = true;
    paint();
    send(null);
  }

  // ---------------------------------------------------------------- sheet view

  function ratingText(section, value) {
    if (section.dots) {
      const max = Math.max(1, Math.min(10, ...rows(section, "items").map((i) => num(i.max) || 5)));
      const filled = Math.max(0, Math.min(max, value));
      return "●".repeat(filled) + "○".repeat(max - filled);
    }
    if (section.ladder && section.ladder[String(value)]) return `${section.ladder[String(value)]} (+${value})`;
    if (section.percent) return `${value}%`;
    if (section.dice) return `${value}d`;
    if (section.signed && value > 0) return `+${value}`;
    return String(value);
  }

  function grid(cells) {
    const box = h("div", "cg-grid");
    cells.forEach(([name, value]) => kids(box, kids(h("div", "cg-cell"), h("span", "cg-name", name), h("b", "", value))));
    return box;
  }

  function grouped(section, cells) {
    if (!section.groups) return grid(cells);
    const box = h("div", "cg-groups");
    const used = new Set();
    Object.entries(section.groups).forEach(([group, names]) => {
      const members = cells.filter(([n]) => (names || []).includes(n));
      if (!members.length) return;
      members.forEach(([n]) => used.add(n));
      kids(box, h("div", "cg-label", group), grid(members));
    });
    const rest = cells.filter(([n]) => !used.has(n));
    if (rest.length) box.appendChild(grid(rest));
    return box;
  }

  function derivedView(section, sheet) {
    const items = rows(section, "items");
    if (!items.length) {
      const value = at(sheet, section.key);
      if (Array.isArray(value) && value.length) return bullets(value.map(shown));
      if (value && typeof value === "object") {
        const cells = Object.entries(value).filter(([, v]) => shown(v)).map(([k, v]) => [k, shown(v)]);
        return cells.length ? grid(cells) : null;
      }
      return value ? h("p", "cg-lead", value) : null;
    }
    const cells = [];
    items.forEach((item) => {
      const value = at(sheet, item.key);
      if (value === null || value === undefined || shown(value) === "") return;
      let text = shown(value);
      const mod = item.modifier ? num(at(sheet, item.modifier)) : null;
      if (mod !== null) text += ` (${mod >= 0 ? "+" : ""}${mod})`;
      cells.push([item.label, text]);
    });
    return cells.length ? grid(cells) : null;
  }

  function bullets(lines) {
    const list = h("ul", "cg-bullets");
    lines.filter(Boolean).forEach((line) => list.appendChild(h("li", "", line)));
    return list;
  }

  function chips(values) {
    const box = h("div", "cg-chips");
    values.forEach((v) => box.appendChild(h("span", "cg-chip", v)));
    return box;
  }

  function sheetView(sheet) {
    const page = h("div", "cg-sheet");
    rows(schema(), "sections").forEach((section) => {
      if (!applies(section.when, sheet)) return;
      let body = null;
      if (section.kind === "fields") {
        const lines = [];
        rows(section, "fields").forEach((field) => {
          if (!applies(field.when, sheet)) return;
          let value = shown(at(sheet, field.key));
          const option = rows(field, "options").find((o) => o && o.id === value);
          if (option) value = option.label;
          if (value) lines.push([field.label, value]);
        });
        if (lines.length) {
          body = h("dl", "cg-pairs");
          lines.forEach(([k, v]) => kids(body, h("dt", "", k), h("dd", "", v)));
        }
      } else if (section.kind === "ratings") {
        const table = at(sheet, section.key) || {};
        const items = rows(section, "items");
        const long = items.length > LONG_LIST;
        const cells = [];
        items.forEach((item) => {
          const value = num(table[item.name]) ?? num(item.base) ?? 0;
          const untaken = value === 0 && !num(item.base) && items.length > 6;
          if (!(long && value === 0) && !untaken) cells.push([item.name, ratingText(section, value)]);
        });
        Object.entries(table).forEach(([name, v]) => {
          if (!items.some((i) => i.name === name) && num(v) !== null && !(long && num(v) === 0)) {
            cells.push([name, ratingText(section, num(v))]);
          }
        });
        if (cells.length) body = grouped(section, cells);
      } else if (section.kind === "derived") {
        body = derivedView(section, sheet);
      } else if (section.kind === "picks") {
        const list = at(sheet, section.key);
        if (Array.isArray(list) && list.length) body = chips(list.map(shown));
      } else if (section.kind === "list") {
        const list = at(sheet, section.key);
        const labels = rows(section, "labels");
        if (Array.isArray(list) && list.length) {
          body = bullets(list.map((item, i) => {
            const value = item && typeof item === "object" && !Array.isArray(item) ? shown(Object.values(item)[0]) : shown(item);
            return value && labels[i] ? `${labels[i]}: ${value}` : value;
          }));
        }
      } else if (section.kind === "table") {
        const list = at(sheet, section.key);
        if (Array.isArray(list) && list.length) {
          body = h("table", "cg-table");
          const head = h("tr");
          rows(section, "columns").forEach((c) => head.appendChild(h("th", "", c.label)));
          body.appendChild(head);
          list.forEach((item) => {
            const tr = h("tr");
            rows(section, "columns").forEach((c) => tr.appendChild(h("td", "", shown(item[c.key]) || "—")));
            body.appendChild(tr);
          });
        }
      } else if (section.kind === "dice") {
        const dice = at(sheet, section.key);
        if (Array.isArray(dice) && dice.length) {
          body = h("dl", "cg-pairs");
          dice.forEach((die, index) => {
            const list = rows(die, "faces");
            const faces = list.map((face) => (face && typeof face === "object" && Object.keys(face).length
              ? Object.entries(face).map(([a, n]) => (n > 1 ? `${a}×${n}` : a)).join("+") : "blank"));
            const dd = h("dd", "cg-die-faces");
            dd.setAttribute("aria-label", faces.join(", "));
            // One small die per face, drawn by the same renderer the table uses.
            if (window.DMDice) {
              list.forEach((face, at) => {
                const cell = h("span", "cg-die-face");
                cell.title = faces[at];
                cell.innerHTML = DMDice.svg({
                  sides: Math.max(1, list.length), small: true, plant: 1, rimWidth: 1.75,
                  fill: "rgba(232,220,200,.14)", rim: "rgba(198,161,90,.9)", ink: "#E8DCC8",
                  content: DMDice.faceContent(face),
                });
                dd.appendChild(cell);
              });
            } else dd.textContent = faces.join(" · ");
            kids(body, h("dt", "", `Die ${index + 1}`), dd);
          });
        }
      }
      if (body) kids(page, kids(h("section", "cg-section"), h("h3", "cg-kicker", section.title), body));
    });
    return page;
  }

  // ---------------------------------------------------------------- builder

  function field(section, def, sheet) {
    const box = h("label", "cg-field");
    box.appendChild(h("span", "cg-label", def.label));
    const current = at(S.draft, def.key);
    let input;
    if (def.type === "choice") {
      input = h("select");
      input.appendChild(h("option", "", "Choose…")).value = "";
      rows(def, "options").forEach((o) => {
        const opt = h("option", "", typeof o === "string" ? o : (o.label || o.id));
        opt.value = typeof o === "string" ? o : o.id;
        input.appendChild(opt);
      });
      input.value = shown(current);
      input.onchange = () => set(def.key, input.value || undefined, true);
      box.appendChild(input);
      const option = rows(def, "options").find((o) => o && o.id === shown(current));
      if (option && option.help) box.appendChild(h("small", "cg-help", option.help));
      return box;
    }
    if (def.type === "longtext") {
      input = h("textarea");
      input.rows = 3;
    } else {
      input = h("input");
      input.type = def.type === "number" ? "number" : "text";
      if (def.type === "number") {
        if (def.min !== undefined) input.min = def.min;
        if (def.max !== undefined) input.max = def.max;
      }
    }
    input.placeholder = def.placeholder || "";
    input.value = current !== undefined && current !== null ? shown(current)
      : (def.type === "number" ? shown(at(sheet, def.key)) : "");
    input.oninput = () => set(def.key, def.type === "number" ? (num(input.value) ?? undefined) : input.value);
    box.appendChild(input);
    return box;
  }

  function ratingsEdit(section, sheet) {
    const box = h("div", "cg-ratings");
    if (rows(section, "methods").length && section.method_key) {
      box.appendChild(field(section, {
        key: section.method_key, label: "Method", type: "choice",
        options: section.methods.map((m) => ({ id: m.id, label: m.label })),
      }, sheet));
    }
    if (Array.isArray(section.priorities)) {
      box.appendChild(h("p", "cg-help", `Spend ${section.priorities.join(" / ")} across the groups, most in your primary group. Every rating starts at its first dot.`));
    }
    if (section.pyramid) {
      const steps = Object.entries(section.pyramid).sort((a, b) => b[0] - a[0])
        .map(([rank, n]) => `${n} at ${(section.ladder || {})[rank] || ""} (+${rank})`);
      box.appendChild(h("p", "cg-help", `Skill pyramid: ${steps.join(", ")}.`));
    }
    if (section.costs) {
      const steps = Object.entries(section.costs).sort((a, b) => a[0] - b[0]).map(([s, c]) => `${s} = ${c}`);
      box.appendChild(h("p", "cg-help", `Costs: ${steps.join(", ")}.`));
    }
    const draftTable = at(S.draft, section.key) || {};
    const checkedTable = at(sheet, section.key) || {};
    const items = rows(section, "items").slice();
    Object.keys(draftTable).forEach((name) => {
      if (!items.some((i) => i.name === name)) items.push({ name, min: 0, max: 99 });
    });
    const cell = (item) => {
      const value = num(draftTable[item.name]) ?? num(checkedTable[item.name]) ?? num(item.base) ?? num(item.min) ?? 0;
      const min = num(item.min) ?? 0;
      const max = Math.max(min, num(item.max) ?? 99);
      const path = `${section.key}.${item.name}`;
      const row = h("div", "cg-rate");
      const name = h("span", "cg-name", item.name);
      if (item.help) name.title = item.help;
      row.appendChild(name);
      if (section.ladder && section.ladder[String(value)]) row.appendChild(h("small", "cg-help", section.ladder[String(value)]));
      if (section.locked) {
        row.appendChild(h("b", "", ratingText(section, value)));
      } else if (section.dots) {
        const track = h("span", "cg-dots");
        for (let dot = 1; dot <= Math.min(10, Math.max(1, max)); dot++) {
          const b = h("button", dot <= value ? "on" : "");
          b.type = "button";
          b.setAttribute("aria-label", `${item.name} ${dot}`);
          b.onclick = () => set(path, dot === value ? Math.max(min, dot - 1) : Math.max(min, dot), true);
          track.appendChild(b);
        }
        row.appendChild(track);
      } else {
        const input = h("input");
        input.type = "number";
        input.min = min;
        input.max = max;
        input.step = section.percent ? 1 : (num(item.step) || 1);
        input.value = value;
        input.oninput = () => { const v = num(input.value); if (v !== null) set(path, v); };
        row.appendChild(input);
      }
      return row;
    };
    if (section.groups) {
      const used = new Set();
      Object.entries(section.groups).forEach(([group, names]) => {
        const members = items.filter((i) => (names || []).includes(i.name));
        if (!members.length) return;
        members.forEach((i) => used.add(i.name));
        kids(box, h("div", "cg-label", group), kids(h("div", "cg-rates"), members.map(cell)));
      });
      const rest = items.filter((i) => !used.has(i.name));
      if (rest.length) box.appendChild(kids(h("div", "cg-rates"), rest.map(cell)));
    } else {
      box.appendChild(kids(h("div", "cg-rates"), items.map(cell)));
    }
    if (section.open && !section.locked) {
      const line = h("div", "cg-open");
      const input = h("input");
      input.placeholder = section.open_hint || "Add another";
      const add = h("button", "secondary", "Add");
      add.type = "button";
      add.onclick = () => { const name = input.value.trim(); if (name) set(`${section.key}.${name}`, 0, true); };
      box.appendChild(kids(line, input, add));
    }
    return box;
  }

  function picksEdit(section, sheet) {
    let options = section.options;
    if (typeof options === "string") {
      const from = options;
      options = [];
      rows(schema(), "sections").filter((s) => s.key === from)
        .forEach((s) => rows(s, "items").forEach((i) => options.push(i.name)));
      [S.draft, sheet].forEach((src) => Object.keys(at(src, from) || {}).forEach((n) => { if (!options.includes(n)) options.push(n); }));
    }
    const chosen = (at(S.draft, section.key) || []).map(shown);
    const max = num(section.max) ?? Infinity;
    const min = num(section.min) ?? 0;
    const box = h("div", "cg-picks");
    box.appendChild(h("small", "cg-help", min === max ? `${chosen.length} of ${max} chosen` : `${chosen.length} chosen (${min}–${max === Infinity ? "any" : max})`));
    const wrap = h("div", "cg-chips");
    (options || []).forEach((option) => {
      const label = shown(option);
      const b = h("button", "cg-chip" + (chosen.includes(label) ? " on" : ""), label);
      b.type = "button";
      b.onclick = () => {
        let list = (at(S.draft, section.key) || []).map(shown);
        if (list.includes(label)) list = list.filter((x) => x !== label);
        else if (list.length < max) list.push(label);
        else if (max === 1) list = [label];
        else { if (hooks.error) hooks.error(`Choose at most ${max}. Drop one first.`); return; }
        set(section.key, list, true);
      };
      wrap.appendChild(b);
    });
    return kids(box, wrap);
  }

  function listEdit(section) {
    const items = (at(S.draft, section.key) || []).map((item) =>
      (item && typeof item === "object" && !Array.isArray(item) ? shown(Object.values(item)[0]) : shown(item)));
    const labels = rows(section, "labels");
    const min = Math.max(0, num(section.min) ?? 0);
    const max = Math.max(1, num(section.max) ?? 8);
    const count = Math.max(1, Math.min(max, Math.max(items.length + 1, min, labels.length)));
    const box = h("div", "cg-list");
    for (let i = 0; i < count; i++) {
      const line = h("label", "cg-field");
      if (labels[i]) line.appendChild(h("span", "cg-label", labels[i]));
      const input = h("input");
      input.value = items[i] || "";
      input.placeholder = i === 0 ? (section.help || "") : "";
      input.oninput = () => {
        const list = (at(S.draft, section.key) || []).map((item) =>
          (item && typeof item === "object" && !Array.isArray(item) ? Object.values(item)[0] : item));
        while (list.length <= i) list.push("");
        list[i] = input.value;
        while (list.length && !shown(list[list.length - 1]).trim()) list.pop();
        set(section.key, list);
      };
      box.appendChild(kids(line, input));
    }
    return box;
  }

  function tableEdit(section) {
    const list = at(S.draft, section.key) || [];
    const box = h("div", "cg-tableedit");
    list.forEach((item, i) => {
      const line = h("div", "cg-tablerow");
      rows(section, "columns").forEach((c) => {
        const input = h("input");
        input.placeholder = c.label;
        input.value = shown(item[c.key]);
        input.oninput = () => {
          const next = (at(S.draft, section.key) || []).slice();
          next[i] = Object.assign({}, next[i], { [c.key]: input.value });
          set(section.key, next);
        };
        line.appendChild(input);
      });
      const drop = h("button", "quiet", "Remove");
      drop.type = "button";
      drop.onclick = () => set(section.key, list.filter((_, j) => j !== i), true);
      box.appendChild(kids(line, drop));
    });
    const add = h("button", "secondary", "Add a row");
    add.type = "button";
    add.onclick = () => set(section.key, list.concat([{}]), true);
    return kids(box, add);
  }

  function budgetChip(b) {
    const tone = b.used === b.total ? "ok" : (b.used > b.total ? "bad" : "warn");
    return h("span", `cg-budget ${tone}`, `${b.label} ${b.used}/${b.total}`);
  }

  function paintForm() {
    const form = document.getElementById("cg-form");
    if (!form) return;
    const scroll = form.scrollTop;
    form.textContent = "";
    const sc = schema();
    if (sc.forge) {
      kids(form, h("h2", "cg-title", "Forge your own dice"), h("p", "cg-lead", sc.summary),
        h("p", "cg-help", "The forge opens next: mark every face, then split Health and Sanity."));
      return;
    }
    const e = echo();
    const result = e && e.result;
    const sheet = (result && result.sheet) || S.draft;
    rows(sc, "sections").forEach((section) => {
      if (!applies(section.when, S.draft) && !applies(section.when, sheet)) return;
      let body = null;
      if (section.kind === "fields") {
        body = h("div", "cg-fields");
        rows(section, "fields").forEach((f) => {
          if (applies(f.when, S.draft) || applies(f.when, sheet)) body.appendChild(field(section, f, sheet));
        });
      } else if (section.kind === "ratings") body = ratingsEdit(section, sheet);
      else if (section.kind === "picks") body = picksEdit(section, sheet);
      else if (section.kind === "list") body = listEdit(section);
      else if (section.kind === "table") body = tableEdit(section);
      if (!body) return;
      const head = kids(h("div", "cg-head"), h("h3", "cg-kicker", section.title));
      head.dataset.section = section.id;
      if (section.roll) {
        const roll = h("button", "secondary", section.roll_label || "Roll");
        roll.type = "button";
        roll.onclick = () => send(section.id);
        head.appendChild(roll);
      }
      const block = kids(h("section", "cg-section"), head);
      if (section.help) block.appendChild(h("p", "cg-help", section.help));
      form.appendChild(kids(block, body));
    });
    form.scrollTop = scroll;
    paintBudgets();
  }

  function paintBudgets() {
    const e = echo();
    const result = e && e.result;
    document.querySelectorAll("#cg-form .cg-head").forEach((head) => {
      head.querySelectorAll(".cg-budget").forEach((n) => n.remove());
      const roll = head.querySelector("button");
      rows(result, "budgets").filter((b) => b.section === head.dataset.section)
        .forEach((b) => head.insertBefore(budgetChip(b), roll));
    });
  }

  function paintLive() {
    const live = document.getElementById("cg-live");
    if (!live) return;
    live.textContent = "";
    const e = echo();
    const result = e && e.result;
    if (!result) { live.appendChild(h("p", "cg-help", "Checking with the table…")); return; }
    const fresh = e.rev === S.rev;
    const budgets = rows(result, "budgets");
    if (budgets.length) {
      const list = h("dl", "cg-pairs");
      budgets.forEach((b) => kids(list, h("dt", "", b.label),
        h("dd", b.used === b.total ? "ok" : "bad", `${b.used} / ${b.total}`)));
      kids(live, h("h3", "cg-kicker", "Budgets"), list);
    }
    if (result.ok) live.appendChild(h("p", "cg-ready", fresh ? "Ready for the table." : "Checking…"));
    else kids(live, h("h3", "cg-kicker", "Still to settle"), bullets(rows(result, "issues")));
    rows(schema(), "sections").forEach((section) => {
      if (section.kind !== "derived" || !applies(section.when, result.sheet)) return;
      const body = derivedView(section, result.sheet || {});
      if (body) kids(live, h("h3", "cg-kicker", section.title), body);
    });
  }

  // ---------------------------------------------------------------- screen

  function paintActions() {
    const bar = document.getElementById("cg-actions");
    if (!bar) return;
    bar.textContent = "";
    const sc = schema();
    if (!S.building) {
      const pick = picked();
      if (sc.buildable !== false && !sc.forge) {
        const custom = h("button", "secondary", "Start from this one");
        custom.type = "button";
        custom.onclick = () => startFrom(pick.draft);
        bar.appendChild(custom);
      }
      const play = h("button", "primary", `Play as ${pick.name || "this character"}`);
      play.type = "button";
      play.id = "cg-play";
      play.disabled = S.busy;
      play.onclick = () => choose(S.pick === "written" ? { mode: "written" } : { mode: "premade", id: S.pick });
      bar.appendChild(play);
      return;
    }
    if (sc.forge) {
      const forge = h("button", "primary", "Forge your dice");
      forge.type = "button";
      forge.disabled = S.busy;
      forge.onclick = () => choose({ mode: "forge" });
      bar.appendChild(forge);
      return;
    }
    const e = echo();
    const ready = !!(e && e.rev === S.rev && e.result && e.result.ok);
    const reset = h("button", "secondary", "Start over");
    reset.type = "button";
    reset.onclick = () => startFrom({});
    const name = String(S.draft.name || "").trim();
    const play = h("button", "primary", name ? `Play as ${name}` : "Play this character");
    play.type = "button";
    play.id = "cg-build-play";
    play.disabled = S.busy || !ready;
    play.onclick = () => choose({ mode: "build", sheet: S.draft });
    kids(bar, reset, play);
  }

  function paintCast() {
    const list = document.getElementById("cg-cast");
    const preview = document.getElementById("cg-preview");
    if (!list || !preview) return;
    list.textContent = "";
    const card = (id, name, concept, line) => {
      const b = h("button", "cg-card" + (S.pick === id ? " on" : ""));
      b.type = "button";
      kids(b, h("strong", "", name), concept ? h("span", "", concept) : null, line ? h("small", "", line) : null);
      b.onclick = () => { S.pick = id; paintCast(); paintActions(); };
      return b;
    };
    list.appendChild(h("h3", "cg-kicker", "Premade"));
    rows(choice, "premades").forEach((row) => list.appendChild(card(row.id, row.name, row.concept, glance(row.sheet))));
    const w = choice.written || {};
    list.appendChild(h("h3", "cg-kicker", "The scenario's character"));
    list.appendChild(card("written", w.name, w.concept, "As written, with the scenario's sheet"));
    const pick = picked();
    preview.textContent = "";
    kids(preview, h("h2", "cg-title", pick.name), pick.concept ? h("p", "cg-lead", pick.concept) : null, sheetView(pick.sheet));
  }

  function glance(sheet) {
    const bits = [];
    rows(schema(), "sections").forEach((section) => {
      if (section.kind !== "derived" || !applies(section.when, sheet)) return;
      rows(section, "items").forEach((item) => {
        const value = shown(at(sheet, item.key));
        if (value && value.length <= 12 && bits.length < 4) bits.push(`${item.label} ${value}`);
      });
    });
    return bits.join(" · ");
  }

  function paint() {
    const box = root();
    if (!box) return;
    const sc = schema();
    box.textContent = "";
    const tabs = h("div", "cg-tabs");
    [["Premade characters", false], ["Build a character", true]].forEach(([label, building]) => {
      const b = h("button", S.building === building ? "on" : "", label);
      b.type = "button";
      b.onclick = () => {
        if (building && !Object.keys(S.draft).length) { startFrom({}); return; }
        S.building = building;
        paint();
      };
      tabs.appendChild(b);
    });
    const head = kids(h("header", "cg-header"),
      h("p", "create-system", `Who are you? · ${choice.ruleset_name || ""}`),
      h("h1", "", sc.title || "Character"),
      sc.summary ? h("p", "cg-lead", sc.summary) : null,
      tabs);
    const body = h("div", "cg-body" + (S.building ? " building" : ""));
    if (S.building) {
      const form = h("div", "cg-form");
      form.id = "cg-form";
      const live = h("aside", "cg-live");
      live.id = "cg-live";
      kids(body, form, live);
    } else {
      const list = h("div", "cg-cast");
      list.id = "cg-cast";
      const preview = h("div", "cg-preview");
      preview.id = "cg-preview";
      kids(body, list, preview);
    }
    const actions = h("div", "create-actions");
    actions.id = "cg-actions";
    kids(box, head, body, actions);
    if (S.building) { paintForm(); paintLive(); } else paintCast();
    paintActions();
  }

  // ---------------------------------------------------------------- entry

  function sync(state, given) {
    hooks = Object.assign(hooks, given || {});
    const box = root();
    if (!box) return false;
    choice = state && state.character_choice && typeof state.character_choice === "object"
      ? state.character_choice : null;
    pcState = state && state.pc;
    box.classList.toggle("hidden", !choice);
    if (!choice) {
      if (S.key) Object.assign(S, { key: "", building: false, pick: "", draft: {}, rev: 0, adopted: 0 });
      return false;
    }
    const key = `${(state.pc || {}).id}|${choice.ruleset}`;
    if (key !== S.key) {
      const first = rows(choice, "premades")[0];
      Object.assign(S, { key, building: false, pick: first ? first.id : "written", draft: {}, rev: 0, adopted: 0 });
      paint();
      return true;
    }
    const e = echo();
    if (S.building && e && e.rolled && e.rev === S.rev && e.rev > S.adopted) {
      S.adopted = e.rev;
      S.draft = JSON.parse(JSON.stringify(e.sheet || {}));
      paintForm();
    } else if (S.building) {
      paintBudgets();
    }
    if (S.building) paintLive();
    paintActions();
    return true;
  }

  // The parts of a played character only character creation knows about
  // (feats, disciplines, powers, playbook …), on the ruleset's sheet.
  function detailsHtml(sc, pc) {
    const details = pc && pc.details;
    if (!sc || !details || !Object.keys(details).length) return "";
    const has = (path) => Object.prototype.hasOwnProperty.call(details, String(path || "").split(".")[0]);
    const sections = [];
    rows(sc, "sections").forEach((section) => {
      if (section.kind === "fields") {
        const fields = rows(section, "fields").filter((f) => has(f.key));
        if (fields.length) sections.push(Object.assign({}, section, { fields }));
      } else if (section.kind === "derived" && !section.key) {
        const items = rows(section, "items").filter((i) => has(i.key));
        if (items.length) sections.push(Object.assign({}, section, { items }));
      } else if (has(section.key)) {
        sections.push(section);
      }
    });
    if (!sections.length) return "";
    const keep = choice;
    choice = { schema: { sections } };
    const out = sheetView(Object.assign({}, pc, details));
    choice = keep;
    out.classList.add("cg-details");
    return out.outerHTML;
  }

  window.DMChargen = { sync, detailsHtml };
})();
