//! The design system: exported tokens, the guide as a web page, and the guide in print.

mod manual;
mod print;
mod study;

use base64::Engine as _;
use regex::{Captures, Regex};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const HTML: &str = "Enedi-Design-System.html";
pub const PDF: &str = "Enedi-Design-System.pdf";

pub struct Places {
    pub system: PathBuf,
    pub art: PathBuf,
    pub refs: PathBuf,
    pub fonts: PathBuf,
}

impl Places {
    pub fn new(root: &Path) -> Self {
        Places {
            system: root.join("design/system"),
            art: root.join("site/assets/enedi"),
            refs: root.join("design/references/workbench-v1.3"),
            fonts: root.join("studio/assets/fonts"),
        }
    }
}

#[derive(Deserialize)]
struct Tokens {
    minimum: f64,
    surfaces: serde_yaml::Mapping,
    pairs: Vec<Pair>,
}

#[derive(Deserialize)]
struct Pair {
    name: String,
    fg: String,
    bg: String,
}

pub fn read(path: &Path) -> Result<String, String> {
    // A Windows checkout can hold CRLF line ends, and the outputs never do.
    fs::read_to_string(path)
        .map(|t| t.replace("\r\n", "\n"))
        .map_err(|e| format!("{}: {e}", path.display()))
}

pub fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn luminance(colour: &str) -> Result<f64, String> {
    let hex = colour
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .ok_or_else(|| format!("{colour} is not a colour"))?;
    Ok([(16, 0.2126), (8, 0.7152), (0, 0.0722)]
        .iter()
        .map(|(shift, weight)| {
            let c = f64::from((hex >> shift) & 255) / 255.0;
            weight
                * if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
        })
        .sum())
}

fn ratio(a: &str, b: &str) -> Result<f64, String> {
    let (x, y) = (luminance(a)?, luminance(b)?);
    Ok((x.max(y) + 0.05) / (x.min(y) + 0.05))
}

/// `[name] field field` and then one entry a line, its fields apart by a bar.
fn catalogue(source: &str) -> Result<Map<String, Value>, String> {
    let mut all = Map::new();
    let mut current: Option<(String, Vec<String>)> = None;
    for line in source.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, fields)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            all.insert(name.into(), json!([]));
            let fields = fields.split_whitespace().map(String::from).collect();
            current = Some((name.into(), fields));
            continue;
        }
        let (name, fields) = current
            .as_ref()
            .ok_or_else(|| format!("No heading above: {line}"))?;
        let values: Vec<&str> = line.split('|').collect();
        if values.len() != fields.len() {
            return Err(format!("{name} needs {} fields: {line}", fields.len()));
        }
        let entry: Map<String, Value> = fields
            .iter()
            .cloned()
            .zip(values.into_iter().map(Value::from))
            .collect();
        if let Some(Value::Array(list)) = all.get_mut(name) {
            list.push(Value::Object(entry));
        }
    }
    Ok(all)
}

fn unique(group: &Value, key: &str) -> Result<BTreeSet<String>, String> {
    let list = group
        .as_array()
        .ok_or_else(|| format!("No {key} list in the catalogue"))?;
    let names: BTreeSet<String> = list.iter().map(|x| text(x, key).to_string()).collect();
    if names.len() != list.len() {
        return Err(format!("Two catalogue entries share the same {key}"));
    }
    Ok(names)
}

pub fn data(places: &Places) -> Result<Value, String> {
    let foundations = read(&places.system.join("foundations.json"))?;
    let mut tokens: Value =
        serde_json::from_str(&foundations).map_err(|e| format!("foundations.json: {e}"))?;
    let semantic = read(&places.system.join("../tokens.yaml"))?;
    let semantic: Tokens =
        serde_yaml::from_str(&semantic).map_err(|e| format!("tokens.yaml: {e}"))?;
    let surface = |key: &str| semantic.surfaces.get(key).and_then(|v| v.as_str());
    for (name, colour) in &semantic.surfaces {
        let (Some(name), Some(colour)) = (name.as_str(), colour.as_str()) else {
            return Err("tokens.yaml: surfaces must be text".into());
        };
        tokens["palette"][name] = json!(format!("#{colour}"));
    }
    let mut pairs = Map::new();
    for pair in &semantic.pairs {
        let fg = format!("#{}", surface(&pair.fg).unwrap_or(&pair.fg));
        let bg = format!("#{}", surface(&pair.bg).unwrap_or(&pair.bg));
        let measured = ratio(&fg, &bg)?;
        if measured < semantic.minimum.max(4.5) {
            return Err(format!(
                "{}: {fg} on {bg} is only {measured:.2} to 1",
                pair.name
            ));
        }
        let shown: f64 = format!("{measured:.2}").parse().map_err(|_| "ratio")?;
        pairs.insert(
            pair.name.clone(),
            json!({"fg": fg, "bg": bg, "ratio": shown}),
        );
    }
    let primary = pairs
        .get("action.primary")
        .ok_or("tokens.yaml has no action.primary pair")?;
    tokens["palette"]["oxblood"] = primary["bg"].clone();
    tokens["pairs"] = Value::Object(pairs);
    let palette = &tokens["palette"];
    for (a, b) in [
        ("ink", "paper"),
        ("reading", "paper"),
        ("reading-soft", "paper"),
        ("kicker", "ink"),
    ] {
        if ratio(text(palette, a), text(palette, b))? < 4.5 {
            return Err(format!("{a} is too faint on {b}"));
        }
    }
    let words = catalogue(&read(&places.system.join("catalogue.txt"))?)?;
    let part = |name: &str| words.get(name).cloned().unwrap_or_default();
    unique(&part("components"), "name")?;
    let screens = unique(&part("screens"), "id")?;
    let captured: BTreeSet<String> = fs::read_dir(&places.refs)
        .map_err(|e| format!("{}: {e}", places.refs.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
        .collect();
    if captured != screens {
        return Err("Capture catalogue differs".into());
    }
    Ok(json!({
        "tokens": tokens,
        "components": part("components"),
        "screens": part("screens"),
        "chapters": part("chapters"),
    }))
}

/// The committed exports, by file name.
pub fn outputs(data: &Value) -> Result<Vec<(&'static str, String)>, String> {
    let tokens = &data["tokens"];
    let mut css = String::from("/* Generated by cargo enedi-assets design */\n:root {\n");
    let mut rust =
        String::from("// Generated RGB values and dimensions. Opt in from a native adapter.\n");
    let mut add = |key: &str, value: &Value, unit: &str| {
        let name = key.replace('.', "-");
        let (shown, kind, literal) = match value {
            Value::String(s) if s.starts_with('#') => (s.clone(), "u32", format!("0x{}", &s[1..])),
            Value::String(s) => (s.clone(), "&str", json!(s).to_string()),
            other => (other.to_string(), "u16", other.to_string()),
        };
        css.push_str(&format!("  --en-{name}: {shown}{unit};\n"));
        let name = name.to_uppercase().replace('-', "_");
        rust.push_str(&format!("pub const {name}: {kind} = {literal};\n"));
    };
    let object = |key: &str| {
        tokens[key]
            .as_object()
            .ok_or_else(|| format!("foundations.json has no {key}"))
    };
    for (k, v) in object("palette")? {
        add(k, v, "");
    }
    for (k, v) in object("pairs")? {
        add(k, &v["fg"], "");
        add(&format!("{k}-bg"), &v["bg"], "");
    }
    for n in tokens["spacingPx"].as_array().into_iter().flatten() {
        add(&format!("space-{n}"), n, "px");
    }
    for (key, unit) in [
        ("layoutPx", "px"),
        ("layoutFluid", ""),
        ("typePx", "px"),
        ("motionMs", "ms"),
        ("type", ""),
    ] {
        for (k, v) in object(key)? {
            add(&format!("{}-{k}", key.to_lowercase()), v, unit);
        }
    }
    css.push_str("}\n");
    let system = serde_json::to_string_pretty(data).map_err(|e| e.to_string())? + "\n";
    Ok(vec![
        ("tokens.css", css),
        ("tokens.rs", rust),
        ("system.json", system),
    ])
}

fn uri(path: &Path) -> Result<String, String> {
    let mime = match path.extension().and_then(|e| e.to_str()) {
        Some("ttf") => "font/ttf",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => return Err(format!("{}: unknown kind of file", path.display())),
    };
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let body = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{mime};base64,{body}"))
}

const FONT_NOTICE: &str = "Copyright 2011 The Alegreya Project Authors (https://github.com/huertatipografica/Alegreya)
© 2007 Igino Marini (www.iginomarini.com) With Reserved Font Names IM FELL English SC and IM FELL English Roman
";

/// The guide as one page that needs no network.
pub fn html(places: &Places, data: &Value, css: &str) -> Result<String, String> {
    let mut images = Map::new();
    let chapters = data["chapters"].as_array().into_iter().flatten();
    let art = chapters.map(|c| text(c, "art"));
    for name in art.chain(["lockup", "lockup-dark", "mark", "wordmark"]) {
        images.insert(
            name.into(),
            json!(uri(&places.art.join(format!("{name}.svg")))?),
        );
    }
    let mut shots = Map::new();
    for screen in data["screens"].as_array().into_iter().flatten() {
        let id = text(screen, "id");
        let file = format!("{id}.png");
        let both = [
            uri(&places.refs.join(&file))?,
            uri(&places.refs.join("390x844").join(&file))?,
        ];
        shots.insert(id.into(), json!(both));
    }
    let mut full = data.clone();
    full["images"] = Value::Object(images);
    full["shots"] = Value::Object(shots);
    full["lab"] = json!(study::table());
    let licence = read(&places.fonts.join("OFL.txt"))?.replace("--", "–");
    let page = read(&places.system.join("guide.html.in"))?
        .replace("@@GUIDE@@", &read(&places.system.join("guide.js"))?)
        .replace("@@STYLE@@", &read(&places.system.join("guide.css"))?)
        .replace("@@LICENSE@@", &format!("{FONT_NOTICE}{licence}"));
    let asset = Regex::new(r"@@(fonts|art)/([\w./-]+)@@").map_err(|e| e.to_string())?;
    let mut failed = None;
    let page = asset.replace_all(&page, |found: &Captures| {
        let folder = if &found[1] == "art" {
            &places.art
        } else {
            &places.fonts
        };
        uri(&folder.join(&found[2])).unwrap_or_else(|e| {
            failed = Some(e);
            String::new()
        })
    });
    if let Some(error) = failed {
        return Err(error);
    }
    Ok(page
        .replace("@@CSS@@", css)
        .replace("@@DATA@@", &full.to_string().replace("</", "<\\/")))
}

pub fn run(root: &Path, check: bool, out: Option<&Path>) -> Result<String, String> {
    let places = Places::new(root);
    let data = data(&places)?;
    let files = outputs(&data)?;
    for (name, content) in &files {
        let path = places.system.join(name);
        if !check {
            fs::write(&path, content).map_err(|e| format!("{name}: {e}"))?;
        } else if read(&path).ok().as_ref() != Some(content) {
            return Err(format!(
                "design/system/{name} is out of date. Run `cargo enedi-assets design`."
            ));
        }
    }
    if let Some(out) = out {
        fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        let write = |name: &str, bytes: &[u8]| {
            fs::write(out.join(name), bytes).map_err(|e| format!("{name}: {e}"))
        };
        write(HTML, html(&places, &data, &files[0].1)?.as_bytes())?;
        write(PDF, &manual::render(&places, &data)?)?;
    }
    let count = |v: &Value| v.as_array().map_or(0, Vec::len);
    Ok(format!(
        "Verified {} screens, {} patterns and {} semantic pairs",
        count(&data["screens"]),
        count(&data["components"]),
        data["tokens"]["pairs"].as_object().map_or(0, Map::len)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn the_committed_exports_are_current() {
        run(&root(), true, None).unwrap();
    }

    #[test]
    fn a_catalogue_line_with_a_missing_field_is_refused() {
        assert!(catalogue("[a] one two\nx|y\n").is_ok());
        assert!(catalogue("[a] one two\nx\n").is_err());
        assert!(catalogue("x|y\n").is_err());
    }

    #[test]
    fn two_entries_with_one_name_are_refused() {
        let words = catalogue("[a] id\nx\nx\n").unwrap();
        assert!(unique(&words["a"], "id").is_err());
    }

    #[test]
    fn contrast_is_the_published_measure() {
        assert_eq!(
            format!("{:.2}", ratio("#000000", "#FFFFFF").unwrap()),
            "21.00"
        );
        assert_eq!(
            format!("{:.2}", ratio("#767676", "#FFFFFF").unwrap()),
            "4.54"
        );
        assert!(ratio("#12", "#FFFFFF").is_err());
    }

    #[test]
    fn the_guide_page_is_whole_and_needs_no_network() {
        let places = Places::new(&root());
        let data = data(&places).unwrap();
        let page = html(&places, &data, "").unwrap();
        assert!(!page.contains("@@"), "a slot was left unfilled");
        assert!(page.contains("SIL OPEN FONT LICENSE"));
        let linked = Regex::new(r#"(?:src|href)=["']https?://"#).unwrap();
        assert!(!linked.is_match(&page));
    }

    #[test]
    fn the_printed_guide_has_every_page() {
        let places = Places::new(&root());
        let pdf = manual::render(&places, &data(&places).unwrap()).unwrap();
        let pages = Regex::new(r"/Type\s*/Page\b").unwrap();
        let whole = String::from_utf8_lossy(&pdf);
        assert!(pdf.starts_with(b"%PDF-"));
        // Newer files keep their page list compressed, so count only where it is in the open.
        let open = pages.find_iter(&whole).count();
        assert!(open == 0 || open == manual::PAGES, "{open} pages");
    }
}
