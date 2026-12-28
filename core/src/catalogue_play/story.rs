//! Endings and rewards that the shipped cases keep in the engine and not in
//! their scenario files. They are the same words and names the saves carry.

use serde_json::{json, Value};

use super::table::{tagged, Table};
use super::value::*;

/// Learning a fact finishes an aim.
const AIMS: &[(&str, &str)] = &[
    ("lodging-found", "Find Jamerson's Lodgings"),
    ("notes-deciphered", "Decipher Jamerson's Messages"),
    ("sigil-true", "Read the sigil"),
    ("abomata-fallen", "Silence the Bell"),
    ("jamerson-found", "Find Jamerson's Fate"),
    ("jamerson-found", "Find Jamerson's Body"),
    ("jamerson-found", "Find Jamerson"),
];
const EVIDENCE: &[&str] = &["evidence-chapel", "evidence-warehouse", "evidence-crypt"];
/// The fight that starts the escape, and what comes of it.
const LAST_FIGHT: &str = "bell-horror";
const REWARDS: &[&str] = &["escape-key", "mayors-letter"];
const WAYS_OUT: &[&str] = &[
    "the-garden",
    "the-forest",
    "the-dock",
    "the-causeway",
    "the-town-square",
    "the-side-street",
    "the-fish-market",
    "the-back-alley",
];
const ROUT: &str = "The Sealed Abomata falls in the square. An escape key and the mayor's \
    letter drop from the ruin. Hell breaks loose — take the forest door, or \
    the abandoned skiff if you put the skiffman overboard.";

impl Table {
    /// Finish an aim once.
    pub(super) fn finish_aim(&mut self, name: &str) -> bool {
        let aim = &self.campaign["objectives"][name];
        if self.campaign["objectives"].get(name).is_none() || aim["status"] == "complete" {
            return false;
        }
        self.objective(&json!({"name": name, "status": "complete"}));
        true
    }

    /// A fact somebody has just learned may finish an aim.
    pub(super) fn fact_finishes(&mut self, who: &str, fact: &str) {
        for (known, aim) in AIMS {
            if *known == fact {
                self.finish_aim(aim);
            }
        }
        if EVIDENCE.contains(&fact) && EVIDENCE.iter().all(|fact| self.knows_fact(who, fact)) {
            self.finish_aim("Uncover Evidence");
        }
    }

    /// Whether this foe's fall can end the case.
    pub(super) fn last_foe(foe: &Value) -> bool {
        foe["data"]["encounter"] == LAST_FIGHT
    }

    /// The last fight is won and the missing man is found: the escape begins.
    pub(super) fn finish_case(&mut self, who: &str) {
        let found = self.knows_fact(who, "jamerson-found")
            || AIMS.iter().any(|(fact, aim)| {
                *fact == "jamerson-found"
                    && self.campaign["objectives"][*aim]["status"] == "complete"
            });
        let fallen = self
            .of_kind("enemy")
            .any(|foe| Self::last_foe(foe) && !Self::alive(foe));
        if self.campaign["status"] != "active"
            || !found
            || !fallen
            || self.knows_fact(who, "abomata-fallen")
        {
            return;
        }
        for reward in REWARDS {
            if self.carried(who, reward).is_some() {
                continue;
            }
            self.grant(who, &json!(reward));
            let object = self.object(reward).map(|object| raw_text(&object["id"]));
            if let Some(object) = object {
                let data = self.data_mut(&object);
                data["held_by"] = json!(who);
                data["at"] = Value::Null;
            }
        }
        self.finish_aim("Silence the Bell");
        if self.impart(who, "abomata-fallen") {
            self.facts_learned(who, &["abomata-fallen".to_string()]);
        }
        let ways: Vec<String> = WAYS_OUT.iter().map(|way| (*way).to_string()).collect();
        self.learn_places(who, &ways);
        let told = json!({
            "kind": "rout", "actor": who, "line": ROUT, "encounter": LAST_FIGHT,
            "granted": REWARDS,
        });
        self.event("rout", told.clone());
        self.results.push(tagged("rout", told));
        // The fight ends here and the lesser foes scatter, so the roads open.
        let scene = self.scene_mut(who);
        scene["threat"] = json!(false);
        drop_key(scene, "combat_round");
        drop_key(self.data_mut(who), "pending_attack");
        self.reset_reactions(who);
        let rest: Vec<String> = self
            .foes_here()
            .into_iter()
            .filter(|foe| !Self::last_foe(foe))
            .map(|foe| raw_text(&foe["id"]))
            .collect();
        for foe in rest {
            self.data_mut(&foe)["location"] = Value::Null;
        }
    }
}
