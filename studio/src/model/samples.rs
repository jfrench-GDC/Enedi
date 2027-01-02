//! The scenario and the rule set that a new shelf starts with.

use super::*;

pub(super) fn with_entries(mut chapters: Vec<Chapter>, placed: &[(&str, Entry)]) -> Vec<Chapter> {
    for (chapter_id, entry) in placed {
        if let Some(chapter) = chapters.iter_mut().find(|c| c.id == *chapter_id) {
            chapter.entries.push(entry.clone());
        }
    }
    chapters
}

/// Scenarios the shop sells that are not on this machine until bought.
pub fn shop_offer_scenarios() -> Vec<Scenario> {
    vec![vestry_lamp()]
}

pub fn shop_offer_scenario(id: &str) -> Option<Scenario> {
    shop_offer_scenarios()
        .into_iter()
        .find(|scene| scene.id == id)
}

pub(super) fn vestry_lamp() -> Scenario {
    Scenario {
        source_yaml: String::new(),
        source_journal: None,
        play: Default::default(),
        id: "vestry-lamp".into(),
        title: "Vestry Lamp".into(),
        ruleset: "ember-lite".into(),
        file: String::new(),
        description: "A sealed letter lies in the vestry, known to one person.".into(),
        setup: String::new(),
        voice: String::new(),
        credit: Credits::developed_by_enedi(),
        built_in: false,
        art: String::new(),
        starting: "vestry".into(),
        ending: String::new(),
        variant: String::new(),
        modules: Vec::new(),
        places: vec![Place {
            id: "vestry".into(),
            name: "Vestry".into(),
            description: "A quiet room off the nave. The letter is sealed in the desk.".into(),
            ..Default::default()
        }],
        people: vec![Person {
            id: "keeper".into(),
            name: "The keeper".into(),
            personality: "Knows the letter is there, and who it is for.".into(),
            place: "vestry".into(),
            ..Default::default()
        }],
        items: vec![Item {
            id: "sealed-letter".into(),
            name: "Sealed letter".into(),
            at: "vestry".into(),
            kind: "clue".into(),
            note: "The seal is unbroken.".into(),
            ..Default::default()
        }],
        facts: vec![Fact {
            id: "letter-seal".into(),
            text: "The seal is unbroken. Only the keeper knows who it names.".into(),
            gm_only: true,
            ..Default::default()
        }],
        aims: vec![Aim {
            name: "Learn who the letter names".into(),
            description: "Without opening it in front of the wrong person.".into(),
            when: "start".into(),
            ..Default::default()
        }],
        threats: Vec::new(),
        sheets: Vec::new(),
        reactions: Vec::new(),
    }
}

pub(super) fn card_struggle() -> Book {
    Book {
        id: "card-struggle".into(),
        name: "Card struggle".into(),
        family: "Written".into(),
        says: "Icons on cards, spent in a struggle.".into(),
        art: String::new(),
        credit: Credits::enedi(),
        runs: false,
        chapters: with_entries(
            empty_chapters(),
            &[(
                "scene",
                Entry {
                    id: "cards".into(),
                    kind: "card".into(),
                    title: "A card".into(),
                    text: "A card carries icons. A struggle spends them. The engine does not roll this yet.".into(),
                    runs: false,
                    locked: false,
                    details: EntryFields::default(),
                },
            )],
        ),
        screens: Screens::default(),
        component_catalog: Vec::new(),
        revision: String::new(),
        flags: Default::default(),
        built_in: false,
        mechanics: Default::default(),
        wait_lines: Default::default(),
        ruling_custom: false,
        ruling_sections: Vec::new(),
        kernels: None,
        runtime_status: "book_only".into(),
        kit: RulesKit::default(),
        world: serde_json::json!({}),
        characters: Vec::new(),
        forked_from: String::new(),
        character_library: serde_json::Value::Null,
        character: serde_json::Value::Null,
        creation: serde_json::Value::Null,
        procedures_origin: String::new(),
        procedures_revision: String::new(),
        procedures_intent: String::new(),
        advice: Vec::new(),
        cases: Vec::new(),
    }
}
