//! The controls of the steps that use cards part by part, move them along a line, draw
//! them with bonus cards, and prove that a set cannot be beaten.
use super::*;

impl Editor<'_> {
    /// The card that goes into a line, or none to move the whole line.
    pub(super) fn slid_card(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let none = Some("No card: the whole line moves");
        self.one_card(site, "card", &step["card"], label, known, none)
    }

    pub(super) fn how_many(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        let one = json!({"lit": 1});
        let now = if step[key].is_null() {
            &one
        } else {
            &step[key]
        };
        let value = self.expr(&site.child(key), now, label, known, "number", 1, None);
        column().key(site.key(key)).child(value)
    }

    /// A mark that cards show. Drawing goes on or stops without one as well.
    pub(super) fn card_mark(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
    ) -> El {
        let doc = Value::Object(self.doc.clone());
        let mut rows = crate::procedure_ui::piles::icon_options(&doc);
        if key != "rank" {
            rows.insert(0, (String::new(), "No mark".into()));
        } else if rows.is_empty() {
            return shell::prose(self.k, "Give the cards marks on the Cards tab first.")
                .key(site.key(key));
        }
        let place = site.clone();
        chooser(
            self.s,
            self.k,
            &site.key(key),
            label,
            &rows,
            through(step, key),
            move |s, id| {
                let mark = if id.is_empty() {
                    Value::Null
                } else {
                    json!(id)
                };
                place.put(s, key, mark)
            },
        )
    }

    /// Shapes in the order they were pressed. Pressing one again takes it out.
    pub(super) fn ranked_shapes(&self, site: &Site, step: &Value, label: &str) -> El {
        let at = site.key("groups");
        let chosen: Vec<String> = (step["groups"].as_array().into_iter().flatten())
            .filter_map(|row| row.as_str().map(str::to_owned))
            .collect();
        let rows = self.definitions("groups").map(|row| {
            let place = chosen.iter().position(|id| *id == pid(row));
            let name = match place {
                Some(place) => format!("{}. {}", place + 1, label_of(row)),
                None => label_of(row),
            };
            (pid(row), name)
        });
        let rows: Vec<(String, String)> = rows.collect();
        if rows.is_empty() {
            return shell::prose(
                self.k,
                "Add shapes on the Groups page of the Play tab first.",
            )
            .key(at);
        }
        let (place, now) = (site.clone(), chosen.clone());
        column().key(at.clone()).child(pickers::choice_chips(
            self.k,
            label,
            &at,
            &rows,
            &chosen,
            move |s, id| {
                let mut next = now.clone();
                match next.iter().position(|row| row == id) {
                    Some(index) => drop(next.remove(index)),
                    None => next.push(id.to_owned()),
                }
                place.put(s, "groups", json!(next));
            },
        ))
    }
}
