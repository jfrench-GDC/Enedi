//! Going back to an earlier moment: who asks, who still has to answer, and the
//! moments the table keeps. The rules decide what this seat may do.
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Kit};
use serde_json::{Value, json};

use crate::model::Studio;
use crate::shell;

fn words<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or("")
}

fn say(s: &mut Studio, does: &str, moment: Option<&str>) {
    let mut body = json!({"type": "rewind", "do": does});
    if let Some(id) = moment {
        body["moment"] = json!(id);
    }
    s.desk_going_back = false;
    s.desk_act("/api/act", body);
}

fn press(
    k: &Kit,
    label: &str,
    key: String,
    off: bool,
    main: bool,
    act: impl Fn(&mut Studio) + 'static,
) -> El {
    let mut button = Button::new(label.to_string()).disabled(off).on_press(act);
    if !main {
        button = button.variant(ButtonVariant::Outline);
    }
    button.build(k).key(key)
}

/// What the table is asked, and what this seat can answer.
fn question(k: &Kit, ask: &Value, off: bool) -> El {
    let by = words(ask, "by");
    let by = by.replacen("the host", "The host", 1);
    let waits: Vec<&str> = ask["waits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(
            shell::stack_title(
                k,
                &format!("{by} asks to go back to: {}", words(ask, "label")),
            )
            .key("back-asks"),
        )
        .child(shell::prose(
            k,
            &format!("Waiting for {}.", waits.join(", ")),
        ));
    let mut line = row().w_full().gap(8.0).flex_wrap();
    if ask["mine"] == true {
        line = line
            .child(press(k, "Go back", "back-agree".into(), off, true, |s| {
                say(s, "agree", None)
            }))
            .child(press(
                k,
                "Stay here",
                "back-refuse".into(),
                off,
                false,
                |s| say(s, "refuse", None),
            ));
    } else if ask["ends"] == true {
        line = line.child(press(
            k,
            "Do not go back after all",
            "back-end".into(),
            off,
            false,
            |s| say(s, "refuse", None),
        ));
    } else {
        return body;
    }
    body = body.child(line);
    body
}

/// Going back at the play table, or nothing for a game that does not.
pub fn panel(s: &Studio, k: &Kit, state: &Value, preview: bool) -> Option<El> {
    let back = &state["rewind"];
    let list = back["list"].as_array()?;
    let off = preview || crate::table::busy();
    if back["ask"].is_object() {
        return Some(question(k, &back["ask"], off));
    }
    if list.is_empty() {
        return None;
    }
    let open = s.desk_going_back;
    let label = if open {
        "Stay here"
    } else {
        "Go back to an earlier moment"
    };
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .key("going-back")
        .child(press(k, label, "back-list".into(), off, false, move |s| {
            s.desk_going_back = !open
        }));
    if !open {
        return Some(body);
    }
    body = body.child(shell::kicker(k, "Go back to"));
    for row in list.iter().rev() {
        let id = words(row, "id").to_string();
        let shut = row["shut"] == true;
        let key = format!("back-to-{id}");
        body = body.child(press(
            k,
            words(row, "label"),
            key,
            off || shut,
            true,
            move |s| say(s, "ask", Some(&id)),
        ));
    }
    if list.iter().any(|row| row["shut"] == true) {
        body = body.child(shell::prose(
            k,
            "The grey ones are closed. Something was shown since then that nobody can forget.",
        ));
    }
    Some(body)
}
