//! What a place sounds like: its bed, what plays over it, its music and its footsteps.

use serde_json::{json, Value};

fn word(value: &Value) -> String {
    value.as_str().unwrap_or("").trim().to_string()
}

/// Put a place's sounds on the card the desk plays them from. `find` gives a file's
/// address, or nothing when the scenario has no such file.
pub(crate) fn play(card: &mut Value, place: &Value, find: &dyn Fn(&str) -> String) {
    let gain = |value: &Value, other: f64| value.as_f64().unwrap_or(other);
    let bed_gain = gain(&place["ambience_gain"], 0.82);
    let mut layers: Vec<Value> = Vec::new();
    let mut add = |name: String, gain: f64| {
        let url = find(&name);
        if !url.is_empty() && !layers.iter().any(|row| row["url"] == url.as_str()) {
            layers.push(json!({"url": url, "file": name, "gain": gain}));
        }
    };
    add(word(&place["ambience"]), bed_gain);
    for row in place["ambience_layers"].as_array().into_iter().flatten() {
        if row.is_object() {
            let file = [&row["file"], &row["name"]].map(word);
            let file = file.into_iter().find(|file| !file.is_empty());
            add(file.unwrap_or_default(), gain(&row["gain"], 0.32));
        } else {
            add(word(row), 0.32);
        }
    }
    let step: String = word(&place["surface"])
        .to_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let step = if step.is_empty() {
        step
    } else {
        find(&format!("footsteps-{step}.mp3"))
    };
    let file = |key: &str| place[key].as_str().unwrap_or("");
    for (key, value) in [
        ("ambience", json!(find(file("ambience")))),
        ("ambience_file", json!(file("ambience"))),
        ("ambience_gain", json!(bed_gain)),
        ("ambience_layers", json!(layers)),
        ("music", json!(find(file("music")))),
        ("music_file", json!(file("music"))),
        ("music_gain", json!(gain(&place["music_gain"], 0.55))),
        ("surface", json!(file("surface"))),
        ("footsteps", json!(step)),
    ] {
        card[key] = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_plays_only_the_sounds_the_scenario_has() {
        let place = json!({"ambience": "rain.mp3", "surface": "Wet stone",
            "ambience_layers": ["gulls.mp3", {"file": "bell.mp3", "gain": 0.1}, "lost.mp3"]});
        let find = |name: &str| match name {
            "" | "lost.mp3" => String::new(),
            name => format!("/media/{name}"),
        };
        let mut card = json!({"id": "quay"});
        play(&mut card, &place, &find);
        assert_eq!(card["ambience"], "/media/rain.mp3");
        let layers: Vec<_> = card["ambience_layers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| (row["file"].as_str().unwrap(), row["gain"].as_f64().unwrap()))
            .collect();
        assert_eq!(
            layers,
            [("rain.mp3", 0.82), ("gulls.mp3", 0.32), ("bell.mp3", 0.1)]
        );
        assert_eq!(card["footsteps"], "/media/footsteps-wetstone.mp3");
        assert_eq!(card["music"], "");
    }
}
