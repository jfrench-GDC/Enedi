//! M18 part 1. A blank book feeds its characters from one store, by pointer and
//! by keyboard, and does something to whoever goes without.
use super::what_is_picked::{add, number, steps_of};
use super::who_answers::{asking, asking_with, by_keyboard, choose, press_on, reopen_and_play};
use super::*;

#[test]
fn a_blank_book_feeds_everyone_and_marks_who_went_without() {
    let mut a = asking();
    let (first, feed) = add(&mut a, "provide");
    let rt = &mut a.0;
    // Only what has a meaning yet is asked about.
    assert!(rt.find(&format!("{feed}/full")).is_none());
    assert!(rt.find(&format!("{feed}/order")).is_none());
    by_keyboard(rt, &format!("{feed}/times"));
    press_on(rt, &format!("{feed}/how"));
    by_keyboard(rt, &format!("{feed}/how/turns"));
    press_on(rt, &format!("{feed}/by"));
    choose(rt, &format!("{feed}/order"), "lowest");
    number(&mut a, &format!("{feed}/takes/0/amount/number"), "3");
    a.shot(1280, 1700, "/tmp/provide-step.png");
    let (second, change) = add(&mut a, "adjust");
    let rt = &mut a.0;
    let name = steps_of(rt)[first]["as"].as_str().unwrap().to_owned();
    choose(
        rt,
        &format!("{change}/target"),
        &format!("picked/{name}.short/"),
    );
    choose(rt, &format!("{change}/amount/form"), "item");
    choose(rt, &format!("{change}/amount/item"), "amount");
    let saved = steps_of(rt);
    let step = &saved[first];
    assert_eq!(step["takes"][0]["amount"], json!({"lit": 3}), "{saved}");
    assert_eq!(
        (&step["how"], &step["order"]),
        (&json!("turns"), &json!("lowest"))
    );
    assert!(step["times"]["item"].is_string(), "{saved}");
    let short = json!({"picked": format!("{name}.short")});
    assert_eq!(saved[second]["target"], short);
    assert_eq!(saved[second]["amount"], json!({"item": "amount"}));
    reopen_and_play(&mut a, |a| {
        assert!(!told(a).contains("Refused"), "{}", told(a));
        a.shot(1280, 1000, "/tmp/provide-table.png");
    });
}

/// A number that only its own player may change cannot be handed round, and the
/// step says where to open it.
#[test]
fn a_step_says_why_a_number_cannot_be_handed_out_yet() {
    for open in [true, false] {
        let mut a = asking_with(open);
        let (_, make) = add(&mut a, "provide");
        assert_eq!(a.shows(&format!("{make}/takes/shut")), !open);
        // One character can always change what is its own.
        press_on(&mut a.0, &format!("{make}/from-self"));
        press_on(&mut a.0, &format!("{make}/from-everyone"));
        assert!(!a.shows(&format!("{make}/takes/shut")));
    }
}
