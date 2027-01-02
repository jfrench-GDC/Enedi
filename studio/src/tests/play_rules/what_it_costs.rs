//! M12 part 4. A blank book gets a price with two ways to pay it, and a pot that
//! players pay into, lock and settle.
use super::what_is_picked::{add, number, steps_of};
use super::who_answers::{asking, by_keyboard, choose, press_on, reopen_and_play};
use super::*;

#[test]
fn a_blank_book_offers_two_ways_to_pay() {
    let mut a = asking();
    let (first, pay) = add(&mut a, "pay");
    by_keyboard(&mut a.0, &format!("{pay}/ways"));
    number(&mut a, &format!("{pay}/ways/1/costs/0/amount/number"), "2");
    press_on(&mut a.0, &format!("{pay}/may"));
    // When a way is offered is a rule, so it can compare.
    press_on(&mut a.0, &format!("{pay}/ways/1/when"));
    choose(&mut a.0, &format!("{pay}/ways/1/when/form"), "gte");
    a.shot(1280, 1500, "/tmp/pay-step.png");
    let (second, branch) = add(&mut a, "branch");
    let rt = &mut a.0;
    let name = steps_of(rt)[first]["as"].as_str().unwrap().to_owned();
    choose(rt, &format!("{branch}/when/form"), "graded");
    choose(
        rt,
        &format!("{branch}/when/graded"),
        &format!("{name}/unpaid"),
    );
    let saved = steps_of(rt);
    let ways = &saved[first]["ways"];
    assert_eq!(ways[1]["costs"][0]["amount"], json!({"lit": 2}), "{saved}");
    assert_eq!(saved[first]["may"], true);
    assert_eq!(ways[1]["when"]["calc"], "gte");
    assert_eq!(
        saved[second]["when"],
        json!({"graded": name, "is": "unpaid"})
    );
    reopen_and_play(&mut a, |a| {
        assert!(!told(a).contains("Refused"), "{}", told(a));
        a.shot(1280, 1000, "/tmp/pay-table.png");
    });
}

#[test]
fn a_blank_book_makes_a_pot_and_settles_it() {
    let mut a = asking();
    let (first, put) = add(&mut a, "pot");
    by_keyboard(&mut a.0, &format!("{put}/pot-new"));
    a.words(&format!("{put}/pot-name"), "Ship fund");
    let (second, end) = add(&mut a, "pot");
    let rt = &mut a.0;
    choose(rt, &format!("{end}/do"), "settle");
    press_on(rt, &format!("{end}/costs"));
    press_on(rt, &format!("{end}/costs/add"));
    choose(rt, &format!("{end}/extra"), "return");
    choose(rt, &format!("{end}/target"), "self");
    a.shot(1280, 1500, "/tmp/pot-step.png");
    let saved = steps_of(&a.0);
    assert_eq!(a.doc()["pots"][0]["label"], "Ship fund");
    let pot = a.doc()["pots"][0]["id"].clone();
    assert_eq!((&saved[first]["pot"], &saved[second]["pot"]), (&pot, &pot));
    assert_eq!(saved[second]["extra"], "return");
    assert_eq!(saved[second]["costs"][0]["amount"], json!({"lit": 1}));
    reopen_and_play(&mut a, |a| {
        assert!(!told(a).contains("Refused"), "{}", told(a));
    });
}
