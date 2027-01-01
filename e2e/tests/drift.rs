//! Does the homepage's demo hold still while it is played?
//!
//! A visitor scrolls the demo to a chosen height with the wheel, then plays it with the mouse and does not scroll again
//! unless a button is out of view. The d20 is seeded, so a seed always plays the same game. Between a press and the end of
//! its animation, Charles's card and the first action must not move, and the page must not scroll itself.
//!
//! Up to 900 pixels wide the demo is one column, and what the story adds moves the card. Only sideways overflow and errors
//! count there.
//!
//! `ENEDI_ALL_SIZES=1` plays every size, route and start, which takes several minutes.

use enedi_browser::{keys, pause, root, Kind, Page, Relay};
use serde_json::{json, Value};

/// How far something may move, in pixels.
const TOLERANCE: f64 = 2.0;

const INVESTIGATE: [&str; 8] = [
    "Question the skiffman",
    "Read Jamerson",
    "Examine the seal",
    "Ask (the skiffman )?for his knife",
    "Force it from him",
    "Ready the fisher",
    "Examine the barrel",
    "Wait a while",
];
const FIGHT: [&str; 7] = [
    "Swing the nail board",
    "Punch the Townsman",
    "Quick slash",
    "Dodge",
    "Block",
    "Take cover",
    "Take what comes",
];

/// The buttons each route prefers, in order.
fn prefers(route: &str) -> Vec<&'static str> {
    let first: &[&str] = match route {
        "knife" => &INVESTIGATE,
        "plain" => &["Examine the seal", "End round", "Wait a while"],
        "wait" => &["End round", "Wait a while"],
        other => panic!("no route is named {other}"),
    };
    [first, &["End round"], &FIGHT, &["End round"]].concat()
}

const METRICS: &str = "const metrics = () => {
  const vis = (e) => e && e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden';
  const top = (e) => (vis(e) ? Math.round(e.getBoundingClientRect().top * 10) / 10 : null);
  const q = (s) => document.querySelector(s);
  const bottom = (e) => (e ? Math.round(e.getBoundingClientRect().bottom) : 0);
  const sticks = (e) => e && getComputedStyle(e).position === 'sticky';
  const bar = q('.run-bar'), col = q('.col-l'), cols = q('.cols'), ending = q('#epilogue'), tip = q('#first-tip');
  return {
    panel: top(q('#char')), action: top([...document.querySelectorAll('#actions .act')].find(vis)),
    ended: !!ending && !ending.hidden,
    scroll: Math.round(scrollY * 10) / 10,
    covered: Math.max(bottom(q('.nav')), sticks(bar) ? bottom(bar) : 0),
    wide: document.documentElement.scrollWidth, iw: innerWidth, ih: innerHeight,
    live: !q('.in-flight') && !q('#actions [aria-disabled=\"true\"]'),
    tip: !!tip && !tip.hidden,
    // How much taller the pinned column is than its window, and whether it has reached the end of its block.
    over: vis(col) && sticks(col) ? col.scrollHeight - col.clientHeight : 0,
    released: !!(col && cols && vis(col)
      && Math.abs(col.getBoundingClientRect().bottom - cols.getBoundingClientRect().bottom) < 2
      && col.getBoundingClientRect().top < parseFloat(getComputedStyle(col).top)),
  };
};";

/// Looks at the page every 60 milliseconds until the dice have landed and the buttons have been live for a while.
const WATCH: &str = "const least = args[0], seen = [];
  for (let waited = 0, calm = 0; waited < 14000 && (calm < 450 || waited <= least);) {
    await new Promise((next) => setTimeout(next, 60));
    waited += 60;
    seen.push(metrics());
    calm = seen.at(-1).live ? calm + 60 : 0;
  }
  return seen;";

const PICK: &str = "const vis = (e) => e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden' && !e.closest('[hidden]');
  const said = (b) => b.textContent.trim().replace(/\\s+/g, ' ');
  const all = [...document.querySelectorAll('#actions .act, #actions button, #epilogue .btn-line, #epilogue .btn-primary')]
    .filter((b) => vis(b) && b.getAttribute('aria-disabled') !== 'true');
  const open = all.filter((b) => !b.classList.contains('locked-row'));
  const like = (list, pattern) => list.find((b) => new RegExp(pattern, 'i').test(said(b)));
  const hit = like(all, 'See what|Continue|The fog clears|The lamp goes out')
    ?? arguments[0].map((pattern) => like(open, pattern)).find(Boolean)
    ?? open.find((b) => !/Join the waitlist|Play again|Try again/.test(said(b)));
  if (!hit) return null;
  const r = hit.getBoundingClientRect();
  return { text: said(hit).slice(0, 34), x: r.left + r.width / 2, y: r.top + r.height / 2, top: r.top, bottom: r.bottom };";

const SEED: &str = "let a = arguments[0] >>> 0;
  Math.random = () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };";

fn number(row: &Value, key: &str) -> f64 {
    row[key]
        .as_f64()
        .unwrap_or_else(|| panic!("no {key} in {row}"))
}

fn now(page: &Page) -> Value {
    page.eval(&format!("{METRICS} return metrics();"), json!([]))
}

fn watch(page: &Page, least: u32) -> Vec<Value> {
    let seen = page.eval_later(&format!("{METRICS}{WATCH}"), json!([least]));
    seen.as_array().cloned().expect("what the page showed")
}

/// Turns the wheel until the demo's top is `wanted` pixels below the top of the window.
fn wheel_to(page: &Page, wanted: f64) {
    for _ in 0..40 {
        let top = "return document.querySelector('#theater').getBoundingClientRect().top";
        let left = page.eval(top, json!([])).as_f64().expect("the demo") - wanted;
        if left.abs() <= 3.0 {
            return;
        }
        page.wheel_at(40.0, 300.0, left.clamp(-600.0, 600.0));
        pause(160);
    }
}

/// How far a part of the page moved while it was watched, when it showed before and after.
fn moved(before: &Value, seen: &[Value], part: &str) -> f64 {
    let Some(from) = before[part].as_f64() else {
        return 0.0;
    };
    let tops = seen.iter().filter_map(|m| m[part].as_f64());
    tops.map(|top| (top - from).abs()).fold(0.0, f64::max)
}

/// What is wrong with one press.
fn faults(before: &Value, seen: &[Value]) -> Vec<String> {
    let after = seen.last().expect("the page after the press");
    let mut bad = Vec::new();
    let (wide, window) = (number(after, "wide"), number(after, "iw"));
    if wide > window + 0.5 && window < 1000.0 {
        bad.push(format!("the page is {wide} wide in a window of {window}"));
    }
    if window <= 900.0 {
        return bad;
    }
    if after["ended"] != true {
        for part in ["panel", "action"] {
            // The note above the actions leaves once, with the first round.
            let note_left = part == "action" && before["tip"] != after["tip"];
            let by = moved(before, seen, part);
            if by > TOLERANCE && !note_left {
                bad.push(format!("the {part} moved {by:.1} pixels"));
            }
        }
        let by = moved(before, seen, "scroll");
        if by > 0.5 {
            bad.push(format!("the page scrolled itself by {by:.1} pixels"));
        }
    }
    let covered = number(after, "covered");
    if let Some(panel) = after["panel"].as_f64() {
        // Someone who scrolls past the end of the block has chosen to.
        if panel < covered - 0.5 && after["released"] != true {
            bad.push(format!(
                "the panel starts at {panel}, under the header, which ends at {covered}"
            ));
        }
    }
    let over = number(after, "over");
    if over > 1.5 {
        bad.push(format!(
            "the pinned column is {over} pixels taller than the window"
        ));
    }
    bad
}

/// Plays one game, and returns the presses it took and what went wrong.
fn play(page: &Page, route: &str, start: f64) -> (Vec<String>, Vec<String>) {
    let (mut presses, mut bad) = (Vec::new(), Vec::new());
    wheel_to(page, start);
    watch(page, 0);
    wheel_to(page, start);
    pause(300);
    let pick = || page.eval(PICK, json!([prefers(route)]));
    for _ in 0..60 {
        let mut before = now(page);
        let mut target = pick();
        if before["ended"] == true || target.is_null() {
            break;
        }
        let covered = number(&before, "covered") + 4.0;
        let floor = number(&before, "ih") - 2.0;
        let shows = |t: &Value| number(t, "top") >= covered && number(t, "bottom") <= floor;
        // A visitor scrolls to a button that is out of view, with the mouse beside the column.
        for _ in 0..14 {
            if shows(&target) {
                break;
            }
            let y = number(&target, "y").min(floor - 8.0).max(covered + 6.0);
            let down = if number(&target, "bottom") > floor {
                80.0
            } else {
                -80.0
            };
            page.wheel_at(40.0, y, down);
            pause(250);
            target = pick();
            before = now(page);
        }
        let name = target["text"].as_str().unwrap_or("").to_string();
        if !shows(&target) {
            bad.push(format!("{name:?} never came into view"));
            break;
        }
        page.click_at(number(&target, "x"), number(&target, "y"));
        let mut seen = watch(page, 300);
        if page.eval("return !!document.querySelector('dialog[open]')", json!([])) == true {
            // The letter opens over the page, and a visitor closes it.
            page.type_text(&keys::ESCAPE.to_string());
            pause(300);
            seen.push(now(page));
        }
        let step = presses.len() + 1;
        bad.extend(
            faults(&before, &seen)
                .into_iter()
                .map(|fault| format!("press {step}, {name:?}: {fault}")),
        );
        presses.push(name);
        if seen.last().is_some_and(|m| m["ended"] == true) {
            break;
        }
    }
    (presses, bad)
}

#[test]
fn the_demo_holds_still_on_a_desktop() {
    holds_still(&[
        (1440, 900),
        (1280, 720),
        (1536, 864),
        (1920, 1080),
        (1440, 1100),
    ]);
}

#[test]
fn the_demo_fits_a_phone_while_it_is_played() {
    holds_still(&[(390, 844), (360, 800)]);
}

fn holds_still(sizes: &[(u32, u32)]) {
    // At 700 pixels above the window's top, the pinned column is about to leave its block.
    let starts = [320.0, 120.0, -150.0, -700.0];
    let whole = std::env::var_os("ENEDI_ALL_SIZES").is_some();
    let (sizes, routes, starts, seeds): (_, &[&str], _, _) = if whole {
        (sizes, &["knife", "plain", "wait"], &starts[..], 1..=2)
    } else {
        (&sizes[..1], &["knife"], &starts[..1], 1..=1)
    };
    let mut problems = Vec::new();
    for &(width, height) in sizes {
        for route in routes {
            for &start in starts {
                for seed in seeds.clone() {
                    let site = Relay::folder(&root().join("site"));
                    let page = Page::open(Kind::Chromium, site, width, height);
                    page.goto("/");
                    page.eval(SEED, json!([seed]));
                    pause(1200);
                    let (presses, mut bad) = play(&page, route, start);
                    bad.extend(page.errors());
                    if !now(&page)["ended"].as_bool().unwrap_or(false) {
                        bad.push(format!("the game never ended: {presses:?}"));
                    }
                    let game =
                        format!("{width}x{height}, route {route}, start {start}, seed {seed}");
                    println!("{game}: {} presses, {} problems", presses.len(), bad.len());
                    problems.extend(bad.into_iter().map(|b| format!("{game}: {b}")));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
