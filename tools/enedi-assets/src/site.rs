//! The website's own files: what its pages name must exist inside site/, and copies must match their sources.

use crate::pictures;
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const PAGES: [&str; 4] = [
    "index.html",
    "faq.html",
    "privacy.html",
    "sketch-gothic.html",
];
const STYLES: [&str; 3] = ["minster.css", "sections.css", "page.css"];
const SCRIPTS: [&str; 2] = ["minster-data.js", "boot.js"];
const MARKS: [&str; 5] = ["brawn", "finesse", "vision", "insight", "empty"];

/// Covers are shown at most 304px wide, so this is a little over twice that. Nothing is enlarged.
const COVER_WIDTH: u32 = 640;
const COVER_QUALITY: f32 = 82.0;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a pattern in this file")
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The path without `.` and `..`, whether or not the file exists.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

type Found = BTreeMap<PathBuf, BTreeSet<String>>;

pub struct Site {
    root: PathBuf,
    folder: PathBuf,
}

pub enum Make {
    Copy,
    Cover,
}

pub struct Vendored {
    source: PathBuf,
    copy: PathBuf,
    make: Make,
}

impl Site {
    pub fn new(root: &Path) -> Self {
        let root = plain(root);
        Site {
            folder: root.join("site"),
            root,
        }
    }

    fn name(&self, path: &Path) -> String {
        let inside = path
            .strip_prefix(&self.folder)
            .or_else(|_| path.strip_prefix(&self.root))
            .unwrap_or(path);
        inside.to_string_lossy().replace('\\', "/")
    }

    fn vendored(&self, name: &str) -> PathBuf {
        self.folder.join("assets/enedi").join(name)
    }

    fn tracks(&self) -> Result<BTreeSet<String>, String> {
        let text = read(&self.folder.join("minster-data.js"))?;
        let block = pattern(r#"(?s)"tracks"\s*:\s*\{(.*?)\}"#);
        let track = pattern(r#""([\w.-]+\.mp3)""#);
        let block = block
            .captures(&text)
            .map_or("", |c| c.get(1).map_or("", |m| m.as_str()));
        Ok(track
            .captures_iter(block)
            .map(|c| c[1].to_string())
            .collect())
    }

    /// Every local file the pages, styles, scripts and the demo name, with where each was named.
    fn collect(&self) -> Result<Found, String> {
        let remote =
            pattern(r"(?i)^(?:[a-z][a-z0-9+.-]*:|//|#|%23|data:|mailto:|tel:|javascript:)");
        let quoted = |name: &str| {
            [
                pattern(&format!(r#"(?is)\b(?:{name})\s*=\s*"(.*?)""#)),
                pattern(&format!(r"(?is)\b(?:{name})\s*=\s*'(.*?)'")),
            ]
        };
        let attributes = quoted(r"src|href|poster|data-[\w-]*src[\w-]*");
        let sets = quoted("srcset");
        let urls = pattern(r#"(?i)url\(\s*["']?([^)"']+)["']?\s*\)"#);
        let literal = pattern(r#"(?i)["'`]((?:\.\./)?assets/[^"'`$\s]+?\.[a-z0-9]{2,5})["'`]"#);
        let mut found = Found::new();
        let mut add = |place: &str, reference: &str| {
            let reference = reference.trim();
            let reference = reference.split(['#', '?']).next().unwrap_or("");
            if !reference.is_empty() && !remote.is_match(reference) {
                let path = plain(&self.folder.join(reference));
                found.entry(path).or_default().insert(place.into());
            }
        };
        let texts = |names: &[&'static str]| -> Result<Vec<(&'static str, String)>, String> {
            names
                .iter()
                .filter(|n| self.folder.join(n).exists())
                .map(|n| Ok((*n, read(&self.folder.join(n))?)))
                .collect()
        };
        for (page, text) in texts(&PAGES)? {
            for hit in attributes.iter().flat_map(|a| a.captures_iter(&text)) {
                add(page, &hit[1]);
            }
            for hit in sets.iter().flat_map(|a| a.captures_iter(&text)) {
                for item in hit[1].split(',') {
                    add(page, item.trim().split(' ').next().unwrap_or(""));
                }
            }
            for hit in urls.captures_iter(&text) {
                add(page, &hit[1]);
            }
        }
        for (sheet, text) in texts(&STYLES)? {
            for hit in urls.captures_iter(&text) {
                add(sheet, &hit[1]);
            }
        }
        for (script, text) in texts(&SCRIPTS)? {
            for hit in literal.captures_iter(&text) {
                add(script, &hit[1]);
            }
        }
        // Names the demo builds while it runs.
        let demo = read(&self.root.join("web/src/minster.rs"))?;
        let constant = |name: &str| {
            pattern(&format!(r#"const {name}: &str = "([^"]+)""#))
                .captures(&demo)
                .map(|c| c[1].to_string())
                .ok_or_else(|| format!("web/src/minster.rs has no {name}"))
        };
        let (art, play) = (constant("ART")?, constant("PLAY")?);
        for mark in MARKS {
            add("minster.rs (pool dice)", &format!("{art}{mark}.svg"));
        }
        add("minster.rs (spent die)", &format!("{art}used-overlay.svg"));
        for face in 1..=20 {
            for kind in ["bone", "obsidian"] {
                add("minster.rs (d20)", &format!("{art}d20/{kind}-{face}.svg"));
            }
        }
        for icon in ["letter.webp", "speech.webp"] {
            add("minster.rs (row icons)", &format!("{play}{icon}"));
        }
        for track in self.tracks()? {
            add(
                "minster-data.js (tracks)",
                &format!("assets/enedi/audio/{track}"),
            );
        }
        Ok(found)
    }

    fn outside(&self, found: &Found) -> Result<Vec<String>, String> {
        let up = pattern(r#"["'`(]\s*(\.\./[^"'`)\s]*)"#);
        let mut bad = BTreeSet::new();
        for (path, places) in found {
            if !path.starts_with(&self.folder) {
                bad.insert(format!("{}  (named in {})", path.display(), list(places)));
            }
        }
        for name in PAGES.iter().chain(&STYLES).chain(&SCRIPTS) {
            let path = self.folder.join(name);
            if path.exists() {
                for hit in up.captures_iter(&read(&path)?) {
                    bad.insert(format!("{}  (named in {name})", &hit[1]));
                }
            }
        }
        Ok(bad.into_iter().collect())
    }

    fn missing(&self, found: &Found) -> Vec<String> {
        found
            .iter()
            .filter(|(path, _)| path.starts_with(&self.folder))
            .filter(|(path, _)| match fs::metadata(path) {
                Ok(about) => about.is_file() && about.len() == 0,
                Err(_) => true,
            })
            .map(|(path, places)| format!("{}  (named in {})", self.name(path), list(places)))
            .collect()
    }

    /// Named files that git does not hold yet: fine here, a broken picture on any deploy.
    fn untracked(&self, found: &Found) -> Vec<String> {
        let out = Command::new("git")
            .args([
                "ls-files",
                "--others",
                "--exclude-standard",
                "-z",
                "--",
                "site",
            ])
            .current_dir(&self.root)
            .output();
        let Ok(out) = out else { return Vec::new() };
        let loose: BTreeSet<PathBuf> = String::from_utf8_lossy(&out.stdout)
            .split('\0')
            .filter(|n| !n.is_empty())
            .map(|n| self.root.join(n))
            .collect();
        found
            .keys()
            .filter(|p| loose.contains(*p))
            .map(|p| self.name(p))
            .collect()
    }

    /// Refuses missing and outside references. Returns notes that do not stop a build.
    pub fn check(&self) -> Result<Vec<String>, String> {
        let found = self.collect()?;
        let missing = self.missing(&found);
        if !missing.is_empty() {
            return Err(format!("Missing site assets:\n  {}", missing.join("\n  ")));
        }
        let outside = self.outside(&found)?;
        if !outside.is_empty() {
            return Err(format!(
                "References that leave site/ (copy the file into site/assets/enedi and name it there):\n  {}",
                outside.join("\n  ")
            ));
        }
        let mut notes = Vec::new();
        let old = self.stale()?;
        if !old.is_empty() {
            notes.push(format!(
                "warning: vendored copies are out of date; refresh with: cargo enedi-assets vendor\n  {}",
                old.join("\n  ")
            ));
        }
        if let [first, ..] = self.untracked(&found).as_slice() {
            notes.push(format!(
                "note: some named files are not in git yet (add them before deploying), e.g. {first}"
            ));
        }
        Ok(notes)
    }

    /// Every file copied from outside site/. The covers and tracks are the ones the page names.
    fn plan(&self) -> Result<Vec<Vendored>, String> {
        let mut all = vec![Vendored {
            source: self.root.join("brand/enedi/icon.svg"),
            copy: self.vendored("brand/icon.svg"),
            make: Make::Copy,
        }];
        let text = read(&self.folder.join("index.html"))?;
        let covers: BTreeSet<String> = pattern(r"assets/enedi/library/([a-z0-9-]+)\.webp")
            .captures_iter(&text)
            .map(|c| c[1].to_string())
            .collect();
        let scenarios = self.root.join("engine/scenarios");
        for slug in covers {
            all.push(Vendored {
                source: scenarios.join(format!("library.art/rulesets/{slug}.png")),
                copy: self.vendored(&format!("library/{slug}.webp")),
                make: Make::Cover,
            });
        }
        for track in self.tracks()? {
            all.push(Vendored {
                source: scenarios.join("nightmare_dicebound.audio").join(&track),
                copy: self.vendored(&format!("audio/{track}")),
                make: Make::Copy,
            });
        }
        Ok(all)
    }

    fn manifest(&self) -> BTreeMap<String, String> {
        let text = read(&self.vendored("vendor-manifest.json")).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// Copies that are missing, differ, or whose source changed since they were made. A source that is not on this
    /// machine is skipped, because there is nothing to compare with.
    pub fn stale(&self) -> Result<Vec<String>, String> {
        let known = self.manifest();
        let mut out = Vec::new();
        for item in self.plan()? {
            let (name, source) = (self.name(&item.copy), self.name(&item.source));
            if !item.copy.exists() {
                out.push(format!("{name}: missing"));
            } else if !item.source.exists() {
                continue;
            } else if known.get(&name) != Some(&digest(&item.source)?) {
                out.push(format!("{name}: source {source} changed"));
            } else if matches!(item.make, Make::Copy)
                && digest(&item.copy)? != digest(&item.source)?
            {
                out.push(format!("{name}: differs from {source}"));
            }
        }
        Ok(out)
    }

    /// Returns how many copies were written and how many were already current. A cover is made again only when its
    /// source changed, so another version of the encoder rewrites nothing.
    pub fn sync(&self) -> Result<(usize, usize), String> {
        let known = self.manifest();
        let mut now = BTreeMap::new();
        let (mut wrote, mut kept) = (0, 0);
        for item in self.plan()? {
            let name = self.name(&item.copy);
            if !item.source.exists() {
                return Err(format!("Source missing: {}", self.name(&item.source)));
            }
            let sum = digest(&item.source)?;
            let current = item.copy.exists()
                && match item.make {
                    Make::Copy => digest(&item.copy)? == sum,
                    Make::Cover => known.get(&name) == Some(&sum),
                };
            if current {
                kept += 1;
            } else {
                let bytes = match item.make {
                    Make::Copy => fs::read(&item.source).map_err(|e| format!("{name}: {e}"))?,
                    Make::Cover => cover(&item.source)?,
                };
                if let Some(folder) = item.copy.parent() {
                    fs::create_dir_all(folder).map_err(|e| format!("{name}: {e}"))?;
                }
                fs::write(&item.copy, bytes).map_err(|e| format!("{name}: {e}"))?;
                wrote += 1;
            }
            now.insert(name, Value::from(sum));
        }
        let text = serde_json::to_string_pretty(&now).map_err(|e| e.to_string())? + "\n";
        let path = self.vendored("vendor-manifest.json");
        if read(&path).ok().as_ref() != Some(&text) {
            fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok((wrote, kept))
    }
}

fn list(places: &BTreeSet<String>) -> String {
    places
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

fn cover(source: &Path) -> Result<Vec<u8>, String> {
    let mut image = pictures::open(source)?;
    if image.width() > COVER_WIDTH {
        image = pictures::resize(&image, COVER_WIDTH);
    }
    pictures::webp(image.into(), COVER_QUALITY)
}

fn digest(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    /// A small site whose every named file exists.
    fn small() -> Scratch {
        let tmp = Scratch::new();
        tmp.write("site/index.html", r##"<img src="assets/enedi/library/one.webp"><a href="#top"></a><a href="https://x.y/z"></a><source srcset='assets/a.webp 1x, assets/b.webp 2x'>"##);
        tmp.write("site/minster.css", "a{background:url('assets/c.svg#part')}");
        tmp.write(
            "site/minster-data.js",
            r#"{"tracks": {"rain": "rain.mp3"}}"#,
        );
        tmp.write("web/src/minster.rs", "const ART: &str = \"assets/enedi/dice/\";\nconst PLAY: &str = \"assets/enedi/play/\";\n");
        tmp.write("brand/enedi/icon.svg", "<svg/>");
        tmp.write(
            "engine/scenarios/nightmare_dicebound.audio/rain.mp3",
            "rain",
        );
        let covers = tmp.path().join("engine/scenarios/library.art/rulesets");
        fs::create_dir_all(&covers).unwrap();
        image::RgbImage::from_pixel(800, 400, image::Rgb([120, 40, 30]))
            .save(covers.join("one.png"))
            .unwrap();
        for name in ["a.webp", "b.webp", "c.svg"] {
            tmp.write(&format!("site/assets/{name}"), "x");
        }
        for mark in MARKS.iter().chain(&["used-overlay"]) {
            tmp.write(&format!("site/assets/enedi/dice/{mark}.svg"), "x");
        }
        for n in 1..=20 {
            tmp.write(&format!("site/assets/enedi/dice/d20/bone-{n}.svg"), "x");
            tmp.write(&format!("site/assets/enedi/dice/d20/obsidian-{n}.svg"), "x");
        }
        for name in ["letter", "speech"] {
            tmp.write(&format!("site/assets/enedi/play/{name}.webp"), "x");
        }
        tmp
    }

    #[test]
    fn the_website_is_whole_and_its_copies_are_current() {
        let site = Site::new(&crate::root());
        site.check().unwrap();
        assert_eq!(site.stale().unwrap(), Vec::<String>::new());
    }

    #[test]
    fn copies_are_made_once_and_then_kept() {
        let tmp = small();
        let site = Site::new(tmp.path());
        assert!(site.check().unwrap_err().contains("library/one.webp"));
        assert_eq!(site.sync(), Ok((3, 0)));
        assert_eq!(site.sync(), Ok((0, 3)));
        assert_eq!(site.check().unwrap(), Vec::<String>::new());
        let made = image::open(tmp.path().join("site/assets/enedi/library/one.webp")).unwrap();
        assert_eq!((made.width(), made.height()), (640, 320));
    }

    #[test]
    fn a_changed_source_and_a_changed_copy_are_both_seen() {
        let tmp = small();
        let site = Site::new(tmp.path());
        site.sync().unwrap();
        tmp.write("brand/enedi/icon.svg", "<svg><g/></svg>");
        tmp.write("site/assets/enedi/audio/rain.mp3", "edited");
        let stale = site.stale().unwrap();
        assert_eq!(stale.len(), 2, "{stale:?}");
        assert!(stale[0].contains("icon.svg changed"), "{stale:?}");
        assert!(stale[1].contains("differs from"), "{stale:?}");
        assert_eq!(site.sync(), Ok((2, 1)));
    }

    #[test]
    fn a_missing_or_empty_picture_is_named() {
        let tmp = small();
        let site = Site::new(tmp.path());
        site.sync().unwrap();
        fs::remove_file(tmp.path().join("site/assets/enedi/dice/d20/bone-7.svg")).unwrap();
        tmp.write("site/assets/c.svg", "");
        let error = site.check().unwrap_err();
        assert!(
            error.contains("bone-7.svg  (named in minster.rs (d20))"),
            "{error}"
        );
        assert!(
            error.contains("assets/c.svg  (named in minster.css)"),
            "{error}"
        );
    }

    #[test]
    fn a_reference_out_of_the_site_folder_is_refused() {
        let tmp = small();
        let site = Site::new(tmp.path());
        site.sync().unwrap();
        tmp.write(
            "site/page.css",
            "a{background:url(../brand/enedi/icon.svg)}",
        );
        let error = site.check().unwrap_err();
        assert!(error.contains("leave site/"), "{error}");
        assert!(error.contains("page.css"), "{error}");
    }

    #[test]
    fn a_missing_source_stops_the_copy() {
        let tmp = small();
        fs::remove_file(tmp.path().join("brand/enedi/icon.svg")).unwrap();
        let error = Site::new(tmp.path()).sync().unwrap_err();
        assert!(
            error.contains("Source missing: brand/enedi/icon.svg"),
            "{error}"
        );
    }
}
