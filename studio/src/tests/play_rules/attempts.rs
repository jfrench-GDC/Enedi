//! M16. A blank book says what an attempt nobody wrote a rule for may become,
//! and its try-out table plays one from the player's words to the result.
use super::who_answers::reach_and;
use super::*;

const AT: &str = "play-journeys-attempts-0";

/// A book with a coin, and an attempt that stands open on the Scenes page.
fn trying() -> (Author, String) {
    let mut a = Author::blank("Trying", &["Ada", "Bo"]);
    a.tab("tracks");
    let coin = a.value("resource", "Coin", 9, 3, false);
    a.tab("play");
    a.topic("scenes");
    a.name("play-journeys-attempts", "Something else");
    (a, coin)
}

fn space() -> rune::Key {
    rune::Key::Text(" ".into())
}

fn attempt(a: &Author) -> Value {
    a.doc()["journeys"]["attempts"][0].clone()
}

/// The open offer whose key holds `part`.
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
    pick(a, "attempt-something-else");
    let open = offers(a);
    let line = open
        .iter()
        .find(|key| key.ends_with("-write"))
        .unwrap()
        .clone();
    let draft = line.replace("play-offer-", "@engine.play.words.");
    a.0.state.set_draft(&draft, words);
    pick(a, "-write");
}

#[test]
fn a_new_attempt_is_ready_for_a_gm_and_the_author_can_play_both_sides() {
    let (mut a, _) = trying();
    assert_eq!(attempt(&a)["ruled"], "gm");
    reopen(&mut a);
    a.topic("try");
    assert_eq!(a.problems(), 0, "{:?}", a.keys("play-problem"));
    a.click("play-try-start");
    say(&mut a, "I climb the lamp chain");
    assert!(a.shows("play-try-gm"));
    a.shot(1280, 1000, "/tmp/attempts-gm.png");
    // One test, so the other answer turns it down. Then Hard is ruled.
    a.click("play-try-gm-1");
    assert!(!a.shows("play-try-gm"));
    assert!(told(&a).ends_with("That was ruled out."), "{}", told(&a));
    say(&mut a, "I climb it again");
    a.click("play-try-gm-0");
    a.click("play-try-gm-1");
    a.shot(1280, 1000, "/tmp/attempts-terms.png");
    pick(&mut a, "answer-");
    assert!(told(&a).contains("Rolled"), "{}", told(&a));
}

#[test]
fn an_author_writes_tests_difficulties_and_stakes_by_pointer_and_keyboard() {
    let (mut a, coin) = trying();
    reach_and(&mut a.0, &format!("{AT}-ruled-player"), space());
    reach_and(&mut a.0, &format!("{AT}-kept"), space());
    a.click(&format!("{AT}-tests-add"));
    a.words(&format!("{AT}-tests-1-label"), "Nerve");
    a.click(&format!("{AT}-tests-1-check-plus-{coin}"));
    a.click(&format!("{AT}-levels-add"));
    a.words(&format!("{AT}-levels-2-label"), "Mad");
    a.number(&format!("{AT}-levels-2-against"), 9);
    a.click(&format!("{AT}-stakes-add"));
    // Nobody could tell a nameless choice from the others.
    assert_eq!(a.problems(), 1, "{:?}", a.keys("play-problem"));
    a.words(&format!("{AT}-stakes-1-label"), "You lose a coin");
    a.click(&format!("{AT}-stakes-1-cost-add"));
    a.click(&format!("{AT}-stakes-1-success-add-change"));
    assert_eq!(a.problems(), 0, "{:?}", a.keys("play-problem"));
    a.shot(1280, 2600, "/tmp/attempts-page.png");
    let held = attempt(&a);
    assert_eq!(held["ruled"], "player");
    assert_eq!(held["kept"], true);
    assert_eq!(held["tests"][1]["check"]["plus"], json!([coin]), "{held}");
    assert_eq!(held["levels"][2]["against"], 9);
    assert_eq!(held["stakes"][1]["cost"][0]["resource"], json!(coin));
    reopen(&mut a);
    a.topic("try");
    a.click("play-try-start");
    say(&mut a, "I vault the rail");
    for part in ["-1", "-2", "-1", "-0"] {
        let open = offers(&mut a);
        let key = open
            .iter()
            .find(|key| key.contains("answer-") && key.ends_with(part));
        a.click(&key.unwrap_or_else(|| panic!("{part}: {open:?}")).clone());
    }
    assert!(told(&a).contains("Rolled"), "{}", told(&a));
    // The ruling stands, so the next player goes by it.
    a.click("play-try-seat-bo");
    pick(&mut a, "again-something-else");
    pick(&mut a, "answer-");
    assert!(told(&a).contains("Rolled"), "{}", told(&a));
}

#[test]
fn a_check_from_the_engine_page_takes_the_ruled_difficulty() {
    let (mut a, _) = trying();
    let mut book = a.doc();
    book["procedures"] = json!([{"id": "feat", "label": "Feat", "actor": "self",
        "inputs": [{"name": "target", "type": "number"}],
        "outputs": [{"name": "success", "type": "boolean"}],
        "steps": [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gte", "of": [{"ref": "die"}, {"ref": "input.target"}]}}]}]);
    a.0.state.set_mechanic("procedures", book);
    a.0.invalidate();
    settle(&mut a.0);
    a.click(&format!("{AT}-tests-0-check-uses-feat"));
    assert_eq!(a.problems(), 1, "{:?}", a.keys("play-problem"));
    a.click(&format!("{AT}-tests-0-sets-target"));
    assert_eq!(a.problems(), 0, "{:?}", a.keys("play-problem"));
    assert_eq!(attempt(&a)["tests"][0]["sets"], "target");
}

#[test]
fn the_gm_desk_names_each_answer() {
    let mut rt = studio();
    rt.set_viewport(VIEW, 1.0);
    crate::demo::gm(&mut rt.state);
    let world = rt.state.gm_world.as_mut().unwrap();
    world["procedure_prompt"] = json!({"decision": "d1.1", "actor": "ada", "prompt": "Which test fits?",
        "min": null, "max": null, "allowed": [{"id": "nerve", "label": "Steady nerve", "value": "nerve"}, 3]});
    rt.invalidate();
    settle(&mut rt);
    let shown = rt.elements();
    let mut words = shown.iter().filter_map(|row| row.text.as_deref());
    assert!(words.any(|text| text == "Steady nerve"));
    assert!(rt.find("@gm-answer-d1.1-\"nerve\"").is_some());
    assert!(rt.find("@gm-answer-d1.1-3").is_some());
}
