//! What the pack import reads out of an adventure's own text.

use enedi_core::pack_harvest::{
    body_harvest_to_ops, handout_markers, harvest_adventure_body, kit_from_pdf_text,
};
use serde_json::Value;

const APPENDIX: &str = r#"Appendix 1:
Monster/NPC
Statistics
Bandit
Medium humanoid (any race), any non-lawful alignment

Armor Class 12 (leather armor)
Hit Points 11 (2d8 + 2)
Speed 30 ft.

Senses passive Perception 10
Languages any one language (usually Common)
Challenge 1/8 (25 XP)
Actions
Scimitar. Melee Weapon Attack: +3 to hit, reach 5 ft., one target.
Hit: 4 (1d6 + 1) slashing damage.
Light Crossbow. Ranged Weapon Attack: +3 to hit, range 80 ft./320
ft., one target. Hit: 5 (1d8 + 1) piercing damage.

Jeralla, Sorcerer
Medium humanoid (dragonborn), chaotic evil

Armor Class 13 (mage armor)
Hit Points 21 (5d6 + 5)
Speed 30 ft.

Challenge 2 (450 XP)

Actions
Dagger. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.
Hit: 4 (1d4 + 2) piercing damage.

Player Handout 1

Map 1: Grimshackle Jail
"#;

const ROOMS: &str = r#"Death House

Areas of the House

1. Entrance
A cold foyer. Wolves howl outside. Combat may erupt if the pack enters.

2. Main Hall
A grand staircase rises into darkness. Make a DC 12 Wisdom (Perception) check.

3. Den of Wolves
Three wolves lurk here waiting to attack.

4. Kitchen and Pantry
Rusty knives and spoiled meat.

5. Dining Room
A long table set for a feast that never came.

Appendix 1:
Monster/NPC
Statistics
Wolf
Medium beast, unaligned
Armor Class 13
Hit Points 11 (2d8 + 2)
Challenge 1/4 (50 XP)
Actions
Bite. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.
Hit: 7 (2d4 + 2) piercing damage.
"#;

const PARTS: &str = r#"Outlaws of the Test Route

Part 1: Riot in Phlan
Podol Plaza erupts as citizens protest.

Caravan Looters
A small group of five commoners break away from the mob.
Players wishing to avoid a fight can attempt a DC 15 Charisma check (Persuasion).

Part 2: Grimshackle Jail
The characters travel to a private prison.

The Outlaw Prisoner
Picking the lock requires a successful DC 15 Dexterity check.

Part 3: Kings Pyre
The rest of the adventure takes place at the ruined statue.

1. Dead Cleric
A dead cleric of Helm is lashed to a tree.
Kobolds watch from the brush.

2. Kobold Camp
Jeralla keeps an owlbear chained here. Combat is likely if the camp wakes.

Poisonous Toadstools
A patch of striped toadstools grows near the back of the cave.
Any creature ingesting them must succeed on a DC 11 Constitution saving throw.

Part 4: Orc Assault
The cult sends an orc war band.

Encounter 1. Orc Shock Troops
A small group of orcs assaults the characters.

Treasure Awards
Item Name   GP Value
Sahnd Krulek’s tent   125
Kobold treasure (area 4)  50

Faction Assignment (Harpers): Capturing the spy Sharrak satisfies this assignment.
Faction Assignment (Zhentarim): Capturing Krulek alive satisfies this assignment.

Appendix 1:
Monster/NPC
Statistics
Bandit
Medium humanoid (any race), any non-lawful alignment
Armor Class 12 (leather armor)
Hit Points 11 (2d8 + 2)
Challenge 1/8 (25 XP)
Actions
Scimitar. Melee Weapon Attack: +3 to hit, reach 5 ft., one target.
Hit: 4 (1d6 + 1) slashing damage.

Commoner
Medium humanoid (any race), any alignment
Armor Class 10
Hit Points 4 (1d8)
Challenge 0 (10 XP)
Actions
Club. Melee Weapon Attack: +2 to hit, reach 5 ft., one target.
Hit: 2 (1d4) bludgeoning damage.

Orc
Medium humanoid (orc), chaotic evil
Armor Class 13 (hide armor)
Hit Points 15 (2d8 + 6)
Challenge 1/2 (100 XP)
Actions
Greataxe. Melee Weapon Attack: +5 to hit, reach 5 ft., one target.
Hit: 9 (1d12 + 3) slashing damage.

Owlbear
Large monstrosity, unaligned
Armor Class 13 (natural armor)
Hit Points 59 (7d10 + 21)
Challenge 3 (700 XP)
Actions
Beak. Melee Weapon Attack: +7 to hit, reach 5 ft., one creature.
Hit: 10 (1d10 + 5) piercing damage.

Jeralla, Sorcerer
Medium humanoid (dragonborn), chaotic evil
Armor Class 13 (mage armor)
Hit Points 21 (5d6 + 5)
Challenge 2 (450 XP)
Actions
Dagger. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.
Hit: 4 (1d4 + 2) piercing damage.
"#;

fn kinds<'a>(harvest: &'a Value, kind: &str) -> Vec<&'a Value> {
    let places = harvest["locations"].as_array().unwrap().iter();
    places.filter(|place| place["kind"] == kind).collect()
}

fn fights(harvest: &Value) -> usize {
    let fights = harvest["encounters"].as_array().unwrap().iter();
    let manned = |fight: &&Value| {
        fight["enemies"]
            .as_array()
            .is_some_and(|foes| !foes.is_empty())
    };
    fights.filter(manned).count()
}

#[test]
fn stat_blocks_become_foes_a_named_person_and_the_handouts() {
    let kit = kit_from_pdf_text(APPENDIX);
    let bandit = &kit["enemies"]["bandit"];
    assert_eq!(bandit["name"], "Bandit");
    assert_eq!((&bandit["hp"], &bandit["ac"]), (&11.into(), &12.into()));
    assert_eq!(bandit["to_hit"], 3);
    assert!(bandit["damage"].as_str().unwrap().contains("1d6"));
    assert_eq!(bandit["attack_table"].as_array().unwrap().len(), 2);
    assert_eq!(bandit["attack_table"][1]["name"], "Light Crossbow");
    assert_eq!(bandit["attack_table"][1]["damage"], "1d8+1");
    assert_eq!(kit["enemies"]["jeralla-sorcerer"]["tier"], "elite");
    assert_eq!(kit["npcs"]["jeralla-sorcerer"]["name"], "Jeralla");
    let markers = handout_markers(APPENDIX);
    let named = |start: &str| {
        let name = |row: &Value| row["name"].as_str().unwrap().starts_with(start);
        markers.iter().any(name)
    };
    assert!(named("Player Handout 1") && named("Map 1"), "{markers:?}");
}

#[test]
fn numbered_rooms_become_places_without_any_parts() {
    let kit = kit_from_pdf_text(ROOMS);
    let harvest = harvest_adventure_body(ROOMS, &kit["enemies"], "Death House");
    assert!(kinds(&harvest, "area").len() >= 5, "{harvest}");
    assert!(!harvest["starting_location"].as_str().unwrap().is_empty());
}

#[test]
fn parts_hold_their_checks_fights_aims_and_treasure() {
    let kit = kit_from_pdf_text(PARTS);
    let harvest = harvest_adventure_body(PARTS, &kit["enemies"], "");
    assert_eq!(kinds(&harvest, "part").len(), 4, "{harvest}");
    assert!(kinds(&harvest, "area").len() >= 2, "{harvest}");
    assert!(!harvest["starting_location"].as_str().unwrap().is_empty());
    let places = harvest["locations"].as_array().unwrap().iter();
    let features: Vec<String> = places
        .flat_map(|place| place["features"].as_array().into_iter().flatten())
        .map(|feature| feature["name"].as_str().unwrap().to_lowercase())
        .collect();
    for wanted in ["dc 15", "toadstool"] {
        let found = features.iter().any(|name| name.contains(wanted));
        assert!(found, "{wanted}: {features:?}");
    }
    assert!(fights(&harvest) >= 1, "{harvest}");
    assert!(harvest["objectives"].as_array().unwrap().len() >= 2);
    assert!(!harvest["items"].as_object().unwrap().is_empty());
    let ops = body_harvest_to_ops(&harvest);
    assert!(ops.iter().any(|op| op["op"] == "remove"), "{ops:?}");
    for list in ["locations", "encounters", "objectives"] {
        let added = |op: &Value| op["op"] == "upsert" && op["collection"] == list;
        assert!(ops.iter().any(added), "{list}: {ops:?}");
    }
}
