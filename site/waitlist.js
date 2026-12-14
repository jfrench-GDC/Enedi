// Enedi waitlist: a two-stage <dialog> opened from any [data-waitlist] link.
//
//   Stage "signup"   Step 1 alone is a complete waitlist signup (email, role, consent). It is POSTed
//                    the moment it is submitted, so securing a place never depends on the research.
//   Stage "research" Steps 2 to 4 are an optional questionnaire. Nothing in them is required.
//                    It is POSTed once, on "Finish" or "Skip the rest" (never silently on close).
//
// Everything editable lives in three places, in this order:
//   1. CONFIGURATION       (the endpoint, the sales figure, the disclaimer, privacy text)
//   2. PRICING EXPERIMENT  (the plans and the variant table)
//   3. QUESTIONS           (STEPS: one array of steps, each with a list of questions)
// The renderer below them is generic and should not need to change when questions do.
(() => {
  "use strict";

  /* ------------------------------------------------------------------ *
   * 1. CONFIGURATION
   * ------------------------------------------------------------------ */

  // WHERE ANSWERS GO.  >>> THIS IS UNSET. There is no backend yet. <<<
  // Set it to a URL that accepts a cross-origin (CORS) JSON POST, for example
  //   const WAITLIST_ENDPOINT = "https://<your-collector>/waitlist";
  // The page POSTs JSON documents (schema 2, see buildPayload) with
  // `Content-Type: application/json` and treats any 2xx response as success.
  // It POSTS TWICE per person at most, and the endpoint must accept BOTH:
  //   1. { stage: "signup",   respondent_id, ... }  right after step 1 (the signup).
  //   2. { stage: "research", respondent_id, ... }  after "Finish" / "Skip the rest", only if
  //      at least one research question was answered. It repeats roles and email, so a lone
  //      research document is still usable.
  // `respondent_id` is a random id made in the browser and kept in sessionStorage (so it
  // lasts for one tab session). The server merges the two documents on it; a retry reuses the
  // same id, so the server should treat (respondent_id, stage) as an upsert.
  //
  // While it is empty nothing is sent anywhere. The respondent sees an honest
  // "not connected in this preview" screen at each POST point and can copy or download their
  // answers instead, so nothing is lost during development.
  const WAITLIST_ENDPOINT = "";

  const SCHEMA_VERSION = 2;
  const SEND_TIMEOUT_MS = 15000;
  const STORAGE_KEY = "enedi.waitlist.experiment.v1";  // sessionStorage: the pricing variant + card order
  const RESPONDENT_KEY = "enedi.waitlist.respondent.v1"; // sessionStorage: the random respondent id
  const PROGRESS_KEY = "enedi.waitlist.progress.v2";   // sessionStorage: answers and position, for reopening
  const CONSENT_ID = "email-access-v2";                // the wording of the step 1 consent checkbox
  const MONTHLY_SALES_PENCE = 25000;                   // "Imagine you sell £250 ..."
  const PRICE_NOTE = "Illustrative pricing for market research. Nothing is on sale and nothing here is a commitment.";
  const PROPOSITION_TAGLINE = "Play for free. Create with Studio.";
  const PROPOSITION = "Enedi Play will be free for everyone, including local AI-powered adventures. " +
    "Enedi Studio gives creators the tools to design, publish and sell their own tabletop RPGs.";

  // Privacy. There is no privacy page and no removal form yet, so the dialog says so plainly.
  // When they exist, set PRIVACY_URL (a page or anchor) and REMOVAL_CONTACT (an address or URL)
  // and the "not yet" sentence disappears.
  const PRIVACY_URL = "";
  const REMOVAL_CONTACT = "";
  const PRIVACY_TEXT = "We use your answers to shape Enedi and email you about access. " +
    "You can ask us to remove your details at any time.";
  const PRIVACY_PENDING = "There isn't a privacy page or a removal form yet. Both will be in place before launch.";

  /* ------------------------------------------------------------------ *
   * Small helpers
   * ------------------------------------------------------------------ */

  const gbp = new Intl.NumberFormat("en-GB", { style: "currency", currency: "GBP" });
  const pounds = pence => gbp.format(pence / 100);               // 17751 -> "£177.51"
  const money = n => "£" + (Number.isInteger(n) ? n.toLocaleString("en-GB") : n.toFixed(2)); // 5 -> "£5", 9.99 -> "£9.99"

  // Price bands from a list of edges: [5, 10] -> Under £5, £5 to £9.99, £10 or more.
  // `lead` options (e.g. "I wouldn't buy this") come first. `gap` is the width of the smallest unit.
  function bands(edges, lead = [], gap = 0.01) {
    const out = [...lead];
    edges.forEach((edge, i) => {
      out.push(i === 0
        ? { v: `lt_${edge}`, label: `Under ${money(edge)}` }
        : { v: `${edges[i - 1]}_${edge}`, label: `${money(edges[i - 1])} to ${money(+(edge - gap).toFixed(2))}` });
    });
    const top = edges[edges.length - 1];
    out.push({ v: `gte_${top}`, label: `${money(top)} or more` });
    return out;
  }

  const NOT_SURE = { v: "not_sure", label: "Not sure" };
  const PREFER_NOT = { v: "prefer_not_to_say", label: "Prefer not to say" };
  // Every money question ends with these two, so nobody has to disclose or guess.
  const priced = (edges, lead = [], gap = 0.01) => [...bands(edges, lead, gap), NOT_SURE, PREFER_NOT];

  const YES_MAYBE_NO = [
    { v: "yes", label: "Yes" },
    { v: "maybe", label: "Maybe" },
    { v: "no", label: "No" },
  ];
  const WOULDNT_BUY = [{ v: "wouldnt_buy", label: "I wouldn't buy this" }];
  const NONE_SUB = [{ v: "none", label: "None. I wouldn't subscribe" }];

  /* ------------------------------------------------------------------ *
   * 2. PRICING EXPERIMENT
   *
   * Every respondent who reaches the plan question sees one VARIANT: three
   * plan cards whose price and commission come from a price level and a
   * commission level. The two levels vary independently around the baseline.
   * The variant and the card order are chosen once, at random, and kept in
   * sessionStorage so a reload or Back does not reshuffle them.
   * ------------------------------------------------------------------ */

  const PLANS = [
    { id: "studio", name: "Studio" },
    { id: "studio_pro", name: "Studio Pro" },
    { id: "publisher", name: "Publisher" },
  ];
  // Monthly plan price in pence.
  const PRICE_LEVELS = {
    low: { studio: 799, studio_pro: 1999, publisher: 3999 },
    base: { studio: 999, studio_pro: 2499, publisher: 4999 },
    high: { studio: 1299, studio_pro: 2999, publisher: 5999 },
  };
  // Commission taken on sales, in whole per cent.
  const COMMISSION_LEVELS = {
    low: { studio: 20, studio_pro: 12, publisher: 5 },
    base: { studio: 25, studio_pro: 15, publisher: 8 },
    high: { studio: 30, studio_pro: 20, publisher: 12 },
  };
  const VARIANTS = [
    { id: "v1-baseline", price_level: "base", commission_level: "base" },
    { id: "v2-price-low", price_level: "low", commission_level: "base" },
    { id: "v3-price-high", price_level: "high", commission_level: "base" },
    { id: "v4-commission-low", price_level: "base", commission_level: "low" },
    { id: "v5-commission-high", price_level: "base", commission_level: "high" },
    { id: "v6-price-high-commission-low", price_level: "high", commission_level: "low" },
  ];

  // The figures one variant shows. Earnings are computed from the displayed price and
  // commission, in whole pence so nothing drifts: sales - commission - plan price.
  function figuresFor(variant) {
    return PLANS.map(plan => {
      const price = PRICE_LEVELS[variant.price_level][plan.id];
      const commission = COMMISSION_LEVELS[variant.commission_level][plan.id];
      const commissionPence = MONTHLY_SALES_PENCE * commission / 100;
      return {
        id: plan.id, name: plan.name, price, commission, commissionPence,
        earnings: MONTHLY_SALES_PENCE - commissionPence - price,
      };
    });
  }

  const randomInt = max => {
    if (window.crypto && crypto.getRandomValues) {
      const limit = Math.floor(0x100000000 / max) * max; // avoid modulo bias
      const buf = new Uint32Array(1);
      do { crypto.getRandomValues(buf); } while (buf[0] >= limit);
      return buf[0] % max;
    }
    return Math.floor(Math.random() * max);
  };

  let memoryExperiment = null; // used if sessionStorage is unavailable
  function experiment() {
    let saved = memoryExperiment;
    try { saved = JSON.parse(sessionStorage.getItem(STORAGE_KEY)) || saved; } catch (error) { /* storage blocked */ }
    const variant = saved && VARIANTS.find(v => v.id === saved.variant);
    const order = saved && Array.isArray(saved.order) ? saved.order : [];
    const sound = variant && order.length === PLANS.length && PLANS.every(p => order.includes(p.id));
    if (sound) return { variant, order };
    const fresh = VARIANTS[randomInt(VARIANTS.length)];
    const shuffled = PLANS.map(p => p.id);
    for (let i = shuffled.length - 1; i > 0; i--) {
      const j = randomInt(i + 1);
      [shuffled[i], shuffled[j]] = [shuffled[j], shuffled[i]];
    }
    memoryExperiment = { variant: fresh.id, order: shuffled };
    try { sessionStorage.setItem(STORAGE_KEY, JSON.stringify(memoryExperiment)); } catch (error) { /* keep in memory */ }
    return { variant: fresh, order: shuffled };
  }

  // A random id for this respondent, made in the browser. It is the merge key for the two POSTs.
  let memoryRespondent = null;
  function respondentId() {
    let id = memoryRespondent;
    try { id = sessionStorage.getItem(RESPONDENT_KEY) || id; } catch (error) { /* storage blocked */ }
    if (id) return id;
    if (window.crypto && crypto.randomUUID) id = crypto.randomUUID();
    else {
      const bytes = new Uint8Array(16);
      if (window.crypto && crypto.getRandomValues) crypto.getRandomValues(bytes);
      else bytes.forEach((_, i) => { bytes[i] = Math.floor(Math.random() * 256); });
      id = [...bytes].map(b => b.toString(16).padStart(2, "0")).join("");
    }
    memoryRespondent = id;
    try { sessionStorage.setItem(RESPONDENT_KEY, id); } catch (error) { /* keep in memory */ }
    return id;
  }

  /* ------------------------------------------------------------------ *
   * 3. QUESTIONS
   *
   * step:      { id, stage, kicker, title, tagline?, lead?, note?, prices?, honeypot?, questions[] }
   *   stage    "signup" (step 1 only) or "research" (the optional steps).
   *   prices   true when the step shows prices; it then carries PRICE_NOTE.
   * question:  { id, type, label, hint?, options?, when?, required?, slot? }
   *   type     radio | checkbox | select | text | email | check | plans | info | note | heading
   *   options  [{ v, label, when? }]  `v` is the stable value that is stored.
   *   slot     where the answer lands in the payload: roles | email | research | consent
   *            (default: payload.answers[id]).
   *   required only the three questions in step 1 are required. Everything else may be left blank.
   * ------------------------------------------------------------------ */

  const ROLES = [
    { v: "player", label: "Player" },
    { v: "gm", label: "Game Master" },
    { v: "designer", label: "Designer or publisher" },
  ];
  const hasRole = (a, role) => (a.roles || []).includes(role);
  const isPlayer = a => hasRole(a, "player");
  const isGm = a => hasRole(a, "gm");
  const isDesigner = a => hasRole(a, "designer");
  const sellsContent = a => isDesigner(a) || (isGm(a) && ["yes", "maybe"].includes(a.gm_sell));

  const STEPS = [
    // Step 1: the signup. Short on purpose. Submitting it is a complete signup.
    {
      id: "join", stage: "signup", kicker: "Step 1 · Your place on the list", title: "Join the waitlist",
      lead: "Tell us where to send access and which of these you are. That saves your place.",
      honeypot: true,
      questions: [
        { id: "email", slot: "email", type: "email", required: true, label: "Email address" },
        { id: "roles", slot: "roles", type: "checkbox", required: true, label: "Which of these describe you?", hint: "Choose all that apply.", options: ROLES },
        {
          id: "consent_email", slot: "consent", type: "check", required: true,
          label: "Email me about access to Enedi.",
          hint: "We use your email only to tell you about access to Enedi and, if you choose to help with the research, to follow up on it.",
          requiredMessage: "Tick the box so we know we may email you.",
        },
        { id: "privacy", type: "privacy" },
      ],
    },

    // Step 2: what people want from Enedi. Nothing here is about money.
    {
      id: "shape", stage: "research", kicker: "Step 2 of 4 · Optional", title: "Help shape Enedi",
      tagline: PROPOSITION_TAGLINE, lead: PROPOSITION,
      note: "Every question is optional. “Skip the rest” sends what you have answered so far and finishes. Closing this window sends nothing more.",
      questions: [
        {
          id: "use_for", type: "checkbox", label: "What would you most want to use Enedi for?", hint: "Choose any.",
          options: [
            { v: "play_friends", label: "Playing with friends" },
            { v: "run_games", label: "Running games as a Game Master" },
            { v: "ai_gm", label: "Playing with an AI Game Master" },
            { v: "design", label: "Designing my own games or adventures" },
            { v: "publish", label: "Publishing what I make" },
            { v: "exploring", label: "Just exploring" },
          ],
        },
        { id: "h_player", type: "heading", label: "For players", when: isPlayer },
        {
          id: "player_purchase_frequency", type: "radio", when: isPlayer, label: "How often do you buy tabletop RPG content?",
          options: [
            { v: "never", label: "Never" },
            { v: "few_per_year", label: "A few times a year" },
            { v: "monthly", label: "Monthly" },
            { v: "weekly_plus", label: "Weekly or more" },
          ],
        },
        { id: "player_buy_community", type: "radio", when: isPlayer, label: "Would you buy content made by the community?", options: YES_MAYBE_NO },
        { id: "player_create_adventures", type: "radio", when: isPlayer, label: "Would you consider creating your own adventures?", options: YES_MAYBE_NO },
        { id: "h_gm", type: "heading", label: "For Game Masters", when: isGm },
        { id: "gm_sell", type: "radio", when: isGm, label: "Would you sell adventures you've created?", options: YES_MAYBE_NO },
        { id: "h_designer", type: "heading", label: "For designers and publishers", when: isDesigner },
        {
          id: "designer_create", type: "checkbox", when: isDesigner, label: "What would you make with Studio?", hint: "Choose any.",
          options: [
            { v: "rpg", label: "A complete RPG" },
            { v: "adventures", label: "Adventures" },
            { v: "campaigns", label: "Campaigns" },
            { v: "packs", label: "Art, music or sound packs" },
            { v: "not_sure", label: "Not sure yet" },
          ],
        },
      ],
    },

    // Step 3: pricing research. Every money question can be answered "Not sure" or "Prefer not to say".
    {
      id: "pricing", stage: "research", kicker: "Step 3 of 4 · Optional", title: "Pricing research", prices: true,
      note: "Leave blank anything you'd rather not answer. “Not sure” and “Prefer not to say” are always fine.",
      questions: [
        {
          id: "market_categories", type: "checkbox", label: "What would you most want to find in a marketplace?", hint: "Choose any.",
          options: [
            { v: "rpgs", label: "Complete RPGs" },
            { v: "adventures", label: "Adventures" },
            { v: "campaigns", label: "Campaigns" },
            { v: "artwork", label: "Artwork packs" },
            { v: "music", label: "Music packs" },
            { v: "sound_effects", label: "Sound effects packs" },
            { v: "scenarios", label: "Scenario packs" },
          ],
        },

        { id: "h_player_price", type: "heading", label: "For players", when: isPlayer },
        { id: "player_price_rpg", type: "select", when: isPlayer, label: "What would you pay for a complete playable RPG?", options: priced([5, 10, 20, 35], WOULDNT_BUY) },
        { id: "player_price_adventure", type: "select", when: isPlayer, label: "What would you pay for an adventure?", options: priced([2, 5, 10, 20], WOULDNT_BUY) },
        { id: "player_price_campaign", type: "select", when: isPlayer, label: "What would you pay for a full campaign?", options: priced([10, 20, 35, 60], WOULDNT_BUY) },

        { id: "h_gm_price", type: "heading", label: "For Game Masters", when: isGm },
        { id: "gm_subscribe", type: "radio", when: isGm, label: "Would you subscribe to create your own campaigns?", options: [...YES_MAYBE_NO, NOT_SURE] },
        { id: "gm_subscription_price", type: "select", when: isGm, label: "What monthly subscription would you consider reasonable?", options: priced([5, 10, 15, 25], NONE_SUB) },
        {
          id: "gm_subscription_mode", type: "radio", when: isGm, label: "Would you subscribe continuously, or only while you prepare adventures?",
          options: [
            { v: "continuous", label: "Continuously" },
            { v: "while_preparing", label: "Only while preparing adventures" },
            NOT_SURE,
          ],
        },
        { id: "gm_pack_intro", type: "info", when: isGm, label: "What would you pay for one pack of each kind?" },
        { id: "gm_price_artwork", type: "select", when: isGm, label: "Artwork pack", options: priced([2, 5, 10, 20], WOULDNT_BUY) },
        { id: "gm_price_music", type: "select", when: isGm, label: "Music pack", options: priced([2, 5, 10, 20], WOULDNT_BUY) },
        { id: "gm_price_sound_effects", type: "select", when: isGm, label: "Sound effects pack", options: priced([1, 3, 5, 10], WOULDNT_BUY) },
        { id: "gm_price_scenario", type: "select", when: isGm, label: "Scenario pack", options: priced([5, 10, 20, 40], WOULDNT_BUY) },

        { id: "h_designer_price", type: "heading", label: "For designers and publishers", when: isDesigner },
        { id: "designer_authoring_price", type: "select", when: isDesigner, label: "What would you pay monthly for unrestricted authoring?", options: priced([5, 10, 25, 50, 100], [{ v: "none", label: "None" }]) },
        { id: "designer_expected_price_rpg", type: "select", when: isDesigner, label: "What price would you expect to charge for a complete RPG?", options: priced([5, 10, 20, 35, 60]) },
        { id: "designer_expected_price_adventure", type: "select", when: isDesigner, label: "What price would you expect to charge for an adventure?", options: priced([2, 5, 10, 20]) },
        { id: "designer_higher_sub_lower_commission", type: "radio", when: isDesigner, label: "Would you pay a higher subscription for a lower commission?", options: [...YES_MAYBE_NO, NOT_SURE] },

        // Anyone who may sell content.
        { id: "h_selling", type: "heading", label: "If you sell content on Enedi", when: sellsContent },
        {
          id: "commission_structure", type: "radio", when: sellsContent, label: "Which commission structure would you prefer?",
          options: [
            { v: "subscription_only", label: "A monthly plan, and I keep my sales" },
            { v: "commission_only", label: "Commission on sales, no monthly plan" },
            { v: "both", label: "A lower plan price plus a lower commission" },
            NOT_SURE,
            PREFER_NOT,
          ],
        },
        {
          id: "commission_accepted", type: "radio", layout: "grid", when: sellsContent,
          label: "What commission would you accept without a subscription?",
          options: [10, 15, 20, 25, 30].map(n => ({ v: String(n), label: `${n}%` })).concat([{ v: "none_acceptable", label: "None is acceptable" }, NOT_SURE, PREFER_NOT]),
        },
        {
          id: "pricing_plan", type: "plans", when: sellsContent,
          label: `Imagine you sell ${money(MONTHLY_SALES_PENCE / 100)} of content through Enedi each month. Which plan would you choose?`,
          hint: "Different people see different prices and commissions, so your answer helps us compare them.",
          extras: [
            { v: "none", label: "None of these" },
            { v: "wouldnt_sell", label: "I wouldn't sell content" },
            NOT_SURE,
            PREFER_NOT,
          ],
        },
      ],
    },

    // Step 4: background. The revenue question lives here, never first, and can be declined.
    {
      id: "background", stage: "research", kicker: "Step 4 of 4 · Optional", title: "A little about you",
      note: "This helps us weight the answers. Leave out anything you'd rather not share.",
      questions: [
        { id: "h_designer_bg", type: "heading", label: "For designers and publishers", when: isDesigner },
        {
          id: "designer_publishing_activity", type: "checkbox", when: isDesigner, label: "What do you publish today?", hint: "Choose any.",
          options: [
            { v: "nothing_yet", label: "Nothing yet" },
            { v: "free_pdf", label: "Free PDFs" },
            { v: "paid_pdf", label: "Paid PDFs" },
            { v: "print", label: "Printed books" },
            { v: "vtt", label: "Virtual tabletop modules" },
            PREFER_NOT,
          ],
        },
        {
          id: "designer_monthly_revenue", type: "select", when: isDesigner, label: "What is your current monthly revenue from tabletop products?",
          options: priced([100, 500, 2000, 10000], [{ v: "none_yet", label: "None yet" }], 1).filter(o => o.v !== "not_sure"),
        },
        {
          id: "designer_products_per_year", type: "radio", when: isDesigner, label: "How many products do you publish each year?", layout: "grid",
          options: [
            { v: "0", label: "None" },
            { v: "1_2", label: "1 to 2" },
            { v: "3_5", label: "3 to 5" },
            { v: "6_plus", label: "6 or more" },
            PREFER_NOT,
          ],
        },
        {
          id: "designer_exclusivity", type: "radio", when: isDesigner, label: "Would you publish exclusively through Enedi, or alongside existing marketplaces?",
          options: [
            { v: "exclusive", label: "Exclusively through Enedi" },
            { v: "alongside", label: "Alongside existing marketplaces" },
            NOT_SURE,
          ],
        },
        { id: "h_everyone", type: "heading", label: "For everyone", when: isDesigner },
        {
          id: "existing_tools", type: "checkbox", label: "Which tools do you use for tabletop games today?", hint: "Choose any.",
          options: [
            { v: "virtual_tabletop", label: "A virtual tabletop (Roll20, Foundry and so on)" },
            { v: "marketplace", label: "A content marketplace (DriveThruRPG, itch.io and so on)" },
            { v: "documents", label: "Documents, wikis or notes apps" },
            { v: "layout", label: "Layout software" },
            { v: "paper", label: "Paper and pencil" },
            { v: "none", label: "None" },
          ],
        },
        { id: "anything_else", type: "text", label: "Anything else you'd like to tell us?", maxLength: 1000 },
        { id: "contact_research", slot: "research", type: "check", label: "You may contact me about this research." },
      ],
    },
  ];

  const LAST = STEPS.length - 1;

  /* ------------------------------------------------------------------ *
   * State
   * ------------------------------------------------------------------ */

  // phase: "signup" (step 1) | "invite" (signed up, offered the research) | "research" (steps 2 to 4) | "done"
  // signup / research results: "" (not yet) | "sent" | "preview" (no endpoint) | "skipped" (research only)
  const state = {
    answers: { roles: [] },
    current: "join",
    phase: "signup",
    signup: "",
    research: "",
    via: "signup",      // how the research ended: "finish" | "skip_rest"
    seen: [],           // ids of the steps that were shown, for the payload
    bot: false,         // the honeypot was filled: look successful, send nothing
    sending: false,
    lastError: null,
  };

  function persist() {
    try {
      sessionStorage.setItem(PROGRESS_KEY, JSON.stringify({
        answers: state.answers, current: state.current, phase: state.phase, signup: state.signup,
        research: state.research, via: state.via, seen: state.seen, bot: state.bot,
      }));
    } catch (error) { /* storage blocked: answers live in memory only */ }
  }
  (function restore() {
    try {
      const saved = JSON.parse(sessionStorage.getItem(PROGRESS_KEY));
      if (!saved || typeof saved !== "object" || !saved.answers) return;
      state.answers = { roles: [], ...saved.answers };
      if (!Array.isArray(state.answers.roles)) state.answers.roles = [];
      if (["signup", "invite", "research", "done"].includes(saved.phase)) state.phase = saved.phase;
      if (STEPS.some(s => s.id === saved.current)) state.current = saved.current;
      state.signup = saved.signup || "";
      state.research = saved.research || "";
      state.via = saved.via || "signup";
      state.seen = Array.isArray(saved.seen) ? saved.seen.filter(id => STEPS.some(s => s.id === id)) : [];
      state.bot = !!saved.bot;
      if (state.phase === "research" && state.current === "join") state.current = "shape";
      if (state.phase === "signup") state.current = "join";
    } catch (error) { /* nothing to restore */ }
  })();

  const dialog = document.getElementById("waitlist");
  if (!dialog || typeof dialog.showModal !== "function") return; // links fall through to #begin
  const form = document.getElementById("wl-form");
  const body = document.getElementById("wl-body");
  const progress = document.getElementById("wl-progress");
  const bar = document.getElementById("wl-bar-fill");
  const statusLine = document.getElementById("wl-status");
  const foot = form.querySelector(".wl-foot");
  const backButton = document.getElementById("wl-back");
  const nextButton = document.getElementById("wl-next");
  const skipRow = document.getElementById("wl-skips");
  const skipStep = document.getElementById("wl-skip");
  const skipRest = document.getElementById("wl-rest");
  let rendered = null; // { step, questions: Map(id -> element) }

  const shown = q => !q.when || q.when(state.answers);
  const stepIndex = () => Math.max(0, STEPS.findIndex(s => s.id === state.current));

  // Keep the role answers in the order the roles are listed.
  function normalise() {
    state.answers.roles = ROLES.map(r => r.v).filter(r => (state.answers.roles || []).includes(r));
  }

  /* ------------------------------------------------------------------ *
   * DOM helpers
   * ------------------------------------------------------------------ */

  const PROPS = new Set(["checked", "hidden", "disabled", "selected", "readOnly"]);
  function h(tag, props, ...kids) {
    const el = document.createElement(tag);
    for (const [key, value] of Object.entries(props || {})) {
      if (value == null || value === false) continue;
      if (key === "class") el.className = value;
      else if (key === "text") el.textContent = value;
      else if (PROPS.has(key)) el[key] = value;
      else el.setAttribute(key, value === true ? "" : value);
    }
    for (const kid of kids.flat()) if (kid != null) el.append(kid);
    return el;
  }

  const priceNote = () => h("p", { class: "wl-price-note" }, PRICE_NOTE);

  function privacyNote() {
    const kids = [PRIVACY_TEXT];
    if (!REMOVAL_CONTACT) kids.push(" ", PRIVACY_PENDING);
    else kids.push(" Write to ", h("a", { href: /^[^@\s]+@[^@\s]+$/.test(REMOVAL_CONTACT) ? `mailto:${REMOVAL_CONTACT}` : REMOVAL_CONTACT }, REMOVAL_CONTACT), ".");
    if (PRIVACY_URL) kids.push(" ", h("a", { href: PRIVACY_URL }, "Privacy"));
    return h("p", { class: "wl-privacy" }, kids);
  }

  function optionLabel(q, opt, type, checked) {
    const input = h("input", { type, name: q.id, value: opt.v, "data-q": q.id, checked });
    const label = h("label", { class: "wl-opt", "data-opt": opt.v }, input, h("span", { class: "wl-opt-text" }, opt.label));
    if (opt.when) label.hidden = !opt.when(state.answers);
    return label;
  }

  function renderQuestion(q) {
    const a = state.answers;
    const hintId = `wl-${q.id}-hint`;
    const errId = `wl-${q.id}-err`;
    const hint = q.hint ? h("p", { class: "wl-hint", id: hintId }, q.hint) : null;
    const err = h("p", { class: "wl-err", id: errId, hidden: true });
    const describedBy = [q.hint ? hintId : "", errId].filter(Boolean).join(" ");
    const wrap = (el) => { el.classList.add("wl-q"); el.dataset.qWrap = q.id; el.hidden = !shown(q); return el; };

    if (q.type === "info") return wrap(h("p", { class: "wl-info" }, q.label));
    if (q.type === "heading") return wrap(h("h4", { class: "wl-group" }, q.label));
    if (q.type === "privacy") return wrap(privacyNote());
    if (q.type === "radio" || q.type === "checkbox") {
      const multi = q.type === "checkbox";
      const chosen = multi ? (a[q.id] || []) : [a[q.id]];
      return wrap(h("fieldset", { "aria-describedby": describedBy },
        h("legend", {}, q.label), hint,
        h("div", { class: "wl-opts" + (q.layout === "grid" ? " is-grid" : "") },
          q.options.map(opt => optionLabel(q, opt, multi ? "checkbox" : "radio", chosen.includes(opt.v)))),
        err));
    }
    if (q.type === "select") {
      const select = h("select", { id: `wl-${q.id}`, "data-q": q.id, name: q.id, "aria-describedby": describedBy },
        h("option", { value: "", selected: !a[q.id] }, q.required ? "Choose one" : "Choose one (optional)"),
        q.options.map(opt => h("option", { value: opt.v, selected: a[q.id] === opt.v }, opt.label)));
      return wrap(h("div", {}, h("label", { class: "wl-label", for: select.id }, q.label), hint, select, err));
    }
    if (q.type === "email") {
      const input = h("input", {
        type: "email", id: `wl-${q.id}`, name: q.id, "data-q": q.id, autocomplete: "email", inputmode: "email",
        maxlength: 254, spellcheck: "false", "aria-describedby": describedBy, "aria-required": q.required ? "true" : null, value: a[q.id] || "",
      });
      return wrap(h("div", {}, h("label", { class: "wl-label", for: input.id }, q.label), hint, input, err));
    }
    if (q.type === "text") {
      const area = h("textarea", {
        id: `wl-${q.id}`, name: q.id, "data-q": q.id, rows: 3, maxlength: q.maxLength || 1000, "aria-describedby": describedBy,
      });
      area.value = a[q.id] || "";
      return wrap(h("div", {}, h("label", { class: "wl-label", for: area.id }, q.label), hint, area, err));
    }
    if (q.type === "check") {
      const input = h("input", {
        type: "checkbox", name: q.id, id: `wl-${q.id}`, "data-q": q.id, checked: !!a[q.id],
        "aria-describedby": describedBy, "aria-required": q.required ? "true" : null,
      });
      return wrap(h("div", {}, h("label", { class: "wl-opt" }, input, h("span", { class: "wl-opt-text" }, q.label)), hint, err));
    }
    if (q.type === "plans") {
      const exp = experiment();
      const byId = Object.fromEntries(figuresFor(exp.variant).map(f => [f.id, f]));
      const cards = exp.order.map(id => {
        const f = byId[id];
        const input = h("input", { type: "radio", name: q.id, value: f.id, "data-q": q.id, checked: a[q.id] === f.id });
        return h("label", { class: "wl-plan", "data-plan": f.id }, input,
          h("span", { class: "wl-plan-body" },
            h("span", { class: "wl-plan-name" }, f.name),
            h("span", { class: "wl-plan-row" }, h("span", {}, "Monthly price"), h("b", {}, pounds(f.price))),
            h("span", { class: "wl-plan-row" }, h("span", {}, "Commission"), h("b", {}, `${f.commission}%`)),
            h("span", { class: "wl-plan-row wl-plan-earn" }, h("span", {}, "Your monthly earnings"), h("b", { "data-earnings": f.id }, pounds(f.earnings))),
            h("small", {}, `${pounds(MONTHLY_SALES_PENCE)} sold, less ${pounds(f.commissionPence)} commission, less ${pounds(f.price)} for the plan.`)));
      });
      const extras = q.extras.map(opt => optionLabel(q, opt, "radio", a[q.id] === opt.v));
      return wrap(h("fieldset", { class: "wl-plans-q", "aria-describedby": describedBy },
        h("legend", {}, q.label), hint,
        h("div", { class: "wl-plans" }, cards),
        h("div", { class: "wl-opts wl-extras" }, extras), err));
    }
    throw new Error(`Unknown question type: ${q.type}`);
  }

  /* ------------------------------------------------------------------ *
   * Chrome: progress, buttons
   * ------------------------------------------------------------------ */

  function updateChrome() {
    const sending = state.sending;
    const i = stepIndex();
    const last = i === LAST;
    if (state.phase === "done") {
      progress.textContent = state.signup === "preview" ? "Finished, not sent" : "Finished";
      bar.style.width = "100%";
    } else if (state.phase === "invite") {
      progress.textContent = state.signup === "preview" ? "Step 1 of 4 · not sent" : "Step 1 of 4 · done, you're on the list";
      bar.style.width = `${Math.round(100 / STEPS.length)}%`;
    } else if (state.phase === "signup") {
      progress.textContent = "Step 1 of 4 · Join the waitlist";
      bar.style.width = `${Math.round(100 / STEPS.length)}%`;
    } else {
      progress.textContent = `Step ${i + 1} of ${STEPS.length} · optional`;
      bar.style.width = `${Math.round(((i + 1) / STEPS.length) * 100)}%`;
    }
    const inSteps = state.phase === "signup" || state.phase === "research";
    foot.hidden = !inSteps;
    backButton.hidden = state.phase !== "research";
    skipRow.hidden = state.phase !== "research";
    skipStep.hidden = last;
    skipRest.textContent = last ? "Skip and finish" : "Skip the rest";
    let label = "Next →";
    if (state.phase === "signup") label = "Join the waitlist";
    else if (last) label = "Finish";
    if (state.lastError && (state.phase === "signup" || last)) label = "Try again";
    nextButton.textContent = sending ? "Sending…" : label;
    for (const button of [nextButton, backButton, skipStep, skipRest]) button.disabled = sending;
    nextButton.setAttribute("aria-busy", String(sending));
  }

  function say(message, isError) {
    statusLine.textContent = message || "";
    statusLine.classList.toggle("is-error", !!isError);
  }

  /* ------------------------------------------------------------------ *
   * Rendering a step
   * ------------------------------------------------------------------ */

  function renderStep(moveFocus = true) {
    const step = STEPS[stepIndex()];
    if (!state.seen.includes(step.id)) { state.seen.push(step.id); persist(); }
    const heading = h("h3", { class: "wl-title", id: "wl-step-title", tabindex: "-1" }, step.title);
    const questions = new Map();
    const kids = [h("p", { class: "wl-kicker" }, step.kicker), heading];
    if (step.tagline) kids.push(h("p", { class: "wl-tagline" }, step.tagline));
    if (step.lead) kids.push(h("p", { class: "wl-lead" }, step.lead));
    if (step.note) kids.push(h("p", { class: "wl-note" }, step.note));
    if (step.prices) kids.push(priceNote());
    for (const q of step.questions) {
      const el = renderQuestion(q);
      questions.set(q.id, el);
      kids.push(el);
    }
    if (step.honeypot) {
      // Honeypot: real people never see or reach it; bots tend to fill every field.
      kids.push(h("div", { class: "wl-hp", "aria-hidden": "true" },
        h("label", {}, "Leave this field empty", h("input", { type: "text", name: "company_website", tabindex: "-1", autocomplete: "off" }))));
    }
    body.replaceChildren(...kids);
    body.setAttribute("aria-labelledby", "wl-step-title");
    rendered = { step, questions };
    updateChrome();
    body.scrollTop = 0;
    if (moveFocus) heading.focus({ preventScroll: true });
  }

  // Show or hide questions and options that depend on earlier answers, without re-rendering (keeps focus).
  function syncVisibility() {
    if (!rendered) return;
    for (const q of rendered.step.questions) {
      const el = rendered.questions.get(q.id);
      if (el) el.hidden = !shown(q);
      if (q.options && el) {
        q.options.forEach(opt => {
          if (!opt.when) return;
          const label = el.querySelector(`[data-opt="${opt.v}"]`);
          if (label) label.hidden = !opt.when(state.answers);
        });
      }
    }
  }

  /* ------------------------------------------------------------------ *
   * Reading answers
   * ------------------------------------------------------------------ */

  function questionById(id) {
    for (const step of STEPS) for (const q of step.questions) if (q.id === id) return q;
    return null;
  }

  function readAnswer(q) {
    if (q.type === "checkbox") return [...form.querySelectorAll(`input[name="${q.id}"]:checked`)].map(i => i.value);
    if (q.type === "check") return form.querySelector(`input[name="${q.id}"]`).checked;
    if (q.type === "radio" || q.type === "plans") {
      const picked = form.querySelector(`input[name="${q.id}"]:checked`);
      return picked ? picked.value : "";
    }
    return form.querySelector(`[name="${q.id}"]`).value;
  }

  // Pull every rendered question into state (covers browser autofill, which can skip input events).
  function collect() {
    if (!rendered) return;
    for (const q of rendered.step.questions) {
      if (q.type === "info" || q.type === "heading" || q.type === "privacy") continue;
      if (form.querySelector(`[name="${q.id}"]`)) state.answers[q.id] = readAnswer(q);
    }
    normalise();
    persist();
  }

  body.addEventListener("input", onChange);
  body.addEventListener("change", onChange);
  function onChange(event) {
    const id = event.target.dataset && event.target.dataset.q;
    const q = id && questionById(id);
    if (!q) return;
    state.answers[q.id] = readAnswer(q);
    state.lastError = null;
    if (q.id === "roles") normalise();
    clearError(q.id);
    syncVisibility();
    persist();
    updateChrome();
    say("");
  }

  /* ------------------------------------------------------------------ *
   * Validation: only step 1 has required questions.
   * ------------------------------------------------------------------ */

  const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

  function problem(q) {
    if (!q.required) return "";
    const value = state.answers[q.id];
    if (q.type === "email") {
      const email = String(value || "").trim();
      if (!email) return "Enter your email address.";
      return EMAIL.test(email) && email.length <= 254 ? "" : "Enter a valid email address, like name@example.com.";
    }
    if (q.type === "check") return value ? "" : (q.requiredMessage || "Tick the box to continue.");
    if (q.type === "checkbox") return value && value.length ? "" : "Choose at least one.";
    return value ? "" : "Choose one.";
  }

  const controlOf = wrap => wrap.querySelector("select, input[type=email], textarea, .wl-opt input[type=checkbox]");

  function clearError(id) {
    const wrap = rendered && rendered.questions.get(id);
    if (!wrap) return;
    wrap.classList.remove("is-invalid");
    const err = wrap.querySelector(".wl-err");
    if (err) { err.hidden = true; err.textContent = ""; }
    const control = controlOf(wrap);
    if (control) control.removeAttribute("aria-invalid");
  }

  function validateStep() {
    const failures = [];
    for (const q of rendered.step.questions) {
      if (!shown(q)) continue;
      const message = problem(q);
      if (message) failures.push({ q, message });
    }
    for (const { q, message } of failures) {
      const wrap = rendered.questions.get(q.id);
      wrap.classList.add("is-invalid");
      const err = wrap.querySelector(".wl-err");
      err.textContent = message;
      err.hidden = false;
      const control = q.type === "checkbox" ? null : controlOf(wrap);
      if (control) control.setAttribute("aria-invalid", "true");
    }
    if (failures.length) {
      const wrap = rendered.questions.get(failures[0].q.id);
      const first = wrap.querySelector("select, input:not([type=hidden]), textarea");
      if (first) first.focus({ preventScroll: true });
      wrap.scrollIntoView({ block: "nearest" });
      say(failures.length === 1 ? "One answer is needed before you continue." : `${failures.length} answers are needed before you continue.`, true);
      return false;
    }
    return true;
  }

  /* ------------------------------------------------------------------ *
   * Navigation
   * ------------------------------------------------------------------ */

  function go(delta) {
    const target = stepIndex() + delta;
    state.lastError = null;
    say("");
    if (target < 1) { // Back from the first research step: the signup is done, so show the invitation again
      state.phase = "invite";
      state.current = "join";
      persist();
      renderInvite();
      return;
    }
    state.current = STEPS[Math.min(LAST, target)].id;
    persist();
    renderStep();
  }

  backButton.addEventListener("click", () => { if (state.phase === "research" && !state.sending) { collect(); go(-1); } });
  skipStep.addEventListener("click", () => { if (state.phase === "research" && !state.sending) { collect(); go(1); } });
  skipRest.addEventListener("click", () => { if (state.phase === "research" && !state.sending) { collect(); finishResearch("skip_rest"); } });

  form.addEventListener("submit", event => {
    event.preventDefault();
    if (state.sending || !rendered) return;
    collect();
    if (!validateStep()) return;
    if (state.phase === "signup") submitSignup();
    else if (state.phase === "research") {
      if (stepIndex() < LAST) go(1);
      else finishResearch("finish");
    }
  });

  /* ------------------------------------------------------------------ *
   * Payload and sending
   * ------------------------------------------------------------------ */

  const answered = value => (Array.isArray(value) ? value.length > 0 : typeof value === "string" ? value.trim() !== "" : value === true);

  // The document POSTed to WAITLIST_ENDPOINT (schema 2). There are two stages per respondent:
  //   { schema: 2, stage: "signup",   respondent_id, submitted_at, page,
  //     roles: ["player", "gm", "designer"],  // subset
  //     answers: {},                           // always empty at signup
  //     pricing_experiment: { shown: false, variant_id: null },
  //     contact: { email, research_followup: false, consent: "email-access-v2" },
  //     progress: { steps_total: 4, last_step: "join", steps_seen: ["join"], finished_via: "signup" } }
  //   { schema: 2, stage: "research", ... }    // same keys, plus:
  //     answers: { <question id>: "value" | ["values"] | true | "free text" }
  //              Only answered questions appear; a missing key means "not answered".
  //              Only questions that were shown to this person are included.
  //     pricing_experiment: { shown: true, variant_id, price_level, commission_level,
  //              monthly_sales_gbp, card_order, plans: [{ id, name, price_gbp_per_month,
  //              commission_percent, monthly_earnings_gbp }], choice }   // when step 3 was seen
  //     contact.research_followup: true when they ticked "You may contact me about this research."
  //     progress.finished_via: "finish" | "skip_rest"
  // The server merges the two on `respondent_id`. No identifiers beyond the email the person
  // typed and that random id; no referrer, no analytics, no fingerprinting.
  function buildPayload(stage, via) {
    const a = state.answers;
    const payload = {
      schema: SCHEMA_VERSION,
      stage,
      respondent_id: respondentId(),
      submitted_at: new Date().toISOString(),
      page: location.pathname,
      roles: a.roles || [],
      answers: {},
      pricing_experiment: { shown: false, variant_id: null },
      contact: { email: String(a.email || "").trim(), research_followup: false, consent: CONSENT_ID },
      progress: {
        steps_total: STEPS.length,
        last_step: stage === "signup" ? "join" : state.current,
        steps_seen: stage === "signup" ? ["join"] : [...state.seen],
        finished_via: via,
      },
    };
    if (stage !== "research") return payload;
    payload.contact.research_followup = !!a.contact_research;
    for (const step of STEPS) {
      if (step.stage !== "research") continue;
      for (const q of step.questions) {
        if (!shown(q) || ["info", "heading", "privacy"].includes(q.type) || q.slot) continue;
        const value = typeof a[q.id] === "string" ? a[q.id].trim() : a[q.id];
        if (answered(value)) payload.answers[q.id] = value;
      }
      const plan = step.questions.find(q => q.type === "plans");
      if (plan && shown(plan) && state.seen.includes(step.id)) {
        const exp = experiment();
        const figures = figuresFor(exp.variant);
        payload.pricing_experiment = {
          shown: true,
          variant_id: exp.variant.id,
          price_level: exp.variant.price_level,
          commission_level: exp.variant.commission_level,
          monthly_sales_gbp: MONTHLY_SALES_PENCE / 100,
          card_order: exp.order,
          plans: exp.order.map(id => figures.find(f => f.id === id)).map(f => ({
            id: f.id, name: f.name,
            price_gbp_per_month: f.price / 100,
            commission_percent: f.commission,
            monthly_earnings_gbp: f.earnings / 100,
          })),
          choice: a[plan.id] || null,
        };
      }
    }
    return payload;
  }

  const hasResearch = () => {
    const payload = buildPayload("research", state.via);
    return Object.keys(payload.answers).length > 0 || payload.contact.research_followup;
  };

  // Returns "sent" | "preview" | "error". Never sends while another send is in flight.
  async function send(stage, via) {
    if (state.sending) return "error";
    if (state.bot) return "sent"; // a bot: look successful, send nothing
    if (!WAITLIST_ENDPOINT) return "preview"; // not connected: the caller shows the honest screen
    const payload = buildPayload(stage, via);
    state.sending = true;
    state.lastError = null;
    say("Sending…");
    updateChrome();
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), SEND_TIMEOUT_MS);
    try {
      const response = await fetch(WAITLIST_ENDPOINT, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
        credentials: "omit",
        referrerPolicy: "no-referrer",
        signal: controller.signal,
      });
      if (!response.ok) throw new Error(`The server answered ${response.status}.`);
      return "sent";
    } catch (error) {
      state.lastError = error;
      if (dialog.open) {
        say((stage === "signup" ? "We couldn't save your place" : "We couldn't send your answers") +
          (error.name === "AbortError" ? " (it took too long)" : "") +
          ". Everything you typed is still here. Check your connection and try again.", true);
      }
      return "error";
    } finally {
      clearTimeout(timer);
      state.sending = false;
      if (dialog.open && state.lastError) { updateChrome(); nextButton.focus(); }
    }
  }

  async function submitSignup() {
    const honeypot = form.querySelector('input[name="company_website"]');
    if (honeypot && honeypot.value) state.bot = true;
    const outcome = await send("signup", "signup");
    if (outcome === "error") return;
    state.signup = outcome;
    state.phase = "invite";
    state.lastError = null;
    persist();
    if (dialog.open) renderInvite();
  }

  async function finishResearch(via) {
    state.via = via;
    if (!hasResearch()) { // nothing was answered: nothing to send
      state.research = "skipped";
    } else {
      const outcome = await send("research", via);
      if (outcome === "error") return;
      state.research = outcome;
    }
    state.phase = "done";
    state.lastError = null;
    persist();
    if (dialog.open) renderDone();
  }

  /* ------------------------------------------------------------------ *
   * Invitation (after the signup) and final screen
   * ------------------------------------------------------------------ */

  const json = () => JSON.stringify(
    buildPayload(state.research === "preview" ? "research" : "signup", state.research === "preview" ? state.via : "signup"), null, 2);

  function previewActions(editId) {
    return [
      h("p", { class: "wl-actions" },
        h("button", { type: "button", class: "btn btn-line", id: "wl-copy" }, "Copy my answers"),
        h("button", { type: "button", class: "btn btn-line", id: "wl-download" }, "Download answers (JSON)")),
      h("div", { id: "wl-copy-area" }),
      h("p", { class: "wl-actions" }, h("button", { type: "button", class: "link-go", id: editId }, "← Change my answers")),
    ];
  }

  function show(kids, heading) {
    body.replaceChildren(...kids);
    body.setAttribute("aria-labelledby", "wl-step-title");
    rendered = null;
    say("");
    updateChrome();
    body.scrollTop = 0;
    heading.focus({ preventScroll: true });
  }

  function renderInvite() {
    const sent = state.signup === "sent";
    const heading = h("h3", { class: "wl-title", id: "wl-step-title", tabindex: "-1" },
      sent ? "You're on the list." : "Sign-ups aren't connected yet in this preview");
    const kids = [h("p", { class: "wl-kicker" }, sent ? "Step 1 done" : "Preview only"), heading];
    if (sent) {
      kids.push(h("p", { class: "wl-lead" }, "Your place is secured. We'll email you about access to Enedi. Nothing more is needed from you."));
    } else {
      kids.push(h("p", { class: "wl-lead" },
        "Nothing was sent and nothing was stored. Your sign-up is only in this page. Copy or download it so it isn't lost."));
      kids.push(...previewActions("wl-edit-signup"));
    }
    kids.push(
      h("div", { class: "wl-invite" },
        h("h4", { class: "wl-group" }, "Help shape Enedi (about 3 minutes, optional)"),
        h("p", {}, "Three short steps: what you'd use Enedi for, some pricing research, and a little background. Skip anything you like."),
        h("p", { class: "wl-actions" },
          h("button", { type: "button", class: "btn btn-primary", id: "wl-research" }, "Help shape Enedi →"),
          h("button", { type: "button", class: "btn btn-line", id: "wl-decline" }, "No thanks, I'm done"))));
    show(kids, heading);
  }

  function renderDone() {
    const sent = state.signup === "sent";
    const heading = h("h3", { class: "wl-title", id: "wl-step-title", tabindex: "-1" },
      sent ? "Thank you." : "Finished, but nothing was sent");
    const kids = [h("p", { class: "wl-kicker" }, sent ? "All done" : "Preview only"), heading];
    if (sent) {
      kids.push(h("p", { class: "wl-lead" }, "Your place on the waitlist was secured when you joined, at step 1. We'll email you about access to Enedi."));
      kids.push(h("p", { class: "wl-note" }, state.research === "sent"
        ? "Your research answers are in too, and they will help shape what we build. If you ticked the box, we may follow up."
        : "You skipped the research, which is fine. It changes nothing about your place."));
      if (state.research !== "sent") {
        kids.push(h("p", { class: "wl-actions" }, h("button", { type: "button", class: "link-go", id: "wl-resume" }, "Help shape Enedi after all →")));
      }
      kids.push(h("p", { class: "wl-lead" }, "Until then, you can try what is already here."));
    } else {
      kids.push(h("p", { class: "wl-lead" },
        "Sign-ups aren't connected yet in this preview. Nothing was sent and nothing was stored. Your answers are only in this page. Copy or download them so they aren't lost."));
      kids.push(...previewActions("wl-edit-research"));
    }
    kids.push(h("p", { class: "wl-links" },
      h("a", { class: "link-go", href: "slipway-starter.yaml", download: "" }, "Download the Slipway starter ↓"),
      h("button", { type: "button", class: "link-go", id: "wl-film" }, "Watch the walkthrough →")));
    show(kids, heading);
  }

  body.addEventListener("click", event => {
    const target = event.target.closest("button, a");
    const id = target && target.id;
    if (!id) return;
    if (id === "wl-film") {
      dialog.close();
      const trigger = document.querySelector("#begin [data-film]");
      if (trigger) trigger.click();
    } else if (id === "wl-download") {
      const link = h("a", { href: URL.createObjectURL(new Blob([json()], { type: "application/json" })), download: "enedi-waitlist-answers.json" });
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(link.href), 1000);
      say("Answers downloaded as enedi-waitlist-answers.json.");
    } else if (id === "wl-copy") {
      copyAnswers();
    } else if (id === "wl-research" || id === "wl-resume") {
      state.phase = "research";
      state.research = "";
      state.current = "shape";
      persist();
      renderStep();
    } else if (id === "wl-decline") {
      state.research = "skipped";
      state.phase = "done";
      persist();
      renderDone();
    } else if (id === "wl-edit-signup") {
      state.phase = "signup";
      state.current = "join";
      persist();
      renderStep();
    } else if (id === "wl-edit-research") {
      state.phase = "research";
      state.research = "";
      state.current = STEPS[LAST].id;
      persist();
      renderStep();
    }
  });

  async function copyAnswers() {
    const area = document.getElementById("wl-copy-area");
    try {
      await navigator.clipboard.writeText(json());
      say("Answers copied to the clipboard.");
      area.replaceChildren();
    } catch (error) { // no clipboard access: show the text, selected, to copy by hand
      const box = h("textarea", { class: "wl-copy-box", readOnly: true, rows: 8, "aria-label": "Your answers as JSON" });
      box.value = json();
      area.replaceChildren(box);
      box.focus();
      box.select();
      say("Your browser wouldn't copy automatically. Your answers are selected below.");
    }
  }

  /* ------------------------------------------------------------------ *
   * Opening and closing
   * ------------------------------------------------------------------ */

  function open() {
    dialog.showModal();
    state.lastError = null;
    if (state.phase === "done") renderDone();
    else if (state.phase === "invite") renderInvite();
    else {
      const started = Object.keys(state.answers).some(key => key !== "roles") || state.answers.roles.length > 0;
      renderStep();
      say(started ? "Your earlier answers are still here." : "");
    }
  }

  document.querySelectorAll("[data-waitlist]").forEach(trigger => trigger.addEventListener("click", event => {
    event.preventDefault();
    open();
  }));
  dialog.querySelector("[data-wl-close]").addEventListener("click", () => dialog.close());
})();
