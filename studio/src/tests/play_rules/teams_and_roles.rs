//! M11 part B. A blank book gets its teams, its roles and who stands in for
//! whom from the Teams and roles page, and the table plays by them.
use super::*;

pub(super) fn on_screen(a: &Author) -> String {
    a.0.a11y_json()
}

fn page() -> Author {
    let mut a = super::who_answers::asking();
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("teams");
    a
}

#[test]
fn a_blank_book_gets_teams_and_a_secret_role() {
    let mut a = page();
    super::whose_turn::by_keyboard(&mut a, "play-table-teams-add");
    a.click("play-table-teams-add");
    a.words("play-table-teams-0-label", "Tide");
    a.words("play-table-teams-1-label", "Ember");
    super::whose_turn::by_keyboard(&mut a, "play-table-team-by-order");
    a.click("play-table-roles-add");
    a.click("play-table-roles-add");
    a.words("play-table-roles-0-label", "Seer");
    a.words("play-table-roles-1-label", "Baker");
    a.click("play-table-roles-0-secret");
    a.click("play-table-role-by-order");
    a.click("play-table-stand-in-team");
    a.shot(1280, 1300, "/tmp/teams-page.png");
    assert_eq!(
        a.doc()["table"],
        json!({
            "teams": [{"id": "team", "label": "Tide"}, {"id": "team-2", "label": "Ember"}],
            "team_by": "order",
            "roles": [{"id": "role", "label": "Seer", "secret": true}, {"id": "role-2", "label": "Baker"}],
            "role_by": "order",
            "stand_in": "team",
        })
    );
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    // Ada sees her own secret, and the others see only what is known.
    a.topic("try");
    a.click("play-try-start");
    a.click("play-try-seat-ada");
    assert!(
        on_screen(&a).contains("Ada · Tide · Seer"),
        "{}",
        on_screen(&a)
    );
    assert!(
        on_screen(&a).contains("Bo · Ember · Baker"),
        "{}",
        on_screen(&a)
    );
    a.click("play-try-seat-bo");
    assert!(!on_screen(&a).contains("Seer"), "{}", on_screen(&a));
    a.shot(1280, 1000, "/tmp/teams-table.png");

    // Taking the last ones out leaves nothing behind.
    a.topic("teams");
    for key in ["teams", "teams", "roles", "roles"] {
        a.click(&format!("play-table-{key}-0-remove"));
    }
    a.click("play-table-stand-in-");
    assert!(a.doc().get("table").is_none(), "{}", a.doc()["table"]);
}

#[test]
fn a_step_puts_a_player_out_or_in_a_team() {
    let mut a = page();
    a.click("play-table-teams-add");
    a.words("play-table-teams-0-label", "Tide");
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.state.show_design(model::DesignTool::Engine);
    a.0.state.draft_mut("@engine.pane").text = "procedures".into();
    a.0.state.inspector.set_open(true);
    a.0.invalidate();
    settle(&mut a.0);
    super::super::click(&mut a.0, "procedure-action-1");
    settle(&mut a.0);
    super::super::click(&mut a.0, "engine-tab-steps");
    settle(&mut a.0);
    let at = "w3-asking-action-1";
    let first = a.doc()["procedures"][0]["steps"]
        .as_array()
        .map_or(0, Vec::len);
    let choose = |a: &mut Author, key: String, id: &str| {
        for key in [key.clone(), format!("{key}/{id}")] {
            super::super::click(&mut a.0, &key);
            settle(&mut a.0);
        }
    };
    choose(&mut a, format!("{at}/add-step"), "seat");
    super::super::click(&mut a.0, &format!("engine-step-{first}"));
    settle(&mut a.0);
    let step = format!("{at}/steps/{first}");
    let now = |a: &Author| a.doc()["procedures"][0]["steps"][first].clone();
    assert_eq!(now(&a), json!({"op": "seat", "do": "out"}));
    super::whose_turn::by_keyboard(&mut a, &format!("{step}/do"));
    super::whose_turn::by_keyboard(&mut a, &format!("{step}/do/team"));
    choose(&mut a, format!("{step}/target"), "other");
    a.shot(1280, 1000, "/tmp/teams-step.png");
    assert_eq!(
        now(&a),
        json!({"op": "seat", "do": "team", "team": "team", "target": "other"})
    );
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);
    choose(&mut a, format!("{step}/do"), "give");
    assert_eq!(now(&a), json!({"op": "seat", "do": "give"}));
}
