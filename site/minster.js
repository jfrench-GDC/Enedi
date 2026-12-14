// The Bell's Red Requiem: a read-only preview, independent of any saved table.
(() => {
  // The waitlist questionnaire (and its WAITLIST_ENDPOINT setting) lives in waitlist.js.
  const byId = id => document.getElementById(id);
  const audio = "assets/enedi/audio/";
  const put = (selector, value) => {
    document.querySelectorAll(selector).forEach(el => el.textContent = value);
  };
  // The scenario data uses straight apostrophes; the page sets curly ones.
  const curly = text => text.replace(/(\w)'(?=\w)/g, "$1’");
  put("[data-adventure]", curly(minster.title));
  put("[data-player]", minster.player);
  put("[data-speaker], #speaker", minster.speaker);
  byId("inventory").textContent = `Carrying: ${minster.inventory.join(", ")}`;
  byId("skiffman-line").textContent = curly(minster.dialogue).replace(/"([^"]*)"/g, "“$1”");
  for (const event of minster.clock) {
    const beat = document.createElement("li");
    beat.textContent = `Round ${event.round} · ${event.text}`;
    byId("dock-clock").append(beat);
  }

  const nodes = document.querySelectorAll("#minster-map button");
  function inspect(node) {
    const place = minster.places[node.dataset.place];
    nodes.forEach(other => other.setAttribute("aria-pressed", String(node === other)));
    byId("place-name").textContent = place.name;
    byId("place-light").textContent = `Minster-on-Sea · ${place.environment}`;
    byId("place-description").textContent = place.description;
    byId("place-features").textContent = place.features.join(" · ");
    byId("place-exits").textContent = place.exits.join(" · ");
    byId("place-lock").textContent = place.hints.join(" ");
  }
  nodes.forEach(node => {
    node.querySelector("span").textContent = minster.places[node.dataset.place].name;
    node.addEventListener("click", () => inspect(node));
  });
  inspect(nodes[0]);

  // A small mixer: every layer is opt-in, and nothing plays until the visitor asks.
  const mixer = [];
  const mixPlay = byId("mix-play");
  const mixReset = byId("mix-reset");
  const label = file => {
    const name = file.replace(".mp3", "").replaceAll("-", " ");
    return name[0].toUpperCase() + name.slice(1);
  };
  const levels = new Map();
  const heard = (layer, value) => { layer.volume = Math.min(1, value / 100 * .5); };
  for (const [file, gain] of Object.entries(minster.tracks)) {
    const start = Math.round(Math.min(1, gain) * 100);
    const row = document.createElement("div");
    row.className = "mix-row";
    const text = document.createElement("label");
    const title = document.createElement("span");
    title.textContent = label(file);
    const level = document.createElement("output");
    level.textContent = `${start}%`;
    const slider = document.createElement("input");
    slider.type = "range";
    slider.min = 0;
    slider.max = 100;
    slider.value = start;
    slider.setAttribute("aria-label", `${label(file)} volume`);
    const layer = new Audio();
    layer.loop = true;
    layer.preload = "none";
    layer.src = `${audio}${file}`;
    heard(layer, start);
    slider.addEventListener("input", () => {
      level.textContent = `${slider.value}%`;
      slider.style.setProperty("--fill", `${slider.value}%`);
      heard(layer, Number(slider.value));
    });
    slider.style.setProperty("--fill", `${start}%`);
    levels.set(slider, start);
    mixer.push({ layer, slider });
    text.append(title, level);
    row.append(text, slider);
    byId("tracks").append(row);
  }
  function silence() {
    mixer.forEach(({ layer }) => layer.pause());
    mixPlay.setAttribute("aria-pressed", "false");
    mixPlay.textContent = "▶ Play scene";
  }
  mixPlay.addEventListener("click", async () => {
    if (mixPlay.getAttribute("aria-pressed") === "true") return silence();
    muteDock();
    mixPlay.setAttribute("aria-pressed", "true");
    mixPlay.textContent = "❚❚ Pause scene";
    const started = await Promise.allSettled(mixer.map(({ layer, slider }) => Number(slider.value) ? layer.play() : Promise.resolve()));
    if (started.every(status => status.status === "rejected")) {
      silence();
      mixPlay.textContent = "Retry sound";
    }
  });
  mixReset.addEventListener("click", () => {
    for (const { layer, slider } of mixer) {
      const start = levels.get(slider);
      slider.value = start;
      slider.style.setProperty("--fill", `${start}%`);
      slider.previousElementSibling.querySelector("output").textContent = `${start}%`;
      heard(layer, start);
    }
  });
  new IntersectionObserver(([entry]) => {
    if (!entry.isIntersecting) silence();
  }).observe(byId("tracks"));
  document.addEventListener("studio-leave-sound", silence);

  const sound = byId("dock-sound");
  const ambience = Object.entries(minster.tracks).map(([file, gain]) => {
    const layer = new Audio();
    layer.preload = "none";
    layer.src = `${audio}${file}`;
    layer.loop = true;
    layer.volume = Math.min(1, gain * .28);
    return layer;
  });
  function muteDock() {
    ambience.forEach(layer => layer.pause());
    sound.setAttribute("aria-pressed", "false");
    sound.querySelector("span").textContent = "Sound off";
  }
  sound.addEventListener("click", async () => {
    if (sound.getAttribute("aria-pressed") === "true") return muteDock();
    silence();
    sound.setAttribute("aria-pressed", "true");
    sound.querySelector("span").textContent = "Sound on";
    const started = await Promise.allSettled(ambience.map(layer => layer.play()));
    if (started.every(status => status.status === "rejected") && sound.getAttribute("aria-pressed") === "true") {
      muteDock();
      sound.querySelector("span").textContent = "Retry sound";
    }
  });
  new IntersectionObserver(([entry]) => {
    if (!entry.isIntersecting) muteDock();
  }).observe(byId("play"));
  const film = byId("walkthrough");
  const video = film.querySelector("video");
  document.querySelectorAll("[data-film]").forEach(button => button.addEventListener("click", () => {
    silence();
    muteDock();
    if (!video.getAttribute("src")) {
      const wide = Math.max(innerWidth, innerHeight) * (devicePixelRatio || 1) >= 2400 && innerWidth >= 1100;
      video.src = wide ? video.dataset.srcUhd : video.dataset.srcHd;
    }
    film.showModal();
    video.play().catch(() => { /* The native controls are available for manual playback. */ });
  }));
  film.addEventListener("close", () => video.pause());
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      silence();
      muteDock();
      video.pause();
    }
  });

  // ---------------------------------------------------------------------------------
  // The run: the Slipway to the Red Townsman. Every outcome below was settled by the
  // engine (see minster_run.py); this code picks a d20 face and replays what it found.
  //
  // The page is one layout in every state. Top: progress and sound. Upper: the picture
  // (or, in the fight, the Townsman's card). Middle: what is happening. Lower: what Charles
  // can do, with what it costs. Bottom: Charles.
  // ---------------------------------------------------------------------------------
  const run = minster.run;
  const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
  const evidence = byId("evidence");
  const art = "assets/enedi/dice/";
  const play = "assets/enedi/play/";
  // the four d4 faces of Charles's dice (the engine's attributes), then the blank face
  const marks = ["brawn", "finesse", "vision", "insight", "empty"];
  const NUMBER = ["no", "one", "two", "three", "four", "five", "six"];
  const entries = minster.journal;
  const ORDER = ["jamerson-letter", "skiffman-first", "skiffman-gone", "dock-barrel", "townsman-first"];
  // A beat's name is read out (and shown in the label) only once it is reached; the two that name the fight wait until then.
  // "Into the fog" is the one beat the single wait carries Charles through (the rounds in which the fog comes in).
  const BEATS = ["The Slipway", "The warning", "Cast off", "Into the fog", "Out of the fog", "The fight", "Resolved"];
  // "End round" and "Wait a while" are both the engine's roll_round; the wait is that, once per empty round.
  const isEnd = oid => oid === "end" || oid === "wait";
  const LABEL = {
    f: "Failure", p: "Partial success", s: "Success", c: "Critical success", h: "Hit", m: "Miss", d: "Done"
  };
  // What the engine compares a roll with, as the page words it.
  const VS = { difficulty: "Difficulty", armour: "Armour", "the blow": "Enemy roll" };
  const FREE_ID = { letter: 1, ask: 1 };
  // The two checks Charles makes away from the fight: they get a roll beat and a discovery beat.
  const INVESTIGATION = { study: 1, knife: 1, force: 1 };
  // The pictures the rows carry (the rest are plain text, as in the design).
  const ROW_ICON = { letter: "letter.webp", ask: "speech.webp", knife: "speech.webp" };
  // What a check turned up, as the discovery beat names it (a journal title wins when the engine opens one).
  const FOUND = {
    study: { s: "The Red-Marked Barrel", c: "The Red-Marked Barrel", p: "An impression in the wax", f: "A smear of red" },
    knife: { s: "The skiffman’s knife", c: "The skiffman’s knife", p: "He hesitates", f: "He keeps his blade" },
    force: { s: "The knife, taken", c: "The knife, taken", p: "His grip holds", f: "His grip holds" }
  };
  // The two ways to the knife (D-034): both are the engine's talk verb, so both are shut out of a fight.
  const KNIFE_ROUTE = { knife: 1, force: 1 };
  // One counter a round (D-038): a held counter leaves the blow staged, a failed one lands it in the same step.
  const COUNTER = { block: 1, dodge: 1, cover: 1 };
  const lands = (oid, code) => oid === "blow" || (COUNTER[oid] && code === "f");
  const ASK_LABEL = { study: "Examine the barrel", knife: "Ask for his knife", force: "Force it from him" };
  // What a row says under its name when nothing is rolled. "End round" is the engine's roll_round: a fresh pool
  // (what was left of this one is lost) and the place's clock moves; in a fight the foe's blow may open.
  const HINT = {
    recall: "No roll.", ready: "No roll. No cost. Ready from the next round.", slash: "No roll.",
    blow: "The swing resolves as it stands.",
    end: fight => `Roll ${NUMBER[run.four.count]} new dice. ${fight ? "The Townsman may act." : "Time passes."}`,
    // The wait: how many rounds the engine runs, from the build ("Two rounds pass.").
    wait: (fight, o) => `${run.rec[o[4][0][1]].x} Unspent dice are lost.`
  };
  const MINUS = "\u2212";
  const el = {
    where: byId("run-where"), rolls: byId("rolls"), char: byId("char"), fold: byId("char-fold"),
    vitals: byId("vitals"), strip: byId("run-strip"), now: byId("run-now"), objective: byId("objective"),
    objectiveRow: byId("run-objective"), pool: byId("pool"),
    action: byId("action-die"), actionBox: byId("die-box"), actionImg: byId("die-img"), rollFig: byId("roll-fig"),
    rollEq: byId("roll-eq"), rollSub: byId("roll-sub"),
    foeFig: byId("foe-fig"), foeDie: byId("foe-die"), foeBox: byId("foe-box"), foeImg: byId("foe-img"),
    foeEq: byId("foe-eq"), foeSub: byId("foe-sub"),
    stage: byId("stage"), scene: byId("scene"), caption: byId("scene-caption"),
    foeCard: byId("foe-card"), foeToggle: byId("foe-toggle"), foeToggleText: byId("foe-toggle-text"),
    foeName: byId("foe-name"), foeTier: byId("foe-tier"), foeMini: byId("foe-mini"),
    foePips: byId("foe-pips"), foePipsMini: byId("foe-pips-mini"), foeStats: byId("foe-stats"),
    foeRows: byId("foe-rows"), foeDieLabel: byId("foe-die-label"), foeArt: byId("foe-art"),
    kicker: byId("turn-kicker"), heading: byId("turn-heading"),
    text: byId("turn-text"), scene2: byId("scene-line"), facts: byId("turn-facts"),
    omen: byId("turn-omen"), omenFace: byId("omen-face"), omenKick: byId("omen-kick"), omenName: byId("omen-name"), omenLine: byId("omen-line"),
    waitRun: byId("wait-run"), waitHead: byId("wait-head"), waitSteps: byId("wait-steps"),
    journalRow: byId("journal-row"), journalRowTitle: byId("journal-row-title"), counters: byId("counters"),
    actions: byId("actions"), aux: byId("aux"), examples: byId("turn-examples"), exampleButtons: byId("example-buttons"),
    threshold: byId("threshold-copy"), box: byId("thresholds"), earlier: byId("earlier"), earlierCount: byId("earlier-count"),
    earlierList: byId("earlier-list"), epilogue: byId("epilogue"), cols: document.querySelector("#theater .cols"), run: byId("run"), narr: document.querySelector("#run .narr"),
    echo: byId("roll-echo"), echoText: byId("roll-echo-text"),
    mark: byId("run-mark"), endHeading: byId("end-heading"), endText: byId("end-text"), endClose: byId("end-close"),
    artWon: byId("ep-art-won"), artDead: byId("ep-art-dead"), playAgain: byId("play-again"),
    more: byId("aux-more"), task: byId("task"), tip: byId("first-tip"), tipClose: byId("first-tip-close"),
    theater: byId("theater"), bar: document.querySelector("#theater .run-bar"), epLink: byId("ep-journal-link"),
    body: byId("v-body"), san: byId("v-san"),
    jbox: byId("journal-box"), jlist: byId("journal-list"), empty: byId("journal-empty"), jnew: byId("journal-new")
  };
  const place = minster.places["the-dock"];
  const WHO = "You are Charles Mayhew, an investigative journalist summoned to Minster-on-Sea by a letter from Inspector Jamerson.";
  const skiffmanLine = byId("skiffman-line").textContent;
  // The campaign objective (the engine's opening wording for the aim; see minster_run._objective_line).
  byId("objective").textContent = curly(run.objective.line);
  // What Charles is doing right now, from the dock's own clock: the skiffman leaves on roll `run.gone`.
  const taskNow = n => S.ended ? "" : n.f !== undefined ? `Fight off the ${run.foe.name}.`
    : n.c ? "Investigate the Slipway before the skiffman leaves."
    : "Investigate the deserted Slipway.";
  // The two dice are drawn in flight in the same material they come to rest in: the page's bone d20 (the player's) and
  // obsidian d20 (the Townsman's), the colours of assets/enedi/dice/d20/*.svg. The scenario's own die colours (gold and
  // black, run.dice) belong to the Studio and the phone table, not to this page, whose resting art is bone and obsidian.
  const look = (pattern, fill, rim, ink) => ({
    sides: 20, pattern, fill, rim, rimWidth: 1.6, ink, content: { kind: "number", text: "\u00b7" }
  });
  // The Red Die's own colours, as the scenario's rules set them (the omen's die on the phone table).
  const redDie = run.dice && run.dice.omen;
  if (redDie) for (const [key, name] of [["fill", "--omen-fill"], ["rim", "--omen-rim"], ["ink", "--omen-ink"]]) if (redDie[key]) el.omen.style.setProperty(name, redDie[key]);
  const actionLook = look("bone", "#F5E8D0", "#181511", "#181511");
  const foeLook = look("obsidian", "#181511", "#F5E8D0", "#F5E8D0");
  DMDice.mount(el.action, actionLook);
  DMDice.mount(el.foeDie, foeLook);
  const faceOf = die => die.querySelector("text.face");
  const dieFile = (kind, face) => `${art}d20/${kind}-${face}.svg`;

  let S;
  let reads;
  let history;
  let known;
  let busy = false;
  let jrOpen = new Set(); // journal entries the visitor has opened
  let jrKey = "";         // the entries now drawn, so a redraw that changes nothing leaves what is open alone
  let jrLatest = "";      // the newest entry, which a link to the journal opens
  let jrUnseen = false;   // an entry has been added since the journal was last opened
  let foeOverride = null;
  let foePhase = "";
  // view: "place" (the Slipway as it stands), "recap" (what the last verb did), "ask" (the skiffman),
  // "result" (the roll of a check) and "found" (what the check turned up).
  const fresh = () => ({
    n: 0, round: 1, hp: run.hp, fp: 0, jr: [], log: [], last: null, studied: "", knife: false, san: run.san, ended: "", closed: false, view: "place"
  });
  const reset = () => {
    S = fresh();
    reads = { letter: false, ask: false };
    history = [];
    known = new Set();
    jrOpen = new Set();
    jrKey = "";
    jrLatest = "";
    jrUnseen = false;
    el.jbox.open = false;
    foeOverride = null;
    foePhase = "";
  };
  const node = () => run.n[S.n];
  const opt = id => run.opt[id];
  const names = counts => counts.map((n, i) => n ? `${n} ${run.pool[i]}` : "").filter(Boolean).join(" and ");
  const clip = text => curly(text).replace(/\s+/g, " ").trim();
  const signed = n => n < 0 ? `${MINUS}${-n}` : `+${n}`;

  // The engine's bands, as the face each outcome starts on: "f1p7s10c18".
  const bands = spec => [...spec.matchAll(/([a-z])(\d+)/g)].map(m => ({ code: m[1], from: Number(m[2]) }));
  const classOf = (spec, face) => bands(spec).filter(b => b.from <= face).pop().code;
  const facesOf = (spec, code) => {
    const all = bands(spec);
    const at = all.findIndex(b => b.code === code);
    return [all[at].from, (all[at + 1] ? all[at + 1].from : 21) - 1];
  };
  const choose = (spec, code) => {
    const [low, high] = facesOf(spec, code);
    return low + Math.floor(Math.random() * (high - low + 1));
  };

  // ---- dice in flight (Studio's die_roll_energy: hold, impact, a dying bounce) ----------
  function energy(t) {
    if (t < .22) return 1;
    const u = (t - .22) / .78;
    const fall = u < .12 ? 1 - .78 * (u / .12) ** 1.6 : .22 * ((1 - u) / .88) ** 2;
    const bounce = Math.max(0, (t - .72) / .28);
    return fall + .55 * (1 - bounce) * Math.abs(Math.sin(bounce * Math.PI * 3.4));
  }
  const numbers = ["·", 17, 4, 20, 11, 8, 15, 2, 19, 6, 13, 9, 16, 3, 18, 7, 14, 1, 12, 5];
  let flight = null;
  function land() {
    if (!flight) return;
    cancelAnimationFrame(flight.frame);
    flight.items.forEach(({ node: item }) => {
      item.style.removeProperty("transform");
      item.classList.remove("in-flight");
    });
    const done = flight.done;
    flight = null;
    done();
  }
  // items: [{ node, die: [look, face] | token: true }]
  function throwDice(items, done) {
    if (reducedMotion.matches || !items.length) return done();
    const start = performance.now();
    flight = { items, done };
    items.forEach(({ node: item }) => item.classList.add("in-flight"));
    const tick = now => {
      const elapsed = (now - start) / 1000;
      if (elapsed >= 1.5) return land();
      items.forEach(({ node: item, die, token }, i) => {
        const delay = i * .11;
        if (elapsed < delay) return;
        const e = energy((elapsed - delay) / (1.5 - delay));
        const plant = (1 - e) ** 2;
        const turn = (i % 2 ? 1 : -1) * e * (1 - plant);
        const wobble = Math.sin(elapsed * 26 + i * 1.9);
        const spin = Math.cos(elapsed * 19 + i * 2.4);
        const x = turn * (10 + 8 * wobble);
        const y = -e * (die ? 22 : 14);
        item.style.transform = `translate(${x}px, ${y}px) rotate(${turn * (8.6 + 1.8 * spin)}rad) scale(${1 + e * .3 * (1 - plant)})`;
        if (die) {
          DMDice.draw(item, { ...die[0], plant }, true);
          faceOf(item).textContent = elapsed < 1.1 ? numbers[Math.floor(elapsed * 14 + i) % numbers.length] : die[1];
        } else if (token && e > .14) {
          const image = item.querySelector("img");
          const src = `${art}${marks[(Math.floor(elapsed * 12) + i * 3) % marks.length]}.svg`;
          if (image.getAttribute("src") !== src) image.src = src;
        }
      });
      flight.frame = requestAnimationFrame(tick);
    };
    flight.frame = requestAnimationFrame(tick);
  }

  // ---- drawing the position ---------------------------------------------------------
  const beat = () => {
    if (S.ended) return 6;
    const n = node();
    if (n.f !== undefined) return n.s || S.round >= 6 ? 5 : 4;
    return Math.min(S.round, 4) - 1;
  };
  function drawStrip() {
    const now = beat();
    el.strip.replaceChildren(...BEATS.map((name, i) => {
      const item = document.createElement("li");
      item.textContent = name;
      item.className = i < now ? "done" : i === now ? "now" : "";
      if (i === now) item.setAttribute("aria-current", "step");
      // Beats not yet reached are not read out: their names would tell what is coming.
      if (i > now) item.setAttribute("aria-hidden", "true");
      return item;
    }));
    el.where.textContent = `Beat ${now + 1} of ${BEATS.length}`;
    el.strip.setAttribute("aria-label", `Progress through the opening: ${BEATS[now]}`);
  }
  // A pool die: the dice pack's Dicebound mark, struck through once it is spent.
  function pdie(i, used) {
    const box = document.createElement("span");
    box.className = used ? "pdie used" : "pdie";
    const base = new Image();
    base.src = `${art}${marks[i]}.svg`;
    base.alt = "";
    base.width = 37;
    base.height = 37;
    box.append(base);
    return box;
  }
  // Four d4 a round (the engine's die count and sides, `run.four`): each lands on one face, so
  // the pool is its faces that carry a point, and the rest are blank. Spent points are struck.
  function drawPool(n) {
    // After the last blow the pool stays as Charles left it (there is no new round), so the panel does not change size.
    if (S.ended === "won") return;
    el.pool.replaceChildren();
    // Each symbol is a button: tap, hover or focus it and it says what it is (see the popover below).
    const add = (i, used, label, state) => {
      const fig = document.createElement("figure");
      fig.className = i < run.pool.length ? (used ? "used" : "") : "blank";
      const button = document.createElement("button");
      button.type = "button";
      button.className = "sym";
      button.dataset.sym = label;
      const cap = document.createElement("span");
      cap.className = "cap";
      const hidden = document.createElement("span");
      hidden.className = "sr-only";
      hidden.textContent = state ? ` ${state}` : "";
      cap.append(label, hidden);
      button.append(pdie(i, used), cap);
      fig.append(button);
      el.pool.append(fig);
    };
    run.pool.forEach((name, i) => {
      for (let k = 0; k < n.o[i]; k++) add(i, k >= n.p[i], name, k >= n.p[i] ? "spent" : "ready");
    });
    const blank = run.four.count - n.o.reduce((a, b) => a + b, 0);
    for (let k = 0; k < blank; k++) add(run.pool.length, false, "Blank", "face, nothing to spend");
    el.pool.setAttribute("aria-label", `This round’s ${NUMBER[run.four.count]} d${run.four.sides}: ${names(n.p) || "nothing left"} to spend, ${blank} blank`);
  }

  // ---- what a symbol is: one popover for the pool's dice and blank faces ----------
  // Everything it says is the engine's: the faces on Charles's dice (`run.four`), the proficiency they give
  // (`run.prof`) and what each action costs (`run.opt`, with the price the engine actually took). It lists only what
  // is on offer now, so it never gets ahead of the story. (Face points are the engine's, and still counted in S.fp, but the
  // page does not show them: nothing can be spent in this opening, so they would be a number without a use.)
  const pop = document.createElement("div");
  pop.id = "sym-tip";
  pop.setAttribute("role", "tooltip");
  pop.hidden = true;
  document.body.append(pop);
  let popFor = null;
  let popMode = "";
  const faceWord = n => `${n} ${n === 1 ? "face" : "faces"}`;
  function symbolText(sym) {
    if (sym === "Blank") {
      return ["Blank", "A face with no symbol, so there is nothing to spend from it this round. It is not a failure: it only means fewer options before you advance the round."];
    }
    const at = run.pool.indexOf(sym);
    const here = (node().a || []).filter(o => allowed(o[0]) && (o[5] || opt(o[0]).c || [])[at]);
    const on = here.map(o => curly(o[0] === "end" ? "End round" : opt(o[0]).t));
    return [sym, `Charles’s dice show ${sym} on ${faceWord(run.prof[sym])}, so ${/^[AEIOU]/i.test(sym) ? "an" : "a"} ${sym} check adds +${run.prof[sym]} to the d20. ${on.length ? `Spend one on: ${on.join("; ")}.` : "Nothing on offer needs it right now."}`];
  }
  function showPop(trigger, mode) {
    const [title, body] = symbolText(trigger.dataset.sym);
    pop.replaceChildren(Object.assign(document.createElement("b"), { textContent: title }), body);
    pop.hidden = false;
    const box = trigger.getBoundingClientRect();
    const width = Math.min(pop.offsetWidth, innerWidth - 16);
    const x = Math.max(8, Math.min(box.left + box.width / 2 - width / 2, innerWidth - width - 8));
    const above = box.top - pop.offsetHeight - 8;
    pop.style.left = `${x}px`;
    pop.style.top = `${above >= 8 ? above : Math.min(box.bottom + 8, innerHeight - pop.offsetHeight - 8)}px`;
    if (popFor && popFor !== trigger) popFor.removeAttribute("aria-describedby");
    popFor = trigger;
    popMode = mode;
    trigger.setAttribute("aria-describedby", pop.id);
  }
  function hidePop() {
    if (popFor) popFor.removeAttribute("aria-describedby");
    popFor = null;
    popMode = "";
    pop.hidden = true;
  }
  const symOf = event => event.target.closest && event.target.closest("[data-sym]");
  document.addEventListener("pointerover", event => {
    const trigger = symOf(event);
    if (trigger && event.pointerType === "mouse" && trigger !== popFor) showPop(trigger, "hover");
  });
  document.addEventListener("pointerout", event => {
    const trigger = symOf(event);
    if (trigger && popFor === trigger && popMode === "hover" && !trigger.contains(event.relatedTarget)) hidePop();
  });
  document.addEventListener("focusin", event => {
    const trigger = symOf(event);
    if (trigger && trigger.matches(":focus-visible") && trigger !== popFor) showPop(trigger, "focus");
  });
  document.addEventListener("focusout", event => { if (symOf(event) === popFor && popMode === "focus") hidePop(); });
  document.addEventListener("click", event => {
    const trigger = symOf(event);
    if (!trigger) return hidePop();
    if (popFor === trigger && popMode === "click") hidePop(); else showPop(trigger, "click");
  });
  document.addEventListener("keydown", event => { if (event.key === "Escape" && popFor) hidePop(); });
  addEventListener("scroll", () => { if (popFor && popMode !== "focus") hidePop(); }, { passive: true });
  addEventListener("resize", hidePop);

  // ---- what the fight shuts out: the engine's own combat lock, recorded for every position ----
  // `run.lock` is Engine.phase("pc") for the free Slipway, the stand-off and a staged blow, and
  // `opt.v` is the engine verb behind each row. Nothing on the page decides what is locked.
  const fighting = (n = node()) => n.f !== undefined && !S.ended;
  const phaseOf = (n = node()) => !fighting(n) ? run.lock.free : n.s ? run.lock.brace : run.lock.stand;
  const verbOf = id => (opt(id) || {}).v;
  const blocked = (id, n = node()) => phaseOf(n).blocked.includes(verbOf(id));
  // The knife is shut until he has brought it up: the engine's `phase()["knife"]`, built into `run.knife` as the talk whose reply
  // does it (`needs`) and the rows it opens. Until Charles has had that reply the rows are not offered, and perform() refuses them.
  const knifeShut = id => run.knife.opts.includes(id) && !!run.knife.needs && !reads[run.knife.needs];
  const allowed = id => !blocked(id) && !knifeShut(id) && (node().a || []).some(o => o[0] === id);
  const LOCKED = run.lock.stand.reason;

  // What the middle of the page is showing: the place, the skiffman, a roll and what it
  // found, what the last verb did, or (in the fight) Charles's turn and the Townsman's blow.
  function modeOf(n) {
    if (S.ended) return "recap";
    if (S.last && (S.view === "result" || S.view === "found")) return S.view;
    if (S.view === "ask") return "ask";
    if (fighting(n)) {
      const open = !S.last || isEnd(S.last.oid);
      return open ? (n.s ? "brace" : "turn") : "recap";
    }
    return S.view === "recap" && S.last ? "recap" : "place";
  }

  // ---- the upper slot: the picture, or the Townsman's card ----------------------------
  const PRINTS = {
    slipway: ["print-slipway", "The Slipway"], skiffman: ["print-skiffman", "The skiffman"],
    barrel: ["print-barrel", "The sealed barrel"], seal: ["print-seal", "The crimson seal"],
    empty: ["print-empty", "The Slipway, the fog thinning"], townsman: ["print-townsman", "The Red Townsman"]
  };
  function stageKey(n, m) {
    if (fighting(n)) return "card";
    if (S.ended === "won") return "empty";
    if (S.ended === "dead") return "townsman";
    if (m === "ask") return "skiffman";
    if (m === "result" || m === "found") {
      if (KNIFE_ROUTE[S.last.oid]) return "skiffman";
      return m === "found" && S.studied === "seen" ? "seal" : "barrel";
    }
    return "slipway";
  }
  function drawStage(n, m) {
    const card = stageKey(n, m) === "card";
    // The picture is always there (on a phone the card stands in for it during the fight); the card is the Townsman's sheet.
    const key = card ? "townsman" : stageKey(n, m);
    el.scene.hidden = false;
    el.foeCard.hidden = !card;
    for (const [name, [id]] of Object.entries(PRINTS)) {
      const img = byId(id);
      img.setAttribute("aria-hidden", String(name !== key));
      // A picture that would give away what is coming has no description until it is the one on show.
      if (img.dataset.alt) img.alt = name === key ? img.dataset.alt : "";
    }
    el.caption.textContent = PRINTS[key][1];
    el.stage.dataset.shows = card ? "card" : key;
  }
  const foeOpen = () => el.foeCard.dataset.open === "true";
  function segments(list, left) {
    list.replaceChildren(...Array.from({ length: run.foe.hp }, (_, i) => {
      const part = document.createElement("li");
      part.className = i < left ? "" : "lost";
      return part;
    }));
  }
  function drawFoe(n, m) {
    if (el.foeCard.hidden) return;
    const foe = run.foe;
    const left = n.f ?? 0;
    // Charles's turn: the whole card. The Townsman's blow: the card folds to a strip.
    const phase = n.s ? "react" : "turn";
    if (phase !== foePhase) {
      foePhase = phase;
      foeOverride = null;
    }
    const open = foeOverride ?? phase === "turn";
    el.foeCard.dataset.open = String(open);
    el.foeToggle.setAttribute("aria-expanded", String(open));
    el.foeToggleText.textContent = open ? "Collapse the enemy card" : "Expand the enemy card";
    el.foeName.textContent = foe.name;
    el.foeTier.textContent = foe.tier;
    el.foeMini.textContent = `HP ${left}/${foe.hp} · Armour ${foe.ac}`;
    el.foeArt.alt = `${foe.name}. ${foe.journal}`;
    segments(el.foePips, left);
    segments(el.foePipsMini, left);
    el.foePips.setAttribute("aria-hidden", "true");
    const stats = [`HP ${left}/${foe.hp}`, `Armour ${foe.ac}`, `Hit ${signed(foe.hit)}`,
      ...Object.entries(foe.resist).map(([kind, amount]) => `${kind[0].toUpperCase()}${kind.slice(1)} resist ${amount}`)];
    el.foeStats.replaceChildren(...stats.map(text => {
      const item = document.createElement("span");
      item.textContent = text;
      return item;
    }));
    el.foeDieLabel.textContent = foe.die.toUpperCase();
    // The row the d6 picked lights up as the blow resolves.
    const picked = m === "recap" && S.last && lands(S.last.oid, S.last.code) ? S.last.atk : -1;
    el.foeRows.replaceChildren(...foe.attacks.map((attack, i) => {
      const tr = document.createElement("tr");
      if (i === picked) tr.className = "picked";
      const range = attack.range[0] === attack.range[1] ? `${attack.range[0]}` : `${attack.range[0]}\u2013${attack.range[1]}`;
      for (const [text, tag] of [[range, "th"], [attack.name, "td"], [attack.damage, "td"]]) {
        const cell = document.createElement(tag);
        if (tag === "th") cell.scope = "row";
        if (text === attack.name) {
          const name = document.createElement("i");
          name.textContent = text;
          cell.append(name);
          if (i === picked) cell.append(Object.assign(document.createElement("span"), { className: "sr-only", textContent: " (the one he used)" }));
        } else {
          cell.textContent = text;
        }
        tr.append(cell);
      }
      return tr;
    }));
  }
  el.foeToggle.addEventListener("click", () => {
    foeOverride = !foeOpen();
    drawFoe(node(), modeOf(node()));
  });

  function drawVitals() {
    el.body.textContent = `${Math.max(S.hp, 0)} / ${run.hp}`;
    el.san.textContent = `${S.san} / ${run.san}`;
    el.vitals.classList.toggle("low", S.hp <= 5);
  }

  // ---- the middle: the roll, what happened, what it cost --------------------------------
  function drawRolls(n, m) {
    const last = S.last;
    const mine = !!(last && last.face) && (m === "result" || m === "recap");
    const his = m === "brace";
    el.rolls.hidden = !(mine || his);
    el.rollFig.hidden = !mine;
    el.foeFig.hidden = !his;
    el.actionBox.dataset.flying = "false";
    el.foeBox.dataset.flying = "false";
    if (mine) {
      const meta = opt(last.oid);
      el.actionImg.src = dieFile("bone", last.face);
      el.rollEq.textContent = last.mod ? `${last.face} + ${last.mod} = ${last.face + last.mod}` : `${last.face}`;
      el.rollSub.textContent = `${VS[meta.vs] || "Difficulty"} ${last.dc} \u00b7 ${LABEL[last.code]}`;
    }
    if (his) {
      const [d20, total, armour, , row, face] = n.s;
      const attack = run.foe.attacks[row];
      el.foeImg.src = dieFile("obsidian", d20);
      el.foeEq.textContent = `Enemy roll ${total}  vs  Armour ${armour}`;
      el.foeSub.textContent = `The ${run.foe.die} rolled ${face}: ${attack.name}, ${attack.damage}`;
    }
  }
  // The check a row will make, as the engine makes it, before anything is committed: the d20, what is added
  // to it (the ability's proficiency, from Charles's dice) and the number it is read against. A weapon or a
  // found object is a check against a Difficulty; a bare fist is an attack roll against Armour; a reaction is a
  // check against the blow's own roll. "Armour" is the one word for armour class on this page.
  function checkLine(o) {
    const meta = opt(o[0]);
    if (!o[1]) return typeof HINT[o[0]] === "function" ? HINT[o[0]](fighting(), o) : HINT[o[0]] || "";
    const add = o[2] ? ` ${signed(o[2])}${meta.ab ? " " + meta.ab : ""}` : "";
    return `d20${add} vs ${VS[meta.vs] || "Difficulty"} ${o[3]}`;
  }
  // ---- the lower slot: what Charles can do, and what it costs ---------------------------
  function costNode(counts) {
    const cost = document.createElement("span");
    cost.className = "cost";
    counts.forEach((count, i) => {
      if (!count) return;
      const part = document.createElement("span");
      const image = new Image();
      image.alt = "";
      image.width = 28;
      image.height = 28;
      image.src = `${art}${marks[i]}.svg`;
      part.append(image, `${count} ${run.pool[i]}`);
      cost.append(part);
    });
    return cost.childElementCount ? cost : null;
  }
  function row({ id, text, extra, cost, icon, note }) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = `act${extra ? " " + extra : ""}${icon ? " has-ico" : ""}`;
    if (id) button.dataset.id = id;
    if (icon) {
      const box = document.createElement("span");
      box.className = "ico";
      box.setAttribute("aria-hidden", "true");
      const image = new Image();
      image.alt = "";
      image.src = `${play}${icon}`;
      box.append(image);
      button.append(box);
    }
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = text;
    button.append(name);
    if (note) {
      const meta = document.createElement("span");
      meta.className = "meta";
      meta.textContent = note;
      button.append(meta);
    }
    if (cost) button.append(cost);
    return button;
  }
  const verbLabel = id => id === "end" ? "End round \u2192" : id === "wait" ? "Wait a while \u2192" : curly(opt(id).t);
  function verbRow(o, featured, label) {
    const id = o[0];
    const free = id in FREE_ID;
    // What the engine takes from the pool at this position (o[5], when it differs from the verb's own price).
    const need = o[5] || opt(id).c || [];
    const button = row({
      id, text: label || verbLabel(id), extra: `${featured ? "feature" : ""}${free ? " go" : ""}`.trim(),
      cost: costNode(need), icon: !featured && ROW_ICON[id], note: checkLine(o)
    });
    button.addEventListener("click", () => free ? read(id) : perform(id));
    return button;
  }
  function navRow(text, extra, to) {
    const button = row({ text, extra: `${extra} onward` });
    button.dataset.go = to;
    button.addEventListener("click", () => go(to));
    return button;
  }
  function drawActions(n, m) {
    el.actions.replaceChildren();
    const list = document.createElement("div");
    list.className = "choices";
    if (S.ended) {
      // The last blow has landed. One way on, to the epilogue; nothing else is offered.
      if (S.closed) return;
      const next = row({ text: S.ended === "won" ? "The fog clears" : "The lamp goes out", extra: "feature onward" });
      next.addEventListener("click", closeBook);
      list.append(next);
    } else if (m === "result") {
      list.append(navRow("See what Charles finds", "feature", "found"));
    } else if (m === "ask") {
      // The dialogue's own ways on: examine what he is guarding, or ask for the knife.
      const here = ["study", "knife", "force"].map(id => n.a.find(o => o[0] === id)).filter(o => o && allowed(o[0]));
      here.forEach((o, i) => list.append(verbRow(o, i === 0, ASK_LABEL[o[0]])));
      list.append(navRow("Back to the Slipway", `back go${here.length ? "" : " feature"}`, "place"));
    } else {
      const mine = n.a.filter(o => allowed(o[0]) && !(o[0] in FREE_ID && reads[o[0]]));
      const neutral = id => isEnd(id) || id === "blow";
      // One featured bar: the first thing that spends a point or rolls; else the way on.
      const price = o => o[5] || opt(o[0]).c;
      // (among the things that spend, the ones that move the story on come first: the seal before the skiffman's knife)
      const LEAD = ["study", "recall", "swing", "block", "dodge", "cover", "fist", "slash", "knife"];
      const rank = o => LEAD.includes(o[0]) ? LEAD.indexOf(o[0]) : LEAD.length;
      const lead = mine.filter(o => !neutral(o[0]) && price(o) && price(o).some(Boolean)).sort((a, b) => rank(a) - rank(b))[0]
        || mine.find(o => !neutral(o[0]) && o[1]) || mine.find(o => !(o[0] in FREE_ID) && !neutral(o[0])) || mine.find(o => neutral(o[0]));
      const order = [...mine].sort((a, b) => (a === lead ? -1 : 0) - (b === lead ? -1 : 0)
        || neutral(a[0]) - neutral(b[0]));
      for (const o of order) list.append(verbRow(o, o === lead));
    }
    el.actions.append(list);
    // What the engine shuts out while a foe is on Charles is not offered at all (allowed() still refuses it, whoever asks).
    // The reason is the group's tooltip and its accessible description; it is not printed on the page.
    const shut = !S.ended && fighting(n) && phaseOf(n).blocked.length;
    // Once Charles has tried his one counter this round the others are not offered; the engine's reason for it is the
    // group's tooltip and accessible description, like the combat lock's, and is not printed.
    const spent = !S.ended && n.s && n.x ? run.lock.spent : "";
    const why = [shut ? LOCKED : "", spent].filter(Boolean).join(" ");
    el.actions.title = why;
    if (why) el.actions.setAttribute("aria-description", why);
    else el.actions.removeAttribute("aria-description");
  }
  function explain(o) {
    if (!o || !o[1]) return "Nothing is rolled: the result is set by what Charles spends.";
    const meta = opt(o[0]);
    const all = bands(o[1]);
    const parts = all.map((b, i) => {
      const to = (all[i + 1] ? all[i + 1].from : 21) - 1;
      const range = b.from === to ? `${b.from}` : `${b.from}\u2013${to}`;
      const totals = o[2] ? ` (total ${b.from + o[2]}${b.from === to ? "" : `\u2013${to + o[2]}`})` : "";
      return `${LABEL[b.code]}: d20 ${range}${totals}`;
    });
    const against = `${VS[meta.vs] || "Difficulty"} ${o[3]}`;
    const add = o[2] ? `Charles adds ${signed(o[2])} (${meta.ab || "his dice"}) to the d20 and compares the total with ${against}. ` : `The d20 carries no bonus and is compared with ${against}. `;
    return `${add}${parts.join(". ")}.`;
  }
  function drawAux(n, m) {
    el.aux.hidden = !!S.ended || m === "ask";
    const last = S.last;
    const shown = !!(last && last.option && last.option[1]) && (m === "result" || m === "found" || m === "recap");
    const table = shown ? [last.option] : (n.a || []).filter(o => o[1] && allowed(o[0]));
    const parts = shown ? [explain(last.option)] : table.map(o => `${curly(opt(o[0]).t)}. ${explain(o)}`);
    // Why one number is a Difficulty and another an Armour, from what the engine reads each against.
    const kinds = new Set(table.map(o => opt(o[0]).vs));
    if (kinds.has("armour") && kinds.has("difficulty")) {
      parts.push(`A weapon or a found object is a check against a Difficulty. A bare fist is an attack roll against the ${run.foe.name}’s Armour (${run.foe.ac}).`);
    }
    el.threshold.textContent = parts.join("\n\n");
    const more = shown && last.option[4].length > 1;
    el.examples.hidden = !more;
    el.more.hidden = !more;
    el.box.hidden = false;
    if (more) {
      el.exampleButtons.replaceChildren(...last.option[4].filter(([code]) => code !== "c" || last.code === "c").map(([code]) => {
        const button = document.createElement("button");
        button.type = "button";
        button.dataset.outcome = code;
        button.textContent = LABEL[code];
        button.setAttribute("aria-pressed", String(code === last.code));
        button.addEventListener("click", () => again(code));
        return button;
      }));
    }
  }
  // Where things stand, in the words the page uses for it (the opening line is the design's).
  function describe(n) {
    if (S.ended === "won") return "The Red Townsman is down and the fog is thinning.";
    if (S.ended === "dead") return "Charles has fallen on the Slipway.";
    if (n.s) return "The Red Townsman has the swing. Charles can still answer it.";
    if (n.f !== undefined) return "The Red Townsman stands on the Slipway.";
    if (n.c) return S.studied && S.studied !== "tried" ? "The skiffman waits at the tiller." : "The skiffman waits at the tiller. A lantern burns on a wax-sealed barrel.";
    // He went over the side with the knife taken from him: the skiff is still tied to the pilings.
    if (n.v) return "The skiffman has gone over the side. The empty skiff knocks against the pilings.";
    return "The skiffman has gone.";
  }
  function drawNow(n, m) {
    // After a reaction the blow is still staged: say where it stands.
    const staged = !S.ended && n.s && m === "recap";
    el.now.hidden = !staged;
    if (staged) el.now.textContent = `His d20 is ${n.s[0]} against Charles’s armour ${n.s[2]}. ${n.s[3] ? "The blow will land." : "The blow will miss."}`;
  }
  function lineOf(items, text) {
    const item = document.createElement("li");
    item.textContent = text;
    items.push(item);
  }
  function drawResult(n, m) {
    const last = S.last;
    const rec = last && last.rec;
    const fight = fighting(n);
    el.facts.replaceChildren();
    el.omen.hidden = true;
    el.scene2.hidden = true;
    el.waitRun.hidden = true;
    el.journalRow.hidden = true;
    el.heading.hidden = false;
    el.text.hidden = false;
    el.text.className = "";
    // The label over the action rows is always there (so nothing below it moves): what Charles does, or how he answers a blow.
    el.counters.hidden = false;
    el.counters.firstElementChild.textContent = S.ended ? "Onward" : fight && n.s ? "Reactions" : "Actions";
    el.counters.dataset.kind = fight && n.s ? "reactions" : "actions";
    el.objectiveRow.hidden = !(m === "place" || m === "found" || (m === "recap" && !fight && !S.ended));
    el.task.textContent = taskNow(n);
    el.kicker.textContent = fight ? `Round ${S.round} \u00b7 ${n.s ? "Reaction" : "Your turn"}` : `Round ${S.round}`;
    const journal = ids => {
      const titles = ids.map(id => curly(entries[id].title));
      el.journalRow.hidden = !titles.length;
      el.journalRowTitle.textContent = titles.join(" \u00b7 ");
    };
    const clock = () => {
      const lines = ((rec && rec.cl) || []).map(clip);
      el.scene2.textContent = lines.join(" ");
      el.scene2.hidden = !lines.length;
    };
    // The wait, told round by round in the place's own lines, the last of them the one that ends it.
    const waited = () => {
      const steps = (rec && rec.w) || [];
      el.waitHead.textContent = curly(rec.x);
      el.waitSteps.replaceChildren(...steps.map(([round, lines]) => {
        const item = document.createElement("li");
        const tag = document.createElement("b");
        tag.textContent = `Round ${round}`;
        item.append(tag, ` \u00b7 ${lines.map(clip).join(" ")}`);
        return item;
      }));
      el.waitRun.hidden = !steps.length;
    };
    if (m === "place") {
      el.heading.textContent = place.name;
      // The first scene carries who Charles is, so a visitor who goes straight to the demo has all of it in one place.
      const opening = S.round === 1 && !S.last && !reads.letter && !reads.ask && n.c;
      el.text.textContent = (opening ? `${WHO} ` : "") + describe(n);
    } else if (m === "ask") {
      el.heading.textContent = "The Skiffman";
      el.text.textContent = skiffmanLine;
      el.text.className = "quote";
      journal(["skiffman-first"]);
    } else if (m === "result") {
      el.heading.textContent = curly(opt(last.oid).t);
      el.text.hidden = true;
    } else if (m === "turn") {
      el.heading.hidden = true;
      el.text.hidden = true;
      if (last && last.oid === "wait") waited();
      else if (last && last.oid === "end") clock();
    } else if (m === "brace") {
      el.heading.textContent = n.s[3] ? "The blow will land." : "The blow will miss.";
      el.text.hidden = true;
      if (last && last.oid === "end") clock();
    } else {
      const meta = opt(last.oid);
      if (m === "found") {
        // A journal entry the check opened names the discovery; a talk with the skiffman is named for what it won.
        const first = KNIFE_ROUTE[last.oid] ? "" : (rec.j || [])[0];
        el.heading.textContent = first ? curly(entries[first].title) : (FOUND[last.oid] || {})[last.code] || LABEL[last.code];
      } else if (last.oid === "end") {
        el.heading.textContent = BEATS[beat()];
      } else if (lands(last.oid, last.code)) {
        el.heading.textContent = rec.h ? "The blow lands" : "The blow misses";
      } else {
        el.heading.textContent = curly(meta.t);
      }
      el.text.textContent = rec.x ? curly(rec.x) : describe(n);
      clock();
      // A round that only moves the clock is told once: the place's own lines say what changed, so the generic
      // description of the scene is not printed under them as well.
      if (!rec.x && last.oid === "end" && !el.scene2.hidden) el.text.hidden = true;
      const facts = [];
      const paid = last.option[5] || opt(last.oid).c;
      if (paid && paid.some(Boolean)) lineOf(facts, `Spent ${names(paid)}.`);
      if (rec.s) lineOf(facts, `Sanity ${rec.s < 0 ? MINUS : "+"}${Math.abs(rec.s)}: ${S.san} of ${run.san} left.`);
      if (rec.h) lineOf(facts, `Body ${MINUS}${-rec.h}: ${Math.max(S.hp, 0)} of ${run.hp} left.`);
      if (rec.f) lineOf(facts, `Red Townsman ${MINUS}${-rec.f}: ${last.foeLeft} of ${run.foe.hp} left.`);
      el.facts.replaceChildren(...facts);
      // Every loss of Body or Sanity rolls the engine's omen table, the Red Die. The row is the engine's: its face,
      // its name and tier, and its authored line. It sits under the loss that drew it, inside the same announcement.
      if (rec.om) {
        el.omenFace.textContent = String(rec.om.d);
        el.omenKick.textContent = `Red Die ${rec.om.d}${rec.om.t ? ` \u00b7 ${rec.om.t}` : ""}`;
        el.omenName.textContent = curly(rec.om.n);
        el.omenLine.textContent = curly(rec.om.l);
        el.omen.hidden = false;
      }
      journal(last.fresh || []);
    }
  }
  function drawEarlier() {
    const past = S.log.filter((_, i) => !S.last || i !== S.last.logAt);
    el.earlier.hidden = !past.length;
    el.earlierCount.textContent = `Earlier beats (${past.length})`;
    el.earlierList.replaceChildren(...past.map(entry => {
      const item = document.createElement("li");
      const title = document.createElement("b");
      title.textContent = entry.title;
      item.append(title, ` ${entry.text}`);
      return item;
    }));
  }
  function entriesNow() {
    const have = new Set(S.jr);
    if (reads.letter) have.add("jamerson-letter");
    if (reads.ask) {
      have.add("skiffman-first");
      if (!node().c) have.add("skiffman-gone");
    }
    return ORDER.filter(id => have.has(id));
  }
  function drawJournal() {
    const ids = entriesNow();
    const added = ids.filter(id => !known.has(id));
    known = new Set(ids);
    if (added.length) jrLatest = added[added.length - 1];
    // A new entry never opens the journal or moves the page: the control says "Updated" and nothing else changes.
    if (added.length && !el.jbox.open) jrUnseen = true;
    byId("journal").dataset.state = ids.length ? "open" : "blank";
    byId("journal-state").textContent = ids.length ? `${ids.length} ${ids.length === 1 ? "entry" : "entries"}` : "No entries yet";
    el.jnew.hidden = !jrUnseen || !ids.length;
    el.empty.hidden = !!ids.length;
    el.jlist.hidden = !ids.length;
    // Redraw the list only when the entries themselves changed, so a row the visitor has opened stays open.
    const key = ids.join("|");
    if (key === jrKey) return;
    jrKey = key;
    el.jlist.replaceChildren(...ids.map(id => {
      const row = document.createElement("li");
      const part = document.createElement("details");
      part.className = "jr-entry";
      part.dataset.id = id;
      part.open = jrOpen.has(id);
      if (added.includes(id)) part.dataset.fresh = "true";
      const head = document.createElement("summary");
      head.textContent = curly(entries[id].title);
      const text = document.createElement("p");
      text.textContent = curly(entries[id].text);
      part.append(head, text);
      part.addEventListener("toggle", () => {
        if (part.open) jrOpen.add(id); else jrOpen.delete(id);
      });
      row.append(part);
      return row;
    }));
  }
  // Opening the journal is reading what is new in it.
  el.jbox.addEventListener("toggle", () => {
    if (el.jbox.open) {
      jrUnseen = false;
      el.jnew.hidden = true;
      el.jlist.querySelectorAll("[data-fresh]").forEach(part => part.removeAttribute("data-fresh"));
    }
  });
  // The Studio panels beside this section follow Charles.
  function drawSide() {
    byId("inventory").textContent = `Carrying: ${["Jamerson’s Letter", S.knife ? "Fisher’s Knife" : ""].filter(Boolean).join(", ")}`;
    byId("player-clue").textContent = S.studied === "seen" ? "A crimson sigil is pressed into the wax."
      : S.studied === "partial" ? "A strange impression marks the wax." : "The lid is sealed with wax.";
    byId("player-letter").hidden = !reads.letter;
    byId("player-skiffman").hidden = !reads.ask;
  }
  // The first round's note on the dice. Dismissed once, it stays dismissed for the session (and returns after
  // "Play again" only if it was never dismissed). It says what the engine does: roll_round makes a fresh pool from
  // the four dice (the old one is replaced, not kept) and moves the place's clock.
  // Dismissal is kept in memory only: a reload brings the note back, and nothing is written to the visitor's browser.
  let tipGone = false;
  function drawTip() { el.tip.hidden = tipGone || S.round !== 1 || !!S.ended; }
  el.tipClose.addEventListener("click", () => {
    tipGone = true;
    drawTip();
    const first = el.actions.querySelector(".act");
    if (first) first.focus({ preventScroll: true });
  });
  // The engine section's four stages (Spoken, Resolved, Performed, Recorded) show the visitor's own last turn, built from
  // the same record the demo plays: the words, the engine's roll and what it was read against, the narration, and what
  // changed. Before any turn they show the example the page ships with. The label is the only live region (and only
  // while the section is on screen), so a turn is never read out twice or from far away.
  const engine = byId("engine-turn");
  const stageText = engine ? [...engine.querySelectorAll(".stage-text")] : [];
  const stageDefault = stageText.map(node => node.innerHTML);
  const turnLabel = byId("turn-label");
  let engineSeen = false;
  let engineShown = null;
  function setLabel(live, move) {
    if (!turnLabel) return;
    byId("turn-label-text").textContent = live ? "Your last turn." : "An example turn.";
    byId("turn-label-note").hidden = live;
    byId("turn-label-link").hidden = !live;
    turnLabel.toggleAttribute("data-live", live);
    if (move) turnLabel.setAttribute("aria-live", "polite"); else turnLabel.setAttribute("aria-live", "off");
  }
  function drawEngine() {
    if (!engine) return;
    const last = S.last;
    if (!last) {
      if (engineShown === null) return;
      engineShown = null;
      stageText.forEach((node, i) => { node.innerHTML = stageDefault[i]; });
      setLabel(false, engineSeen);
      return;
    }
    if (engineShown === last) return;
    engineShown = last;
    const meta = opt(last.oid);
    const verb = curly(meta.t);
    const [spoken, resolved, performed, recorded] = stageText;
    spoken.textContent = `\u201cI ${verb.charAt(0).toLowerCase()}${verb.slice(1)}.\u201d`;
    resolved.replaceChildren();
    const bold = text => Object.assign(document.createElement("b"), { textContent: text });
    if (last.face) {
      const total = last.face + (last.mod || 0);
      resolved.append(`${last.mod ? `${last.face} + ${last.mod} = ${total}` : `${last.face}`}, against ${VS[meta.vs] || "Difficulty"} ${last.dc}. `, bold(`${LABEL[last.code]}.`));
    } else if (last.staged) {
      const [, total, armour, hit] = last.staged;
      resolved.append(`Enemy roll ${total}, against Armour ${armour}. `, bold(hit ? "Hit." : "Miss."));
    } else if (isEnd(last.oid)) {
      resolved.append(`No d20. ${NUMBER[run.four.count].replace(/^./, c => c.toUpperCase())} new dice. `, bold("Unspent dice are lost."));
    } else {
      resolved.append("No roll. ", bold("Resolved by what was spent."));
    }
    const said = last.rec.x ? curly(last.rec.x) : curly(clip((last.rec.cl || [])[0] || ""));
    performed.textContent = said || "The scene moves on.";
    const changes = [];
    const paid = last.option[5] || meta.c;
    if (paid && paid.some(Boolean)) changes.push(`${names(paid)} spent.`);
    const rec = last.rec;
    if (rec.s) changes.push(`Sanity ${rec.s < 0 ? MINUS : "+"}${Math.abs(rec.s)}.`);
    if (rec.h) changes.push(`Body ${MINUS}${-rec.h}.`);
    if (rec.f) changes.push(`Red Townsman ${MINUS}${-rec.f}.`);
    if (rec.om) changes.push(`Omen: ${curly(rec.om.n)}${rec.om.t ? ` (${rec.om.t})` : ""}.`);
    for (const id of last.fresh || []) changes.push(`Journal: ${curly(entries[id].title)}.`);
    if (isEnd(last.oid)) changes.push(`Round ${S.round}.`);
    recorded.textContent = changes.join(" ") || "Nothing else changes in the record.";
    setLabel(true, engineSeen);
  }
  if (engine) {
    new IntersectionObserver(([entry]) => {
      engineSeen = entry.isIntersecting;
      if (turnLabel) turnLabel.setAttribute("aria-live", engineSeen ? "polite" : "off");
    }, { threshold: .15 }).observe(byId("engine"));
  }
  // The epilogue: a page of its own once the last blow has been read and put away.
  function drawEnd() {
    const closed = !!S.ended && S.closed;
    const theater = byId("theater");
    el.actions.hidden = false;
    el.cols.hidden = closed;
    el.epilogue.hidden = !closed;
    el.mark.hidden = !closed;
    el.where.hidden = closed;
    el.strip.hidden = closed;
    if (closed) theater.dataset.end = S.ended; else delete theater.dataset.end;
    byId("journal-back").hidden = !closed;
    if (!closed) return;
    const dead = S.ended === "dead";
    el.artWon.hidden = dead;
    el.artDead.hidden = !dead;
    el.epilogue.dataset.ending = S.ended;
    el.playAgain.textContent = dead ? "Try again \u21bb" : "Play again \u21bb";
    byId("ep-state").textContent = dead ? "The campaign is lost" : "Epilogue";
    el.endHeading.textContent = dead ? "Charles dies on the Slipway." : "The Red Townsman is down.";
    const lines = ((S.last && S.last.rec.cl) || []).map(clip);
    el.endText.textContent = dead
      ? curly(run.death.line).split(/(?<=\.)\s+/)[0]
      : lines.find(line => /fog thins/i.test(line)) || lines[0] || "";
    el.endClose.textContent = dead ? (run.death.status === "lost" ? "The campaign ends here." : "") : "Charles is still standing.";
    const count = entriesNow().length;
    byId("ep-body").textContent = `${Math.max(S.hp, 0)}/${run.hp}`;
    byId("ep-san").textContent = `${S.san}/${run.san}`;
    byId("ep-rounds").textContent = String(S.round);
    byId("ep-journal").textContent = String(count);
    byId("ep-count").textContent = ` \u00b7 ${count} ${count === 1 ? "entry" : "entries"}`;
  }
  function render() {
    const n = node();
    const m = modeOf(n);
    el.stage.dataset.mode = m;
    el.run.dataset.mode = m;
    el.narr.classList.remove("rolling");
    el.run.dataset.phase = fighting(n) ? "fight" : "free";
    drawStrip();
    drawVitals();
    drawStage(n, m);
    drawFoe(n, m);
    drawResult(n, m);
    drawNow(n, m);
    drawRolls(n, m);
    drawPool(n);
    drawActions(n, m);
    drawAux(n, m);
    drawEarlier();
    drawJournal();
    drawSide();
    drawTip();
    drawEnd();
    drawEngine();
    if (popFor && !popFor.isConnected) hidePop();
  }

  // ---- doing things -----------------------------------------------------------------
  function go(view) {
    if (busy || S.ended || !["place", "found"].includes(view)) return false;
    S.view = view;
    render();
    const first = el.actions.querySelector(".act");
    if (first) first.focus({ preventScroll: true });
    return true;
  }
  // Put the last result away and turn to the epilogue.
  function closeBook() {
    if (busy || !S.ended || S.closed) return false;
    S.closed = true;
    render();
    frameDemo();
    el.endHeading.focus({ preventScroll: true });
    return true;
  }
  function read(id) {
    if (busy || S.ended || reads[id] || !allowed(id)) return false;
    reads[id] = true;
    const letter = id === "letter";
    S.log.push({ title: `Round ${S.round} · ${opt(id).t}`, text: letter ? "Charles reads Jamerson’s letter again." : "Charles questions the skiffman." });
    if (letter) {
      const note = entries["jamerson-letter"];
      byId("evidence-heading").textContent = "Jamerson’s letter";
      byId("evidence-copy").textContent = curly(minster.letter.replace(/(\S)\n(?=\S)/g, "$1 "));
      byId("evidence-note").textContent = `In Charles’s journal · ${curly(note.title)}`;
      evidence.returnValue = "";
      evidence.showModal();
      evidence.scrollTop = 0;
      render();
    } else {
      // The skiffman talks in the page: his picture, his words, and the ways on from them.
      S.view = "ask";
      render();
      const first = el.actions.querySelector(".act");
      if (first) first.focus({ preventScroll: true });
    }
    return true;
  }
  evidence.addEventListener("close", () => {
    const first = el.actions.querySelector("button");
    if (first && !S.ended) first.focus({ preventScroll: true });
  });

  function finish(oid, option, code, face) {
    const outs = option[4];
    const [recId, to] = outs.find(out => out[0] === code).slice(1);
    const rec = run.rec[recId];
    const staged = node().s;
    history.push(JSON.stringify(S));
    S.hp += rec.h || 0;
    S.fp += rec.p || 0;
    S.san += rec.s || 0;
    const newJ = (rec.j || []).filter(id => !entriesNow().includes(id));
    for (const id of rec.j || []) if (!S.jr.includes(id)) S.jr.push(id);
    if (oid === "study") S.studied = code === "s" || code === "c" ? "seen" : code === "p" ? "partial" : S.studied || "tried";
    if (KNIFE_ROUTE[oid] && (code === "s" || code === "c")) S.knife = true;
    S.n = to;
    // The wait is the engine's roll_round run once for each round that passes; the page's round is the engine's.
    const passed = oid === "wait" ? (rec.w || []).length : isEnd(oid) ? 1 : 0;
    const from = S.round;
    S.round += passed;
    const next = node();
    S.last = {
      oid, code, face, mod: option[2], dc: option[3], rec, option, foeLeft: next.f ?? 0, fresh: newJ,
      atk: lands(oid, code) && staged ? staged[4] : null, staged: oid === "blow" && staged ? staged : null
    };
    S.view = INVESTIGATION[oid] ? "result" : "recap";
    const title = oid === "end" ? `Round ${S.round}`
      : oid === "wait" ? `Rounds ${from + 1}\u2013${S.round}`
      : `Round ${S.round} · ${curly(opt(oid).t)}`;
    const said = clip(rec.x || (rec.cl || [])[0] || "") + (rec.om ? ` Omen: ${curly(rec.om.n)}.` : "");
    S.log.push({
      title,
      text: `${face ? `${LABEL[code]} (d20 ${face}). ` : ""}${said}`.trim()
    });
    S.last.logAt = S.log.length - 1;
    if (S.hp <= 0) S.ended = "dead";
    else if (next.e === "won") S.ended = "won";
  }

  // ---- where the page is: one policy, one place ------------------------------------------
  // Nothing else on this page scrolls it. A button press, a heading or a result never recentres anything: the
  // investigator and the action column hold their place (they are sticky beside the story on a wide screen), and
  // the dice are thrown in the story's column. The page moves in two cases only, and always before anything is
  // thrown, never when a die lands:
  //   1. a throw that is not wholly in view (the die, the room it needs to leave its box, and the figure it lands
  //      in) is brought into view once, under whatever is stuck to the top of the screen;
  //   2. the epilogue and a new run begin at the top of the demo.
  const narrow = matchMedia("(max-width: 900px)");
  const siteNav = document.querySelector(".nav");
  const RISE = 22; // px a die climbs in its throw (see throwDice)
  function instant(move) {
    const root = document.documentElement;
    const was = root.style.scrollBehavior;
    root.style.scrollBehavior = "auto";
    move();
    root.style.scrollBehavior = was;
  }
  // The bottom edge of what is stuck to the top of the screen: the site's header and the run's own bar, as they are
  // drawn (their heights are read, not assumed).
  function topEdge() {
    let edge = siteNav ? siteNav.getBoundingClientRect().bottom : 0;
    if (el.bar && el.bar.getClientRects().length && getComputedStyle(el.bar).position === "sticky") {
      edge = Math.max(edge, (parseFloat(getComputedStyle(el.bar).top) || 0) + el.bar.getBoundingClientRect().height);
    }
    return Math.max(0, edge);
  }
  function frameRoll(die, group) {
    const d = die.getBoundingClientRect();
    if (!d.height) return;
    const g = group.getBoundingClientRect();
    const top = topEdge() + 8;
    const bottom = (window.visualViewport ? visualViewport.height : innerHeight) - 8;
    const reach = d.height * .36; // scale and spin carry a die past its box
    const from = d.top - RISE - reach;
    const to = Math.max(g.bottom, d.bottom + reach);
    if (from >= top && to <= bottom) return;
    const room = bottom - top;
    // Show the whole result panel (its title and the die) if it fits under the bars; if not, the die first.
    const panel = (narrow.matches ? el.kicker : el.theater).getBoundingClientRect().top;
    const at = to - panel <= room ? panel : from;
    instant(() => scrollBy(0, at - top));
  }
  function frameDemo() {
    instant(() => el.theater.scrollIntoView({ block: "start" }));
  }
  // The demo keeps the tallest height it has been (wide screens). The investigator and the actions are pinned beside the
  // story, and a pinned column can only be pinned inside its block: if a beat were shorter than the one before, the block
  // would shrink under the column and push it up the page. With a floor set by the tallest beat so far, a beat never
  // shortens the block, so nothing the visitor is pressing ever moves. It resets on a new run and on a resize.
  // The pinned column holds its tallest height too: if it shrank while it sat at the bottom of its block, it would
  // slide down the page by the difference.
  const colL = document.querySelector("#theater .col-l");
  const HEADROOM = 480;
  let floor = 0;
  let colFloor = 0;
  function dropFloor() { floor = colFloor = 0; el.cols.style.minHeight = ""; colL.style.minHeight = ""; }
  new ResizeObserver(() => {
    if (narrow.matches || el.cols.hidden) { if (floor || colFloor) dropFloor(); return; }
    // The first floor carries the headroom the fight will need (the Townsman's card, the die, the harm, the omen and the
    // picked row of his table: the tallest beat, a failed counter that lands the blow, is up to ~460px over the first
    // beat; measured by check_demo_drift.py), so the block is the same height from the first beat to the last and never
    // has to grow while Charles plays.
    const h = Math.ceil(el.cols.getBoundingClientRect().height) + (floor ? 0 : HEADROOM);
    if (h > floor) { floor = h; el.cols.style.minHeight = `${floor}px`; }
    const c = Math.ceil(colL.getBoundingClientRect().height) + (colFloor ? 0 : 40);
    if (c > colFloor) { colFloor = c; colL.style.minHeight = `${colFloor}px`; }
  }).observe(el.cols);
  new ResizeObserver(() => {
    if (narrow.matches || el.cols.hidden || !colFloor) return;
    const c = Math.ceil(colL.getBoundingClientRect().height);
    if (c > colFloor) { colFloor = c; colL.style.minHeight = `${colFloor}px`; }
  }).observe(colL);
  let sized = innerWidth;
  addEventListener("resize", () => { if (innerWidth !== sized) { sized = innerWidth; dropFloor(); } });
  // On a wide screen the page is never moved for a throw. If the story is out of view when it lands, say so quietly.
  let echoTimer = 0;
  function echoOff() { clearTimeout(echoTimer); el.echo.hidden = true; }
  function echoRoll() {
    echoOff();
    if (narrow.matches || S.closed) return;
    const r = el.narr.getBoundingClientRect();
    const vh = window.visualViewport ? visualViewport.height : innerHeight;
    if (r.bottom > topEdge() + 24 && r.top < vh - 24) return;
    const said = [];
    if (!el.heading.hidden && el.heading.textContent) said.push(el.heading.textContent);
    if (!el.rolls.hidden && !el.rollFig.hidden && el.rollEq.textContent) said.push(`${el.rollEq.textContent} \u00b7 ${el.rollSub.textContent}`);
    else if (!el.rolls.hidden && !el.foeFig.hidden && el.foeEq.textContent) said.push(el.foeEq.textContent);
    if (!said.length) return;
    el.echoText.textContent = said.join(": ");
    el.echo.hidden = false;
    echoTimer = setTimeout(echoOff, 9000);
  }
  el.echo.addEventListener("click", () => {
    echoOff();
    instant(() => scrollBy(0, el.narr.getBoundingClientRect().top - topEdge() - 16)); // the visitor asked: this is navigation
  });

  function perform(oid, forced) {
    // The state machine decides, not the buttons: a verb of the other phase is refused here.
    if (busy || S.ended || !allowed(oid)) return false;
    const n = node();
    const option = n.a.find(o => o[0] === oid);
    let code = option[4][0][0];
    let face = 0;
    if (option[1]) {
      face = forced ? choose(option[1], forced) : 1 + Math.floor(Math.random() * 20);
      code = classOf(option[1], face);
    }
    busy = true;
    el.actions.querySelectorAll("button").forEach(b => b.setAttribute("aria-disabled", "true"));
    el.examples.querySelectorAll("button").forEach(b => b.setAttribute("aria-disabled", "true"));
    const items = [];
    // The layout of the throw is the layout of the landing, from the first frame: whatever sits above or beside the
    // die is set before it leaves the hand (the figure it will land in, the title over it, the Townsman's card folded
    // for his blow), and the page is framed once, here, so the whole die is in view. Nothing moves when it lands.
    let flying = null;
    if (option[1]) {
      items.push({ node: el.action, die: [actionLook, face] });
      flying = [el.actionBox, el.rollFig];
    } else if (isEnd(oid)) {
      // The wait throws the pool once: the rounds in between are told in the story, not thrown.
      el.pool.querySelectorAll("figure").forEach(fig => items.push({ node: fig, token: true }));
      const next = run.n[option[4][0][2]];
      flying = [el.pool, el.pool];
      if (next.s) {
        drawFoe(next, "brace");
        el.foeFig.hidden = false;
        DMDice.draw(el.foeDie, foeLook, true);
        items.push({ node: el.foeDie, die: [foeLook, next.s[0]] });
        flying = [el.foeBox, el.foeFig];
      }
    }
    // The story is the roll's from the moment the die leaves the hand: no text left over from the last beat.
    if (option[1]) {
      el.narr.classList.add("rolling");
      el.heading.hidden = false;
      el.heading.textContent = curly(opt(oid).t);
      el.rolls.hidden = false;
      el.rollFig.hidden = false;
      el.foeFig.hidden = true;
      el.actionBox.dataset.flying = "true";
      el.rollEq.textContent = "";
      el.rollSub.textContent = "Rolling\u2026";
    } else if (items.some(item => item.node === el.foeDie)) {
      el.narr.classList.add("rolling");
      el.heading.hidden = false;
      el.heading.textContent = "The blow comes\u2026";
      el.rolls.hidden = false;
      el.rollFig.hidden = true;
      el.foeBox.dataset.flying = "true";
      el.foeEq.textContent = "";
      el.foeSub.textContent = "Rolling\u2026";
    }
    if (flying && narrow.matches) frameRoll(...flying); // a wide screen never moves the page for a throw
    throwDice(items, () => {
      busy = false;
      finish(oid, option, code, face);
      render();
      afterTurn();
      echoRoll();
    });
    return true;
  }
  function afterTurn() {
    const target = el.actions.querySelector(".act");
    if (target) target.focus({ preventScroll: true });
  }
  function again(code) {
    if (busy || !S.last || !S.last.option) return;
    const { oid } = S.last;
    if (S.last.code === code) return;
    S = JSON.parse(history.pop());
    perform(oid, code);
  }
  function fold(open) {
    el.char.toggleAttribute("data-folded", !open);
    el.fold.setAttribute("aria-expanded", String(open));
    el.fold.setAttribute("aria-label", open ? "Collapse Charles’s card" : "Expand Charles’s card");
  }
  el.fold.addEventListener("click", () => fold(el.fold.getAttribute("aria-expanded") !== "true"));
  function restart() {
    land();
    echoOff();
    dropFloor();
    busy = false;
    fold(true);
    reset();
    el.empty.hidden = false;
    render();
    openingRoll();
    el.theater.focus({ preventScroll: true });
    frameDemo();
  }
  byId("play-again").addEventListener("click", restart);

  function openingRoll() {
    const tokens = [...el.pool.querySelectorAll("figure")].map(fig => ({ node: fig, token: true }));
    busy = true;
    throwDice(tokens, () => { busy = false; render(); });
  }

  // ---- navigation the visitor asks for (links and the address bar): the only things that move the page ---------
  // "Play the demo" (and #play in the address) puts the whole theatre on screen: the bar, the story, the stage and
  // the first action. The page is under the site header, so the theatre's top goes just beneath it. Under reduced
  // motion the jump is instant. Focus lands on the theatre itself (it is named, and the next Tab is the first action).
  function showTheatre() {
    const edge = () => (siteNav ? siteNav.getBoundingClientRect().bottom : 0);
    const by = el.theater.getBoundingClientRect().top - edge();
    const smooth = !reducedMotion.matches && Math.abs(by) > 1;
    if (Math.abs(by) > 1) scrollBy({ top: by, behavior: smooth ? "smooth" : "auto" });
    el.theater.focus({ preventScroll: true });
    // Pictures further up may finish loading while a smooth scroll runs and the target moves. When it ends, look once more
    // and correct with a jump, unless the visitor has taken the wheel themselves.
    let mine = true;
    const stop = () => { mine = false; };
    const own = ["wheel", "touchstart", "keydown", "pointerdown"];
    own.forEach(type => addEventListener(type, stop, { once: true, passive: true }));
    const check = () => {
      own.forEach(type => removeEventListener(type, stop));
      const off = el.theater.getBoundingClientRect().top - edge();
      if (mine && Math.abs(off) > 2) instant(() => scrollBy(0, off));
    };
    setTimeout(check, smooth ? 900 : 350);
  }
  // The journal: with entries it opens at the newest one and scrolls to it; with none there is nothing to read, so
  // the visitor lands at the start of the theatre instead.
  function showJournal() {
    if (!entriesNow().length) { showTheatre(); return; }
    drawJournal();
    el.jbox.open = true;
    const newest = el.jlist.querySelector(`[data-id="${jrLatest}"]`) || el.jlist.lastElementChild;
    const part = newest && (newest.matches("details") ? newest : newest.querySelector("details"));
    if (part) { part.open = true; jrOpen.add(part.dataset.id); }
    const target = byId("journal");
    const edge = siteNav ? siteNav.getBoundingClientRect().bottom : 0;
    scrollBy({ top: target.getBoundingClientRect().top - edge - 12, behavior: reducedMotion.matches ? "auto" : "smooth" });
    target.focus({ preventScroll: true });
  }
  function showEpilogue() {
    const edge = siteNav ? siteNav.getBoundingClientRect().bottom : 0;
    scrollBy({ top: el.epilogue.getBoundingClientRect().top - edge, behavior: reducedMotion.matches ? "auto" : "smooth" });
    el.endHeading.focus({ preventScroll: true });
  }
  byId("journal-back-btn").addEventListener("click", showEpilogue);
  document.addEventListener("click", event => {
    const link = event.target.closest && event.target.closest("a[href]");
    if (!link || event.defaultPrevented || event.button || event.metaKey || event.ctrlKey || event.shiftKey) return;
    const href = link.getAttribute("href");
    if (href === "#journal") { event.preventDefault(); window.history.replaceState(null, "", "#journal"); showJournal(); }
    else if (href === "#play") { event.preventDefault(); window.history.replaceState(null, "", "#play"); showTheatre(); }
  });
  // Opening the page at #play or #journal (or moving there with the address bar) does the same.
  function fromAddress(initial) {
    if (location.hash === "#play") showTheatre();
    else if (location.hash === "#journal") showJournal();
    else return;
    if (initial) {
      // Late images and fonts may move the page after the first jump; settle once more, then leave it alone.
      setTimeout(() => { if (Math.abs(el.theater.getBoundingClientRect().top - (siteNav ? siteNav.getBoundingClientRect().bottom : 0)) > 2 && location.hash === "#play") showTheatre(); }, 700);
    }
  }
  addEventListener("hashchange", () => fromAddress(false));
  if (document.readyState === "complete") fromAddress(true); else addEventListener("load", () => fromAddress(true), { once: true });
  reset();
  render();
  // A handle for tests and for anyone curious: the same state machine the buttons use.
  window.DMRun = {
    perform: (oid, forced) => perform(oid, forced) === true,
    read: id => read(id) === true,
    go: view => go(view) === true,
    close: () => closeBook() === true,
    allowed,
    phase: () => phaseOf().phase,
    lock: () => JSON.parse(JSON.stringify(phaseOf())),
    mode: () => modeOf(node()),
    state: () => JSON.parse(JSON.stringify({ round: S.round, hp: S.hp, ended: S.ended, closed: S.closed, node: S.n, reads, studied: S.studied, view: S.view }))
  };
  let opened = false;
  new IntersectionObserver(([entry], observer) => {
    if (entry.intersectionRatio < .8 || opened) return;
    opened = true;
    observer.disconnect();
    if (!S.last && !busy) openingRoll();
  }, { threshold: .8 }).observe(el.pool);
  reducedMotion.addEventListener("change", () => { if (reducedMotion.matches) land(); });
})();
