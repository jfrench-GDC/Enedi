/* In-play design mode: edit the current place and Save to the same YAML as /edit. */
(function () {
  const $ = (id) => document.getElementById(id);
  const esc = (s) => String(s ?? "")
    .replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");

  let open = false;
  let dirty = false;
  let tab = "place";
  let doc = null;
  let revision = null;
  let audioFiles = [];
  let locId = "";
  let statusTimer = 0;

  function api(path, body) {
    const opts = body === undefined ? {} : {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    };
    return fetch(path, opts).then(async (res) => {
      let data = null;
      try { data = await res.json(); } catch (_) { /* non-JSON */ }
      if (!res.ok) {
        const err = new Error((data && (data.error || (data.issues || [])[0])) || res.statusText);
        err.data = data;
        throw err;
      }
      return data;
    });
  }

  function setStatus(msg, kind) {
    const el = $("design-status");
    if (!el) return;
    el.textContent = msg || "";
    el.classList.remove("ok", "err");
    if (kind) el.classList.add(kind);
    clearTimeout(statusTimer);
    if (msg && kind === "ok") {
      statusTimer = setTimeout(() => {
        if (el.textContent === msg) el.textContent = dirty ? "Unsaved changes" : "";
      }, 2400);
    }
  }

  function markDirty() {
    dirty = true;
    setStatus("Unsaved changes");
  }

  function locRow() {
    if (!doc || !Array.isArray(doc.locations)) return null;
    return doc.locations.find((l) => l && l.id === locId) || null;
  }

  function itemsHere() {
    if (!doc || !Array.isArray(doc.items)) return [];
    const state = window.__dmState || {};
    const held = new Set();
    (state.hand || []).forEach((c) => { if (c && c.id) held.add(c.id); });
    ((state.pc && state.pc.hands) || []).forEach((c) => { if (c && c.id) held.add(c.id); });
    (state.ground || []).forEach((c) => { if (c && c.id) held.add(c.id); });
    return doc.items.filter((it) => {
      if (!it) return false;
      if (it.at === locId) return true;
      return held.has(it.id);
    });
  }

  function peopleHere() {
    if (!doc || !Array.isArray(doc.npcs)) return [];
    const present = new Set(
      ((window.__dmState && window.__dmState.present) || []).map((p) => p && p.id).filter(Boolean)
    );
    return doc.npcs.filter((n) => {
      if (!n) return false;
      if (n.location === locId) return true;
      return present.has(n.id);
    });
  }

  function audioOptions(current) {
    const cur = current || "";
    const names = audioFiles.map((f) => f.id || f.name || f).filter(Boolean);
    if (cur && !names.includes(cur)) names.unshift(cur);
    return [`<option value="">None</option>`]
      .concat(names.map((n) =>
        `<option value="${esc(n)}" ${n === cur ? "selected" : ""}>${esc(n)}</option>`))
      .join("");
  }

  function gainRow(bind, value) {
    const v = value != null && value !== "" ? Number(value) : 0.5;
    const shown = Number.isFinite(v) ? v : 0.5;
    return `<div class="gain">`
      + `<input type="range" min="0" max="1" step="0.01" data-bind="${esc(bind)}" value="${shown}">`
      + `<span data-gain-label="${esc(bind)}">${shown.toFixed(2)}</span>`
      + `</div>`;
  }

  function soundMapFields(prefix, sounds, keys) {
    const map = sounds && typeof sounds === "object" ? sounds : {};
    return keys.map((key) => {
      const raw = map[key];
      let file = "";
      let gain = 0.7;
      if (raw && typeof raw === "object") {
        file = raw.file || raw.name || "";
        if (raw.gain != null) gain = Number(raw.gain);
      } else if (raw) file = String(raw);
      return `<label>${esc(key)} sound`
        + `<div class="row"><select data-sound-file="${esc(prefix)}.${esc(key)}">${audioOptions(file)}</select>`
        + `<button type="button" data-preview="${esc(prefix)}.${esc(key)}">Preview</button></div>`
        + gainRow(`sound-gain:${prefix}.${key}`, gain)
        + `</label>`;
    }).join("");
  }

  const CLOCK_DOS = ["note", "cast_off", "close_in", "draw"];

  function paintClock(loc) {
    const rows = Array.isArray(loc.clock) ? loc.clock : [];
    const beats = rows.map((beat, i) => {
      const verb = String((beat && beat.do) || "note");
      const opts = CLOCK_DOS.slice();
      if (verb && !opts.includes(verb)) opts.unshift(verb);
      return `<div class="card" data-clock="${i}">`
        + `<h3>Beat ${i + 1}</h3>`
        + `<div class="row-2">`
        + `<label>After round<input data-clock-bind="${i}:after_round" type="number" min="1" value="${esc((beat && beat.after_round) ?? "")}"></label>`
        + `<label>Do<select data-clock-bind="${i}:do">${opts.map((d) =>
          `<option value="${esc(d)}" ${d === verb ? "selected" : ""}>${esc(d)}</option>`).join("")}</select></label>`
        + `</div>`
        + `<label>Encounter (optional)<input data-clock-bind="${i}:encounter" type="text" value="${esc((beat && beat.encounter) || "")}"></label>`
        + `<label>Text<textarea data-clock-bind="${i}:text">${esc((beat && beat.text) || "")}</textarea></label>`
        + `<div class="actions"><button type="button" data-clock-remove="${i}">Remove</button></div>`
        + `</div>`;
    }).join("");
    return `<div class="actions"><button type="button" id="design-add-clock">Add clock beat</button></div>`
      + (beats || `<p class="prose">No clock beats yet.</p>`);
  }

  function paintPlace(loc) {
    if (!loc) return `<p class="prose">No location loaded.</p>`;
    const exits = Array.isArray(loc.exits) ? loc.exits.join(", ") : "";
    return `<label>Name<input data-bind="name" type="text" value="${esc(loc.name || "")}"></label>`
      + `<label>Id<input type="text" value="${esc(loc.id || "")}" disabled></label>`
      + `<label>Description<textarea data-bind="description">${esc(loc.description || "")}</textarea></label>`
      + `<label>Environment<input data-bind="environment" type="text" value="${esc(loc.environment || "")}"></label>`
      + `<label>Surface<select data-bind="surface">`
      + ["", "wood", "stone", "gravel", "leaves", "mud"].map((s) =>
        `<option value="${s}" ${(loc.surface || "") === s ? "selected" : ""}>${s || "None"}</option>`).join("")
      + `</select></label>`
      + `<label>Draws<input data-bind="draws" type="text" value="${esc(loc.draws || "")}"></label>`
      + `<label>Exits (comma ids)<input data-bind="exits" type="text" value="${esc(exits)}"></label>`
      + `<h3 style="margin:14px 0 8px;font:650 .72rem var(--sans);letter-spacing:.12em;text-transform:uppercase;color:#cbbba6">Clock</h3>`
      + paintClock(loc);
  }

  function paintBeds(loc) {
    if (!loc) return "";
    const layers = Array.isArray(loc.ambience_layers) ? loc.ambience_layers : [];
    const layerHtml = layers.map((row, i) => {
      const file = typeof row === "string" ? row : (row && (row.file || row.name)) || "";
      const gain = typeof row === "object" && row && row.gain != null ? row.gain : 0.32;
      return `<div class="card" data-layer="${i}">`
        + `<h3>Layer ${i + 1}</h3>`
        + `<label>File<select data-layer-file="${i}">${audioOptions(file)}</select></label>`
        + `<label>Gain${gainRow(`layer-gain:${i}`, gain)}</label>`
        + `<div class="actions"><button type="button" data-layer-remove="${i}">Remove</button></div>`
        + `</div>`;
    }).join("");
    return `<label>Ambience<select data-bind="ambience">${audioOptions(loc.ambience || "")}</select></label>`
      + `<label>Ambience gain${gainRow("ambience_gain", loc.ambience_gain != null ? loc.ambience_gain : 0.82)}</label>`
      + `<label>Music<select data-bind="music">${audioOptions(loc.music || "")}</select></label>`
      + `<label>Music gain${gainRow("music_gain", loc.music_gain != null ? loc.music_gain : 0.55)}</label>`
      + `<div class="actions"><button type="button" id="design-add-layer">Add layer</button></div>`
      + layerHtml;
  }

  function paintFeatures(loc) {
    const feats = (loc && Array.isArray(loc.features)) ? loc.features : [];
    if (!feats.length) return `<p class="prose">No features here.</p>`;
    return feats.map((f, i) => {
      const prose = f.prose || {};
      const check = f.check || {};
      return `<div class="card" data-feat="${i}">`
        + `<h3>${esc(f.name || f.id || "Feature")}</h3>`
        + `<label>Name<input data-feat-bind="${i}:name" type="text" value="${esc(f.name || "")}"></label>`
        + `<label>Look text<textarea data-feat-bind="${i}:text">${esc(f.text || "")}</textarea></label>`
        + `<label>Words<input data-feat-bind="${i}:words" type="text" value="${esc((f.words || []).join(", "))}"></label>`
        + `<label class="toggle"><input data-feat-bind="${i}:hidden" type="checkbox" ${f.hidden ? "checked" : ""}> Hidden</label>`
        + `<label>Check ability<input data-feat-bind="${i}:check.ability" type="text" value="${esc(check.ability || "")}"></label>`
        + `<label>Check DC<input data-feat-bind="${i}:check.dc" type="number" value="${esc(check.dc ?? "")}"></label>`
        + `<label>Partial width<input data-feat-bind="${i}:check.partial" type="number" value="${esc(check.partial ?? "")}"></label>`
        + `<label>Prose fail<textarea data-feat-bind="${i}:prose.fail">${esc(prose.fail || "")}</textarea></label>`
        + `<label>Prose partial<textarea data-feat-bind="${i}:prose.partial">${esc(prose.partial || "")}</textarea></label>`
        + `<label>Prose open<textarea data-feat-bind="${i}:prose.open">${esc(prose.open || "")}</textarea></label>`
        + soundMapFields(`feat:${i}`, f.sounds, ["fail", "partial", "open"])
        + `</div>`;
    }).join("");
  }

  function paintItems() {
    const rows = itemsHere();
    if (!rows.length) return `<p class="prose">No items authored at this place.</p>`;
    return rows.map((it, i) => {
      const idx = doc.items.indexOf(it);
      return `<div class="card" data-item="${idx}">`
        + `<h3>${esc(it.name || it.id || "Item")}</h3>`
        + `<label>Name<input data-item-bind="${idx}:name" type="text" value="${esc(it.name || "")}"></label>`
        + `<label>Found<textarea data-item-bind="${idx}:found">${esc(it.found || "")}</textarea></label>`
        + `<label>Text / page<textarea data-item-bind="${idx}:text">${esc(it.text || "")}</textarea></label>`
        + `<label>Journal<input data-item-bind="${idx}:journal" type="text" value="${esc(it.journal || "")}"></label>`
        + `<label>Feature<input data-item-bind="${idx}:feature" type="text" value="${esc(it.feature || "")}"></label>`
        + `<label class="toggle"><input data-item-bind="${idx}:tucked" type="checkbox" ${it.tucked ? "checked" : ""}> Tucked</label>`
        + soundMapFields(`item:${idx}`, it.sounds, ["read", "take"])
        + `</div>`;
    }).join("");
  }

  function paintPeople() {
    const rows = peopleHere();
    if (!rows.length) return `<p class="prose">No people authored here.</p>`;
    return rows.map((n) => {
      const idx = doc.npcs.indexOf(n);
      const lines = n.lines || {};
      const lineKeys = Object.keys(lines).filter((k) => typeof lines[k] === "string");
      const defaults = ["ask", "stay", "plea_success", "plea_fail", "knife_resolve", "knife_force", "knife_force_fail", "knife_fail", "knife_hold"];
      const keys = [...new Set(defaults.concat(lineKeys))];
      const lineFields = keys.map((key) =>
        `<label>${esc(key)}<textarea data-npc-line="${idx}:${esc(key)}">${esc(lines[key] || "")}</textarea></label>`
      ).join("");
      return `<div class="card" data-npc="${idx}">`
        + `<h3>${esc(n.name || n.id || "Person")}</h3>`
        + `<label>Personality<textarea data-npc-bind="${idx}:personality">${esc(n.personality || "")}</textarea></label>`
        + `<label>Motivations<textarea data-npc-bind="${idx}:motivations">${esc(n.motivations || "")}</textarea></label>`
        + `<label>Knowledge (one per line)<textarea data-npc-bind="${idx}:knowledge">${esc((n.knowledge || []).join("\n"))}</textarea></label>`
        + lineFields
        + soundMapFields(`npc:${idx}`, n.sounds, keys.filter((k) => !/dc$/i.test(k)))
        + `</div>`;
    }).join("");
  }

  function paintScenario() {
    return `<label>Title<input data-scenario-bind="title" type="text" value="${esc(doc.title || "")}"></label>`
      + `<label>Description<textarea data-scenario-bind="description">${esc(doc.description || "")}</textarea></label>`
      + `<label>Opening setup<textarea data-scenario-bind="setup">${esc(doc.setup || "")}</textarea></label>`
      + `<p class="prose"><a class="lib" href="/edit" target="_blank" rel="noopener">Open full Scenario Builder</a></p>`;
  }

  // The triggers the engine's journal hook runs (Engine._journal_trigger_matches).
  const UNLOCK_ONS = ["start", "enter", "read", "talk", "learn", "examine", "recall", "see_enemy", "defeat"];
  // Bound menus for what a trigger points at: ids from the open document, never typed free.
  function unlockChoices() {
    const ids = (rows) => (Array.isArray(rows) ? rows : []).map((r) => String((r && r.id) || "")).filter(Boolean);
    const features = [];
    (Array.isArray(doc.locations) ? doc.locations : []).forEach((loc) => {
      (Array.isArray(loc && loc.features) ? loc.features : []).forEach((f) => {
        if (f && f.id && !features.includes(String(f.id))) features.push(String(f.id));
      });
    });
    return {
      location: ids(doc.locations), item: ids(doc.items), fact: ids(doc.facts),
      feature: features, npc: ids(doc.npcs), enemy: ids(doc.encounters),
    };
  }
  function unlockSelect(i, key, label, current, options) {
    const have = String(current || "");
    const list = have && !options.includes(have) ? [have, ...options] : options;
    return `<label>${esc(label)}<select data-journal-bind="${i}:unlock.${key}"><option value="">None</option>`
      + list.map((v) => `<option value="${esc(v)}" ${v === have ? "selected" : ""}>${esc(v)}</option>`).join("")
      + `</select></label>`;
  }

  function paintAims() {
    if (!Array.isArray(doc.objectives)) doc.objectives = [];
    const rows = doc.objectives;
    const cards = rows.map((o, i) => {
      const when = String((o && o.when) || "start");
      return `<div class="card" data-aim="${i}">`
        + `<h3>Aim ${i + 1}</h3>`
        + `<label>Name<input data-aim-bind="${i}:name" type="text" value="${esc((o && o.name) || "")}"></label>`
        + `<label>Description<textarea data-aim-bind="${i}:description">${esc((o && o.description) || "")}</textarea></label>`
        + `<div class="row-2">`
        + `<label>Shown<select data-aim-bind="${i}:when">`
        + `<option value="start" ${when !== "noticed" ? "selected" : ""}>From the start</option>`
        + `<option value="noticed" ${when === "noticed" ? "selected" : ""}>After they notice something</option>`
        + `</select></label>`
        + `<label>Requires fact<input data-aim-bind="${i}:requires_fact" type="text" value="${esc((o && o.requires_fact) || "")}" placeholder="optional fact id"></label>`
        + `</div>`
        + `<div class="actions"><button type="button" data-aim-remove="${i}">Remove</button></div>`
        + `</div>`;
    }).join("");
    return `<div class="actions"><button type="button" id="design-add-aim">Add aim</button></div>`
      + (cards || `<p class="prose">No aims yet. Add one for the Journal Aims list.</p>`);
  }

  function paintJournal() {
    if (!Array.isArray(doc.journal)) doc.journal = [];
    const file = String(doc.journal_file || "").trim();
    const note = file
      ? `<p class="prose">Entries save to <code>${esc(file)}</code>.</p>`
      : `<p class="prose">Entries save inline on the scenario YAML.</p>`;
    const cards = doc.journal.map((e, i) => {
      const unlock = (e && e.unlock && typeof e.unlock === "object") ? e.unlock : {};
      const on = String(unlock.on || "start");
      const ons = UNLOCK_ONS.slice();
      if (on && !ons.includes(on)) ons.unshift(on);
      const pick = unlockChoices();
      return `<div class="card" data-journal="${i}">`
        + `<h3>${esc((e && (e.title || e.id)) || `Entry ${i + 1}`)}</h3>`
        + `<div class="row-2">`
        + `<label>Id<input data-journal-bind="${i}:id" type="text" value="${esc((e && e.id) || "")}"></label>`
        + `<label>Expands<input data-journal-bind="${i}:expands" type="text" value="${esc((e && e.expands) || "")}" placeholder="parent entry id"></label>`
        + `</div>`
        + `<label>Title<input data-journal-bind="${i}:title" type="text" value="${esc((e && e.title) || "")}"></label>`
        + `<label>Text<textarea data-journal-bind="${i}:text">${esc((e && e.text) || "")}</textarea></label>`
        + `<div class="row-2">`
        + `<label>Unlock on<select data-journal-bind="${i}:unlock.on">${ons.map((v) =>
          `<option value="${esc(v)}" ${v === on ? "selected" : ""}>${esc(v)}</option>`).join("")}</select></label>`
        + unlockSelect(i, "item", "Unlock item", unlock.item, pick.item)
        + `</div>`
        + `<div class="row-2">`
        + unlockSelect(i, "fact", "Unlock fact", unlock.fact, pick.fact)
        + unlockSelect(i, "feature", "Unlock feature", unlock.feature, pick.feature)
        + `</div>`
        + `<div class="row-2">`
        + unlockSelect(i, "location", "Unlock location", unlock.location, pick.location)
        + unlockSelect(i, "npc", "Unlock npc", unlock.npc, pick.npc)
        + `</div>`
        + unlockSelect(i, "enemy", "Unlock enemy", unlock.enemy, pick.enemy)
        + `<div class="actions"><button type="button" data-journal-remove="${i}">Remove</button></div>`
        + `</div>`;
    }).join("");
    return note
      + `<div class="actions"><button type="button" id="design-add-journal">Add journal entry</button></div>`
      + (cards || `<p class="prose">No journal entries yet.</p>`);
  }

  function paint() {
    const loc = locRow();
    const title = $("design-title");
    if (title) {
      if (tab === "aims") title.textContent = "Aims";
      else if (tab === "journal") title.textContent = "Journal";
      else if (tab === "scenario") title.textContent = "Scenario";
      else title.textContent = (loc && loc.name) || locId || "Edit place";
    }
    const body = $("design-body");
    if (!body) return;
    if (tab === "place") body.innerHTML = paintPlace(loc);
    else if (tab === "beds") body.innerHTML = paintBeds(loc);
    else if (tab === "features") body.innerHTML = paintFeatures(loc);
    else if (tab === "items") body.innerHTML = paintItems();
    else if (tab === "people") body.innerHTML = paintPeople();
    else if (tab === "aims") body.innerHTML = paintAims();
    else if (tab === "journal") body.innerHTML = paintJournal();
    else body.innerHTML = paintScenario();
    bindBody();
  }

  function liveBeds() {
    const loc = locRow();
    if (!loc || !window.placeAudio) return;
    const layers = [];
    if (loc.ambience) {
      layers.push({
        url: `/audio/${loc.ambience}`,
        file: loc.ambience,
        gain: loc.ambience_gain != null ? Number(loc.ambience_gain) : 0.82,
      });
    }
    (loc.ambience_layers || []).forEach((row) => {
      const file = typeof row === "string" ? row : (row && (row.file || row.name)) || "";
      if (!file) return;
      layers.push({
        url: `/audio/${file}`,
        file,
        gain: typeof row === "object" && row && row.gain != null ? Number(row.gain) : 0.32,
      });
    });
    window.placeAudio.sync({
      id: loc.id,
      ambience: loc.ambience ? `/audio/${loc.ambience}` : "",
      ambience_file: loc.ambience || "",
      ambience_gain: loc.ambience_gain,
      ambience_layers: layers,
      music: loc.music ? `/audio/${loc.music}` : "",
      music_gain: loc.music_gain != null ? Number(loc.music_gain) : 0.55,
      footsteps: "",
    });
  }

  function setPath(obj, path, value) {
    const parts = path.split(".");
    let cur = obj;
    for (let i = 0; i < parts.length - 1; i++) {
      const p = parts[i];
      if (!cur[p] || typeof cur[p] !== "object") cur[p] = {};
      cur = cur[p];
    }
    cur[parts[parts.length - 1]] = value;
  }

  function readSoundRef(prefix) {
    const fileEl = document.querySelector(`[data-sound-file="${prefix}"]`);
    const gainEl = document.querySelector(`[data-bind="sound-gain:${prefix}"]`);
    const file = fileEl ? fileEl.value : "";
    if (!file) return null;
    const gain = gainEl ? Number(gainEl.value) : 0.7;
    return { file, gain };
  }

  function writeSoundsFromDom(target, prefix, keys) {
    const sounds = {};
    keys.forEach((key) => {
      const ref = readSoundRef(`${prefix}.${key}`);
      if (ref) sounds[key] = ref;
    });
    if (Object.keys(sounds).length) target.sounds = sounds;
    else delete target.sounds;
  }

  function bindBody() {
    const body = $("design-body");
    if (!body || !doc) return;
    const loc = locRow();

    if (loc) body.querySelectorAll("[data-bind]").forEach((el) => {
      const key = el.getAttribute("data-bind");
      if (key.startsWith("sound-gain:") || key.startsWith("layer-gain:")) return;
      const apply = () => {
        if (key === "exits") {
          loc.exits = String(el.value || "").split(",").map((s) => s.trim()).filter(Boolean);
        } else if (key === "ambience_gain" || key === "music_gain") {
          loc[key] = Number(el.value);
        } else {
          loc[key] = el.type === "checkbox" ? el.checked : el.value;
        }
        markDirty();
        if (key === "ambience" || key === "music" || key === "ambience_gain" || key === "music_gain")
          liveBeds();
      };
      el.addEventListener("change", apply);
      el.addEventListener("input", () => {
        if (key === "ambience_gain" || key === "music_gain") {
          const label = body.querySelector(`[data-gain-label="${key}"]`);
          if (label) label.textContent = Number(el.value).toFixed(2);
          loc[key] = Number(el.value);
          markDirty();
          liveBeds();
        }
      });
    });

    body.querySelectorAll("[data-bind^='layer-gain:']").forEach((el) => {
      const i = Number(el.getAttribute("data-bind").split(":")[1]);
      el.addEventListener("input", () => {
        const label = body.querySelector(`[data-gain-label="layer-gain:${i}"]`);
        if (label) label.textContent = Number(el.value).toFixed(2);
        if (!Array.isArray(loc.ambience_layers)) loc.ambience_layers = [];
        const row = loc.ambience_layers[i];
        const fileEl = body.querySelector(`[data-layer-file="${i}"]`);
        const file = fileEl ? fileEl.value : "";
        loc.ambience_layers[i] = { file, gain: Number(el.value) };
        markDirty();
        liveBeds();
      });
    });

    body.querySelectorAll("[data-layer-file]").forEach((el) => {
      el.addEventListener("change", () => {
        const i = Number(el.getAttribute("data-layer-file"));
        if (!Array.isArray(loc.ambience_layers)) loc.ambience_layers = [];
        const gainEl = body.querySelector(`[data-bind="layer-gain:${i}"]`);
        loc.ambience_layers[i] = {
          file: el.value,
          gain: gainEl ? Number(gainEl.value) : 0.32,
        };
        markDirty();
        liveBeds();
      });
    });

    const addLayer = $("design-add-layer");
    if (addLayer) addLayer.onclick = () => {
      if (!Array.isArray(loc.ambience_layers)) loc.ambience_layers = [];
      loc.ambience_layers.push({ file: "", gain: 0.32 });
      markDirty();
      paint();
    };
    body.querySelectorAll("[data-layer-remove]").forEach((btn) => {
      btn.onclick = () => {
        const i = Number(btn.getAttribute("data-layer-remove"));
        loc.ambience_layers.splice(i, 1);
        markDirty();
        paint();
        liveBeds();
      };
    });

    body.querySelectorAll("[data-clock-bind]").forEach((el) => {
      const apply = () => {
        const [idx, path] = el.getAttribute("data-clock-bind").split(":");
        const i = Number(idx);
        if (!Array.isArray(loc.clock)) loc.clock = [];
        if (!loc.clock[i]) loc.clock[i] = { after_round: 1, do: "note", text: "" };
        const raw = String(el.value || "").trim();
        if (path === "after_round") loc.clock[i].after_round = Number(raw || 0);
        else if (path === "do") loc.clock[i].do = raw || "note";
        else if (path === "encounter") {
          if (!raw) delete loc.clock[i].encounter;
          else loc.clock[i].encounter = raw;
        } else if (path === "text") {
          if (!raw) delete loc.clock[i].text;
          else loc.clock[i].text = el.value;
        }
        markDirty();
      };
      el.addEventListener("change", apply);
      if (el.tagName !== "SELECT") el.addEventListener("input", apply);
    });
    const addClock = $("design-add-clock");
    if (addClock) addClock.onclick = () => {
      if (!Array.isArray(loc.clock)) loc.clock = [];
      loc.clock.push({ after_round: (loc.clock.length || 0) + 1, do: "note", text: "" });
      markDirty();
      paint();
    };
    body.querySelectorAll("[data-clock-remove]").forEach((btn) => {
      btn.onclick = () => {
        const i = Number(btn.getAttribute("data-clock-remove"));
        if (!Array.isArray(loc.clock)) return;
        loc.clock.splice(i, 1);
        if (!loc.clock.length) delete loc.clock;
        markDirty();
        paint();
      };
    });

    body.querySelectorAll("[data-feat-bind]").forEach((el) => {
      el.addEventListener("change", () => {
        const [i, path] = el.getAttribute("data-feat-bind").split(":");
        const feat = loc.features[Number(i)];
        if (!feat) return;
        if (path === "words") {
          feat.words = String(el.value || "").split(",").map((s) => s.trim()).filter(Boolean);
        } else if (path === "hidden") {
          feat.hidden = !!el.checked;
          if (!feat.hidden) delete feat.hidden;
        } else if (path.startsWith("check.")) {
          if (!feat.check) feat.check = {};
          const ck = path.slice(6);
          if (el.value === "") delete feat.check[ck];
          else feat.check[ck] = ck === "ability" ? el.value : Number(el.value);
          if (!Object.keys(feat.check).length) delete feat.check;
        } else if (path.startsWith("prose.")) {
          if (!feat.prose) feat.prose = {};
          const pk = path.slice(6);
          if (!el.value) delete feat.prose[pk];
          else feat.prose[pk] = el.value;
          if (!Object.keys(feat.prose).length) delete feat.prose;
        } else {
          feat[path] = el.value;
        }
        writeSoundsFromDom(feat, `feat:${i}`, ["fail", "partial", "open"]);
        markDirty();
      });
    });

    body.querySelectorAll("[data-item-bind]").forEach((el) => {
      el.addEventListener("change", () => {
        const [i, path] = el.getAttribute("data-item-bind").split(":");
        const it = doc.items[Number(i)];
        if (!it) return;
        if (path === "tucked") {
          it.tucked = !!el.checked;
          if (!it.tucked) delete it.tucked;
        } else it[path] = el.value;
        writeSoundsFromDom(it, `item:${i}`, ["read", "take"]);
        markDirty();
      });
    });

    body.querySelectorAll("[data-npc-bind]").forEach((el) => {
      el.addEventListener("change", () => {
        const [i, path] = el.getAttribute("data-npc-bind").split(":");
        const n = doc.npcs[Number(i)];
        if (!n) return;
        if (path === "knowledge") {
          n.knowledge = String(el.value || "").split("\n").map((s) => s.trim()).filter(Boolean);
        } else n[path] = el.value;
        markDirty();
      });
    });
    body.querySelectorAll("[data-npc-line]").forEach((el) => {
      el.addEventListener("change", () => {
        const [i, key] = el.getAttribute("data-npc-line").split(":");
        const n = doc.npcs[Number(i)];
        if (!n) return;
        if (!n.lines) n.lines = {};
        if (!el.value) delete n.lines[key];
        else n.lines[key] = el.value;
        markDirty();
      });
    });

    body.querySelectorAll("[data-scenario-bind]").forEach((el) => {
      el.addEventListener("change", () => {
        doc[el.getAttribute("data-scenario-bind")] = el.value;
        markDirty();
      });
      el.addEventListener("input", () => {
        doc[el.getAttribute("data-scenario-bind")] = el.value;
        markDirty();
      });
    });

    body.querySelectorAll("[data-aim-bind]").forEach((el) => {
      const apply = () => {
        const [idx, path] = el.getAttribute("data-aim-bind").split(":");
        const i = Number(idx);
        if (!Array.isArray(doc.objectives)) doc.objectives = [];
        if (!doc.objectives[i]) doc.objectives[i] = { name: "", description: "" };
        const row = doc.objectives[i];
        const raw = String(el.value || "").trim();
        if (path === "requires_fact") {
          if (!raw) delete row.requires_fact;
          else row.requires_fact = raw;
        } else if (path === "when") {
          row.when = raw || "start";
        } else {
          row[path] = el.value;
        }
        markDirty();
      };
      el.addEventListener("change", apply);
      if (el.tagName !== "SELECT") el.addEventListener("input", apply);
    });
    const addAim = $("design-add-aim");
    if (addAim) addAim.onclick = () => {
      if (!Array.isArray(doc.objectives)) doc.objectives = [];
      doc.objectives.push({ name: "New aim", description: "", when: "start" });
      markDirty();
      paint();
    };
    body.querySelectorAll("[data-aim-remove]").forEach((btn) => {
      btn.onclick = () => {
        const i = Number(btn.getAttribute("data-aim-remove"));
        if (!Array.isArray(doc.objectives)) return;
        doc.objectives.splice(i, 1);
        markDirty();
        paint();
      };
    });

    body.querySelectorAll("[data-journal-bind]").forEach((el) => {
      const apply = () => {
        const rawBind = el.getAttribute("data-journal-bind") || "";
        const colon = rawBind.indexOf(":");
        const i = Number(rawBind.slice(0, colon));
        const path = rawBind.slice(colon + 1);
        if (!Array.isArray(doc.journal)) doc.journal = [];
        if (!doc.journal[i] || typeof doc.journal[i] !== "object") {
          doc.journal[i] = { id: "", title: "", text: "", unlock: { on: "start" } };
        }
        const row = doc.journal[i];
        const raw = String(el.value || "").trim();
        if (path.startsWith("unlock.")) {
          if (!row.unlock || typeof row.unlock !== "object") row.unlock = {};
          const key = path.slice(7);
          if (!raw) delete row.unlock[key];
          else row.unlock[key] = raw;
          if (!Object.keys(row.unlock).length) delete row.unlock;
        } else if (path === "expands") {
          if (!raw) delete row.expands;
          else row.expands = raw;
        } else if (path === "id" || path === "title") {
          if (!raw) delete row[path];
          else row[path] = raw;
        } else {
          row[path] = el.value;
        }
        markDirty();
      };
      el.addEventListener("change", apply);
      if (el.tagName !== "SELECT") el.addEventListener("input", apply);
    });
    const addJournal = $("design-add-journal");
    if (addJournal) addJournal.onclick = () => {
      if (!Array.isArray(doc.journal)) doc.journal = [];
      const n = doc.journal.length + 1;
      doc.journal.push({
        id: `entry-${n}`,
        title: "New entry",
        text: "",
        unlock: { on: "start" },
      });
      markDirty();
      paint();
    };
    body.querySelectorAll("[data-journal-remove]").forEach((btn) => {
      btn.onclick = () => {
        const i = Number(btn.getAttribute("data-journal-remove"));
        if (!Array.isArray(doc.journal)) return;
        doc.journal.splice(i, 1);
        markDirty();
        paint();
      };
    });

    body.querySelectorAll("[data-sound-file]").forEach((el) => {
      el.addEventListener("change", () => {
        const prefix = el.getAttribute("data-sound-file");
        applySoundPrefix(prefix);
        markDirty();
      });
    });
    body.querySelectorAll("[data-bind^='sound-gain:']").forEach((el) => {
      el.addEventListener("input", () => {
        const bind = el.getAttribute("data-bind");
        const label = body.querySelector(`[data-gain-label="${bind}"]`);
        if (label) label.textContent = Number(el.value).toFixed(2);
        const prefix = bind.slice("sound-gain:".length);
        applySoundPrefix(prefix);
        markDirty();
      });
    });
    body.querySelectorAll("[data-preview]").forEach((btn) => {
      btn.onclick = () => {
        const prefix = btn.getAttribute("data-preview");
        const ref = readSoundRef(prefix);
        if (ref && window.placeAudio) window.placeAudio.previewFile(ref.file, ref.gain);
      };
    });
  }

  function applySoundPrefix(prefix) {
    const loc = locRow();
    if (!loc) return;
    if (prefix.startsWith("feat:")) {
      const [idx] = prefix.slice(5).split(".");
      const feat = loc.features[Number(idx)];
      if (feat) writeSoundsFromDom(feat, `feat:${idx}`, ["fail", "partial", "open"]);
    } else if (prefix.startsWith("item:")) {
      const [idx] = prefix.slice(5).split(".");
      const it = doc.items[Number(idx)];
      if (it) writeSoundsFromDom(it, `item:${idx}`, ["read", "take"]);
    } else if (prefix.startsWith("npc:")) {
      const [idx] = prefix.slice(4).split(".");
      const n = doc.npcs[Number(idx)];
      if (!n) return;
      const keys = Object.keys(n.lines || {}).concat(
        ["ask", "stay", "plea_success", "plea_fail", "knife_resolve", "knife_force", "knife_force_fail", "knife_fail", "knife_hold"]
      );
      writeSoundsFromDom(n, `npc:${idx}`, [...new Set(keys)].filter((k) => !/dc$/i.test(k)));
    }
  }

  async function load() {
    const state = window.__dmState;
    locId = (state && state.location && state.location.id) || "";
    const [scenario, audio] = await Promise.all([
      api("/api/scenario"),
      api("/api/audio"),
    ]);
    doc = scenario.document || scenario;
    revision = scenario.revision;
    audioFiles = (audio && audio.files) || [];
    dirty = false;
    setStatus("");
    paint();
  }

  async function save() {
    if (!doc) return;
    setStatus("Saving…");
    try {
      const data = await api("/api/scenario", { document: doc, revision });
      if (!data.ok) {
        setStatus((data.issues || ["Could not save"]).join(" · "), "err");
        return;
      }
      doc = data.document || doc;
      revision = data.revision;
      dirty = false;
      setStatus("Saved to YAML", "ok");
      if (typeof window.refreshState === "function") await window.refreshState();
      else if (typeof window.loadState === "function") await window.loadState();
      liveBeds();
    } catch (err) {
      const issues = err.data && err.data.issues;
      setStatus(issues ? issues.join(" · ") : err.message, "err");
    }
  }

  async function openSheet() {
    open = true;
    const sheet = $("design-sheet");
    const btn = $("edit-mode");
    if (sheet) {
      sheet.classList.add("open");
      sheet.setAttribute("aria-hidden", "false");
    }
    if (btn) btn.setAttribute("aria-pressed", "true");
    try {
      await load();
    } catch (err) {
      setStatus(err.message, "err");
    }
  }

  function closeSheet() {
    if (dirty && !window.confirm("Discard unsaved design changes?")) return;
    open = false;
    dirty = false;
    const sheet = $("design-sheet");
    const btn = $("edit-mode");
    if (sheet) {
      sheet.classList.remove("open");
      sheet.setAttribute("aria-hidden", "true");
    }
    if (btn) btn.setAttribute("aria-pressed", "false");
  }

  function boot() {
    const btn = $("edit-mode");
    if (!btn) return;
    btn.onclick = () => {
      if (open) closeSheet();
      else openSheet();
    };
    $("design-close").onclick = closeSheet;
    $("design-save").onclick = save;
    $("design-sheet").addEventListener("click", (e) => {
      if (e.target.id === "design-sheet") closeSheet();
    });
    document.querySelectorAll("#design-tabs button").forEach((b) => {
      b.onclick = () => {
        tab = b.getAttribute("data-tab");
        document.querySelectorAll("#design-tabs button").forEach((x) => {
          const on = x === b;
          x.setAttribute("aria-selected", on ? "true" : "false");
          x.classList.toggle("journal-tab-on", on);
        });
        paint();
      };
    });
  }

  window.designMode = { open: openSheet, close: closeSheet, refresh: load };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", boot);
  else boot();
})();
