//! Making a character at a table whose rulebook writes its own creation.
//!
//! The campaign keeps the plan it started with, so a later edit to the book
//! changes only games started afterwards. A seat chooses once: the character
//! the scenario wrote, one the book offers, or one built with the form.

use std::collections::BTreeSet;

use serde_json::{json, Value};

#[cfg(not(target_arch = "wasm32"))]
use crate::gm_desk::random_face;
use crate::{creation_party, creation_plan};

/// What a new campaign keeps of its rulebook's character creation.
pub fn seed(book: &Value) -> Value {
    let plan = &book["creation"];
    let written = plan["sections"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty());
    let plan = match written {
        true => plan.clone(),
        false => plain_plan(&book["character"]),
    };
    if plan.is_null() {
        return Value::Null;
    }
    let mut making = json!({"plan": plan, "name": book["name"],
        "cast": book.get("characters").cloned().unwrap_or(json!([]))});
    #[cfg(not(target_arch = "wasm32"))]
    if creation_party::keeps_dice(&making["plan"]) {
        let drawn = random_face(i64::from(i32::MAX));
        making["dice"] = json!(drawn.expect("the table needs an OS random source"));
    }
    making
}

/// The form for a book that sets out only its sheet: the numbers a character
/// has, how many points they may spend on them and how much they may carry.
fn plain_plan(sheet: &Value) -> Value {
    let whole = |value: &Value, unset: i64| value.as_i64().unwrap_or(unset);
    let items: Vec<Value> = sheet["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["type"].is_null() || row["type"] == "number")
        .filter(|row| !word(row, "id").is_empty())
        .map(|row| {
            let low = whole(&row["min"], 0);
            json!({"name": word(row, "id"), "min": low, "max": whole(&row["max"], low),
                "start": whole(&row["initial"], low)})
        })
        .collect();
    if items.is_empty() && !sheet["budget"].is_i64() && !sheet["loadout"].is_i64() {
        return Value::Null;
    }
    let mut sections = vec![
        json!({"id": "identity", "title": "Who they are", "kind": "fields",
        "fields": [{"key": "name", "label": "Name", "type": "text", "required": true}]}),
    ];
    if !items.is_empty() {
        let mut numbers = json!({"id": "numbers", "title": "Numbers", "kind": "ratings",
            "key": "fields", "items": items});
        if let Some(total) = sheet["budget"].as_i64() {
            // Spending less than all of it is allowed.
            numbers["budget"] = json!({"label": "Creation budget", "total": total, "spare": true});
        }
        sections.push(numbers);
    }
    for (key, title, least, most) in [
        ("traits", "Traits", 1, 6),
        ("drives", "Drives", 0, 3),
        ("gear", "Gear", 0, whole(&sheet["loadout"], 12)),
    ] {
        sections.push(
            json!({"id": key, "title": title, "kind": "list", "key": key,
            "min": least, "max": most}),
        );
    }
    json!({"version": creation_plan::VERSION, "title": "Character", "sections": sections})
}

fn word<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("").trim()
}

fn member<'a>(campaign: &'a Value, seat: &str) -> Option<&'a Value> {
    let party = campaign["scenario"]["party"].as_array()?;
    party
        .iter()
        .find(|row| row["id"] == seat || (row["id"].is_null() && row["name"] == seat))
}

fn chosen(campaign: &Value, seat: &str) -> bool {
    !campaign["progress"]["characters"][seat].is_null()
}

fn concept(sheet: &Value) -> &str {
    [
        "concept",
        "occupation",
        "class",
        "playbook",
        "clan",
        "heritage",
    ]
    .iter()
    .map(|key| word(sheet, key))
    .find(|text| !text.is_empty())
    .unwrap_or("")
}

/// The book's ready characters, each worked out by its own rules and by what
/// the others at the table have.
fn cast(campaign: &Value, seat: &str, plan: &Value) -> Vec<Value> {
    let making = &campaign["making"];
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for draft in making["cast"].as_array().into_iter().flatten() {
        let mut draft = draft.clone();
        let given = draft.as_object_mut().and_then(|row| row.remove("id"));
        let mut read = creation_plan::check(plan, &draft);
        // Its numbers are the author's, so there are no dice to keep to.
        creation_party::share(campaign, seat, plan, &mut read);
        let sheet = &read["sheet"];
        let mut id = given
            .as_ref()
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .unwrap_or("character")
            .to_string();
        while !seen.insert(id.clone()) {
            id.push_str("-2");
        }
        let name = if word(sheet, "name").is_empty() {
            id.as_str()
        } else {
            word(sheet, "name")
        };
        out.push(
            json!({"id": id, "name": name, "concept": concept(sheet), "sheet": sheet,
            "draft": draft, "issues": read["issues"], "budgets": read["budgets"]}),
        );
    }
    out
}

/// What a seat that has not chosen its character picks from, or nothing.
pub fn choice(campaign: &Value, seat: &str) -> Value {
    let making = &campaign["making"];
    let Some(row) = member(campaign, seat).filter(|_| making.is_object()) else {
        return Value::Null;
    };
    if chosen(campaign, seat) {
        return Value::Null;
    }
    let plan = creation_party::plan_for(campaign, seat);
    json!({
        "ruleset": campaign["ruleset"],
        "ruleset_name": making["name"],
        "schema": creation_plan::form(&plan, &json!({})),
        "premades": cast(campaign, seat, &plan),
        "written": {"name": row["name"], "concept": concept(row)},
        "draft": Value::Null,
    })
}

/// The sheet the scenario wrote for this seat, for the player who sits there.
pub fn written(campaign: &Value, seat: &str) -> Value {
    member(campaign, seat).cloned().unwrap_or(Value::Null)
}

/// Work out a draft as it stands. Nothing is kept: the page holds the draft.
#[cfg(not(target_arch = "wasm32"))]
pub fn check(campaign: &Value, seat: &str, body: &Value) -> Result<Value, String> {
    let plan = &creation_party::plan_for(campaign, seat);
    if !plan.is_object() {
        return Err("This game has no characters to make.".into());
    }
    if !body["sheet"].is_object() {
        return Err("a sheet is required".into());
    }
    let asked = word(body, "roll");
    let sheet = if asked.is_empty() {
        body["sheet"].clone()
    } else {
        let parts = plan["sections"].as_array().into_iter().flatten();
        let once = parts
            .clone()
            .any(|row| row["id"] == asked && row["once"] == true);
        match once {
            true => {
                let dice = creation_party::dice(campaign, seat, asked);
                creation_plan::roll(plan, &body["sheet"], asked, dice)?
            }
            false => creation_plan::roll(plan, &body["sheet"], asked, throw)?,
        }
    };
    let mut result = creation_plan::check(plan, &sheet);
    creation_party::judge(campaign, seat, plan, &sheet, &mut result);
    let mut form = creation_plan::form(plan, &sheet);
    creation_party::settle(campaign, seat, plan, &sheet, &mut form);
    result["form"] = form;
    Ok(
        json!({"rev": body["rev"].as_i64().unwrap_or(0), "rolled": !asked.is_empty(),
              "sheet": sheet, "result": result}),
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn throw(count: i64, sides: i64) -> i64 {
    (0..count)
        .map(|_| random_face(sides).expect("the table needs an OS random source"))
        .sum()
}

/// The seat takes its character. Its sheet replaces the one the scenario wrote.
pub fn choose(campaign: &mut Value, seat: &str, command: &Value) -> Result<(), String> {
    let making = campaign["making"].clone();
    let Some(row) = member(campaign, seat).filter(|_| making.is_object()) else {
        return Err("This game has no characters to make.".into());
    };
    if chosen(campaign, seat) {
        return Err("Your character is already chosen.".into());
    }
    let plan = creation_party::plan_for(campaign, seat);
    let mode = word(command, "mode");
    let sheet = match mode {
        "written" => row.clone(),
        "premade" => {
            let wanted = &command["premade"];
            let found = cast(campaign, seat, &plan)
                .into_iter()
                .find(|row| &row["id"] == wanted);
            let found = found.ok_or("This book has no such character.")?;
            ready(&found["issues"])?;
            found["sheet"].clone()
        }
        "build" => {
            let draft = &command["sheet"];
            let mut read = creation_plan::check(&plan, draft);
            creation_party::judge(campaign, seat, &plan, draft, &mut read);
            ready(&read["issues"])?;
            read["sheet"].clone()
        }
        _ => return Err("Choose a character first.".into()),
    };
    let mut sheet = sheet;
    sheet["id"] = json!(seat);
    if word(&sheet, "name").is_empty() {
        sheet["name"] = row["name"].clone();
    }
    // What the scenario gives whoever sits here stays with the seat.
    for key in ["inventory", "portrait", "location", "hp"] {
        if sheet[key].is_null() && !row[key].is_null() {
            sheet[key] = row[key].clone();
        }
    }
    forget_numbers(campaign, seat);
    let party = campaign["scenario"]["party"].as_array_mut();
    for held in party.into_iter().flatten() {
        if held["id"] == seat || (held["id"].is_null() && held["name"] == seat) {
            *held = sheet.clone();
        }
    }
    if !campaign["progress"]["characters"].is_object() {
        campaign["progress"]["characters"] = json!({});
    }
    campaign["progress"]["characters"][seat] = json!(mode);
    Ok(())
}

fn ready(issues: &Value) -> Result<(), String> {
    match issues.as_array().and_then(|rows| rows.first()) {
        Some(first) => Err(first
            .as_str()
            .unwrap_or("Finish the character first.")
            .into()),
        None => Ok(()),
    }
}

/// Numbers the table had read from the old sheet are read again from the new one.
fn forget_numbers(campaign: &mut Value, seat: &str) {
    let document = match &campaign["session"]["document"] {
        Value::Null => &campaign["document"],
        held => held,
    };
    let bound: Vec<String> = document["resources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| !row["sheet"].is_null())
        .map(|row| crate::offers::py_key(&[json!(seat), row["id"].clone()]))
        .collect();
    let held = if crate::session_host::begun(campaign).is_some() {
        "/session/values"
    } else {
        "/values"
    };
    let values = campaign.pointer_mut(held).and_then(Value::as_object_mut);
    if let Some(values) = values {
        values.retain(|key, _| !bound.contains(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn campaign() -> Value {
        let book = json!({"name": "Tide", "characters": [{"id": "mara", "name": "Mara", "arms": {"Oar": 2}}],
            "creation": {"version": 1, "title": "A sailor", "starts": {}, "sections": [
                {"id": "who", "title": "Who", "kind": "fields", "fields": [
                    {"key": "name", "label": "Name", "type": "text", "required": true}]},
                {"id": "arms", "title": "Arms", "kind": "ratings", "key": "arms",
                 "items": [{"name": "Oar", "min": 0, "max": 3}],
                 "budget": {"label": "Arms", "total": 2}}]}});
        json!({"making": seed(&book), "ruleset": "tide", "progress": {},
            "document": {"resources": [{"id": "oar", "sheet": {"entry": "arms.Oar"}}, {"id": "luck"}]},
            "values": {crate::offers::py_key(&[json!("ada"), json!("oar")]): 1,
                       crate::offers::py_key(&[json!("ada"), json!("luck")]): 1},
            "scenario": {"party": [{"id": "ada", "name": "Ada", "inventory": ["rope"]},
                                   {"id": "bo", "name": "Bo"}]}})
    }

    #[test]
    fn a_seat_builds_one_character_and_keeps_it() {
        let mut table = campaign();
        assert_eq!(choice(&table, "ada")["premades"][0]["name"], "Mara");
        assert!(choice(&table, "nobody").is_null());
        let build = |sheet: Value| json!({"mode": "build", "sheet": sheet});
        let before = table.clone();
        assert!(choose(&mut table, "ada", &build(json!({"arms": {"Oar": 2}}))).is_err());
        assert!(choose(
            &mut table,
            "ada",
            &json!({"mode": "premade", "premade": "gone"})
        )
        .is_err());
        assert_eq!(table, before, "a refused choice changes nothing");
        let whole = json!({"name": "Isa", "arms": {"Oar": 2}});
        choose(&mut table, "ada", &build(whole.clone())).unwrap();
        let sheet = &table["scenario"]["party"][0];
        assert_eq!(
            (&sheet["name"], &sheet["id"]),
            (&json!("Isa"), &json!("ada"))
        );
        assert_eq!(sheet["inventory"], json!(["rope"]));
        assert_eq!(
            table["values"].as_object().unwrap().len(),
            1,
            "the oar is read again"
        );
        assert!(choice(&table, "ada").is_null());
        assert!(choose(&mut table, "ada", &build(whole)).is_err());
        choose(
            &mut table,
            "bo",
            &json!({"mode": "premade", "premade": "mara"}),
        )
        .unwrap();
        assert_eq!(table["scenario"]["party"][1]["name"], "Mara");
    }

    #[test]
    fn a_book_with_only_a_sheet_holds_a_character_to_its_limits() {
        let mut table = campaign();
        table["making"] = seed(&json!({"name": "Field", "character": {
            "budget": 5, "loadout": 2, "fields": [
                {"id": "nerve", "type": "number", "min": 0, "max": 6, "initial": 1},
                {"id": "reach", "type": "number", "min": 0, "max": 6}]}}));
        let build = |nerve: i64, gear: &[&str]| {
            json!({"mode": "build", "sheet": {"name": "Isa", "traits": ["Steady"],
                "fields": {"nerve": nerve, "reach": 2}, "gear": gear}})
        };
        let over = choose(&mut table, "ada", &build(4, &[]));
        assert_eq!(over, Err("Creation budget: 6 spent of 5.".into()));
        assert!(choose(&mut table, "ada", &build(9, &[])).is_err());
        assert!(choose(&mut table, "ada", &build(3, &["a", "b", "c"])).is_err());
        choose(&mut table, "ada", &build(3, &["a", "b"])).unwrap();
        let fields = &table["scenario"]["party"][0]["fields"];
        assert_eq!(fields, &json!({"nerve": 3, "reach": 2}));
        assert!(seed(&json!({"character": {"fields": []}})).is_null());
    }

    #[test]
    fn a_book_with_no_plan_offers_no_choice() {
        assert!(seed(&json!({"creation": {"skill_points": 4}})).is_null());
        let mut table = campaign();
        table["making"] = Value::Null;
        assert!(choice(&table, "ada").is_null());
        assert!(check(&table, "ada", &json!({"sheet": {}})).is_err());
    }
}
