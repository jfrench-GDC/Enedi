//! The website demo's art, cut from the Enedi-Mobile design bundle. The bundle is read and never edited.

use crate::pictures::{key_out, open, resize, sharpen, webp};
use image::imageops;
use regex::Regex;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// File, width and quality. The last three are about 487px wide in the bundle, which has no sharper copy, so they are
/// enlarged once here and sharpened a little. That reads crisper than a browser stretching the small file.
const SCENES: [(&str, u32, f32); 6] = [
    ("slipway", 911, 74.0),
    ("empty-slipway", 900, 74.0),
    ("townsman", 900, 74.0),
    ("skiffman", 780, 80.0),
    ("barrel", 780, 80.0),
    ("seal", 780, 80.0),
];
const PORTRAITS: [(&str, u32, f32); 3] = [
    ("enemy-card", 720, 80.0),
    ("enemy-portrait", 195, 85.0),
    ("charles", 180, 85.0),
];
const KEYED: [(&str, &str); 3] = [
    ("letter", "letter"),
    ("dialogue", "speech"),
    ("bell", "bell"),
];
const ICONS: [&str; 6] = [
    "dm-tome.svg",
    "dm-hourglass.svg",
    "vital-body.svg",
    "vital-sanity.svg",
    "face-resolve.svg",
    "journal-locations.svg",
];
const POOL: [&str; 5] = ["brawn", "finesse", "vision", "insight", "empty"];

type Dot = (f64, f64);

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, bytes: impl AsRef<[u8]>) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    write(
        to,
        fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?,
    )
}

/// Drops the points of a line that stray no more than this far from it (Douglas-Peucker).
fn simplify(points: &[Dot]) -> Vec<Dot> {
    const SLACK: f64 = 0.07;
    let (Some(&a), Some(&b)) = (points.first(), points.last()) else {
        return Vec::new();
    };
    if points.len() < 3 {
        return points.to_vec();
    }
    let (mut far, mut at) = (0.0, 0);
    let length = match (b.1 - a.1).hypot(b.0 - a.0) {
        0.0 => 1e-9,
        n => n,
    };
    for (i, p) in points.iter().enumerate().take(points.len() - 1).skip(1) {
        let away = ((b.1 - a.1) * p.0 - (b.0 - a.0) * p.1 + b.0 * a.1 - b.1 * a.0).abs() / length;
        if away > far {
            (far, at) = (away, i);
        }
    }
    if far <= SLACK {
        return vec![a, b];
    }
    let mut out = simplify(&points[..=at]);
    out.pop();
    out.extend(simplify(&points[at..]));
    out
}

fn dot(text: &str) -> Option<Dot> {
    let (x, y) = text.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

fn short(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map(String::from).unwrap_or(text)
}

/// The bundle's icons are one path of about 1,400 traced shapes with three decimals a point, near 250 KB each, for a
/// 24px mark. The outlines are thinned by less than a tenth of a pixel and rounded to one decimal.
fn slim(svg: &str) -> Result<String, String> {
    let path = Regex::new(r#"(?s)d="(.*?)""#).map_err(|e| e.to_string())?;
    let ring = Regex::new(r"M([^MZ]*)Z").map_err(|e| e.to_string())?;
    let body = path
        .captures(svg)
        .and_then(|c| c.get(1))
        .ok_or("The icon has no path")?;
    let mut out = String::from(&svg[..body.start()]);
    for shape in ring.captures_iter(body.as_str()) {
        let points: Vec<Dot> = shape[1]
            .split_whitespace()
            .map(|p| dot(p).ok_or_else(|| format!("Not a point: {p}")))
            .collect::<Result<_, _>>()?;
        if points.len() < 4 {
            continue;
        }
        // A closed outline has no baseline, so it is cut in two at the point farthest from its start.
        let reach = |p: &Dot| (p.0 - points[0].0).hypot(p.1 - points[0].1);
        let mut far = 0;
        for (i, p) in points.iter().enumerate() {
            if reach(p) > reach(&points[far]) {
                far = i;
            }
        }
        if far == 0 {
            continue;
        }
        let mut half = points[far..].to_vec();
        half.push(points[0]);
        let mut thin = simplify(&points[..=far]);
        thin.pop();
        thin.extend(simplify(&half));
        thin.pop();
        if thin.len() < 3 {
            continue;
        }
        let shown: Vec<String> = thin
            .iter()
            .map(|p| format!("{},{}", short(p.0), short(p.1)))
            .collect();
        out.push_str(&format!("M{}Z", shown.join(" ")));
    }
    out.push_str(&svg[body.end()..]);
    Ok(out)
}

/// The outline around a set of points in order (Andrew's monotone chain).
fn hull(points: &[Dot]) -> Vec<Dot> {
    fn chain<'a>(points: impl Iterator<Item = &'a Dot>) -> Vec<Dot> {
        let mut out: Vec<Dot> = Vec::new();
        for p in points {
            while let [.., o, a] = out[..] {
                if (a.0 - o.0) * (p.1 - o.1) - (a.1 - o.1) * (p.0 - o.0) > 0.0 {
                    break;
                }
                out.pop();
            }
            out.push(*p);
        }
        out.pop();
        out
    }
    let mut all = chain(points.iter());
    all.extend(chain(points.iter().rev()));
    all
}

/// The enemy's d20: the unmarked obsidian body, the bone die's numeral in bone ink, and a blood rim around the solid.
fn obsidian(body: &str, rolled: &str) -> Result<String, String> {
    let numeral = Regex::new(r##"(?s)<g fill="#181511" transform="[^"]*">.*?</g></svg>"##)
        .map_err(|e| e.to_string())?;
    let mark = numeral
        .find(rolled)
        .ok_or("numeral not found")?
        .as_str()
        .trim_end_matches("</svg>")
        .replacen("#181511", "#F5E8D0", 1);
    let shapes = Regex::new(r#"<polygon points="([^"]+)""#).map_err(|e| e.to_string())?;
    let mut points: Vec<Dot> = Vec::new();
    for shape in shapes.captures_iter(body) {
        for p in shape[1].split_whitespace() {
            points.push(dot(p).ok_or_else(|| format!("Not a point: {p}"))?);
        }
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup();
    let rim: Vec<String> = hull(&points)
        .iter()
        .map(|p| format!("{:.3},{:.3}", p.0, p.1))
        .collect();
    let rim = format!(
        r##"<polygon points="{}" fill="none" stroke="#851F1B" stroke-width="2.6" stroke-linejoin="round"/>"##,
        rim.join(" ")
    );
    Ok(body.replace("</svg>", &format!("{mark}{rim}</svg>")))
}

/// Returns the names and sizes of the rasters written.
pub fn make(bundle: &Path, out: &Path) -> Result<Vec<(String, u64)>, String> {
    let (art, play, dice) = (bundle.join("art"), out.join("play"), out.join("dice"));
    for (name, width, quality) in SCENES.into_iter().chain(PORTRAITS) {
        let mut image = open(&art.join(format!("{name}.png")))?;
        if image.width() != width {
            let enlarged = width > image.width();
            image = resize(&image, width);
            if enlarged {
                image = sharpen(&image);
            }
        }
        write(
            &play.join(format!("{name}.webp")),
            webp(image.into(), quality)?,
        )?;
    }
    // The red mist either side of the enemy's die. The die itself is left out.
    let roll = open(&art.join("enemy-roll-11.png"))?;
    if roll.width() <= 604 {
        return Err("enemy-roll-11.png is too narrow to cut the mist from".into());
    }
    for (name, x, width) in [
        ("mist-left", 0, 252),
        ("mist-right", 604, roll.width() - 604),
    ] {
        let part = imageops::crop_imm(&roll, x, 0, width, roll.height()).to_image();
        write(&play.join(format!("{name}.webp")), webp(part.into(), 80.0)?)?;
    }
    for (name, stem) in KEYED {
        let keyed = key_out(&open(&art.join(format!("{name}.png")))?);
        write(
            &play.join(format!("{stem}.webp")),
            webp(keyed.into(), 88.0)?,
        )?;
    }
    for name in ICONS {
        let slimmed =
            slim(&read(&bundle.join("icons").join(name))?).map_err(|e| format!("{name}: {e}"))?;
        write(&out.join("icons").join(name), slimmed)?;
    }
    for name in POOL {
        copy(
            &bundle.join(format!("dice/rolls/dicebound/{name}.svg")),
            &dice.join(format!("{name}.svg")),
        )?;
    }
    copy(
        &bundle.join("dice/states/d4-used-overlay.svg"),
        &dice.join("used-overlay.svg"),
    )?;
    for name in ["arrow-right.svg", "arrow-down.svg"] {
        copy(&bundle.join("ui").join(name), &out.join("ui").join(name))?;
    }
    let body = read(&bundle.join("dice/bodies/d20-obsidian.svg"))?;
    for n in 1..=20 {
        let source = bundle.join(format!("dice/rolls/d20/{n}.svg"));
        copy(&source, &dice.join(format!("d20/bone-{n}.svg")))?;
        let made = obsidian(&body, &read(&source)?).map_err(|e| format!("d20 {n}: {e}"))?;
        write(&dice.join(format!("d20/obsidian-{n}.svg")), made)?;
    }
    let names: BTreeSet<_> = fs::read_dir(&play)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    names
        .into_iter()
        .map(|(name, path)| Ok((name, fs::metadata(path).map_err(|e| e.to_string())?.len())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    #[test]
    fn a_thinned_outline_keeps_its_corners() {
        let square =
            r#"<svg><path d="M0,0 5.001,0.01 10,0 10,5 10,10 0,10 0,5Z M1,1 2,2Z"/></svg>"#;
        assert_eq!(
            slim(square).unwrap(),
            r#"<svg><path d="M0,0 10,0 10,10 0,10Z"/></svg>"#
        );
    }

    #[test]
    fn the_rim_goes_around_every_point_once() {
        let points = [(0.0, 0.0), (0.0, 4.0), (2.0, 2.0), (4.0, 0.0), (4.0, 4.0)];
        assert_eq!(
            hull(&points),
            [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]
        );
    }

    #[test]
    fn the_enemy_die_wears_a_bone_numeral_and_a_rim() {
        let body = r#"<svg><polygon points="0,0 4,0 4,4 0,4"/></svg>"#;
        let rolled = r##"<svg><g fill="#181511" transform="x"><path/></g></svg>"##;
        let made = obsidian(body, rolled).unwrap();
        assert!(
            made.contains(r##"<g fill="#F5E8D0" transform="x"><path/></g><polygon"##),
            "{made}"
        );
        assert!(made.contains(r##"stroke="#851F1B""##), "{made}");
        assert!(obsidian(body, "<svg></svg>").is_err());
    }

    #[test]
    fn a_whole_bundle_becomes_the_site_art() {
        let tmp = Scratch::new();
        fs::create_dir_all(tmp.path().join("in/art")).unwrap();
        let picture = |name: &str, w: u32| {
            image::RgbImage::from_fn(w, 60, |x, y| {
                image::Rgb([(x % 200) as u8, (y * 3) as u8, 40])
            })
            .save(tmp.path().join(format!("in/art/{name}.png")))
            .unwrap();
        };
        for (name, _, _) in SCENES.iter().chain(&PORTRAITS) {
            picture(name, 487);
        }
        picture("enemy-roll-11", 860);
        for (name, _) in KEYED {
            picture(name, 64);
        }
        let svg = r##"<svg><polygon points="0,0 4,0 4,4"/><path d="M0,0 9,0 9,9 0,9Z"/><g fill="#181511" transform="t"></g></svg>"##;
        let icons = ICONS.iter().map(|n| format!("icons/{n}"));
        let pool = POOL.iter().map(|n| format!("dice/rolls/dicebound/{n}.svg"));
        let faces = (1..=20).map(|n| format!("dice/rolls/d20/{n}.svg"));
        let rest = [
            "dice/states/d4-used-overlay.svg",
            "dice/bodies/d20-obsidian.svg",
            "ui/arrow-right.svg",
            "ui/arrow-down.svg",
        ];
        for name in icons.chain(pool).chain(faces).chain(rest.map(String::from)) {
            tmp.write(&format!("in/{name}"), svg);
        }
        let out = tmp.path().join("out");
        assert_eq!(make(&tmp.path().join("in"), &out).unwrap().len(), 14);
        let scene = image::open(out.join("play/slipway.webp")).unwrap();
        assert_eq!((scene.width(), scene.height()), (911, 112));
        assert!(image::open(out.join("play/speech.webp"))
            .unwrap()
            .color()
            .has_alpha());
        assert!(out.join("dice/d20/obsidian-20.svg").is_file());
        assert!(make(&tmp.path().join("nowhere"), &out).is_err());
    }
}
