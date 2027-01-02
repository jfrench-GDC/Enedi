//! M18 part 2. A blank book gets a market by pointer and by keyboard. Its last
//! lamp is bought, readied and stowed at the table.
use super::what_is_picked::{add, number, steps_of};
use super::who_answers::{by_keyboard, choose, press_on, reach_and, reopen_at_the_table};
use super::*;

/// A book with a purse, some ore and a pit, a lamp that goes in the hand, and two
/// actions: one to shop, and one that only the lamp allows.
fn trading() -> (Author, [String; 3]) {
    let mut a = Author::blank("Asking", &["Ada", "Bo"]);
    a.tab("tracks");
    a.value("resource", "Coin", 20, 9, false);
    let ore = a.value("resource", "Ore", 9, 0, false);
    let pit = a.value("resource", "Pit", 3, 2, true);
    let lamps = a.value("resource", "Lamps", 1, 1, true);
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.state.show_design(model::DesignTool::Engine);
    a.0.state.inspector.set_open(true);
    a.0.invalidate();
    settle(&mut a.0);
    for _ in 0..2 {
        press_on(&mut a.0, "procedure-create");
        press_on(&mut a.0, "engine-tab-authority");
        press_on(&mut a.0, "role-true");
        press_on(&mut a.0, "engine-proc-back");
    }
    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_engine_values();
    a.0.state.inspector.set_open(false);
    a.0.invalidate();
    settle(&mut a.0);
    a.tab("play");
    a.topic("kit");
    a.name("play-journeys-slots", "Hands");
    a.name("play-journeys-items", "Lamp");
    a.click("play-journeys-items-0-slot-hands");
    a.click("play-journeys-items-0-grants-action-2");
    a.0.set_viewport((1200.0, 760.0), 1.0);
    a.0.state.show_design(model::DesignTool::Engine);
    a.0.state.inspector.set_open(true);
    a.0.invalidate();
    settle(&mut a.0);
    // What the lamp allows changes a value.
    press_on(&mut a.0, "procedure-action-2");
    press_on(&mut a.0, "engine-tab-steps");
    choose(&mut a.0, "w3-asking-action-2/add-step", "adjust");
    press_on(&mut a.0, "engine-proc-back");
    press_on(&mut a.0, "procedure-action-1");
    press_on(&mut a.0, "engine-tab-steps");
    (a, [ore, pit, lamps])
}

#[test]
fn a_blank_book_gets_a_market_and_sells_its_last_lamp() {
    let (mut a, [ore_id, pit, lamps]) = trading();
    let (first, shop) = add(&mut a, "market");
    let rt = &mut a.0;
    by_keyboard(rt, &format!("{shop}/market-new"));
    let stall = rt.state.book.clone().unwrap();
    let stall = format!("w3-{stall}-/markets/0");
    a.words(&format!("{stall}/label"), "Harbour");
    // The first thing is a lamp at a fixed price, and there is one of them.
    let lamp = format!("{stall}/goods/0");
    let rt = &mut a.0;
    by_keyboard(rt, &format!("{lamp}/open"));
    number(&mut a, &format!("{lamp}/costs/0/amount/number"), "4");
    a.words(&format!("{lamp}/label"), "Lamp");
    choose(&mut a.0, &format!("{lamp}/stock"), &lamps);
    // The second is ore, whose price goes by what is left in the pit.
    press_on(&mut a.0, &format!("{stall}/good-new"));
    let ore = format!("{stall}/goods/1");
    press_on(&mut a.0, &format!("{ore}/open"));
    a.words(&format!("{ore}/label"), "Ore");
    choose(
        &mut a.0,
        &format!("{ore}/gives/0/thing"),
        &format!("resource/{ore_id}"),
    );
    press_on(&mut a.0, &format!("{ore}/costs"));
    a.words(&format!("{ore}/steps"), "5, 3, 1");
    choose(&mut a.0, &format!("{ore}/stock"), &pit);
    choose(&mut a.0, &format!("{ore}/by"), &pit);
    press_on(&mut a.0, &format!("{ore}/beyond"));
    number(&mut a, &format!("{ore}/beyond/number"), "8");
    reach_and(&mut a.0, &format!("{ore}/back"), rune::Key::Enter);
    by_keyboard(&mut a.0, &format!("{ore}/not_with/good-1"));
    by_keyboard(&mut a.0, &format!("{ore}/not_with/good-1"));
    by_keyboard(&mut a.0, &format!("{ore}/needs/good-1"));
    a.shot(1280, 2200, "/tmp/market-step.png");
    by_keyboard(&mut a.0, &format!("{ore}/needs/good-1"));
    let (second, price) = add(&mut a, "adjust");
    choose(&mut a.0, &format!("{price}/amount/form"), "market");

    let doc = a.doc();
    let market = &doc["markets"][0];
    assert_eq!(market["label"], "Harbour", "{doc}");
    let [lamp, ore] = [0, 1].map(|at| &market["goods"][at]);
    assert_eq!(lamp["gives"], json!([{"item": "lamp"}]), "{lamp}");
    assert_eq!(lamp["costs"][0]["amount"], json!({"lit": 4}));
    assert_eq!(lamp["stock"], lamps.as_str());
    assert_eq!(ore["gives"], json!([{"resource": ore_id}]), "{ore}");
    assert_eq!(ore["steps"], json!([5, 3, 1]));
    assert_eq!((&ore["by"], &ore["back"]), (&json!(pit), &json!(true)));
    assert_eq!(ore["beyond"], json!({"lit": 8}));
    assert!(ore["needs"].is_null() && ore["not_with"].is_null() && ore["costs"].is_null());
    let steps = steps_of(&a.0);
    assert_eq!(steps[first]["market"], market["id"]);
    let read = json!({"market": market["id"], "good": "good-1"});
    assert_eq!(steps[second]["amount"], read);

    reopen_at_the_table(&mut a);
    assert!(!a.shows("play-offer-equip-lamp"));
    a.click("play-offer-action-1");
    let mut open = a.keys("answer-");
    open.retain(|key| key.starts_with("play-offer-"));
    assert_eq!(open.len(), 2, "{open:?}");
    a.shot(1280, 1000, "/tmp/market-table.png");
    a.click(&open[0]);
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
    a.click("play-offer-equip-lamp");
    a.click("play-offer-action-2");
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
    a.click("play-offer-stow-lamp");
    // Without the lamp in hand its action is not there, or says why it cannot be done.
    if a.shows("play-offer-action-2") {
        a.click("play-offer-action-2");
        assert!(told(&a).contains("Refused"), "{}", told(&a));
    }
}
