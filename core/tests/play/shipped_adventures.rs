//! The shipped adventures, played through the table program.

use std::ops::{Deref, DerefMut};

use serde_json::{json, Value};

use crate::program::{Place, Program};
use crate::rebuilt_ember::{with, Player};
use crate::rebuilt_live::held;
use crate::table::*;

/// One shipped adventure, with a line of it changed where a test needs that.
pub fn adventure(name: &str, changes: &[(&str, &str)]) -> Place {
    let shipped = engine_folder().join("scenarios");
    let mut text =
        std::fs::read_to_string(shipped.join(format!("{name}.yaml"))).expect("the scenario");
    for (from, to) in changes {
        text = with(&text, from, to);
    }
    let game = text
        .lines()
        .find_map(|line| line.strip_prefix("ruleset:"))
        .expect("a rulebook");
    let place = Place::new(game.trim(), &text);
    for file in std::fs::read_dir(shipped).expect("the scenarios") {
        let file = file.expect("a scenario");
        if file
            .file_name()
            .to_string_lossy()
            .ends_with("_journal.yaml")
        {
            let beside = place.scenario.with_file_name(file.file_name());
            std::fs::copy(file.path(), beside).expect("a journal");
        }
    }
    place
}

/// A seat that answers what a rule asks, by the words on the button.
pub struct Seat(pub Player);

impl Deref for Seat {
    type Target = Player;

    fn deref(&self) -> &Player {
        &self.0
    }
}

impl DerefMut for Seat {
    fn deref_mut(&mut self) -> &mut Player {
        &mut self.0
    }
}

impl Seat {
    pub fn new(program: &Program, seat: &str) -> Seat {
        Seat(Player::new(program, seat))
    }

    /// Answer what is asked: the first of `answers` on offer, or the first button there is.
    pub fn settle(&mut self, answers: &[&str]) {
        for _ in 0..12 {
            let rows = self.state["authored"]["actions"].rows().iter();
            let open: Vec<Value> = rows
                .filter(|row| row["id"].s().starts_with("answer-"))
                .cloned()
                .collect();
            let Some(first) = open.first() else { return };
            let named = |answer: &&str| open.iter().find(|row| row["label"] == *answer);
            let row = answers.iter().find_map(named).unwrap_or(first);
            assert_eq!(self.press(row["id"].s()), "", "{row}");
        }
    }

    /// Press an action and settle what it asks. The dice decide the rest.
    pub fn does(&mut self, action: &str, answers: &[&str]) -> String {
        let said = self.press(action);
        self.settle(answers);
        said
    }

    /// The same, at a target.
    pub fn does_at(&mut self, action: &str, target: &str, answers: &[&str]) -> String {
        let said = self.press_at(action, target);
        self.settle(answers);
        said
    }

    /// Look behind something here and pick up what it hid.
    pub fn take(&mut self, feature: &str, item: &str) {
        assert_eq!(
            self.send(json!({"type": "examine", "feature": feature})),
            ""
        );
        assert_eq!(self.send(json!({"type": "take", "item": item})), "");
    }

    /// Try an action again until its aim is met: even a big pool can miss. Returns the tries.
    pub fn until(&mut self, aim: &str, action: &str, answers: &[&str]) -> i64 {
        for tries in 1..4 {
            assert_eq!(self.does(action, answers), "");
            if self.aims()[aim] == "complete" {
                return tries;
            }
        }
        panic!("{action} never met {aim}");
    }

    /// Whom an action can be aimed at now.
    pub fn targets(&self, action: &str) -> Value {
        self.offer(action)["targets"].clone()
    }

    pub fn target_names(&self, action: &str) -> Value {
        list(self.targets(action).rows().iter().map(|row| &row["name"]))
    }

    /// The button that lets the foes strike, or the one that ends the turn.
    pub fn next(&self) -> String {
        let foe = self.offer("foe-turn");
        text(&foe.or(self.offer("end-turn"))["id"])
    }

    /// Let the foes here strike, and take it, until the game ends.
    pub fn stand_there(&mut self) {
        for _ in 0..80 {
            if self.state["status"] != "active" {
                return;
            }
            assert_eq!(self.does(&self.next(), &["Take it"]), "");
        }
    }

    pub fn walk(&mut self, places: &[&str]) {
        for place in places {
            assert_eq!(self.go(place), "", "{place}");
        }
    }

    pub fn has(&self, item: &str) -> bool {
        self.carried().has(item)
    }

    pub fn knows(&self, words: &str) -> bool {
        self.state["facts"].to_string().contains(words)
    }

    // --- Charles, who rolls his dice for a pool and spends what they show

    /// End the turn, take what comes, and roll the round.
    pub fn round(&mut self) {
        for _ in 0..12 {
            if self.offer("foe-turn").is_null() {
                break;
            }
            assert_eq!(self.does("foe-turn", &["Take it"]), "");
        }
        if self.state["status"] != "active" {
            return;
        }
        assert_eq!(self.does("end-turn", &[]), "");
        let round = self.offer("round");
        if !round.is_null() && !round.on("blocked") {
            assert_eq!(self.does("round", &["No more"]), "");
        }
    }

    /// Roll rounds until `action` has done what it is for.
    pub fn rounds_until(&mut self, action: &str, done: impl Fn(&Seat) -> bool) {
        for _ in 0..40 {
            if done(self) {
                return;
            }
            let row = self.offer(action);
            if !row.is_null() && !row.on("blocked") {
                self.does(action, &["No more"]);
            } else {
                self.round();
            }
        }
        panic!("{action} never came off");
    }

    pub fn fight(&mut self, attack: &str) {
        for _ in 0..60 {
            let row = self.offer(attack);
            if row.is_null() || !row.on("targets") {
                return;
            }
            if row.on("blocked") {
                self.round();
            } else {
                self.does_at(attack, row["targets"][0]["id"].s(), &[]);
            }
        }
        panic!("the fight never ended");
    }
}

const SURE: [(&str, &str); 4] = [
    ("Force: 2", "Force: 9"),
    ("Scout: 2", "Scout: 9"),
    ("Strength: 3", "Strength: 9"),
    ("Wits: 3", "Wits: 9"),
];
const PUSH: &str = "Yes, roll every die that is not a 6 again";
const HOPELESS: [(&str, &str); 2] = [("Force: 2", "Force: 0"), ("Strength: 3", "Strength: 0")];
const CLEVER: [(&str, &str); 2] = [
    ("    Craft: 4\n", "    Craft: 40\n"),
    ("    Investigate: 1\n", "    Investigate: 40\n"),
];
const LOCK: &str = "Lock the Canonical Frame with three Consents before prompt impact";
/// Every face shows every symbol, he is good at all of it, and the plague is slow.
const FACE: &str = "    - {Brawn: 1, Finesse: 1, Vision: 1, Insight: 1}\n";
pub const GIFTED: [(&str, &str); 14] = [
    ("    - Brawn: 1\n", FACE),
    ("    - Finesse: 1\n", FACE),
    ("    - Vision: 1\n", FACE),
    ("    - Insight: 1\n", FACE),
    ("    - null\n", FACE),
    ("    Brawn: 4\n", "    Brawn: 30\n"),
    ("    Finesse: 2\n", "    Finesse: 30\n"),
    ("    Vision: 2\n", "    Vision: 30\n"),
    ("    Insight: 2\n", "    Insight: 30\n"),
    ("  hp: 15\n  id: pc", "  hp: 400\n  id: pc"),
    ("  sanity: 10\n  traits", "  sanity: 90\n  traits"),
    ("to_hit: 0", "to_hit: -19"),
    ("to_hit: 1", "to_hit: -19"),
    ("to_hit: 2", "to_hit: -19"),
];

#[test]
fn the_bunker_opens_and_the_stalker_is_left_outside() {
    let place = adventure("year_zero_smoke", &SURE);
    let program = place.open(&[]);
    let mut danna = Seat::new(&program, "danna");
    assert!(
        danna.offer("do-go-inside").is_null(),
        "nothing says there is an inside yet"
    );
    danna.until("Open the hatch", "do-force-the-hatch", &[PUSH]);
    assert_eq!(danna.aims()["Get inside"], "in_progress");
    assert!(danna.offer("do-force-the-hatch").on("blocked"));
    assert!(
        danna.offer("do-watch-the-scrub").is_null(),
        "that is done down in the scrub"
    );
    assert_eq!(danna.go("scrub-line"), "");
    danna.until("Spot the stalker", "do-watch-the-scrub", &[PUSH]);
    assert!(danna.offer("attack-strike").on("targets"));
    drop(program);
    let program = place.open(&[]);
    danna.desk.moved_to(&program.address);
    assert_eq!(danna.go("bunker-ridge"), "");
    assert_eq!(danna.does("do-go-inside", &[]), "");
    assert_eq!(danna.state["status"], "won");
}

#[test]
fn noise_brings_the_stalker_up_the_ridge() {
    let place = adventure("year_zero_smoke", &HOPELESS);
    let program = place.open(&[]);
    let mut danna = Seat::new(&program, "danna");
    assert!(!danna.offer("attack-strike").on("targets"));
    for _ in 0..3 {
        assert_eq!(danna.does("do-force-the-hatch", &[]), "");
    }
    assert_eq!(danna.aims()["Open the hatch"], "open");
    assert_eq!(danna.target_names("attack-strike"), json!(["Zone Stalker"]));
    danna.stand_there();
    assert_eq!(danna.state["status"], "lost");
    assert_eq!(held(&danna.state)["hp"], 0);
}

#[test]
fn the_door_and_the_witness_are_handled_quietly() {
    let place = adventure("vampire_smoke", &[("Manipulation: 3", "Manipulation: 9")]);
    let program = place.open(&[]);
    let mut alex = Seat::new(&program, "alex");
    let will = held(&alex.state)["willpower"].n();
    alex.until("Open the door", "talk-talk-the-door-open", &["No"]);
    assert!(
        alex.offer("do-go-in").is_null(),
        "somebody is still watching"
    );
    assert_eq!(alex.go("fire-escape"), "");
    let tries = alex.until("Handle the witness", "talk-dominate-the-witness", &["No"]);
    assert_eq!(held(&alex.state)["willpower"], will - tries);
    assert!(
        alex.offer("talk-dominate-the-witness").is_null(),
        "the witness has gone"
    );
    assert_eq!(alex.go("alley"), "");
    assert_eq!(alex.does("do-go-in", &[]), "");
    assert_eq!(alex.state["status"], "won");
}

#[test]
fn a_broken_masquerade_brings_hunters() {
    let place = adventure(
        "vampire_smoke",
        &[
            ("Strength: 3", "Strength: 0"),
            ("Athletics: 2", "Athletics: 0"),
        ],
    );
    let program = place.open(&[]);
    let mut alex = Seat::new(&program, "alex");
    for _ in 0..3 {
        assert!(!alex.offer("attack-strike").on("targets"));
        assert_eq!(alex.does("do-force-the-door", &["No"]), "");
    }
    assert_eq!(alex.aims()["Open the door"], "open");
    assert_eq!(alex.target_names("attack-strike"), json!(["Hunter Cell"]));
    alex.stand_there();
    assert_eq!(alex.state["status"], "lost");
}

#[test]
fn one_agent_locks_the_canonical_frame() {
    let place = adventure("lattice_handshake", &CLEVER);
    let program = place.open(&[]);
    let mut me = Seat::new(&program, "composer");
    assert_eq!(me.does("talk-ask-the-membrane", &[]), "");
    assert!(
        me.offer("talk-ask-the-membrane").is_null(),
        "it says it once"
    );
    assert_eq!(me.does("talk-hear-the-trace", &[]), "");
    assert_eq!(me.does("talk-ground-the-trace", &["No, let it stand"]), "");
    assert_eq!(me.aims()["Ground the Orphan Trace"], "complete");
    assert_eq!(held(&me.state)["free"], 2);
    assert_eq!(me.go("overflow-bay"), "");
    me.take("tool-dump", "hook-diff");
    assert_eq!(me.does("use-hook-diff", &[]), "");
    assert_eq!(held(&me.state)["free"], 3);
    assert!(me.offer("use-hook-diff").is_null(), "it burns out");
    assert_eq!(me.does("propose", &["Craft", "No, let it stand"]), "");
    for _ in 0..3 {
        assert_eq!(me.does("end-turn", &[]), "");
        assert_eq!(me.does("consent", &["Investigate", "No, let it stand"]), "");
    }
    assert_eq!(me.state["status"], "won");
    assert_eq!(me.aims()[LOCK], "complete");
}

#[test]
fn the_prompt_lands_on_an_open_frame() {
    let place = adventure("lattice_handshake", &[]);
    let program = place.open(&[]);
    let mut me = Seat::new(&program, "scout");
    for _ in 0..6 {
        assert_eq!(me.does("end-turn", &[]), "");
    }
    assert_eq!(me.state["status"], "lost");
    assert_eq!(me.aims()[LOCK], "failed");
}

#[test]
fn one_relay_locks_the_beacon_frame() {
    let place = adventure("signal_accord", &[]);
    let program = place.open(&[]);
    let mut me = Seat::new(&program, "composer");
    assert_eq!(me.does("talk-hear-the-ghost", &[]), "");
    assert_eq!(me.go("scrap-cache"), "");
    assert_eq!(me.does("do-read-the-signature", &[]), "");
    me.take("telemetry-dump", "hook-cite");
    assert_eq!(me.does("use-hook-cite", &[]), "");
    let bearing = "Last good bearing was 041 true before the scrub";
    let ledger = by_id(&me.state["authored"]["zones"], "ledger");
    assert!(ledger["cards"]
        .rows()
        .iter()
        .any(|card| card["label"] == bearing));
    assert_eq!(me.go("relay-core"), "");
    assert_eq!(me.does("talk-name-the-ghost", &[]), "");
    assert_eq!(me.aims()["Settle what the Ghost Accord is"], "complete");
    assert_eq!(me.press("propose"), "");
    let mut rows = me.state["authored"]["actions"].rows().iter();
    let line = rows
        .find(|row| row.get_or("write", Value::Null).truthy())
        .expect("a line to write on");
    let written = json!({
        "type": "kernel_action", "action": line["id"], "text": "Bearing 041 true, on the 19.2 carrier",
    });
    assert_eq!(me.send(written), "");
    me.settle(&["Cite a fact on the Ledger", bearing]);
    assert_eq!(
        by_id(&me.state["authored"]["tracks"], "drift")["current"],
        0
    );
    assert_eq!(me.does("end-turn", &[]), "");
    assert_eq!(me.does("seal", &[]), "");
    assert_eq!(me.state["status"], "won");
    assert_eq!(
        me.aims()["Lock the Beacon Frame before blackout"],
        "complete"
    );
}

#[test]
fn the_signal_dies_on_an_open_frame() {
    let place = adventure("signal_accord", &[]);
    let program = place.open(&[]);
    let mut me = Seat::new(&program, "critic");
    for _ in 0..6 {
        assert_eq!(me.does("end-turn", &[]), "");
    }
    assert_eq!(me.state["status"], "lost");
    assert_eq!(me.aims()["Lock the Beacon Frame before blackout"], "failed");
}

#[test]
fn silver_and_a_prayer_clear_the_way_to_the_angel() {
    let place = adventure("army-of-the-damned", &[("against: 10", "against: 1")]);
    let program = place.open(&[]);
    let mut me = Seat::new(&program, "pc");
    me.take("fallen-coach", "silver-bullet");
    assert!(
        me.offer("use-silver-bullet").on("blocked"),
        "there is no rider to fire it at yet"
    );
    assert_eq!(me.go("castle-falkenrath"), "");
    assert_eq!(me.does("do-listen-at-the-gate", &[]), "");
    assert_eq!(me.go("silbern"), "");
    assert_eq!(me.does("talk-ask-about-the-angel", &[]), "");
    assert_eq!(me.go("shadowgrange"), "");
    let fork = me.offer("talk-ask-for-the-fork");
    assert!(fork.is_null() || fork.on("blocked"));
    assert_eq!(me.does("use-silver-bullet", &[]), "");
    assert_eq!(me.does("talk-ask-for-the-fork", &[]), "");
    assert_eq!(me.does("talk-tell-her-about-siegfried", &[]), "");
    assert_eq!(me.aims()["Retrieve the Tuning Fork"], "complete");
    assert_eq!(me.go("maurer-estate"), "");
    assert!(!me.go("hall").is_empty(), "the dead stand in the way");
    assert_eq!(me.does("use-holy-symbol", &[]), "");
    assert_eq!(me.go("hall"), "");
    assert_eq!(me.does("talk-tell-him-she-lives", &[]), "");
    assert!(!me.offer("attack-strike").on("targets"));
    assert_eq!(
        me.aims()["Stop the Creation of the Undead Army"],
        "complete"
    );
    assert_eq!(me.does("use-tuning-fork", &[]), "");
    assert_eq!(me.state["status"], "won");
}

#[test]
fn the_first_vampire_on_the_pass_can_end_it() {
    let place = adventure(
        "army-of-the-damned",
        &[("hp: 10, ac: 12, to_hit: 1", "hp: 90, ac: 12, to_hit: 30")],
    );
    let program = place.open(&[]);
    let mut me = Seat::new(&program, "pc");
    assert!(me.offer("attack-strike").on("targets"));
    for _ in 0..40 {
        if me.state["status"] == "active" {
            let foe = me.targets("attack-strike")[0]["id"].clone();
            me.does_at("attack-strike", foe.s(), &[]);
        }
    }
    assert_eq!(me.state["status"], "lost");
}

#[test]
fn the_house_is_cleared_with_its_own_dagger() {
    let place = adventure(
        "the_haunting",
        &[
            // He is very good at a few things, so the dice cannot hide the way through.
            (
                "    Fighting (Brawl): 30\n    ",
                "    Fighting (Brawl): 99\n    ",
            ),
            ("    Library Use: 15\n    ", "    Library Use: 99\n    "),
            ("DEX: 60", "DEX: 99"),
            ("hp: 9\n", "hp: 1\n"),
        ],
    );
    let program = place.open(&[]);
    let mut me = Seat::new(&program, "pc");
    assert_eq!(me.does("talk-ask-knott", &[]), "");
    assert_eq!(me.go("central-library"), "");
    for _ in 0..4 {
        if me.aims()["Research the house's history"] != "complete" {
            assert_eq!(me.does("do-search-the-library", &["Leave it there"]), "");
        }
    }
    assert_eq!(me.aims()["Research the house's history"], "complete");
    me.walk(&[
        "knott-office",
        "the-neighborhood",
        "corbitt-house",
        "house-ground",
    ]);
    me.take("cupboard", "corbitt-diaries");
    assert_eq!(me.does("use-corbitt-diaries", &[]), "");
    assert_eq!(me.go("house-upper"), "");
    for _ in 0..4 {
        if me.offer("use-corbitts-dagger").is_null() {
            assert_eq!(me.does("do-catch-the-dagger", &["Leave it there"]), "");
        }
    }
    assert!(
        me.offer("use-corbitts-dagger").on("blocked"),
        "he is not here"
    );
    assert_eq!(me.go("house-ground"), "");
    assert_eq!(me.go("house-basement"), "");
    assert!(
        !me.offer("attack-strike").on("targets"),
        "nothing stirs until the wall is opened"
    );
    assert_eq!(me.does("do-open-the-wall", &[]), "");
    for _ in 0..30 {
        let rats = me.targets("attack-strike");
        if !rats.truthy() {
            break;
        }
        if me.offer("attack-strike").on("blocked") {
            me.does(&me.next(), &["Dodge"]);
        } else {
            me.does_at("attack-strike", rats[0]["id"].s(), &["Fighting (Brawl)"]);
        }
    }
    assert_eq!(me.does("do-crawl-into-the-dark", &[]), "");
    assert_eq!(
        me.target_names("attack-strike"),
        json!(["Walter Corbitt, Undead Fiend"])
    );
    for _ in 0..10 {
        if me.aims()["Dispose of Walter Corbitt"] == "complete" {
            break;
        }
        if me.offer("use-corbitts-dagger").on("blocked") {
            me.does(&me.next(), &["Dodge"]);
        } else {
            me.does("use-corbitts-dagger", &["Leave it there"]);
        }
    }
    assert_eq!(me.aims()["Dispose of Walter Corbitt"], "complete");
    me.walk(&[
        "house-ground",
        "corbitt-house",
        "the-neighborhood",
        "knott-office",
    ]);
    assert_eq!(me.does("talk-report-to-knott", &[]), "");
    assert_eq!(me.state["status"], "won");
}

#[test]
fn the_bell_is_silenced_and_charles_walks_out() {
    let place = adventure("nightmare_dicebound", &GIFTED);
    let program = place.open(&[]);
    let mut me = Seat::new(&program, "pc");
    assert_eq!(me.does("round", &[]), "");
    assert_eq!(me.does("talk-question-the-skiffman", &[]), "");
    assert!(
        me.offer("talk-take-the-knife").is_null(),
        "he has not refused yet"
    );
    me.rounds_until("talk-ask-for-the-knife", |me| {
        me.has("knife") || !me.offer("talk-take-the-knife").is_null()
    });
    assert_eq!(me.does("talk-send-him-away", &[]), "");
    assert!(
        me.offer("talk-send-him-away").is_null(),
        "the skiff has gone"
    );
    assert!(me.has("knife"));
    me.rounds_until("do-open-the-crate", |me| me.has("crowbar"));
    me.rounds_until("do-open-the-barrel", |me| me.has("harbour-chart"));
    me.walk(&["the-causeway"]);
    me.take("rubbish-bin", "lodging-receipt");
    assert_eq!(me.does("use-lodging-receipt", &[]), "");
    assert!(me.knows("Room 3"));
    me.rounds_until("do-break-the-kiosk-door", |me| me.knows("stands open"));
    me.walk(&["the-kiosk"]);
    me.rounds_until("do-crack-the-safe", |me| me.has("chapel-gate-key"));
    me.walk(&["the-causeway", "the-town-square"]);
    assert_eq!(me.does("equip-knife", &[]), "");
    me.fight("attack-quick-slash");
    assert_eq!(me.does("talk-hear-quilp", &[]), "");
    me.walk(&["the-side-street", "the-warehouse"]);
    me.rounds_until("do-break-the-red-seal", |me| me.has("red-seal-scrap"));
    me.take("watchman-desk", "jamerson-page-3");
    assert_eq!(me.does("use-jamerson-page-3", &[]), "");
    me.walk(&["the-side-street", "the-inn", "the-inn-room"]);
    me.take("desk", "jamerson-notes");
    me.rounds_until("use-jamerson-notes", |me| {
        me.aims()
            .get_or("Decipher Jamerson's Messages", Value::Null)
            == "complete"
    });
    assert_eq!(me.aims()["Find Jamerson's Lodgings"], "complete");
    me.walk(&["the-inn", "the-kitchen", "the-basement"]);
    assert!(
        !me.go("the-smugglers-tunnels").is_empty(),
        "the door is still a wall"
    );
    me.rounds_until("do-feel-along-the-bricks", |me| {
        me.knows("hidden door in the larder")
    });
    me.walk(&["the-smugglers-tunnels"]);
    me.fight("attack-quick-slash");
    me.take("dock-grate", "jamersons-journal");
    assert_eq!(me.does("use-jamersons-journal", &[]), "");
    assert_eq!(me.aims()["Find Jamerson's Fate"], "complete");
    me.walk(&["the-crypt"]);
    assert_eq!(me.does("do-study-the-shrine", &[]), "");
    assert!(
        !me.go("the-old-ones-chamber").is_empty(),
        "it wants the seal"
    );
    me.walk(&["minster-abbey"]);
    me.take("altar", "jamerson-page-8");
    assert_eq!(me.does("use-jamerson-page-8", &[]), "");
    assert_eq!(me.aims()["Uncover Evidence"], "complete");
    me.take("cassock-chest", "preacher-seal");
    me.walk(&["the-town-square"]);
    let points = held(&me.state)["face_points"].n();
    assert_eq!(me.does("talk-pay-quilp", &[]), "");
    assert_eq!(held(&me.state)["face_points"], points + 3);
    me.walk(&["minster-abbey", "the-crypt", "the-old-ones-chamber"]);
    assert_eq!(me.does("do-break-the-circle", &[]), "");
    me.walk(&["the-crypt", "minster-abbey", "the-town-square"]);
    me.rounds_until("do-look-for-the-crack", |me| me.knows("hairline crack"));
    me.fight("attack-hard-stab");
    assert_eq!(me.aims()["Silence the Bell"], "complete");
    assert!(me.has("escape-key"));
    me.walk(&[
        "the-fish-market",
        "the-back-alley",
        "the-garden",
        "the-forest",
    ]);
    assert_eq!(me.does("do-leave-minster", &[]), "");
    assert_eq!(me.aims()["Escape Minster"], "complete");
    assert_eq!(me.state["status"], "won");
}

#[test]
fn the_dock_does_not_wait() {
    let place = adventure(
        "nightmare_dicebound",
        &[("  hp: 15\n  id: pc", "  hp: 2\n  id: pc")],
    );
    let program = place.open(&[]);
    let mut me = Seat::new(&program, "pc");
    assert_eq!(me.does("round", &[]), "");
    assert!(!me.offer("talk-send-him-away").is_null());
    for _ in 0..3 {
        assert!(!me.offer("attack-fist-brawn").on("targets"));
        me.round();
    }
    assert!(
        me.offer("talk-send-him-away").is_null(),
        "he cast off by himself"
    );
    me.round();
    assert_eq!(
        me.state["authored"]["journey"]["climate"]["label"],
        "Red fog"
    );
    me.round();
    assert_eq!(
        me.target_names("attack-fist-brawn"),
        json!(["Red Townsman"])
    );
    for _ in 0..60 {
        if me.state["status"] == "active" {
            me.round();
        }
    }
    assert_eq!(me.state["status"], "lost");
}

/// Reach the door at the end of the corridor with one action, pressed until it works.
fn through_the_corridor(action: &str, at_a_target: bool) {
    let change = ("hp: 6\n    max_hp: 6", "hp: 60\n    max_hp: 60");
    let place = adventure("fixtures/tiny_minimal", &[change]);
    let program = place.open(&[]);
    let mut mira = Seat::new(&program, "mira");
    for _ in 0..80 {
        if mira.state["status"] != "active" {
            break;
        }
        let offer = mira.offer(action);
        let said = if offer.on("blocked") {
            let foe = mira.offer("foe-turn");
            let strikes = !foe.is_null() && !foe.on("blocked");
            mira.does(if strikes { "foe-turn" } else { "end-turn" }, &[])
        } else if at_a_target {
            mira.does_at(action, offer["targets"][0]["id"].s(), &[])
        } else {
            mira.does(action, &[])
        };
        assert_eq!(said, "");
    }
    assert_eq!(mira.state["status"], "won");
    assert_eq!(mira.aims()["Reach the door"], "complete");
}

#[test]
fn the_corridor_lets_mira_slip_past_to_the_door() {
    through_the_corridor("do-slip-past", false);
}

#[test]
fn the_corridor_lets_mira_fight_to_the_door() {
    through_the_corridor("attack-strike", true);
}
