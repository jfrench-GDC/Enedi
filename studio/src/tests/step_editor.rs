//! A blank book's steps, authored one press at a time through the step editor.
use super::*;
use serde_json::{Value, json};

const AT: &str = "w3-step-house-check-1";

fn press_key(rt: &mut Runtime<Studio>, key: &str) {
    click(rt, key);
    settle(rt);
}

/// Choose from a folded list.
fn choose(rt: &mut Runtime<Studio>, key: &str, id: &str) {
    press_key(rt, key);
    press_key(rt, &format!("{key}/{id}"));
}

fn write(rt: &mut Runtime<Studio>, key: &str, words: &str) {
    press_key(rt, key);
    press(rt, rune::Key::End);
    for _ in 0..24 {
        press(rt, rune::Key::Backspace);
    }
    type_into(rt, words);
    settle(rt);
}

fn doc(rt: &Runtime<Studio>) -> Value {
    rt.state.mechanic("procedures").unwrap()
}

fn steps(rt: &Runtime<Studio>) -> Value {
    doc(rt)["procedures"][0]["steps"].clone()
}

fn house() -> Runtime<Studio> {
    let mut rt = studio();
    rt.state.show_my_rules();
    rt.state.draft_family = "blank".into();
    rt.state.draft_name = rune::TextEdit::new("Step House");
    rt.state.write_ruleset();
    rt.state.show_design(model::DesignTool::Engine);
    rt.invalidate();
    settle(&mut rt);
    press_key(&mut rt, "procedure-new-check");
    rt
}

fn publishes(rt: &Runtime<Studio>) -> Value {
    let reopened = save_book(&rt.state.open_book_doc().unwrap().clone());
    assert_eq!(reopened["compiled"]["ok"], true, "{}", reopened["compiled"]);
    reopened["book"]["mechanics"]["procedures"].clone()
}

#[test]
fn a_blank_book_puts_a_named_condition_on_another_character() {
    let mut rt = house();
    choose(&mut rt, &format!("{AT}/add-step"), "condition");
    press_key(&mut rt, "engine-step-2");
    let step = format!("{AT}/steps/2");
    press_key(&mut rt, &format!("{step}/new-condition"));
    write(&mut rt, &format!("{step}/condition-1-name"), "Soaked");
    assert!(
        rt.find(&format!("{step}/target/other")).is_none(),
        "another character needs permission first"
    );
    press_key(&mut rt, &format!("{step}/permit"));
    choose(&mut rt, &format!("{step}/target"), "other");
    choose(&mut rt, &format!("{step}/duration"), "rounds");
    press_key(
        &mut rt,
        &format!("{step}/duration-length/stepper/increment"),
    );
    let saved = publishes(&rt);
    assert_eq!(
        saved["conditions"],
        json!([{"id": "condition-1", "label": "Soaked", "other_write": true}])
    );
    assert_eq!(
        saved["procedures"][0]["steps"][2],
        json!({"op": "condition", "id": "condition-1", "target": "other", "duration": {"rounds": 2}})
    );
}

#[test]
fn a_blank_book_gives_back_what_a_cancelled_action_cost() {
    let mut rt = house();
    choose(&mut rt, &format!("{AT}/add-step"), "cancel");
    press_key(&mut rt, "engine-step-2");
    let step = format!("{AT}/steps/2");
    assert_eq!(steps(&rt)[2]["refund"], json!(["cost", "staged"]));
    press_key(&mut rt, &format!("{step}/refund-staged"));
    press_key(&mut rt, &format!("{step}/stop"));
    assert_eq!(
        publishes(&rt)["procedures"][0]["steps"][2],
        json!({"op": "cancel", "refund": ["cost"], "stop": false}),
        "the rules read a list of what to give back"
    );
}

#[test]
fn a_blank_book_repeats_steps_and_edits_them_in_place() {
    let mut rt = house();
    choose(&mut rt, &format!("{AT}/add-step"), "repeat");
    press_key(&mut rt, "engine-step-2");
    let step = format!("{AT}/steps/2");
    press_key(&mut rt, &format!("{step}/max/stepper/increment"));
    choose(&mut rt, &format!("{step}/steps/add-step"), "set");
    choose(&mut rt, &format!("{step}/steps/add-step"), "choice");
    press_key(&mut rt, &format!("{step}/steps/1/expand"));
    write(&mut rt, &format!("{step}/steps/1/prompt"), "Press on?");
    write(
        &mut rt,
        &format!("{step}/steps/1/options/0/label"),
        "Press on",
    );
    press_key(&mut rt, &format!("{step}/steps/1/options"));
    press_key(&mut rt, &format!("{step}/steps/1/up"));
    press_key(&mut rt, &format!("{step}/stop_when"));
    let repeat = publishes(&rt)["procedures"][0]["steps"][2].clone();
    assert_eq!(repeat["max"], 3);
    assert_eq!(repeat["stop_when"]["lit"], true);
    assert_eq!(repeat["steps"][1]["op"], "set", "{repeat}");
    let choice = &repeat["steps"][0];
    assert_eq!(choice["prompt"], "Press on?");
    assert_eq!(choice["options"][0]["label"], "Press on");
    assert_eq!(choice["options"].as_array().map(Vec::len), Some(3));
}

/// One question covers a whole list from the sheet, and a later step changes the
/// number of the one that was picked.
#[test]
fn a_blank_book_asks_for_any_name_on_a_list_and_changes_that_one() {
    let mut rt = house();
    let mut book = doc(&rt);
    let mut rows = book["resources"].as_array().cloned().unwrap_or_default();
    rows.push(json!({
        "id": "knack", "label": "Knacks", "owner": "personal", "each": true,
        "min": 0, "max": 99, "initial": 0, "sheet": {"entry": "knacks"},
    }));
    book["resources"] = json!(rows);
    rt.state.set_mechanic("procedures", book);
    choose(&mut rt, &format!("{AT}/add-step"), "choice");
    press_key(&mut rt, "engine-step-2");
    let ask = format!("{AT}/steps/2");
    choose(&mut rt, &format!("{ask}/gives"), "number");
    while steps(&rt)[2]["options"].as_array().map(Vec::len) > Some(1) {
        press_key(&mut rt, &format!("{ask}/options/1/remove"));
    }
    choose(&mut rt, &format!("{ask}/options/0/each"), "knack");
    write(&mut rt, &format!("{ask}/options/0/only"), "Climb or Swim");
    press_key(&mut rt, &format!("{ask}/more"));
    write(&mut rt, &format!("{ask}/name_as"), "picked");
    choose(&mut rt, &format!("{AT}/add-step"), "adjust");
    press_key(&mut rt, "engine-step-3");
    let change = format!("{AT}/steps/3");
    choose(&mut rt, &format!("{change}/resource"), "knack");
    choose(&mut rt, &format!("{change}/by"), "picked");
    let saved = publishes(&rt)["procedures"][0]["steps"].clone();
    assert_eq!(saved[2]["options"][0]["each"], "knack", "{saved}");
    assert_eq!(saved[2]["options"][0]["only"], "Climb or Swim");
    assert_eq!(saved[2]["name_as"], "picked");
    assert_eq!(saved[3]["resource"], "knack");
    assert_eq!(saved[3]["by"], json!({"ref": "picked"}));
}

/// A player writes a claim, picks the card that backs it, and both go on a new card.
#[test]
fn a_blank_book_asks_for_words_and_puts_them_on_a_new_card() {
    let mut rt = house();
    let mut book = doc(&rt);
    book["zones"] = json!([{"id": "desk", "visibility": "public", "initial": ["map"]},
                           {"id": "wall", "visibility": "public", "initial": []}]);
    book["cards"] = json!([{"id": "map", "label": "A torn map"}]);
    rt.state.set_mechanic("procedures", book);
    choose(&mut rt, &format!("{AT}/add-step"), "choice");
    press_key(&mut rt, "engine-step-2");
    let ask = format!("{AT}/steps/2");
    choose(&mut rt, &format!("{ask}/gives"), "text");
    press_key(&mut rt, &format!("{ask}/write/stepper/decrement"));
    write(&mut rt, &format!("{ask}/as"), "words");
    choose(&mut rt, &format!("{AT}/add-step"), "choice");
    press_key(&mut rt, "engine-step-3");
    let ask = format!("{AT}/steps/3");
    choose(&mut rt, &format!("{ask}/gives"), "card");
    write(&mut rt, &format!("{ask}/as"), "proof");
    choose(&mut rt, &format!("{AT}/add-step"), "place");
    press_key(&mut rt, "engine-step-4");
    let pile = "pile-step-check-1-4";
    press_key(&mut rt, &format!("{pile}-card-new:"));
    press_key(&mut rt, &format!("{pile}-zone-wall"));
    press_key(&mut rt, &format!("{pile}-label-from-earlier:words"));
    press_key(&mut rt, &format!("{pile}-replace-cites"));
    press_key(&mut rt, &format!("{pile}-cite-earlier:proof"));
    write(&mut rt, &format!("{AT}/steps/4/as"), "claim");
    choose(&mut rt, &format!("{AT}/add-step"), "move");
    press_key(&mut rt, "engine-step-5");
    let pile = "pile-step-check-1-5";
    press_key(&mut rt, &format!("{pile}-card-earlier:claim"));
    press_key(&mut rt, &format!("{pile}-from-"));
    press_key(&mut rt, &format!("{pile}-to-desk"));
    picture(&mut rt, "words", &["engine-step-3", "engine-step-4"]);
    let saved = publishes(&rt)["procedures"][0]["steps"].clone();
    assert_eq!(saved[2]["type"], "text", "{saved}");
    assert_eq!(saved[2]["write"], 199);
    assert!(saved[2]["options"].is_null());
    assert_eq!(
        saved[3]["options"],
        json!([{"id": "any", "each": "zone.desk"}])
    );
    assert_eq!(
        saved[4],
        json!({"op": "place", "new": true, "as": "claim", "zone": "wall",
               "label": {"ref": "words"}, "cites": [{"ref": "proof"}]})
    );
    assert_eq!(
        saved[5],
        json!({"op": "move", "card": {"ref": "claim"}, "to": "desk"})
    );
}

/// Players make their own dice, roll them, and rub out a face they choose.
#[test]
fn a_blank_book_rolls_and_changes_dice_the_players_made() {
    let mut rt = house();
    let mut book = doc(&rt);
    let mut rows = book["resources"].as_array().cloned().unwrap_or_default();
    rows.push(json!({"id": "force", "label": "Force", "owner": "personal",
                     "min": 0, "max": 99, "initial": 0}));
    book["resources"] = json!(rows);
    book["dice"] = json!([{"id": "own", "cap": 1, "faces": [{}, {}]}]);
    rt.state.set_mechanic("procedures", book);
    let id = rt.state.book.clone().unwrap();
    let row = rt.state.books.iter_mut().find(|row| row.id == id).unwrap();
    row.creation = json!({"version": 1, "title": "Character", "sections": [
        {"id": "who", "title": "Who", "kind": "fields",
         "fields": [{"key": "name", "label": "Name", "type": "text"}]},
        {"id": "dice", "title": "Bones", "kind": "dice", "key": "dice", "dice": 2, "faces": 4,
         "face_max": 1, "budget": 3, "attributes": ["Sturdy", "Wit"]}]});
    choose(&mut rt, &format!("{AT}/add-step"), "pool");
    press_key(&mut rt, "engine-step-2");
    choose(&mut rt, &format!("{AT}/steps/2/gives-Sturdy"), "force");
    choose(&mut rt, &format!("{AT}/add-step"), "choice");
    press_key(&mut rt, "engine-step-3");
    let ask = format!("{AT}/steps/3");
    choose(&mut rt, &format!("{ask}/gives"), "face");
    press_key(&mut rt, &format!("{ask}/options/0/shows-Wit"));
    write(&mut rt, &format!("{ask}/as"), "spot");
    choose(&mut rt, &format!("{AT}/add-step"), "face");
    press_key(&mut rt, "engine-step-4");
    let change = format!("{AT}/steps/4");
    choose(&mut rt, &format!("{change}/picked"), "spot");
    press_key(&mut rt, &format!("{change}/clear"));
    choose(&mut rt, &format!("{AT}/add-step"), "face");
    press_key(&mut rt, "engine-step-5");
    press_key(&mut rt, &format!("{AT}/steps/5/new"));
    press_key(&mut rt, &format!("{AT}/steps/5/sides/stepper/increment"));
    picture(
        &mut rt,
        "dice",
        &["engine-step-2", "engine-step-3", "engine-step-5"],
    );
    // The die page takes its faces from the character form.
    rt.state.show_engine_values();
    rt.state.inspector.set_open(true);
    rt.invalidate();
    settle(&mut rt);
    press_key(&mut rt, "values-tab-dice");
    press_key(&mut rt, "die-select-own");
    press_key(&mut rt, "die-sheet-own-dice");
    assert_eq!(
        doc(&rt)["dice"],
        json!([{"id": "own", "cap": 1, "sheet": "dice"}])
    );
    picture(&mut rt, "die", &[]);
    let saved = publishes(&rt)["procedures"][0]["steps"].clone();
    assert_eq!(
        saved[2],
        json!({"op": "pool", "gives": {"Sturdy": "force"}}),
        "{saved}"
    );
    assert_eq!(
        saved[3]["options"],
        json!([{"id": "any", "each": "dice", "shows": ["Wit"]}])
    );
    assert_eq!(saved[4]["picked"], json!({"ref": "spot"}));
    assert_eq!(saved[4]["clear"], true);
    assert_eq!(saved[5]["new"], true);
    assert_eq!(saved[5]["sides"], 5);
}

/// Each step the rules run opens with a control for each of its fields.
#[test]
fn every_step_draws_every_field_it_lists() {
    let mut rt = house();
    let mut book = json!({
        "version": 1, "binding_version": 2, "revision": "every-step",
        "resources": [{"id": "grit", "label": "Grit", "owner": "personal", "min": 0, "max": 9, "initial": 3}],
        "tracks": [{"id": "tide", "label": "Tide", "min": 0, "max": 6, "initial": 0}],
        "zones": [{"id": "deck", "label": "Deck"}, {"id": "hand", "label": "Hand"}],
        "cards": [{"id": "one", "icons": {"sun": 1}}, {"id": "two"}],
        "conditions": [{"id": "wet", "label": "Wet"}],
        "dice": [{"id": "bone", "cap": 3, "faces": [{"Tide": 1}, {}]}],
        "boards": [{"id": "yard", "name": "Yard",
            "layouts": [{"id": "ground", "step": {"move": 1},
                "shape": {"kind": "squares", "columns": 2, "rows": 2}}],
            "pieces": [{"id": "pawn", "name": "Pawn", "start": ["ground/1,1"]}]}],
    });
    let ops = enedi_core::procedure_diagnose::OPS;
    let steps: Vec<Value> = ops
        .iter()
        .map(|op| crate::procedure_ui::fresh_step(op, &book))
        .collect();
    book["procedures"] = json!([{"id": "check-1", "label": "Check", "steps": steps}]);
    rt.state.set_mechanic("procedures", book);
    for (index, op) in ops.iter().enumerate() {
        rt.state.set_draft("@engine.step", &index.to_string());
        rt.state
            .set_draft(&format!("{AT}/steps/{index}/more"), "open");
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        let step = doc(&rt)["procedures"][0]["steps"][index].clone();
        let missing: Vec<&str> = crate::procedure_ui::step_fields(&step)
            .into_iter()
            // A resource change names a track only in an older book.
            .filter(|key| *op != "adjust" || *key != "track")
            .filter(|key| rt.find(&format!("{AT}/steps/{index}/{key}")).is_none())
            .collect();
        assert!(missing.is_empty(), "{op} draws no {missing:?}");
    }
}

/// Pictures of these steps when ENEDI_SHOT_DIR names a folder to keep them in.
fn picture(rt: &mut Runtime<Studio>, name: &str, steps: &[&str]) {
    let Ok(out) = std::env::var("ENEDI_SHOT_DIR") else {
        return;
    };
    let shown = if steps.is_empty() { &[""][..] } else { steps };
    for step in shown {
        if !step.is_empty() {
            press_key(rt, step);
        }
        rt.set_viewport((1200.0, 1600.0), 1.0);
        paint_studio(rt, 1200, 1600, &format!("{out}/{name}{step}.png"));
        rt.set_viewport((1200.0, 760.0), 1.0);
        rt.invalidate();
        settle(rt);
    }
}

/// Pictures of the longest editors, for a person to look at.
#[test]
#[ignore = "writes pictures; run it by name with ENEDI_SHOT_DIR set"]
fn step_editor_pictures() {
    let out = std::env::var("ENEDI_SHOT_DIR").unwrap();
    let mut rt = house();
    for (index, op) in ["condition", "effect", "strike", "repeat"]
        .iter()
        .enumerate()
    {
        choose(&mut rt, &format!("{AT}/add-step"), op);
        press_key(&mut rt, &format!("engine-step-{}", index + 2));
        for (width, height) in [(1200, 760), (430, 900)] {
            rt.set_viewport((width as f32, height as f32), 1.0);
            paint_studio(&mut rt, width, height, &format!("{out}/{op}-{width}.png"));
        }
        rt.set_viewport((1200.0, 760.0), 1.0);
        rt.invalidate();
        settle(&mut rt);
    }
}
