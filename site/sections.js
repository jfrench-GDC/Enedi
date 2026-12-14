// The homepage's own sections: the authoring preview, how a table looks to each seat,
// the engine's four stages and the rulesets shelf. The playable demo is minster.js.
// Everything here is read-only: nothing is saved, sent or played until the visitor asks.
(() => {
  const $ = (selector, root = document) => root.querySelector(selector);
  const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
  const reduce = matchMedia("(prefers-reduced-motion: reduce)");
  const behaviour = () => reduce.matches ? "auto" : "smooth";
  const curly = text => String(text).replace(/(\w)'(?=\w)/g, "$1’");
  const data = typeof minster === "object" ? minster : null;

  // ---- the real header height, so every in-page jump lands beneath it ------------------
  const header = $(".nav");
  function measureHeader() {
    if (header) document.documentElement.style.setProperty("--nav-real", header.offsetHeight + "px");
  }
  measureHeader();
  addEventListener("resize", measureHeader);
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(measureHeader);

  // ---- phone presentation: fold the detail, keep every word in the page ----------------
  // `details.mfold` is open in the markup, so with no script (or on a desktop) every word shows and the
  // summary is hidden by the stylesheet. On a phone the detail starts folded; the visitor's own choice sticks.
  const phoneView = matchMedia("(max-width: 700px)");
  const folds = $$("details.mfold, details[data-fold]");
  folds.forEach(box => {
    const summary = $("summary", box);
    if (summary) summary.addEventListener("click", () => { box.dataset.touched = "1"; });
  });
  function syncPhoneView() {
    folds.forEach(box => {
      if (!phoneView.matches) box.open = true;
      else if (!box.dataset.touched) box.open = false;
    });
    // On a wide screen the plan headers are plain headings, not controls.
    $$("details[data-fold] > summary").forEach(summary => {
      if (phoneView.matches) summary.removeAttribute("tabindex");
      else summary.setAttribute("tabindex", "-1");
    });
    // A strip that scrolls sideways must be reachable from the keyboard.
    $$("[data-strip]").forEach(strip => {
      if (phoneView.matches) strip.setAttribute("tabindex", "0");
      else strip.removeAttribute("tabindex");
    });
  }
  phoneView.addEventListener("change", syncPhoneView);
  syncPhoneView();

  // ---- the footer's "System requirements" opens the disclosure it points at ------------
  function openTarget() {
    const id = location.hash.slice(1);
    const target = id && document.getElementById(id);
    if (target && target.tagName === "DETAILS") target.open = true;
  }
  addEventListener("hashchange", openTarget);
  openTarget();
  $$("[data-open]").forEach(link => link.addEventListener("click", () => {
    const target = document.getElementById(link.dataset.open);
    if (target && target.tagName === "DETAILS") target.open = true;
  }));

  // ---- one real turn, from the demo's own data -----------------------------------------
  if (data && data.run) {
    const rec = data.run.rec || [];
    const win = rec.find(r => r.k === "s" && /impression/.test(r.x));
    const face = 16;                                  // a face inside the engine's success band for this check
    const total = face + data.proficiency;
    const narration = win ? curly(win.x).replace(/\s+/g, " ").trim() : "";
    const chip = `Engine result · Examine the seal · ${face} + ${data.proficiency} = ${total} against ${data.difficulty} · Success`;
    $$("[data-resolved]").forEach(el => { el.innerHTML = `${face} + ${data.proficiency} = ${total}, against ${data.difficulty}. <b>Success.</b>`; });
    if (narration) $$("[data-performed], [data-narration]").forEach(el => { el.textContent = narration; });
    $$("[data-engine-chip]").forEach(el => { el.textContent = chip; });
    const entry = data.journal && data.journal["dock-barrel"];
    if (entry) $$("[data-recorded]").forEach(el => { el.textContent = `1 Vision spent. The sigil discovered: ${curly(entry.title)}.`; });
  }

  // ---- the authoring preview: six views, one at a time ---------------------------------
  const authoring = $("#authoring");
  const tabStrip = $("#auth-tabs");
  const tabs = $$("#auth-tabs [role=tab]");
  const panes = tabs.map(tab => document.getElementById(tab.getAttribute("aria-controls")));
  function showPane(name, focus) {
    tabs.forEach((tab, i) => {
      const on = tab.dataset.pane === name;
      tab.setAttribute("aria-selected", String(on));
      tab.tabIndex = on ? 0 : -1;
      panes[i].hidden = !on;
      if (on && focus) tab.focus({ preventScroll: true });
      // On a phone the tabs are a strip: bring the chosen one to the middle of it.
      if (on && tabStrip.scrollWidth > tabStrip.clientWidth) {
        tabStrip.scrollTo({ left: tab.offsetLeft - (tabStrip.clientWidth - tab.offsetWidth) / 2, behavior: reduce.matches ? "auto" : "smooth" });
      }
    });
    // Leaving the Audio view stops the mix; nothing keeps playing out of sight.
    const mix = $("#mix-play");
    if (name !== "sound" && mix && mix.getAttribute("aria-pressed") === "true") mix.click();
  }
  tabs.forEach((tab, i) => {
    tab.addEventListener("click", () => showPane(tab.dataset.pane));
    tab.addEventListener("keydown", event => {
      const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[event.key];
      if (to === undefined) return;
      event.preventDefault();
      showPane(tabs[(to + tabs.length) % tabs.length].dataset.pane, true);
    });
  });
  // "Explore the rules →" and friends: open the right view, land on the preview, focus its tab.
  $$("[data-show]").forEach(link => link.addEventListener("click", event => {
    event.preventDefault();
    showPane(link.dataset.show);
    authoring.scrollIntoView({ behavior: behaviour(), block: "start" });
    $(`#auth-tabs [data-pane="${link.dataset.show}"]`).focus({ preventScroll: true });
  }));
  // The board opens on a place the demo does not visit.
  const square = $('#minster-map [data-place="the-town-square"]');
  if (square) square.click();

  // ---- Dialogue: every reply carries its own authored outcomes -------------------------
  const TALK = {
    wait: {
      check: 12,
      ok: "He keeps a hand on the tiller. “A while longer. Not the night.”",
      fail: "He will not meet your eye. “I will not stay past what I said. Get back in the skiff, or I leave without you.”"
    },
    knife: {
      check: 12,
      cost: "1 Insight",
      gate: "Only after he brings the knife up, which he does when Charles questions him",
      ok: "You speak to the fear in him, and it is enough. His hand leaves the blade. He turns it and sets the handle in your palm. “Bring it back if the fog lets you.”",
      fail: "His hand stays on the blade. “This is the only thing I trust in this fog. Find your own.” That is his refusal."
    },
    force: {
      check: 12,
      cost: "1 Brawn",
      gate: "Only after he has refused the ask. If Charles never asks, he is never refused",
      ok: "You take the knife off his belt. The skiff kicks as he goes over the side, and the red water closes over him. The handle is in your hand. Something in you slips. (Sanity −1.)",
      fail: "You wrench at the blade and he holds it, knuckles white on the handle. The knife stays on his belt. You may try again."
    },
    stay: { ok: "You tell him to go. He does not argue. When the skiff is gone the dock is quieter — and then it is not." }
  };
  const talkOut = $("#talk-out");
  const picks = $$("[data-talk]");
  function branch(tag, text, kind) {
    const box = document.createElement("div");
    box.className = "branch " + kind;
    const label = document.createElement("p");
    label.className = "branch-tag";
    label.textContent = tag;
    const line = document.createElement("p");
    line.textContent = text;
    box.append(label, line);
    return box;
  }
  function talk(name) {
    const reply = TALK[name];
    if (!reply) return;
    picks.forEach(button => button.setAttribute("aria-pressed", String(button.dataset.talk === name)));
    talkOut.replaceChildren();
    if (reply.check) {
      if (reply.gate) talkOut.append(branch("Locked until", reply.gate, "no"));
      const cost = reply.cost ? ` · costs ${reply.cost}` : "";
      talkOut.append(branch(`If the check succeeds · difficulty ${reply.check}${cost}`, reply.ok, "ok"), branch("If it fails", reply.fail, "no"));
    } else {
      talkOut.append(branch("No check. Always", reply.ok, "ok"));
    }
  }
  picks.forEach(button => button.addEventListener("click", () => talk(button.dataset.talk)));
  if (talkOut) talk("wait");

  // ---- Rules: the engine's own check (gate.py), with the kiosk door's real numbers -----
  const rule = { dc: 12, partial: 2, cost: 2, bonus: 0 };
  const LIMITS = { dc: [5, 20], partial: [0, 5], cost: [0, 4], bonus: [0, 5] };
  const PROSE = {
    success: "The kiosk door splinters inward. You step into the dark.",
    partial: "You crash through the kiosk door — splinters and a hard jar of pain.",
    fail: "You bounce off the kiosk door. The frame holds — your shoulder does not."
  };
  function span(list) {
    if (!list.length) return "never";
    return list[0] === list[list.length - 1] ? String(list[0]) : `${list[0]}–${list[list.length - 1]}`;
  }
  function renderRule() {
    const by = { crit: [], success: [], partial: [], fail: [] };
    for (let natural = 1; natural <= 20; natural++) {
      const total = natural + rule.bonus;
      let out;
      if (natural === 20 || total >= 20) out = "crit";
      else if (rule.partial && rule.dc - rule.partial <= total && total < rule.dc) out = "partial";
      else if (total >= rule.dc) out = "success";
      else out = "fail";
      by[out].push(natural);
    }
    const pct = list => Math.round(list.length * 5);
    const win = by.crit.length + by.success.length;
    for (const key of Object.keys(rule)) $("#r-" + key).textContent = key === "bonus" && rule.bonus ? `+${rule.bonus}` : String(rule[key]);
    $("#r-sentence").textContent = `Spend ${rule.cost ? rule.cost + " Brawn" : "nothing"} and roll a d20${rule.bonus ? ` +${rule.bonus}` : ""}. Charles needs ${rule.dc} to force the door. `
      + `Success on ${span([...by.success, ...by.crit].sort((a, b) => a - b))}, a near miss on ${span(by.partial)}, a fail on ${span(by.fail)}.`;
    const bar = $("#r-bar");
    bar.replaceChildren();
    for (let natural = 1; natural <= 20; natural++) {
      const cell = document.createElement("i");
      const kind = by.crit.includes(natural) ? "crit" : by.success.includes(natural) ? "success" : by.partial.includes(natural) ? "partial" : "fail";
      cell.className = kind;
      cell.textContent = natural;
      bar.append(cell);
    }
    bar.setAttribute("aria-label", `d20 faces: fail ${pct(by.fail)}%, near miss ${pct(by.partial)}%, success ${pct(by.success) + pct(by.crit)}%`);
    const rows = [
      ["success", "Success", win, PROSE.success],
      ["partial", "Near miss", by.partial.length, PROSE.partial + " (1 damage)"],
      ["fail", "Fail", by.fail.length, PROSE.fail + " (1 damage)"]
    ];
    const list = $("#r-outcomes");
    list.replaceChildren();
    for (const [kind, name, count, prose] of rows) {
      const li = document.createElement("li");
      li.className = kind;
      const head = document.createElement("b");
      head.textContent = `${name} ${count * 5}%`;
      li.append(head, document.createTextNode(" " + prose));
      list.append(li);
    }
  }
  $$(".stepper").forEach(box => {
    const field = box.dataset.field;
    $$("button", box).forEach(button => button.addEventListener("click", () => {
      const [low, high] = LIMITS[field];
      rule[field] = Math.min(high, Math.max(low, rule[field] + Number(button.dataset.step)));
      renderRule();
    }));
  });
  renderRule();

  // ---- Playtesting: a labelled replay of recorded results ------------------------------
  const STEPS = [
    { verb: "Read Jamerson’s letter", kind: "ok", note: "Accepted" },
    { verb: "Question the skiffman", kind: "ok", note: "Accepted" },
    { verb: "Examine the seal", kind: "pass", note: "16 + 2 = 18 against 12 · Success · 1 Vision" },
    { verb: "Ready the fisher’s knife", kind: "block", note: "Refused by the engine: “You do not have ‘knife’ in hand”" },
    { verb: "Ask the skiffman for his knife", kind: "miss", note: "4 + 2 = 6 against 12 · Failure" },
    { verb: "Recall where he has seen the mark", kind: "ok", note: "Accepted · 1 Insight" }
  ];
  const log = $("#agent-log");
  const score = $("#agent-score");
  let shown = 0;
  let timer = 0;
  function renderAgent() {
    log.replaceChildren();
    STEPS.forEach((step, i) => {
      const li = document.createElement("li");
      li.className = (i < shown ? "done " : "wait ") + step.kind;
      const verb = document.createElement("b");
      verb.textContent = step.verb;
      const note = document.createElement("span");
      note.textContent = i < shown ? step.note : "Waiting";
      li.append(verb, note);
      log.append(li);
    });
    const done = STEPS.slice(0, shown);
    const rolled = done.filter(s => s.kind === "pass" || s.kind === "miss");
    const rows = [
      ["Actions tried", String(done.length)],
      ["Blocked by the engine", String(done.filter(s => s.kind === "block").length)],
      ["Checks passed", `${done.filter(s => s.kind === "pass").length} of ${rolled.length}`],
      ["Places reached", shown ? "1 of 5" : "0"]
    ];
    score.replaceChildren();
    for (const [name, value] of rows) {
      const wrap = document.createElement("div");
      const dt = document.createElement("dt");
      dt.textContent = name;
      const dd = document.createElement("dd");
      dd.textContent = value;
      wrap.append(dt, dd);
      score.append(wrap);
    }
    const run = $("#agent-run");
    run.textContent = shown >= STEPS.length ? "↻ Run it again" : shown ? "▶ Running…" : "▶ Run the test";
  }
  function stopAgent() { clearInterval(timer); timer = 0; }
  function runAgent() {
    stopAgent();
    shown = 0;
    renderAgent();
    if (reduce.matches) { shown = STEPS.length; renderAgent(); return; }
    timer = setInterval(() => {
      shown += 1;
      renderAgent();
      if (shown >= STEPS.length) stopAgent();
    }, 650);
  }
  if (log) {
    $("#agent-run").addEventListener("click", runAgent);
    $("#agent-reset").addEventListener("click", () => { stopAgent(); shown = 0; renderAgent(); });
    renderAgent();
  }

  // ---- Live editing: before and after --------------------------------------------------
  const live = $("#live-edit");
  if (live) {
    const apply = $("#live-apply");
    apply.addEventListener("click", () => {
      const after = live.dataset.state !== "after";
      live.dataset.state = after ? "after" : "before";
      apply.setAttribute("aria-pressed", String(after));
      apply.textContent = after ? "Undo the change" : "Save the change";
      $("#live-cost").textContent = after ? "Brawn 1" : "Brawn 2";
      $("#live-hint").textContent = `The kiosk door is locked. Shoulder it (Brawn ${after ? 1 : 2}) or find the booth key.`;
      $("#live-status").textContent = after
        ? "Saved. The table reads the new cost and the campaign carries on from where it is."
        : "Back to the first version. The table is open and the campaign is where it was.";
    });
  }

  // ---- Play your way: who is at the table, and who is looking --------------------------
  const frame = $("#table-frame");
  const seatLine = $("#seat-line");
  const seatCopy = {
    "solo+assisted": "You keep the story. A model proposes narration and dialogue, and you decide what becomes part of the world. The engine still applies the rules.",
    "group+assisted": "You are the GM. Players join on their phones. A model proposes narration, and you decide what is said.",
    "solo+ai": "You play. An AI Game Master narrates what the engine resolved. It cannot change a roll.",
    "group+ai": "A group at the table. An AI Game Master narrates. Each player sees only their own character.",
    "solo+human": "You run the adventure yourself. Enedi rolls the dice, applies the rules and keeps the campaign.",
    "group+human": "You are the GM. Players join on their phones. Your desk keeps what they are not meant to know."
  };
  const seat = { company: "solo", guide: "assisted" };
  const gmTab = $("#role-gm");
  function renderSeat() {
    seatLine.textContent = seatCopy[seat.company + "+" + seat.guide];
    frame.dataset.company = seat.company;
    frame.dataset.guide = seat.guide;
    gmTab.textContent = seat.guide === "ai" ? "AI Game Master" : "Game Master";
  }
  $$(".seg button[data-set]").forEach(button => button.addEventListener("click", () => {
    seat[button.dataset.set] = button.dataset.value;
    $$(`.seg button[data-set="${button.dataset.set}"]`).forEach(peer => peer.setAttribute("aria-pressed", String(peer === button)));
    renderSeat();
  }));
  renderSeat();
  const roleTabs = $$(".role-tabs [role=tab]");
  function showView(name, focus) {
    frame.dataset.view = name;
    roleTabs.forEach(tab => {
      const on = tab.dataset.view === name;
      tab.setAttribute("aria-selected", String(on));
      tab.tabIndex = on ? 0 : -1;
      if (on && focus) tab.focus();
    });
  }
  roleTabs.forEach((tab, i) => {
    tab.addEventListener("click", () => showView(tab.dataset.view));
    tab.addEventListener("keydown", event => {
      const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: roleTabs.length - 1 }[event.key];
      if (to === undefined) return;
      event.preventDefault();
      showView(roleTabs[(to + roleTabs.length) % roleTabs.length].dataset.view, true);
    });
  });

  // ---- The rulesets shelf --------------------------------------------------------------
  const shelf = $("#shelf");
  const covers = $$("#shelf .cover");
  const filters = $$(".library-tools button");
  const note = $("#cover-note");
  const count = $("#lib-count");
  const back = $("#lib-back");
  const fwd = $("#lib-fwd");
  const allToggle = $("#lib-all");
  const open = () => covers.filter(cover => !cover.hidden);
  const phone = matchMedia("(max-width: 700px)");
  function centre(cover, smooth) {
    const left = cover.offsetLeft - (shelf.clientWidth - cover.offsetWidth) / 2;
    shelf.scrollTo({ left, behavior: smooth && !reduce.matches ? "smooth" : "auto" });
  }
  function choose(cover, scroll = true) {
    covers.forEach(other => {
      const on = other === cover;
      other.classList.toggle("is-on", on);
      other.setAttribute("aria-pressed", String(on));
    });
    note.textContent = cover.dataset.note || "";
    const list = open();
    const at = list.indexOf(cover);
    count.textContent = `${at + 1} / ${list.length}`;
    back.disabled = at <= 0;
    fwd.disabled = at >= list.length - 1;
    if (scroll && !shelf.classList.contains("is-grid")) centre(cover, true);
  }
  const current = () => covers.find(cover => cover.classList.contains("is-on")) || open()[0];
  covers.forEach(cover => cover.addEventListener("click", () => choose(cover)));
  back.addEventListener("click", () => { const list = open(); choose(list[Math.max(0, list.indexOf(current()) - 1)]); });
  fwd.addEventListener("click", () => { const list = open(); choose(list[Math.min(list.length - 1, list.indexOf(current()) + 1)]); });
  filters.forEach(filter => filter.addEventListener("click", () => {
    const kind = filter.dataset.filter;
    filters.forEach(peer => {
      peer.classList.toggle("is-on", peer === filter);
      peer.setAttribute("aria-pressed", String(peer === filter));
    });
    covers.forEach(cover => { cover.hidden = kind !== "all" && cover.dataset.kind !== kind; });
    shelf.scrollLeft = 0;
    choose(open()[0]);
  }));
  allToggle.addEventListener("click", () => {
    const grid = shelf.classList.toggle("is-grid");
    allToggle.setAttribute("aria-pressed", String(grid));
    allToggle.textContent = grid ? "Show the carousel" : "View all";
    if (!grid) centre(current(), false);
  });
  // On a phone the cover in the middle of the strip is the selected one.
  let settle = 0;
  shelf.addEventListener("scroll", () => {
    if (!phone.matches || shelf.classList.contains("is-grid")) return;
    clearTimeout(settle);
    settle = setTimeout(() => {
      const middle = shelf.scrollLeft + shelf.clientWidth / 2;
      const near = open().reduce((best, cover) => Math.abs(cover.offsetLeft + cover.offsetWidth / 2 - middle) < Math.abs(best.offsetLeft + best.offsetWidth / 2 - middle) ? cover : best);
      if (near !== current()) choose(near, false);
    }, 90);
  }, { passive: true });
  // Mouse dragging, alongside the trackpad and touch.
  let drag = null;
  shelf.addEventListener("pointerdown", event => {
    if (event.pointerType !== "mouse" || event.button !== 0 || shelf.classList.contains("is-grid")) return;
    drag = { x: event.clientX, left: shelf.scrollLeft, moved: false };
  });
  addEventListener("pointermove", event => {
    if (!drag) return;
    const dx = event.clientX - drag.x;
    if (Math.abs(dx) > 6) drag.moved = true;
    if (drag.moved) shelf.scrollLeft = drag.left - dx;
  });
  addEventListener("pointerup", () => {
    if (drag && drag.moved) shelf.addEventListener("click", event => event.stopPropagation(), { capture: true, once: true });
    drag = null;
  });
  choose(current(), false);
})();
