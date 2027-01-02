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
        piles.chain(tricks).collect()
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

    pub(super) fn trick_card(
        &self,
        site: &Site,
        step: &Value,
        label: &str,
        known: &Bindings,
    ) -> El {
        let cards: Vec<(String, String)> = known
            .iter()
            .filter(|(_, row)| row.kind == "card")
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
