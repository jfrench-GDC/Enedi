//! M16. A blank book gets a favour between players, a way to call it in that
//! the other answers, a faction to stand well with, and a debt that comes due.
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
fn a_blank_book_keeps_what_is_owed_and_calls_it_in() {
    let mut a = Author::blank("Debts", &["Ada", "Bo"]);
    a.tab("tracks");
    let purse = a.value("resource", "Purse", 9, 5, false);
    a.tab("play");
    a.topic("bonds");
    a.name("play-journeys-factions", "The bank");
    a.name("play-journeys-bonds", "A favour");
    a.words("play-journeys-bonds-0-made-label", "Do a favour");
    a.name("play-journeys-claims", "Call it in");
    a.click("play-journeys-claims-0-bond-a-favour");
    for (at, label) in ["Gladly", "No"].into_iter().enumerate() {
        a.click("play-journeys-claims-0-answers-add");
        a.words(&format!("play-journeys-claims-0-answers-{at}-label"), label);
    }
    a.click("play-journeys-claims-0-answers-0-gives-add-change");
    a.click(&format!(
        "play-journeys-claims-0-answers-0-gives-0-resource-{purse}"
    ));
    reach_and(
        &mut a.0,
        "play-journeys-claims-0-falls",
        rune::Key::Text(" ".into()),
    );
    a.shot(1280, 2600, "/tmp/bonds-page.png");
    a.name("play-journeys-bonds", "Debt");
    a.click("play-journeys-bonds-1-with-factions");
    a.name("play-journeys-dues", "The knock");
    a.click("play-journeys-dues-0-bond-debt");
    a.topic("world");
    a.name("play-journeys-doings", "Borrow");
    a.click("play-journeys-doings-0-gives-add-bond");
    a.click("play-journeys-doings-0-gives-0-bond-debt");
    a.click("play-journeys-doings-0-gives-0-about-the-bank");
    let wrong = enedi_core::journeys::diagnose(&a.doc());
    assert_eq!(a.problems(), 0, "{wrong:?}");
    let play = a.doc()["journeys"].clone();
    assert_eq!(play["claims"][0]["falls"], true);
    assert_eq!(play["doings"][0]["gives"][0]["about"], "the-bank");

    reopen(&mut a);
    a.topic("try");
    a.click("play-try-start");
    pick(&mut a, "bind-a-favour");
    pick(&mut a, "do-borrow");
    a.shot(1280, 1100, "/tmp/bonds-held.png");
    pick(&mut a, "claim-call-it-in");
    a.click("play-try-seat-bo");
    a.shot(1280, 1100, "/tmp/bonds-asked.png");
    pick(&mut a, "answer-try-0");
    a.click("play-try-seat-ada");
    assert!(!offers(&mut a).iter().any(|key| key.contains("claim-")));
    pick(&mut a, "due-the-knock");
}
