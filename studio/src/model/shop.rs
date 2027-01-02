//! The shop: its cart, and what the shelf already holds.

use super::*;

/// One thing Enedi itself puts in the Shop. It comes with the app, so it never
/// goes through store review.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogItem {
    /// `scenario` or `ruleset`, as submissions name them.
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    /// The rule set a scenario plays, or the family a rule set belongs to.
    pub system: String,
    pub description: String,
    pub credit: Credits,
    /// Archived on this computer, so this Shop page leaves it out.
    pub archived: bool,
    /// An admin took it off the Shop's shelves.
    pub hidden: bool,
    /// A picture an admin chose for the listing.
    pub picture: Option<String>,
    /// The planned price an admin set. Nothing is charged.
    pub price_minor: i64,
    pub price_currency: String,
}

impl CatalogItem {
    /// The picture an admin chose, else the item's own.
    pub fn art(
        &self,
        width: f32,
        own: impl FnOnce() -> Option<rune::Pixels>,
    ) -> Option<rune::Pixels> {
        match self.picture.as_deref() {
            Some(id) => crate::listings::picture(id, width),
            None => own(),
        }
    }

    pub fn key(&self) -> String {
        format!("{}:{}", self.kind, self.id)
    }
}

impl Studio {
    pub fn add_from_shelf(&mut self, id: &str) {
        match id {
            "vestry-lamp" => {
                if self.scenarios.iter().any(|scene| scene.id == "vestry-lamp") {
                    self.status = "Already added.".into();
                    return;
                }
                self.scenarios.push(vestry_lamp());
                self.status = "Added Vestry Lamp.".into();
            }
            "card-struggle" => {
                if self.books.iter().any(|book| book.id == "card-struggle") {
                    self.status = "Already added.".into();
                    return;
                }
                self.engine_drafts.remove(id);
                self.books.push(card_struggle());
                self.status = "Added Card struggle.".into();
            }
            _ => self.status = "Not on the shelf.".into(),
        }
    }

    /// Shop shelf: catalog scenarios. Your own work reaches the Shop through review
    /// and shows under Community; until then it stays on your own shelf.
    pub fn in_shop_scenario(&self, scene: &Scenario) -> bool {
        self.catalog_scenario(scene) && !self.catalog_hidden("scenario", &scene.id)
    }

    /// A scenario that comes with the app, whether or not the Shop shows it.
    pub fn catalog_scenario(&self, scene: &Scenario) -> bool {
        !scene.file.is_empty() && scene.built_in
    }

    /// Demo scenarios the Shop still offers.
    pub fn shop_offers(&self) -> Vec<Scenario> {
        shop_offer_scenarios()
            .into_iter()
            .filter(|scene| !self.catalog_hidden("scenario", &scene.id))
            .collect()
    }

    /// The Card struggle demo, while the Shop still offers it.
    pub fn shop_card_struggle(&self) -> Option<CatalogItem> {
        Some(self.listed_ruleset(&card_struggle())).filter(|item| !item.hidden)
    }

    /// How the app itself describes a scenario, before an admin's changes.
    fn own_scenario(&self, scene: &Scenario) -> CatalogItem {
        CatalogItem {
            kind: "scenario",
            id: scene.id.clone(),
            title: scene.title.clone(),
            system: self.ruleset_label(&scene.ruleset),
            description: scene.description.clone(),
            credit: scene.credit.clone(),
            archived: self.scenario_archived(&scene.file),
            hidden: false,
            picture: None,
            price_minor: 0,
            price_currency: String::new(),
        }
    }

    fn own_ruleset(&self, book: &Book) -> CatalogItem {
        CatalogItem {
            kind: "ruleset",
            id: book.id.clone(),
            title: book.name.clone(),
            system: self.family_name(&book.family).to_string(),
            description: book.says.clone(),
            credit: book.credit.clone(),
            archived: self.book_archived(&book.id),
            hidden: false,
            picture: None,
            price_minor: 0,
            price_currency: String::new(),
        }
    }

    /// An item with an admin's changes to its listing.
    fn listed(&self, mut item: CatalogItem) -> CatalogItem {
        let Some(row) = self.catalog_row(item.kind, &item.id) else {
            return item;
        };
        item.hidden = row.hidden;
        if let Some(title) = &row.title {
            item.title = title.clone();
        }
        if let Some(summary) = &row.summary {
            item.description = summary.clone();
        }
        if let Some(credits) = &row.credits {
            item.credit = credits.clone();
        }
        item.picture = row.picture_id.clone();
        item.price_minor = row.price_minor.unwrap_or(0);
        item.price_currency = row.price_currency.clone().unwrap_or_default();
        item
    }

    /// What the Shop says about a scenario. A seller's or your own is unchanged.
    pub fn listed_scenario(&self, scene: &Scenario) -> CatalogItem {
        self.listed(self.own_scenario(scene))
    }

    pub fn listed_ruleset(&self, book: &Book) -> CatalogItem {
        self.listed(self.own_ruleset(book))
    }

    fn own_catalog(&self) -> Vec<CatalogItem> {
        let mut items: Vec<CatalogItem> = shop_offer_scenarios()
            .iter()
            .map(|scene| self.own_scenario(scene))
            .collect();
        items.extend(
            self.scenarios
                .iter()
                .filter(|scene| self.catalog_scenario(scene))
                .map(|scene| self.own_scenario(scene)),
        );
        items.push(self.own_ruleset(&card_struggle()));
        items.extend(
            self.books
                .iter()
                .filter(|book| self.catalog_ruleset(book))
                .map(|book| self.own_ruleset(book)),
        );
        items
    }

    pub fn own_catalog_item(&self, kind: &str, id: &str) -> Option<CatalogItem> {
        self.own_catalog()
            .into_iter()
            .find(|item| item.kind == kind && item.id == id)
    }

    /// Everything that comes with the app and belongs in the Shop, hidden or not,
    /// scenarios first. Work from sellers is in the store's listings instead.
    pub fn shop_catalog(&self) -> Vec<CatalogItem> {
        self.own_catalog()
            .into_iter()
            .map(|item| self.listed(item))
            .collect()
    }

    /// Open a catalog item on its own Shop page.
    pub fn open_catalog_item(&mut self, kind: &str, id: &str) {
        if kind == "scenario" {
            self.show_library();
            self.pick_shop_scenario(id);
        } else {
            self.show_rules();
            self.pick_shop_ruleset(id);
        }
    }

    /// Shop › Scenarios pick: an unbought offer goes to `shop_pick`; anything owned opens as the scenario.
    pub fn pick_shop_scenario(&mut self, id: &str) {
        let unbought =
            shop_offer_scenario(id).is_some() && !self.scenarios.iter().any(|scene| scene.id == id);
        self.platform.store.pick = None;
        if unbought {
            self.shop_pick = Some(id.to_string());
            return;
        }
        self.shop_pick = None;
        self.pick_scenario(id);
    }

    /// Shop shelf: catalog rule sets.
    pub fn in_shop_ruleset(&self, book: &Book) -> bool {
        self.catalog_ruleset(book) && !self.catalog_hidden("ruleset", &book.id)
    }

    /// A rule set that comes with the app, whether or not the Shop shows it.
    pub fn catalog_ruleset(&self, book: &Book) -> bool {
        book.id != "card-struggle" && book.built_in
    }

    pub fn pick_scenario(&mut self, id: &str) {
        self.scenario = Some(id.to_string());
        self.selection = Selection::Scenario(id.to_string());
        self.enter_surface(Surface::Library);
        self.load_fields();
    }

    /// Select a scenario without leaving the page you are on.
    pub fn choose_scenario(&mut self, id: &str) {
        self.scenario = Some(id.to_string());
        self.table.scenario = Some(id.to_string());
        self.selection = Selection::Scenario(id.to_string());
        self.load_fields();
    }

    /// Shop rulesets: select a listing for the side panel (does not open the editor).
    pub fn pick_shop_ruleset(&mut self, id: &str) {
        self.platform.store.pick = None;
        self.rules_mine = false;
        self.book = None;
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.selection = Selection::None;
        self.pick_shop(&format!("ruleset:{id}"));
    }

    pub fn shop_cart_has(&self, id: &str) -> bool {
        self.shop_cart.iter().any(|row| row == id)
    }

    pub fn toggle_shop_cart(&mut self, id: &str, title: &str) {
        if let Some(index) = self.shop_cart.iter().position(|row| row == id) {
            self.shop_cart.remove(index);
            self.status = format!("{title} removed from cart.");
        } else {
            self.shop_cart.push(id.to_string());
            self.status = format!("{title} added to cart.");
        }
    }

    /// Acquire a shop ruleset into your library. Built-ins are already owned.
    pub fn buy_shop_ruleset(&mut self, id: &str) {
        if self.books.iter().any(|book| book.id == id) {
            self.status = "Already in your library.".into();
            return;
        }
        if id == "card-struggle" {
            self.add_from_shelf("card-struggle");
            self.shop_cart
                .retain(|row| row != id && row != "ruleset:card-struggle");
            return;
        }
        self.status = "That ruleset is not for sale yet.".into();
    }

    /// Acquire a shop scenario into your library.
    pub fn buy_shop_scenario(&mut self, id: &str) {
        if self
            .scenarios
            .iter()
            .any(|scene| scene.id == id && !scene.file.is_empty())
        {
            self.status = "Already in your library.".into();
            return;
        }
        if id == "vestry-lamp" {
            self.add_from_shelf("vestry-lamp");
            self.shop_cart
                .retain(|row| row != id && row != "scenario:vestry-lamp" && row != "vestry-lamp");
            return;
        }
        self.status = "That scenario is not for sale yet.".into();
    }

    /// Acquire a shop asset or pack into your library. Local files are already owned.
    pub fn buy_shop_asset(&mut self, id: &str) {
        let _ = id;
        self.status = "Already in your library.".into();
    }
}
