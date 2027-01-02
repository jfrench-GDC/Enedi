//! How many presses the common tasks take. A change that makes one longer fails here.
use super::*;
use model::{Section, Selection, Surface};

/// A session that counts what its author presses.
struct Author {
    rt: Runtime<Studio>,
    presses: usize,
}

impl Author {
    fn at_board(id: &str) -> Self {
        let mut rt = studio();
        rt.on_key = Some(on_key);
        rt.state.open_scenario_board(id);
        rt.invalidate();
        settle(&mut rt);
        Self { rt, presses: 0 }
    }

    fn press(&mut self, key: &str) {
        click(&mut self.rt, key);
        settle(&mut self.rt);
        self.presses += 1;
    }

    fn command_z(&mut self, shift: bool) {
        self.rt.key(KeyEvent {
            key: rune::Key::Command('z'),
            mods: rune::Mods {
                cmd: true,
                shift,
                ..Default::default()
            },
        });
        settle(&mut self.rt);
    }

    fn places(&self) -> Vec<String> {
        let scene = self.rt.state.open_scenario().expect("a scenario is open");
        scene
            .places
            .iter()
            .map(|place| place.name.clone())
            .collect()
    }
}

#[test]
fn playing_the_open_scenario_takes_one_press() {
    let mut author = Author::at_board("ember-hollow");
    author.rt.state.table.scenario = None;
    author.press("board-play");
    // Tests start no table. Play picks this scenario and asks nothing more.
    assert!(!author.rt.state.ask_replay);
    assert_eq!(
        author.rt.state.table.scenario.as_deref(),
        Some("ember-hollow")
    );
    assert_eq!(author.presses, 1);
}

#[test]
fn a_saved_game_is_kept_or_replaced_only_when_the_author_says_which() {
    let mut author = Author::at_board("ember-hollow");
    author.rt.state.ask_replay = true;
    author.rt.invalidate();
    settle(&mut author.rt);
    assert!(author.rt.find("replay-continue").is_some());
    assert!(author.rt.find("replay-fresh").is_some());
    press(&mut author.rt, rune::Key::Escape);
    assert!(!author.rt.state.ask_replay);
    assert_eq!(author.rt.state.surface, Surface::Board);
}

#[test]
fn a_linked_place_takes_two_presses_and_leaves_the_others_where_they_are() {
    let mut author = Author::at_board("ember-hollow");
    author.press("place-the-bridge");
    // Where the map draws them, whether or not the author ever moved one.
    let old = author.rt.state.place_spots();
    assert!(!old.is_empty());

    author.presses = 0;
    author.press("board-stamp-place");
    type_into(&mut author.rt, "Mill");
    author.press("board-draft-commit");
    assert_eq!(author.presses, 2);

    let scene = author.rt.state.open_scenario().unwrap();
    let mill = scene.places.last().unwrap().clone();
    assert_eq!(mill.name, "Mill");
    assert_eq!(mill.exits, ["the-bridge"]);
    let bridge = scene
        .places
        .iter()
        .find(|place| place.id == "the-bridge")
        .unwrap();
    assert!(bridge.exits.contains(&mill.id));
    assert_eq!(author.rt.state.selection, Selection::Place(mill.id.clone()));
    assert_eq!(author.rt.state.place_spots()[..old.len()], old[..]);
    let (x, y) = author
        .rt
        .state
        .node_at(&format!("place:{}", mill.id))
        .unwrap();
    for (node, at) in &old {
        assert!(
            (at.0 - x).abs() >= 248.0 || (at.1 - y).abs() >= 92.0,
            "the new place covers {node}"
        );
    }
}

#[test]
fn a_change_on_the_board_is_undone_and_done_again() {
    let mut author = Author::at_board("ember-hollow");
    let before = author.places();
    assert!(!author.rt.state.can_undo_board());
    author.press("board-stamp-place");
    type_into(&mut author.rt, "Mill");
    author.press("board-draft-commit");
    let after = author.places();
    assert_eq!(after.len(), before.len() + 1);

    author.press("board-undo");
    assert_eq!(author.places(), before);
    author.press("board-redo");
    assert_eq!(author.places(), after);
    author.command_z(false);
    assert_eq!(author.places(), before);
    author.command_z(true);
    assert_eq!(author.places(), after);
}

#[test]
fn undo_covers_the_about_page_and_moved_cards() {
    let mut author = Author::at_board("ember-hollow");
    let id = "ember-hollow".to_string();
    let title = author.rt.state.open_scenario().unwrap().title.clone();
    author.rt.state.selection = Selection::Scenario(id.clone());
    author.rt.state.load_fields();
    author
        .rt
        .state
        .drafts
        .insert("name".into(), rune::TextEdit::new("Cold Hollow"));
    author.rt.state.commit_selection();
    assert_eq!(
        author.rt.state.open_scenario().unwrap().title,
        "Cold Hollow"
    );

    // A card moved right after is a step of its own.
    author.press("section-0");
    let spot = |author: &Author| author.rt.state.place_spots()[0].clone();
    let (place, from) = spot(&author);
    let card = format!("graph-place-{place}");
    let (x, y) = author.rt.find(&card).unwrap();
    author.rt.pointer_down(x, y);
    for dx in [20.0, 60.0, 90.0] {
        author.rt.pointer_move(x + dx, y);
        author.rt.frame(1.0 / 60.0);
    }
    author.rt.pointer_up(x + 90.0, y);
    settle(&mut author.rt);
    let moved = spot(&author).1;
    assert_ne!(moved, from);

    author.rt.state.undo_board();
    assert_eq!(spot(&author).1, from);
    assert_eq!(
        author.rt.state.open_scenario().unwrap().title,
        "Cold Hollow"
    );
    author.rt.state.undo_board();
    assert_eq!(author.rt.state.open_scenario().unwrap().title, title);
    author.rt.state.redo_board();
    author.rt.state.redo_board();
    assert_eq!(spot(&author).1, moved);
}

#[test]
fn a_cancelled_drag_keeps_what_redo_held() {
    let mut author = Author::at_board("ember-hollow");
    author.press("board-stamp-place");
    type_into(&mut author.rt, "Mill");
    author.press("board-draft-commit");
    author.press("board-undo");
    assert!(author.rt.state.can_redo_board());
    let (place, _) = author.rt.state.place_spots()[0].clone();
    let (x, y) = author.rt.find(&format!("graph-place-{place}")).unwrap();
    author.rt.pointer_down(x, y);
    author.rt.pointer_move(x + 60.0, y);
    author.rt.frame(1.0 / 60.0);
    press(&mut author.rt, rune::Key::Escape);
    author.rt.pointer_up(x + 60.0, y);
    settle(&mut author.rt);
    assert!(
        author.rt.state.can_redo_board(),
        "the cancelled move cost Redo"
    );
}

#[test]
fn undo_leaves_the_last_change_alone_while_a_place_is_named() {
    let mut author = Author::at_board("ember-hollow");
    author.press("board-stamp-place");
    type_into(&mut author.rt, "Mill");
    author.press("board-draft-commit");
    let places = author.places();
    author.press("board-stamp-place");
    type_into(&mut author.rt, "Ford");
    author.command_z(false);
    assert!(
        author.rt.state.board_draft.is_some(),
        "the field undoes itself"
    );
    assert_eq!(author.places(), places);
    // The button takes back the unnamed place first.
    author.press("board-undo");
    assert!(author.rt.state.board_draft.is_none());
    assert_eq!(author.places(), places);
}

#[test]
fn the_logo_is_level_with_the_page_title_where_no_window_buttons_are() {
    let mut rt = studio();
    settle(&mut rt);
    let top = |rt: &mut Runtime<Studio>| {
        rt.invalidate();
        settle(rt);
        rt.find("enedi-sidebar-brand").unwrap().1
    };
    assert!(top(&mut rt) < 48.0);
    rt.set_titlebar_inset(CHROME.titlebar_inset());
    assert!(top(&mut rt) > 48.0, "a Mac window keeps its buttons clear");
}

#[test]
fn a_new_scenario_asks_for_its_name_and_ruleset_first() {
    let mut rt = studio();
    rt.state.show_custom();
    rt.invalidate();
    settle(&mut rt);
    let count = rt.state.scenarios.len();
    click(&mut rt, "new-scenario");
    settle(&mut rt);
    assert!(rt.find("new-scenario-dialog").is_some());
    assert_eq!(rt.state.scenarios.len(), count, "nothing is written yet");
    type_into(&mut rt, "Lost Mine");
    assert_eq!(rt.state.draft_name.text, "Lost Mine");
    // The dialog offers every ruleset that runs. Pick one it did not choose itself.
    let other = rt
        .state
        .scenario_books()
        .into_iter()
        .map(|(id, _, _)| id)
        .find(|id| Some(id) != rt.state.new_scenario.as_ref())
        .expect("two rulesets run");
    click(&mut rt, &format!("runs-on-{other}"));
    assert_eq!(rt.state.new_scenario, Some(other));
    click(&mut rt, "new-scenario-cancel");
    settle(&mut rt);
    assert!(rt.find("new-scenario-dialog").is_none());
    assert_eq!(rt.state.scenarios.len(), count);
}

#[test]
fn the_scenario_menu_opens_every_page_beside_the_same_bar() {
    let mut author = Author::at_board("ember-hollow");
    for index in 0..8 {
        author.press(&format!("section-{index}"));
        assert_eq!(author.rt.state.section, Section::from_index(index));
        assert!(author.rt.find("nav-custom").is_some(), "the bar stays");
        assert!(author.rt.find("project-nav").is_some(), "the menu stays");
    }
    author.press("edit-scenario");
    assert!(author.rt.find("scenario-about").is_some());
    author.press("toolbar-back");
    assert_eq!(author.rt.state.surface, Surface::Custom);
    assert!(author.rt.find("project-nav").is_none());
}

#[test]
fn the_about_page_lists_what_to_build_and_opens_each_page() {
    let mut author = Author::at_board("ember-hollow");
    author.press("edit-scenario");
    let scene = author.rt.state.open_scenario().expect("scenario").clone();
    let steps = crate::inspect::steps(&scene);
    assert_eq!(steps.len(), 6);
    assert_eq!(steps[1].page, Some(Section::Locations));
    let mut blank = scene.clone();
    blank.aims.clear();
    blank.starting.clear();
    let todo = crate::inspect::steps(&blank);
    assert!(!todo[1].done && !todo[4].done);
    assert!(todo[4].so_far.contains("no way to end"));

    assert!(author.rt.find("scenario-guide").is_some());
    author.press("scenario-step-open-2");
    assert_eq!(author.rt.state.section, Section::People);
    assert!(author.rt.find("scenario-about").is_none());
}

#[test]
fn every_page_but_places_is_a_plain_list() {
    let mut author = Author::at_board("ember-hollow");
    author.press("section-2");
    assert!(author.rt.find("board-list").is_some());
    let scene = author.rt.state.open_scenario().expect("scenario").clone();
    let second = scene
        .items
        .iter()
        .filter(|item| !item.is_gear())
        .nth(1)
        .expect("two items")
        .id
        .clone();
    author.press(&format!("graph-item-{second}"));
    assert_eq!(author.rt.state.selection, Selection::Item(second));
    author.press("section-0");
    assert!(
        author.rt.find("board-list").is_none(),
        "places keep the map"
    );
}

#[test]
fn arrow_keys_walk_a_board_list_and_rows_name_their_kind() {
    let mut author = Author::at_board("ember-hollow");
    author.press("section-2");
    let scene = author.rt.state.open_scenario().expect("scenario").clone();
    let items: Vec<_> = scene.items.iter().filter(|item| !item.is_gear()).collect();
    assert!(items.len() >= 2, "two items to walk between");
    author.press(&format!("graph-item-{}", items[0].id));
    for key in [rune::Key::Down, rune::Key::Enter] {
        author.rt.key(KeyEvent {
            key,
            mods: Default::default(),
        });
        settle(&mut author.rt);
    }
    assert_eq!(
        author.rt.state.selection,
        Selection::Item(items[1].id.clone()),
        "Down moves to the next row and Enter opens it"
    );

    let mut item = items[0].clone();
    for (kind, word) in [("clue", "Clue"), ("document", "Document")] {
        item.kind = kind.into();
        assert_eq!(crate::board::kind_word(&item).as_deref(), Some(word));
    }
    item.kind = "no-such-kind".into();
    assert_eq!(crate::board::kind_word(&item), None);
}

#[test]
fn a_place_shows_who_is_there_and_opens_them() {
    let mut author = Author::at_board("ember-hollow");
    let scene = author.rt.state.open_scenario().expect("scenario").clone();
    let person = scene
        .people
        .iter()
        .find(|person| !person.place.is_empty())
        .expect("a placed person")
        .clone();
    assert!(crate::board::here_line(&scene, &person.place).contains("person"));
    assert_eq!(crate::board::here_line(&scene, "no-such-place"), "");
    author.rt.state.select_place(&person.place);
    author.rt.invalidate();
    settle(&mut author.rt);
    author.press(&format!("place-here-person-{}", person.id));
    assert_eq!(author.rt.state.section, Section::People);
    assert_eq!(author.rt.state.selection, Selection::Person(person.id));
}

#[test]
fn advanced_model_settings_stay_closed_until_asked() {
    let mut author = Author::at_board("ember-hollow");
    // The fields belong to a local model, whatever this machine has saved.
    author.rt.state.account.home = crate::account::ModelHome::Local;
    author.rt.state.show_account();
    author.rt.invalidate();
    settle(&mut author.rt);
    assert!(!author.rt.state.account_advanced);
    author.press("account-advanced");
    assert!(author.rt.state.account_advanced);
    author.press("account-advanced");
    assert!(!author.rt.state.account_advanced);
}
