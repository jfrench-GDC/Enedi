//! The AI GM reads the live table, speaks only what every seat may hear, and
//! changes nothing the GM did not allow.

use enedi_core::gm_context::{context, grounded, prompt, prompt_to, proposal, Outcome};
use enedi_core::scenario_play::{apply, begin, learn, start, Authority};
use serde_json::{json, Value};

fn table() -> Value {
    let scenario = json!({
        "id": "harbour",
        "title": "The Harbour",
        "description": "A quiet port.",
        "voice": "Dry and patient.",
        "locations": [
            {"id": "quay", "name": "The Quay", "description": "Wet boards.", "exits": ["vault"],
             "features": [
                {"id": "crate", "name": "A crate", "text": "It holds rope."},
                {"id": "hatch", "name": "A hatch", "text": "HATCH-TEXT", "hidden": true}
             ]},
            {"id": "vault", "name": "The Vault", "exits": ["quay"]}
        ],
        "npcs": [
            {"id": "mara", "name": "Mara", "location": "quay", "personality": "Curt.", "knowledge": ["The tide is late."]},
            {"id": "spy", "name": "Old Finch", "location": "quay", "hidden": true, "personality": "SPY-NOTE"}
        ],
        "items": [{"id": "ledger", "name": "A ledger", "at": "quay", "feature": "crate"}],
        "objectives": [
            {"name": "Get below", "description": "Find a way in."},
            {"name": "Name the smuggler", "description": "AIM-SMUGGLER", "requires_fact": "smuggler"}
        ],
        "party": [{"id": "ada", "name": "Ada"}, {"id": "bram", "name": "Bram"}]
    });
    let seats = vec!["ada".to_string(), "bram".to_string()];
    let mut campaign = json!({
        "title": "The Harbour",
        "current_location": "quay",
        "seats": seats,
        "facts": [
            {"id": "bell", "text": "The bell rang twice.", "known_by": ["ada", "bram"]},
            {"id": "tide", "text": "The tide turns at nine.", "known_by": ["ada"]},
            {"id": "smuggler", "text": "Mara runs the smugglers.", "kind": "gm_secret"}
        ],
        "progress": start(&scenario, &seats),
        "scenario": scenario
    });
    begin(&mut campaign);
    campaign
}

fn said(campaign: &Value, narration: &str) -> String {
    proposal(
        campaign,
        &json!({"narration": narration, "actions": [], "error": null}),
    )
    .narration
}

#[test]
fn the_prompt_holds_the_live_table_and_only_what_every_seat_may_hear() {
    let table = table();
    let sent = prompt(
        &table,
        &[
            json!({"text": "I wait."}),
            json!({"role": "gm", "text": "Rain falls. The Vault is east."}),
        ],
        "ada",
        "I greet Mara.",
    );
    let look = prompt(&table, &[], "ada", "I look about.");
    let spoken_to = json!(sent.messages).to_string();
    let scene = json!(look.messages).to_string();
    for open in [
        "Wet boards.",
        "A crate",
        "Mara",
        "Curt.",
        "Dry and patient.",
    ] {
        assert!(scene.contains(open), "missing {open}: {scene}");
        assert!(spoken_to.contains(open), "missing {open}: {spoken_to}");
    }
    // What the players know belongs to the scene, and what Mara knows to Mara.
    for (known, there, elsewhere) in [
        ("The bell rang twice.", &scene, &spoken_to),
        ("Find a way in.", &scene, &spoken_to),
        ("The tide is late.", &spoken_to, &scene),
    ] {
        assert!(there.contains(known), "missing {known}: {there}");
        assert!(!elsewhere.contains(known), "{known}: {elsewhere}");
    }
    let words = format!("{scene}{spoken_to}");
    // Mara lives one open step from the vault. The players have not been there.
    assert!(!scene.contains("The Vault"), "{scene}");
    assert!(
        spoken_to.contains("The Vault: the next place along"),
        "{spoken_to}"
    );
    for hidden in [
        "The tide turns at nine",
        "runs the smugglers",
        "hatch",
        "HATCH-TEXT",
        "AIM-SMUGGLER",
        "Old Finch",
        "SPY-NOTE",
        "ledger",
    ] {
        assert!(!words.contains(hidden), "leaked {hidden}: {words}");
    }
    assert!(words.contains("2 facts that not every player has learned"));
    assert_eq!(
        sent.messages.last().unwrap()["content"],
        "Ada: I greet Mara."
    );
    // Mara may hear again of a place that she knows. The scene may not name it.
    let recalled = |line: &str| {
        let before = [
            json!({"text": "I wait."}),
            json!({"role": "gm", "text": "Rain falls. The Vault is east."}),
        ];
        prompt(&table, &before, "ada", line).messages[3]["content"].clone()
    };
    assert_eq!(recalled("I look about."), "Rain falls.");
    assert_eq!(recalled("I greet Mara."), "Rain falls. The Vault is east.");
}

#[test]
fn play_changes_the_next_prompt() {
    let mut table = table();
    for seat in ["ada", "bram"] {
        table = apply(
            &table,
            &json!({"type": "examine", "feature": "crate"}),
            Authority::Seat(seat),
        )
        .unwrap();
        if seat == "ada" {
            assert!(
                !context(&table).contains("It holds rope."),
                "only one seat looked"
            );
        }
    }
    learn(&mut table, "bram", "tide");
    let now = context(&table);
    assert!(
        now.contains("It holds rope.") && now.contains("A ledger"),
        "{now}"
    );
    assert!(now.contains("The tide turns at nine."), "{now}");
}

#[test]
fn a_reply_cannot_name_what_is_still_hidden() {
    let table = table();
    assert_eq!(
        said(
            &table,
            "Mara nods. A hatch sits under the boards. The vault is below."
        ),
        "Mara nods."
    );
    assert_eq!(
        said(&table, "The tide turns at nine. Gulls cry."),
        "Gulls cry."
    );
    assert_eq!(said(&table, "Mara runs the smugglers."), "");
}

#[test]
fn a_model_proposes_only_what_the_gm_allowed_and_never_a_reveal() {
    let mut table = table();
    let reply = json!({
        "narration": "You set off.",
        "actions": [
            {"type": "move", "location": "vault"},
            {"type": "objective", "name": "Get below", "status": "complete"},
            {"type": "fact", "id": "smuggler", "to": "all"},
            {"type": "move", "location": "vault", "campaign": {"facts": []}},
            {"type": "damage", "target": "ada", "amount": 5}
        ],
        "error": null
    });
    let none = proposal(&table, &reply);
    assert_eq!((none.commands.len(), none.refused), (0, 5));
    assert!(json!(prompt(&table, &[], "ada", "Go.").messages)
        .to_string()
        .contains("Do not emit any action."));

    table = apply(
        &table,
        &json!({"op": "ai_permissions", "allow": ["move"]}),
        Authority::Gm,
    )
    .unwrap();
    let some = proposal(&table, &reply);
    assert_eq!(
        some.commands,
        vec![json!({"type": "move", "location": "vault", "by": "ai"})]
    );
    assert_eq!(some.refused, 4);
    let moved = apply(&table, &some.commands[0], Authority::Ai).unwrap();
    assert_eq!(moved["current_location"], "vault");
}

#[test]
fn a_provider_that_failed_or_was_cancelled_says_nothing_and_changes_nothing() {
    for error in ["cancelled", "provider failed"] {
        let out = proposal(
            &table(),
            &json!({"narration": "Half a line", "actions": [{"type": "move", "location": "vault"}], "error": error}),
        );
        assert_eq!(out.error.as_deref(), Some(error));
        assert!(out.narration.is_empty() && out.commands.is_empty());
    }
}

#[test]
fn a_person_answers_from_their_own_knowledge_and_nobody_elses() {
    let mut table = table();
    table["scenario"]["npcs"].as_array_mut().unwrap().extend([
        json!({"id": "tom", "name": "Tom", "location": "quay",
               "knowledge": ["Mara keeps a red lantern under the stairs."]}),
        json!({"id": "far", "name": "Isolde", "location": "cellar",
               "knowledge": ["The crown lies in the cistern."]}),
    ]);
    let line = "Mara, what do you hide?";
    let to_mara = prompt(&table, &[], "ada", line);
    let words = json!(to_mara.messages).to_string();
    assert!(words.contains("Tom"), "Tom is in sight: {words}");
    for other in ["red lantern", "crown", "Isolde"] {
        assert!(!words.contains(other), "leaked {other}: {words}");
    }
    let said = |reply: &str, person: Option<&str>| {
        grounded(&table, &[], line, reply, person, &to_mara, &[])
    };
    assert_eq!(
        said(
            "Mara: \"The tide is late. I keep a red lantern under the stairs. Ask Isolde.\"\nTom: \"She lies.\"\nAda: \"I see.\"\nGulls cry.",
            Some("mara")
        ),
        "Mara: \"The tide is late.\"\nGulls cry."
    );
    // Someone in another place cannot be made to answer.
    let far = prompt_to(&table, &[], "ada", "Isolde?", Some("far"), None);
    assert!(!json!(far.messages).to_string().contains("crown"));
}

#[test]
fn the_gm_is_told_what_the_table_did_with_a_line() {
    let table = table();
    let ask = |outcome: &Outcome| {
        let sent = prompt_to(&table, &[], "ada", "I open the crate.", None, Some(outcome));
        sent.messages.last().unwrap()["content"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let idle = ask(&Outcome::default());
    assert!(idle.starts_with("Ada: I open the crate."), "{idle}");
    assert!(idle.contains("these words changed nothing"), "{idle}");
    let played = ask(&Outcome {
        played: vec!["Ada: Pry it open. Total 14.".into()],
        read: vec!["The lid gives.".into()],
        refused: Some("Take the rope. Your hands are full.".into()),
    });
    assert!(!played.contains("changed nothing"), "{played}");
    for told in ["Total 14.", "The lid gives.", "Your hands are full."] {
        assert!(played.contains(told), "missing {told}: {played}");
    }
}

#[test]
fn a_name_the_player_says_does_not_silence_the_gm() {
    let table = table();
    let line = "Is there a vault here?";
    let asked = prompt(&table, &[], "ada", line);
    let reply = "You see no vault from the quay.";
    assert_eq!(grounded(&table, &[], line, reply, None, &asked, &[]), reply);
    assert_eq!(
        grounded(&table, &[], "I wait.", reply, None, &asked, &[]),
        ""
    );
}

/// The shipped adventure, as it starts.
fn ember_hollow() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/scenarios/ember_hollow.yaml");
    enedi_core::scenario_seed::campaign_from_scenario(&path, "ember").unwrap()
}

#[test]
fn someone_who_lives_there_knows_the_way_about_and_who_is_who() {
    let table = ember_hollow();
    assert_eq!(table["current_location"], "the-square");
    let line = "Maren, is Halven at the bridge? And where is Wren?";
    let sent = prompt_to(
        &table,
        &[],
        "pc",
        line,
        Some("maren"),
        Some(&Outcome::default()),
    );
    let words = json!(sent.messages).to_string();
    for known in [
        "Guard Halven, at The Cold Bridge most days",
        "Wren, at Maren's Cottage most days",
        "The Cold Bridge: the next place along",
        "they know Wren, Guard Halven",
    ] {
        assert!(words.contains(known), "missing {known}: {words}");
    }
    // What only Wren, or nobody, can tell stays out.
    for secret in ["feeds on the cold", "Ashward", "rescued Wren"] {
        assert!(!words.contains(secret), "leaked {secret}: {words}");
    }
    let said = |reply: &str, person: Option<&str>| {
        grounded(&table, &[], "Who else is there?", reply, person, &sent, &[])
    };
    // The players have not been to the bridge, but Maren may speak of it.
    let reply = "Maren: \"Halven keeps The Cold Bridge. Wren is in my cottage.\"";
    assert_eq!(said(reply, Some("maren")), reply);
    assert_eq!(said("The Cold Bridge lies ahead.", None), "");
}

/// Halven is Wren's brother, and each knows it when the other is elsewhere.
#[test]
fn a_person_knows_whom_they_are_tied_to_wherever_the_other_is() {
    let mut table = ember_hollow();
    table["current_location"] = json!("the-cottage");
    let outcome = Outcome::default();
    let line = "I would never hit you, Halven.";
    let sent = prompt_to(&table, &[], "pc", line, Some("wren"), Some(&outcome));
    let wren = json!(sent.messages).to_string();
    assert!(
        wren.contains("Guard Halven, at The Cold Bridge most days. Guard Halven is brother of Wren, and Wren is sister of Guard Halven. Wren never denies it"),
        "{wren}"
    );
    table["current_location"] = json!("the-bridge");
    let sent = prompt_to(&table, &[], "pc", "Hello.", Some("halven"), Some(&outcome));
    let halven = json!(sent.messages).to_string();
    assert!(
        halven.contains("Wren, at Maren's Cottage most days. Wren is sister of Guard Halven, and Guard Halven is brother of Wren. Guard Halven never denies it"),
        "{halven}"
    );
}

/// A player may ask after a daughter that nobody ever had.
#[test]
fn a_person_is_told_who_they_never_heard_of_and_whom_they_are_tied_to() {
    let mut bridge = ember_hollow();
    bridge["current_location"] = json!("the-bridge");
    // Here nothing says what Maren is to Wren.
    let mut square = ember_hollow();
    let people = square["scenario"]["npcs"].as_array_mut().unwrap();
    for person in people.iter_mut().filter(|row| row["id"] != "halven") {
        person["knows"] = Value::Null;
        person["knowledge_boundaries"] = Value::Null;
    }
    let last = |line: &str, person: Option<&str>| {
        let table = match person {
            Some("halven") => &bridge,
            _ => &square,
        };
        let sent = prompt_to(table, &[], "pc", line, person, Some(&Outcome::default()));
        let last = sent.messages.last().unwrap()["content"].clone();
        last.as_str().unwrap().to_string()
    };
    let maren = last("Maren, how is your daughter Elise?", Some("maren"));
    let never = "Old Maren has never heard the name Elise before now";
    assert!(maren.contains(never), "{maren}");
    assert!(!maren.contains("truly tied"), "{maren}");
    let halven = last("Halven, where is your wife Elise?", Some("halven"));
    assert!(
        halven.contains("Guard Halven is truly tied to Wren (Wren is sister of Guard Halven"),
        "{halven}"
    );
    // A name that is known needs no such note, and neither does a line with none.
    for line in ["Halven, is Wren your sister?", "Do you have a brother?"] {
        let halven = last(line, Some("halven"));
        assert!(!halven.contains("never heard the name"), "{halven}");
    }
    let nobody = last("Tell me about Elise.", None);
    assert!(
        nobody.contains("The player knows nothing of Elise."),
        "{nobody}"
    );
    // The players have not met Halven, who is real and elsewhere.
    let halven = last("So how hurt is Halven?", None);
    assert!(
        halven.contains("say only that Halven is not here"),
        "{halven}"
    );
    assert!(!halven.contains("knows nothing of"), "{halven}");
    // Maren and Wren have no tie in the author's words, so she claims none.
    let sent = prompt_to(&square, &[], "pc", "Who is Wren?", Some("maren"), None);
    let maren = json!(sent.messages).to_string();
    let bare = "Wren, at Maren's Cottage most days. They know each other, and Old Maren adds";
    assert!(maren.contains(bare), "{maren}");
}

/// A fact that is theirs to tell may be told in its own words, and no other.
#[test]
fn a_person_may_say_their_own_fact_word_for_word() {
    let mut table = table();
    let facts = table["facts"].as_array_mut().unwrap();
    facts.push(
        json!({"id": "cold", "text": "The cold began three nights ago.", "known_by": ["mara"]}),
    );
    facts.push(
        json!({"id": "oath", "text": "The guard swore an oath at the shrine.", "known_by": []}),
    );
    let line = "Mara, why did the fires die?";
    let sent = prompt(&table, &[], "ada", line);
    let said = |reply: &str, person| grounded(&table, &[], line, reply, person, &sent, &[]);
    let own = "Mara: \"The cold began three nights ago.\"";
    assert_eq!(said(own, Some("mara")), own);
    assert_eq!(said("The cold began three nights ago.", None), "");
    let secret = "Mara: \"The guard swore an oath at the shrine.\"";
    assert_eq!(said(secret, Some("mara")), "");
}

/// With nobody spoken to, a question about someone elsewhere has a plain answer.
#[test]
fn asking_after_someone_elsewhere_says_that_they_are_not_here() {
    let mut table = ember_hollow();
    table["current_location"] = json!("the-cottage");
    let line = "How hurt is Halven?";
    let asked = |line: &str, person: Option<&str>| {
        prompt_to(&table, &[], "pc", line, person, Some(&Outcome::default()))
    };
    let plain = "say only that Halven is not here";
    let sent = asked(line, None);
    let words = json!(sent.messages).to_string();
    assert!(words.contains(plain), "{words}");
    let reply = "Halven is not here, and you cannot tell how he is.";
    assert_eq!(grounded(&table, &[], line, reply, None, &sent, &[]), reply);
    // Wren may know more of her brother, so she answers for herself.
    let wren = json!(asked(line, Some("wren")).messages).to_string();
    assert!(
        wren.contains("Halven is somewhere else, and cannot hear or answer."),
        "{wren}"
    );
    assert!(!wren.contains(plain), "{wren}");
    let look = json!(asked("I look about.", None).messages).to_string();
    assert!(!look.contains("cannot hear or answer"), "{look}");
    table["current_location"] = json!("the-bridge");
    let there = prompt_to(&table, &[], "pc", line, None, Some(&Outcome::default()));
    assert!(!json!(there.messages).to_string().contains(plain));
}

/// The adventure whose rules say what a hand can hold, a few plays in.
#[test]
fn a_person_sees_what_a_player_holds_and_not_what_is_packed() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/scenarios/nightmare_dicebound.yaml");
    let mut table = enedi_core::scenario_seed::campaign_from_scenario(&path, "dock").unwrap();
    let person = table["scenario"]["npcs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["location"] == table["current_location"])
        .expect("someone stands where the adventure starts")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let copy = |id: &str, item: &str, worn: bool| json!({"id": id, "item": item, "owner": "pc", "worn": worn});
    table["session"]["journey"] = json!({"open": true, "items": [
        copy("copy-1", "crowbar", true), copy("copy-2", "jamersons-letter", false)]});
    let told = |person: Option<&str>| {
        let sent = prompt_to(&table, &[], "pc", "Hello.", person, None);
        json!(sent.messages).to_string()
    };
    let seen = told(Some(&person));
    assert!(seen.contains("In hand: Iron Wedge"), "{seen}");
    assert!(seen.contains("not hurt"), "{seen}");
    assert!(!seen.contains("On the table now"), "{seen}");
    assert!(!seen.contains("Letter"), "{seen}");
    // Their notes tell of the knife at their belt, which no player has seen.
    assert!(seen.contains("- Fisher's Knife"), "{seen}");
    assert!(!told(None).contains("Fisher's Knife"));
}

#[test]
fn a_person_keeps_a_hidden_thing_to_themselves_until_a_player_names_it() {
    let mut table = table();
    table["scenario"]["items"][0]["held_by"] = json!("mara");
    let told = |line: &str| prompt(&table, &[], "ada", line);
    let asked = told("Mara, what have you there?");
    let words = json!(asked.messages).to_string();
    assert!(words.contains("A ledger: on them, out of sight"), "{words}");
    let look = json!(told("I look about.").messages).to_string();
    assert!(!look.contains("ledger"), "{look}");
    let reply = "Mara: \"I have the ledger.\"";
    let said = |line: &str| grounded(&table, &[], line, reply, Some("mara"), &asked, &[]);
    assert_eq!(said("Mara, what have you there?"), "");
    assert_eq!(said("Mara, do you have the ledger?"), reply);
}

#[test]
fn a_person_recalls_what_they_heard_and_not_what_was_said_elsewhere() {
    let mut table = ember_hollow();
    let mut memories = serde_json::Map::new();
    let mut heard = |place: &str, who: &str, words: &str| {
        let seq = memories.len() + 1;
        let row = json!({"seq": seq, "place": place, "who": [who, "pc"], "words": words});
        memories.insert(format!("m{seq}"), row);
    };
    heard(
        "the-square",
        "maren",
        "Vessa: I promise to bring back the ember.",
    );
    for n in 0..9 {
        heard("the-square", "maren", &format!("Vessa: Idle talk {n}."));
    }
    heard("the-bridge", "halven", "Vessa: I shall burn the bridge.");
    table["memories"] = serde_json::Value::Object(memories);
    let told = |line: &str| {
        let sent = prompt_to(&table, &[], "pc", line, Some("maren"), None);
        json!(sent.messages).to_string()
    };
    // What bears on the line comes back, however much was said since.
    let words = told("Do you remember my promise?");
    assert!(words.contains("at The Square, Vessa: I promise"), "{words}");
    assert!(words.contains("Idle talk 8") && !words.contains("Idle talk 0"));
    assert!(!words.contains("burn the bridge"), "{words}");
    // The players' desks and the scene are told nothing of it.
    let scene = prompt(&table, &[], "pc", "I look about.");
    assert!(!json!(scene.messages).to_string().contains("I promise"));
}

/// Wren as an author fills in her sheet, in the cottage with the player.
fn wren_on_a_sheet() -> Value {
    let mut table = ember_hollow();
    table["current_location"] = json!("the-cottage");
    table["scenario"]["party"][0]["appearance"] = json!("Tall, with a scarred chin.");
    let people = table["scenario"]["npcs"].as_array_mut().unwrap();
    let wren = people.iter_mut().find(|row| row["id"] == "wren").unwrap();
    // This sheet stands for itself, whatever the adventure's own says.
    *wren = json!({"id": "wren", "name": "Wren", "location": "the-cottage",
        "personality": "frightened, sharp, knows the truth",
        "knowledge": [
            "the guardian in the Hollow feeds on the cold",
            "a hearth-stone, brought warm, can drive it back"]});
    for (key, value) in [
        ("appearance", json!("Slight and frost-pale.")),
        ("voice", json!("Low and fast.")),
        ("mannerisms", json!("Looks at the fire before she answers.")),
        ("fears", json!("The cold finding her again.")),
        ("dialogue_exemplars", json!(["Shut the door. It gets in."])),
        (
            "false_beliefs",
            json!(["the guardian cannot leave its clearing"]),
        ),
        (
            "knowledge_boundaries",
            json!(["who gave the guard his orders"]),
        ),
        ("relationships", Value::Null),
        (
            "knows",
            json!([
            {"person": "halven", "tie": "her brother", "feels": "angry that he stayed"}]),
        ),
        (
            "known_places",
            json!([
            {"place": "the-hollow", "how": "well", "note": "terrified of it"},
            {"place": "the-square", "how": "never"}]),
        ),
        (
            "secrets",
            json!([
            {"text": "she left a friend behind", "needs": "rescued_wren",
             "until": "Asked who was with her, Wren looks away"},
            {"text": "she stole the ember"}]),
        ),
        (
            "hidden_things",
            json!([
            {"item": "warm-stone", "where": "carried", "note": "still warm"},
            {"name": "Frost on the window", "where": "behind", "note": "it is spreading"}]),
        ),
    ] {
        wren[key] = value;
    }
    table
}

#[test]
fn how_a_person_talks_and_feels_stands_beside_the_line() {
    let mut table = wren_on_a_sheet();
    table["facts"] =
        json!([{"id": "rescued_wren", "text": "The party rescued Wren.", "known_by": []}]);
    let asked = Some(Outcome::default());
    let last = |line: &str| {
        let sent = prompt_to(&table, &[], "pc", line, Some("wren"), asked.as_ref());
        sent.messages.last().unwrap()["content"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let feels = "What Wren feels about Guard Halven: angry that he stayed.";
    let thinks = "What Wren thinks of The Hollow: terrified of it.";
    let words = last("What do you look like?");
    for part in [
        "How Wren talks: Low and fast.",
        "How Wren looks: Slight and frost-pale.",
    ] {
        assert!(words.contains(part), "missing {part}: {words}");
    }
    // Her manner hints that she hides something, so it is not said here again.
    assert!(!words.contains("knows the truth"), "{words}");
    // What she feels comes when the line is about it, and no secret comes along.
    for part in [feels, thinks, "left a friend", "stole the ember"] {
        assert!(!words.contains(part), "too much {part}: {words}");
    }
    assert!(last("How do you feel about Halven?").contains(feels));
    // Beside every line, her looks would be in every reply.
    assert!(!last("Where is Halven?").contains("How Wren looks"));
    assert!(last("I look Wren over.").contains("How Wren looks"));
    assert!(!last("Look, I have to cross that bridge.").contains("How Wren looks"));
    // What she keeps to herself is not denied to who names it, and what she does
    // when asked about a secret is the author's to say, until it is out.
    let stone = "knows of: Warm Hearthstone, on them, out of sight. still warm.";
    assert!(last("Have you got a hearthstone?").contains(stone));
    assert!(last("Did you take a warm stone?").contains(stone));
    assert!(!words.contains(stone), "{words}");
    // After "has never heard of a deed", which would win.
    let until = "But this comes first: Asked who was with her, Wren looks away.]";
    assert!(words.contains(until), "{words}");
    let mut told = table.clone();
    told["facts"][0]["known_by"] = json!(["pc"]);
    let sent = prompt_to(&told, &[], "pc", "Hello.", Some("wren"), asked.as_ref());
    assert!(!json!(sent.messages).to_string().contains("Wren looks away"));
    assert!(last("Would you go back to the Hollow?").contains(thinks));
}

#[test]
fn a_person_is_played_from_their_character_sheet() {
    let mut table = wren_on_a_sheet();
    let told = |table: &Value| {
        let sent = prompt_to(table, &[], "pc", "Hello.", Some("wren"), None);
        json!(sent.messages).to_string()
    };
    let facts = |known: Value| json!([{"id": "rescued_wren", "text": "The party rescued Wren.", "known_by": known}]);
    table["facts"] = facts(json!([]));
    let words = told(&table);
    for part in [
        "voice: Low and fast.",
        "Wren has these habits: Looks at the fire",
        "fears: The cold finding her",
        "Shut the door. It gets in.",
        "the guardian cannot leave its clearing",
        "they know nothing of this: who gave the guard his orders",
        "Said of Wren, not of Guard Halven, and Wren never denies it: her brother",
        "Wren feels this, and shows it rather than says it: angry that he stayed",
        "The Hollow: known well. Wren thinks: terrified of it",
        "Frost on the window: it is spreading",
        "Warm Hearthstone: on them, out of sight. still warm",
        "Vessa: Tall, with a scarred chin; ",
        "Wren is keeping something back",
    ] {
        assert!(words.contains(part), "missing {part}: {words}");
    }
    for part in ["left a friend", "stole the ember", "The Square: "] {
        assert!(!words.contains(part), "leaked {part}: {words}");
    }
    // Habits come on every third line, or every reply shows them.
    let later = [
        json!({"text": "Hello."}),
        json!({"role": "gm", "text": "Wren nods."}),
    ];
    let sent = prompt_to(&table, &later, "pc", "And you?", Some("wren"), None);
    assert!(!json!(sent.messages).to_string().contains("these habits"));
    // One secret waits for a fact, and the other for nothing that can come.
    table["facts"] = facts(json!(["pc"]));
    let words = told(&table);
    let now =
        "the player has found this out, and Wren admits it if asked: she left a friend behind";
    let asked = Some(Outcome::default());
    let sent = prompt_to(
        &table,
        &[],
        "pc",
        "What did you take?",
        Some("wren"),
        asked.as_ref(),
    );
    let last = sent.messages.last().unwrap()["content"].to_string();
    assert!(last.contains(now), "{last}");
    assert!(
        words.contains("Wren no longer hides this: she left a friend behind"),
        "{words}"
    );
    // A word about the other secret would give away that there is one.
    assert!(!words.contains("keeping something back"), "{words}");
    assert!(!words.contains("stole the ember"), "{words}");
}

#[test]
fn the_scene_shows_how_people_look_and_nothing_else_of_their_sheet() {
    let sent = prompt(&wren_on_a_sheet(), &[], "pc", "I look about.");
    let words = json!(sent.messages).to_string();
    assert!(words.contains("looks: Slight and frost-pale"), "{words}");
    assert!(words.contains("Vessa looks: Tall"), "{words}");
    for private in [
        "angry that he stayed",
        "friend behind",
        "Frost on the window",
        "The cold finding",
    ] {
        assert!(!words.contains(private), "leaked {private}: {words}");
    }
}

#[test]
fn a_foe_counts_among_those_who_are_here() {
    let ask = |line: &str, place: &str, defeated: Value| {
        let mut table = ember_hollow();
        table["progress"]["defeated"] = defeated;
        table["current_location"] = json!(place);
        let asked = Some(Outcome::default());
        let sent = prompt_to(&table, &[], "pc", line, None, asked.as_ref());
        sent.messages
            .iter()
            .skip(1)
            .map(|row| row["content"].as_str().unwrap())
            .collect::<String>()
    };
    let after = |place: &str, defeated: Value| ask("Who is here?", place, defeated);
    let last = |place: &str| after(place, json!([]));
    // The counts are there for who asks, and for nobody else.
    assert!(last("the-hollow").contains("If not, name none of them."));
    let hurt = ask("How badly is Halven hurt?", "the-bridge", json!([]));
    assert!(hurt.contains("the number included"), "{hurt}");
    // The author's words for the place still have the foe in them.
    let first = "Before the fight here, which is over, it was like this: A frozen clearing";
    assert!(after("the-hollow", json!(["Ashward"])).contains(first));
    assert!(!last("the-hollow").contains(first));
    let mut calmed = ember_hollow();
    calmed["current_location"] = json!("the-hollow");
    calmed["session"] = json!({"begun": true, "journey": {"calm": ["enemy-Ashward"]}});
    let sent = prompt_to(&calmed, &[], "pc", "I look around.", None, None);
    let told = json!(sent.messages).to_string();
    assert!(told.contains(first), "{told}");
    assert!(!told.contains("Ashward"), "{told}");
    calmed["lately"] = json!([{"who": "Vessa", "did": "Hold out the stone",
        "changes": ["Ashward: stands down, no longer fighting, was Hit points 10"],
        "said": ["It comes apart into mist."]}]);
    let asked = Some(Outcome::default());
    let mut passed = ember_hollow();
    passed["current_location"] = json!("the-bridge");
    passed["session"] = json!({"begun": true, "journey": {"calm": ["enemy-Guard Halven"]}});
    let line = "May I cross?";
    let sent = prompt_to(&passed, &[], "pc", line, Some("halven"), asked.as_ref());
    let told = sent.messages.last().unwrap()["content"].as_str().unwrap();
    assert!(told.contains("says yes if they ask to go on."), "{told}");
    assert!(told.starts_with("Vessa") && told.contains("Halven has let the player through."));
    // The sheet says what ends his order, and a player has learned it since.
    let order = "orders forbid passage past the bridge";
    assert!(json!(sent.messages).to_string().contains(order));
    let facts = passed["facts"].as_array_mut().unwrap();
    let way = facts.iter_mut().find(|row| row["id"] == "passage").unwrap();
    way["known_by"] = json!(["pc"]);
    let sent = prompt_to(&passed, &[], "pc", line, Some("halven"), asked.as_ref());
    assert!(!json!(sent.messages).to_string().contains(order));
    let line = "Where is Ashward now?";
    let sent = prompt_to(&calmed, &[], "pc", line, None, asked.as_ref());
    let told = json!(sent.messages).to_string();
    let ended = "the player saw what became of Ashward: It comes apart into mist.";
    assert!(told.contains(ended), "{told}");
    assert!(!told.contains("knows nothing of Ashward"), "{told}");
    // Once the scenario counts a foe as beaten, nobody is left there.
    let beaten = after("the-hollow", json!(["Ashward"]));
    assert!(
        beaten.contains("Nobody but the players is here."),
        "{beaten}"
    );
    assert!(last("the-hollow").contains("Here besides the players: Ashward, a foe. Nobody else."));
    // A foe from elsewhere is not here, and someone who may fight is named once.
    assert!(last("the-square").contains("Here besides the players: Old Maren. Nobody else."));
    assert!(last("the-bridge").contains("Here besides the players: Guard Halven. Nobody else."));
}

#[test]
fn a_limit_that_names_someone_leaves_them_known() {
    let mut table = wren_on_a_sheet();
    let people = table["scenario"]["npcs"].as_array_mut().unwrap();
    let wren = people.iter_mut().find(|row| row["id"] == "wren").unwrap();
    wren["knowledge_boundaries"] = json!(["who gave Halven his orders", "where Maren was born"]);
    let asked = Some(Outcome::default());
    let sent = prompt_to(&table, &[], "pc", "Well?", Some("wren"), asked.as_ref());
    let last = sent.messages.last().unwrap()["content"].to_string();
    assert!(last.contains("they know Guard Halven"), "{last}");
    // Nobody tied her to Maren here, so the limit keeps Maren from her.
    assert!(!last.contains("Old Maren"), "{last}");
}
