//! Auctions and votes, as an author sets them up.
//!
//! Each part that an author can leave out has a button that adds it, so a new
//! step starts with the few things every auction or vote needs.
use super::*;
use enedi_core::{auctions, ballots, commitments};

const BIDDERS: &[(&str, &str)] = &[
    ("everyone", "Everyone, from whoever acts"),
    ("others", "Every other player"),
];
const STYLES: &[(&str, &str)] = &[
    ("rising", "In turn, each higher than the last"),
    ("sealed", "All at once, in secret"),
    ("falling", "The price falls until somebody takes it"),
];
const PRICES: &[(&str, &str)] = &[
    ("own", "The winner pays what they bid"),
    ("second", "The winner pays the second highest bid"),
    ("all", "Everyone pays what they bid"),
];
const DRAWS: &[(&str, &str)] = &[
    ("first", "Whoever sits nearest to whoever acts"),
    ("nobody", "Nobody"),
];
const NEEDS: &[(&str, &str)] = &[
    ("most", "The answer with the most votes"),
    ("half", "An answer with more than half"),
    ("two_thirds", "An answer with two thirds"),
    ("all", "An answer everyone gave"),
];
const BREAKS: &[(&str, &str)] = &[
    ("nobody", "It stays undecided"),
    ("self", "The acting player's own vote decides"),
    ("first", "The answer listed first wins"),
];

/// A number an author can add, and its words.
type Part = (&'static str, &'static str, &'static str, i64);

/// The numbers that fit how players bid.
fn parts(style: &str) -> Vec<Part> {
    let most = ("most", "Nobody can bid more than", "Set a highest bid…", 10);
    match style {
        "sealed" => vec![
            (
                "reserve",
                "Do not sell for less than",
                "Set a lowest price…",
                1,
            ),
            most,
        ],
        "falling" => vec![
            ("from", "The price starts at", "Set the first price…", 10),
            (
                "raise",
                "Each time all pass it falls by",
                "Set how fast it falls…",
                1,
            ),
            ("reserve", "It stops at", "Set a lowest price…", 1),
            most,
        ],
        _ => vec![
            ("from", "The first bid is at least", "Set a first bid…", 1),
            (
                "raise",
                "Each bid is higher by at least",
                "Set a smallest raise…",
                1,
            ),
            (
                "reserve",
                "Do not sell for less than",
                "Set a lowest price…",
                1,
            ),
            most,
        ],
    }
}

/// Change how players bid, and drop what the new way has no use for.
fn bid_by(step: &mut serde_json::Map<String, Value>, style: &str) {
    step.insert("style".into(), json!(style));
    if style != "rising" {
        step.remove("rounds");
        step.remove("back");
    }
    if style != "sealed" {
        step.remove("tie");
        step.remove("change");
        if step.get("price").is_some_and(|price| price == "second") {
            step.remove("price");
        }
    }
    if style == "sealed" {
        step.remove("from");
        step.remove("raise");
    }
    if style == "falling" && !step.contains_key("from") {
        step.insert("from".into(), literal("number", 10));
    }
}

/// A new auction, paid from the first value each player has.
pub(super) fn auction(name: &str, doc: &serde_json::Map<String, Value>) -> Value {
    let mut step = json!({"op": "auction", "as": name, "prompt": "Your bid",
        "ask": {"who": "everyone"}});
    let rows = doc.get("resources").and_then(Value::as_array);
    let own = rows
        .into_iter()
        .flatten()
        .find(|row| row["owner"] == "personal" && row["each"] != true);
    match own {
        Some(row) => step["resource"] = json!(pid(row)),
        None => step["most"] = literal("number", 10),
    }
    step
}

/// What later steps can read once an auction or a vote is over.
pub(super) fn bind_result(step: &Value, kind: &'static str, known: &mut Bindings) {
    let id = through(step, "as");
    if id.is_empty() {
        return;
    }
    let mut keep = |part: &str, words: String, kind: &'static str| {
        known.insert(
            format!("{id}{part}"),
            Binding {
                label: words,
                kind,
                capture: None,
            },
        );
    };
    if step["op"] == "auction" {
        keep("", format!("{}, the price", pretty(id)), "number");
        keep(".sold", format!("{}, sold", pretty(id)), "boolean");
        return;
    }
    keep("", format!("{}, the answer that won", pretty(id)), kind);
    for (part, words) in [
        ("passed", "decided"),
        ("tied", "a tie"),
        ("enough", "enough votes"),
        ("votes", "votes for the winner"),
    ] {
        let found = ballots::PARTS.iter().find(|(name, _)| *name == part);
        let kind = found.map_or("number", |(_, kind)| kind);
        keep(
            &format!(".{part}"),
            format!("{}, {words}", pretty(id)),
            kind,
        );
    }
}

/// How an auction's answers are named where a step acts on who gave them.
pub(super) fn results(step: &Value) -> Option<Vec<(&'static str, &'static str)>> {
    (step["op"] == "auction").then(|| {
        vec![
            (auctions::WON, "The winner"),
            (auctions::LOST, "Everyone who lost"),
        ]
    })
}

impl Editor<'_> {
    /// A number the author may leave out: a button that adds it, or the number
    /// and a button that takes it away.
    pub(super) fn maybe_number(
        &self,
        site: &Site,
        step: &Value,
        part: Part,
        known: &Bindings,
    ) -> El {
        let (key, label, adds, first) = part;
        let place = site.clone();
        if step[key].is_null() {
            return press(
                self.k,
                adds,
                site.key(&format!("{key}/add")),
                false,
                move |s| place.put(s, key, literal("number", first)),
            );
        }
        let panel = self.expression(site, key, label, &step[key], known, "number", first);
        let needed = match key {
            "most" => step["resource"].is_null(),
            "from" => step["style"] == "falling",
            _ => false,
        };
        if needed {
            return panel;
        }
        let words = format!("Remove “{label}”");
        column().child(panel).child(press(
            self.k,
            &words,
            site.key(&format!("{key}/remove")),
            false,
            move |s| place.put(s, key, Value::Null),
        ))
    }

    /// A choice that is left out of the book while it is the usual one.
    pub(super) fn usual(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        rows: &[(String, String)],
    ) -> El {
        let first = rows.first().map(|(id, _)| id.clone()).unwrap_or_default();
        let now = step[key].as_str().unwrap_or(&first).to_owned();
        let place = site.clone();
        chooser(
            self.s,
            self.k,
            &site.key(key),
            label,
            rows,
            &now,
            move |s, pick| {
                let value = if pick == first {
                    Value::Null
                } else {
                    json!(pick)
                };
                place.put(s, key, value)
            },
        )
    }

    pub(super) fn on_or_off(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        words: &str,
    ) -> El {
        let (place, now) = (site.clone(), step[key] == true);
        pickers::switch(self.k, words, &site.key(key), now, move |s| {
            place.put(s, key, if now { Value::Null } else { json!(true) })
        })
    }

    /// Who can bid.
    pub(super) fn bidders(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let at = site.child("ask");
        let (ask, place) = (&step["ask"], at.clone());
        let panel = column().key(site.key("ask")).child(chooser(
            self.s,
            self.k,
            &at.key("who"),
            label,
            &choices(BIDDERS),
            ask["who"].as_str().unwrap_or("everyone"),
            move |s, who| place.put(s, "who", json!(who)),
        ));
        panel.child(self.only_when(
            &at,
            ask,
            "Let only some players bid…",
            "Let all of them bid",
            known,
        ))
    }

    /// A rule each seat has to fit, which the author may leave out.
    pub(super) fn only_when(
        &self,
        at: &Site,
        ask: &Value,
        adds: &str,
        removes: &str,
        known: &Bindings,
    ) -> El {
        let mut panel = column();
        let (words, rule) = if ask["when"].is_null() {
            (adds, literal("boolean", 1))
        } else {
            let rule = &ask["when"];
            panel = panel.child(self.expression(
                at,
                "when",
                "A player takes part only when",
                rule,
                known,
                "boolean",
                0,
            ));
            (removes, Value::Null)
        };
        let place = at.clone();
        panel.child(press(self.k, words, at.key("when"), false, move |s| {
            place.put(s, "when", rule.clone())
        }))
    }

    /// How players bid, and every limit that fits.
    pub(super) fn bidding(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let style = auctions::style(step);
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("style"),
            label,
            &choices(STYLES),
            style,
            move |s, style| {
                place.edit(s, |step| {
                    if let Some(step) = step.as_object_mut() {
                        bid_by(step, style);
                    }
                })
            },
        ));
        for part in parts(style) {
            panel = panel.child(self.maybe_number(site, step, part, known));
        }
        match style {
            "sealed" => {
                panel = panel.child(self.on_or_off(
                    site,
                    step,
                    "change",
                    "They can change a bid until they lock in",
                ));
            }
            "rising" => {
                let place = site.clone();
                panel = panel
                    .child(self.on_or_off(site, step, "back", "A player who passed can bid again"))
                    .child(pickers::number_opt(
                        self.k,
                        self.s,
                        &site.key("rounds"),
                        "Times round the table, if limited",
                        step["rounds"].as_i64(),
                        1..=auctions::MOST_ROUNDS,
                        true,
                        move |s, n| place.put(s, "rounds", n.map_or(Value::Null, |n| json!(n))),
                    ));
            }
            _ => {}
        }
        panel
    }

    /// What bids are paid in, and who pays.
    pub(super) fn paid_in(&self, site: &Site, step: &Value, label: &str) -> El {
        let mut rows = choices(&[("", "Nothing is paid")]);
        rows.extend(
            self.definitions("resources")
                .filter(|row| row["owner"] == "personal" && row["each"] != true)
                .map(|row| (pid(row), label_of(row))),
        );
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("resource"),
            label,
            &rows,
            through(step, "resource"),
            move |s, id| {
                place.edit(s, |step| {
                    let Some(step) = step.as_object_mut() else {
                        return;
                    };
                    if !id.is_empty() {
                        step.insert("resource".into(), json!(id));
                        return;
                    }
                    step.remove("resource");
                    step.remove("price");
                    // Nothing else says how high a bid can go.
                    step.entry("most").or_insert_with(|| literal("number", 10));
                })
            },
        ));
        if step["resource"].is_null() {
            return panel;
        }
        let mut prices = choices(PRICES);
        let secret = auctions::style(step) == "sealed";
        prices.retain(|(id, _)| secret || id != "second");
        panel = panel.child(self.usual(site, step, "price", "Who pays", &prices));
        if secret {
            panel = panel.child(self.usual(
                site,
                step,
                "tie",
                "If the highest bids are the same, it goes to",
                &choices(DRAWS),
            ));
        }
        panel
    }

    /// What decides a vote.
    pub(super) fn deciding(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let question = self.asked_by(step).unwrap_or(Value::Null);
        let mut skips = choices(&[("", "Every answer counts")]);
        skips.extend(turns::named_answers(&question));
        let place = site.clone();
        let mut panel = column();
        if question["sealed"].is_object() && !commitments::keeps(&question) {
            panel = panel.child(shell::prose(
                self.k,
                "This question shows who gave which answer. To show only the totals, keep its answers sealed.",
            ));
        }
        panel
            .child(self.usual(site, step, "needs", label, &choices(NEEDS)))
            .child(self.usual(site, step, "tie", "If it is a tie", &choices(BREAKS)))
            .child(chooser(
                self.s,
                self.k,
                &site.key("abstain"),
                "An answer that is not a vote",
                &skips,
                through(step, "abstain"),
                move |s, id| {
                    let value = if id.is_empty() {
                        Value::Null
                    } else {
                        json!(id)
                    };
                    place.put(s, "abstain", value)
                },
            ))
            .child(self.maybe_number(
                site,
                step,
                (
                    "weight",
                    "Each player's vote counts as",
                    "Give votes a weight…",
                    1,
                ),
                known,
            ))
            .child(self.maybe_number(
                site,
                step,
                (
                    "at_least",
                    "Votes needed to count",
                    "Ask for enough votes…",
                    1,
                ),
                known,
            ))
    }

    /// The kind of value the winner of a vote is.
    pub(super) fn vote_kind(&self, step: &Value) -> &'static str {
        self.asked_by(step)
            .map_or("text", |asked| joint::kind_of(&asked))
    }
}

/// What these steps do, in a line of the outline.
pub(crate) fn sentence(step: &Value) -> String {
    if step["op"] == "tally" {
        return match step["needs"].as_str() {
            Some("half") => "Count the votes; more than half decides".into(),
            Some("two_thirds") => "Count the votes; two thirds decide".into(),
            Some("all") => "Count the votes; all must agree".into(),
            _ => "Count the votes; the most votes decide".into(),
        };
    }
    match auctions::style(step) {
        "sealed" => "Auction by secret bids".into(),
        "falling" => "Auction at a falling price".into(),
        _ => "Auction by rising bids".into(),
    }
}

/// Whether votes on this question can be counted.
pub(super) fn can_count(step: &Value) -> bool {
    step["op"] == "choice" && step["ask"].is_object() && commitments::kind(step) != "card"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_how_players_bid_leaves_nothing_behind() {
        let mut step = auction("sale", &serde_json::Map::new());
        let all = json!({"rounds": 2, "back": true, "tie": "nobody", "price": "second",
            "change": true, "raise": {"lit": 2}, "resource": "coin"});
        for (key, value) in all.as_object().unwrap() {
            step[key] = value.clone();
        }
        let row = step.as_object_mut().unwrap();
        for style in ["sealed", "falling", "rising", "falling", "sealed"] {
            bid_by(row, style);
            let now = Value::Object(row.clone());
            let faults = auctions::faults(&now, |_| true);
            assert!(faults.is_empty(), "{style}: {faults:?}");
        }
    }
}
