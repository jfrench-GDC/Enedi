//! WCAG 2.2 contrast for the semantic pairs in design/tokens.yaml.
//!
//! One brand hex is not assumed to be readable on both paper and ink. Each
//! pair names its surface. The checker fails below 4.5:1.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;

const MINIMUM: f64 = 4.5;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Tokens {
    #[serde(default)]
    minimum: Option<f64>,
    #[serde(default)]
    surfaces: BTreeMap<String, String>,
    #[serde(default)]
    pairs: Vec<Pair>,
}

#[derive(Debug, Clone, Deserialize)]
struct Pair {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    fg: Option<String>,
    #[serde(default)]
    bg: Option<String>,
}

fn channel(value: u8) -> f64 {
    let value = f64::from(value) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(hex: &str) -> Option<f64> {
    let body = hex.trim_start_matches('#');
    let part = |at: usize| {
        body.get(at..at + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    Some(0.2126 * channel(part(0)?) + 0.7152 * channel(part(2)?) + 0.0722 * channel(part(4)?))
}

/// `None` when either side is not a six-digit hex.
pub fn contrast_ratio(foreground: &str, background: &str) -> Option<f64> {
    let (a, b) = (luminance(foreground)?, luminance(background)?);
    Some((a.max(b) + 0.05) / (a.min(b) + 0.05))
}

pub fn validate(tokens: &Tokens) -> Vec<String> {
    let minimum = tokens
        .minimum
        .filter(|value| *value != 0.0)
        .unwrap_or(MINIMUM);
    let mut errors = Vec::new();
    for pair in &tokens.pairs {
        let name = pair.name.as_deref().unwrap_or("?");
        let foreground = pair.fg.as_deref().unwrap_or("");
        let named = pair.bg.as_deref().unwrap_or("");
        let background = tokens.surfaces.get(named).map_or(named, String::as_str);
        if foreground.is_empty() || background.is_empty() {
            errors.push(format!("{name}: missing colours"));
            continue;
        }
        match contrast_ratio(foreground, background) {
            None => errors.push(format!(
                "{name}: {foreground} on {background} is not a pair of colours"
            )),
            Some(ratio) if ratio < minimum => {
                errors.push(format!("{name}: contrast {ratio:.2} is below {minimum}"));
            }
            Some(_) => {}
        }
    }
    if tokens.pairs.is_empty() {
        errors.push("design/tokens.yaml names no colour pairs".to_string());
    }
    errors
}

pub fn load(root: &Path) -> Result<Tokens, String> {
    let path = root.join("design/tokens.yaml");
    let text = fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    serde_yaml::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))
}

pub fn main(root: &Path) -> Result<i32, String> {
    let errors = validate(&load(root)?);
    if errors.is_empty() {
        println!("semantic contrast holds");
        return Ok(0);
    }
    println!("{}", errors.join("\n"));
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::{contrast_ratio, load, validate, Pair, Tokens};
    use crate::quality::register::tests::repo;

    #[test]
    fn committed_pairs_meet_aa() {
        let tokens = load(&repo()).unwrap();
        assert_eq!(validate(&tokens), Vec::<String>::new());
        assert!(contrast_ratio("851F1B", "F5E8D0").unwrap() > 4.5);
        assert!(contrast_ratio("851F1B", "181511").unwrap() < 4.5);
        assert!(tokens
            .pairs
            .iter()
            .any(|pair| pair.name.as_deref() == Some("text.kicker.on-ink")));
        assert!(contrast_ratio("C4AA88", "181511").unwrap() > 4.5);
    }

    #[test]
    fn warning_gold_on_paper_is_rejected() {
        let mut tokens = load(&repo()).unwrap();
        tokens.pairs.push(Pair {
            name: Some("text.warning.bad".to_string()),
            fg: Some("C6A15A".to_string()),
            bg: Some("F5E8D0".to_string()),
        });
        let errors = validate(&tokens);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].starts_with("text.warning.bad: contrast 2."));
    }

    #[test]
    fn a_pair_without_colours_and_a_file_without_pairs_fail() {
        let mut tokens = Tokens::default();
        assert_eq!(validate(&tokens).len(), 1);
        tokens.pairs.push(Pair {
            name: Some("blank".to_string()),
            fg: None,
            bg: Some("paper".to_string()),
        });
        assert_eq!(validate(&tokens), ["blank: missing colours"]);
        tokens.pairs[0].fg = Some("ink".to_string());
        assert!(validate(&tokens)[0].contains("not a pair of colours"));
    }
}
