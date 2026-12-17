//! Local asset check for the Enedi site.
//!
//! `site/build_minster.py` runs this crate. `python3 site/check_assets.py`
//! remains the equivalent command. [`inspect`] reports the same missing files
//! and the same references that leave `site/`. It does not copy artwork,
//! rewrite generated files, or compare vendored bytes. Vendor staleness is
//! `site/vendor-check`. Copying the files stays on `site/sync_vendor.py`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

const PAGES: &[&str] = &[
    "index.html",
    "faq.html",
    "privacy.html",
    "sketch-gothic.html",
];
const STYLES: &[&str] = &["minster.css", "sections.css", "page.css"];
const SCRIPTS: &[&str] = &[
    "minster.js",
    "sections.js",
    "waitlist.js",
    "minster-data.js",
];
const MARKS: &[&str] = &["brawn", "finesse", "vision", "insight", "empty"];

const OUTSIDE_HEAD: &str = "References that leave site/ (copy the file into site/assets/enedi and name it there; see sync_vendor.py)";

/// What the pages, styles, scripts, and demo name, and which of those fail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Findings {
    /// Display lines for files that are absent or empty, in path order.
    pub missing: Vec<String>,
    /// Display lines for references that resolve outside `site/`, sorted.
    pub outside: Vec<String>,
    /// Site-relative paths the check required. Includes missing files.
    pub referenced: BTreeSet<String>,
}

impl Findings {
    /// The stderr text `check_assets.py` exits with, when the check fails.
    ///
    /// A missing file is reported before an outside reference, matching the
    /// Python command, which stops on the missing list first.
    #[must_use]
    pub fn failure(&self) -> Option<String> {
        if !self.missing.is_empty() {
            Some(format!(
                "Missing site assets:\n  {}",
                self.missing.join("\n  ")
            ))
        } else if !self.outside.is_empty() {
            Some(format!("{OUTSIDE_HEAD}:\n  {}", self.outside.join("\n  ")))
        } else {
            None
        }
    }
}

/// Read `site` and collect missing files and references that leave it.
///
/// `site` is the directory that contains the pages. The demo scripts
/// `minster.js` and `minster-data.js` are required: without them the built
/// dice, row icons, and tracks cannot be named, so the check fails instead of
/// passing over a silent gap.
pub fn inspect(site: &Path) -> Result<Findings, String> {
    let site = fs::canonicalize(site)
        .map_err(|err| format!("cannot read site directory {}: {err}", site.display()))?;
    let mut found: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
    let mut outside_lines = BTreeSet::new();

    for page in PAGES {
        if let Some(text) = read_optional(&site.join(page))? {
            for raw in markup_refs(&text) {
                add(&mut found, &site, page, &raw);
            }
            for hit in up_refs(&text) {
                outside_lines.insert(named(&hit, page));
            }
        }
    }
    for sheet in STYLES {
        if let Some(text) = read_optional(&site.join(sheet))? {
            for raw in url_refs(&text) {
                add(&mut found, &site, sheet, &raw);
            }
            for hit in up_refs(&text) {
                outside_lines.insert(named(&hit, sheet));
            }
        }
    }
    for script in SCRIPTS {
        if let Some(text) = read_optional(&site.join(script))? {
            for raw in literal_refs(&text) {
                add(&mut found, &site, script, &raw);
            }
            for hit in up_refs(&text) {
                outside_lines.insert(named(&hit, script));
            }
        }
    }

    add_demo(&site, &mut found)?;

    let mut missing = Vec::new();
    let mut referenced = BTreeSet::new();
    for (path, names) in &found {
        let label = names
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        if strictly_inside(&site, path) {
            let rel = path
                .strip_prefix(&site)
                .map(rel_string)
                .unwrap_or_else(|_| path.display().to_string());
            referenced.insert(rel.clone());
            if is_missing(path) {
                missing.push(named(&rel, &label));
            }
        } else {
            outside_lines.insert(named(&path.display().to_string(), &label));
        }
    }

    Ok(Findings {
        missing,
        outside: outside_lines.into_iter().collect(),
        referenced,
    })
}

fn add_demo(site: &Path, found: &mut BTreeMap<PathBuf, BTreeSet<String>>) -> Result<(), String> {
    let js = read_required(site, "minster.js")?;
    let art = capture_const(&js, "art")?;
    let play = capture_const(&js, "play")?;
    for mark in MARKS {
        add(
            found,
            site,
            "minster.js (pool dice)",
            &format!("{art}{mark}.svg"),
        );
    }
    add(
        found,
        site,
        "minster.js (spent die)",
        &format!("{art}used-overlay.svg"),
    );
    for face in 1..=20 {
        for kind in ["bone", "obsidian"] {
            add(
                found,
                site,
                "minster.js (d20)",
                &format!("{art}d20/{kind}-{face}.svg"),
            );
        }
    }
    for icon in row_icons(&js) {
        add(
            found,
            site,
            "minster.js (row icons)",
            &format!("{play}{icon}"),
        );
    }
    let data = read_required(site, "minster-data.js")?;
    for track in track_names(&data) {
        add(
            found,
            site,
            "minster-data.js (tracks)",
            &format!("assets/enedi/audio/{track}"),
        );
    }
    Ok(())
}

fn add(found: &mut BTreeMap<PathBuf, BTreeSet<String>>, site: &Path, name: &str, raw: &str) {
    let Some(rel) = local_ref(raw) else {
        return;
    };
    let path = resolve_like_python(&join_ref(site, &rel));
    found.entry(path).or_default().insert(name.to_string());
}

fn named(subject: &str, names: &str) -> String {
    format!("{subject}  (named in {names})")
}

fn read_optional(path: &Path) -> Result<Option<String>, String> {
    if !path.exists() {
        return Ok(None);
    }
    read_text(path).map(Some)
}

fn read_required(site: &Path, name: &str) -> Result<String, String> {
    let path = site.join(name);
    if !path.is_file() {
        return Err(format!(
            "{name} is required to name the pictures the demo builds"
        ));
    }
    read_text(&path)
}

fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|err| format!("cannot read {}: {err}", path.display()))
}

fn capture_const(js: &str, name: &str) -> Result<String, String> {
    let marker = format!("const {name} = \"");
    let Some(start) = js.find(&marker) else {
        return Err(format!("minster.js: const {name} = \"...\" was not found"));
    };
    let rest = &js[start + marker.len()..];
    let Some(end) = rest.find('"') else {
        return Err(format!(
            "minster.js: const {name} is missing its closing quote"
        ));
    };
    Ok(rest[..end].to_string())
}

fn row_icons(js: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < js.len() {
        if let Some((icon, next)) = row_icon_at(js, i) {
            out.push(icon);
            i = advance(js, i, next);
            continue;
        }
        i += step(js, i);
    }
    out
}

fn row_icon_at(js: &str, i: usize) -> Option<(String, usize)> {
    for key in ["letter", "ask", "knife"] {
        if !js[i..].starts_with(key) {
            continue;
        }
        let after = i + key.len();
        if !js[after..].starts_with(": \"") {
            continue;
        }
        let start = after + 3;
        let rest = &js[start..];
        let end = rest.find('"')?;
        let value = &rest[..end];
        if value.ends_with(".webp") || value.ends_with(".png") || value.ends_with(".svg") {
            return Some((value.to_string(), start + end + 1));
        }
    }
    None
}

fn track_names(data: &str) -> Vec<String> {
    let Some(block) = tracks_block(data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < block.len() {
        if block[i..].starts_with('"') {
            let rest = &block[i + 1..];
            if let Some(end) = rest.find('"') {
                let value = &rest[..end];
                if is_mp3_name(value) {
                    out.push(value.to_string());
                }
                i = i + 1 + end + 1;
                continue;
            }
        }
        i += step(&block, i);
    }
    out
}

fn tracks_block(data: &str) -> Option<String> {
    let mut i = 0;
    while i < data.len() {
        if data[i..].starts_with("\"tracks\"") {
            let mut j = i + "\"tracks\"".len();
            j = skip_ws(data, j);
            if data[j..].starts_with(':') {
                j = skip_ws(data, j + 1);
                if data[j..].starts_with('{') {
                    let rest = &data[j + 1..];
                    let end = rest.find('}')?;
                    return Some(rest[..end].to_string());
                }
            }
        }
        i += step(data, i);
    }
    None
}

fn is_mp3_name(value: &str) -> bool {
    let Some(stem) = value.strip_suffix(".mp3") else {
        return false;
    };
    !stem.is_empty()
        && stem
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '-')
}

fn markup_refs(text: &str) -> Vec<String> {
    // The Python checker scans attributes, srcset, and url() separately, so a
    // url() inside a style attribute is still a reference.
    let mut out = scan_values(text, attr_at);
    for value in scan_values(text, srcset_at) {
        out.extend(srcset_urls(&value));
    }
    out.extend(url_refs(text));
    out
}

fn scan_values(text: &str, at: fn(&str, usize) -> Option<(String, usize)>) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if let Some((value, next)) = at(text, i) {
            out.push(value);
            i = advance(text, i, next);
            continue;
        }
        i += step(text, i);
    }
    out
}

fn url_refs(text: &str) -> Vec<String> {
    scan_values(text, url_at)
}

fn literal_refs(text: &str) -> Vec<String> {
    scan_values(text, literal_at)
}

fn up_refs(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < text.len() {
        if let Some((value, next)) = up_at(text, i) {
            out.insert(value);
            i = advance(text, i, next);
            continue;
        }
        i += step(text, i);
    }
    out
}

fn advance(text: &str, i: usize, next: usize) -> usize {
    if next > i {
        next
    } else {
        i + step(text, i)
    }
}

fn step(text: &str, i: usize) -> usize {
    text[i..].chars().next().map(char::len_utf8).unwrap_or(1)
}

fn attr_at(text: &str, i: usize) -> Option<(String, usize)> {
    if !is_boundary(text, i) {
        return None;
    }
    let name_len = keyword_len(text, i).or_else(|| data_src_len(text, i))?;
    value_after_name(text, i + name_len)
}

fn keyword_len(text: &str, i: usize) -> Option<usize> {
    for key in ["src", "href", "poster"] {
        if starts_ascii_ignore(&text[i..], key) && value_after_name(text, i + key.len()).is_some() {
            return Some(key.len());
        }
    }
    None
}

fn data_src_len(text: &str, i: usize) -> Option<usize> {
    if !starts_ascii_ignore(&text[i..], "data-") {
        return None;
    }
    let body = i + "data-".len();
    let mut end = body;
    for c in text[body..].chars() {
        if is_word(c) || c == '-' {
            end += c.len_utf8();
        } else {
            break;
        }
    }
    let span = text[body..end].to_ascii_lowercase();
    if !span.contains("src") {
        return None;
    }
    Some(end - i)
}

fn srcset_at(text: &str, i: usize) -> Option<(String, usize)> {
    if !is_boundary(text, i) || !starts_ascii_ignore(&text[i..], "srcset") {
        return None;
    }
    value_after_name(text, i + "srcset".len())
}

fn srcset_urls(value: &str) -> Vec<String> {
    value
        .split(',')
        .filter_map(|item| {
            let token = item.trim().split(' ').next().unwrap_or("");
            if token.is_empty() {
                None
            } else {
                Some(token.to_string())
            }
        })
        .collect()
}

fn value_after_name(text: &str, after_name: usize) -> Option<(String, usize)> {
    let equals = skip_ws(text, after_name);
    if !text[equals..].starts_with('=') {
        return None;
    }
    let quoted = skip_ws(text, equals + 1);
    let quote = text[quoted..].chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let start = quoted + quote.len_utf8();
    let rest = &text[start..];
    let end = rest.find(quote)?;
    Some((rest[..end].to_string(), start + end + quote.len_utf8()))
}

fn url_at(text: &str, i: usize) -> Option<(String, usize)> {
    if !starts_ascii_ignore(&text[i..], "url(") {
        return None;
    }
    let mut j = skip_ws(text, i + 4);
    let quote = text[j..].chars().next()?;
    let (closing, start) = if quote == '"' || quote == '\'' {
        (Some(quote), j + quote.len_utf8())
    } else {
        (None, j)
    };
    let rest = &text[start..];
    let mut len = 0;
    for (off, c) in rest.char_indices() {
        if c == ')' || c == '"' || c == '\'' {
            break;
        }
        len = off + c.len_utf8();
    }
    if len == 0 {
        return None;
    }
    let value = rest[..len].to_string();
    j = start + len;
    if let Some(closing) = closing {
        if !text[j..].starts_with(closing) {
            return None;
        }
        j += closing.len_utf8();
    }
    j = skip_ws(text, j);
    if !text[j..].starts_with(')') {
        return None;
    }
    Some((value, j + 1))
}

fn literal_at(text: &str, i: usize) -> Option<(String, usize)> {
    let open = text[i..].chars().next()?;
    if open != '"' && open != '\'' && open != '`' {
        return None;
    }
    let start = i + open.len_utf8();
    let rest = &text[start..];
    let mut prefix = 0;
    if starts_ascii_ignore(rest, "../") {
        prefix = 3;
    }
    if !starts_ascii_ignore(&rest[prefix..], "assets/") {
        return None;
    }
    let mut n = 0;
    while n < rest.len() {
        let c = rest[n..].chars().next()?;
        if c == '"' || c == '\'' || c == '`' || c == '$' || c.is_whitespace() {
            return None;
        }
        if c == '.' {
            let after_dot = &rest[n + 1..];
            let ext_chars: Vec<char> = after_dot.chars().take(5).collect();
            for len in 2..=5 {
                if ext_chars.len() < len {
                    break;
                }
                if !ext_chars[..len].iter().all(|ch| ch.is_ascii_alphanumeric()) {
                    continue;
                }
                let ext_bytes: usize = ext_chars[..len].iter().map(|ch| ch.len_utf8()).sum();
                let after_ext = n + 1 + ext_bytes;
                if rest[after_ext..].starts_with(['"', '\'', '`']) {
                    return Some((rest[..after_ext].to_string(), start + after_ext + 1));
                }
            }
        }
        n += c.len_utf8();
    }
    None
}

fn up_at(text: &str, i: usize) -> Option<(String, usize)> {
    let open = text[i..].chars().next()?;
    if open != '"' && open != '\'' && open != '`' && open != '(' {
        return None;
    }
    let start = skip_ws(text, i + open.len_utf8());
    if !starts_ascii_ignore(&text[start..], "../") {
        return None;
    }
    let mut end = start;
    for c in text[start..].chars() {
        if c == '"' || c == '\'' || c == '`' || c == ')' || c.is_whitespace() {
            break;
        }
        end += c.len_utf8();
    }
    if end == start {
        return None;
    }
    Some((text[start..end].to_string(), end))
}

fn local_ref(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let no_hash = trimmed.split('#').next().unwrap_or("");
    let no_query = no_hash.split('?').next().unwrap_or("");
    if no_query.is_empty() || is_remote(no_query) {
        None
    } else {
        Some(no_query.to_string())
    }
}

fn is_remote(value: &str) -> bool {
    if starts_ascii_ignore(value, "//") || starts_ascii_ignore(value, "%23") {
        return true;
    }
    let bytes = value.as_bytes();
    if bytes.first().is_none_or(|c| !c.is_ascii_alphabetic()) {
        return false;
    }
    for byte in &bytes[1..] {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-') {
            continue;
        }
        return *byte == b':';
    }
    false
}

fn is_boundary(text: &str, i: usize) -> bool {
    let prev = text[..i].chars().next_back();
    let next = text[i..].chars().next();
    prev.map(is_word).unwrap_or(false) != next.map(is_word).unwrap_or(false)
}

fn is_word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn starts_ascii_ignore(text: &str, pat: &str) -> bool {
    let mut chars = text.chars();
    for pc in pat.chars() {
        match chars.next() {
            Some(c) if c.eq_ignore_ascii_case(&pc) => {}
            _ => return false,
        }
    }
    true
}

fn skip_ws(text: &str, i: usize) -> usize {
    let mut j = i;
    for c in text[i..].chars() {
        if !c.is_whitespace() {
            break;
        }
        j += c.len_utf8();
    }
    j
}

fn join_ref(site: &Path, rel: &str) -> PathBuf {
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        rel_path.to_path_buf()
    } else {
        site.join(rel_path)
    }
}

fn resolve_like_python(path: &Path) -> PathBuf {
    let lexical = normalize_lexical(path);
    if let Ok(canon) = lexical.canonicalize() {
        return canon;
    }
    let mut parts: Vec<std::ffi::OsString> = lexical
        .components()
        .map(|component| component.as_os_str().to_os_string())
        .collect();
    let mut missing = Vec::new();
    while !parts.is_empty() {
        let prefix: PathBuf = parts.iter().collect();
        if !prefix.as_os_str().is_empty() && prefix.exists() {
            let mut out = prefix.canonicalize().unwrap_or(prefix);
            for part in missing.iter().rev() {
                out.push(part);
            }
            return out;
        }
        if let Some(last) = parts.pop() {
            missing.push(last);
        }
    }
    lexical
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn strictly_inside(site: &Path, path: &Path) -> bool {
    path.starts_with(site) && path != site
}

fn is_missing(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && meta.len() == 0,
        Err(_) => true,
    }
}

fn rel_string(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
