//! The Card parts page: cards whose sides each do something, and lines that cards move
//! along.
//!
//! One press makes the action that uses two cards together, or a line with the actions
//! that put a card in it and move it on. Everything can be changed here or in the action.
use super::groups::add_action;
use super::*;

const PAIR: &str = "Use two cards together";

fn add_pair(s: &mut Studio) {
    change(s, |doc| {
        let hand = pile(doc, "personal", "owner", "Hand", &[]);
        let used = pile(doc, "personal", "public", "Used cards", &[]);
        let steps = json!([
            {"op": "select", "as": "cards", "prompt": "Which two cards?",
                "from": format!("zone.{hand}"), "least": {"lit": 2}, "most": {"lit": 2}},
            {"op": "perform", "cards": {"picked": "cards"}, "from": hand, "to": used,
                "prompt": "Which card first, and which part of it?", "differ": true},
        ]);
        add_action(doc, &crate::model::slug(PAIR), PAIR, steps);
    });
}

fn add_line(s: &mut Studio) {
    change(s, |doc| {
        let held: Vec<Value> = rows_of(&doc["offers"]).cloned().collect();
        let taken: Vec<String> = (held.iter())
            .filter_map(|row| row["pile"].as_str().map(str::to_string))
            .collect();
        let hand = pile(doc, "personal", "owner", "Hand", &[]);
        let line = pile(doc, "personal", "public", "Line", &taken);
        let name = pile_name(doc, &line).to_string();
        let id = fresh(&held, "line");
        let row = json!({"id": id, "label": name, "pile": line, "size": 4, "stay": true,
            "out": hand});
        add_to(doc, "offers", row);
        let steps = json!([
            {"op": "choice", "as": "card", "type": "card", "prompt": "Which card?",
                "options": [{"id": "any", "each": format!("zone.{hand}")}]},
            {"op": "slide", "of": id, "card": {"ref": "card"}, "from": hand, "at": {"lit": 1}},
        ]);
        let label = format!("Put a card in {name}");
        add_action(doc, &crate::model::slug(&label), &label, steps);
        let label = format!("Move {name} on");
        let steps = json!([{"op": "slide", "of": id, "by": {"lit": 1}}]);
        add_action(doc, &crate::model::slug(&label), &label, steps);
    });
}

/// Take out a line with the actions that move cards along it.
fn remove(s: &mut Studio, at: usize) {
    change(s, |doc| {
        let Some(rows) = doc["offers"].as_array_mut().filter(|rows| at < rows.len()) else {
            return;
        };
        let gone = rows.remove(at);
        if let (true, Some(doc)) = (rows.is_empty(), doc.as_object_mut()) {
            doc.remove("offers");
        }
        ties::drop_actions(doc, |step| {
            step["op"] == "slide" && step["of"] == gone["id"]
        });
    });
}

/// Whether an offer is a line that only actions fill.
pub(super) fn is_line(row: &Value) -> bool {
    row["stay"] == true && row["from"].is_null()
}

fn line(s: &Studio, k: &Kit, doc: &Value, row: &Value, at: usize) -> El {
    let path = format!("offers/{at}");
    let to = |key: &str| format!("{path}/{key}");
    let name = row["label"].as_str().unwrap_or("Line");
    let size = to("size");
    let open = piles(doc, |row| row["visibility"] == "public");
    let others = piles(doc, |pile| pile["id"] != row["pile"]);
    pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &to("label"), "Name", name))
        .child(one_of(
            k,
            to("pile"),
            "Its cards lie in",
            &open,
            &row["pile"],
            "Add a pile that everyone can see on the Cards tab.",
        ))
        .child(pickers::number(
            k,
            s,
            &key_of(&size),
            "Places",
            row["size"].as_i64().unwrap_or(1),
            1..=60,
            move |s, n| write(s, &size, Some(json!(n))),
        ))
        .child(one_of(
            k,
            to("out"),
            "Cards pushed past the end go to",
            &others,
            &row["out"],
            "Add another pile on the Cards tab.",
        ))
        .child(press(
            k,
            &format!("Remove {name}"),
            format!("{}-remove", key_of(&path)),
            false,
            move |s| remove(s, at),
        ))
}

/// A new action that only a card's part plays, ready to be given steps.
fn add_does(s: &mut Studio, path: &str, label: &str) {
    change(s, |doc| {
        let held: Vec<Value> = rows_of(&doc["procedures"]).cloned().collect();
        let id = fresh(&held, &crate::model::slug(label));
        let own = rows_of(&doc["resources"])
            .next()
            .map(|row| row["id"].clone());
        let steps: Vec<Value> = own
            .map(|id| json!({"op": "adjust", "resource": id, "amount": {"lit": 1}}))
            .into_iter()
            .collect();
        add_to(
            doc,
            "procedures",
            json!({"id": id, "label": label, "player_action": false, "steps": steps}),
        );
        let steps: Vec<&str> = path.split('/').collect();
        put(doc, &steps, Some(json!(id)));
    });
}

/// What using one side of a card does, and where the card goes after that.
pub(super) fn does(k: &Kit, doc: &Value, side: &Value, path: &str) -> El {
    let label = side["label"].as_str().unwrap_or("Side").to_string();
    let uses = |row: &&Value| !rows_of(&row["steps"]).any(|step| step["op"] == "perform");
    let mut actions = vec![(String::new(), "Nothing".to_string())];
    actions.extend(rows_of(&doc["procedures"]).filter(uses).map(|row| {
        let id = row["id"].as_str().unwrap_or("").to_string();
        let name = row["label"].as_str().unwrap_or(&id).to_string();
        (id, name)
    }));
    let mut to = vec![(String::new(), "Where the action says".to_string())];
    to.extend(piles(doc, |_| true));
    let pick = |key: &str, text: &str, list: &[(String, String)]| {
        let (at, now) = (format!("{path}/{key}"), side[key].as_str().unwrap_or(""));
        chips(
            k,
            &at.clone(),
            text,
            list,
            &[now.to_string()],
            "",
            move |s, id| write(s, &at, (!id.is_empty()).then(|| json!(id))),
        )
    };
    let at = format!("{path}/does");
    col()
        .w_full()
        .gap(8.0)
        .child(pick("does", "Using this side does", &actions))
        .child(press(
            k,
            &format!("New action for {label}"),
            format!("{}-new", key_of(&at)),
            false,
            move |s| add_does(s, &at, &label),
        ))
        .child(pick("to", "The card then goes to", &to))
}

pub(crate) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let body = col().w_full().min_w(0.0).gap(12.0);
    if rows_of(&doc["cards"]).next().is_none() {
        return body
            .child(paper::support(
                k,
                "A card can have sides that each do something else. Make the cards first, or add your own on the Cards tab.",
            ))
            .child(maker(s, k));
    }
    let mut body = body
        .child(
            pickers::card(k, PAIR, "play-parts-pair-card")
                .child(paper::support(
                    k,
                    "A player picks two cards, uses a part of one and then another part of the other. Say below what each side does.",
                ))
                .child(press(
                    k,
                    &format!("Add: {PAIR}"),
                    "play-parts-pair",
                    false,
                    add_pair,
                )),
        )
        .child(ties::sides(s, k, doc, true))
        .child(
            pickers::card(k, "A line of places", "play-parts-line-card")
                .child(paper::support(
                    k,
                    "A card goes in at the first place and pushes the others on. What drops off the end comes back to the hand.",
                ))
                .child(press(
                    k,
                    "Add: A line of places",
                    "play-parts-line",
                    false,
                    add_line,
                )),
        );
    for (at, row) in rows_of(&doc["offers"]).enumerate() {
        if is_line(row) {
            body = body.child(line(s, k, doc, row, at));
        }
    }
    body
}
