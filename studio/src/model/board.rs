//! The scenario board: places as cards, and the doors between them.

use super::*;

/// Pending port-connect on the Places board.
#[derive(Clone, Debug)]
pub struct BoardConnect {
    pub from: String,
    /// Rubber-band tip in world points.
    pub tip: (f32, f32),
}

/// Inline canvas draft for a new place.
#[derive(Clone, Debug)]
pub struct BoardDraft {
    pub x: f32,
    pub y: f32,
    pub name: TextEdit,
    /// The place the new one joins, both ways.
    pub joins: Option<String>,
}

/// The size a place is drawn at on the map.
pub const PLACE_W: f32 = 248.0;
pub const PLACE_H: f32 = 92.0;

/// Saved camera for one scenario.
#[derive(Clone, Debug)]
pub struct BoardView {
    pub pan: (f32, f32),
    pub zoom: f32,
    pub focus: String,
    pub section: usize,
}

/// Target for a branded board context menu.
#[derive(Clone, Debug)]
pub enum BoardMenuKind {
    Canvas { world: (f32, f32) },
    Place { id: String },
    Edge { from: String, to: String },
    Person(String),
    Item(String),
    Threat(String),
    Feature { place: String, id: String },
    Fact(String),
    Sheet(String),
}

/// In-app context menu (Studio kit), not the native OS menu.
#[derive(Clone, Debug)]
pub struct BoardMenu {
    pub kind: BoardMenuKind,
    pub at: PointerPress,
}

impl Studio {
    pub fn select_place(&mut self, id: &str) {
        if self.board_try_complete_connect(id) {
            return;
        }
        self.focus_stack.clear();
        self.focus.clear();
        self.graph_edge = None;
        self.selection = Selection::Place(id.to_string());
        self.section = Section::Locations;
        // A new place opens on Basics. The tab is session state, so a field reload would keep it.
        self.drafts.remove("@inspector.tab");
        self.load_fields();
        self.pan_selection_into_view();
    }

    /// Open one location so its doors, features, people, and items are the board.
    pub fn select_place_here(&mut self, id: &str) {
        if self.board_try_complete_connect(id) {
            return;
        }
        self.selection = Selection::Place(id.to_string());
        self.section = Section::Locations;
        self.load_fields();
        self.pan_selection_into_view();
    }

    pub fn enter_place(&mut self, id: &str) {
        if self.board_try_complete_connect(id) {
            return;
        }
        if self.focus != id {
            if !self.focus.is_empty() {
                if self.focus_stack.last().map(String::as_str) != Some(self.focus.as_str()) {
                    self.focus_stack.push(self.focus.clone());
                }
            }
            self.focus_stack.retain(|row| row != id);
            self.focus_stack.push(id.to_string());
        }
        self.focus = id.to_string();
        self.graph_edge = None;
        self.board_connect = None;
        self.selection = Selection::Place(id.to_string());
        self.section = Section::Locations;
        self.graph_fit_for.clear();
        self.load_fields();
    }

    pub fn show_map(&mut self) {
        self.focus.clear();
        self.focus_stack.clear();
        self.graph_edge = None;
        self.board_connect = None;
        self.board_reverse = None;
        self.graph_fit_for.clear();
    }

    pub fn open_board_menu(&mut self, kind: BoardMenuKind, at: PointerPress) {
        self.board_view_menu = false;
        self.board_menu = Some(BoardMenu { kind, at });
    }

    pub fn close_board_menus(&mut self) {
        self.board_menu = None;
        self.board_view_menu = false;
    }

    /// Escape / overview: cancel gesture, then pop focus, then clear selection.
    pub fn board_escape(&mut self) -> bool {
        if self.board_menu.is_some() || self.board_view_menu {
            self.close_board_menus();
            return true;
        }
        if self.board_connect.take().is_some() {
            self.board_reverse = None;
            return true;
        }
        if self.board_draft.take().is_some() {
            return true;
        }
        if self.board_reverse.take().is_some() {
            return true;
        }
        if self.graph_edge.take().is_some() {
            return true;
        }
        if !self.focus_stack.is_empty() || !self.focus.is_empty() {
            self.focus_stack.pop();
            if let Some(prev) = self.focus_stack.last().cloned() {
                self.focus = prev;
                self.selection = Selection::Place(self.focus.clone());
                self.graph_fit_for.clear();
                self.load_fields();
            } else {
                self.show_map();
            }
            return true;
        }
        if !matches!(self.selection, Selection::None | Selection::Scenario(_)) {
            self.selection = Selection::None;
            self.load_fields();
            return true;
        }
        false
    }

    pub fn node_at(&self, node: &str) -> Option<(f32, f32)> {
        self.node_pos.get(&self.pos_key(node)).copied()
    }

    pub fn board_view_key(&self) -> String {
        format!(
            "{}:{}:{}",
            self.scenario.as_deref().unwrap_or(""),
            self.section.index(),
            self.focus
        )
    }

    /// Fit the cards into the canvas the first time this view is shown.
    pub fn consider_fit(&mut self, view: [f32; 4], bounds: [f32; 4]) -> bool {
        self.graph_view = view;
        self.graph_bounds = bounds;
        let key = self.board_view_key();
        if self.graph_fit_for == key || view[2] < 40.0 || view[3] < 40.0 {
            return false;
        }
        self.apply_fit(view, bounds);
        self.graph_fit_for = key;
        true
    }

    pub fn fit_board(&mut self) {
        self.graph_fit_for.clear();
        if self.graph_view[2] > 40.0 {
            self.apply_fit(self.graph_view, self.graph_bounds);
            self.graph_fit_for = self.board_view_key();
        }
    }

    pub(super) fn apply_fit(&mut self, view: [f32; 4], bounds: [f32; 4]) {
        let bw = (bounds[2] - bounds[0]).max(1.0);
        let bh = (bounds[3] - bounds[1]).max(1.0);
        let zoom = ((view[2] - 48.0) / bw)
            .min((view[3] - 48.0) / bh)
            .clamp(0.22, 1.2);
        self.graph_zoom = zoom;
        self.graph_pan = (
            (view[2] - bw * zoom) / 2.0 - bounds[0] * zoom,
            (view[3] - bh * zoom) / 2.0 - bounds[1] * zoom,
        );
    }

    /// Zoom about a point in the canvas. Positive factor grows the cards.
    pub fn zoom_board_at(&mut self, factor: f32, at: (f32, f32)) {
        let old = self.graph_zoom.max(0.05);
        let new = (old * factor).clamp(0.22, 2.6);
        self.graph_pan.0 = at.0 - (at.0 - self.graph_pan.0) * (new / old);
        self.graph_pan.1 = at.1 - (at.1 - self.graph_pan.1) * (new / old);
        self.graph_zoom = new;
        self.graph_fit_for = self.board_view_key();
    }

    pub fn zoom_board(&mut self, delta: f32) {
        let factor = if delta >= 0.0 { 1.2 } else { 1.0 / 1.2 };
        let at = (self.graph_view[2] * 0.5, self.graph_view[3] * 0.5);
        self.zoom_board_at(factor, at);
    }

    /// ⌘= / ⌘−: grow or shrink the whole interface (page zoom), not the board camera.
    pub fn nudge_ui_zoom(&mut self, direction: i8) {
        self.ui_zoom_user = crate::shell::nudge_user_zoom(self.ui_zoom_user, direction);
    }

    /// ⌘0: back to the display-fit size.
    pub fn reset_ui_zoom(&mut self) {
        self.ui_zoom_user = 1.0;
    }

    pub fn wheel_board(&mut self, dx: f32, dy: f32, precise: bool, at: (f32, f32)) {
        if precise {
            self.graph_pan.0 += dx;
            self.graph_pan.1 += dy;
            self.graph_fit_for = self.board_view_key();
            return;
        }
        if dy == 0.0 {
            return;
        }
        let factor = 1.08_f32.powf(-dy / 40.0);
        // Zoom toward the selected card when it is on this view; else the cursor.
        let focal = self
            .selection_world_point()
            .map(|(x, y)| {
                let z = self.graph_zoom.max(0.05);
                (x * z + self.graph_pan.0, y * z + self.graph_pan.1)
            })
            .unwrap_or(at);
        self.zoom_board_at(factor, focal);
    }

    pub(super) fn selection_world_point(&self) -> Option<(f32, f32)> {
        let id = match &self.selection {
            Selection::Place(id) if self.focus.is_empty() => format!("place:{id}"),
            Selection::Place(id) => format!("keep:{id}"),
            Selection::Person(id) => format!("person:{id}"),
            Selection::Item(id) => format!("item:{id}"),
            _ => return None,
        };
        self.node_at(&id)
    }

    pub fn grabbing_card(&self) -> bool {
        self.node_grab.is_some()
    }

    pub fn drag_board(&mut self, d: &Drag) {
        match d.phase {
            Phase::Down => self.pan_grab = Some(self.graph_pan),
            Phase::Move => {
                if let Some((x, y)) = self.pan_grab {
                    self.graph_pan = (x + d.dx, y + d.dy);
                    self.graph_fit_for = self.board_view_key();
                }
            }
            Phase::Up => {
                if d.cancelled() {
                    if let Some(at) = self.pan_grab {
                        self.graph_pan = at;
                    }
                }
                self.pan_grab = None;
            }
        }
    }

    /// Move a card. `shown` is where it was drawn if it has never been dragged.
    /// Positions stay in this window; Save does not write them.
    pub fn drag_node(&mut self, node: &str, shown: (f32, f32), d: &Drag) {
        let key = self.pos_key(node);
        match d.phase {
            Phase::Down => {
                let at = self.node_pos.get(&key).copied().unwrap_or(shown);
                self.node_grab = Some((key, at.0, at.1));
                self.pan_grab = None;
            }
            Phase::Move => {
                if d.dx.hypot(d.dy) < 4.0 {
                    return;
                }
                let Some((key, x, y)) = self.node_grab.clone() else {
                    return;
                };
                if key != self.pos_key(node) {
                    return;
                }
                // The first move of a drag keeps where the card was. The whole drag is one step.
                if !self.node_moving {
                    self.node_moving = true;
                    self.node_pos.entry(key.clone()).or_insert((x, y));
                    self.end_board_step();
                    self.remember_board();
                }
                let z = self.graph_zoom.max(0.05);
                self.node_pos.insert(key, (x + d.dx / z, y + d.dy / z));
            }
            Phase::Up => {
                if d.cancelled() {
                    if let Some((key, x, y)) = self.node_grab.clone() {
                        self.node_pos.insert(key, (x, y));
                    }
                }
                if std::mem::take(&mut self.node_moving) {
                    self.end_board_step();
                }
                self.node_grab = None;
            }
        }
    }

    pub fn select_node(&mut self, node: &str) {
        let Some((kind, rest)) = node.split_once(':') else {
            return;
        };
        match kind {
            "place" => self.select_place(rest),
            "keep" => self.select_place_here(rest),
            "feat" => {
                if let Some((place, id)) = rest.split_once(':') {
                    self.select_feature(place, id);
                }
            }
            "person" => self.select_person(rest),
            "item" => self.select_item(rest),
            "threat" => self.select_threat(rest),
            "fact" => self.select_fact(rest),
            "aim" => {
                if let Ok(index) = rest.parse() {
                    self.select_aim(index);
                }
            }
            "sheet" => self.select_sheet(rest),
            _ => {}
        }
    }

    /// A spot in the middle of what the canvas is showing, in world points.
    pub fn drop_point(&self) -> (f32, f32) {
        let z = self.graph_zoom.max(0.05);
        let w = if self.graph_view[2] > 1.0 {
            self.graph_view[2]
        } else {
            720.0
        };
        let h = if self.graph_view[3] > 1.0 {
            self.graph_view[3]
        } else {
            520.0
        };
        (
            (w * 0.5 - self.graph_pan.0) / z,
            (h * 0.5 - self.graph_pan.1) / z,
        )
    }

    pub(crate) fn pos_key(&self, node: &str) -> String {
        format!("{}|{node}", self.scenario.as_deref().unwrap_or(""))
    }

    pub fn board_begin_connect(&mut self, from: &str, tip: (f32, f32)) {
        self.board_connect = Some(BoardConnect {
            from: from.to_string(),
            tip,
        });
        self.board_reverse = None;
        self.graph_edge = None;
        self.status = format!("Connect from {from} — drop on another place, or Esc.");
    }

    pub fn board_connect_tip(&mut self, tip: (f32, f32)) {
        if let Some(connect) = &mut self.board_connect {
            connect.tip = tip;
        }
    }

    pub fn board_cancel_connect(&mut self) {
        self.board_connect = None;
        if self.status.starts_with("Connect from ") {
            self.status.clear();
        }
    }

    pub fn board_try_complete_connect(&mut self, to: &str) -> bool {
        let Some(connect) = self.board_connect.take() else {
            return false;
        };
        if connect.from == to {
            self.board_connect = Some(connect);
            return true;
        }
        let from = connect.from;
        self.connect(&from, to);
        let has_return = self
            .open_scenario()
            .and_then(|scene| scene.places.iter().find(|place| place.id == to))
            .is_some_and(|place| place.exits.iter().any(|exit| exit == &from));
        if has_return {
            self.board_reverse = None;
            self.status = format!("Linked {from} → {to}.");
        } else {
            self.board_reverse = Some((to.to_string(), from.clone()));
            self.status = format!("Linked {from} → {to}, one way.");
        }
        self.graph_edge = Some((from, to.to_string()));
        true
    }

    pub fn board_accept_reverse(&mut self) {
        if let Some((from, to)) = self.board_reverse.take() {
            self.connect(&from, &to);
            self.status = format!("Linked {from} → {to}.");
        }
    }

    pub fn board_hit_place(
        &self,
        world: (f32, f32),
        cards: &[(String, f32, f32, f32, f32)],
    ) -> Option<String> {
        cards
            .iter()
            .rev()
            .find(|(_, x, y, w, h)| {
                world.0 >= *x && world.0 <= *x + *w && world.1 >= *y && world.1 <= *y + *h
            })
            .map(|(id, _, _, _, _)| id.clone())
    }

    pub fn select_graph_edge(&mut self, from: &str, to: &str) {
        self.graph_edge = Some((from.to_string(), to.to_string()));
        self.board_connect = None;
        self.open_place_doors(from);
    }

    pub fn open_place_doors(&mut self, id: &str) {
        self.selection = Selection::Place(id.to_string());
        self.section = Section::Locations;
        self.set_draft("@inspector.tab", "Doors");
        self.load_fields();
    }

    pub fn toggle_graph_edge_lock(&mut self) {
        let Some((from, to)) = self.graph_edge.clone() else {
            return;
        };
        let locked = {
            let Some(scene) = self.open_scenario() else {
                return;
            };
            scene
                .places
                .iter()
                .find(|place| place.id == from)
                .and_then(|place| place.doors.iter().find(|door| door.to == to))
                .is_some_and(|door| door.locked)
        };
        if let Some(scene) = self.open_scenario_mut() {
            if let Some(place) = scene.places.iter_mut().find(|p| p.id == from) {
                if let Some(door) = place.doors.iter_mut().find(|door| door.to == to) {
                    door.locked = !locked;
                    if !door.locked {
                        door.opens_with.clear();
                        door.force = false;
                    }
                } else if !locked {
                    place.doors.push(Door {
                        to: to.clone(),
                        locked: true,
                        ..Door::default()
                    });
                }
            }
        }
        self.dirty = true;
        self.load_fields();
    }

    pub fn disconnect_graph_edge(&mut self) {
        if let Some((from, to)) = self.graph_edge.clone() {
            self.disconnect(&from, &to);
        }
    }

    pub fn start_place_draft(&mut self, at: Option<(f32, f32)>) {
        if self.refuse_locked_scenario() {
            return;
        }
        // A spot the author pointed at is kept as it is. From the button, the new place
        // lands next to the selected one and joins it.
        let joins = match &self.selection {
            Selection::Place(id) if at.is_none() => Some(id.clone()),
            _ => None,
        };
        let (x, y) = at.unwrap_or_else(|| self.open_spot(joins.as_deref()));
        // Ready to type: the name is the only thing asked.
        let mut name = TextEdit::new("");
        name.focused = true;
        self.board_draft = Some(BoardDraft { x, y, name, joins });
        self.board_connect = None;
        self.graph_edge = None;
        self.section = Section::Locations;
        self.focus_stack.clear();
        self.focus.clear();
        self.pan_into_view((x, y));
    }

    pub fn board_draft_mut(&mut self) -> Option<&mut TextEdit> {
        self.board_draft.as_mut().map(|draft| &mut draft.name)
    }

    pub fn commit_place_draft(&mut self) {
        if self.refuse_locked_scenario() {
            self.board_draft = None;
            return;
        }
        let Some(draft) = self.board_draft.take() else {
            return;
        };
        let name = draft.name.text.trim().to_string();
        let name = if name.is_empty() {
            "New place".into()
        } else {
            name
        };
        let id = {
            if self.open_scenario_mut().is_none() {
                return;
            }
            self.pin_places();
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let id = fresh_id(
                &scene
                    .places
                    .iter()
                    .map(|p| p.id.clone())
                    .collect::<Vec<_>>(),
                "place",
            );
            let mut place = Place {
                id: id.clone(),
                name,
                ..Default::default()
            };
            if let Some(from) = draft
                .joins
                .as_deref()
                .and_then(|from| scene.places.iter_mut().find(|row| row.id == from))
            {
                from.exits.push(id.clone());
                place.exits.push(from.id.clone());
            }
            scene.places.push(place);
            id
        };
        self.node_pos
            .insert(self.pos_key(&format!("place:{id}")), (draft.x, draft.y));
        self.dirty = true;
        self.select_place(&id);
    }

    /// Every place on the map with the spot it is drawn at.
    pub(crate) fn place_spots(&self) -> Vec<(String, (f32, f32))> {
        let Some(scene) = self.open_scenario() else {
            return Vec::new();
        };
        let cols = (scene.places.len() as f32).sqrt().ceil().max(1.0) as usize;
        scene
            .places
            .iter()
            .enumerate()
            .map(|(index, place)| {
                let laid = (
                    20.0 + (index % cols) as f32 * (PLACE_W + 48.0),
                    20.0 + (index / cols) as f32 * (PLACE_H + 36.0),
                );
                let at = self.node_at(&format!("place:{}", place.id)).unwrap_or(laid);
                (place.id.clone(), at)
            })
            .collect()
    }

    /// The grid depends on how many places there are. Hold each where it is before that changes.
    pub(crate) fn pin_places(&mut self) {
        for (id, at) in self.place_spots() {
            let key = self.pos_key(&format!("place:{id}"));
            self.node_pos.entry(key).or_insert(at);
        }
    }

    /// Free room for a new place: beside `near`, or else around the middle of the view.
    fn open_spot(&self, near: Option<&str>) -> (f32, f32) {
        let spots = self.place_spots();
        let (step_x, step_y) = (PLACE_W + 48.0, PLACE_H + 36.0);
        let free = |at: (f32, f32)| {
            spots.iter().all(|(_, other)| {
                (at.0 - other.0).abs() >= PLACE_W + 8.0 || (at.1 - other.1).abs() >= PLACE_H + 8.0
            })
        };
        let middle = near
            .and_then(|id| spots.iter().find(|(place, _)| place == id))
            .map(|(_, at)| *at)
            .unwrap_or_else(|| self.drop_point());
        if free(middle) {
            return middle;
        }
        for ring in 1..12 {
            let far = ring as f32;
            for (dx, dy) in [
                (far, 0.0),
                (0.0, far),
                (-far, 0.0),
                (0.0, -far),
                (far, far),
                (-far, far),
                (far, -far),
                (-far, -far),
            ] {
                let at = (middle.0 + dx * step_x, middle.1 + dy * step_y);
                if free(at) {
                    return at;
                }
            }
        }
        middle
    }

    pub fn stamp_place_at_center(&mut self) {
        self.start_place_draft(None);
    }

    /// World point under a board pointer press (local to `graph-view`).
    pub fn board_world_from_view(&self, local: (f32, f32)) -> (f32, f32) {
        let z = self.graph_zoom.max(0.05);
        (
            (local.0 - self.graph_pan.0) / z,
            (local.1 - self.graph_pan.1) / z,
        )
    }

    pub fn mark_place_as_start(&mut self, id: &str) {
        if self.refuse_locked_scenario() {
            return;
        }
        let Some(scene) = self.open_scenario_mut() else {
            return;
        };
        if !scene.places.iter().any(|place| place.id == id) {
            return;
        }
        scene.starting = id.to_string();
        self.dirty = true;
        self.load_fields();
        self.status = format!("Starting place is {id}.");
    }

    pub fn mark_place_as_end(&mut self, id: &str) {
        if self.refuse_locked_scenario() {
            return;
        }
        let Some(scene) = self.open_scenario_mut() else {
            return;
        };
        if !scene.places.iter().any(|place| place.id == id) {
            return;
        }
        scene.ending = id.to_string();
        self.dirty = true;
        self.load_fields();
        self.status = format!(
            "Ending place is {id}. With your own rules, the story closes there once no aim is open."
        );
    }

    pub fn board_remove_place(&mut self, id: &str) {
        self.select_place(id);
        self.edit_entity_order(None);
    }

    pub fn add_feature_here(&mut self) {
        let place_id = if !self.focus.is_empty() {
            self.focus.clone()
        } else if let Selection::Place(id) = &self.selection {
            id.clone()
        } else {
            return;
        };
        let feature_id = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let Some(place) = scene.places.iter_mut().find(|place| place.id == place_id) else {
                return;
            };
            let feature_id = fresh_id(
                &place
                    .features
                    .iter()
                    .map(|f| f.id.clone())
                    .collect::<Vec<_>>(),
                "feature",
            );
            place.features.push(Feature {
                id: feature_id.clone(),
                name: "New feature".into(),
                ..Default::default()
            });
            feature_id
        };
        self.dirty = true;
        self.select_feature(&place_id, &feature_id);
    }

    pub fn assign_selection_to_place(&mut self, place_id: &str) {
        match self.selection.clone() {
            Selection::Person(id) => {
                if let Some(scene) = self.open_scenario_mut() {
                    if let Some(person) = scene.people.iter_mut().find(|row| row.id == id) {
                        person.place = place_id.to_string();
                        self.dirty = true;
                    }
                }
            }
            Selection::Item(id) => {
                if let Some(scene) = self.open_scenario_mut() {
                    if let Some(item) = scene.items.iter_mut().find(|row| row.id == id) {
                        item.at = place_id.to_string();
                        self.dirty = true;
                    }
                }
            }
            Selection::Threat(id) => {
                if let Some(scene) = self.open_scenario_mut() {
                    if let Some(threat) = scene.threats.iter_mut().find(|row| row.id == id) {
                        threat.place = place_id.to_string();
                        self.dirty = true;
                    }
                }
            }
            _ => {}
        }
        self.load_fields();
    }

    pub fn place_selection_on_focus(&mut self) {
        if self.focus.is_empty() {
            return;
        }
        let place = self.focus.clone();
        self.assign_selection_to_place(&place);
        self.status = format!("Moved onto {place}.");
    }

    pub fn tidy_board(&mut self) {
        if self.section != Section::Locations || !self.focus.is_empty() {
            // Refit current view; map tidy only on the overview.
            self.fit_board();
            return;
        }
        let places: Vec<String> = self
            .open_scenario()
            .map(|scene| scene.places.iter().map(|place| place.id.clone()).collect())
            .unwrap_or_default();
        if places.is_empty() {
            return;
        }
        self.pin_places();
        self.end_board_step();
        self.remember_board();
        self.end_board_step();
        let cols = (places.len() as f32).sqrt().ceil().max(1.0) as usize;
        const COL_W: f32 = 248.0;
        const GAP_X: f32 = 48.0;
        const GAP_Y: f32 = 36.0;
        const PAD: f32 = 20.0;
        const CARD_H: f32 = 92.0;
        let scenario = self.scenario.clone().unwrap_or_default();
        for (index, id) in places.into_iter().enumerate() {
            let x = PAD + (index % cols) as f32 * (COL_W + GAP_X);
            let y = PAD + (index / cols) as f32 * (CARD_H + GAP_Y);
            let key = format!("{scenario}|place:{id}");
            self.node_pos.insert(key, (x, y));
        }
        self.fit_board();
    }

    pub fn pan_selection_into_view(&mut self) {
        let id = match &self.selection {
            Selection::Place(id) => format!("place:{id}"),
            Selection::Person(id) => format!("person:{id}"),
            Selection::Item(id) => format!("item:{id}"),
            _ => return,
        };
        if let Some(at) = self.node_at(&id) {
            self.pan_into_view(at);
        }
    }

    fn pan_into_view(&mut self, (x, y): (f32, f32)) {
        let z = self.graph_zoom.max(0.05);
        let view_w = self.graph_view[2].max(1.0);
        let view_h = self.graph_view[3].max(1.0);
        let screen_x = x * z + self.graph_pan.0;
        let screen_y = y * z + self.graph_pan.1;
        let pad = 24.0;
        let card_w = PLACE_W * z;
        let card_h = PLACE_H * z;
        let mut pan = self.graph_pan;
        if screen_x < pad {
            pan.0 += pad - screen_x;
        } else if screen_x + card_w > view_w - pad {
            pan.0 -= screen_x + card_w - (view_w - pad);
        }
        if screen_y < pad {
            pan.1 += pad - screen_y;
        } else if screen_y + card_h > view_h - pad {
            pan.1 -= screen_y + card_h - (view_h - pad);
        }
        if pan != self.graph_pan {
            self.graph_pan = pan;
            self.graph_fit_for = self.board_view_key();
        }
    }

    pub fn save_board_view(&mut self) {
        let Some(id) = self.scenario.clone() else {
            return;
        };
        self.board_views.insert(
            id,
            BoardView {
                pan: self.graph_pan,
                zoom: self.graph_zoom,
                focus: self.focus.clone(),
                section: self.section.index(),
            },
        );
        self.status = "Board view saved.".into();
    }

    pub fn restore_board_view(&mut self) {
        let Some(id) = self.scenario.clone() else {
            return;
        };
        let Some(view) = self.board_views.get(&id).cloned() else {
            self.status = "No saved board view.".into();
            return;
        };
        self.graph_pan = view.pan;
        self.graph_zoom = view.zoom;
        self.set_section(view.section);
        if view.focus.is_empty() {
            self.show_map();
        } else {
            self.enter_place(&view.focus);
        }
        self.graph_fit_for = self.board_view_key();
        self.status = "Board view restored.".into();
    }

    pub fn toggle_board_filter_locked(&mut self) {
        self.board_filter_locked = !self.board_filter_locked;
        // Remapped cards change the layout; drop an in-flight wire and refit.
        self.board_cancel_connect();
        self.graph_fit_for.clear();
        if self.board_filter_locked {
            let any_lock = self.open_scenario().is_some_and(|scene| {
                scene
                    .places
                    .iter()
                    .any(|place| place.doors.iter().any(|door| door.locked))
            });
            self.status = if any_lock {
                "Showing places with locked exits.".into()
            } else {
                "Locked exits only — none on this board.".into()
            };
        } else if self.status.starts_with("Locked exits only")
            || self.status.starts_with("Showing places with locked")
        {
            self.status.clear();
        }
    }

    pub fn graph_edge_locked(&self) -> bool {
        let Some((from, to)) = &self.graph_edge else {
            return false;
        };
        self.open_scenario()
            .and_then(|scene| scene.places.iter().find(|place| place.id == *from))
            .and_then(|place| place.doors.iter().find(|door| door.to == *to))
            .is_some_and(|door| door.locked)
    }
}
