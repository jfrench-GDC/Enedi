//! M16. A blank book gets a career that is served in terms, something it sells,
//! and a step that is learned by trying.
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
fn a_blank_book_gets_a_career_and_a_way_to_get_better() {
    let mut a = Author::blank("Lives", &["Ada", "Bo"]);
    a.tab("tracks");
    let nerve = a.value("resource", "Nerve", 9, 2, false);
    a.tab("play");
    a.topic("careers");
    let space = || rune::Key::Text(" ".into());
    a.name("play-journeys-careers", "Sailor");
    a.name("play-journeys-careers", "Mate");
    reach_and(&mut a.0, "play-journeys-careers-1-later", space());
    a.click("play-journeys-careers-0");
    a.click("play-journeys-careers-0-exits-mate");
    a.name("play-journeys-advances", "Know the ropes");
    a.click("play-journeys-advances-0-careers-sailor");
    a.click("play-journeys-careers-0");
    a.click("play-journeys-careers-0-requires-know-the-ropes");
    a.shot(1280, 2600, "/tmp/careers-page.png");
    a.name("play-journeys-studies", "Climb better");
    a.click(&format!("play-journeys-studies-0-ability-{nerve}"));
    a.number("play-journeys-studies-0-levels-0-marks", 1);
    a.number("play-journeys-studies-0-levels-1-marks", 0);
    a.topic("world");
    a.name("play-journeys-doings", "Climb");
    a.click("play-journeys-doings-0-gives-add-mark");
    a.number("play-journeys-doings-0-gives-0-at", 4);
    let wrong = enedi_core::journeys::diagnose(&a.doc());
    assert_eq!(a.problems(), 0, "{wrong:?}");

    reopen(&mut a);
    a.topic("try");
    a.click("play-try-start");
    assert!(!offers(&mut a).iter().any(|key| key.contains("join-mate")));
    pick(&mut a, "join-sailor");
    pick(&mut a, "serve-sailor");
    pick(&mut a, "advance-know");
    pick(&mut a, "leave-sailor");
    pick(&mut a, "join-mate");
    pick(&mut a, "do-climb");
    a.shot(1280, 1100, "/tmp/careers-held.png");
    pick(&mut a, "study-climb");
}
