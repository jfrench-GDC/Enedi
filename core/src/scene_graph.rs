//! A written table as a knowledge graph, and what each person in it can reach.
//!
//! The places, people, things and facts of the scenario are the nodes. What
//! play has found, moved, taken and told are the edges. The walk itself is
//! [`graph_mirror::evidence_of_campaign`], the same one a built-in game uses, so
//! the AI GM is held to one rule everywhere: a line may name only what its
//! knower reaches. Every player's reach bounds the scene. A person's own reach
//! bounds what that person says.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use crate::graph_mirror;
use crate::provider::phrase_in_sentence;
use crate::scenario_play::{self, document};

/// The table's graph, and who sits at it.
pub struct SceneGraph {
    graph: Value,
    here: String,
    seats: Vec<String>,
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

fn rows<'a>(row: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    row[key].as_array().into_iter().flatten()
}

fn feature_node(place: &str, feature: &str) -> String {
    format!("{place}#{feature}")
}

/// A note an author wrote as one line, a list, or a name with a line each.
pub(crate) fn notes(value: &Value) -> Vec<String> {
    let lines: Vec<String> = match value {
        Value::String(words) => vec![words.trim().to_string()],
        Value::Array(rows) => rows.iter().flat_map(notes).collect(),
        Value::Object(rows) => rows
            .iter()
            .map(|(name, row)| format!("{name}: {}", notes(row).join("; ")))
            .collect(),
        _ => Vec::new(),
    };
    lines.into_iter().filter(|line| !line.is_empty()).collect()
}

impl SceneGraph {
    pub fn of(campaign: &Value) -> Self {
        let doc = document(campaign);
        let here = text(campaign, "current_location").to_string();
        let seats = scenario_play::seats(campaign);
        let progress = &campaign["progress"];
        let mut nodes = Map::new();
        let mut edges = Vec::new();
        let mut node = |id: &str, kind: &str, name: &str, data: Value| {
            if !id.is_empty() {
                nodes.insert(
                    id.into(),
                    json!({"id": id, "kind": kind, "name": name, "data": data}),
                );
            }
        };
        let edge = |from: &str, to: &str, relation: &str| json!({"src": from, "dst": to, "relation": relation});

        for place in rows(doc, "locations") {
            let id = text(place, "id");
            node(id, "location", text(place, "name"), json!({}));
            for feature in rows(place, "features") {
                let own = feature_node(id, text(feature, "id"));
                node(
                    &own,
                    "feature",
                    text(feature, "name"),
                    json!({"hidden": feature["hidden"] == true}),
                );
                edges.push(edge(id, &own, "has_feature"));
            }
        }
        for person in rows(doc, "npcs") {
            // Someone the players have not noticed is not in the scene for anybody.
            let place = match person["hidden"] == true {
                true => "",
                false => scenario_play::stands(campaign, person),
            };
            node(
                text(person, "id"),
                "npc",
                text(person, "name"),
                json!({"location": place, "knowledge": notes(&person["knowledge"])}),
            );
        }
        let foes = scenario_play::foes_at(campaign, &here);
        for (foe, beaten) in &foes {
            if foe["hidden"] != true {
                node(
                    text(foe, "id"),
                    "enemy",
                    text(foe, "name"),
                    json!({"location": here, "hp": if *beaten { 0 } else { 1 }}),
                );
            }
        }
        for item in rows(doc, "items") {
            let id = text(item, "id");
            node(id, "object", text(item, "name"), json!({}));
            match progress["held"][id].as_str() {
                Some(holder) => edges.push(edge(holder, id, "holds")),
                None => {
                    let at = [text(item, "at"), text(item, "location")];
                    if let Some(at) = at.into_iter().find(|at| !at.is_empty()) {
                        edges.push(edge(id, at, "located_at"));
                    }
                }
            }
            let owner = text(item, "held_by");
            if !owner.is_empty() {
                edges.push(edge(owner, id, "holds"));
            }
        }
        for seat in &seats {
            let list = |key: &str| progress[key][seat.as_str()].clone();
            let found: Vec<Value> = rows(progress.get("found").unwrap_or(&Value::Null), seat)
                .cloned()
                .collect();
            let noticed: Vec<&str> = rows(doc, "items")
                .filter(|item| {
                    [text(item, "at"), text(item, "location")].contains(&here.as_str())
                        && scenario_play::item_noticed(campaign, item, seat)
                })
                .map(|item| text(item, "id"))
                .collect();
            let name = rows(doc, "party")
                .find(|row| row["id"] == seat.as_str())
                .map_or("", |row| text(row, "name"));
            let scene = json!({"features": found, "revealed": noticed, "threat": !foes.is_empty()});
            node(
                seat,
                "pc",
                if name.is_empty() { seat } else { name },
                json!({"known_places": list("known_places"), "scenes": {here.as_str(): scene}}),
            );
        }
        Self {
            graph: json!({
                "current_location": here,
                "entities": nodes,
                "edges": edges,
                "facts": campaign.get("facts").cloned().unwrap_or(json!([])),
            }),
            here,
            seats,
        }
    }

    /// Every node one person reaches: where they stand, who and what is in
    /// sight, and what they have learned.
    pub fn reach(&self, knower: &str) -> BTreeSet<String> {
        graph_mirror::evidence_of_campaign(&self.graph, knower)
            .into_iter()
            .collect()
    }

    /// What every player reaches, which is all a line read to the table may use.
    pub fn scene(&self) -> BTreeSet<String> {
        let mut seats = self.seats.iter().map(|seat| self.reach(seat));
        let first = seats.next().unwrap_or_default();
        seats.fold(first, |open, other| {
            open.intersection(&other).cloned().collect()
        })
    }

    pub fn feature(&self, id: &str) -> String {
        feature_node(&self.here, id)
    }

    pub fn name(&self, id: &str) -> &str {
        text(&self.graph["entities"][id], "name")
    }

    /// Whether this is someone in the story who is here now.
    pub fn stands_here(&self, person: &str) -> bool {
        let row = &self.graph["entities"][person];
        row["kind"] == "npc" && !self.here.is_empty() && row["data"]["location"] == *self.here
    }

    /// Everyone in the story, wherever they are.
    pub fn people(&self) -> Vec<&str> {
        let nodes = self.graph["entities"].as_object().into_iter().flatten();
        nodes
            .filter(|(_, row)| row["kind"] == "npc")
            .map(|(id, _)| id.as_str())
            .collect()
    }

    /// All that one person may tell: what the author gave them, and the facts
    /// they have been taught.
    pub fn may_say(&self, person: &str) -> Vec<String> {
        let mut out = notes(&self.graph["entities"][person]["data"]["knowledge"]);
        let reached = self.reach(person);
        for fact in rows(&self.graph, "facts") {
            let told = text(fact, "text");
            if reached.contains(text(fact, "id")) && !told.is_empty() {
                out.push(told.to_string());
            }
        }
        out
    }

    /// Runs of words from what other people know and this one does not.
    /// `own` is everything this person was given, in lower case.
    fn secrets_from(&self, person: &str, own: &str) -> Vec<String> {
        let reached = self.reach(person);
        let others = self
            .people()
            .into_iter()
            .filter(|other| *other != person)
            .flat_map(|other| self.may_say(other));
        let unlearned = rows(&self.graph, "facts")
            .filter(|fact| !reached.contains(text(fact, "id")))
            .map(|fact| text(fact, "text").to_string());
        others
            .chain(unlearned)
            .flat_map(|line| spans(&line))
            .filter(|span| !own.contains(span.as_str()))
            .collect()
    }

    /// `words` as a reply may be read out when `person` answers, or when nobody
    /// does. `told` is all that the model was given. What it could not know goes:
    /// a name nobody has said, another person's secret, and a line spoken by
    /// anyone but the one who was asked. So does someone who is somewhere else,
    /// and what the players have just `read`.
    pub fn grounded(&self, words: &str, person: Option<&str>, told: &str, read: &str) -> String {
        let told = told.to_lowercase();
        let secrets = person.map_or(Vec::new(), |person| self.secrets_from(person, &told));
        let silent: Vec<&str> = self
            .people()
            .into_iter()
            .filter(|other| Some(*other) != person)
            .chain(self.seats.iter().map(String::as_str))
            .map(|id| self.name(id))
            .filter(|name| !name.is_empty())
            .collect();
        let absent: Vec<&str> = self
            .people()
            .into_iter()
            .filter(|other| !self.stands_here(other))
            .map(|id| self.name(id))
            .filter(|name| !name.is_empty())
            .collect();
        let already = plain(read);
        let read: Vec<String> = sentences(read).iter().map(|row| plain(row)).collect();
        let lines: Vec<String> = words
            .lines()
            .filter(|line| !silent.iter().any(|name| speaks(line, name)))
            .map(|line| {
                let mut quoted = false;
                let mut kept = String::new();
                // Whether a speech is still open in what is kept so far.
                let mut open = false;
                for sentence in &sentences(line) {
                    let before = quoted;
                    let stays = {
                        let (narrated, speech) = parted(sentence, &mut quoted);
                        let speech = plain(&speech);
                        let words = plain(sentence);
                        // One word alone, such as "Yes", may be said again.
                        let again = (words.contains(' ') && read.contains(&words))
                            || (speech.matches(' ').count() > 1 && already.contains(&speech));
                        !again
                            && !absent.iter().any(|name| is_shown(&narrated, name))
                            && !secrets
                                .iter()
                                .any(|span| phrase_in_sentence(sentence, span))
                            && !invents_a_name(sentence, &told)
                    };
                    if !stays {
                        continue;
                    }
                    // A cut sentence may have held the mark that ends a speech,
                    // or the one that begins it.
                    match (open, before) {
                        (true, false) => {
                            kept.truncate(kept.trim_end().len());
                            kept.push('"');
                            kept.push_str(sentence);
                        }
                        (false, true) => {
                            kept.push_str(" \"");
                            kept.push_str(sentence.trim_start());
                        }
                        _ => kept.push_str(sentence),
                    }
                    open = quoted;
                }
                closed(kept.trim())
            })
            .collect();
        let speaker = person.map(|person| self.name(person));
        let mut out = lines
            .iter()
            .map(|line| speaker.map_or(line.as_str(), |name| unquoted(line, name)))
            .collect::<Vec<_>>()
            .join("\n");
        while out.contains("\n\n\n") {
            out = out.replace("\n\n\n", "\n\n");
        }
        out.trim().to_string()
    }
}

/// The sentences of a line, each with the quotation mark that closes it.
fn sentences(line: &str) -> Vec<String> {
    const SHORT: &[&str] = &["Mr", "Mrs", "Ms", "Dr", "St"];
    let mut out = Vec::new();
    let mut now = String::new();
    let mut quoted = false;
    let mut rest = line.chars().peekable();
    while let Some(c) = rest.next() {
        now.push(c);
        quoted ^= c == '"';
        if !matches!(c, '.' | '!' | '?' | '…') {
            continue;
        }
        let word = now.trim_end_matches('.').rsplit(' ').next().unwrap_or("");
        if c == '.' && SHORT.contains(&word) {
            continue;
        }
        while let Some(more) = rest.next_if(|next| {
            matches!(next, '.' | '!' | '?' | '…' | '”' | '’' | ')') || (*next == '"' && quoted)
        }) {
            quoted ^= more == '"';
            now.push(more);
        }
        out.push(std::mem::take(&mut now));
    }
    if !now.trim().is_empty() {
        out.push(now);
    }
    out
}

/// The words of a sentence, for telling whether two are the same.
fn plain(sentence: &str) -> String {
    sentence
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A sentence's own words, and the words that someone speaks in it. `quoted`
/// says whether a speech is still open, from one sentence of a line to the next.
fn parted(sentence: &str, quoted: &mut bool) -> (String, String) {
    let (mut narrated, mut speech) = (String::new(), String::new());
    for c in sentence.chars() {
        match c {
            '"' => *quoted = !*quoted,
            '“' => *quoted = true,
            '”' => *quoted = false,
            _ if *quoted => speech.push(c),
            _ => narrated.push(c),
        }
    }
    (narrated, speech)
}

/// A line that is all in quotation marks and tells of its own speaker is
/// narration, which a small model sometimes writes as speech.
fn unquoted<'a>(line: &'a str, name: &str) -> &'a str {
    let last = name.split_whitespace().last().unwrap_or(name);
    let inside = line
        .strip_prefix('"')
        .and_then(|line| line.strip_suffix('"'))
        .filter(|inside| !inside.contains('"') && inside.starts_with(last));
    inside.unwrap_or(line)
}

/// Whether narration shows a person, rather than something of theirs: "Maren
/// waits", but not "Maren's cottage".
fn is_shown(narrated: &str, name: &str) -> bool {
    let last = name.split_whitespace().last().unwrap_or(name);
    // "Halven is not here" shows nobody.
    let away = ["not here", "isn't here", "nowhere", "elsewhere"];
    if away.iter().any(|words| narrated.contains(words)) {
        return false;
    }
    narrated
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .any(|word| word == last)
}

/// Whether a line of the reply is this person's speech, after their name and a colon.
fn speaks(line: &str, name: &str) -> bool {
    let line = line.trim_start_matches(|c: char| !c.is_alphanumeric());
    line.split_once(':').is_some_and(|(who, _)| {
        let who = who.trim().to_lowercase();
        let name = name.to_lowercase();
        who == name || name.split_whitespace().last() == Some(who.as_str())
    })
}

/// A line that lost a sentence, with its quotation mark put back. Nothing is
/// left of a line that has no words.
fn closed(line: &str) -> String {
    let said = line.rsplit_once('"').map_or(line, |(_, said)| said);
    let odd = line.matches('"').count() % 2 == 1;
    if odd && !said.chars().any(char::is_alphanumeric) {
        let before = line[..line.len() - said.len() - 1].trim_end();
        let bare = before.ends_with(':') || !before.chars().any(char::is_alphanumeric);
        return if bare { String::new() } else { before.into() };
    }
    match odd {
        true => format!("{line}\""),
        false => line.into(),
    }
}

/// Runs of four words in a line, which are enough to tell a secret by. A run of
/// small words is in every sentence, so it tells nothing.
fn spans(line: &str) -> Vec<String> {
    let line = line.to_lowercase();
    let words: Vec<&str> = line
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .collect();
    words
        .windows(4)
        .filter(|run| run.iter().filter(|word| word.len() > 3).count() > 1)
        .map(|run| run.join(" "))
        .collect()
}

/// Whether a sentence names someone or something that `told` does not. The first
/// word of a sentence has a capital for no reason of its own, so it is not read.
fn invents_a_name(sentence: &str, told: &str) -> bool {
    let mut opening = true;
    // "the Drift—just one mark" is five words, not four.
    let sentence = sentence.replace('—', " — ");
    for word in sentence.split_whitespace() {
        let quoted = word.starts_with(['"', '“', '‘', '\'', '(']);
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
        let base = bare
            .split(['\'', '’'])
            .next()
            .unwrap_or(bare)
            .to_lowercase();
        let name = bare.chars().next().is_some_and(char::is_uppercase)
            && base.chars().count() > 2
            && !opening
            && !quoted;
        if name && !told.contains(&base) {
            return true;
        }
        opening = word.ends_with(['.', '!', '?', ':', '…', '—', '"', '”']);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn village() -> Value {
        let scenario = json!({
            "locations": [
                {"id": "square", "name": "The Square", "exits": ["bridge"],
                 "features": [{"id": "well", "name": "The Well"},
                              {"id": "door", "name": "A Low Door", "hidden": true}]},
                {"id": "bridge", "name": "The Bridge"}],
            "npcs": [
                {"id": "maren", "name": "Old Maren", "location": "square",
                 "knowledge": ["the cold began three nights ago"]},
                {"id": "wren", "name": "Wren", "location": "bridge",
                 "knowledge": ["a warm stone can drive the guardian back"]}],
            "items": [{"id": "key", "name": "A Key", "at": "square", "feature": "door"}],
            "encounters": [{"id": "wolves", "location": "square",
                            "enemies": [{"id": "wolf", "name": "A Wolf"}]}],
            "party": [{"id": "ada", "name": "Ada"}, {"id": "bram", "name": "Bram"}]});
        json!({
            "current_location": "square", "seats": ["ada", "bram"], "scenario": scenario,
            "facts": [{"id": "oath", "text": "The guard swore an oath at the shrine.",
                       "known_by": ["ada"]}],
            "progress": {"found": {"ada": ["door"], "bram": []}, "held": {}, "moved": {},
                         "known_places": {"ada": ["square"], "bram": ["square"]}}})
    }

    #[test]
    fn the_scene_holds_what_every_player_reaches() {
        let graph = SceneGraph::of(&village());
        let scene = graph.scene();
        for open in ["square", "square#well", "maren", "wolf", "ada", "bram"] {
            assert!(scene.contains(open), "{open}: {scene:?}");
        }
        for shut in ["square#door", "key", "wren", "bridge", "oath"] {
            assert!(!scene.contains(shut), "{shut}: {scene:?}");
        }
        assert!(graph.reach("ada").contains("oath"));
        assert!(graph.reach("ada").contains("key"));
    }

    #[test]
    fn a_person_says_only_what_they_know() {
        let graph = SceneGraph::of(&village());
        assert_eq!(graph.may_say("maren"), ["the cold began three nights ago"]);
        let told = "Old Maren. The cold began three nights ago. Ada. Bram. The Square.";
        let words = "Maren: \"The cold began three nights ago. A warm stone can drive the \
                     guardian back. Ask Captain Holt.\"\nWren: \"I am here too.\"\nAda: \"Thank you.\"\nShe nods.";
        assert_eq!(
            graph.grounded(words, Some("maren"), told, ""),
            "Maren: \"The cold began three nights ago.\"\nShe nods."
        );
        // Nobody was asked, so nobody answers.
        assert_eq!(
            graph.grounded("Smoke drifts.\nMaren: \"Go home.\"", None, told, ""),
            "Smoke drifts."
        );
    }

    #[test]
    fn a_reply_shows_nobody_from_elsewhere_and_repeats_nothing() {
        let graph = SceneGraph::of(&village());
        let told = "Old Maren. Ask Wren, at the bridge. Wren's cloak.";
        let said = |words: &str, read: &str| graph.grounded(words, Some("maren"), told, read);
        // Wren may be spoken of, and may own things. She may not be shown.
        let words = "Maren looks up. \"Wren is at the bridge.\" Wren sits by the well. Wren's \
                     cloak lies here.";
        assert_eq!(
            said(words, ""),
            "Maren looks up. \"Wren is at the bridge.\" Wren's cloak lies here."
        );
        assert_eq!(
            said(
                "\"Three nights now,\" Maren says. \"Ask Wren.\" Maren looks away.",
                "\"Three nights now,\" Maren says. \"Ask Wren.\""
            ),
            "Maren looks away."
        );
        assert_eq!(
            said("\"Three nights now,\" she repeats.", "Three nights now."),
            ""
        );
        assert!(!invents_a_name(
            "You feel the Drift—just one mark.",
            "drift 1 of 6"
        ));
        assert_eq!(
            sentences("Mr. Knott nods. \"Go... now!\" He sits."),
            ["Mr. Knott nods.", " \"Go...", " now!\"", " He sits."]
        );
    }

    #[test]
    fn a_cut_leaves_speech_and_telling_apart() {
        let graph = SceneGraph::of(&village());
        let said = |words: &str| graph.grounded(words, Some("maren"), "maren", "Take it.");
        assert_eq!(
            said("\"You have the stone. Take it.\" She steps aside."),
            "\"You have the stone.\" She steps aside."
        );
        assert_eq!(
            said("She nods. \"Take it. Keep it warm.\" She waits."),
            "She nods. \"Keep it warm.\" She waits."
        );
        assert_eq!(
            said("Wren is not here, and you cannot see her."),
            "Wren is not here, and you cannot see her."
        );
    }

    #[test]
    fn someone_who_left_is_not_here() {
        let mut campaign = village();
        assert!(SceneGraph::of(&campaign).stands_here("maren"));
        campaign["progress"]["moved"]["maren"] = json!("");
        assert!(!SceneGraph::of(&campaign).stands_here("maren"));
    }
}
