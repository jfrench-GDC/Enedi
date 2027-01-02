//! Every static problem in a journeys section, with the control that owns it
//! and what to do about it.
use super::chains::{endless_alarm, endless_arrival};
use super::expand::{aims_at_target, expand};
use super::{
    Boost, Check, Deed, Dice, Effect, Harm, Journeys, Need, Sharper, Who, AIM_STATUSES, VERSION,
};
use crate::diagnostic::{Diagnostic, Repair, INVALID};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

struct Report<'a> {
    known: BTreeMap<&'static str, BTreeSet<String>>,
    doc: &'a Value,
    found: Vec<Diagnostic>,
}

/// Where a list of effects runs decides what it may ask for.
#[derive(Clone, Copy, PartialEq)]
enum Site {
    /// A player chose this and there may be a target.
    Chosen { target: bool },
    /// Nobody chose this, so nothing can roll or be aimed.
    Automatic,
}

impl Report<'_> {
    fn say(&mut self, path: &str, message: impl Into<String>, repair: impl Into<String>) {
        self.found.push(
            Diagnostic::error(format!("journeys.{path}"), INVALID, message)
                .repaired_by(Repair::Advice(repair.into())),
        );
    }

    fn known(&mut self, path: &str, kind: &'static str, id: &str) {
        let (word, home) = match kind {
            "resources" => ("number", "Add one on the Tracks tab"),
            "tracks" => ("clock", "Add one on the Tracks tab"),
            "conditions" => ("status", "Name one under World"),
            "facts" => ("fact", "Add one on the Tracks tab"),
            "zones" => ("pile", "Add one on the Piles tab"),
            "cards" => ("card", "Add one on the Cards tab"),
            "procedures" => ("action", "Add one on the Engine page"),
            "places" => ("place", "Name one under Travel"),
            "climates" => ("climate", "Name one under World"),
            "items" => ("item", "Name one under Kit"),
            "tags" => ("tag", "Put one on an item under Kit"),
            "slots" => ("place to wear things", "Name one under Kit"),
            "tables" => ("roll table", "Name one under World"),
            "tokens" => ("token", "Name one under World"),
            "rewards" => ("reward", "Name one under Growth"),
            "spots" => ("place on the body", "Name one under Injuries"),
            "injuries" => ("injury", "Name one under Injuries"),
            "handed" => (
                "thing to hand on",
                "Choose a number, a clock, a token or an item",
            ),
            "conflicts" => ("conflict", "Name one under Conflicts"),
            "projects" => ("project", "Name one under Projects"),
            "powers" => ("power", "Name one under Powers"),
            "careers" => ("career", "Name one under Careers"),
            "advances" => ("advance", "Name one under Careers"),
            "studies" => ("study", "Name one under Careers"),
            "bonds" => ("bond", "Name one under Bonds"),
            "abouts" => (
                "person or faction",
                "Add a person to the adventure, or name a faction under Bonds",
            ),
            "said" => ("addition to the story", "Add one to a scene under Scenes"),
            "aims" => ("aim", "Add one to the adventure"),
            "foes" => ("foe", "Name one under Fights"),
            "features" => ("thing to find", "Add one to a place in the adventure"),
            "people" => ("character", "Add one to the adventure"),
            "encounters" => ("encounter", "Add one to the adventure"),
            _ => ("entry", "Add it first"),
        };
        if id.trim().is_empty() {
            self.say(
                path,
                format!("Choose a {word}."),
                format!("Choose one here. {home} if there is none."),
            );
        } else if !self.known.get(kind).is_some_and(|ids| ids.contains(id)) {
            self.say(
                path,
                format!("The {word} this uses is gone."),
                format!("Choose another {word}, or remove this."),
            );
        }
    }

    fn each_place(&self, resource: &str) -> bool {
        (self.doc["resources"].as_array().into_iter().flatten())
            .any(|row| row["id"] == *resource && row["owner"] == "location")
    }

    fn personal(&mut self, path: &str, resource: &str) {
        let row = self
            .doc
            .get("resources")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(resource));
        let shared = row
            .and_then(|row| row.get("owner"))
            .and_then(Value::as_str)
            .is_some_and(|owner| owner != "personal");
        if shared {
            self.say(
                path,
                "The whole table shares this number, so one character cannot lose their own.",
                "Choose a number each character keeps.",
            );
        }
    }

    fn dice(&mut self, path: &str, dice: &Dice) {
        if !(1..=100).contains(&dice.count) || !(2..=1000).contains(&dice.sides) {
            self.say(
                path,
                "Roll between 1 and 100 dice with 2 to 1000 sides.",
                "Change the dice.",
            );
        }
    }

    fn need(&mut self, path: &str, need: &Need, target: bool) {
        let aimed = matches!(
            need,
            Need::Resource {
                who: Who::Target,
                ..
            } | Need::Status {
                who: Who::Target,
                ..
            } | Need::Bond {
                who: Who::Target,
                ..
            }
        );
        if aimed && !target {
            self.say(
                path,
                "Nothing here has a target.",
                "Ask this of the acting character.",
            );
        }
        match need {
            Need::Resource { resource, .. } => self.known(path, "resources", resource),
            Need::Clock { track, .. } => self.known(path, "tracks", track),
            Need::Fact { fact, .. } => self.known(path, "facts", fact),
            Need::Status { status, .. } => self.known(path, "conditions", status),
            Need::Climate { climate, .. } => self.known(path, "climates", climate),
            Need::Place { place, .. } => self.known(path, "places", place),
            Need::Item { item, .. } => self.known(path, "items", item),
            Need::Tag { tag, .. } => self.known(path, "tags", tag),
            Need::Hurt { injury, spot, .. } => {
                if !injury.is_empty() {
                    self.known(path, "injuries", injury);
                }
                if !spot.is_empty() {
                    self.known(path, "spots", spot);
                }
            }
            Need::Career { career, .. } => {
                if !career.is_empty() {
                    self.known(path, "careers", career);
                }
            }
            Need::Conflict { conflict, .. } => {
                if !conflict.is_empty() {
                    self.known(path, "conflicts", conflict);
                }
            }
            Need::Project { project, .. } => self.known(path, "projects", project),
            Need::Away { .. } => {}
            Need::Power { power, .. } => self.known(path, "powers", power),
            Need::Advance { advance, .. } => self.known(path, "advances", advance),
            Need::Bond { bond, about, .. } => {
                self.known(path, "bonds", bond);
                if !about.is_empty() {
                    self.known(path, "abouts", about);
                }
            }
            Need::Said { said, .. } => self.known(path, "said", said),
            Need::Reward { reward, .. } => self.known(path, "rewards", reward),
            Need::Token { token, .. } => self.known(path, "tokens", token),
            Need::Foe { .. } => {}
        }
    }

    fn effects(&mut self, path: &str, list: &[Effect], site: Site) {
        for (index, effect) in list.iter().enumerate() {
            let path = format!("{path}.{index}");
            let who = match effect {
                Effect::Change { who, .. }
                | Effect::Status { who, .. }
                | Effect::Injure { who, .. }
                | Effect::Bond { who, .. }
                | Effect::Die { who }
                | Effect::Dismiss { who }
                | Effect::Teach { who, .. }
                | Effect::Break { who, .. }
                | Effect::Gain { who, .. }
                | Effect::Lose { who, .. }
                | Effect::Token { who, .. } => *who,
                _ => Who::Actor,
            };
            if who == Who::Target && site != (Site::Chosen { target: true }) {
                self.say(
                    &path,
                    "Nothing here has a target.",
                    "Choose the acting character or the party.",
                );
            }
            let rolls = matches!(
                effect,
                Effect::Table { .. } | Effect::Change { dice: Some(_), .. }
            );
            if rolls && site == Site::Automatic {
                self.say(
                    &path,
                    "This happens without a player, so nobody can roll for it.",
                    "Use a fixed amount.",
                );
            }
            match effect {
                Effect::Change {
                    resource, by, dice, ..
                } => {
                    self.known(&path, "resources", resource);
                    if *by == 0 {
                        self.say(&path, "This changes nothing.", "Set an amount.");
                    }
                    if let Some(dice) = dice {
                        self.dice(&path, dice);
                    }
                }
                Effect::Injure { injury, spot, .. } => {
                    self.known(&path, "injuries", injury);
                    if !spot.is_empty() {
                        self.known(&path, "spots", spot);
                    }
                }
                Effect::Bond {
                    bond,
                    by,
                    about,
                    ends,
                    who,
                } => {
                    self.known(&path, "bonds", bond);
                    if !about.is_empty() {
                        self.known(&path, "abouts", about);
                    } else if *who != Who::Target && site != (Site::Chosen { target: true }) {
                        self.say(
                            &path,
                            "This does not say whom the bond is with.",
                            "Choose a person or a faction.",
                        );
                    }
                    if *by == 0 && !ends {
                        self.say(&path, "This changes nothing.", "Set an amount, or end it.");
                    }
                }
                Effect::Mark { study, .. } => self.known(&path, "studies", study),
                Effect::Conflict { conflict, .. } => self.known(&path, "conflicts", conflict),
                Effect::Project { project, .. } => self.known(&path, "projects", project),
                Effect::Away { .. } => {}
                Effect::Teach { power, .. } => self.known(&path, "powers", power),
                Effect::Break { power, .. } => {
                    if !power.is_empty() {
                        self.known(&path, "powers", power);
                    }
                }
                Effect::Dismiss { .. } => {
                    if self.known["careers"].is_empty() {
                        self.say(
                            &path,
                            "There is no career to end.",
                            "Name one under Careers.",
                        );
                    }
                }
                Effect::Die { .. } => {
                    if self.doc["journeys"]["body"].is_null() {
                        self.say(
                            &path,
                            "Nothing says what happens when somebody dies.",
                            "Write it under Dying.",
                        );
                    }
                }
                Effect::Clock { track, by } => {
                    self.known(&path, "tracks", track);
                    if *by == 0 {
                        self.say(&path, "This moves no segments.", "Set an amount.");
                    }
                }
                Effect::Learn { fact } => self.known(&path, "facts", fact),
                Effect::Status { status, turns, .. } => {
                    self.known(&path, "conditions", status);
                    if turns.is_some_and(|turns| turns < 1) {
                        self.say(
                            &path,
                            "A status lasts at least one turn.",
                            "Set the turns, or let it last until removed.",
                        );
                    }
                }
                Effect::Go { place } => self.known(&path, "places", place),
                Effect::Climate { climate, place } => {
                    self.known(&path, "climates", climate);
                    if !place.is_empty() {
                        self.known(&path, "places", place);
                    }
                }
                Effect::Gain { item, .. } | Effect::Lose { item, .. } => {
                    self.known(&path, "items", item)
                }
                Effect::Grant { ability, .. } => self.known(&path, "procedures", ability),
                Effect::Token { token, by, .. } => {
                    self.known(&path, "tokens", token);
                    if *by == 0 {
                        self.say(&path, "This moves no tokens.", "Set an amount.");
                    }
                }
                Effect::Draw { from, to, count } => {
                    self.known(&path, "zones", from);
                    self.known(&path, "zones", to);
                    if *count < 1 {
                        self.say(&path, "This draws no cards.", "Draw at least one.");
                    }
                }
                Effect::Table { table } => self.known(&path, "tables", table),
                Effect::Aim { aim, status } => {
                    self.known(&path, "aims", aim);
                    if !AIM_STATUSES.contains(&status.as_str()) {
                        self.say(
                            &path,
                            "This does not say what becomes of the aim.",
                            "Choose complete, failed or another status.",
                        );
                    }
                }
                Effect::Find { feature } => self.known(&path, "features", feature),
                Effect::Bring { fight, place } => {
                    self.known(&path, "encounters", fight);
                    if !place.is_empty() {
                        self.known(&path, "places", place);
                    }
                }
                Effect::Send { person, place } => {
                    self.known(&path, "people", person);
                    if !place.is_empty() {
                        self.known(&path, "places", place);
                    }
                }
                Effect::Calm { foe } if foe.is_empty() => {}
                Effect::Calm { foe } => self.known(&path, "foes", foe),
                Effect::End { outcome } => {
                    if outcome.trim().is_empty() {
                        self.say(
                            &path,
                            "This does not say how the game ends.",
                            "Choose won or lost, or write another outcome.",
                        );
                    }
                }
            }
        }
    }

    fn check(&mut self, path: &str, check: &Check, target: bool) {
        let path = format!("{path}.check");
        if let Some(uses) = &check.uses {
            self.known(&path, "procedures", uses);
            let row = self
                .doc
                .get("procedures")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(uses));
            let decides = row
                .and_then(|row| row.get("outputs"))
                .and_then(Value::as_array)
                .is_some_and(|rows| {
                    rows.iter()
                        .any(|row| row.get("name").and_then(Value::as_str) == Some("success"))
                });
            for (name, answer) in &check.settled {
                let asked = row.is_some_and(|row| asks(&row["steps"], name, answer));
                if row.is_some() && !asked {
                    self.say(
                        &path,
                        "The check no longer asks what this settles, or has no such answer.",
                        "Choose the answer again, or let the player choose.",
                    );
                }
            }
            if row.is_some() && !decides {
                self.say(
                    &path,
                    "That action does not say whether it succeeded.",
                    "Choose a check, or give the action a success result.",
                );
            }
        } else if let Some(dice) = &check.dice {
            self.dice(&path, dice);
        } else {
            self.say(&path, "This check rolls nothing.", "Set the dice.");
        }
        for resource in &check.plus {
            self.known(&path, "resources", resource);
        }
        if let Some(resource) = &check.opposed {
            self.known(&path, "resources", resource);
            if !target {
                self.say(
                    &path,
                    "Nothing here has a target to oppose this.",
                    "Remove the opposed number.",
                );
            }
        }
    }

    fn deed(&mut self, path: &str, deed: &Deed, target: bool, judged: bool) {
        if deed.label.trim().is_empty() {
            self.say(
                &format!("{path}.label"),
                "This has no name.",
                "Name it as players will see it.",
            );
        }
        for (index, need) in deed.needs.iter().enumerate() {
            self.need(&format!("{path}.needs.{index}"), need, target);
        }
        for (index, cost) in deed.cost.iter().enumerate() {
            let at = format!("{path}.cost.{index}");
            self.known(&at, "resources", &cost.resource);
            if cost.amount < 1 {
                self.say(&at, "This costs nothing.", "Set an amount, or remove it.");
            }
            if let Some(when) = &cost.when {
                self.need(&at, when, false);
            }
            if cost.refund && deed.check.is_none() && !judged {
                self.say(
                    &at,
                    "Nothing here can fail, so this is never given back.",
                    "Add a check, or turn the refund off.",
                );
            }
        }
        if let Some(Boost {
            resource,
            max,
            adds,
        }) = &deed.boost
        {
            let at = format!("{path}.boost");
            self.known(&at, "resources", resource);
            if *max < 1 || *max > 20 || *adds == 0 {
                self.say(
                    &at,
                    "Let the player spend 1 to 20, and add something for it.",
                    "Change the amounts.",
                );
            }
            if deed.check.is_none() {
                self.say(
                    &at,
                    "There is no roll for this to raise.",
                    "Add a check, or remove the spend.",
                );
            }
        }
        if let Some(check) = &deed.check {
            self.check(path, check, target);
        }
        let site = Site::Chosen { target };
        self.effects(&format!("{path}.gives"), &deed.gives, site);
        self.effects(&format!("{path}.success"), &deed.success, site);
        self.effects(&format!("{path}.failure"), &deed.failure, site);
        if deed.check.is_none() && !judged && !deed.failure.is_empty() {
            self.say(
                &format!("{path}.failure"),
                "Nothing here can fail.",
                "Add a check, or remove what failure does.",
            );
        }
        if deed.choose.len() == 1 {
            self.say(
                &format!("{path}.choose"),
                "One option is not a choice.",
                "Add another option.",
            );
        }
        let mut seen = BTreeSet::new();
        for (index, pick) in deed.choose.iter().enumerate() {
            let at = format!("{path}.choose.{index}");
            if pick.id.is_empty() || !seen.insert(&pick.id) || pick.label.trim().is_empty() {
                self.say(&at, "Each option needs its own name.", "Name the option.");
            }
            self.effects(&format!("{at}.gives"), &pick.gives, site);
        }
        if deed.limit < 0 {
            self.say(
                &format!("{path}.limit"),
                "A limit counts up from one.",
                "Set a limit, or none.",
            );
        }
    }

    fn attempt(&mut self, path: &str, attempt: &crate::scenes::Attempt) {
        if attempt.label.trim().is_empty() {
            self.say(path, "This needs a name.", "Name it.");
        }
        if !attempt.place.is_empty() {
            self.known(path, "places", &attempt.place);
        }
        for need in &attempt.needs {
            self.need(path, need, false);
        }
        for (at, what, mend) in crate::scenes::faults(attempt, self.doc) {
            self.say(&format!("{path}.{at}"), what, mend);
        }
        for (index, test) in attempt.tests.iter().enumerate() {
            self.check(&format!("{path}.tests.{index}"), &test.check, false);
        }
        for (index, stakes) in attempt.stakes.iter().enumerate() {
            let at = format!("{path}.stakes.{index}");
            let deed = Deed {
                cost: stakes.cost.clone(),
                success: stakes.success.clone(),
                failure: stakes.failure.clone(),
                // `faults` has already asked for the name.
                label: "Stakes".into(),
                ..Deed::default()
            };
            self.deed(&at, &deed, false, true);
        }
    }

    fn body(&mut self, book: &Journeys) {
        for (at, what, mend) in crate::body::faults(book) {
            self.say(&at, what, mend);
        }
        for (index, spot) in book.spots.iter().enumerate() {
            for (row, hurt) in spot.hurts.iter().enumerate() {
                let at = format!("spots.{index}.hurts.{row}");
                self.known(&at, "injuries", &hurt.injury);
            }
        }
        for (index, injury) in book.injuries.iter().enumerate() {
            let at = format!("injuries.{index}");
            if !injury.leaves.is_empty() {
                self.known(&format!("{at}.leaves"), "injuries", &injury.leaves);
            }
            if let Some(care) = &injury.care {
                self.deed(&format!("{at}.care"), care, false, false);
            }
        }
        for (index, heir) in book.heirs.iter().enumerate() {
            // `faults` has already asked for the name.
            let deed = Deed {
                label: "Heir".into(),
                needs: heir.needs.clone(),
                gives: heir.gives.clone(),
                ..Deed::default()
            };
            self.deed(&format!("heirs.{index}"), &deed, false, false);
        }
        let Some(body) = &book.body else { return };
        self.known("body.health", "resources", &body.health);
        for (at, deed) in [("help", &body.help), ("revive", &body.revive)] {
            if let Some(deed) = deed {
                self.deed(&format!("body.{at}"), deed, false, false);
            }
        }
        for id in &body.keeps {
            self.known("body.keeps", "handed", id);
        }
    }

    fn careers(&mut self, book: &Journeys) {
        for (at, what, mend) in crate::careers::faults(book) {
            self.say(&at, what, mend);
        }
        for (index, row) in book.careers.iter().enumerate() {
            let at = format!("careers.{index}");
            for (part, deed) in [
                ("joins", &row.joins),
                ("serves", &row.serves),
                ("leaves", &row.leaves),
            ] {
                if let Some(deed) = deed {
                    self.deed(&format!("{at}.{part}"), deed, false, false);
                }
            }
            for id in &row.requires {
                self.known(&format!("{at}.requires"), "advances", id);
            }
            for id in &row.exits {
                self.known(&format!("{at}.exits"), "careers", id);
            }
        }
        for (index, row) in book.advances.iter().enumerate() {
            let at = format!("advances.{index}");
            self.deed(&at, &row.deed, false, false);
            for id in &row.careers {
                self.known(&format!("{at}.careers"), "careers", id);
            }
        }
        for (index, row) in book.studies.iter().enumerate() {
            let at = format!("studies.{index}");
            self.deed(&at, &row.deed, false, false);
            self.known(&format!("{at}.ability"), "resources", &row.ability);
        }
    }

    fn powers(&mut self, book: &Journeys) {
        use crate::powers::Onto;
        let wrong = crate::powers::faults(book).into_iter();
        for (at, what, mend) in wrong.chain(crate::crafts::faults(book)) {
            self.say(&at, what, mend);
        }
        for (index, row) in book.powers.iter().enumerate() {
            let at = format!("powers.{index}");
            let target = row.onto != Onto::Myself;
            self.deed(&at, &row.deed, target, row.charge > 0);
            for (part, deed) in [("learns", &row.learns), ("prepares", &row.prepares)] {
                if let Some(deed) = deed {
                    self.deed(&format!("{at}.{part}"), deed, false, false);
                }
            }
            if !row.room.is_empty() {
                self.known(&format!("{at}.room"), "resources", &row.room);
            }
            self.still(&format!("{at}.broken"), &row.broken, target);
            let Some(hold) = &row.holds else { continue };
            let at = format!("{at}.holds");
            for (index, cost) in hold.upkeep.iter().enumerate() {
                let at = format!("{at}.upkeep.{index}");
                self.known(&at, "resources", &cost.resource);
                if cost.amount < 1 {
                    self.say(&at, "This costs nothing.", "Set an amount, or remove it.");
                }
            }
            for (index, need) in hold.needs.iter().enumerate() {
                self.need(&format!("{at}.needs.{index}"), need, target);
            }
            self.still(&format!("{at}.each_turn"), &hold.each_turn, target);
            self.still(&format!("{at}.falls"), &hold.falls, target);
        }
        for (index, row) in book.crafts.iter().enumerate() {
            let at = format!("crafts.{index}");
            let target = row.onto != Onto::Myself;
            self.deed(&at, &row.deed, target, false);
            if let Some(deed) = &row.works_out {
                self.deed(&format!("{at}.works_out"), deed, false, false);
            }
            let numbers = [("pays", &row.pays), ("covers", &row.covers)];
            for (part, id) in numbers.into_iter().filter(|(_, id)| !id.is_empty()) {
                self.known(&format!("{at}.{part}"), "resources", id);
            }
            for (part, options) in row.parts.iter().enumerate() {
                for (index, one) in options.options.iter().enumerate() {
                    let at = format!("{at}.parts.{part}.options.{index}");
                    self.effects(&format!("{at}.gives"), &one.gives, Site::Chosen { target });
                    for need in &one.needs {
                        self.need(&format!("{at}.needs"), need, false);
                    }
                    if !one.adds.is_empty() {
                        self.known(&format!("{at}.adds"), "resources", &one.adds);
                    }
                }
            }
        }
    }

    fn conflicts(&mut self, book: &Journeys) {
        for (at, what, mend) in crate::conflicts::faults(book) {
            self.say(&at, what, mend);
        }
        for (index, row) in book.conflicts.iter().enumerate() {
            let at = format!("conflicts.{index}");
            let deeds = [
                ("begins", &row.begins),
                ("joins", &row.joins),
                ("leaves", &row.leaves),
                ("yields", &row.yields),
            ];
            for (part, deed) in deeds {
                if let Some(deed) = deed {
                    self.deed(&format!("{at}.{part}"), deed, false, false);
                }
            }
            for (index, made) in row.moves.iter().enumerate() {
                let at = format!("{at}.moves.{index}");
                let judged = made.wins > 0 || made.loses > 0 || !made.adds.is_empty();
                self.deed(&at, &made.deed, false, judged);
                if !made.adds.is_empty() {
                    self.known(&format!("{at}.adds"), "resources", &made.adds);
                }
            }
            let lists = [
                ("each_turn", &row.each_turn),
                ("won", &row.won),
                ("lost", &row.lost),
                ("left", &row.left),
            ];
            for (part, list) in lists {
                self.still(&format!("{at}.{part}"), list, false);
            }
        }
    }

    fn projects(&mut self, book: &Journeys) {
        for (at, what, mend) in crate::projects::faults(book) {
            self.say(&at, what, mend);
        }
        for (index, row) in book.projects.iter().enumerate() {
            let at = format!("projects.{index}");
            self.deed(&format!("{at}.work"), &row.work, false, true);
            let deeds = [
                ("begins", &row.begins),
                ("helps", &row.helps),
                ("resumes", &row.resumes),
            ];
            for (part, deed) in deeds {
                if let Some(deed) = deed {
                    self.deed(&format!("{at}.{part}"), deed, false, false);
                }
            }
            for (index, stage) in row.stages.iter().enumerate() {
                self.still(&format!("{at}.stages.{index}.gives"), &stage.gives, false);
            }
            self.still(&format!("{at}.finished"), &row.finished, false);
        }
        let Some(row) = &book.time_away else { return };
        for (part, deed) in [("begins", &row.begins), ("returns", &row.returns)] {
            if let Some(deed) = deed {
                self.deed(&format!("time_away.{part}"), deed, false, false);
            }
        }
        for (index, deed) in row.pastimes.iter().enumerate() {
            self.deed(&format!("time_away.pastimes.{index}"), deed, false, false);
        }
        self.still("time_away.each_part", &row.each_part, false);
        self.still("time_away.back", &row.back, false);
    }

    /// Effects that come as a turn ends, and may still be on somebody.
    fn still(&mut self, path: &str, list: &[Effect], target: bool) {
        self.effects(path, list, Site::Chosen { target });
        for (index, _) in list
            .iter()
            .enumerate()
            .filter(|(_, one)| crate::powers::rolls(one))
        {
            self.say(
                &format!("{path}.{index}"),
                "This happens without a player, so nobody can roll for it.",
                "Use a fixed amount.",
            );
        }
    }

    fn bonds(&mut self, book: &Journeys) {
        for (at, what, mend) in crate::bonds::faults(book) {
            self.say(&at, what, mend);
        }
        let held = Site::Chosen { target: true };
        for (index, row) in book.bonds.iter().enumerate() {
            if let Some(made) = &row.made {
                self.deed(&format!("bonds.{index}.made"), made, true, row.agreed);
            }
        }
        for (index, row) in book.claims.iter().enumerate() {
            let at = format!("claims.{index}");
            self.known(&at, "bonds", &row.bond);
            self.deed(&at, &row.deed, true, false);
            for (answer, pick) in row.answers.iter().enumerate() {
                self.effects(&format!("{at}.answers.{answer}.gives"), &pick.gives, held);
            }
        }
        for (index, row) in book.dues.iter().enumerate() {
            let at = format!("dues.{index}");
            self.known(&at, "bonds", &row.bond);
            self.deed(&at, &row.deed, true, true);
        }
    }

    fn scene(&mut self, path: &str, scene: &crate::telling::Scene) {
        if !scene.place.is_empty() {
            self.known(path, "places", &scene.place);
        }
        for (at, what, mend) in crate::telling::faults(scene) {
            self.say(&format!("{path}.{at}"), what, mend);
        }
        let deed = Deed {
            label: scene.label.clone(),
            needs: scene.needs.clone(),
            cost: scene.cost.clone(),
            ..Deed::default()
        };
        self.deed(path, &deed, false, true);
        for (index, add) in scene.adds.iter().enumerate() {
            let at = format!("{path}.adds.{index}");
            let deed = Deed {
                // `faults` has already asked for the name.
                label: "Addition".into(),
                needs: add.needs.clone(),
                gives: add.gives.clone(),
                ..Deed::default()
            };
            self.deed(&at, &deed, false, true);
        }
    }

    /// The results of one kind an authored action ends with.
    fn results(&self, action: &str, kind: &str) -> Vec<&str> {
        let rows = self.doc["procedures"].as_array().into_iter().flatten();
        rows.filter(|row| row["id"] == action)
            .flat_map(|row| row["outputs"].as_array().into_iter().flatten())
            .filter(|row| row["type"] == kind)
            .filter_map(|row| row["name"].as_str())
            .collect()
    }

    fn harm(&mut self, path: &str, harm: &Harm, check: Option<&Check>) {
        let uses = check.and_then(|check| check.uses.as_deref()).unwrap_or("");
        if !harm.twice.is_empty() && !self.results(uses, "boolean").contains(&harm.twice.as_str()) {
            self.say(
                path,
                "The check does not end with the result that doubles this.",
                "Use a check that gives it, or let the harm stay as it is.",
            );
        }
        if !harm.times.is_empty() && !self.results(uses, "number").contains(&harm.times.as_str()) {
            self.say(
                path,
                "The check does not end with the number that multiplies this.",
                "Use a check that gives it, or let the harm stay as it is.",
            );
        }
        if harm.sharper != Sharper::All && harm.twice.is_empty() && harm.times.is_empty() {
            self.say(
                path,
                "Nothing makes this blow harder.",
                "Say when it is doubled, or take this setting out.",
            );
        }
        if !harm.from.is_empty() && !self.results(uses, "number").contains(&harm.from.as_str()) {
            self.say(
                path,
                "The check does not end with the number this harm is.",
                "Use a check that gives it, or set an amount or dice here.",
            );
        }
        self.known(path, "resources", &harm.resource);
        self.personal(path, &harm.resource);
        if !harm.less.is_empty() {
            self.known(path, "resources", &harm.less);
            self.personal(path, &harm.less);
        }
        if let Some(dice) = &harm.dice {
            self.dice(path, dice);
        } else if harm.amount < 1 && !harm.own && harm.from.is_empty() {
            self.say(path, "This does no harm.", "Set an amount or dice.");
        }
    }

    fn unique(&mut self, path: &str, ids: impl IntoIterator<Item = String>) {
        let mut seen = BTreeSet::new();
        for (index, id) in ids.into_iter().enumerate() {
            if id.trim().is_empty() || !seen.insert(id) {
                self.say(
                    &format!("{path}.{index}"),
                    "Two entries share an id.",
                    "Remove one of them.",
                );
            }
        }
    }
}

/// Every effect in the section, with its path.
pub(crate) fn each_effect(book: &Journeys, see: &mut dyn FnMut(&str, &Effect)) {
    fn list(path: &str, rows: &[Effect], see: &mut dyn FnMut(&str, &Effect)) {
        for row in rows {
            see(path, row);
        }
    }
    fn deed(path: &str, deed: &Deed, see: &mut dyn FnMut(&str, &Effect)) {
        for rows in [&deed.gives, &deed.success, &deed.failure] {
            list(path, rows, see);
        }
        for pick in &deed.choose {
            list(path, &pick.gives, see);
        }
    }
    for place in &book.places {
        list("places", &place.enter, see);
        for way in &place.ways {
            deed("places", &way.deed, see);
        }
    }
    for row in &book.rewards {
        deed("rewards", row, see);
    }
    for row in &book.topics {
        deed("topics", &row.deed, see);
    }
    for row in &book.doings {
        deed("doings", &row.deed, see);
    }
    crate::scenes::each_effect(book, &mut |effect| see("attempts", effect));
    for add in book.scenes.iter().flat_map(|row| &row.adds) {
        list("scenes", &add.gives, see);
    }
    for row in &book.injuries {
        list("injuries", &row.each_turn, see);
        if let Some(care) = &row.care {
            deed("injuries", care, see);
        }
    }
    for row in &book.heirs {
        list("heirs", &row.gives, see);
    }
    for row in (book.body.iter())
        .flat_map(|row| [&row.help, &row.revive])
        .flatten()
    {
        deed("body", row, see);
    }
    for row in &book.careers {
        let parts = [&row.joins, &row.serves, &row.leaves];
        for part in parts.into_iter().flatten() {
            deed("careers", part, see);
        }
    }
    for row in &book.advances {
        deed("advances", &row.deed, see);
    }
    for row in &book.studies {
        deed("studies", &row.deed, see);
    }
    for row in &book.powers {
        deed("powers", &row.deed, see);
        for part in [&row.learns, &row.prepares].into_iter().flatten() {
            deed("powers", part, see);
        }
        list("powers", &row.broken, see);
        if let Some(hold) = &row.holds {
            list("powers", &hold.each_turn, see);
            list("powers", &hold.falls, see);
        }
    }
    for row in &book.conflicts {
        let deeds = [&row.begins, &row.joins, &row.leaves, &row.yields];
        for part in deeds.into_iter().flatten() {
            deed("conflicts", part, see);
        }
        for made in &row.moves {
            deed("conflicts", &made.deed, see);
        }
        for rows in [&row.each_turn, &row.won, &row.lost, &row.left] {
            list("conflicts", rows, see);
        }
    }
    for row in &book.projects {
        deed("projects", &row.work, see);
        let deeds = [&row.begins, &row.helps, &row.resumes];
        for part in deeds.into_iter().flatten() {
            deed("projects", part, see);
        }
        for stage in &row.stages {
            list("projects", &stage.gives, see);
        }
        list("projects", &row.finished, see);
    }
    if let Some(row) = &book.time_away {
        let deeds = row.begins.iter().chain(&row.returns).chain(&row.pastimes);
        for part in deeds {
            deed("time_away", part, see);
        }
        list("time_away", &row.each_part, see);
        list("time_away", &row.back, see);
    }
    for row in &book.crafts {
        deed("crafts", &row.deed, see);
        if let Some(part) = &row.works_out {
            deed("crafts", part, see);
        }
        for one in row.parts.iter().flat_map(|part| &part.options) {
            list("crafts", &one.gives, see);
        }
    }
    for row in &book.bonds {
        if let Some(made) = &row.made {
            deed("bonds", made, see);
        }
    }
    for row in &book.claims {
        deed("claims", &row.deed, see);
        for pick in &row.answers {
            list("claims", &pick.gives, see);
        }
    }
    for row in &book.dues {
        deed("dues", &row.deed, see);
    }
    for row in &book.climates {
        list("climates", &row.each_turn, see);
    }
    for row in &book.statuses {
        list("statuses", &row.each_turn, see);
    }
    for row in &book.tokens {
        list("tokens", &row.each_turn, see);
    }
    for row in &book.alarms {
        list("alarms", &row.gives, see);
    }
    for row in &book.beats {
        list("beats", &row.gives, see);
    }
    for row in book.tables.iter().flat_map(|table| &table.rows) {
        list("tables", &row.gives, see);
    }
    for used in book.items.iter().filter_map(|item| item.used.as_ref()) {
        deed("items", used, see);
    }
    if let Some(fight) = &book.fight {
        for row in &fight.attacks {
            deed("fight.attacks", &row.deed, see);
        }
        for row in &fight.defences {
            deed("fight.defences", &row.deed, see);
        }
        for foe in &fight.foes {
            list("fight.foes", &foe.falls, see);
            for part in &foe.parts {
                list("fight.foes", &part.gives, see);
            }
            for row in &foe.moves {
                list("fight.foes", &row.gives, see);
            }
        }
    }
    if let Some(cards) = &book.cards {
        let deeds = (cards.draws.iter().map(|row| &row.deed))
            .chain(cards.plays.iter().map(|row| &row.deed))
            .chain(cards.markets.iter().map(|row| &row.deed))
            .chain(cards.commits.iter().map(|row| &row.deed))
            .chain(cards.passes.iter().map(|row| &row.deed));
        for row in deeds {
            deed("cards", row, see);
        }
        for row in &cards.triggers {
            list("cards.triggers", &row.gives, see);
        }
    }
}

/// Keys the typed section does not know. They would be dropped without a word.
fn strays(path: &str, given: &Value, kept: &Value, out: &mut Vec<String>) {
    match (given, kept) {
        (Value::Object(given), Value::Object(kept)) => {
            for (key, value) in given {
                let at = format!("{path}.{key}");
                match kept.get(key) {
                    Some(other) => strays(&at, value, other, out),
                    // An empty value is left out when the section is written.
                    None if blank(value) => {}
                    None => out.push(at),
                }
            }
        }
        (Value::Array(given), Value::Array(kept)) => {
            for (index, (left, right)) in given.iter().zip(kept).enumerate() {
                strays(&format!("{path}.{index}"), left, right, out);
            }
        }
        _ => {}
    }
}

fn blank(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::String(text) => text.is_empty(),
        Value::Array(rows) => rows.is_empty(),
        Value::Object(rows) => rows.is_empty(),
        Value::Number(number) => number.as_i64() == Some(0),
        Value::Bool(true) => false,
    }
}

fn ids(doc: &Value, list: &str) -> BTreeSet<String> {
    doc.get(list)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_str().or_else(|| row.get("id")?.as_str()))
        .map(str::to_string)
        .collect()
}

/// Checks a gathered document. An empty list means every journey can be played.
pub fn diagnose(doc: &Value) -> Vec<Diagnostic> {
    let book = match Journeys::of(doc) {
        Ok(Some(book)) => book,
        Ok(None) => return Vec::new(),
        Err(message) => {
            return vec![Diagnostic::error("journeys", INVALID, message).repaired_by(
                Repair::Advice("Remove the entry that was changed outside the Studio.".into()),
            )]
        }
    };
    let own = |rows: &mut dyn Iterator<Item = &String>| rows.cloned().collect::<BTreeSet<_>>();
    let mut known: BTreeMap<&'static str, BTreeSet<String>> = [
        "resources",
        "tracks",
        "conditions",
        "facts",
        "zones",
        "cards",
        "procedures",
    ]
    .into_iter()
    .map(|list| (list, ids(doc, list)))
    .collect();
    known.insert(
        "tags",
        own(&mut book.items.iter().flat_map(|row| &row.tags)),
    );
    known.insert("places", own(&mut book.places.iter().map(|row| &row.id)));
    known.insert(
        "climates",
        own(&mut book.climates.iter().map(|row| &row.id)),
    );
    known.insert("items", own(&mut book.items.iter().map(|row| &row.id)));
    known.insert("slots", own(&mut book.slots.iter().map(|row| &row.id)));
    known.insert("tables", own(&mut book.tables.iter().map(|row| &row.id)));
    known.insert("tokens", own(&mut book.tokens.iter().map(|row| &row.id)));
    known.insert("rewards", own(&mut book.rewards.iter().map(|row| &row.id)));
    known.insert("spots", own(&mut book.spots.iter().map(|row| &row.id)));
    known.insert(
        "injuries",
        own(&mut book.injuries.iter().map(|row| &row.id)),
    );
    let handed = ["resources", "tracks"].map(|list| ids(doc, list));
    let mut handed: BTreeSet<String> = handed.into_iter().flatten().collect();
    handed.extend(book.tokens.iter().map(|row| row.id.clone()));
    handed.extend(book.items.iter().map(|row| row.id.clone()));
    handed.extend(book.bonds.iter().map(|row| row.id.clone()));
    known.insert("handed", handed);
    known.insert("careers", own(&mut book.careers.iter().map(|row| &row.id)));
    let advances = book.advances.iter().map(|row| &row.deed.id);
    known.insert("advances", own(&mut advances.into_iter()));
    let studies = book.studies.iter().map(|row| &row.deed.id);
    known.insert("studies", own(&mut studies.into_iter()));
    known.insert(
        "conflicts",
        own(&mut book.conflicts.iter().map(|row| &row.id)),
    );
    known.insert(
        "projects",
        own(&mut book.projects.iter().map(|row| &row.id)),
    );
    let powers = book.powers.iter().map(|row| &row.deed.id);
    known.insert("powers", own(&mut powers.into_iter()));
    known.insert("bonds", own(&mut book.bonds.iter().map(|row| &row.id)));
    let abouts = book.factions.iter().map(|row| &row.id);
    known.insert(
        "abouts",
        own(&mut abouts.chain(book.people.iter().map(|row| &row.id))),
    );
    known.insert("said", crate::telling::names(&book));
    known.insert("aims", own(&mut book.aims.iter()));
    known.insert(
        "features",
        own(&mut book.features.iter().map(|row| &row.id)),
    );
    known.insert("people", own(&mut book.people.iter().map(|row| &row.id)));
    known.insert(
        "encounters",
        own(&mut book.encounters.iter().map(|row| &row.id)),
    );
    let foes = book.fight.iter().flat_map(|fight| &fight.foes);
    known.insert("foes", own(&mut foes.map(|row| &row.id)));
    let mut report = Report {
        known,
        doc,
        found: Vec::new(),
    };
    if book.version != VERSION {
        report.say(
            "version",
            "This section was written by a different version.",
            "Open the ruleset in a matching Studio.",
        );
    }
    let mut extra = Vec::new();
    if let Ok(kept) = serde_json::to_value(&book) {
        strays("", &doc["journeys"], &kept, &mut extra);
    }
    for at in extra {
        report.say(
            at.trim_start_matches('.'),
            "Nothing uses this setting.",
            "Remove it.",
        );
    }

    if let Some(travel) = &book.travel {
        report.known("travel.start", "places", &travel.start);
    }
    for (index, place) in book.places.iter().enumerate() {
        let at = format!("places.{index}");
        report.effects(&format!("{at}.enter"), &place.enter, Site::Automatic);
        for id in place.holds.keys() {
            let path = format!("{at}.holds");
            report.known(&path, "resources", id);
            if !report.each_place(id) {
                report.say(
                    &path,
                    "Places do not keep this number of their own.",
                    "Set its scope to Each place on the Tracks tab, or clear it here.",
                );
            }
        }
        if place
            .enter
            .iter()
            .any(|row| matches!(row, Effect::Go { .. }))
        {
            report.say(
                &format!("{at}.enter"),
                "Arriving here would move the character again.",
                "Use a way between the places instead.",
            );
        }
        for (row, way) in place.ways.iter().enumerate() {
            let at = format!("{at}.ways.{row}");
            report.known(&at, "places", &way.to);
            report.deed(&at, &way.deed, false, false);
        }
    }
    for (index, deed) in book.rewards.iter().enumerate() {
        let at = format!("rewards.{index}");
        report.deed(&at, deed, false, false);
        if deed.gives.is_empty() && deed.success.is_empty() && deed.choose.is_empty() {
            report.say(&at, "This reward gives nothing.", "Add what it gives.");
        }
    }
    for (index, topic) in book.topics.iter().enumerate() {
        let at = format!("topics.{index}");
        if topic.person.trim().is_empty() {
            report.say(
                &format!("{at}.person"),
                "Nobody is being spoken to.",
                "Choose a character from the story.",
            );
        }
        report.deed(&at, &topic.deed, true, false);
    }
    for (index, doing) in book.doings.iter().enumerate() {
        let at = format!("doings.{index}");
        if !doing.place.is_empty() {
            report.known(&at, "places", &doing.place);
        }
        report.deed(&at, &doing.deed, false, false);
    }
    for (index, attempt) in book.attempts.iter().enumerate() {
        report.attempt(&format!("attempts.{index}"), attempt);
    }
    for (index, scene) in book.scenes.iter().enumerate() {
        report.scene(&format!("scenes.{index}"), scene);
    }
    report.body(&book);
    report.bonds(&book);
    report.careers(&book);
    report.powers(&book);
    report.conflicts(&book);
    report.projects(&book);
    let untended = (book.alarms.iter().enumerate())
        .map(|(index, row)| (format!("alarms.{index}"), &row.gives))
        .chain(
            (book.beats.iter().enumerate())
                .map(|(index, row)| (format!("beats.{index}"), &row.gives)),
        );
    for (at, gives) in untended {
        for effect in gives {
            if matches!(effect, Effect::Change { resource, .. } if report.each_place(resource)) {
                report.say(
                    &at,
                    "Each place keeps this number, and this happens in no one place.",
                    "Use a number the table or each character keeps.",
                );
            }
        }
    }
    let rules: BTreeSet<String> = expand(doc)
        .map(|doc| ids(&doc, "procedures"))
        .unwrap_or_default();
    let bonus = |report: &mut Report, at: String, rows: &[super::Bonus]| {
        for (index, row) in rows.iter().enumerate() {
            let at = format!("{at}.bonuses.{index}");
            if row.by == 0 {
                report.say(&at, "This raises nothing.", "Set an amount.");
            }
            if !row.to.is_empty() && !rules.contains(&row.to) {
                report.say(
                    &at,
                    "The rule this raises is gone.",
                    "Choose another rule, or every roll.",
                );
            }
        }
    };
    for (index, row) in book.powers.iter().enumerate() {
        if let Some(hold) = &row.holds {
            bonus(&mut report, format!("powers.{index}.holds"), &hold.bonuses);
        }
    }
    for (index, row) in book.climates.iter().enumerate() {
        let at = format!("climates.{index}");
        bonus(&mut report, at.clone(), &row.bonuses);
        report.effects(&format!("{at}.each_turn"), &row.each_turn, Site::Automatic);
    }
    for (index, row) in book.injuries.iter().enumerate() {
        let at = format!("injuries.{index}");
        bonus(&mut report, at.clone(), &row.bonuses);
        report.effects(&format!("{at}.each_turn"), &row.each_turn, Site::Automatic);
    }
    for (index, row) in book.statuses.iter().enumerate() {
        let at = format!("statuses.{index}");
        report.known(&at, "conditions", &row.id);
        bonus(&mut report, at.clone(), &row.bonuses);
        report.effects(&format!("{at}.each_turn"), &row.each_turn, Site::Automatic);
    }
    for (index, row) in book.tokens.iter().enumerate() {
        let at = format!("tokens.{index}");
        bonus(&mut report, at.clone(), &row.bonuses);
        report.effects(&format!("{at}.each_turn"), &row.each_turn, Site::Automatic);
        let read =
            !row.bonuses.is_empty() || !row.each_turn.is_empty() || uses_token(&book, &row.id);
        if !read {
            report.say(
                &at,
                "Nothing reads this token.",
                "Give it a bonus, something it does each turn, or ask for it somewhere.",
            );
        }
    }
    for (index, row) in book.alarms.iter().enumerate() {
        let at = format!("alarms.{index}");
        report.known(&at, "tracks", &row.track);
        report.effects(&format!("{at}.gives"), &row.gives, Site::Automatic);
        if row.gives.is_empty() && row.says.trim().is_empty() {
            report.say(
                &at,
                "Nothing happens when this clock fills.",
                "Add what happens.",
            );
        }
        let range = doc["tracks"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|track| track["id"] == row.track.as_str());
        if let Some(track) = range {
            let most = track["max"].as_i64();
            let least = track["min"].as_i64().unwrap_or(0);
            if row.at <= least || most.is_some_and(|most| row.at > most) {
                report.say(
                    &at,
                    "The clock never reaches this number.",
                    "Choose a number between its start and its end.",
                );
            }
        }
    }
    if let Some(index) = endless_alarm(&book, doc) {
        report.say(
            &format!("alarms.{index}"),
            "This clock fills itself again as soon as it empties, so the turn never ends.",
            "Turn off the reset, or move the clocks by less than it takes to fill them.",
        );
    }
    if let Some(index) = endless_arrival(&book) {
        report.say(
            &format!("cards.triggers.{index}"),
            "These draws send the same cards round forever.",
            "Leave out the draw that puts the cards back.",
        );
    }
    for (index, row) in book.beats.iter().enumerate() {
        let at = format!("beats.{index}");
        if row.turns < 1 {
            report.say(
                &at,
                "A schedule counts whole turns.",
                "Set at least one turn.",
            );
        }
        for (need, rule) in row.needs.iter().enumerate() {
            report.need(&format!("{at}.needs.{need}"), rule, false);
        }
        report.effects(&format!("{at}.gives"), &row.gives, Site::Automatic);
        if row.gives.is_empty() && row.says.trim().is_empty() {
            report.say(
                &at,
                "Nothing happens on this schedule.",
                "Add what happens.",
            );
        }
    }
    for (index, table) in book.tables.iter().enumerate() {
        let at = format!("tables.{index}");
        report.dice(&at, &table.dice);
        let (low, high) = (table.dice.count, table.dice.count * table.dice.sides);
        let mut next = low;
        let mut rows: Vec<_> = table.rows.iter().enumerate().collect();
        rows.sort_by_key(|(_, row)| row.from);
        for (row, band) in rows {
            let at = format!("{at}.rows.{row}");
            if band.from != next || band.to < band.from {
                report.say(
                    &at,
                    format!("The rows must continue from {next}."),
                    "Close the gap or remove the overlap.",
                );
            }
            next = band.to + 1;
            report.effects(&format!("{at}.gives"), &band.gives, Site::Automatic);
            if band.gives.is_empty() {
                report.say(&at, "This row does nothing.", "Add what it does.");
            }
        }
        if next != high + 1 {
            report.say(
                &at,
                format!("The rows must cover {low} to {high}."),
                "Add or stretch a row.",
            );
        }
    }
    for (index, slot) in book.slots.iter().enumerate() {
        if slot.holds < 1 || slot.label.trim().is_empty() {
            report.say(
                &format!("slots.{index}"),
                "A slot needs a name and space for at least one.",
                "Name it and set how much it holds.",
            );
        }
    }
    for (index, item) in book.items.iter().enumerate() {
        let at = format!("items.{index}");
        if item.label.trim().is_empty() {
            report.say(&at, "This item has no name.", "Name it in the Kit.");
        }
        if !item.slot.is_empty() {
            report.known(&format!("{at}.slot"), "slots", &item.slot);
            let holds = book
                .slots
                .iter()
                .find(|slot| slot.id == item.slot)
                .map_or(i64::MAX, |slot| slot.holds);
            if item.size < 1 || item.size > holds {
                report.say(
                    &at,
                    "This never fits its slot.",
                    "Change its size or the slot.",
                );
            }
        } else if !item.grants.is_empty() || !item.bonuses.is_empty() {
            report.say(
                &at,
                "This cannot be equipped, so what it grants never applies.",
                "Choose the slot it goes in.",
            );
        }
        for id in &item.grants {
            report.known(&format!("{at}.grants"), "procedures", id);
        }
        bonus(&mut report, at.clone(), &item.bonuses);
        if item.charges < 0 {
            report.say(&at, "Charges count up from one.", "Set the charges.");
        }
        if item.charges > 0 && item.used.is_none() {
            report.say(
                &at,
                "Nothing spends these charges.",
                "Add what using it does.",
            );
        }
        if let Some(used) = &item.used {
            let mut named = used.clone();
            if named.label.trim().is_empty() {
                named.label = item.label.clone();
            }
            report.deed(&format!("{at}.used"), &named, true, false);
        }
    }
    if let Some(fight) = &book.fight {
        for (index, row) in fight.attacks.iter().enumerate() {
            let at = format!("fight.attacks.{index}");
            if !row.weapon.is_empty() {
                report.known(&format!("{at}.weapon"), "items", &row.weapon);
                if book
                    .item(&row.weapon)
                    .is_some_and(|item| item.slot.is_empty())
                {
                    report.say(
                        &format!("{at}.weapon"),
                        "That item cannot be equipped, so this is never offered.",
                        "Give the item a slot.",
                    );
                }
            }
            report.harm(&format!("{at}.harm"), &row.harm, row.deed.check.as_ref());
            report.deed(&at, &row.deed, true, false);
        }
        for (index, row) in fight.defences.iter().enumerate() {
            let at = format!("fight.defences.{index}");
            report.deed(&at, &row.deed, true, false);
            if let Some(harm) = &row.harm {
                report.harm(&format!("{at}.harm"), harm, row.deed.check.as_ref());
            }
            if row.lessens < 1 && !row.avoids && row.harm.is_none() {
                report.say(&at, "This defence stops nothing.", "Set what it stops.");
            }
        }
        let defences: BTreeSet<&String> = fight.defences.iter().map(|row| &row.deed.id).collect();
        for (index, foe) in fight.foes.iter().enumerate() {
            let at = format!("fight.foes.{index}");
            report.known(&format!("{at}.health"), "resources", &foe.health);
            report.personal(&format!("{at}.health"), &foe.health);
            if !foe.starts.contains_key(&foe.health) && !foe.reads.contains_key(&foe.health) {
                report.say(
                    &format!("{at}.starts"),
                    "This foe starts with no health of its own.",
                    "Set how much it starts with.",
                );
            }
            for id in foe.starts.keys().chain(foe.reads.keys()) {
                report.known(&format!("{at}.starts"), "resources", id);
                report.personal(&format!("{at}.starts"), id);
            }
            report.unique(
                &format!("{at}.parts"),
                foe.parts.iter().map(|row| row.id.clone()),
            );
            report.unique(
                &format!("{at}.moves"),
                foe.moves.iter().map(|row| row.id.clone()),
            );
            for (row, part) in foe.parts.iter().enumerate() {
                let at = format!("{at}.parts.{row}");
                for need in &part.needs {
                    report.need(&at, need, true);
                }
                report.effects(&at, &part.gives, Site::Chosen { target: true });
                if part.gives.iter().any(|row| {
                    matches!(
                        row,
                        Effect::Change { dice: Some(_), .. } | Effect::Table { .. }
                    )
                }) {
                    report.say(
                        &at,
                        "A hit here cannot roll again.",
                        "Use a fixed amount, or put the dice on the attack.",
                    );
                }
            }
            for (row, one) in foe.moves.iter().enumerate() {
                let at = format!("{at}.moves.{row}");
                if one.copies < 1 || one.label.trim().is_empty() {
                    report.say(
                        &at,
                        "A move needs a name and at least one card.",
                        "Name it and set how many cards it has.",
                    );
                }
                if one.harm.is_none() && one.gives.is_empty() {
                    report.say(&at, "This move does nothing.", "Add what it does.");
                }
                if let Some(check) = &one.check {
                    report.check(&at, check, true);
                    if check.uses.is_some() && (check.opposed.is_some() || !check.plus.is_empty()) {
                        report.say(
                            &format!("{at}.check"),
                            "A check from the Engine page brings its own numbers, so these are not read.",
                            "Remove the numbers here, or roll dice here instead.",
                        );
                    }
                }
                if let Some(harm) = &one.harm {
                    report.harm(&at, harm, one.check.as_ref());
                }
                report.effects(&at, &one.gives, Site::Chosen { target: true });
                if one.answers.iter().any(|id| !defences.contains(id)) {
                    report.say(
                        &at,
                        "A defence that answered this is gone.",
                        "Choose the defences again.",
                    );
                }
            }
            report.effects(&format!("{at}.falls"), &foe.falls, Site::Automatic);
        }
        if let Some(lost) = &fight.defeat {
            report.known("fight.defeat", "resources", &lost.resource);
            report.personal("fight.defeat", &lost.resource);
        }
    }
    cards(&book, doc, &mut report);

    let mut names: Vec<String> = Vec::new();
    if let Ok(full) = expand(doc) {
        names = full["procedures"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["id"].as_str().map(str::to_string))
            .collect();
    }
    let mut seen = BTreeSet::new();
    for id in names {
        if !seen.insert(id.clone()) {
            report.say(
                "",
                format!("Two actions share the id {id}."),
                "Rename one of them.",
            );
        }
    }
    for (path, list) in [
        (
            "climates",
            book.climates
                .iter()
                .map(|r| r.id.clone())
                .collect::<Vec<_>>(),
        ),
        (
            "statuses",
            book.statuses.iter().map(|r| r.id.clone()).collect(),
        ),
        ("tokens", book.tokens.iter().map(|r| r.id.clone()).collect()),
        ("alarms", book.alarms.iter().map(|r| r.id.clone()).collect()),
        ("beats", book.beats.iter().map(|r| r.id.clone()).collect()),
        ("tables", book.tables.iter().map(|r| r.id.clone()).collect()),
        ("slots", book.slots.iter().map(|r| r.id.clone()).collect()),
        ("items", book.items.iter().map(|r| r.id.clone()).collect()),
    ] {
        report.unique(path, list);
    }
    if let Some(fight) = &book.fight {
        report.unique("fight.foes", fight.foes.iter().map(|r| r.id.clone()));
        if fight.foes.iter().filter(|foe| foe.others).count() > 1 {
            report.say(
                "fight.foes",
                "Two foes stand for every other enemy, so only the first is used.",
                "Turn it off on one of them.",
            );
        }
        report.unique(
            "fight.defences",
            fight.defences.iter().map(|r| r.deed.id.clone()),
        );
    }
    report.found
}

fn uses_token(book: &Journeys, token: &str) -> bool {
    // A requirement anywhere in the section counts as a reader.
    fn walk(node: &Value, token: &str) -> bool {
        match node {
            Value::Object(map) => {
                (map.get("is").and_then(Value::as_str) == Some("token")
                    && map.get("token").and_then(Value::as_str) == Some(token))
                    || map.values().any(|value| walk(value, token))
            }
            Value::Array(rows) => rows.iter().any(|value| walk(value, token)),
            _ => false,
        }
    }
    serde_json::to_value(book).is_ok_and(|section| walk(&section, token))
}

fn cards(book: &Journeys, doc: &Value, report: &mut Report) {
    let Some(cards) = &book.cards else {
        return;
    };
    let personal =
        |zone: &str| crate::piles::zone_meta(doc, zone).is_some_and(crate::piles::personal);
    let piles = |report: &mut Report, at: &str, from: &str, to: &str| {
        report.known(&format!("{at}.from"), "zones", from);
        report.known(&format!("{at}.to"), "zones", to);
        if !from.is_empty() && from == to {
            report.say(
                &format!("{at}.to"),
                "The card would stay where it is.",
                "Choose another pile.",
            );
        }
    };
    for zone in cards.shuffled.iter().chain(&cards.face_down) {
        report.known("cards.shuffled", "zones", zone);
    }
    for (index, row) in cards.deals.iter().enumerate() {
        let at = format!("cards.deals.{index}");
        piles(report, &at, &row.from, &row.to);
        if row.count < 1 {
            report.say(&at, "This deals no cards.", "Deal at least one.");
        }
        if personal(&row.from) && !personal(&row.to) {
            report.say(
                &at,
                "An opening deal cannot take cards from one character for the table.",
                "Deal from a shared pile.",
            );
        }
        let dealt: i64 = cards
            .deals
            .iter()
            .filter(|other| other.to == row.to)
            .map(|other| other.count)
            .sum();
        if cards
            .capacity
            .get(&row.to)
            .is_some_and(|most| dealt > *most)
        {
            report.say(
                &at,
                "The opening deal is more than this pile holds.",
                "Deal fewer cards, or let it hold more.",
            );
        }
    }
    for (zone, most) in &cards.capacity {
        report.known("cards.capacity", "zones", zone);
        if *most < 1 {
            report.say(
                "cards.capacity",
                "A pile holds at least one card.",
                "Raise the limit, or remove it.",
            );
        }
    }
    for (from, back) in &cards.reshuffle {
        piles(report, "cards.reshuffle", back, from);
    }
    for (index, row) in cards.draws.iter().enumerate() {
        let at = format!("cards.draws.{index}");
        piles(report, &at, &row.from, &row.to);
        if row.count < 1 {
            report.say(&at, "This draws no cards.", "Draw at least one.");
        }
        report.deed(&at, &row.deed, false, false);
    }
    for (index, row) in cards.plays.iter().enumerate() {
        let at = format!("cards.plays.{index}");
        report.known(&format!("{at}.card"), "cards", &row.card);
        piles(report, &at, &row.from, &row.to);
        report.deed(&at, &row.deed, aims_at_target(&row.deed), false);
    }
    for (index, row) in cards.markets.iter().enumerate() {
        let at = format!("cards.markets.{index}");
        piles(report, &at, &row.from, &row.to);
        report.known(&format!("{at}.pays"), "resources", &row.pays);
        if !row.refill.is_empty() {
            report.known(&format!("{at}.refill"), "zones", &row.refill);
        }
        if row.prices.is_empty() {
            report.say(&at, "Nothing in this market has a price.", "Price a card.");
        }
        for (card, price) in &row.prices {
            report.known(&format!("{at}.prices"), "cards", card);
            if *price < 0 {
                report.say(&at, "A price is zero or more.", "Change the price.");
            }
        }
        report.deed(&at, &row.deed, false, false);
    }
    for (index, row) in cards.commits.iter().enumerate() {
        let at = format!("cards.commits.{index}");
        piles(report, &at, &row.from, &row.to);
        let drawn = doc["cards"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|card| card["icons"].get(&row.icon).is_some());
        if row.icon.trim().is_empty() || !drawn {
            report.say(
                &format!("{at}.icon"),
                "No card carries this icon.",
                "Choose an icon that is on a card.",
            );
        }
        if row.most < 1 || row.most > 20 {
            report.say(
                &at,
                "Let the player commit 1 to 20 cards.",
                "Change the limit.",
            );
        }
        if !row.opposes.is_empty() {
            report.known(&format!("{at}.opposes"), "zones", &row.opposes);
            let open = crate::piles::zone_meta(doc, &row.opposes)
                .and_then(|zone| zone.get("opposed_icons"))
                .and_then(Value::as_array)
                .is_some_and(|icons| icons.iter().any(|icon| icon == &row.icon));
            if !open {
                report.say(
                    &format!("{at}.opposes"),
                    "That pile does not count this icon against others.",
                    "Turn the icon on for the pile under Engine, Piles.",
                );
            }
        }
        report.deed(&at, &row.deed, true, true);
        if row.deed.check.is_some() {
            report.say(
                &at,
                "The committed cards already decide this.",
                "Remove the separate check.",
            );
        }
    }
    for (index, row) in cards.passes.iter().enumerate() {
        let at = format!("cards.passes.{index}");
        report.known(&format!("{at}.from"), "zones", &row.from);
        report.known(&format!("{at}.to"), "zones", &row.to);
        if !personal(&row.to) {
            report.say(
                &format!("{at}.to"),
                "Everyone shares that pile, so nobody is given the card.",
                "Choose a pile each character has.",
            );
        }
        report.deed(&at, &row.deed, true, false);
    }
    for (index, row) in cards.triggers.iter().enumerate() {
        let at = format!("cards.triggers.{index}");
        report.known(&format!("{at}.enters"), "zones", &row.enters);
        if !row.card.is_empty() {
            report.known(&format!("{at}.card"), "cards", &row.card);
        }
        report.effects(&format!("{at}.gives"), &row.gives, Site::Automatic);
        if row.gives.is_empty() {
            report.say(
                &at,
                "Nothing happens when this card arrives.",
                "Add what happens.",
            );
        }
    }
}
/// Whether some step asks for `name` and could take `answer`. A choice made from
/// a character's own numbers is only known at the table.
fn asks(steps: &Value, name: &str, answer: &str) -> bool {
    steps.as_array().into_iter().flatten().any(|step| {
        let here = step["op"] == "choice"
            && step["as"] == *name
            && step["options"].as_array().into_iter().flatten().any(|row| {
                !row["each"].is_null() || row["id"] == *answer || row["label"] == *answer
            });
        here || ["then", "else", "steps"]
            .iter()
            .any(|key| asks(&step[*key], name, answer))
    })
}
