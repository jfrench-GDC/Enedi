//! M16. A blank book gets a power that is made ready and held, and one that
//! players put together from parts.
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
fn a_blank_book_gets_a_power_and_one_put_together() {
    let mut a = Author::blank("Songs", &["Ada", "Bo"]);
    a.tab("tracks");
    let breath = a.value("resource", "Breath", 9, 5, false);
    a.tab("play");
    a.topic("powers");
    let space = || rune::Key::Text(" ".into());
    a.name("play-journeys-powers", "Drone");
    let at = "play-journeys-powers-0";
    reach_and(&mut a.0, &format!("{at}-prepares"), space());
    reach_and(&mut a.0, &format!("{at}-holds"), space());
    a.number(&format!("{at}-holds-turns"), 2);
    a.click(&format!("{at}-holds-each_turn-add-change"));
    a.number(&format!("{at}-rests"), 1);

    a.name("play-journeys-crafts", "Sing a verse");
    let at = "play-journeys-crafts-0";
    for part in 0..2 {
        a.click(&format!("{at}-parts-add"));
        for option in 0..2 {
            a.click(&format!("{at}-parts-{part}-options-add"));
            let name = [["Soft", "Loud"], ["Short", "Long"]][part][option];
            a.words(&format!("{at}-parts-{part}-options-{option}-label"), name);
        }
        a.words(
            &format!("{at}-parts-{part}-label"),
            ["How?", "How far?"][part],
        );
    }
    a.click(&format!("{at}-parts-0-options-0-gives-add-change"));
    a.click(&format!("{at}-parts-0-options-1-gives-add-change"));
    a.click(&format!("{at}-parts-0-options-1-never_with-option-3"));
    a.number(&format!("{at}-parts-1-options-1-price"), 1);
    a.click(&format!("{at}-pays-{breath}"));
    a.shot(1280, 3200, "/tmp/powers-page.png");
    let wrong = enedi_core::journeys::diagnose(&a.doc());
    assert_eq!(a.problems(), 0, "{wrong:?}");

    reopen(&mut a);
    a.topic("try");
    a.click("play-try-start");
    pick(&mut a, "ready-drone");
    pick(&mut a, "power-drone");
    pick(&mut a, "craft-sing");
    a.shot(1280, 1100, "/tmp/powers-held.png");
}
