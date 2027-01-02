//! M14 part A. A blank book gets a sealed question from the steps page, by pointer
//! and by keyboard. Each seat answers out of the others' sight, and the steps after
//! it act on the answers in order.
use super::who_answers::{AT, asking, by_key, choose, press_on, reopen_and_play, steps};
use super::*;

/// The offers in front of one seat that belong to the sealed question.
fn mine(a: &mut Author, seat: &str) -> Vec<String> {
    a.click(&format!("play-try-seat-{seat}"));
    let found = offers(a);
    found
        .into_iter()
        .filter(|key| key.contains("answer-"))
        .collect()
}

fn press_ending(a: &mut Author, seat: &str, end: &str) {
    let open = mine(a, seat);
    let key = open.iter().find(|key| key.ends_with(end));
    a.click(key.unwrap_or_else(|| panic!("{seat} has no {end}: {open:?}")));
    assert!(!told(a).contains("Refused"), "{}", told(a));
}

fn give_number(a: &mut Author, seat: &str, number: &str) {
    let open = mine(a, seat);
    let key = open.iter().find(|key| key.ends_with("-write")).unwrap();
    let action = key.strip_prefix("play-offer-").unwrap();
    a.words(&format!("@engine.play.words.{action}"), number);
    a.click(key);
}

fn number(rt: &mut Runtime<Studio>, key: &str, value: &str) {
    press_on(rt, key);
    press(rt, rune::Key::End);
    for _ in 0..6 {
        press(rt, rune::Key::Backspace);
    }
    type_into(rt, value);
    press(rt, rune::Key::Enter);
    settle(rt);
}

#[test]
fn a_blank_book_takes_sealed_bids_and_pays_the_highest() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let ask = format!("{AT}/steps/{at}");
    let each = format!("{AT}/steps/{}", at + 1);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "choice");
    press_on(rt, &format!("engine-step-{at}"));
    choose(rt, &format!("{ask}/participant"), "everyone");
    by_key(rt, &format!("{ask}/sealed"), rune::Key::Text(" ".into()));
    choose(rt, &format!("{ask}/sealed/gives"), "number");
    number(rt, &format!("{ask}/sealed/amount/to/number"), "6");
    by_key(
        rt,
        &format!("{ask}/sealed/change"),
        rune::Key::Text(" ".into()),
    );
    a.shot(1280, 1400, "/tmp/sealed-question.png");
    let rt = &mut a.0;
    rt.set_viewport((1200.0, 760.0), 1.0);
    settle(rt);
    choose(rt, &format!("{AT}/add-step"), "each_answer");
    press_on(rt, &format!("engine-step-{}", at + 1));
    choose(rt, &format!("{each}/order"), "answer/high");
    choose(rt, &format!("{each}/steps/add-step"), "adjust");
    press_on(rt, &format!("{each}/steps/0/expand"));
    a.shot(1280, 1400, "/tmp/sealed-each.png");
    let saved = steps(&a);
    let question = &saved[at];
    assert_eq!(question["ask"], json!({"who": "everyone"}), "{saved}");
    assert_eq!(question["sealed"]["change"], true, "{saved}");
    assert_eq!(question["sealed"]["amount"]["to"]["lit"], 6, "{saved}");
    assert!(question["options"].is_null(), "{saved}");
    assert_eq!(saved[at + 1]["asked"], question["as"], "{saved}");
    assert_eq!(saved[at + 1]["order"], "answer", "{saved}");

    a.0.set_viewport(VIEW, 1.0);
    a.0.state.show_try_it();
    a.0.invalidate();
    settle(&mut a.0);
    a.click("native-run");
    let done = a.0.state.drafts["@try.asking.action-1.native"].text.clone();
    assert!(done.contains("Ran"), "{done}");

    reopen_and_play(&mut a, |a| {
        give_number(a, "cy", "9");
        assert!(told(a).contains("Refused"), "{}", told(a));
        give_number(a, "cy", "5");
        press_ending(a, "cy", "-lock");
        // The table moves on to a seat that still has to answer.
        give_number(a, "ada", "2");
        give_number(a, "ada", "3");
        a.shot(1280, 1000, "/tmp/sealed-table.png");
        press_ending(a, "ada", "-lock");
        give_number(a, "bo", "4");
        press_ending(a, "bo", "-lock");
        let heard = told(a);
        for said in ["Ada: 3", "Bo: 4", "Cy: 5"] {
            assert!(heard.contains(said), "{heard}");
        }
        assert!(mine(a, "ada").is_empty());
    });
}

#[test]
fn a_blank_book_plans_moves_and_opens_them_one_by_one() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let ask = format!("{AT}/steps/{at}");
    let open = format!("{AT}/steps/{}", at + 1);
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "choice");
    press_on(rt, &format!("engine-step-{at}"));
    choose(rt, &format!("{ask}/participant"), "others");
    press_on(rt, &format!("{ask}/sealed"));
    choose(rt, &format!("{ask}/sealed/gives"), "list");
    press_on(rt, &format!("{ask}/sealed/change"));
    choose(rt, &format!("{ask}/sealed/tells"), "nothing");
    choose(rt, &format!("{ask}/sealed/keep"), "keep");
    choose(rt, &format!("{AT}/add-step"), "unseal");
    press_on(rt, &format!("engine-step-{}", at + 1));
    press_on(rt, &format!("{open}/next"));
    a.shot(1280, 1400, "/tmp/sealed-open.png");
    let saved = steps(&a);
    assert_eq!(
        saved[at]["sealed"],
        json!({"picks": 2, "change": true, "tells": "nothing", "keep": true})
    );
    assert_eq!(saved[at + 1]["asked"], saved[at]["as"], "{saved}");
    assert_eq!(saved[at + 1]["next"], true, "{saved}");
    reopen_and_play(&mut a, |a| {
        for seat in ["cy", "bo"] {
            press_ending(a, seat, "-1");
            press_ending(a, seat, "-back");
            press_ending(a, seat, "-0");
            press_ending(a, seat, "-1");
            press_ending(a, seat, "-lock");
        }
        let heard = told(a);
        assert!(heard.contains("Bo: Accept."), "{heard}");
        assert!(heard.contains("Cy: Accept."), "{heard}");
        // The second move of each stays sealed.
        assert!(!heard.contains("Accept, Refuse."), "{heard}");
        assert!(!heard.contains(": Refuse"), "{heard}");
    });
}

#[test]
fn a_kept_question_stays_offered_when_another_result_shares_its_name() {
    let mut a = asking();
    let at = steps(&a).as_array().map_or(0, Vec::len);
    let ask = format!("{AT}/steps/{at}");
    let rt = &mut a.0;
    choose(rt, &format!("{AT}/add-step"), "choice");
    press_on(rt, &format!("engine-step-{at}"));
    choose(rt, &format!("{ask}/participant"), "others");
    press_on(rt, &format!("{ask}/sealed"));
    choose(rt, &format!("{ask}/sealed/keep"), "keep");
    let question = steps(&a)[at]["as"].as_str().unwrap().to_owned();

    let rt = &mut a.0;
    press_on(rt, "engine-proc-back");
    press_on(rt, "procedure-create");
    press_on(rt, "engine-tab-steps");
    let later = "w3-asking-action-2";
    choose(rt, &format!("{later}/add-step"), "set");
    let saved = a.doc()["procedures"][1]["steps"].clone();
    let stored = saved
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["op"] == "set")
        .unwrap();
    assert_eq!(stored["name"], question, "{saved}");
    let rt = &mut a.0;
    choose(rt, &format!("{later}/add-step"), "each_answer");
    let saved = a.doc()["procedures"][1]["steps"].clone();
    let each = saved
        .as_array()
        .unwrap()
        .iter()
        .position(|step| step["op"] == "each_answer")
        .unwrap();
    assert_eq!(saved[each]["asked"], question, "{saved}");
    let rt = &mut a.0;
    press_on(rt, &format!("engine-step-{each}"));
    press_on(rt, &format!("{later}/steps/{each}/asked"));
    assert!(
        a.shows(&format!("{later}/steps/{each}/asked/{question}")),
        "the kept question should still be offered"
    );
}
