//! M16. A blank book lets players add to the story, and something they agree on
//! opens an action, all written with the controls of the Scenes page.
use super::who_answers::reach_and;
use super::*;

const AT: &str = "play-journeys-scenes-0";

fn pick(a: &mut Author, part: &str) {
    let open = offers(a);
    let key = open.iter().find(|key| key.contains(part));
    a.click(
        &key.unwrap_or_else(|| panic!("{part} is not among {open:?}"))
            .clone(),
    );
    assert!(!told(a).contains("Refused"), "{}", told(a));
}

fn say(a: &mut Author, words: &str) {
    let open = offers(a);
    let line = open
        .iter()
        .find(|key| key.ends_with("-write"))
        .unwrap()
        .clone();
    let draft = line.replace("play-offer-", "@engine.play.words.");
    a.0.state.set_draft(&draft, words);
    a.click(&line);
}

#[test]
fn players_tell_of_a_city_and_what_they_agree_on_opens_an_action() {
    let mut a = Author::blank("City", &["Ada", "Bo"]);
    a.tab("tracks");
    let coin = a.value("resource", "Coin", 9, 3, false);
    a.tab("play");
    a.topic("scenes");
    a.name("play-journeys-scenes", "Tell of the city");
    a.click(&format!("{AT}-adds-add"));
    a.words(&format!("{AT}-adds-1-label"), "A culprit");
    // The second can be told only once the first is.
    a.click(&format!("{AT}-adds-1-needs-add-said"));
    a.click(&format!("{AT}-adds-1-gives-add-change"));
    let space = rune::Key::Text(" ".into());
    reach_and(&mut a.0, &format!("{AT}-round"), space.clone());
    reach_and(&mut a.0, &format!("{AT}-agrees-next"), space);
    a.shot(1280, 1700, "/tmp/scenes-told-page.png");
    a.topic("world");
    a.name("play-journeys-doings", "Accuse");
    a.click("play-journeys-doings-0-needs-add-said");
    a.click("play-journeys-doings-0-needs-0-said-tell-of-the-city/option-2");
    a.click("play-journeys-doings-0-gives-add-change");
    assert_eq!(a.problems(), 0, "{:?}", a.keys("play-problem"));

    let play = a.doc()["journeys"].clone();
    let scene = &play["scenes"][0];
    assert_eq!(scene["agrees"], "next");
    assert_eq!(scene["round"], true);
    assert_eq!(
        scene["adds"][1]["needs"][0]["said"],
        "tell-of-the-city/option"
    );
    assert_eq!(scene["adds"][1]["gives"][0]["resource"], json!(coin));
    assert_eq!(
        play["doings"][0]["needs"][0]["said"],
        "tell-of-the-city/option-2"
    );

    reopen(&mut a);
    a.topic("try");
    a.click("play-try-start");
    pick(&mut a, "scene-tell-of-the-city");
    say(&mut a, "The wells are salt");
    pick(&mut a, "answer-");
    a.click("play-try-seat-bo");
    pick(&mut a, "scene-tell-of-the-city");
    // Both can be told now, and the second is the culprit.
    let open = offers(&mut a);
    let culprit = open
        .iter()
        .rfind(|key| key.contains("answer-"))
        .unwrap()
        .clone();
    a.click(&culprit);
    say(&mut a, "The salt guild");
    a.shot(1280, 1000, "/tmp/scenes-told-asks.png");
    pick(&mut a, "answer-");
    a.shot(1280, 1000, "/tmp/scenes-told-story.png");
    pick(&mut a, "do-accuse");
}
