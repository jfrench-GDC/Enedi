//! The shop: its cart, and what the shelf already holds.

use super::*;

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
    /// and shows under Community; until then it stays in Your Stuff.
    pub fn in_shop_scenario(&self, scene: &Scenario) -> bool {
        !scene.file.is_empty() && scene.built_in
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

    /// Shop Rule Sets: select a listing for the side panel (does not open the editor).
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

    /// Acquire a shop ruleset into Your Stuff. Built-ins are already owned.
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

    /// Acquire a shop scenario into Your Stuff.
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

    /// Acquire a shop asset or pack into Your Stuff. Local files are already owned.
    pub fn buy_shop_asset(&mut self, id: &str) {
        let _ = id;
        self.status = "Already in your library.".into();
    }
}
