//! The controls of a step that plays a card to a trick.
use super::*;

impl Editor<'_> {
    /// The tricks of this book, by id.
    fn tricks(&self) -> Vec<(String, String)> {
        let rows = self.definitions("tricks");
        rows.map(|row| (pid(row), label_of(row))).collect()
    }

    /// Where a picked card can come from: any card in a pile, or what a trick allows.
    pub(super) fn card_sources(&self) -> Vec<(String, String)> {
        let doc = Value::Object(self.doc.clone());
        let piles = self.definitions("zones").map(|row| {
            let id = pid(row);
            let name = crate::procedure_ui::piles::pile_name(&doc, &id).to_owned();
            (format!("zone.{id}"), name)
        });
        let tricks = self.tricks().into_iter();
        let tricks =
            tricks.map(|(id, name)| (format!("trick.{id}"), format!("What {name} allows")));
        let moves = self.definitions("columns").next();
        let moves = moves.map(|_| ("lift.any".into(), "Columns, if it can move".into()));
        piles.chain(tricks).chain(moves).collect()
    }

    pub(super) fn trick_played(&self, site: &Site, step: &Value, label: &str) -> El {
        let (place, rows) = (site.clone(), self.tricks());
        if rows.is_empty() {
            return shell::prose(self.k, "Add a trick on the Play tab, then choose it here.")
                .key(site.key("trick"));
        }
        chooser(
            self.s,
            self.k,
            &site.key("trick"),
            label,
            &rows,
            through(step, "trick"),
            move |s, id| place.put(s, "trick", json!(id)),
        )
    }

    /// The climb or the groups on the table a step is about.
    pub(super) fn played_in(&self, site: &Site, step: &Value, label: &str) -> El {
        let (list, page) = match step["op"].as_str() {
            Some("climb") => ("climbs", "Groups"),
            Some("register") => ("lists", "Lists"),
            Some("refill" | "slide") => ("offers", "Offers"),
            _ => ("layouts", "Groups"),
        };
        // Only cards that keep their place lie in a line.
        let line = |row: &&Value| step["op"] != "slide" || row["stay"] == true;
        let rows: Vec<_> = (self.definitions(list).filter(line))
            .map(|row| (pid(row), label_of(row)))
            .collect();
        if rows.is_empty() {
            let text = format!("Add one on the {page} page of the Play tab first.");
            return shell::prose(self.k, &text).key(site.key("of"));
        }
        let (place, now) = (site.clone(), through(step, "of"));
        chooser(
            self.s,
            self.k,
            &site.key("of"),
            label,
            &rows,
            now,
            move |s, id| place.put(s, "of", json!(id)),
        )
    }

    /// Cards that an earlier step let the player pick.
    pub(super) fn picked_cards(
        &self,
        site: &Site,
        step: &Value,
        label: &str,
        known: &Bindings,
    ) -> El {
        self.picked_for(site, step, "cards", label, known)
    }

    /// The card in play that others are put with.
    pub(super) fn put_with(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        self.picked_for(site, step, "onto", label, known)
    }

    pub(super) fn put_how(&self, site: &Site, step: &Value, label: &str) -> El {
        let joins = self
            .definitions("in_play")
            .filter_map(|row| row["joins"].as_array())
            .flatten();
        let rows: Vec<_> = joins.map(|row| (pid(row), label_of(row))).collect();
        if rows.is_empty() {
            return shell::prose(self.k, "Add one on the In play page of the Play tab first.")
                .key(site.key("how"));
        }
        let (place, now) = (site.clone(), through(step, "how"));
        chooser(
            self.s,
            self.k,
            &site.key("how"),
            label,
            &rows,
            now,
            move |s, id| place.put(s, "how", json!(id)),
        )
    }

    pub(super) fn put_side(&self, site: &Site, step: &Value, label: &str) -> El {
        let mut rows = choices(&[("", "The whole card")]);
        for card in self.definitions("cards") {
            for side in card["sides"].as_array().into_iter().flatten() {
                let row = (pid(side), label_of(side));
                if !rows.iter().any(|(id, _)| *id == row.0) {
                    rows.push(row);
                }
            }
        }
        if rows.len() == 1 && step["side"].is_null() {
            return shell::prose(self.k, "No card has sides yet.").key(site.key("side"));
        }
        let (place, now) = (site.clone(), through(step, "side"));
        chooser(
            self.s,
            self.k,
            &site.key("side"),
            label,
            &rows,
            now,
            move |s, id| place.put(s, "side", json!(id)),
        )
    }

    fn picked_for(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        let rows: Vec<(String, String)> = (known.iter())
            .filter(|(_, row)| row.kind == "card")
            .filter_map(|(id, row)| Some((id.strip_prefix("picked.")?.into(), row.label.clone())))
            .collect();
        if rows.is_empty() {
            return shell::prose(
                self.k,
                "Let the player choose cards earlier in this action.",
            )
            .key(site.key(key));
        }
        let (place, now) = (site.clone(), through(&step[key], "picked"));
        chooser(
            self.s,
            self.k,
            &site.key(key),
            label,
            &rows,
            now,
            move |s, id| place.put(s, key, json!({"picked": id})),
        )
    }

    /// A card in the group that more cards are added to, or a group of their own.
    pub(super) fn onto(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let none = Some("A new group");
        self.one_card(site, "onto", &step["onto"], label, known, none)
    }

    /// The card that others are put next to.
    pub(super) fn beside(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        self.one_card(site, "beside", &step["beside"], label, known, None)
    }

    pub(super) fn moved_card(
        &self,
        site: &Site,
        step: &Value,
        label: &str,
        known: &Bindings,
    ) -> El {
        self.one_card(site, "card", &step["card"], label, known, None)
    }

    /// The pile an earlier question asked for.
    pub(super) fn moved_to(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let rows: Vec<(String, String)> = (known.iter())
            .filter(|(_, row)| row.kind == "pile")
            .map(|(id, row)| (id.clone(), row.label.clone()))
            .collect();
        if rows.is_empty() {
            return shell::prose(
                self.k,
                "Ask the player where the card goes earlier in this action, then choose it here.",
            )
            .key(site.key("to"));
        }
        let place = site.clone();
        chooser(
            self.s,
            self.k,
            &site.key("to"),
            label,
            &rows,
            through(&step["to"], "ref"),
            move |s, id| place.put(s, "to", json!({"ref": id})),
        )
    }

    /// Which card the piles offered as answers are for.
    pub(super) fn goes_to(&self, at: &Site, option: &Value, known: &Bindings) -> El {
        let each = option["each"].as_str().unwrap_or("");
        let now = json!({"ref": each.strip_prefix("onto.").unwrap_or("")});
        let rows = known.iter().filter(|(id, _)| !id.starts_with("picked."));
        let rows: Vec<(String, String)> = (rows.filter(|(_, row)| row.kind == "card"))
            .map(|(id, row)| (id.clone(), row.label.clone()))
            .collect();
        if rows.is_empty() {
            return shell::prose(
                self.k,
                "Ask the player for a card that can move earlier in this action.",
            )
            .key(at.key("each"));
        }
        let place = at.clone();
        chooser(
            self.s,
            self.k,
            &at.key("each"),
            "Any pile that takes",
            &rows,
            through(&now, "ref"),
            move |s, id| place.put(s, "each", json!(format!("onto.{id}"))),
        )
    }

    /// A card that an earlier question asked for.
    pub(super) fn one_card(
        &self,
        site: &Site,
        field: &'static str,
        node: &Value,
        label: &str,
        known: &Bindings,
        none: Option<&str>,
    ) -> El {
        let mut rows: Vec<(String, String)> = (none.iter())
            .map(|none| (String::new(), none.to_string()))
            .collect();
        let cards = known.iter().filter(|(id, _)| !id.starts_with("picked."));
        let cards = cards.filter(|(_, row)| row.kind == "card");
        rows.extend(cards.map(|(id, row)| (id.clone(), row.label.clone())));
        if rows.is_empty() {
            return shell::prose(
                self.k,
                "Ask the player for a card earlier in this action, then choose it here.",
            )
            .key(site.key(field));
        }
        let place = site.clone();
        let now = through(node, "ref");
        chooser(
            self.s,
            self.k,
            &site.key(field),
            label,
            &rows,
            now,
            move |s, id| {
                let card = match id {
                    "" => Value::Null,
                    id => json!({"ref": id}),
                };
                place.put(s, field, card)
            },
        )
    }

    /// The next few cards of a pile, all of them, or the ones somebody picked.
    pub(super) fn sent_cards(
        &self,
        site: &Site,
        step: &Value,
        label: &str,
        known: &Bindings,
    ) -> El {
        let cards = &step["cards"];
        let mut rows = choices(&[("first", "The next few"), ("all", "All of them")]);
        rows.extend(
            known
                .iter()
                .filter(|(_, row)| row.kind == "card")
                .filter_map(|(id, row)| {
                    let name = id.strip_prefix("picked.")?;
                    Some((format!("picked/{name}"), row.label.clone()))
                }),
        );
        if self.definitions("offers").next().is_some() {
            let picked = known.iter().filter(|(_, row)| row.kind == "card");
            rows.extend(picked.filter_map(|(id, row)| {
                let name = id.strip_prefix("picked.")?;
                let text = format!("The card at the same place as {}", row.label);
                Some((format!("matching/{name}"), text))
            }));
        }
        let matching = cards["matching"].as_str();
        let now = match cards["picked"].as_str() {
            Some(name) => format!("picked/{name}"),
            None if matching.is_some() => format!("matching/{}", matching.unwrap_or("")),
            None if cards["all"] == true => "all".into(),
            None => "first".into(),
        };
        let place = site.clone();
        let mut body = column().child(chooser(
            self.s,
            self.k,
            &site.key("cards"),
            label,
            &rows,
            &now,
            move |s, pick| {
                let cards = match pick.split_once('/') {
                    Some((way, name)) => json!({way: name}),
                    None if pick == "all" => json!({"all": true}),
                    None => json!({"first": {"lit": 1}}),
                };
                place.put(s, "cards", cards)
            },
        ));
        if !cards["first"].is_null() {
            let at = site.child("cards/first");
            let count = &cards["first"];
            body = body.child(self.expr(&at, count, "How many", known, "number", 1, None));
        }
        body
    }

    /// Whose pile the cards go to, when each player has one.
    pub(super) fn sent_to(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let to = through(step, "to");
        let mut piles = self.definitions("zones").filter(|row| pid(row) == to);
        if piles.all(|row| row["owner"] != "personal") && step["seat"].is_null() {
            return shell::prose(self.k, "Everyone shares the pile they go to.")
                .key(site.key("seat"));
        }
        let mut rows = choices(&[
            ("", "The acting character"),
            ("target", "The selected other character"),
            ("next", "The next player"),
            ("previous", "The player before"),
            ("others", "Every other player"),
            ("everyone", "Every player"),
        ]);
        if self.definitions("in_play").next().is_some() {
            rows.push(("owner".into(), "The player each card belongs to".into()));
        }
        rows.extend(self.answerers(known));
        let now = match &step["seat"] {
            Value::Null => String::new(),
            Value::String(who) => who.clone(),
            node => Self::target_key(&json!({"target": node})),
        };
        let (place, write) = (site.clone(), self.target_node(known));
        chooser(
            self.s,
            self.k,
            &site.key("seat"),
            label,
            &rows,
            &now,
            move |s, pick| {
                let who = match enedi_core::card_moves::SEATS.contains(&pick) {
                    true => json!(pick),
                    false => write(pick),
                };
                place.put(s, "seat", who)
            },
        )
    }

    pub(super) fn trick_card(
        &self,
        site: &Site,
        step: &Value,
        label: &str,
        known: &Bindings,
    ) -> El {
        let cards: Vec<(String, String)> = known
            .iter()
            .filter(|(id, row)| row.kind == "card" && !id.starts_with("picked."))
            .map(|(id, row)| (id.clone(), row.label.clone()))
            .collect();
        if cards.is_empty() {
            return shell::prose(
                self.k,
                "Ask the player for a card earlier in this action, then choose it here.",
            )
            .key(site.key("card"));
        }
        let place = site.clone();
        chooser(
            self.s,
            self.k,
            &site.key("card"),
            label,
            &cards,
            through(&step["card"], "ref"),
            move |s, id| place.put(s, "card", json!({"ref": id})),
        )
    }
}
