//! Read-only vendor staleness check for the Enedi site.
//!
//! [`stale`] reports the same missing copies, changed sources, and
//! byte-for-byte differences as `site/sync_vendor.py`. It does not copy
//! artwork, encode WebP, or rewrite `vendor-manifest.json`. Those stay on
//! `python3 site/sync_vendor.py` for covers. [`copy_identical`] copies
//! `dice.js`, `icon.svg`, and audio by writing the source bytes unchanged.
//! It does not encode WebP or rewrite `vendor-manifest.json`.
//! `site/build_minster.py` runs the staleness check before it writes the
//! excerpt, and it does not run the copy.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Destination paths `sync_vendor.py` would refresh, in that script's order.
///
/// Dice, then the brand icon, then library covers named by `index.html` in
/// slug order, then tracks named inside the `tracks` object of
/// `minster-data.js` in filename order.
pub fn destinations(site: &Path) -> Result<Vec<String>, String> {
    let site = open_site(site)?;
    Ok(plan(&site)?
        .into_iter()
        .map(|item| item.dest_label)
        .collect())
}

/// Vendored files that are missing, or whose source has changed since the copy.
///
/// A missing destination is listed even when its source is absent. A present
/// copy whose source is absent is skipped, matching a site folder on its own.
/// Covers (a `.png` source) are compared by the recorded source hash only.
/// The other copies are also compared byte for byte.
pub fn stale(site: &Path) -> Result<Vec<String>, String> {
    let site = open_site(site)?;
    let known = recorded(&site.join("assets/enedi/vendor-manifest.json"))?;
    let mut out = Vec::new();
    for item in plan(&site)? {
        if !item.dest.exists() {
            out.push(format!("{}: missing", item.dest_label));
            continue;
        }
        if !item.source.exists() {
            continue;
        }
        let source_bytes = fs::read(&item.source)
            .map_err(|err| format!("cannot read {}: {err}", item.source.display()))?;
        let digest = sha256_hex(&source_bytes);
        if known.get(&item.dest_label) != Some(&digest) {
            out.push(format!(
                "{}: source {} changed",
                item.dest_label, item.source_label
            ));
            continue;
        }
        if item.byte_compare {
            let dest_bytes = fs::read(&item.dest)
                .map_err(|err| format!("cannot read {}: {err}", item.dest.display()))?;
            if dest_bytes != source_bytes {
                out.push(format!(
                    "{}: differs from {}",
                    item.dest_label, item.source_label
                ));
            }
        }
    }
    Ok(out)
}

/// Copy `dice.js`, `icon.svg`, and audio by writing each source's bytes.
///
/// A cover (`.png` source, `.webp` destination) is skipped. `vendor-manifest.json`
/// is not read or written. Returns how many destinations were created or replaced.
/// A missing source fails before any later file is written.
pub fn copy_identical(site: &Path) -> Result<usize, String> {
    let site = open_site(site)?;
    let mut written = 0;
    for item in plan(&site)? {
        if !item.byte_compare {
            continue;
        }
        if !item.source.exists() {
            return Err(format!("Source missing: {}", item.source_label));
        }
        let source_bytes = fs::read(&item.source)
            .map_err(|err| format!("cannot read {}: {err}", item.source.display()))?;
        let current = item.dest.is_file()
            && fs::read(&item.dest).ok().as_deref() == Some(source_bytes.as_slice());
        if current {
            continue;
        }
        if let Some(parent) = item.dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
        }
        fs::write(&item.dest, &source_bytes)
            .map_err(|err| format!("cannot write {}: {err}", item.dest.display()))?;
        written += 1;
    }
    Ok(written)
}

/// Lowercase sha256 of `bytes`, the same digest `hashlib.sha256` writes into
/// `vendor-manifest.json`.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&sha256(bytes))
}

struct Item {
    source: PathBuf,
    dest: PathBuf,
    source_label: String,
    dest_label: String,
    byte_compare: bool,
}

fn open_site(site: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(site)
        .map_err(|err| format!("cannot read site directory {}: {err}", site.display()))
}

fn plan(site: &Path) -> Result<Vec<Item>, String> {
    let root = site
        .parent()
        .ok_or_else(|| format!("{} has no parent", site.display()))?;
    let index = read_text(&site.join("index.html"))?;
    let data = read_text(&site.join("minster-data.js"))?;
    let mut items = Vec::new();
    items.push(item(
        root,
        site,
        "engine/dmcore/web/dice.js",
        "assets/enedi/vendor/dice.js",
    ));
    items.push(item(
        root,
        site,
        "brand/enedi/icon.svg",
        "assets/enedi/brand/icon.svg",
    ));
    for slug in cover_names(&index) {
        items.push(item(
            root,
            site,
            &format!("engine/scenarios/library.art/rulesets/{slug}.png"),
            &format!("assets/enedi/library/{slug}.webp"),
        ));
    }
    for name in audio_names(&data) {
        items.push(item(
            root,
            site,
            &format!("engine/scenarios/nightmare_dicebound.audio/{name}"),
            &format!("assets/enedi/audio/{name}"),
        ));
    }
    Ok(items)
}

fn item(root: &Path, site: &Path, source_rel: &str, dest_rel: &str) -> Item {
    let source = join_rel(root, source_rel);
    Item {
        byte_compare: source.extension().is_none_or(|ext| ext != "png"),
        source,
        dest: join_rel(site, dest_rel),
        source_label: source_rel.to_string(),
        dest_label: dest_rel.to_string(),
    }
}

fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for part in rel.split('/') {
        if !part.is_empty() {
            path.push(part);
        }
    }
    path
}

fn read_text(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    String::from_utf8(bytes).map_err(|err| format!("cannot read {}: {err}", path.display()))
}

fn cover_names(html: &str) -> BTreeSet<String> {
    let needle = "assets/enedi/library/";
    let mut names = BTreeSet::new();
    let mut i = 0;
    while let Some(pos) = html[i..].find(needle) {
        let start = i + pos + needle.len();
        let rest = &html[start..];
        let mut len = 0;
        for c in rest.chars() {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' {
                len += c.len_utf8();
            } else {
                break;
            }
        }
        if len > 0 && rest[len..].starts_with(".webp") {
            names.insert(rest[..len].to_string());
            i = start + len + ".webp".len();
        } else {
            i = i + pos + 1;
        }
    }
    names
}

fn audio_names(data: &str) -> BTreeSet<String> {
    let Some(block) = tracks_block(data) else {
        return BTreeSet::new();
    };
    let mut names = BTreeSet::new();
    let mut i = 0;
    while i < block.len() {
        if block[i..].starts_with('"') {
            let rest = &block[i + 1..];
            if let Some(end) = rest.find('"') {
                let value = &rest[..end];
                if is_track_name(value) {
                    names.insert(value.to_string());
                }
                i = i + 1 + end + 1;
                continue;
            }
        }
        i += block[i..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
    names
}

fn tracks_block(data: &str) -> Option<&str> {
    let mut i = 0;
    while i < data.len() {
        if data[i..].starts_with("\"tracks\"") {
            let mut j = i + "\"tracks\"".len();
            j = skip_ws_str(data, j);
            if data[j..].starts_with(':') {
                j = skip_ws_str(data, j + 1);
                if data[j..].starts_with('{') {
                    let rest = &data[j + 1..];
                    let end = rest.find('}')?;
                    return Some(&rest[..end]);
                }
            }
        }
        i += data[i..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
    None
}

fn is_track_name(value: &str) -> bool {
    let Some(stem) = value.strip_suffix(".mp3") else {
        return false;
    };
    !stem.is_empty()
        && stem
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn skip_ws_str(text: &str, i: usize) -> usize {
    let mut j = i;
    for c in text[i..].chars() {
        if !c.is_whitespace() {
            break;
        }
        j += c.len_utf8();
    }
    j
}

fn recorded(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => return Ok(BTreeMap::new()),
    };
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(_) => return Ok(BTreeMap::new()),
    };
    match classify(&text) {
        Manifest::Map(map) => Ok(map),
        Manifest::Invalid => Ok(BTreeMap::new()),
        Manifest::NotObject => Err(format!("{} is not a JSON object", path.display())),
    }
}

enum Manifest {
    Map(BTreeMap<String, String>),
    Invalid,
    NotObject,
}

fn classify(text: &str) -> Manifest {
    let mut parser = Parser::new(text);
    parser.skip_ws();
    if parser.rest().is_empty() {
        return Manifest::Invalid;
    }
    if parser.rest().starts_with('{') {
        return match parser.parse_object() {
            Ok(map) => {
                parser.skip_ws();
                if parser.rest().is_empty() {
                    Manifest::Map(map)
                } else {
                    Manifest::Invalid
                }
            }
            Err(()) => Manifest::Invalid,
        };
    }
    match parser.skip_value() {
        Ok(()) => {
            parser.skip_ws();
            if parser.rest().is_empty() {
                Manifest::NotObject
            } else {
                Manifest::Invalid
            }
        }
        Err(()) => Manifest::Invalid,
    }
}

struct Parser<'a> {
    text: &'a str,
    i: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, i: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.i..]
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.rest().chars().next() {
            if matches!(c, ' ' | '\t' | '\n' | '\r') {
                self.i += c.len_utf8();
            } else {
                break;
            }
        }
    }

    fn eat(&mut self, c: char) -> bool {
        if self.rest().starts_with(c) {
            self.i += c.len_utf8();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<(), ()> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(())
        }
    }

    fn parse_object(&mut self) -> Result<BTreeMap<String, String>, ()> {
        self.expect('{')?;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.eat('}') {
            return Ok(map);
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(':')?;
            self.skip_ws();
            if self.rest().starts_with('"') {
                let value = self.parse_string()?;
                map.insert(key, value);
            } else {
                self.skip_value()?;
            }
            self.skip_ws();
            if self.eat('}') {
                break;
            }
            self.expect(',')?;
        }
        Ok(map)
    }

    fn parse_string(&mut self) -> Result<String, ()> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            let Some(c) = self.rest().chars().next() else {
                return Err(());
            };
            match c {
                '"' => {
                    self.i += 1;
                    return Ok(out);
                }
                '\\' => {
                    self.i += 1;
                    let Some(esc) = self.rest().chars().next() else {
                        return Err(());
                    };
                    self.i += esc.len_utf8();
                    match esc {
                        '"' | '\\' | '/' => out.push(esc),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let cp = self.hex4()?;
                            out.push(char::from_u32(cp).ok_or(())?);
                        }
                        _ => return Err(()),
                    }
                }
                c if (c as u32) < 0x20 => return Err(()),
                c => {
                    out.push(c);
                    self.i += c.len_utf8();
                }
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, ()> {
        let rest = self.rest();
        if rest.len() < 4 {
            return Err(());
        }
        let value = u32::from_str_radix(&rest[..4], 16).map_err(|_| ())?;
        self.i += 4;
        Ok(value)
    }

    fn skip_value(&mut self) -> Result<(), ()> {
        self.skip_ws();
        let rest = self.rest();
        if rest.starts_with('"') {
            self.parse_string()?;
            return Ok(());
        }
        if rest.starts_with('{') {
            self.parse_object()?;
            return Ok(());
        }
        if rest.starts_with('[') {
            self.skip_array()?;
            return Ok(());
        }
        if rest.starts_with("true") {
            self.i += 4;
            return Ok(());
        }
        if rest.starts_with("false") {
            self.i += 5;
            return Ok(());
        }
        if rest.starts_with("null") {
            self.i += 4;
            return Ok(());
        }
        self.skip_number()
    }

    fn skip_array(&mut self) -> Result<(), ()> {
        self.expect('[')?;
        self.skip_ws();
        if self.eat(']') {
            return Ok(());
        }
        loop {
            self.skip_value()?;
            self.skip_ws();
            if self.eat(']') {
                return Ok(());
            }
            self.expect(',')?;
        }
    }

    fn skip_number(&mut self) -> Result<(), ()> {
        self.eat('-');
        let digits = self.rest().as_bytes();
        if digits.is_empty() || !digits[0].is_ascii_digit() {
            return Err(());
        }
        if digits[0] == b'0' {
            self.i += 1;
        } else {
            self.consume_digits();
        }
        if self.eat('.') && !self.consume_digits() {
            return Err(());
        }
        if self.rest().starts_with(['e', 'E']) {
            self.i += 1;
            if !self.eat('+') {
                self.eat('-');
            }
            if !self.consume_digits() {
                return Err(());
            }
        }
        Ok(())
    }

    fn consume_digits(&mut self) -> bool {
        let start = self.i;
        while self
            .rest()
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
        {
            self.i += 1;
        }
        self.i > start
    }
}

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bits = (data.len() as u64) << 3;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    let (chunks, _) = msg.as_chunks::<64>();
    for chunk in chunks {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().expect("four bytes"));
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::sha256_hex;

    #[test]
    fn sha256_matches_the_published_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }
}
