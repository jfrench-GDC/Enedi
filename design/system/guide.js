const $ = (id) => document.getElementById(id),
  D = JSON.parse($("source").textContent),
  T = D.tokens;
const names = [
  "Brand",
  "Foundations",
  "Components",
  "Workbench",
  "Rule lab",
  "Products",
  "Delivery",
];
const options = (items) =>
  items.map((v, i) => '<option value="' + i + '">' + v + "</option>").join("");
const tag = (x) => '<span class="tag">' + x + "</span>",
  title = (n, t) =>
    tag("Chapter 0" + n + "　 /　 Field guide") +
    '<h2 tabindex="-1">' +
    t +
    "</h2>";
const img = (n, alt = "") =>
  '<img class="art" src="' + D.images[n] + '" alt="' + alt + '">';
const chapter = (c) =>
  '<section class="split"><div><h2>' +
  c.title +
  "</h2><h3>" +
  c.intro +
  "</h3><p>" +
  c.a +
  "</p><p>" +
  c.b +
  "</p><p>" +
  c.c +
  "</p></div>" +
  img(c.art) +
  "</section>";
const put = (h) => ($("page").innerHTML = h);
let timer;
function note(t) {
  $("notice").textContent = t;
  clearTimeout(timer);
  timer = setTimeout(() => ($("notice").textContent = ""), 3200);
}
function brand() {
  const c = D.chapters[0];
  put(
    '<div class="split hero"><div>' +
      tag("Enedi　 /　 First edition") +
      "<h1>Brand &amp;<br>Design System</h1><p>" +
      c.intro +
      '</p><div class="row"><button class="primary" onclick="go(3)">Explore the workbench</button><button onclick="go(4)">Try a rule</button></div></div>' +
      img(c.art, "Two standing stones beneath a red moon") +
      "</div><section><h2>" +
      c.title +
      '</h2><div class="grid"><p>' +
      c.a +
      "</p><p>" +
      c.b +
      "</p><p>" +
      c.c +
      '</p></div></section><section><h2>The standing stone</h2><div class="grid"><div class="pad">' +
      img("lockup", "Enedi Engine") +
      '</div><div class="dark pad">' +
      img("lockup-dark", "Enedi Engine") +
      "</div></div><p>Use the drawn lockup on a plain ground. Keep its proportions and red rule. Use the single stone in compact spaces. Give the lockup at least half a stone’s height of breathing room as a starting point.</p></section>" +
      D.chapters.slice(1, 3).map(chapter).join(""),
  );
}
function foundations() {
  put(
    title(2, "Ink, bone and oxblood") +
      '<p>Choose a swatch to copy its CSS variable. Use the paired colours below for text and focus.</p><div class="grid">' +
      Object.entries(T.palette)
        .map(
          ([n, v]) =>
            '<button class="swatch" style="background:' +
            v +
            ";color:var(--en-" +
            (["paper", "bone-2", "kicker"].includes(n) ? "ink" : "paper") +
            ')" data-copy="var(--en-' +
            n +
            ')">' +
            n +
            " <code>" +
            v +
            "</code></button>",
        )
        .join("") +
      '</div><section><h2>Contrast pairs</h2><div class="grid">' +
      Object.entries(T.pairs)
        .map(
          ([n, v]) =>
            '<div class="pad" style="color:' +
            v.fg +
            ";background:" +
            v.bg +
            '"><code>' +
            n +
            "</code><br>" +
            v.fg +
            " on " +
            v.bg +
            " · " +
            v.ratio +
            " ∶ 1</div>",
        )
        .join("") +
      '</div></section><section class="grid"><div><h2>Look harder</h2>' +
      tag("IM Fell English　 /　 Titles") +
      '<h3 style="font-family:Small">Ruleset overview</h3>' +
      tag("IM Fell English SC　 /　 Navigation") +
      '<p style="font-variant-numeric:lining-nums tabular-nums">Spend 1 Vision. Roll 10 + 2 against 12.</p>' +
      tag("Alegreya　 /　 Text and figures") +
      "<code>CP-01 · compare</code><p>Reserve monospace for diagnostics and Fraunces 600 for public headings.</p></div><div><h2>Spacing</h2>" +
      T.spacingPx
        .map(
          (n) =>
            '<div class="row"><span style="height:8px;background:var(--r);width:' +
            n +
            'px"></span>' +
            n +
            " px</div>",
        )
        .join("") +
      "</div><div><h2>Movement</h2><p>Proposed timing is 120 ms for feedback, 180 ms for a drawer and immediate for reduced motion. Keep the result available without animation.</p><p>Use a 2 px focus ring with a 3 px gap. Aim for a 44 px touch target and preserve keyboard access to every action.</p></div></section>",
  );
  document.querySelectorAll("[data-copy]").forEach(
    (b) =>
      (b.onclick = async () => {
        try {
          await navigator.clipboard.writeText(b.dataset.copy);
          note("Copied " + b.dataset.copy);
        } catch {
          prompt("Copy variable", b.dataset.copy);
        }
      }),
  );
}
function components() {
  put(
    title(3, "Components") +
      '<p>Choose a pattern to read its contract and exercise a representative control. These examples use local state only.</p><div class="row"><label>Pattern<select id="pattern">' +
      options(D.components.map((c) => c.family + " · " + c.name)) +
      '</select></label><label>Surface<select id="surface"><option>Paper</option><option>Ink</option></select></label><label>Density<select id="density"><option>Comfortable</option><option>Compact</option></select></label></div><section class="split"><div id="sample"></div><div id="contract"></div></section><h3>Pattern index</h3><div id="list"></div>',
  );
  function paint() {
    const i = +$("pattern").value,
      c = D.components[i],
      box = $("sample");
    $("contract").innerHTML =
      tag(c.family) +
      "<h2>" +
      c.name +
      "</h2><p>" +
      c.anatomy +
      "</p><p>" +
      c.behavior +
      '</p><p class="rule">Check · ' +
      c.check +
      "</p>";
    box.className =
      "pad spec " +
      ($("surface").selectedIndex ? "dark" : "light") +
      ($("density").selectedIndex ? " compact" : "");
    const labels = [
      "Overview",
      "Save",
      "Open inspector",
      "Return to Book",
      "Save draft",
      "Cancel",
      "",
      "⚙ Engine",
      "",
      "",
      "",
      "",
      "Retry save",
      "Locate issue",
      "Discard edit",
      "Create a procedure",
      "Look harder",
      "Move up",
      "Open in Engine",
      "Run again",
      "Spend 1 Vision",
      "Roll",
      "Reveal to Charles",
      "Study the wax",
    ];
    const results = [
      "Current page · Overview",
      "Saved",
      "Inspector closed",
      "Book · The wax",
      "Saved",
      "Edit cancelled",
      "",
      "Engine · Procedures",
      "",
      "",
      "",
      "",
      "Saved",
      "Compare · Choose a difficulty",
      "Edit discarded",
      "Untitled procedure created",
      "Look harder · Compare selected",
      "Compare · Step 4",
      "Engine · Look harder",
      "10 + 2 ≥ 12 · Success",
      "Vision remaining · 0",
      "10 + 2 = 12 · Success",
      "Charles knows the sigil",
      "Crimson sigil discovered · Barrel sealed",
    ];
    const initial = [
      "Book selected",
      "Unsaved",
      "Compare · Step 5",
      "Look harder",
      "Unsaved",
      "Draft open",
      "",
      "Ruleset",
      "",
      "",
      "",
      "",
      "Save failed",
      "Missing difficulty",
      "Unsaved",
      "No procedures",
      "Discovery and memory",
      "Compare · Step 5",
      "Book · The wax",
      "Fixture ready",
      "Vision available · 1",
      "Target · 12",
      "Private · Crimson sigil",
      "Sealed barrel",
    ];
    if (i === 6) {
      box.innerHTML =
        '<label style="display:block"><input type="checkbox" checked> Show advanced settings</label><output id="res">Advanced settings visible</output>';
      box.querySelector("input").onchange = (e) =>
        ($("res").textContent = e.target.checked
          ? "Advanced settings visible"
          : "Advanced settings hidden");
      return;
    }
    if (i >= 8 && i <= 11) {
      box.innerHTML =
        "<label>" +
        ["Ruleset name", "Difficulty · 1–30", "Procedure", "Find procedures"][
          i - 8
        ] +
        (i === 10
          ? "<select><option>Look harder</option><option>Spend a reaction</option></select>"
          : "<input " +
            (i === 9 ? 'type="number" min="1" max="30" value="12"' : "") +
            ">") +
        '</label><output id="res"></output>';
      const field = box.querySelector("select,input");
      field.oninput = () => {
        const v = field.value.trim();
        $("res").textContent =
          i === 8
            ? v || "Enter a name."
            : i === 9
              ? !v || !field.validity.valid
                ? "Enter a whole number from 1 to 30."
                : "Compare reads " + v
              : i === 10
                ? "Linked to " + v
                : ["Look harder", "Spend a reaction"]
                    .filter((x) => x.toLowerCase().includes(v.toLowerCase()))
                    .join(" · ") || "No matches. Clear the search.";
      };
      field.oninput();
      return;
    }
    box.innerHTML =
      '<output id="res">' +
      initial[i] +
      '</output><div><button id="act" class="' +
      ([1, 4, 12, 15, 19, 20, 21].includes(i) ? "primary" : "") +
      '">' +
      labels[i] +
      '</button></div><div><button id="reset">Reset example</button></div>';
    $("reset").onclick = paint;
    $("act").onclick = () => {
      const r = $("res"),
        b = $("act");
      if (i === 2 || i === 14) {
        $("question").textContent =
          i === 2 ? "Compare · Step 5" : "Discard this edit?";
        $("modal").querySelector("p").textContent =
          i === 2
            ? "Difficulty reads the shared value 12."
            : "Only the example will reset.";
        $("modal").querySelector("[value=yes]").hidden = i === 2;
        $("modal").returnValue = "";
        $("modal").onclose = () =>
          (r.textContent =
            i === 2 || $("modal").returnValue === "yes"
              ? results[i]
              : initial[i]);
        $("modal").showModal();
        return;
      }
      if ([1, 4, 12].includes(i)) {
        b.disabled = true;
        r.textContent = "Saving…";
        setTimeout(() => {
          r.textContent = results[i];
          b.disabled = false;
        }, 550);
        return;
      }
      r.textContent = results[i];
      if ([15, 17, 20, 22, 23].includes(i)) b.disabled = true;
    };
  }
  $("list").innerHTML = [...new Set(D.components.map((c) => c.family))]
    .map(
      (f) =>
        "<details><summary>" +
        f +
        '</summary><div class="row">' +
        D.components
          .map((c, i) =>
            c.family === f
              ? '<button data-index="' + i + '">' + c.name + "</button>"
              : "",
          )
          .join("") +
        "</div></details>",
    )
    .join("");
  $("list").onclick = (e) => {
    if (e.target.dataset.index) {
      $("pattern").value = e.target.dataset.index;
      paint();
      $("pattern").focus();
    }
  };
  for (const k of ["pattern", "surface", "density"]) $(k).onchange = paint;
  paint();
}
function atlas() {
  put(
    title(4, "Workbench v1.3") +
      '<div class="row"><label>Screen<select id="screen">' +
      options(D.screens.map((s) => s.name)) +
      '</select></label><label>Capture<select id="size"><option>Desktop · 1440 × 900</option><option>Phone · 390 × 844</option></select></label><button id="prev">Previous</button><button id="next">Next</button></div><section class="atlas"><img id="capture" class="shot" alt=""><div id="read" aria-live="polite"></div></section><details><summary>Responsive layout</summary>220 px rail, fluid page and inspector clamped to 315–388 px at 25vw. At 1200 px use 183 and 296 px. At 1020 px use Menu and a 314 px inspector. At 780 px use a drawer up to 360 px or 93vw. At 550 px stack the fields.</details><p>Original mockup captures. Use the screen selector to navigate. For the working example, open Rule lab.</p>',
  );
  function show(delta = 0) {
    const n = D.screens.length,
      i = ($("screen").selectedIndex + n + delta) % n,
      s = D.screens[i],
      phone = $("size").selectedIndex;
    $("screen").selectedIndex = i;
    $("capture").src = D.shots[s.id][phone];
    $("capture").alt = s.name + " mockup. " + s.action;
    $("capture").className = "shot" + (phone ? " phone" : "");
    $("read").innerHTML =
      tag("Plate " + (i + 1) + " of " + n) +
      "<h2>" +
      s.name +
      "</h2><h3>" +
      s.intent +
      "</h3><p>" +
      s.action +
      '</p><p class="rule">' +
      s.proof +
      "</p>";
  }
  $("screen").onchange = $("size").onchange = () => show();
  $("prev").onclick = () => show(-1);
  $("next").onclick = () => show(1);
  show();
}
function lab() {
  put(
    title(5, "Study the wax") +
      '<p>A teaching example for CP-01. Each run starts from a fresh fixture. The numbers illustrate dependency changes and never touch a campaign.</p><section class="split"><div>' +
      tag("01　 /　 Book") +
      '<h3>Look harder</h3><p>Spend 1 Vision to study the wax. A miss still costs 1 Vision. Compare against <strong id="readout">12</strong>.</p>' +
      tag("02　 /　 Engine values") +
      '<form id="run"><div class="row"><label>Shared difficulty<input required id="dc" type="number" min="1" max="30" value="12"></label><label>Starting Vision<input required id="vision" type="number" min="0" max="5" value="1"></label></div><p>Try 12, 15 or 16. Set Vision to 0 to test a refusal.</p><div class="row"><button class="primary">Run check</button><button type="reset">Reset</button></div></form></div><div class="pad dark" id="result" aria-live="polite"></div></section><h3>What reads the value?</h3><p>Book displays it. Compare reads it. A total of 12 meets the target or falls short by up to three for a partial result. A revealed sigil unlocks Recall, which has its own Insight cost. The separate latch check always uses 9.</p>',
  );
  function run() {
    const d = +$("dc").value,
      v = +$("vision").value,
      r = D.lab[d - 1][v];
    $("result").innerHTML =
      tag("03　 /　 Try It") +
      "<h2>" +
      r.outcome +
      "</h2><p>" +
      (v
        ? "Roll 10 + 2 = 12 against " + d
        : "No Vision left. Choose another approach.") +
      "</p><p>Vision remaining · " +
      r.remaining +
      "<br>Features revealed · " +
      r.clues +
      "<br>Recall · " +
      (r.recall ? "Available for 1 Insight" : "Locked") +
      "</p>" +
      tag("Unchanged") +
      "Barrel sealed · Latch difficulty " +
      r.control;
  }
  $("run").oninput = () => {
    $("readout").textContent = $("dc").validity.valid ? $("dc").value : "—";
    $("result").textContent = "Inputs changed. Run the check again.";
  };
  $("run").onsubmit = (e) => {
    e.preventDefault();
    run();
  };
  $("run").onreset = () =>
    setTimeout(() => {
      if ($("dc")) {
        $("readout").textContent = "12";
        run();
      }
    }, 0);
  run();
}
function go(i) {
  $("nav").innerHTML = names
    .map(
      (n, j) =>
        "<button " +
        (i === j ? 'aria-current="page"' : "") +
        ' onclick="go(' +
        j +
        ')">' +
        n +
        "</button>",
    )
    .join("");
  [
    brand,
    foundations,
    components,
    atlas,
    lab,
    () =>
      put(
        title(6, "Product patterns") +
          D.chapters.slice(3).map(chapter).join(""),
      ),
    () =>
      put(
        title(7, "From design to review") +
          '<div class="grid"><div><h3>Choose the source</h3><p>Use the light press site for identity and v1.3 for authoring layout. Read the acceptance requirements for behaviour. Current Studio supplies the regression baseline.</p></div><div><h3>Build with shared parts</h3><p>Read design/system/system.json. Look for an existing Studio shell or site control. Keep one definition for every value and show its readers. The exported Rust and CSS files are available for integration.</p></div><div><h3>Bring evidence</h3><p>Capture before and after at phone, tablet and desktop widths. Test focus, failure, long labels and reload. Show the changed outcome and a protected control. Describe any remaining gap.</p></div></div><section><h3>Release check</h3><code>cargo enedi-assets design --check<br>cargo test --manifest-path tools/enedi-assets/Cargo.toml</code><p>Keep source, tokens, examples and acceptance evidence in the same change. These checks cover the reference package only.</p></section>',
      ),
  ][i]();
  window.scrollTo(0, 0);
  const h = document.querySelector("main h1,main h2");
  h.tabIndex = -1;
  if (document.activeElement !== document.body)
    h.focus({ preventScroll: true });
}
go(0);
