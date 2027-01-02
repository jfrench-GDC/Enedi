//! M16. A blank book gets injuries, a way to tend them, dying, and somebody who
//! follows the dead, all written with the controls of the Injuries page.
use super::who_answers::reach_and;
use super::*;

fn pick(a: &mut Author, part: &str) {
    let open = offers(a);
    let key = open.iter().find(|key| key.contains(part));
    a.click(
        &key.unwrap_or_else(|| panic!("{part} is not among {open:?}"))
            .clone(),
    );
    assert!(!told(a).contains("Refused"), "{}", told(a));
}

#[test]
fn a_blank_book_hurts_tends_and_replaces_its_characters() {
    let mut a = Author::blank("Stairs", &["Ada", "Bo"]);
    a.tab("tracks");
    let blood = a.value("resource", "Blood", 9, 3, false);
    let purse = a.value("resource", "Purse", 9, 5, false);
    a.tab("play");
    a.topic("lives");
    let space = || rune::Key::Text(" ".into());
    reach_and(&mut a.0, "play-journeys-body", space());
    a.click(&format!("play-journeys-body-health-{blood}"));
    a.click(&format!("play-journeys-body-keeps-{purse}"));
    a.number("play-journeys-body-turns", 1);
    a.name("play-journeys-spots", "Left arm");
    a.name("play-journeys-injuries", "Broken");
    reach_and(&mut a.0, "play-journeys-injuries-0-care", space());
    a.words("play-journeys-injuries-0-care-label", "Set the bone");
    a.name("play-journeys-heirs", "Their child");
    a.click("play-journeys-spots-0");
    a.click("play-journeys-spots-0-hurts-add");
    a.click("play-journeys-spots-0-hurts-0-injury-broken");
    a.shot(1280, 2600, "/tmp/lives-page.png");

    a.topic("world");
    a.name("play-journeys-doings", "Trip");
    a.click("play-journeys-doings-0-gives-add-injure");
    a.click("play-journeys-doings-0-gives-0-spot-left-arm");
    a.name("play-journeys-doings", "Fall down the stairs");
    a.click("play-journeys-doings-1-gives-add-die");
    assert_eq!(a.problems(), 0, "{:?}", a.keys("play-problem"));
    let play = a.doc()["journeys"].clone();
    assert_eq!(play["body"]["keeps"], json!([purse]));
    assert_eq!(play["spots"][0]["hurts"][0]["injury"], "broken");
    assert_eq!(play["doings"][1]["gives"][0]["do"], "die");

    reopen(&mut a);
    a.topic("try");
    a.click("play-try-start");
    pick(&mut a, "do-trip");
    a.click("play-try-seat-bo");
    pick(&mut a, "care-broken");
    a.click("play-try-seat-ada");
    assert!(!offers(&mut a).iter().any(|key| key.contains("care-")));
    pick(&mut a, "do-trip");
    pick(&mut a, "do-fall-down");
    a.shot(1280, 1100, "/tmp/lives-dead.png");
    pick(&mut a, "follow-heir");
    let open = offers(&mut a);
    let line = open
        .iter()
        .find(|key| key.ends_with("-write"))
        .unwrap()
        .clone();
    let draft = line.replace("play-offer-", "@engine.play.words.");
    a.0.state.set_draft(&draft, "Wren");
    a.click(&line);
    a.shot(1280, 1100, "/tmp/lives-heir.png");
    pick(&mut a, "do-trip");
}
