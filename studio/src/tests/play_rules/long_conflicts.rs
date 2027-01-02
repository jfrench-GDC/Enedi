//! M16. A blank book gets a conflict that runs over turns, and a project with
//! the time away it is done in.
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
fn a_blank_book_gets_a_conflict_and_a_project_to_come_home_to() {
    let mut a = Author::blank("Harvest", &["Ada", "Bo"]);
    a.tab("tracks");
    a.value("resource", "Flour", 9, 1, false);
    a.tab("play");
    let space = || rune::Key::Text(" ".into());
    a.topic("conflicts");
    a.name("play-journeys-conflicts", "The auction");
    let at = "play-journeys-conflicts-0";
    a.number(&format!("{at}-win-to"), 1);
    reach_and(&mut a.0, &format!("{at}-once"), space());
    a.click(&format!("{at}-won-add-change"));
    a.shot(1280, 3200, "/tmp/conflicts-page.png");

    a.topic("projects");
    a.name("play-journeys-projects", "Build an oven");
    let at = "play-journeys-projects-0";
    a.number(&format!("{at}-length"), 2);
    a.click(&format!("{at}-finished-add-change"));
    reach_and(&mut a.0, "play-journeys-time_away", space());
    a.click("play-journeys-time_away-pastimes-add");
    a.words("play-journeys-time_away-pastimes-0-label", "Bake");
    a.shot(1280, 3200, "/tmp/projects-page.png");
    let wrong = enedi_core::journeys::diagnose(&a.doc());
    assert_eq!(a.problems(), 0, "{wrong:?}");

    reopen(&mut a);
    a.topic("try");
    a.click("play-try-start");
    pick(&mut a, "begin-the-auction");
    a.shot(1280, 1100, "/tmp/conflicts-held.png");
    pick(&mut a, "move-the-auction");
    assert!(!offers(&mut a).iter().any(|key| key.contains("quit-")));
    pick(&mut a, "away-time");
    pick(&mut a, "labour-build-an-oven");
    a.shot(1280, 1100, "/tmp/projects-held.png");
    assert!(!offers(&mut a).iter().any(|key| key.contains("plan-")));
}
