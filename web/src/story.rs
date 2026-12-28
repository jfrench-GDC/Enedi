//! Story log and narrative beat. Typewriter playback lives in the desk.

use serde_json::Value;

use crate::html::esc;

const PAGE_KINDS: &[&str] = &["read", "clock"];
const NARRATIVE_KINDS: &[&str] = &[
    "omen",
    "glance",
    "look",
    "examine",
    "read",
    "talk",
    "depart",
    "remain",
    "move",
    "take",
    "cure",
    "quorum_move",
    "kernel_action",
    "advance_turn",
    "objective",
    "victory",
    "rejection",
];

pub fn visible_entry(entry: &Value) -> bool {
    let role = entry.get("role").and_then(|v| v.as_str()).unwrap_or("");
    if role == "player" || role == "gm" || role == "npc" {
        return true;
    }
    if role != "system" {
        return false;
    }
    let text = entry.get("text").and_then(|v| v.as_str()).unwrap_or("");
    !text.starts_with("Campaign ")
        && !text.starts_with("Kept the example")
        && !text.starts_with("A new game begins")
        && !text.starts_with("Launched ")
}

fn is_narrative(entry: &Value) -> bool {
    let role = entry.get("role").and_then(|v| v.as_str()).unwrap_or("");
    if role == "gm" || role == "npc" {
        return true;
    }
    if role != "system" {
        return false;
    }
    let kind = entry
        .pointer("/meta/kind")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    kind != "roll_round" && NARRATIVE_KINDS.contains(&kind)
}

fn location_cut(entries: &[Value]) -> usize {
    let mut cut = 0;
    for (i, entry) in entries.iter().enumerate() {
        let kind = entry
            .pointer("/meta/kind")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if kind != "move" {
            continue;
        }
        if entry.pointer("/meta/ok").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        cut = i;
    }
    cut
}

/// The words for a game that has ended, or nothing while it goes on.
pub fn ending(state: &Value) -> &'static str {
    let quorum = |key: &str| state.pointer(&format!("/quorum/{key}")) == Some(&Value::Bool(true));
    let dead = state.pointer("/pc/dead") == Some(&Value::Bool(true));
    match state.get("status").and_then(Value::as_str) {
        Some("won") => "won",
        Some("lost") => "lost",
        Some("ended") => "ended",
        _ if quorum("locked") => "won",
        _ if quorum("failed") || dead => "lost",
        _ => "",
    }
}

/// The line that closes the story for everyone at the table.
pub fn ending_html(state: &Value) -> String {
    let words = match ending(state) {
        "won" => "Case closed",
        "lost" | "ended" => "The game is over",
        _ => return String::new(),
    };
    let kind = ending(state);
    format!(
        r#"<div class="callout {kind}" role="status"><div class="verb">The end</div><div class="item">{words}</div></div>"#
    )
}

fn narrative_beat(state: &Value, entries: &[Value]) -> Vec<Value> {
    let here = entries[location_cut(entries)..].to_vec();
    if !ending(state).is_empty() {
        return here
            .into_iter()
            .filter(|entry| {
                let role = entry.get("role").and_then(|v| v.as_str()).unwrap_or("");
                role == "player" || role == "gm" || role == "npc" || is_narrative(entry)
            })
            .collect();
    }
    let mut from = 0;
    for (i, entry) in here.iter().enumerate().rev() {
        if entry.get("role").and_then(|v| v.as_str()) == Some("player") {
            from = i;
            break;
        }
    }
    let slice = &here[from..];
    let you = slice
        .first()
        .filter(|entry| entry.get("role").and_then(|v| v.as_str()) == Some("player"));
    let replies: Vec<Value> = slice
        .iter()
        .filter(|entry| is_narrative(entry))
        .cloned()
        .collect();
    if let Some(you) = you {
        let mut out = vec![you.clone()];
        out.extend(replies.into_iter().rev().take(2).rev());
        out
    } else {
        replies.into_iter().rev().take(2).rev().collect()
    }
}

fn prose(text: &str) -> String {
    let mut t = text.to_string();
    if let Some((_, rest)) = t.rsplit_once("</think>") {
        t = rest.to_string();
    }
    t = t.replace("<think>", "").replace("</think>", "");
    t = t.replace("**", "").replace('*', "");
    t.replace("\n\n\n", "\n\n").trim().to_string()
}

fn paragraphs(text: &str) -> Vec<String> {
    prose(text)
        .split("\n\n")
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|part| !part.is_empty())
        .collect()
}

fn story_paragraphs(text: &str) -> String {
    paragraphs(text)
        .into_iter()
        .map(|part| format!("<p>{}</p>", esc(&part)))
        .collect()
}

fn document_html(title: &str, body: &str) -> String {
    let raw = body.trim();
    if raw.is_empty() {
        return String::new();
    }
    let paras = raw
        .split("\n\n")
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|part| !part.is_empty())
        .map(|part| format!("<p>{}</p>", esc(&part)))
        .collect::<String>();
    format!(
        "<aside class=\"document\" aria-label=\"{}\"><div class=\"document-title\">{}</div><div class=\"document-body\">{paras}</div></aside>",
        esc(title),
        esc(title)
    )
}

fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split_whitespace()
        .filter(|word| !word.eq_ignore_ascii_case("the"))
        .collect();
    words
        .iter()
        .filter_map(|word| word.chars().find(|ch| ch.is_alphabetic()))
        .take(2)
        .map(|ch| ch.to_ascii_uppercase())
        .collect()
}

fn bubble_html(who: &str, text: &str, mine: bool) -> String {
    format!(
        "<div class=\"bubble{}\"><div class=\"mono\" aria-hidden=\"true\">{}</div><div class=\"bubble-body\"><div class=\"who\">{}</div><p class=\"line\">{}</p></div></div>",
        if mine { " mine" } else { "" },
        esc(&initials(who)),
        esc(who),
        esc(text)
    )
}

fn entry_body(entry: &Value) -> Option<(String, String)> {
    let role = entry.get("role").and_then(|v| v.as_str()).unwrap_or("");
    let text = entry.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let kind = entry
        .pointer("/meta/kind")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let mut prose_html = String::new();
    let mut said = String::new();
    if role == "player" {
        said = bubble_html("You", text, true);
    } else if role == "gm" || role == "npc" || (role == "system" && kind == "talk") {
        if role == "gm" && PAGE_KINDS.contains(&kind) {
            if kind == "read" {
                let page = entry
                    .get("page")
                    .and_then(|v| v.as_str())
                    .or_else(|| entry.pointer("/meta/text").and_then(|v| v.as_str()))
                    .or_else(|| entry.pointer("/meta/note").and_then(|v| v.as_str()))
                    .unwrap_or("");
                let title = entry
                    .get("page_name")
                    .and_then(|v| v.as_str())
                    .or_else(|| entry.pointer("/meta/name").and_then(|v| v.as_str()))
                    .unwrap_or("Document");
                if !page.trim().is_empty() {
                    prose_html.push_str(&document_html(title, page));
                }
                prose_html.push_str(&story_paragraphs(text));
            } else {
                prose_html = story_paragraphs(text);
            }
        } else if role == "npc" {
            let who = entry
                .get("who")
                .and_then(|v| v.as_str())
                .or_else(|| entry.pointer("/meta/who").and_then(|v| v.as_str()))
                .unwrap_or("Someone");
            if !text.trim().is_empty() {
                said = bubble_html(who, text, false);
            }
        } else {
            prose_html = story_paragraphs(text);
        }
    } else if kind == "omen" && !text.is_empty() {
        prose_html = format!("<p class=\"omen-line\">{}</p>", esc(text));
    } else if !text.is_empty() {
        prose_html = format!("<p class=\"engine\">{}</p>", esc(text));
    }
    if prose_html.is_empty() && said.is_empty() {
        None
    } else {
        Some((prose_html, said))
    }
}

pub fn entry_type_key(entry: &Value, idx: usize) -> String {
    let text: String = entry
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(64)
        .collect();
    let page: String = entry
        .get("page")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(48)
        .collect();
    format!(
        "{idx}:{}:{text}:{page}",
        entry.get("role").and_then(|v| v.as_str()).unwrap_or("")
    )
}

pub fn scene_html(state: &Value, mode: &str) -> String {
    let all: Vec<Value> = state
        .get("transcript")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(visible_entry)
        .collect();
    let log = mode == "log";
    let shown = if log {
        all.clone()
    } else {
        narrative_beat(state, &all)
    };
    let pressed = |want: &str| if mode == want { "true" } else { "false" };
    let mut html = format!(
        "<div class=\"story-switch\" role=\"group\" aria-label=\"Story\">\
         <button type=\"button\" id=\"mode-narrative\" aria-pressed=\"{}\">Narrative</button>\
         <button type=\"button\" id=\"mode-log\" aria-pressed=\"{}\">Log</button></div><div class=\"read\">",
        pressed("narrative"),
        pressed("log")
    );
    let started = all.iter().any(|entry| {
        let role = entry.get("role").and_then(|v| v.as_str()).unwrap_or("");
        role == "player" || role == "gm" || is_narrative(entry)
    });
    if log || !started {
        let intro = paragraphs(state.get("intro").and_then(|v| v.as_str()).unwrap_or(""))
            .into_iter()
            .map(|part| format!("<p class=\"intro\">{}</p>", esc(&part)))
            .collect::<String>();
        html.push_str(&format!(
            "<div class=\"narrative\" data-type-key=\"intro\" data-type-pace=\"instant\">{intro}</div>"
        ));
    }
    if shown.is_empty()
        && state.pointer("/scene/captain").and_then(|v| v.as_str()) == Some("escaped")
    {
        html.push_str(
            "<div class=\"narrative\" data-type-key=\"escaped\" data-type-pace=\"story\"><p>The boat is underway. The dock is behind you.</p></div>",
        );
    }
    for entry in &shown {
        let idx = all.iter().position(|row| row == entry).unwrap_or(0);
        let Some((prose_html, said)) = entry_body(entry) else {
            continue;
        };
        let pace = if entry.get("role").and_then(|v| v.as_str()) == Some("player") {
            "instant"
        } else {
            "story"
        };
        html.push_str(&format!(
            "<article class=\"turn\" data-type-key=\"{}\" data-type-pace=\"{pace}\"><div class=\"narrative\">{prose_html}</div><div class=\"dialogue\">{said}</div></article>",
            esc(&entry_type_key(entry, idx))
        ));
    }
    html.push_str("</div>");
    html
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn campaign_lines_stay_out_of_the_story() {
        assert!(!visible_entry(
            &json!({"role": "system", "text": "Campaign started"})
        ));
        assert!(visible_entry(
            &json!({"role": "gm", "text": "The dock is wet."})
        ));
    }

    #[test]
    fn a_game_that_has_ended_says_so() {
        assert_eq!(ending_html(&json!({"status": "active"})), "");
        let won = json!({"status": "won"});
        assert!(ending_html(&won).contains("Case closed"));
        let lost = json!({"status": "active", "quorum": {"failed": true}});
        assert!(ending_html(&lost).contains("The game is over"));
    }

    #[test]
    fn narrative_keeps_the_last_player_line() {
        let state = json!({
            "transcript": [
                {"role": "player", "text": "I look around."},
                {"role": "gm", "text": "The lantern gutters.", "meta": {"kind": "look"}},
                {"role": "system", "text": "A roll.", "meta": {"kind": "roll_round"}}
            ]
        });
        let html = scene_html(&state, "narrative");
        assert!(html.contains("I look around."));
        assert!(html.contains("The lantern gutters."));
        assert!(!html.contains("A roll."));
    }

    #[test]
    fn narrative_shows_a_refused_warrant() {
        let state = json!({
            "transcript": [
                {"role": "player", "text": "I lodge a warrant:"},
                {"role": "system", "text": "The warrant needs text.", "meta": {"kind": "rejection"}}
            ]
        });
        let html = scene_html(&state, "narrative");
        assert!(html.contains("I lodge a warrant:"), "{html}");
        assert!(
            html.contains("The warrant needs text."),
            "a refused Lodge must stay visible in the narrative: {html}"
        );
    }
}
