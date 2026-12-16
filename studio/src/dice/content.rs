//! What is printed on a die's reading face — a number, a Fate mark, or attribute marks —
//! and where it sits. Knows nothing about the body or its paint.

use rune::El;
use serde_json::Value;

use super::geometry::{Family, reading_offset};

/// The result a face carries.
#[derive(Clone, Debug, PartialEq)]
pub enum FaceContent {
    Number(i64),
    /// A Fate die: +1, -1 or blank.
    Fate(i8),
    /// Attribute marks (Brawn, Finesse, …) with how many of each.
    Marks(Vec<(String, i64)>),
    Blank,
}

impl FaceContent {
    /// Read a face as the engine states it: a number, `"+"` / `"-"`, `"blank"`, or an object
    /// of attribute counts.
    pub fn from_value(face: &Value) -> FaceContent {
        match face {
            Value::Number(n) => n
                .as_i64()
                .map(FaceContent::Number)
                .unwrap_or(FaceContent::Blank),
            Value::String(text) => match text.trim() {
                "+" => FaceContent::Fate(1),
                "-" | "\u{2212}" => FaceContent::Fate(-1),
                _ => FaceContent::Blank,
            },
            Value::Object(map) => {
                let marks: Vec<(String, i64)> = map
                    .iter()
                    .filter(|(attr, _)| attr.as_str() != "raw")
                    .filter_map(|(attr, n)| {
                        n.as_i64().filter(|n| *n > 0).map(|n| (attr.clone(), n))
                    })
                    .collect();
                if marks.is_empty() {
                    FaceContent::Blank
                } else {
                    FaceContent::Marks(marks)
                }
            }
            _ => FaceContent::Blank,
        }
    }

    pub fn is_blank(&self) -> bool {
        matches!(self, FaceContent::Blank)
    }

    /// The text to print, for faces that are text. Marks are drawn as icons instead.
    /// The web player prints Fate faces the same way (`DMDice`).
    #[allow(dead_code)]
    pub fn text(&self) -> Option<String> {
        match self {
            FaceContent::Number(n) => Some(n.to_string()),
            FaceContent::Fate(1) => Some("+".into()),
            FaceContent::Fate(-1) => Some("\u{2212}".into()),
            _ => None,
        }
    }
}

/// Move a result from the tile centre onto the die's reading face.
pub fn on_reading_face(content: El, sides: usize, plant: f32, tile: f32) -> El {
    let (dx, dy) = reading_offset(sides, plant, tile);
    content.offset(dx, dy)
}

/// Rough face size as a share of the tile, so numbers fit on small faces (the d20's
/// reading triangle is far smaller than a cube's front).
pub fn reading_scale(sides: usize) -> f32 {
    match Family::of(sides) {
        Family::Coin => 1.0,
        Family::D4 => 0.78,
        Family::D6 => 0.95,
        Family::D8 => 0.8,
        Family::D10 => 0.62,
        Family::D12 => 0.95,
        Family::D20 => 0.78,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn faces_read_the_way_the_engine_states_them() {
        assert_eq!(FaceContent::from_value(&json!(7)), FaceContent::Number(7));
        assert_eq!(FaceContent::from_value(&json!("+")), FaceContent::Fate(1));
        assert_eq!(FaceContent::from_value(&json!("-")), FaceContent::Fate(-1));
        assert_eq!(FaceContent::from_value(&json!("blank")), FaceContent::Blank);
        assert_eq!(FaceContent::from_value(&json!({})), FaceContent::Blank);
        assert_eq!(
            FaceContent::from_value(&json!({"Brawn": 0, "raw": 3})),
            FaceContent::Blank
        );
        assert_eq!(
            FaceContent::from_value(&json!({"Brawn": 2})),
            FaceContent::Marks(vec![("Brawn".into(), 2)])
        );
    }

    #[test]
    fn text_faces_print_and_mark_faces_draw() {
        assert_eq!(FaceContent::Number(20).text().as_deref(), Some("20"));
        assert_eq!(FaceContent::Fate(1).text().as_deref(), Some("+"));
        assert_eq!(FaceContent::Fate(-1).text().as_deref(), Some("\u{2212}"));
        assert!(
            FaceContent::Marks(vec![("Vision".into(), 1)])
                .text()
                .is_none()
        );
        assert!(FaceContent::Blank.text().is_none());
    }

    #[test]
    fn small_faces_get_smaller_numbers() {
        assert!(reading_scale(10) < reading_scale(6));
        assert_eq!(reading_scale(2), 1.0);
    }
}
