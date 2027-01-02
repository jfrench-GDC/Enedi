//! A new ruleset that starts as the author's own copy of a shipped game.
use super::*;
use serde_json::json;

fn press_key(rt: &mut Runtime<Studio>, key: &str) {
    click(rt, key);
    settle(rt);
}

#[test]
fn every_shipped_game_can_be_copied_renamed_tried_and_saved() {
    let mut shelf = studio();
    shelf.state.show_my_rules();
    let games: Vec<model::Book> = shelf.state.starting_books().cloned().collect();
    assert!(games.len() >= 24, "{}", games.len());
    for game in games {
        let mut rt = studio();
        rt.state.ask_new_ruleset();
        rt.state.draft_name = rune::TextEdit::new("Night Watch");
        rt.invalidate();
        settle(&mut rt);
        press_key(&mut rt, &format!("start-from-{}", game.id));
        press_key(&mut rt, "write-ruleset");
        let book = rt.state.open_book_doc().expect("the copy opens").clone();
        assert_eq!((book.id.as_str(), book.built_in), ("night-watch", false));
        assert_eq!(book.forked_from, game.id);
        assert!(book.older_family().is_empty(), "{}", game.id);
        match crate::compiler_status::view(&rt.state) {
            crate::compiler_status::CompilerView::Ready { .. } => {}
            other => panic!("{} does not compile as a copy: {other:?}", game.id),
        }

        // The copy opens on its Overview, and Actions is the first part listed.
        press_key(&mut rt, "build-step-0");
        // Its first action opens in the editor, takes a new name and can be tried.
        let first = &game.mechanics["procedures"]["procedures"][0];
        press_key(
            &mut rt,
            &format!("procedure-{}", first["id"].as_str().unwrap()),
        );
        rt.state.set_draft("@engine.label", "Keep watch");
        press_key(&mut rt, "procedure-rename");
        assert!(
            rt.find("native-run").is_some(),
            "{} cannot be tried",
            game.id
        );
        // An action may have a reason to refuse here, so any one that runs will do.
        let actions = game.mechanics["procedures"]["procedures"]
            .as_array()
            .unwrap();
        let mut said = Vec::new();
        let mut tried = false;
        for action in actions {
            let id = action["id"].as_str().unwrap();
            rt.state.open_named_procedure(id);
            rt.invalidate();
            settle(&mut rt);
            press_key(&mut rt, "native-run");
            let key = format!("@try.night-watch.{id}.native");
            let kept: serde_json::Value =
                serde_json::from_str(&rt.state.drafts[&key].text).unwrap();
            let text = kept["message"].as_str().unwrap().to_string();
            tried |= ["Ran · completed", "Waiting ·", "Passed ·", "Failed ·"]
                .iter()
                .any(|start| text.contains(start));
            said.push(text);
            if tried {
                break;
            }
        }
        assert!(tried, "{} was not tried: {said:?}", game.id);

        // Saved, it publishes with the new name. The shipped game keeps its own.
        let shipped = rt.state.books.iter().find(|book| book.id == game.id);
        assert!(
            shipped.unwrap().mechanics["procedures"] == game.mechanics["procedures"],
            "{} was changed by its copy",
            game.id
        );
        let edited = rt.state.open_book_doc().unwrap().clone();
        let shelf = std::env::temp_dir().join(format!("studio-copies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&shelf);
        std::fs::create_dir(&shelf).unwrap();
        let source = crate::hold::rulesets_dir().join(format!("{}.json", game.id));
        std::fs::copy(source, shelf.join(format!("{}.json", game.id))).unwrap();
        let books = crate::rules_catalog::in_overlay(&shelf, || {
            crate::catalog::save_rules(&edited, false)
                .unwrap_or_else(|why| panic!("{} was not saved: {why}", game.id));
            crate::catalog::rules().1
        });
        std::fs::remove_dir_all(&shelf).unwrap();
        let kept = books.iter().find(|book| book.id == "night-watch").unwrap();
        let mut wanted = game.mechanics["procedures"].clone();
        wanted["procedures"][0]["label"] = json!("Keep watch");
        assert_eq!(
            kept.mechanics["procedures"]["procedures"], wanted["procedures"],
            "{}",
            game.id
        );
        rt.state.books = books;
        match crate::compiler_status::view(&rt.state) {
            crate::compiler_status::CompilerView::Ready { .. } => {}
            other => panic!("{} does not compile once saved: {other:?}", game.id),
        }
    }
}

/// Every kind of step the shipped games use opens in the editor, one of each shape.
#[test]
fn every_step_of_a_shipped_game_opens_in_the_editor() {
    let mut rt = studio();
    let mut seen = std::collections::BTreeSet::new();
    let games: Vec<model::Book> = rt.state.starting_books().cloned().collect();
    for game in games {
        rt.state.open_rules_book(&game.id);
        rt.state.show_design(model::DesignTool::Engine);
        let actions = game.mechanics["procedures"]["procedures"].as_array();
        for action in actions.unwrap() {
            let steps = action["steps"].as_array().unwrap();
            let fresh: Vec<usize> = (0..steps.len())
                .filter(|index| {
                    let fields: Vec<&String> = steps[*index].as_object().unwrap().keys().collect();
                    seen.insert(format!("{} {fields:?}", steps[*index]["op"]))
                })
                .collect();
            if fresh.is_empty() {
                continue;
            }
            let id = action["id"].as_str().unwrap();
            rt.state.open_named_procedure(id);
            rt.invalidate();
            settle(&mut rt);
            for step in fresh {
                let key = format!("engine-step-{step}");
                assert!(rt.find(&key).is_some(), "{} {id} has no {key}", game.id);
                click(&mut rt, &key);
                settle(&mut rt);
            }
        }
    }
}

/// What a shipped game cannot use is not offered while its adventure is written.
#[test]
fn an_adventure_shows_only_the_fields_its_rulebook_reads() {
    let mut rt = studio();
    rt.state.open_scenario_board("ember-hollow");
    let person = rt.state.open_scenario().unwrap().people[0].id.clone();
    rt.state.select_person(&person);
    rt.invalidate();
    settle(&mut rt);
    assert!(rt.find("inspector-tab-Story").is_some());
    assert!(rt.find("inspector-tab-Lines").is_none());
    assert!(rt.find("inspect-rules-hint").is_some());

    let mut rt = studio();
    rt.state.books_before_steps();
    rt.state.open_scenario_board("ember-hollow");
    rt.state.select_person(&person);
    rt.invalidate();
    settle(&mut rt);
    assert!(rt.find("inspector-tab-Lines").is_some());
    assert!(rt.find("inspect-rules-hint").is_none());
}
