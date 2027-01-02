//! Playing a scene a player tells: what they add, who agrees and what follows.
use super::*;
use crate::journeys::Journeys;
use crate::telling::{self, Agrees, Scene, Told};

const YES: &str = "yes";
const NO: &str = "no";

impl Runner {
    pub(super) fn heard(&self, name: &str) -> String {
        let locals = &self.top().map["locals"];
        locals[name].as_str().unwrap_or("").to_string()
    }

    pub(super) fn note(&mut self, name: &str, value: Value, kind: &str) {
        self.bind(name, value, kind, "procedure", "temporary", "public");
    }

    /// Put one question to whoever acts, or go on with the only answer.
    pub(super) fn choose_one(
        &mut self,
        name: &str,
        prompt: &str,
        options: &[(String, String)],
    ) -> Result<bool, String> {
        let picked = match options {
            [] => return Err("There is nothing to choose".into()),
            [only] => Some(only.0.clone()),
            _ => self.ask(&json!({"prompt": prompt}), options)?,
        };
        let Some(picked) = picked else {
            return Ok(false);
        };
        self.note(name, json!(picked), "text");
        Ok(true)
    }

    pub(super) fn op_tell(
        &mut self,
        book: &Journeys,
        step: &Value,
    ) -> Result<&'static str, String> {
        let id = step["scene"].as_str().unwrap_or("");
        let scene = telling::scene(book, id).ok_or("That scene is gone")?;
        let actor = json_str(&self.top().map["actor"]);
        let named = |id: &str| {
            let add = scene.adds.iter().find(|row| row.id == id);
            add.map_or(String::new(), |row| row.label.clone())
        };
        let wait = |done: bool| Ok(if done { "next" } else { "wait" });
        match step["part"].as_str().unwrap_or("") {
            "add" => {
                let options: Vec<(String, String)> = telling::open(book, self, &actor, scene)
                    .iter()
                    .map(|row| (row.id.clone(), row.label.clone()))
                    .collect();
                wait(self.choose_one("add", "What do you add?", &options)?)
            }
            "which" => {
                let rows = telling::own(book, &self.journey, &actor, id);
                let options: Vec<(String, String)> = rows
                    .iter()
                    .map(|row| {
                        let open = if row.stands { "" } else { " (not agreed)" };
                        let label = format!("{}: {}{open}", named(&row.add), row.words);
                        (row.id.to_string(), label)
                    })
                    .collect();
                if !self.choose_one("which", "What do you put another way?", &options)? {
                    return Ok("wait");
                }
                let which = self.heard("which");
                let row = rows.iter().find(|row| row.id.to_string() == which);
                let add = row.ok_or("That was never said")?.add.clone();
                self.note("add", json!(add), "text");
                Ok("next")
            }
            "words" => {
                let asks = match scene.asks.trim() {
                    "" => "What happens?",
                    asks => asks,
                };
                let prompt = format!("{}: {asks}", named(&self.heard("add")));
                self.op_choice(&json!({"op": "choice", "as": "words", "type": "text",
                    "prompt": prompt, "write": telling::WORDS}))
            }
            "when" => {
                let mut options = vec![("now".to_string(), "After everything so far".to_string())];
                let rows = telling::told(&self.journey);
                let before = |row: &Told| (row.id.to_string(), format!("Before: {}", row.words));
                options.extend(rows.iter().filter(|row| row.stands).map(before));
                wait(self.choose_one("when", "When does it happen?", &options)?)
            }
            "agree" => self.agreed_to(scene, &named(&self.heard("add"))),
            _ => self.settle_told(book, scene, &actor),
        }
    }

    /// Everyone who has a say gives it. One objection is enough to hold it up.
    fn agreed_to(&mut self, scene: &Scene, label: &str) -> Result<&'static str, String> {
        let words = self.heard("words");
        let prompt = format!("{label}: \u{201c}{words}\u{201d} Do you agree?");
        let mut options = json!([{"id": YES, "label": "I agree"}, {"id": NO, "label": "I object"}]);
        let mut step = json!({"op": "choice", "as": "agree", "type": "text", "prompt": prompt});
        if scene.agrees == Agrees::Gm {
            for row in options.as_array_mut().into_iter().flatten() {
                row["value"] = row["id"].clone();
            }
            step["participant"] = json!("gm");
            step["visibility"] = json!("public");
            step["external"] = json!({"allowed": options});
            return self.op_choice(&step);
        }
        let alone = crate::seats::order(&self.seating, &self.seats).len() < 2;
        if alone {
            self.note("agree", json!(YES), "text");
            return Ok("next");
        }
        let who = match scene.agrees {
            Agrees::Next => "next",
            _ => "others",
        };
        step["options"] = options;
        step["ask"] = json!({"who": who});
        self.op_ask(&step)
    }

    fn settle_told(
        &mut self,
        book: &Journeys,
        scene: &Scene,
        actor: &str,
    ) -> Result<&'static str, String> {
        let (add, words, which) = (self.heard("add"), self.heard("words"), self.heard("which"));
        let ledger = &self.top().map["locals"][crate::questions::ledger("agree")];
        let objects = crate::questions::gave(ledger, &json!(NO));
        let agreed = objects.is_empty() && self.heard("agree") != NO;
        let id = match which.parse::<i64>() {
            Ok(id) => id,
            Err(_) => {
                let new = Told {
                    scene: scene.id.clone(),
                    add: add.clone(),
                    words: words.clone(),
                    by: actor.into(),
                    ..Told::default()
                };
                let order = crate::seats::order(&self.seating, &self.seats);
                let before = self.heard("when").parse().ok();
                let id = telling::add(&mut self.journey, new, before);
                telling::hand_on(&mut self.journey, scene, actor, &order);
                id
            }
        };
        let fresh = agreed && telling::settle(book, &mut self.journey, id, &words);
        let label = scene.adds.iter().find(|row| row.id == add);
        let label = label.map_or("", |row| &row.label);
        let end = if agreed { "" } else { " That is not agreed." };
        self.tell(&format!("{label}: \u{201c}{words}\u{201d}{end}"));
        self.note("fresh", json!(fresh), "boolean");
        self.note("success", json!(agreed), "boolean");
        Ok("next")
    }
}
