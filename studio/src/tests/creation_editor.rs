//! A character form written one press at a time, saved, and then filled in.
use super::*;
use serde_json::{Value, json};

fn press_key(rt: &mut Runtime<Studio>, key: &str) {
    // The kinds of part sit behind one button.
    if key.starts_with("making-add-") && rt.find(key).is_none() {
        press_key(rt, "making-add");
    }
    assert!(
        rt.find(key).is_some(),
        "nothing on the page is called {key}"
    );
    // The page scrolls between its title and the buttons along its foot.
    rt.set_wheel_glide(false);
    for _ in 0..80 {
        let (_, y) = rt.find(key).unwrap();
        if (330.0..640.0).contains(&y) {
            break;
        }
        rt.wheel(700.0, 420.0, if y >= 640.0 { -240.0 } else { 240.0 });
        rt.frame(1.0 / 60.0);
    }
    click(rt, key);
    settle(rt);
}

/// Open a dropdown and pick its row.
fn choose(rt: &mut Runtime<Studio>, key: &str, row: usize) {
    press_key(rt, &format!("{key}-trigger"));
    let option = format!("option{row}");
    // A long list scrolls inside itself.
    let top = rt.find(&format!("{key}-trigger")).unwrap().1;
    for _ in 0..40 {
        match rt.find(&option) {
            Some((x, y)) if y > top + 200.0 => rt.wheel(x, top + 80.0, -60.0),
            _ => break,
        }
        rt.frame(1.0 / 60.0);
    }
    click(rt, &option);
    settle(rt);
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

fn add(rt: &mut Runtime<Studio>, key: &str, name: &str) {
    write(rt, key, name);
    press_key(rt, &format!("{key}-add"));
}

fn blank_book() -> Runtime<Studio> {
    let mut rt = studio();
    rt.state.show_my_rules();
    rt.state.draft_family = "blank".into();
    rt.state.draft_name = rune::TextEdit::new("Diver Rules");
    rt.state.write_ruleset();
    let id = rt.state.book.clone().unwrap();
    let book = rt.state.books.iter_mut().find(|row| row.id == id).unwrap();
    // A first save gives the book its empty sheet.
    book.character_library = json!({"schema": {"title": "Character", "sections": []}});
    rt.state.show_characters();
    rt.invalidate();
    settle(&mut rt);
    rt
}

fn plan(rt: &Runtime<Studio>) -> Value {
    rt.state.open_book_doc().unwrap().creation.clone()
}

/// Players put marks on blank dice of their own.
#[test]
fn a_blank_book_lets_players_make_their_own_dice() {
    let mut rt = blank_book();
    press_key(&mut rt, "making-start");
    press_key(&mut rt, "making-add-dice");
    write(&mut rt, "making-sections-1-attributes-0", "Sturdy");
    press_key(&mut rt, "making-sections-1-attributes-1-remove");
    add(&mut rt, "making-sections-1-attributes-new", "Wit");
    press_key(&mut rt, "making-sections-1-dice/stepper/increment");
    write(&mut rt, "making-sections-1-counts", "proficiency");
    let form = plan(&rt);
    assert_eq!(enedi_core::creation_plan::faults(&form), []);
    let part = &form["sections"][1];
    assert_eq!(part["attributes"], json!(["Sturdy", "Wit"]), "{part}");
    assert_eq!(part["dice"], 3);
    assert_eq!(part["counts"], "proficiency");
}

/// A home that gives health, two ratings with points to spend, and a depth
/// worked out from one of them.
fn write_form(rt: &mut Runtime<Studio>) {
    press_key(rt, "making-start");
    press_key(rt, "making-sections-0-open");
    add(rt, "making-sections-0-new", "Home");
    choose(rt, "making-sections-0-fields-1-type", 2);
    add(rt, "making-sections-0-fields-1-options-new", "Reef");
    press_key(rt, "making-sections-0-fields-1-options-0-open");
    let gift = "making-sections-0-fields-1-options-0-gives";
    press_key(rt, &format!("{gift}-add"));
    add(rt, &format!("{gift}-0-key-new"), "hp");
    write(rt, &format!("{gift}-0-by-lit"), "6");
    write(rt, "making-starts-hp-start", "2");
    press(rt, rune::Key::Enter);
    settle(rt);

    press_key(rt, "making-add-ratings");
    write(rt, "making-sections-1-title", "Nerve");
    press_key(rt, "making-sections-1-key-open");
    write(rt, "making-sections-1-key", "nerve");
    add(rt, "making-sections-1-new", "Calm");
    add(rt, "making-sections-1-new", "Grit");
    press_key(rt, "making-sections-1-budget");
    write(rt, "making-sections-1-budget-total-lit", "4");

    press_key(rt, "making-add-derived");
    add(rt, "making-sections-2-new", "Depth");
    let value = "making-sections-2-items-0-value";
    choose(rt, &format!("{value}-how"), 2);
    choose(rt, &format!("{value}-calc"), 2);
    choose(rt, &format!("{value}-of-0-how"), 1);
    choose(rt, &format!("{value}-of-0-ref"), 2);
    write(rt, &format!("{value}-of-1-lit"), "10");
}

#[test]
fn a_blank_book_writes_a_character_form_and_makes_a_character_with_it() {
    let mut rt = blank_book();
    write_form(&mut rt);
    let plan = plan(&rt);
    assert_eq!(enedi_core::creation_plan::faults(&plan), [], "{plan}");
    assert_eq!(plan["starts"], json!({"hp": 2}));

    let saved = save_book(&rt.state.open_book_doc().unwrap().clone());
    assert_eq!(saved["book"]["creation"], plan, "saving keeps the form");
    let drafted = json!({"name": "Ada", "home": "Reef", "nerve": {"Calm": 3, "Grit": 1}});
    let read = enedi_core::creation_plan::check(&plan, &drafted);
    assert_eq!(read["issues"], json!([]));
    assert_eq!(read["sheet"]["hp"], 8);
    assert_eq!(read["sheet"]["depth"], 30);
}

/// Scores are rolled, a table turns one into a bonus, and lines make a list.
#[test]
fn a_blank_book_rolls_ratings_and_looks_a_number_up() {
    let mut rt = blank_book();
    press_key(&mut rt, "making-start");
    press_key(&mut rt, "making-add-ratings");
    add(&mut rt, "making-sections-1-new", "Might");
    write(&mut rt, "making-sections-1-items-0-max-lit", "18");
    press_key(&mut rt, "making-sections-1-dice");
    write(&mut rt, "making-sections-1-dice-count-lit", "2");
    press_key(&mut rt, "making-sections-1-locked");

    press_key(&mut rt, "making-add-derived");
    add(&mut rt, "making-sections-2-new", "Bonus");
    let value = "making-sections-2-items-0-value";
    choose(&mut rt, &format!("{value}-how"), 11);
    choose(&mut rt, &format!("{value}-look-ref"), 1);
    write(&mut rt, &format!("{value}-rows-0-at"), "3");
    press_key(&mut rt, &format!("{value}-row"));
    write(&mut rt, &format!("{value}-rows-1-at"), "9");
    write(&mut rt, &format!("{value}-rows-1-use-lit"), "2");
    add(&mut rt, "making-sections-2-new", "Notes");
    let notes = "making-sections-2-items-1-value";
    choose(&mut rt, &format!("{notes}-how"), 13);
    write(&mut rt, &format!("{notes}-lines-0-lit"), "Steady");

    let plan = plan(&rt);
    assert_eq!(enedi_core::creation_plan::faults(&plan), [], "{plan}");
    let rolled = |face: i64| {
        let empty = json!({"name": "Ada"});
        let draft = enedi_core::creation_plan::roll(&plan, &empty, "ratings-1", |_, _| face);
        let read = enedi_core::creation_plan::check(&plan, &draft.unwrap());
        assert_eq!(read["issues"], json!([]));
        read["sheet"].clone()
    };
    assert_eq!(rolled(8)["bonus"], 0);
    assert_eq!(rolled(9)["bonus"], 2);
    assert_eq!(rolled(9)["notes"], json!(["Steady"]));
    assert_eq!(plan["sections"][1]["dice"]["count"], json!({"lit": 2}));
    assert_eq!(plan["sections"][1]["locked"], true);
}

/// One rule gives every skill its number from the ability it uses.
#[test]
fn a_blank_book_works_out_one_number_for_each_name() {
    let mut rt = blank_book();
    press_key(&mut rt, "making-start");
    press_key(&mut rt, "making-add-ratings");
    press_key(&mut rt, "making-sections-1-key-open");
    write(&mut rt, "making-sections-1-key", "limbs");
    press_key(&mut rt, "making-sections-1-max");
    write(&mut rt, "making-sections-1-max-lit", "5");
    add(&mut rt, "making-sections-1-new", "Eye");
    add(&mut rt, "making-sections-1-new", "Hand");

    press_key(&mut rt, "making-add-derived");
    add(&mut rt, "making-sections-2-new", "Skills");
    let item = "making-sections-2-items-0";
    press_key(&mut rt, &format!("{item}-each"));
    add(&mut rt, &format!("{item}-each-detail"), "Uses");
    write(&mut rt, &format!("{item}-each-0-uses"), "Hand");
    add(&mut rt, &format!("{item}-each-new"), "Spot");
    press_key(&mut rt, &format!("{item}-each-1-open"));
    write(&mut rt, &format!("{item}-each-1-uses"), "Eye");
    let plan = plan(&rt);
    assert_eq!(
        plan["sections"][2]["items"][0]["each"],
        json!([{"name": "First", "uses": "Hand"}, {"name": "Spot", "uses": "Eye"}])
    );
    assert_eq!(plan["sections"][1]["items"][0]["max"], Value::Null);
    let labels = |id: &str| {
        let rows = crate::creation_editor::readable(&plan);
        rows.iter().position(|row| row == id).unwrap()
    };
    let value = format!("{item}-value");
    choose(&mut rt, &format!("{value}-how"), 1);
    choose(&mut rt, &format!("{value}-ref"), labels("limbs"));
    press_key(&mut rt, &format!("{value}-by"));
    choose(&mut rt, &format!("{value}-by-ref"), labels("each.uses"));

    let plan = self::plan(&rt);
    assert_eq!(enedi_core::creation_plan::faults(&plan), [], "{plan}");
    let draft = json!({"name": "Ada", "limbs": {"Eye": 4, "Hand": 1}});
    let read = enedi_core::creation_plan::check(&plan, &draft);
    assert_eq!(read["sheet"]["skills"], json!({"First": 1, "Spot": 4}));
}

/// Skills the player names, a pot of points they are paid from, and a table
/// with a row everyone has.
#[test]
fn a_blank_book_keeps_a_running_total_a_pot_of_points_and_a_table() {
    let mut rt = blank_book();
    press_key(&mut rt, "making-start");
    press_key(&mut rt, "making-add-ratings");
    press_key(&mut rt, "making-sections-1-key-open");
    write(&mut rt, "making-sections-1-key", "skills");
    press_key(&mut rt, "making-sections-1-max");
    write(&mut rt, "making-sections-1-max-lit", "90");
    add(&mut rt, "making-sections-1-new", "Science");
    press_key(&mut rt, "making-sections-1-items-0-named");
    add(&mut rt, "making-sections-1-tallies-new", "Spent");
    let at = |rt: &Runtime<Studio>, id: &str| {
        let rows = crate::creation_editor::readable(&plan(rt));
        rows.iter().position(|row| row == id).unwrap()
    };
    let tally = "making-sections-1-tallies-0-add";
    press_key(&mut rt, tally);
    let value = at(&rt, "each.value");
    choose(&mut rt, &format!("{tally}-ref"), value);

    press_key(&mut rt, "making-add-points");
    write(&mut rt, "making-sections-2-total-lit", "30");
    choose(&mut rt, "making-sections-2-used-how", 1);
    let spent = at(&rt, "work.spent");
    choose(&mut rt, "making-sections-2-used-ref", spent);
    choose(&mut rt, "making-sections-2-beside", 2);

    press_key(&mut rt, "making-add-table");
    add(&mut rt, "making-sections-3-column", "Harm");
    press_key(&mut rt, "making-sections-3-always");
    let row = "making-sections-3-always-0-card";
    write(&mut rt, &format!("{row}-0-use-lit"), "Fist");
    write(&mut rt, &format!("{row}-1-use-lit"), "1d3");

    let plan = plan(&rt);
    assert_eq!(enedi_core::creation_plan::faults(&plan), [], "{plan}");
    let draft = json!({"name": "Ada", "skills": {"Science (Stars)": 30}});
    let read = enedi_core::creation_plan::check(&plan, &draft);
    assert_eq!(read["issues"], json!([]), "{plan}");
    assert_eq!(read["budgets"][0]["section"], plan["sections"][1]["id"]);
    let table = plan["sections"][3]["key"].as_str().unwrap();
    assert_eq!(
        read["sheet"][table],
        json!([{"name": "Fist", "harm": "1d3"}])
    );
}

fn find_a11y<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    if node.get("key").and_then(Value::as_str) == Some(key) {
        return Some(node);
    }
    node.get("children")
        .and_then(Value::as_array)?
        .iter()
        .find_map(|child| find_a11y(child, key))
}

fn bring_into_view(rt: &mut Runtime<Studio>, key: &str, width: f32, height: f32) {
    for _ in 0..40 {
        let Some((_, y)) = rt.find(key) else {
            break;
        };
        if (80.0..height - 80.0).contains(&y) {
            break;
        }
        rt.wheel(
            width / 2.0,
            height / 2.0,
            if y >= height - 80.0 { -240.0 } else { 240.0 },
        );
        rt.frame(1.0 / 60.0);
    }
}

/// A renamed part heading names its kind, and a narrow Characters page keeps the name readable.
#[test]
fn a_renamed_part_heading_names_its_kind_and_keeps_the_name_readable() {
    let mut rt = blank_book();
    press_key(&mut rt, "making-start");
    press_key(&mut rt, "making-add-ratings");
    let id = rt.state.book.clone().unwrap();
    let book = rt.state.books.iter_mut().find(|row| row.id == id).unwrap();
    book.creation["sections"][1]["title"] = json!("Nerve");
    rt.invalidate();
    settle(&mut rt);
    press_key(&mut rt, "making-sections-1-open");

    let json = rt.accessibility_json();
    let first = find_a11y(&json, "making-sections-0-open").expect("questions heading");
    assert_eq!(first["name"], "Character, Questions", "{first}");
    let renamed = find_a11y(&json, "making-sections-1-open").expect("ratings heading");
    assert_eq!(
        renamed["name"], "Nerve, Ratings with points to spend",
        "{renamed}"
    );
    assert!(
        renamed["states"]
            .as_array()
            .is_some_and(|states| states.iter().any(|state| state == "collapsed")),
        "{renamed}"
    );

    rt.set_viewport((900.0, 844.0), 1.0);
    rt.invalidate();
    settle(&mut rt);
    bring_into_view(&mut rt, "making-sections-1-open", 900.0, 844.0);
    let ([hx, _, hw, _], _) = rt
        .presented("making-sections-1-open")
        .expect("ratings heading drawn");
    let name = rt
        .elements()
        .into_iter()
        .find(|el| {
            el.text.as_deref() == Some("Nerve")
                && el.rect[0] >= hx - 0.5
                && el.rect[0] + el.rect[2] <= hx + hw + 0.5
        })
        .expect("renamed part title");
    let kind = rt
        .elements()
        .into_iter()
        .find(|el| el.text.as_deref() == Some("Ratings with points to spend"))
        .expect("kind beside the renamed title");
    assert!(
        name.rect[2] > 40.0,
        "the part name was squeezed to {} in a {hw}-wide heading",
        name.rect[2]
    );
    assert!(
        kind.rect[0] + kind.rect[2] <= hx + hw + 0.5,
        "kind {:?} overflows heading [{hx}, {hw}]",
        kind.rect
    );
    assert!(
        name.rect[0] + name.rect[2] <= kind.rect[0] + 1.0,
        "name {:?} overlaps kind {:?}",
        name.rect,
        kind.rect
    );
}

#[test]
fn an_unfinished_form_says_what_to_repair() {
    let mut rt = blank_book();
    press_key(&mut rt, "making-start");
    assert!(rt.find("making-faults").is_none());
    press_key(&mut rt, "making-add-rules");
    press_key(&mut rt, "making-sections-1-new");
    assert!(rt.find("making-faults").is_some(), "a rule needs its words");
    write(&mut rt, "making-sections-1-rules-0-says", "Choose a home.");
    assert!(rt.find("making-faults").is_none());
    press_key(&mut rt, "making-sections-1-remove");
    assert_eq!(plan(&rt)["sections"].as_array().map(Vec::len), Some(1));
}

/// The shipped forms open with every control, and drawing them changes nothing.
#[test]
fn the_shipped_games_open_in_the_editor_unchanged() {
    let mut rt = blank_book();
    let id = rt.state.book.clone().unwrap();
    let shelf = std::fs::read_dir(crate::hold::engine_root().join("rulesets")).unwrap();
    let shelf = shelf.map(|row| row.unwrap().path());
    for path in shelf.filter(|path| path.extension().is_some_and(|end| end == "json")) {
        let game = path.file_stem().unwrap().to_string_lossy().into_owned();
        let book: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let held = rt.state.books.iter_mut().find(|row| row.id == id).unwrap();
        held.creation = book["creation"].clone();
        let Some(parts) = book["creation"]["sections"].as_array().map(Vec::len) else {
            continue; // A rulebook with words only.
        };
        for at in 0..parts {
            rt.state
                .set_draft("@making-part", &format!("sections/{at}"));
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            let drawn = format!("making-sections-{at}-remove");
            assert!(rt.find(&drawn).is_some(), "{game} part {at}");
        }
        assert_eq!(plan(&rt), book["creation"]);
        assert!(rt.find("making-faults").is_none());
    }
}

/// Pictures for a person to look at.
#[test]
#[ignore = "writes pictures; run it by name with ENEDI_SHOT_DIR set"]
fn creation_editor_pictures() {
    let out = std::env::var("ENEDI_SHOT_DIR").unwrap();
    let mut rt = blank_book();
    write_form(&mut rt);
    for (part, name) in [(0, "questions"), (1, "ratings"), (2, "numbers")] {
        rt.state
            .set_draft("@making-part", &format!("sections/{part}"));
        for (width, height) in [(1200, 1300), (430, 1300)] {
            rt.set_viewport((width as f32, height as f32), 1.0);
            rt.invalidate();
            settle(&mut rt);
            paint_studio(&mut rt, width, height, &format!("{out}/{name}-{width}.png"));
        }
    }
}

/// A balance can open at a number the form works out, and says so when the
/// form stops giving it.
#[test]
fn a_balance_reads_a_number_the_form_gives() {
    let mut rt = blank_book();
    write_form(&mut rt);
    rt.state.show_engine_values();
    rt.state.inspector.set_open(false);
    rt.invalidate();
    settle(&mut rt);
    press_key(&mut rt, "values-tab-tracks");
    press_key(&mut rt, "value-create-resource");
    let doc = rt.state.mechanic("procedures").unwrap();
    let id = doc["resources"][0]["id"].as_str().unwrap().to_string();
    let book = rt.state.book.clone().unwrap();
    let at = format!("definition-{book}-resources-{id}");
    press_key(&mut rt, &format!("{at}-bind-entry-nerve-Calm"));
    let doc = rt.state.mechanic("procedures").unwrap();
    assert_eq!(doc["resources"][0]["sheet"], json!({"entry": "nerve.Calm"}));
    assert!(rt.find(&format!("{at}-sheet-missing")).is_none());
    press_key(&mut rt, &format!("{at}-bind-each-nerve"));
    let doc = rt.state.mechanic("procedures").unwrap();
    let row = &doc["resources"][0];
    assert_eq!(
        (&row["sheet"], &row["each"]),
        (&json!({"entry": "nerve"}), &json!(true))
    );
    assert!(rt.find(&format!("{at}-sheet-missing")).is_none());
    press_key(&mut rt, &format!("{at}-bind-entry-nerve-Calm"));
    let doc = rt.state.mechanic("procedures").unwrap();
    assert_eq!(doc["resources"][0]["each"], Value::Null);

    let held = rt.state.books.iter_mut().find(|row| row.id == book);
    held.unwrap().creation["sections"][1]["items"] = json!([]);
    rt.invalidate();
    settle(&mut rt);
    assert!(rt.find(&format!("{at}-sheet-missing")).is_some());
}
