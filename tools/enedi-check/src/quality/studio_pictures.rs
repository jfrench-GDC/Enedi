//! Pictures of Studio's pages: take them, compare them with the approved ones, and lay
//! them beside the authoring reference.
//!
//! Studio's ignored test `shoot_platform_tour` draws the pages. An approved picture is
//! kept at a quarter of its size, which is enough to see a page change and small enough
//! for the repository. Two machines smooth the edge of a letter differently, so a pixel
//! counts as changed only when it moved clearly, and a page only when enough of them did.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::visual_diff::{decode, Picture};

pub const CAPTURES: &str = "build/quality/studio";
const SHEETS: &str = "build/quality/reference";
/// None are stored while the pages are being redesigned.
const APPROVED: &str = "design/baselines/studio";
const REFERENCE: &str = "design/references/workbench-v1.3";
const SHRINK: u32 = 4;
/// How far one colour channel may move, of 255.
const MOVED: u8 = 32;
/// One page in two hundred pixels.
const CHANGED_PARTS: u64 = 200;

/// A question lies over this page and dims it, so its ground is a mix.
const DIMMED: [&str; 1] = ["new-ruleset"];

/// Each screen of the reference and the page of Studio that does its job.
const PAIRS: [(&str, &str); 12] = [
    ("overview", "edit-nav-design-overview"),
    ("book", "edit-nav-design-book"),
    ("engine", "edit-nav-design-engine"),
    ("engine-values", "edit-nav-design-values"),
    ("character", "edit-nav-design-characters"),
    ("kit", "edit-nav-design-kit"),
    ("world", "edit-nav-design-world"),
    ("table", "edit-nav-design-table"),
    ("try-it", "edit-nav-design-try"),
    ("review", "edit-nav-design-review"),
    ("procedure", "procedure"),
    ("scenario", "board"),
];

fn said(path: &Path, err: impl std::fmt::Display) -> String {
    format!("{}: {err}", path.display())
}

/// The command that draws every page into an empty folder.
pub fn capture(root: &Path) -> Result<Command, String> {
    let folder = root.join(CAPTURES);
    if folder.exists() {
        fs::remove_dir_all(&folder).map_err(|err| said(&folder, err))?;
    }
    let mut command = Command::new("cargo");
    command
        .args(["test", "--locked", "--manifest-path", "studio/Cargo.toml"])
        .args(["shoot_platform_tour", "--", "--ignored"])
        .env("ENEDI_TOUR_DIR", folder);
    Ok(command)
}

/// The pictures in a folder by page, without the number that a page has in the tour.
fn pages(folder: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let mut found = BTreeMap::new();
    let listed = match fs::read_dir(folder) {
        Ok(listed) => listed,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(found),
        Err(err) => return Err(said(folder, err)),
    };
    for entry in listed {
        let path = entry.map_err(|err| said(folder, err))?.path();
        if path.extension().is_some_and(|kind| kind == "png") {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let name = stem.trim_start_matches(|ch: char| ch.is_ascii_digit() || ch == '-');
            found.insert(name.to_string(), path);
        }
    }
    Ok(found)
}

fn captured(root: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let found = pages(&root.join(CAPTURES))?;
    if found.is_empty() {
        return Err(format!("no pictures in {CAPTURES}. Run capture-studio"));
    }
    Ok(found)
}

fn open(path: &Path) -> Result<Picture, String> {
    fs::read(path)
        .map_err(|err| err.to_string())
        .and_then(|bytes| decode(&bytes))
        .map_err(|err| said(path, err))
}

fn save(path: &Path, picture: &Picture) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|err| said(folder, err))?;
    }
    let file = fs::File::create(path).map_err(|err| said(path, err))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), picture.width, picture.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header().map_err(|err| said(path, err))?;
    writer
        .write_image_data(&picture.rgb)
        .and_then(|()| writer.finish())
        .map_err(|err| said(path, err))
}

/// Each square of `by` pixels as one, in its average colour.
fn shrink(picture: &Picture, by: u32) -> Picture {
    let (width, height) = (picture.width / by, picture.height / by);
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
        let mut sum = [0u32; 3];
        for (dy, dx) in (0..by).flat_map(|dy| (0..by).map(move |dx| (dy, dx))) {
            let at = ((y * by + dy) * picture.width + x * by + dx) as usize * 3;
            for (total, part) in sum.iter_mut().zip(&picture.rgb[at..at + 3]) {
                *total += u32::from(*part);
            }
        }
        rgb.extend(sum.map(|total| (total / (by * by)) as u8));
    }
    Picture { width, height, rgb }
}

/// How many pixels moved clearly, or none when the pictures have two sizes.
fn moved(one: &Picture, other: &Picture) -> Option<u64> {
    let same = (one.width, one.height) == (other.width, other.height);
    let pairs = one.rgb.chunks(3).zip(other.rgb.chunks(3));
    let far = |(a, b): &(&[u8], &[u8])| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > MOVED);
    same.then(|| pairs.filter(far).count() as u64)
}

/// `verify-visual`.
pub fn compare(root: &Path) -> Result<String, String> {
    let now = captured(root)?;
    let approved = pages(&root.join(APPROVED))?;
    if approved.is_empty() {
        return Err(format!(
            "no approved pictures in {APPROVED}. Look at {CAPTURES}, then run approve-studio"
        ));
    }
    let mut faults = Vec::new();
    for (name, path) in &now {
        let Some(before) = approved.get(name) else {
            faults.push(format!("{name}: a new page with no approved picture"));
            continue;
        };
        let (before, after) = (open(before)?, shrink(&open(path)?, SHRINK));
        let size = u64::from(after.width) * u64::from(after.height);
        match moved(&before, &after) {
            Some(count) if count * CHANGED_PARTS <= size => {}
            Some(count) => faults.push(format!("{name}: {count} of {size} pixels changed")),
            None => faults.push(format!("{name}: the page has another size")),
        }
    }
    let gone = approved.keys().filter(|name| !now.contains_key(*name));
    faults.extend(gone.map(|name| format!("{name}: an approved page is gone")));
    if faults.is_empty() {
        Ok(format!("{} pages as approved", now.len()))
    } else {
        Err(faults.join("\n"))
    }
}

/// `approve-studio`: the pictures taken last become the approved ones.
pub fn approve(root: &Path) -> Result<String, String> {
    let now = captured(root)?;
    for (name, path) in pages(&root.join(APPROVED))? {
        if !now.contains_key(&name) {
            fs::remove_file(&path).map_err(|err| said(&path, err))?;
        }
    }
    for (name, path) in &now {
        let small = shrink(&open(path)?, SHRINK);
        save(&root.join(APPROVED).join(format!("{name}.png")), &small)?;
    }
    Ok(format!("{} pages approved in {APPROVED}", now.len()))
}

/// The colour that covers most of a picture.
fn ground(picture: &Picture) -> [u8; 3] {
    let mut counts = HashMap::new();
    for pixel in picture.rgb.as_chunks::<3>().0 {
        *counts.entry(*pixel).or_insert(0u32) += 1;
    }
    let most = counts.into_iter().max_by_key(|(_, count)| *count);
    most.map_or([0; 3], |(pixel, _)| pixel)
}

/// Every colour that the design names.
fn palette(root: &Path) -> Result<Vec<[u8; 3]>, String> {
    let pattern = regex::Regex::new("#([0-9A-Fa-f]{6})\\b").map_err(|err| err.to_string())?;
    let mut colours = Vec::new();
    for name in ["design/DESIGN.md", "design/system/tokens.css"] {
        let path = root.join(name);
        let text = fs::read_to_string(&path).map_err(|err| said(&path, err))?;
        for found in pattern.captures_iter(&text) {
            let value = u32::from_str_radix(&found[1], 16).map_err(|err| err.to_string())?;
            colours.push([(value >> 16) as u8, (value >> 8) as u8, value as u8]);
        }
    }
    Ok(colours)
}

fn beside(left: &Picture, right: &Picture) -> Picture {
    const GAP: u32 = 16;
    let (width, height) = (
        left.width + GAP + right.width,
        left.height.max(right.height),
    );
    let mut rgb = vec![128; (width * height * 3) as usize];
    for (picture, start) in [(left, 0), (right, left.width + GAP)] {
        for y in 0..picture.height {
            let from = (y * picture.width * 3) as usize;
            let to = ((y * width + start) * 3) as usize;
            let line = (picture.width * 3) as usize;
            rgb[to..to + line].copy_from_slice(&picture.rgb[from..from + line]);
        }
    }
    Picture { width, height, rgb }
}

/// `compare-reference`. Studio is not a copy of the reference, so no pixel count says
/// whether it follows it. This lays each pair side by side for a person, and fails when a
/// screen of the reference has no page or a page's ground is not one of the design's colours.
pub fn reference(root: &Path) -> Result<String, String> {
    let now = captured(root)?;
    let colours = palette(root)?;
    let mut faults = Vec::new();
    for (screen, page) in PAIRS {
        let Some(path) = now.get(page) else {
            faults.push(format!("{screen}: Studio has no page named {page}"));
            continue;
        };
        let wanted = open(&root.join(REFERENCE).join(format!("{screen}.png")))?;
        let drawn = open(path)?;
        let sheet = beside(
            &wanted,
            &shrink(&drawn, (drawn.width / wanted.width).max(1)),
        );
        save(&root.join(SHEETS).join(format!("{screen}.png")), &sheet)?;
    }
    for (name, path) in now
        .iter()
        .filter(|(name, _)| !DIMMED.contains(&name.as_str()))
    {
        let [r, g, b] = ground(&open(path)?);
        let near = |colour: &[u8; 3]| {
            colour
                .iter()
                .zip([r, g, b])
                .all(|(one, other)| one.abs_diff(other) <= 3)
        };
        if !colours.iter().any(near) {
            faults.push(format!(
                "{name}: its ground #{r:02X}{g:02X}{b:02X} is not a colour of the design"
            ));
        }
    }
    if faults.is_empty() {
        Ok(format!("{} sheets to look at in {SHEETS}", PAIRS.len()))
    } else {
        Err(faults.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempdir::TempDir;

    const PAPER: [u8; 3] = [245, 232, 208];

    fn plain(width: u32, height: u32, colour: [u8; 3]) -> Picture {
        let rgb = colour.repeat((width * height) as usize);
        Picture { width, height, rgb }
    }

    fn tour(root: &Path, name: &str, colour: [u8; 3]) {
        let path = root.join(CAPTURES).join(format!("{name}.png"));
        save(&path, &plain(80, 40, colour)).unwrap();
    }

    #[test]
    fn a_page_is_compared_with_its_approved_picture() {
        let dir = TempDir::new("pictures").unwrap();
        let root = dir.path();
        assert!(compare(root).unwrap_err().contains("capture-studio"));
        tour(root, "01-news", PAPER);
        tour(root, "02-play", PAPER);
        assert!(compare(root).unwrap_err().contains("approve-studio"));
        approve(root).unwrap();
        assert_eq!(compare(root).unwrap(), "2 pages as approved");

        // A page keeps its picture when the tour numbers it anew, and slight smoothing passes.
        fs::remove_file(root.join(CAPTURES).join("02-play.png")).unwrap();
        tour(root, "09-play", [240, 226, 200]);
        assert!(compare(root).is_ok());

        tour(root, "01-news", [20, 20, 20]);
        tour(root, "03-shop", PAPER);
        fs::remove_file(root.join(CAPTURES).join("09-play.png")).unwrap();
        let faults = compare(root).unwrap_err();
        for part in [
            "news: 200 of 200",
            "shop: a new page",
            "play: an approved page is gone",
        ] {
            assert!(faults.contains(part), "{faults}");
        }
        approve(root).unwrap();
        assert_eq!(pages(&root.join(APPROVED)).unwrap().len(), 2);
    }

    #[test]
    fn the_reference_needs_every_page_and_the_designs_colours() {
        let dir = TempDir::new("reference").unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("design/system")).unwrap();
        fs::write(root.join("design/DESIGN.md"), "Bone `#F5E8D0`.").unwrap();
        fs::write(root.join("design/system/tokens.css"), "").unwrap();
        for (screen, page) in PAIRS {
            let path = root.join(REFERENCE).join(format!("{screen}.png"));
            save(&path, &plain(20, 10, PAPER)).unwrap();
            tour(root, page, PAPER);
        }
        reference(root).unwrap();
        let sheet = open(&root.join(SHEETS).join("book.png")).unwrap();
        assert_eq!((sheet.width, sheet.height), (20 + 16 + 20, 10));
        tour(root, "board", [255, 255, 255]);
        fs::remove_file(root.join(CAPTURES).join("procedure.png")).unwrap();
        let faults = reference(root).unwrap_err();
        assert!(
            faults.contains("board: its ground") && faults.contains("procedure"),
            "{faults}"
        );
    }

    #[test]
    fn the_references_screens_are_in_the_repository() {
        let root = crate::quality::register::tests::repo();
        for (screen, _) in PAIRS {
            assert!(root.join(REFERENCE).join(format!("{screen}.png")).is_file());
        }
    }
}
