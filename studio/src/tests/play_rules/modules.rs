//! Modules, written from an empty book and picked at the table.
use super::teams_and_roles::on_screen as why;
use super::*;

#[test]
fn a_blank_book_says_which_modules_go_together() {
    let mut a = super::who_answers::asking();
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("turns");
    for _ in 0..2 {
        a.click("play-setup-modules-add");
    }
    a.click("play-setup-groups-add");
    a.words("play-setup-groups-0-label", "Scenario");
    a.words("play-setup-modules-0-label", "Storm");
    a.words("play-setup-modules-1-label", "Boats");
    a.click("play-setup-modules-0-group-group");
    a.click("play-setup-modules-0-needs-module-2");
    a.shot(1280, 1800, "/tmp/modules-page.png");
    assert_eq!(
        a.doc()["setup"],
        json!({"groups": [{"id": "group", "label": "Scenario", "least": 1, "most": 1}],
            "modules": [
                {"id": "module", "label": "Storm", "group": "group", "needs": ["module-2"]},
                {"id": "module-2", "label": "Boats"}]})
    );
    let saved = save_book(a.0.state.open_book_doc().unwrap());
    assert_eq!(saved["compiled"]["ok"], true, "{}", saved["compiled"]);

    // The table says which piece is missing until it is there.
    a.topic("try");
    assert!(
        why(&a).contains("choose at least 1 of Storm"),
        "{}",
        why(&a)
    );
    a.click("play-try-modules-module");
    assert!(why(&a).contains("Storm needs Boats as well"), "{}", why(&a));
    a.click("play-try-start");
    assert!(told(&a).contains("needs Boats"), "{}", told(&a));
    a.click("play-try-modules-module-2");
    a.click("play-try-start");
    assert!(!told(&a).contains("needs Boats"), "{}", told(&a));
    assert!(!why(&a).contains("as well"), "{}", why(&a));

    // What is taken out is taken out of every other module too.
    a.topic("turns");
    a.click("play-setup-modules-1-remove");
    a.click("play-setup-groups-0-remove");
    assert_eq!(
        a.doc()["setup"],
        json!({"modules": [{"id": "module", "label": "Storm"}]})
    );
    a.click("play-setup-modules-0-remove");
    assert!(a.doc()["setup"].is_null());
}
