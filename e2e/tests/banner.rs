//! Does every cropped picture on the homepage keep what it is a picture of?
//!
//! The demo's banner, the foe card, the epilogue, the phone and the Studio poster fill wide boxes with
//! `object-fit: cover`, so some of each picture is cut off. This works out which part of the source shows at each window
//! size, and compares it with the regions below, measured by eye on the art. It also starts the demo as a visitor
//! does: the first action stays above the fold on a desktop, and every beat's picture shares one box.
//!
//! `ENEDI_ALL_SIZES=1` checks every window size, and `--nocapture` prints what each picture shows.

use enedi_browser::{pause, root, until, Kind, Page, Query, Relay};
use serde_json::{json, Value};

/// Fractions of the source picture: left, top, right, bottom.
type Region = [f64; 4];

struct Focus {
    /// The file the page loads, or a name given in `PICTURES`.
    picture: &'static str,
    /// What the picture is about. Losing any of it fails.
    must: &'static [(&'static str, Region)],
    /// The nicer frame. How much of it shows is only printed.
    want: &'static [(&'static str, Region)],
}

const FOCUS: [Focus; 12] = [
    Focus {
        picture: "townsman.webp",
        must: &[("face, brim to chin", [0.30, 0.17, 0.55, 0.48])],
        want: &[("face with the cap", [0.28, 0.02, 0.57, 0.49])],
    },
    Focus {
        picture: "empty-slipway.webp",
        must: &[("lantern, glass and base", [0.81, 0.24, 0.92, 0.52])],
        want: &[(
            "lantern with its handle, barrel rim",
            [0.81, 0.14, 0.92, 0.62],
        )],
    },
    Focus {
        picture: "slipway.webp",
        must: &[
            ("lantern", [0.84, 0.28, 0.93, 0.52]),
            ("skiffman, head and back", [0.11, 0.37, 0.25, 0.58]),
        ],
        want: &[(
            "lantern with its handle, the boat",
            [0.11, 0.19, 0.93, 0.70],
        )],
    },
    Focus {
        picture: "skiffman.webp",
        must: &[("eyes to mouth", [0.13, 0.31, 0.52, 0.58])],
        want: &[
            ("face, brow to chin", [0.13, 0.26, 0.52, 0.75]),
            ("whole head with the cap", [0.09, 0.07, 0.54, 0.75]),
        ],
    },
    // The crimson wax has run over the barrel's rim.
    Focus {
        picture: "barrel.webp",
        must: &[("wax seal on the rim", [0.52, 0.62, 0.76, 0.90])],
        want: &[
            ("lantern glass", [0.38, 0.12, 0.68, 0.50]),
            ("lantern base and rim", [0.38, 0.45, 0.68, 0.62]),
        ],
    },
    Focus {
        picture: "seal.webp",
        must: &[("mark, diamond and arms", [0.44, 0.27, 0.66, 0.54])],
        want: &[
            ("whole mark", [0.42, 0.24, 0.68, 0.74]),
            ("whole seal", [0.28, 0.08, 0.82, 0.97]),
        ],
    },
    Focus {
        picture: "enemy-card.webp",
        must: &[("face, brim to chin", [0.33, 0.12, 0.62, 0.55])],
        want: &[("face with the cap", [0.31, 0.02, 0.64, 0.55])],
    },
    Focus {
        picture: "studio-poster.jpg",
        must: &[("board of cards", [0.34, 0.52, 0.68, 0.86])],
        want: &[],
    },
    Focus {
        picture: "studio-poster-mobile.jpg",
        must: &[("the four cards", [0.09, 0.03, 0.97, 0.875])],
        want: &[],
    },
    // A 4:5 plate in a 3:4 box loses a sliver at each side.
    Focus {
        picture: "cover",
        must: &[("plate without its edges", [0.04, 0.0, 0.96, 1.0])],
        want: &[],
    },
    Focus {
        picture: "barrel-phone",
        must: &[("lantern, glass and base", [0.38, 0.14, 0.68, 0.57])],
        want: &[("wax seal on the rim", [0.52, 0.62, 0.76, 0.90])],
    },
    Focus {
        picture: "charles.webp",
        must: &[("face", [0.28, 0.08, 0.78, 0.72])],
        want: &[],
    },
];

const FOE: &str =
    "const c = document.getElementById('foe-card'); c.hidden = false; c.dataset.open = 'true';";
const ENDING: &str = "const won = arguments[0] === 'won', e = document.getElementById('epilogue');
    document.getElementById('theater').dataset.end = e.dataset.ending = arguments[0];
    e.hidden = false;
    document.getElementById('ep-art-won').hidden = !won;
    document.getElementById('ep-art-dead').hidden = won;";
const PHONE: &str =
    "const f = document.getElementById('table-frame'); if (f) f.dataset.view = 'player';";

type Script = (&'static str, &'static str);

/// A picture on the page, a name in `FOCUS` when it is not the file's own, and what has to run before it shows.
const PICTURES: [(&str, Option<&str>, Option<Script>); 13] = [
    ("#print-slipway", None, None),
    ("#print-skiffman", None, None),
    ("#print-barrel", None, None),
    ("#print-seal", None, None),
    ("#print-empty", None, None),
    ("#print-townsman", None, None),
    ("#foe-art", None, Some((FOE, ""))),
    ("#ep-art-won", None, Some((ENDING, "won"))),
    ("#ep-art-dead", None, Some((ENDING, "dead"))),
    (".phone-art", Some("barrel-phone"), Some((PHONE, ""))),
    (".film-open img", None, None),
    (".cover img", Some("cover"), None),
    ("#portrait", None, None),
];

const MEASURE: &str = "const img = document.querySelector(arguments[0]);
    if (!img) return null;
    const cs = getComputedStyle(img), r = img.getBoundingClientRect();
    const inner = (size, ...sides) => sides.reduce((left, side) =>
      left - parseFloat(cs[`border${side}Width`]) - parseFloat(cs[`padding${side}`]), size);
    return { src: (img.currentSrc || img.src).split('/').pop(), nw: img.naturalWidth, nh: img.naturalHeight,
             w: inner(r.width, 'Left', 'Right'), h: inner(r.height, 'Top', 'Bottom'),
             fit: cs.objectFit, pos: cs.objectPosition, shown: r.width > 0 && r.height > 0 };";

const FOLD: &str = "const first = [...document.querySelectorAll('#actions .act')].find((e) => e.getClientRects().length);
    const boxes = [...document.querySelectorAll('#prints img')].map((img) => {
      const b = img.getBoundingClientRect();
      return [Math.round(b.width * 10), Math.round(b.height * 10)].join();
    });
    return { bottom: first && Math.round(first.getBoundingClientRect().bottom), boxes: [...new Set(boxes)],
             wide: document.documentElement.scrollWidth };";

/// The first set fails on every change. The rest vary a desktop window's height, which the banner follows.
const SIZES: [(u32, u32); 17] = [
    (1440, 900),
    (1280, 720),
    (390, 844),
    (1920, 1080),
    (1024, 768),
    (768, 1024),
    (360, 800),
    (320, 640),
    (1366, 768),
    (1280, 800),
    (1536, 864),
    (1440, 1100),
    (1920, 1200),
    (1024, 600),
    (800, 1000),
    (414, 896),
    (375, 667),
];

/// The part of the source that shows, from the box, the natural size and `object-position`.
fn visible(m: &Value) -> Region {
    let number = |key: &str| m[key].as_f64().expect("a number");
    if m["fit"] != "cover" {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let (w, h) = (number("w"), number("h"));
    let scale = (w / number("nw")).max(h / number("nh"));
    let (dw, dh) = (number("nw") * scale, number("nh") * scale);
    let offset = |place: &str, free: f64| match place.strip_suffix('%') {
        Some(percent) => free * percent.parse::<f64>().expect("a percentage") / 100.0,
        None => place
            .trim_end_matches("px")
            .parse()
            .expect("a length in pixels"),
    };
    let mut place = m["pos"].as_str().expect("a position").split_whitespace();
    let x = offset(place.next().expect("x"), w - dw);
    let y = offset(place.next().expect("y"), h - dh);
    [-x / dw, -y / dh, (w - x) / dw, (h - y) / dh]
}

fn inside(region: Region, shown: Region) -> bool {
    let slack = 0.004;
    region[0] >= shown[0] - slack
        && region[1] >= shown[1] - slack
        && region[2] <= shown[2] + slack
        && region[3] <= shown[3] + slack
}

/// How much of a region's area shows.
fn covered(region: Region, shown: Region) -> f64 {
    let w = region[2].min(shown[2]) - region[0].max(shown[0]);
    let h = region[3].min(shown[3]) - region[1].max(shown[1]);
    w.max(0.0) * h.max(0.0) / ((region[2] - region[0]) * (region[3] - region[1]))
}

/// The `object-position` heights, in percent, that keep every region in the frame.
fn heights_that_fit(m: &Value, regions: &[(&str, Region)]) -> String {
    let number = |key: &str| m[key].as_f64().unwrap_or(1.0);
    let tall = number("nh") * (number("w") / number("nw")).max(number("h") / number("nh"));
    let seen = number("h") / tall;
    if seen > 0.999 {
        return "0 to 100".into();
    }
    let low = regions.iter().fold(0.0, |low: f64, (_, r)| {
        low.max((r[3] - seen) / (1.0 - seen))
    });
    let high = regions
        .iter()
        .fold(1.0, |high: f64, (_, r)| high.min(r[1] / (1.0 - seen)));
    if low > high {
        return "none".into();
    }
    format!("{:.1} to {:.1}", low * 100.0, high * 100.0)
}

fn sizes() -> &'static [(u32, u32)] {
    match std::env::var_os("ENEDI_ALL_SIZES") {
        Some(_) => &SIZES,
        None => &SIZES[..3],
    }
}

fn homepage(width: u32, height: u32) -> Page {
    let site = Relay::folder(&root().join("site"));
    let page = Page::open(Kind::Chromium, site, width, height);
    page.goto("/");
    page
}

#[test]
fn every_picture_keeps_its_subject() {
    let mut problems = Vec::new();
    for &(width, height) in sizes() {
        let page = homepage(width, height);
        page.eval(
            "document.querySelectorAll('img[loading=lazy]').forEach((img) => (img.loading = 'eager'))",
            json!([]),
        );
        until(20, "the pictures never loaded", || {
            let ready = "return document.readyState === 'complete' && [...document.images].every((img) => img.complete)";
            (page.eval(ready, json!([])) == true).then_some(())
        });
        let mut measured = 0;
        for (css, name, before) in PICTURES {
            if let Some((script, argument)) = before {
                page.eval(script, json!([argument]));
                pause(120);
            }
            let m = page.eval(MEASURE, json!([css]));
            assert!(!m.is_null(), "{width}x{height}: there is no {css}");
            if m["nw"] == 0 || m["shown"] != true {
                continue;
            }
            let name = name.unwrap_or_else(|| m["src"].as_str().unwrap_or(""));
            let Some(focus) = FOCUS.iter().find(|f| f.picture == name) else {
                problems.push(format!(
                    "{width}x{height} {css}: no region is set for {name}"
                ));
                continue;
            };
            measured += 1;
            let shown = visible(&m);
            let wants: Vec<String> = focus
                .want
                .iter()
                .map(|(what, r)| format!("{:.0}% of the {what}", covered(*r, shown) * 100.0))
                .collect();
            let [x0, y0, x1, y1] = shown;
            println!("{width}x{height} {css} {name}: x {x0:.2} to {x1:.2}, y {y0:.2} to {y1:.2} {wants:?}");
            for (what, region) in focus.must {
                if !inside(*region, shown) {
                    problems.push(format!(
                        "{width}x{height} {css}: the {what} is cut off. It shows x {x0:.2} to {x1:.2}, y {y0:.2} to {y1:.2}. \
                         An object-position height that keeps it: {}",
                        heights_that_fit(&m, focus.must)
                    ));
                }
            }
        }
        assert!(
            measured >= 6,
            "{width}x{height}: only {measured} pictures show"
        );
        let errors = page.errors();
        if !errors.is_empty() {
            problems.push(format!("{width}x{height}: {errors:?}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_first_action_is_above_the_fold() {
    let mut problems = Vec::new();
    for &(width, height) in sizes() {
        let page = homepage(width, height);
        pause(500);
        page.press(&Query::css("a.btn.btn-primary[href=\"#play\"]"));
        pause(2400);
        let seen = page.eval(FOLD, json!([]));
        println!("{width}x{height} {seen}");
        let bottom = seen["bottom"].as_f64();
        let desktop = width >= 1024 && height >= 700;
        if desktop && bottom.is_none_or(|bottom| bottom > f64::from(height)) {
            problems.push(format!(
                "{width}x{height}: the first action ends at {bottom:?}, below the fold"
            ));
        }
        if seen["boxes"].as_array().map(Vec::len) != Some(1) {
            problems.push(format!(
                "{width}x{height}: the beats' pictures do not share one box: {}",
                seen["boxes"]
            ));
        }
        if seen["wide"].as_f64() > Some(f64::from(width)) {
            problems.push(format!(
                "{width}x{height}: the page is {} wide",
                seen["wide"]
            ));
        }
        let errors = page.errors();
        if !errors.is_empty() {
            problems.push(format!("{width}x{height}: {errors:?}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
