//! What an author sees beside a character sheet: what the AI GM would be given
//! about that person if a player spoke to them where they are usually found.
//!
//! It reads the same graph that play does, from a table on which nothing has
//! happened yet.

use serde_json::{json, Value};

use crate::scenario_play;
use crate::scene_graph::{unlinked, Familiar, SceneGraph};

/// One heading of the panel, and what stands under it.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// The players and whoever else is there, and how they look.
    Sees(Vec<String>),
    /// Voice and habits.
    Talks(Vec<String>),
    /// The people and places that they may speak of.
    MayName(Vec<String>),
    /// What they have to say, true or not.
    MaySay(Vec<String>),
    /// What they do not bring up.
    KeepsBack(Vec<String>),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Brief {
    pub parts: Vec<Part>,
    /// The places they know from the map alone: the id, and whether it is their home.
    pub mapped: Vec<(String, bool)>,
    /// Lines of loose notes that name somebody who has no row on the sheet.
    pub unlinked: Vec<(String, Vec<String>)>,
}

pub fn brief(document: &Value, person: &str) -> Brief {
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
    let list = |key: &str| document[key].as_array().into_iter().flatten();
    let Some(row) = list("npcs").find(|row| row["id"] == person) else {
        return Brief::default();
    };
    let home = text(row, "location");
    let seats: Vec<String> = list("party").map(|row| text(row, "id")).collect();
    let mut table = json!({
        "id": "sheet", "scenario": document, "current_location": home, "seats": seats,
        "facts": document["facts"], "locations": document["locations"],
        "progress": scenario_play::start(document, &seats),
    });
    scenario_play::begin(&mut table);
    let graph = SceneGraph::of(&table);

    let named = |id: &str| graph.name(id).to_string();
    let mut sees: Vec<String> = Vec::new();
    let others = graph
        .people()
        .into_iter()
        .filter(|id| graph.stands_here(id));
    let others = others.map(str::to_string);
    for id in seats.iter().cloned().chain(others) {
        if id != person {
            sees.push(match graph.appearance(&id) {
                looks if looks.is_empty() => named(&id),
                looks => format!("{}: {looks}", named(&id)),
            });
        }
    }
    let behind = graph.sees_behind(person).into_iter();
    sees.extend(behind.map(|(thing, note)| match note.is_empty() {
        true => thing,
        false => format!("{thing}: {note}"),
    }));

    let mut talks = graph.notes_of(person, "voice");
    talks.extend(graph.notes_of(person, "mannerisms"));

    let people = graph.people_known(person).into_iter();
    let people: Vec<String> = people.map(|known| known.name).collect();
    let places = graph.places_known(person);
    let spots: Vec<String> = places.iter().map(|(id, _)| named(id)).collect();
    let names = [people, spots].into_iter().filter(|list| !list.is_empty());

    let mut says = graph.may_say(person);
    says.extend(graph.notes_of(person, "false_beliefs"));
    says.extend(graph.notes_of(person, "ready_to_tell"));
    says.extend(graph.notes_of(person, "until_then"));

    let things = graph.things_known(person).into_iter();
    let mut keeps: Vec<String> = things
        .map(|(thing, how)| format!("{thing}: {how}"))
        .collect();
    let secrets = row["secrets"].as_array().into_iter().flatten();
    let told = graph.notes_of(person, "ready_to_tell");
    keeps.extend(
        secrets
            .map(|row| text(row, "text"))
            .filter(|words| !told.contains(words)),
    );

    let written = |id: &str| {
        let rows = row["known_places"].as_array().into_iter().flatten();
        rows.into_iter()
            .any(|known| known["place"] == id && known["how"].is_string())
    };
    Brief {
        parts: vec![
            Part::Sees(sees),
            Part::Talks(talks),
            Part::MayName(names.map(|list| list.join(", ")).collect()),
            Part::MaySay(says),
            Part::KeepsBack(keeps),
        ],
        mapped: places
            .into_iter()
            .filter(|(id, how)| {
                matches!(how, Familiar::Home | Familiar::Near)
                    && (*how == Familiar::Home || !written(id))
            })
            .map(|(id, how)| (id, how == Familiar::Home))
            .collect(),
        unlinked: unlinked(document, person),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_shows_what_play_would_give_and_keeps_secrets_apart() {
        let document = json!({
            "starting_location": "square",
            "party": [{"id": "pc", "name": "Vessa", "appearance": "Tall."}],
            "locations": [
                {"id": "cottage", "name": "The Cottage", "exits": ["square"]},
                {"id": "square", "name": "The Square", "exits": ["cottage"]},
                {"id": "hollow", "name": "The Hollow", "exits": []}],
            "npcs": [
                {"id": "wren", "name": "Wren", "location": "cottage", "voice": "Low and fast.",
                 "knowledge": ["the well is dry"], "false_beliefs": ["it cannot leave"],
                 "relationships": ["sister of Guard Halven"],
                 "known_places": [{"place": "square", "note": "too open"},
                                  {"place": "hollow", "how": "been"}],
                 "secrets": [{"text": "she ran"}],
                 "hidden_things": [{"name": "Frost", "where": "behind", "note": "spreading"}]},
                {"id": "halven", "name": "Guard Halven", "location": "hollow"},
                {"id": "maren", "name": "Maren", "location": "cottage"}],
        });
        let brief = brief(&document, "wren");
        let lines = |words: &[&str]| {
            words
                .iter()
                .map(|word| word.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            brief.parts,
            [
                Part::Sees(lines(&["Vessa: Tall", "Maren", "Frost: spreading"])),
                Part::Talks(lines(&["Low and fast."])),
                Part::MayName(lines(&[
                    "Guard Halven, Maren",
                    "The Cottage, The Square, The Hollow"
                ])),
                Part::MaySay(lines(&["the well is dry", "it cannot leave"])),
                Part::KeepsBack(lines(&["she ran"])),
            ]
        );
        assert_eq!(
            brief.mapped,
            [("cottage".to_string(), true), ("square".into(), false)]
        );
        assert_eq!(
            brief.unlinked,
            [(
                "sister of Guard Halven".to_string(),
                vec!["halven".to_string()]
            )]
        );
    }
}
