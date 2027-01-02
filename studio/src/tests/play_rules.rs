//! Blank books authored through the Play tab, one click and one word at a time.
//! No test here writes the document: each reads what the controls wrote.
use super::*;
use rune::TextEdit;
use serde_json::{Value, json};

mod card_deals;
mod card_groups;
mod on_a_board;
mod scoring;
mod sealed;
mod teams_and_roles;
mod tricks;
mod what_changes;
mod what_is_answered;
mod what_is_picked;
mod what_it_costs;
mod what_was_done;
mod who_answers;
mod whose_turn;

mod attempts;
mod bonds;
mod careers;
mod lives;
mod long_conflicts;
mod powers;
mod scenes_told;

/// One pressed control at a time, on a window tall enough to hold a form.
const VIEW: (f32, f32) = (1280.0, 1000.0);

pub(super) struct Author(pub Runtime<Studio>);

impl Author {
    fn blank(name: &str, people: &[&str]) -> Self {
        let mut rt = studio();
        rt.set_viewport(VIEW, 1.0);
        rt.state.show_my_rules();
        rt.state.draft_family = "blank".into();
        rt.state.draft_name = TextEdit::new(name);
        rt.state.write_ruleset();
        rt.state.show_characters();
        rt.invalidate();
        settle(&mut rt);
        let mut author = Self(rt);
        for person in people {
            author.0.state.set_draft("@character.person", person);
            author.click("character-add-person");
            author.0.state.set_draft("@character.trait", "Steady");
            author.click(&format!("character-trait-{}", person.to_lowercase()));
        }
        author.0.state.show_engine_values();
        author.0.state.inspector.set_open(false);
        author.0.invalidate();
        settle(&mut author.0);
        author
    }

    fn click(&mut self, key: &str) -> &mut Self {
        let rt = &mut self.0;
        rt.set_wheel_glide(false);
        for _ in 0..60 {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            // The toolbar covers the first band of the page.
            if (70.0..VIEW.1 - 20.0).contains(&y) {
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                // A new entry slides in, so wait until the page is still.
                for _ in 0..24 {
                    rt.frame(1.0 / 60.0);
                }
                return self;
            }
            rt.wheel(600.0, 500.0, if y > 500.0 { -480.0 } else { 480.0 });
            rt.frame(1.0 / 60.0);
        }
        panic!("{key} stayed off screen");
    }

    /// Put words in a text control, over whatever it holds.
    fn words(&mut self, key: &str, words: &str) -> &mut Self {
        self.click(key);
        press(&mut self.0, rune::Key::End);
        for _ in 0..12 {
            press(&mut self.0, rune::Key::Backspace);
        }
        type_into(&mut self.0, words);
        self
    }

    fn number(&mut self, key: &str, value: i64) -> &mut Self {
        self.words(key, &value.to_string());
        press(&mut self.0, rune::Key::Enter);
        self
    }

    fn name(&mut self, list: &str, name: &str) -> &mut Self {
        self.words(&format!("{list}-new"), name);
        self.click(&format!("{list}-new-add"))
    }

    fn tab(&mut self, id: &str) -> &mut Self {
        self.click(&format!("values-tab-{id}"))
    }

    fn topic(&mut self, id: &str) -> &mut Self {
        self.click(&format!("play-topic-{id}"))
    }

    /// Open or close one entry of a list.
    fn entry(&mut self, path: &str) -> &mut Self {
        self.click(&format!("play-{path}"))
    }

    fn doc(&self) -> Value {
        self.0.state.mechanic("procedures").unwrap()
    }

    /// A number or clock from the Tracks tab. Returns the id Studio gave it.
    fn value(&mut self, kind: &str, name: &str, most: i64, start: i64, shared: bool) -> String {
        self.click(&format!("value-create-{kind}"));
        let list = format!("{kind}s");
        let id = self.last(&list);
        let book = self.0.state.book.clone().unwrap();
        let at = format!("definition-{book}-{list}-{id}");
        self.words(&format!("{at}-name"), name);
        self.number(&format!("{at}-max"), most);
        self.number(&format!("{at}-initial"), start);
        if shared && kind == "resource" {
            self.click(&format!("{at}-shared"));
        }
        id
    }

    fn fact(&mut self, name: &str) -> String {
        self.click("value-create-fact");
        let id = self.last("facts");
        let book = self.0.state.book.clone().unwrap();
        self.words(&format!("definition-{book}-facts-{id}-name"), name);
        id
    }

    fn last(&self, list: &str) -> String {
        let doc = self.doc();
        doc[list].as_array().unwrap().last().unwrap()["id"]
            .as_str()
            .unwrap()
            .into()
    }

    fn shows(&self, key: &str) -> bool {
        self.0.find(key).is_some()
    }

    fn problems(&self) -> usize {
        (0..8)
            .filter(|index| self.shows(&format!("play-problem-{index}")))
            .count()
    }

    fn shot(&mut self, width: u32, height: u32, path: &str) {
        self.0.set_viewport((width as f32, height as f32), 1.0);
        paint_studio(&mut self.0, width, height, path);
        self.0.set_viewport(VIEW, 1.0);
        self.0.invalidate();
        settle(&mut self.0);
    }

    fn keys(&mut self, part: &str) -> Vec<String> {
        self.0
            .elements()
            .into_iter()
            .filter_map(|element| element.key)
            .filter(|key| key.contains(part))
            .collect()
    }
}

/// A harbour: places, a person to ask, a level, weather, a clock, kit and a foe.
fn harbour() -> Author {
    let mut a = Author::blank("Harbour", &["Ada", "Bo"]);
    a.tab("tracks");
    let coin = a.value("resource", "Coin", 20, 3, false);
    let grit = a.value("resource", "Grit", 10, 6, false);
    let store = a.value("resource", "Store", 20, 5, true);
    let oil = a.value("resource", "Lamp oil", 9, 1, false);
    let book = a.0.state.book.clone().unwrap();
    a.click(&format!("definition-{book}-resources-{oil}-place"));
    let tide = a.value("track", "Tide", 6, 0, false);
    let word = a.fact("The word at the gate");

    a.tab("play");
    a.name("play-place", "The quay");
    a.name("play-place", "The tower");
    let tower = "world-places-the-tower";
    a.click(&format!("play-{tower}-climate-darkness"));
    a.click(&format!("play-{tower}-enter-add-clock"));
    a.number(&format!("play-{tower}-enter-0-by"), 2);
    a.number(&format!("play-{tower}-holds-{oil}"), 4);
    a.entry("world-places-the-quay");
    let way = "play-world-places-the-quay-connections";
    a.click(&format!("{way}-add"));
    a.click(&format!("{way}-0-to-the-tower"));
    a.words(&format!("{way}-0-label"), "Climb the stair");
    a.click(&format!("{way}-0-needs-add-fact"));
    a.click(&format!("{way}-0-cost-add"));
    a.click(&format!("{way}-0-cost-0-resource-{coin}"));
    a.number(&format!("{way}-0-cost-0-amount"), 2);
    // A second way to the same place, dearer and open to anybody.
    a.click(&format!("{way}-add"));
    a.click(&format!("{way}-1-to-the-tower"));
    a.words(&format!("{way}-1-label"), "Walk round by the road");
    a.click(&format!("{way}-1-cost-add"));
    a.click(&format!("{way}-1-cost-0-resource-{coin}"));
    a.number(&format!("{way}-1-cost-0-amount"), 3);

    a.topic("talk");
    a.name("play-journeys-topics", "Ask about the lamp");
    let ask = "play-journeys-topics-0";
    a.name(&format!("{ask}-person"), "Keeper");
    a.click(&format!("{ask}-success-add-learn"));
    a.click(&format!("{ask}-check"));
    a.click(&format!("{ask}-check-plus-{grit}"));
    a.number(&format!("{ask}-check-against"), 7);
    a.words(&format!("{ask}-says"), "It was never lit.");

    a.topic("world");
    a.name("play-journeys-statuses", "Soaked");
    a.click("play-journeys-statuses-0-each_turn-add-change");
    a.click(&format!(
        "play-journeys-statuses-0-each_turn-0-resource-{grit}"
    ));
    a.number("play-journeys-statuses-0-each_turn-0-by", -1);
    a.name("play-journeys-alarms", "High water");
    let flood = "play-journeys-alarms-0";
    a.click(&format!("{flood}-track-{tide}"));
    a.number(&format!("{flood}-at"), 2);
    a.click(&format!("{flood}-gives-add-status"));
    a.number(&format!("{flood}-gives-0-turns"), 1);
    a.words(&format!("{flood}-says"), "Water on the steps.");

    a.topic("growth");
    a.name("play-journeys-rewards", "Second circle");
    let level = "play-journeys-rewards-0";
    a.click(&format!("{level}-needs-add-clock"));
    a.number(&format!("{level}-needs-0-at_least"), 2);
    for (index, name, id) in [(0, "Body", &grit), (1, "Purse", &coin)] {
        a.click(&format!("{level}-choose-add"));
        a.words(&format!("{level}-choose-{index}-label"), name);
        a.click(&format!("{level}-choose-{index}-gives-add-change"));
        a.click(&format!("{level}-choose-{index}-gives-0-resource-{id}"));
        a.number(&format!("{level}-choose-{index}-gives-0-by"), 3);
    }

    a.topic("kit");
    a.name("play-journeys-slots", "Hands");
    a.name("play-journeys-items", "Boat hook");
    let hook = "play-journeys-items-0";
    a.click(&format!("{hook}-slot-hands"));
    a.name(&format!("{hook}-tags"), "Iron");
    a.click(&format!("{hook}-starts-add"));
    a.click(&format!("{hook}-starts-0-who-ada"));

    a.topic("fight");
    a.name("play-journeys-fight-attacks", "Gaff");
    let gaff = "play-journeys-fight-attacks-0";
    a.click(&format!("{gaff}-weapon-boat-hook"));
    a.click(&format!("{gaff}-needs-add-tag"));
    a.click(&format!("{gaff}-harm-resource-{grit}"));
    a.number(&format!("{gaff}-harm-amount"), 2);
    a.name("play-journeys-fight-defences", "Duck");
    a.click("play-journeys-fight-defences-0-avoids");
    a.click("play-journeys-fight-defences-0-cost-add");
    a.click(&format!(
        "play-journeys-fight-defences-0-cost-0-resource-{coin}"
    ));
    a.name("play-journeys-fight-foes", "Harbour eel");
    let eel = "play-journeys-fight-foes-0";
    a.click(&format!("{eel}-health-{grit}"));
    a.number(&format!("{eel}-starts-{grit}"), 4);
    a.click(&format!("{eel}-moves-add"));
    a.words(&format!("{eel}-moves-0-label"), "Lash");
    a.click(&format!("{eel}-moves-0-harm"));
    a.click(&format!("{eel}-moves-0-harm-resource-{grit}"));
    a.click(&format!("{eel}-falls-add-change"));
    a.click(&format!("{eel}-falls-0-resource-{store}"));
    let _ = word;
    a
}

/// Two suns, three piles and a stall: a deckbuilder nobody shipped.
fn stalls() -> Author {
    let mut a = Author::blank("Stalls", &["Ada", "Bo"]);
    a.tab("tracks");
    let coin = a.value("resource", "Coin", 20, 3, false);
    let store = a.value("resource", "Store", 20, 5, true);
    a.tab("piles");
    for name in ["Spark", "Wave", "Unspoken"] {
        a.words("@engine.piles.add-card", name);
        a.click("@engine.piles.add-card-add");
    }
    a.click("pile-select-cards-spark");
    a.words("@engine.piles.icon", "Sun");
    a.click("@engine.piles.icon-add");
    a.number("pile-icon-spark-sun", 2);
    a.click("pile-select-cards-unspoken");
    a.number("pile-icon-unspoken-sun", 1);
    for (name, personal, private) in [
        ("Deck", true, true),
        ("Hand", true, true),
        ("Spent", true, false),
        ("Supply", false, false),
        ("Stall", false, false),
    ] {
        a.words("@engine.piles.add-zone", name);
        a.click("@engine.piles.add-zone-add");
        a.click(&format!("definition-zones-{}", name.to_lowercase()));
        a.click(if personal {
            "pile-owner-personal"
        } else {
            "pile-owner-shared"
        });
        a.click(if private {
            "pile-visibility-owner"
        } else {
            "pile-visibility-public"
        });
    }
    a.click("definition-zones-deck");
    a.click("definition-pile-deck-starts-ada-spark");
    a.number("definition-pile-deck-starts-ada-spark-copies", 4);
    a.click("definition-pile-deck-starts-bo-unspoken");
    a.number("definition-pile-deck-starts-bo-unspoken-copies", 3);
    a.click("definition-zones-hand");
    a.click("definition-pile-hand-icon-sun");
    a.click("definition-zones-supply");
    a.click("definition-pile-supply-start-wave");
    a.number("definition-pile-supply-start-wave-copies", 4);

    a.tab("play");
    a.topic("cards");
    let table = "play-journeys-cards";
    a.click(&format!("{table}-shuffled-deck"));
    a.click(&format!("{table}-face_down-deck"));
    a.click(&format!("{table}-face_down-supply"));
    for (index, from, to, count) in [(0, "deck", "hand", 2), (1, "supply", "stall", 1)] {
        a.click(&format!("{table}-deals-add"));
        a.click(&format!("{table}-deals-{index}-from-{from}"));
        a.click(&format!("{table}-deals-{index}-to-{to}"));
        a.number(&format!("{table}-deals-{index}-count"), count);
    }
    a.number(&format!("{table}-capacity-hand"), 3);
    a.click(&format!("{table}-reshuffle-deck-spent"));

    a.name(&format!("{table}-draws"), "Draw");
    a.click(&format!("{table}-draws-0-from-deck"));
    a.click(&format!("{table}-draws-0-to-hand"));
    a.name(&format!("{table}-plays"), "Light a spark");
    a.click(&format!("{table}-plays-0-card-spark"));
    a.click(&format!("{table}-plays-0-from-hand"));
    a.click(&format!("{table}-plays-0-to-spent"));
    a.click(&format!("{table}-plays-0-gives-add-change"));
    a.click(&format!("{table}-plays-0-gives-0-resource-{coin}"));
    a.name(&format!("{table}-markets"), "Buy");
    a.click(&format!("{table}-markets-0-from-stall"));
    a.click(&format!("{table}-markets-0-to-spent"));
    a.click(&format!("{table}-markets-0-pays-{coin}"));
    a.number(&format!("{table}-markets-0-prices-wave"), 2);
    a.click(&format!("{table}-markets-0-refill-supply"));
    a.name(&format!("{table}-commits"), "Face them");
    a.click(&format!("{table}-commits-0-from-hand"));
    a.click(&format!("{table}-commits-0-to-spent"));
    a.click(&format!("{table}-commits-0-icon-sun"));
    a.click(&format!("{table}-commits-0-opposes-hand"));
    a.click(&format!("{table}-commits-0-success-add-change"));
    a.click(&format!("{table}-commits-0-success-0-resource-{store}"));
    a.name(&format!("{table}-passes"), "Hand over");
    a.click(&format!("{table}-passes-0-from-hand"));
    a.click(&format!("{table}-passes-0-to-hand"));
    a.name(&format!("{table}-triggers"), "A wave comes in");
    a.click(&format!("{table}-triggers-0-card-wave"));
    a.click(&format!("{table}-triggers-0-enters-spent"));
    a.click(&format!("{table}-triggers-0-gives-add-change"));
    a.click(&format!("{table}-triggers-0-gives-0-resource-{store}"));
    a
}

/// Seat two players at the saved book and play it through the command route.
/// The engine side of each campaign is core/tests/play/studio_journeys.rs.
fn live(campaign: &str, a: &Author) {
    let shelf = std::env::temp_dir().join(format!("studio-{campaign}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&shelf);
    std::fs::create_dir(&shelf).unwrap();
    // Publish the draft, then its own copy, as the page's Save does.
    let book = crate::rules_catalog::in_overlay(&shelf, || {
        let first = crate::catalog::save_rules(a.0.state.open_book_doc().unwrap(), false).unwrap();
        crate::catalog::save_rules(&first, false).unwrap()
    });
    let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/Cargo.toml");
    let mut table = std::process::Command::new("cargo");
    table
        .args(["test", "--locked", "--manifest-path"])
        .arg(core);
    table.args(["--test", "play", "--", "--ignored", "--exact"]);
    table.arg(format!("studio_journeys::{campaign}"));
    for (name, _) in std::env::vars().filter(|(name, _)| name.starts_with("CARGO_PKG_")) {
        // Cargo sets these for Studio's test, and they name the wrong package.
        table.env_remove(name);
    }
    let out = table
        .env_remove("CARGO_MANIFEST_DIR")
        .env("ENEDI_STUDIO_BOOK", shelf.join(format!("{}.json", book.id)))
        .output()
        .expect("cargo");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && said.contains("1 passed"),
        "{said}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::remove_dir_all(&shelf).unwrap();
}

fn told(a: &Author) -> String {
    a.0.state
        .drafts
        .get("@engine.play.told")
        .map(|edit| edit.text.clone())
        .unwrap_or_default()
}

fn offers(a: &mut Author) -> Vec<String> {
    a.keys("play-offer-")
}

/// The authored rules with the World and Kit pages read in, as a table gets them.
fn whole(a: &Author) -> Value {
    let kit = &a.0.state.open_book_doc().unwrap().kit;
    let kit = json!({"items": kit.table("items"), "enemies": kit.table("enemies")});
    enedi_core::journeys::gather(&a.doc(), &a.0.state.world_view(), &kit).unwrap()["journeys"]
        .clone()
}

/// Save the book twice through the engine and open what it returned.
fn reopen(a: &mut Author) {
    let before = whole(a);
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    let book: model::Book = serde_json::from_value(saved["book"].clone()).expect("reopened book");
    let slot = a.0.state.books.iter_mut().find(|row| row.id == book.id);
    *slot.unwrap() = book;
    a.0.state.load_fields();
    a.0.invalidate();
    settle(&mut a.0);
    assert_eq!(whole(a), before);
}

#[test]
fn a_blank_book_authors_every_journey_without_an_id_or_json() {
    let mut a = harbour();
    assert_eq!(a.problems(), 0, "{:?}", a.keys("play-problem"));
    let listed = crate::compiler_status::authored(&a.0.state).expect("the book compiles");
    for name in ["Climb the stair", "Ask about the lamp", "Gaff"] {
        assert!(listed.iter().any(|(_, label)| label == name), "{listed:?}");
    }
    live("harbour", &a);
    reopen(&mut a);

    // Try it opens the same table a player would get.
    a.topic("try");
    a.click("play-try-start");
    let open = offers(&mut a);
    assert!(
        open.iter()
            .any(|key| key.contains("talk-ask-about-the-lamp")),
        "{open:?}"
    );
    a.click("play-try-place-foe-harbour-eel-the-tower");
    let moved = offers(&mut a);
    assert!(
        !moved.iter().any(|key| key.contains("foe-turn")),
        "{moved:?}"
    );
    a.click("play-try-place-foe-harbour-eel-the-quay");
    assert!(offers(&mut a).iter().any(|key| key.contains("foe-turn")));
    a.click("play-offer-travel-the-quay-the-tower");
    assert!(told(&a).contains("Refused"), "{}", told(&a));
    a.click("play-offer-equip-boat-hook");
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
    a.click("play-offer-travel-the-quay-the-tower-2");
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
    let there = offers(&mut a);
    assert!(
        there
            .iter()
            .any(|key| key.ends_with("the-tower-the-quay-2")),
        "{there:?}"
    );
    a.shot(1280, 1400, "/tmp/play-table.png");
    a.shot(1440, 1400, "/tmp/play-table-1440.png");

    // A rule that lost its number says so, points at its control and can be mended.
    let kept = whole(&a);
    a.topic("fight");
    a.entry("journeys-fight-attacks-0");
    let harm = "play-journeys-fight-attacks-0-harm";
    a.click(harm);
    a.click(harm);
    assert_eq!(a.problems(), 1, "{:?}", a.keys("play-problem"));
    assert!(crate::compiler_status::authored(&a.0.state).is_none());
    a.topic("try");
    assert!(!a.shows("play-try-start"));
    a.shot(1280, 1000, "/tmp/play-broken.png");
    a.click("play-problem-0");
    assert!(a.shows(&format!("{harm}-amount")), "Show opens the control");
    a.shot(1000, 1000, "/tmp/play-repair.png");
    a.click(&format!("{harm}-resource-resource-2"));
    a.number(&format!("{harm}-amount"), 2);
    assert_eq!(a.problems(), 0, "{:?}", a.keys("play-problem"));
    assert_eq!(whole(&a), kept);
}

#[test]
fn a_blank_book_authors_a_deckbuilder_that_two_seats_try() {
    let mut a = stalls();
    a.shot(1280, 2400, "/tmp/play-cards-full.png");
    assert_eq!(a.problems(), 0, "{:?}", a.keys("play-problem"));
    live("stalls", &a);
    reopen(&mut a);
    a.topic("try");
    a.click("play-try-start");
    assert!(
        a.shows("play-offer-commit-face-them-bo"),
        "{:?}",
        offers(&mut a)
    );
    a.shot(1280, 1400, "/tmp/play-card-table.png");

    // A page that tries one written action opens on the same hands.
    for (seat, card) in [("ada", "spark"), ("bo", "unspoken")] {
        a.0.state.set_draft("@try.actor", seat);
        let opened = crate::procedure_ui::journeys_page::dealt(&a.0.state, a.doc());
        let pile = |id: &str| {
            let zones = opened["zones"].as_array().unwrap();
            zones.iter().find(|zone| zone["id"] == id).unwrap().clone()
        };
        for acting in [seat, "actor", "table"] {
            assert_eq!(pile("hand")["starts"][acting], json!([card, card]));
        }
        assert_eq!(pile("stall")["initial"], json!(["wave"]));
        assert_eq!(pile("supply")["initial"].as_array().unwrap().len(), 3);
    }
}

/// One foe entry for every enemy a scenario brings: it opens at the numbers on
/// their card, rolls to land its blow and hits with the dice written there.
#[test]
fn one_foe_entry_stands_for_every_enemy_of_a_scenario() {
    let mut a = Author::blank("Alley", &["Ada", "Bo"]);
    a.tab("tracks");
    let grit = a.value("resource", "Grit", 10, 6, false);
    let aim = a.value("resource", "Aim", 10, 0, false);
    a.tab("play");
    a.topic("fight");
    a.name("play-journeys-fight-attacks", "Swing");
    let swing = "play-journeys-fight-attacks-0";
    a.click(&format!("{swing}-harm-resource-{grit}"));
    a.number(&format!("{swing}-harm-amount"), 0);
    a.click(&format!("{swing}-harm-own"));
    a.name("play-journeys-fight-foes", "Anyone in the way");
    let foe = "play-journeys-fight-foes-0";
    a.click(&format!("{foe}-others"));
    a.click(&format!("{foe}-health-{grit}"));
    a.click(&format!("{foe}-reads-{grit}-hp"));
    a.click(&format!("{foe}-reads-{aim}-to_hit"));
    a.click(&format!("{foe}-moves-add"));
    let blow = format!("{foe}-moves-0");
    a.words(&format!("{blow}-label"), "Blow");
    a.click(&format!("{blow}-check"));
    a.click(&format!("{blow}-check-plus-{aim}"));
    a.number(&format!("{blow}-check-against"), 8);
    a.click(&format!("{blow}-harm"));
    a.click(&format!("{blow}-harm-resource-{grit}"));
    a.click(&format!("{blow}-harm-own"));

    let doc = a.doc();
    let fight = &doc["journeys"]["fight"];
    assert_eq!(fight["attacks"][0]["harm"]["own"], true, "{fight}");
    let held = &fight["foes"][0];
    assert_eq!(held["others"], true, "{held}");
    assert_eq!(held["reads"], json!({&grit: "hp", &aim: "to_hit"}));
    assert_eq!(held["moves"][0]["check"]["plus"], json!([aim]));
    assert_eq!(held["moves"][0]["check"]["against"], 8);
    assert_eq!(held["moves"][0]["harm"]["own"], true);
    assert_eq!(a.problems(), 0, "{doc}");
    reopen(&mut a);
}

/// A book gives its enemies a number of its own. The adventure writes it on
/// each of them, and a defence hurts whoever struck.
#[test]
fn an_enemy_holds_a_number_the_book_made_and_a_defence_strikes_back() {
    let mut a = Author::blank("Fenland", &["Ada", "Bo"]);
    a.tab("tracks");
    let grit = a.value("resource", "Grit", 10, 6, false);
    let guile = a.value("resource", "Guile", 90, 0, false);
    let marks = a.value("resource", "Marks", 1, 0, false);
    let book = a.0.state.book.clone().unwrap();
    let kept = format!("definition-{book}-resources-{marks}-each");
    a.click(&kept);
    let rows = a.doc()["resources"].clone();
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == marks);
    let row = row.expect("the marks");
    assert_eq!(row["each"], true, "{row}");
    assert!(row["sheet"].is_null(), "{row}");
    a.tab("play");
    a.topic("fight");
    a.name("play-journeys-fight-foes", "Anyone in the way");
    let foe = "play-journeys-fight-foes-0";
    a.click(&format!("{foe}-others"));
    a.click(&format!("{foe}-health-{grit}"));
    a.click(&format!("{foe}-reads-{guile}-{guile}"));
    a.name("play-journeys-fight-defences", "Riposte");
    let riposte = "play-journeys-fight-defences-0";
    a.click(&format!("{riposte}-harm"));
    a.click(&format!("{riposte}-harm-resource-{grit}"));
    a.number(&format!("{riposte}-harm-amount"), 2);
    let doc = a.doc();
    let fight = &doc["journeys"]["fight"];
    assert_eq!(fight["foes"][0]["reads"], json!({&guile: guile}));
    assert_eq!(fight["defences"][0]["harm"]["resource"], *grit);
    assert_eq!(fight["defences"][0]["harm"]["amount"], 2);

    let folder = std::env::temp_dir().join(format!("fen-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("moor.yaml");
    std::fs::write(&path, MOOR.replace("BOOK", &book)).unwrap();
    let scene = crate::catalog::read_scenario(&path).expect("a readable adventure");
    a.0.state.scenarios.push(scene);
    a.0.state.dirty = false;
    a.0.state.open_scenario_board("moor");
    a.0.state.select_threat("dogs");
    a.0.state.set_draft("@inspector.tab", "Enemies");
    a.0.invalidate();
    settle(&mut a.0);
    let typed = format!("typed-enemies-0-numbers-{guile}");
    let (x, y) =
        a.0.find(&typed)
            .expect("a control for the book's own number");
    a.0.pointer_down(x, y);
    a.0.pointer_up(x, y);
    press(&mut a.0, rune::Key::End);
    press(&mut a.0, rune::Key::Backspace);
    type_into(&mut a.0, "45");
    a.shot(1440, 1100, "/tmp/enemy-number.png");
    a.0.state.commit_selection();

    let saved =
        crate::catalog::apply_board_in(a.0.state.open_scenario().unwrap(), false, false, &folder);
    let saved = saved.unwrap();
    assert_eq!(saved["ok"], true, "{saved}");
    let again: serde_yaml::Value =
        serde_yaml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let dog = &again["encounters"][0]["enemies"][0];
    assert_eq!(
        dog["numbers"][guile.as_str()].as_i64(),
        Some(45),
        "{again:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// Health may run below zero, the book says where somebody falls, and the armour
/// of whoever is struck comes off the blow.
#[test]
fn a_book_says_where_somebody_falls_and_what_softens_a_blow() {
    let mut a = Author::blank("Breakwater", &["Ada", "Bo"]);
    a.tab("tracks");
    let hide = a.value("resource", "Hide", 9, 2, false);
    let grit = a.value("resource", "Grit", 10, 6, false);
    let book = a.0.state.book.clone().unwrap();
    let at = format!("definition-{book}-resources-{grit}");
    let held = |a: &Author| {
        let rows = a.doc()["resources"].clone();
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == grit);
        row.expect("the grit").clone()
    };
    a.number(&format!("{at}-min"), -10);
    a.number(&format!("{at}-out-at"), -5);
    a.shot(1440, 1100, "/tmp/out-at.png");
    assert_eq!(held(&a)["min"], -10);
    assert_eq!(held(&a)["out_at"], -5);
    // An empty field goes back to the minimum.
    a.words(&format!("{at}-out-at"), "");
    press(&mut a.0, rune::Key::Enter);
    assert!(held(&a).get("out_at").is_none(), "{}", held(&a));
    a.number(&format!("{at}-out-at"), 0);
    assert_eq!(held(&a)["out_at"], 0);

    a.tab("play");
    a.topic("fight");
    a.name("play-journeys-fight-attacks", "Gaff");
    let gaff = "play-journeys-fight-attacks-0";
    a.click(&format!("{gaff}-harm-resource-{grit}"));
    a.number(&format!("{gaff}-harm-amount"), 3);
    a.click(&format!("{gaff}-harm-less-{hide}"));
    a.shot(1440, 1100, "/tmp/less.png");
    a.name("play-journeys-fight-defences", "Duck");
    a.name("play-journeys-fight-foes", "Harbour eel");
    let eel = "play-journeys-fight-foes-0";
    a.click(&format!("{eel}-moves-add"));
    a.click(&format!("{eel}-moves-0-answered"));
    let lash = a.doc()["journeys"]["fight"]["foes"][0]["moves"][0].clone();
    assert_eq!(lash["answered"], true, "{lash}");
    let harm = a.doc()["journeys"]["fight"]["attacks"][0]["harm"].clone();
    assert_eq!(harm["less"], *hide, "{harm}");
}

const MOOR: &str = r#"id: moor
title: The Moor
ruleset: BOOK
starting_location: gate
locations:
  - {id: gate, name: The Gate, description: A gate., exits: []}
npcs:
  - {id: old-tam, name: Old Tam, personality: Tired., location: gate}
items:
  - {id: horn, name: A cow horn, location: gate, kind: tool}
facts:
  - {id: ford, kind: world, text: Where the ford is., known_by: []}
objectives:
  - {name: Cross the moor, description: Get over it.}
encounters:
  - id: dogs
    name: Dogs
    trigger: They bark.
    location: gate
    enemies: [{id: grey-dog, name: Grey dog, hp: 3}]
party:
  - {id: ada, name: Ada, hp: 6, inventory: [horn]}
"#;

/// Everything here is written on the adventure's board, not in its rulebook.
#[test]
fn an_adventure_gets_its_own_talk_item_and_foe_on_its_board() {
    let mut a = Author::blank("Moorland", &["Ada", "Bo"]);
    a.tab("tracks");
    let grit = a.value("resource", "Grit", 10, 6, false);
    a.tab("play");
    a.topic("fight");
    a.name("play-journeys-fight-foes", "Anyone in the way");
    let foe = "play-journeys-fight-foes-0";
    a.click(&format!("{foe}-others"));
    a.click(&format!("{foe}-health-{grit}"));
    a.click(&format!("{foe}-reads-{grit}-hp"));
    a.click("play-journeys-fight-defeat");
    a.click(&format!("play-journeys-fight-defeat-resource-{grit}"));
    let rules = a.doc();
    assert_eq!(rules["journeys"]["fight"]["defeat"]["resource"], *grit);

    let folder = std::env::temp_dir().join(format!("moor-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("moor.yaml");
    let book = a.0.state.book.clone().unwrap();
    std::fs::write(&path, MOOR.replace("BOOK", &book)).unwrap();
    let scene = crate::catalog::read_scenario(&path).expect("a readable adventure");
    a.0.state.scenarios.push(scene);
    a.0.state.dirty = false;
    a.0.state.open_scenario_board("moor");
    a.0.state.set_section(model::Section::Rules.index());
    a.0.invalidate();
    settle(&mut a.0);

    a.name("play-journeys-topics", "Ask the way");
    let ask = "play-journeys-topics-0";
    a.click(&format!("{ask}-person-old-tam"));
    a.click(&format!("{ask}-gives-add-learn"));
    a.click(&format!("{ask}-gives-add-aim"));
    a.click(&format!("{ask}-gives-1-status-failed"));
    a.topic("kit");
    a.click("play-journeys-items-bind-horn");
    let horn = "play-journeys-items-0";
    a.click(&format!("{horn}-used"));
    a.click(&format!("{horn}-used-gives-add-end"));
    a.click(&format!("{horn}-used-gives-0-outcome-lost"));
    a.topic("fight");
    a.click("play-journeys-fight-foes-bind-grey-dog");
    let dog = "play-journeys-fight-foes-0";
    a.click(&format!("{dog}-falls-add-calm"));
    a.click(&format!("{dog}-falls-0-foe-grey-dog"));
    assert_eq!(a.problems(), 0);
    a.shot(1280, 1000, "/tmp/story-rules.png");

    let state = &a.0.state;
    let scene = state.open_scenario().unwrap();
    let gives = json!([
        {"do": "learn", "fact": "ford"},
        {"do": "aim", "aim": "Cross the moor", "status": "failed"}
    ]);
    assert_eq!(scene.play["topics"][0]["gives"], gives, "{}", scene.play);
    assert_eq!(scene.play["topics"][0]["person"], "old-tam");
    let ends = json!([{"do": "end", "outcome": "lost"}]);
    assert_eq!(scene.play["items"][0]["used"]["gives"], ends);
    let calms = json!([{"do": "calm", "foe": "grey-dog"}]);
    assert_eq!(scene.play["fight"]["foes"][0]["falls"], calms);
    assert_eq!(a.doc(), rules, "the rulebook is as it was");

    let saved = crate::catalog::apply_board_in(scene, false, false, &folder).unwrap();
    assert_eq!(saved["ok"], true, "{saved}");
    let again = crate::catalog::read_scenario(&path).unwrap();
    assert_eq!(again.play, scene.play, "it saves and opens the same");
    let _ = std::fs::remove_dir_all(&folder);
}

/// Things to do, the answers a check is given, and what an adventure can set going.
#[test]
fn an_adventure_adds_things_to_do_and_settles_what_a_check_asks() {
    let mut a = Author::blank("Fenland", &["Ada"]);
    a.0.state.set_mechanic(
        "procedures",
        json!({"procedures": [{
            "id": "try", "label": "Try it", "actor": "self", "inputs": [], "player_action": true,
            "outputs": [{"name": "success", "type": "boolean"}],
            "steps": [
                {"op": "choice", "as": "odds", "type": "number", "prompt": "How hard is it?", "options": [
                    {"id": "easy", "label": "Easy", "value": 1},
                    {"id": "hard", "label": "Hard", "value": 5}]},
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum", "modifiers": []},
                {"op": "set", "name": "success", "type": "boolean",
                 "value": {"calc": "gte", "of": [{"ref": "die"}, {"ref": "odds"}]}}
            ]
        }]}),
    );
    let folder = std::env::temp_dir().join(format!("fen-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("fen.yaml");
    let book = a.0.state.book.clone().unwrap();
    let text = MOOR.replace("BOOK", &book).replace(
        "exits: []}",
        "exits: [], features: [{id: stone, name: A flat stone, description: Mossy.}]}",
    );
    std::fs::write(&path, text).unwrap();
    let scene = crate::catalog::read_scenario(&path).expect("a readable adventure");
    a.0.state.scenarios.push(scene);
    a.0.state.dirty = false;
    a.0.state.open_scenario_board("moor");
    a.0.state.set_section(model::Section::Rules.index());
    a.0.invalidate();
    settle(&mut a.0);

    a.topic("world");
    a.name("play-journeys-climates", "Fog");
    a.name("play-journeys-beats", "Fog rolls in");
    a.words("play-journeys-beats-0-says", "Fog comes in.");
    press(&mut a.0, rune::Key::Enter);
    a.click("play-journeys-beats-0-gives-add-climate");
    a.click("play-journeys-beats-0-gives-0-place-gate");
    a.name("play-journeys-doings", "Lift the stone");
    let lift = "play-journeys-doings-0";
    a.click(&format!("{lift}-place-gate"));
    a.click(&format!("{lift}-quiet"));
    a.click(&format!("{lift}-needs-add-foe"));
    a.click(&format!("{lift}-check"));
    a.click(&format!("{lift}-check-uses-try"));
    assert!(
        !a.shows(&format!("{lift}-check-against")),
        "that check brings its own numbers"
    );
    a.click(&format!("{lift}-check-settled-odds-hard"));
    a.click(&format!("{lift}-success-add-find"));
    a.click(&format!("{lift}-success-add-bring"));
    a.click(&format!("{lift}-success-add-send"));
    a.shot(1280, 1800, "/tmp/things-to-do.png");
    assert_eq!(a.problems(), 0);

    let play = |a: &Author| a.0.state.open_scenario().unwrap().play.clone();
    let made = play(&a);
    assert_eq!(made["beats"][0]["says"], "Fog comes in.");
    let fog = json!([{"do": "climate", "climate": "fog", "place": "gate"}]);
    assert_eq!(made["beats"][0]["gives"], fog, "{made}");
    let deed = &made["doings"][0];
    assert_eq!(deed["needs"], json!([{"is": "foe", "not": true}]));
    assert_eq!(
        (&deed["place"], &deed["quiet"]),
        (&json!("gate"), &json!(true))
    );
    assert_eq!(deed["check"]["settled"], json!({"odds": "hard"}));
    let gives = json!([
        {"do": "find", "feature": "stone"},
        {"do": "bring", "fight": "dogs"},
        {"do": "send", "person": "old-tam"}
    ]);
    assert_eq!(deed["success"], gives);

    a.click(&format!("{lift}-check-settled-odds-"));
    assert_eq!(play(&a)["doings"][0]["check"]["settled"], Value::Null);
    assert_eq!(
        a.problems(),
        0,
        "handing the question back leaves nothing behind"
    );
    let _ = std::fs::remove_dir_all(&folder);
}
