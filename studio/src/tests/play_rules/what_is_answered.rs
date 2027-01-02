//! M12 part 5. A blank book announces a blow in one action, and another action
//! answers it and stops some of it.
use super::what_is_picked::{add, number};
use super::who_answers::{AT, asking, choose, press_on, reach_and, reopen_at_the_table, steps};
use super::*;

const ANSWER: &str = "w3-asking-action-2";

/// The first thing on offer with these words in its name.
fn open(a: &mut Author, word: &str) -> Option<String> {
    offers(a).into_iter().find(|key| key.contains(word))
}

#[test]
fn a_blank_book_answers_a_blow_and_changes_whoever_it_reaches() {
    let mut a = asking();
    let (first, respond) = add(&mut a, "respond");
    // Nothing here is an answer, so nothing here can change one.
    press_on(&mut a.0, &format!("{AT}/add-step"));
    assert!(a.0.find(&format!("{AT}/add-step/affect")).is_none());
    press_on(&mut a.0, &format!("{AT}/add-step"));
    let event = steps(&a)[first]["event"].as_str().unwrap().to_owned();
    a.words(&format!("{respond}/label"), "A blow");
    number(&mut a, &format!("{respond}/amount/number"), "3");
    press_on(&mut a.0, &format!("{respond}/target_first"));
    a.shot(1280, 1500, "/tmp/respond-step.png");
    let (second, change) = add(&mut a, "adjust");
    let name = steps(&a)[first]["as"].as_str().unwrap().to_owned();
    let rt = &mut a.0;
    choose(
        rt,
        &format!("{change}/target"),
        &format!("event/{name}/target"),
    );
    choose(rt, &format!("{change}/amount/form"), "ref");
    choose(rt, &format!("{change}/amount/reference"), &name);
    let saved = steps(&a);
    assert_eq!(saved[first]["label"], "A blow", "{saved}");
    assert_eq!(saved[first]["target_first"], true);
    assert_eq!(saved[second]["target"], json!({"event": name}));
    assert_eq!(saved[second]["amount"], json!({"ref": name}));

    // The second action is the answer.
    let rt = &mut a.0;
    press_on(rt, "engine-proc-back");
    press_on(rt, "procedure-create");
    press_on(rt, "engine-tab-authority");
    press_on(rt, "role-true");
    let space = rune::Key::Text(" ".into());
    reach_and(rt, &format!("{ANSWER}/answers/{event}"), space);
    number(&mut a, &format!("{ANSWER}/responds/priority"), "2");
    a.shot(1280, 1400, "/tmp/responds-page.png");
    let rt = &mut a.0;
    press_on(rt, "engine-tab-steps");
    rt.set_viewport((1200.0, 760.0), 1.0);
    rt.invalidate();
    settle(rt);
    let at = a.doc()["procedures"][1]["steps"]
        .as_array()
        .map_or(0, Vec::len);
    let rt = &mut a.0;
    choose(rt, &format!("{ANSWER}/add-step"), "affect");
    press_on(rt, &format!("engine-step-{at}"));
    let affect = format!("{ANSWER}/steps/{at}");
    assert!(rt.find(&format!("{affect}/to")).is_none());
    number(&mut a, &format!("{affect}/amount/number"), "2");
    a.shot(1280, 1200, "/tmp/affect-step.png");
    let answer = a.doc()["procedures"][1].clone();
    assert_eq!(answer["responds"], json!({"to": [event], "priority": 2}));
    assert_eq!(
        answer["steps"][at],
        json!({"op": "affect", "do": "prevent", "amount": {"lit": 2}})
    );

    reopen_at_the_table(&mut a);
    // The blow is aimed at somebody.
    let blow =
        open(&mut a, "play-offer-action-1-").unwrap_or_else(|| panic!("{:?}", offers(&mut a)));
    a.click(&blow);
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
    let rows = offers(&mut a);
    assert!(!rows.contains(&"play-offer-action-2".into()), "{rows:?}");
    a.shot(1280, 1000, "/tmp/respond-table.png");
    let answer = rows.iter().find(|key| key.contains("answer-"));
    a.click(answer.unwrap_or_else(|| panic!("{rows:?}")));
    assert!(!told(&a).contains("Refused"), "{}", told(&a));
}
