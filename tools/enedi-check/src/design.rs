//! New hex colour literals outside design tokens.
//!
//! `design/system/tokens.rs` and `tokens.css` stay unimported. This check
//! reads hex values from the token files and compares them to added diff
//! lines only. Existing colours in the tree are not failed.

use std::collections::BTreeSet;

pub fn collect_hexes(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for line in text.lines() {
        for hex in hexes_in_line(line) {
            found.insert(hex);
        }
    }
    found
}

pub fn allow_path(path: &str, prefixes: &[String]) -> bool {
    prefixes.iter().any(|prefix| path.starts_with(prefix))
}

pub fn is_colour_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".css")
        || lower.ends_with(".rs")
        || lower.ends_with(".js")
        || lower.ends_with(".html")
        || lower.ends_with(".scss")
}

/// `None` when the line is allowed. The message names the hex and the file.
pub fn off_token_hex(
    path: &str,
    line: &str,
    tokens: &BTreeSet<String>,
    prefixes: &[String],
) -> Vec<String> {
    if allow_path(path, prefixes) || !is_colour_file(path) {
        return Vec::new();
    }
    hexes_in_line(line)
        .into_iter()
        .filter(|hex| !tokens.contains(hex))
        .map(|hex| format!("{path} adds colour {hex}, which is not in the design token files"))
        .collect()
}

fn hexes_in_line(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' {
            let mut digits = String::new();
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_hexdigit() {
                digits.push(chars[j]);
                j += 1;
            }
            let boundary = j == chars.len() || !chars[j].is_ascii_alphanumeric();
            if boundary && matches!(digits.len(), 3 | 4 | 6 | 8) {
                if let Some(normal) = normalize(&digits) {
                    found.push(normal);
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }
    found
}

fn normalize(digits: &str) -> Option<String> {
    let lower = digits.to_ascii_lowercase();
    let six = match lower.len() {
        3 => {
            let chars: Vec<char> = lower.chars().collect();
            format!("{0}{0}{1}{1}{2}{2}", chars[0], chars[1], chars[2])
        }
        4 => {
            let chars: Vec<char> = lower.chars().collect();
            format!("{0}{0}{1}{1}{2}{2}", chars[0], chars[1], chars[2])
        }
        6 => lower,
        8 => lower[..6].to_string(),
        _ => return None,
    };
    Some(format!("#{six}"))
}

#[cfg(test)]
mod tests {
    use super::{collect_hexes, off_token_hex};
    use std::collections::BTreeSet;

    #[test]
    fn a_new_hex_outside_tokens_is_flagged() {
        let mut tokens = BTreeSet::new();
        let known = format!("#{}", "181511");
        tokens.insert(known.clone());
        let bad = format!("color: #{}", "ff00aa");
        let hits = off_token_hex(
            "studio/src/shell.rs",
            &bad,
            &tokens,
            &["design/".to_string()],
        );
        assert_eq!(hits.len(), 1);
        let good = format!("color: #{known}", known = known.trim_start_matches('#'));
        assert!(off_token_hex(
            "studio/src/shell.rs",
            &good,
            &tokens,
            &["design/".to_string()]
        )
        .is_empty());
        assert!(off_token_hex(
            "design/tokens.yaml",
            &bad,
            &tokens,
            &["design/".to_string()]
        )
        .is_empty());
    }

    #[test]
    fn token_text_is_collected_from_a_temp_style_string() {
        let hex = format!("#{}", "181511");
        let text = format!("Ink {hex}");
        let found = collect_hexes(&text);
        assert!(found.contains(&format!("#{}", "181511")));
    }
}
