//! The clock of an open question, as the play table shows it.
//!
//! The host says how much time is left each time the screen asks for news. In
//! between, the seconds are counted here, so that the line moves. Only the host
//! decides when the time is over.
use std::cell::RefCell;

use rune::{El, col, el, row};
use rune_kit::Kit;
use serde_json::{Value, json};

use crate::model::{DeskFace, Studio};
use crate::parts::{self, Rank, Type};
use crate::shell;

thread_local! {
    /// The clock that the host told last, and when this screen first had it.
    static TOLD: RefCell<Option<(Value, web_time::Instant)>> = const { RefCell::new(None) };
}

/// What is left on a clock now, in milliseconds.
fn left(timer: &Value) -> i64 {
    let told = timer["left"].as_i64().unwrap_or(0);
    if !timer["stopped"].is_null() {
        return told;
    }
    TOLD.with_borrow_mut(|held| {
        if held.as_ref().is_none_or(|(known, _)| known != timer) {
            *held = Some((timer.clone(), web_time::Instant::now()));
        }
        let since = held.as_ref().map_or(0, |(_, at)| at.elapsed().as_millis());
        (told - since as i64).max(0)
    })
}

/// Whether the line on the screen has to move before the next news.
pub fn runs(s: &Studio) -> bool {
    let timer = s
        .table_state
        .as_ref()
        .map(|state| &state["authored"]["timer"]);
    timer.is_some_and(|timer| timer.is_object() && timer["stopped"].is_null())
}

fn says(timer: &Value, left: i64) -> String {
    let seconds = enedi_core::timers::seconds(left);
    let time = match seconds {
        1 => "1 second".to_string(),
        0..120 => format!("{seconds} seconds"),
        _ => format!("{}:{:02} minutes", seconds / 60, seconds % 60),
    };
    let own = timer["own"] == true;
    match timer["stopped"].as_str() {
        Some("held") => format!("The clock is stopped with {time} left."),
        Some(_) => format!("The clock waits for a player who is away, with {time} left."),
        None if left == 0 => "Time is up.".into(),
        None if own => format!("You have {time} left to answer."),
        None => format!("{time} left for the others to answer."),
    }
}

/// The bar's colour. Oxblood is too dark to read on ink.
fn accent(k: &Kit) -> rune::Color {
    if k.dark {
        shell::dark_kicker()
    } else {
        shell::brass()
    }
}

/// The line above the answers, with a button for whoever may stop the clock.
pub fn line(k: &Kit, authored: &Value, preview: bool) -> Option<El> {
    let timer = authored.get("timer").filter(|timer| timer.is_object())?;
    let left = left(timer);
    let says = says(timer, left);
    let of = timer["of"].as_i64().unwrap_or(0).max(1);
    let share = (left as f32 / of as f32).clamp(0.0, 1.0);
    let bar = row()
        .w_full()
        .h(4.0)
        .radius(2.0)
        .fill(parts::line(k))
        .child(el().h_full().grow(share.max(0.001)).fill(accent(k)))
        .child(el().h_full().grow((1.0 - share).max(0.001)));
    let mut column = col().w_full().gap(6.0).key("answer-clock").child(
        col()
            .w_full()
            .gap(4.0)
            .key("answer-clock-says")
            .role("timer")
            .label(says.clone())
            .child(parts::words(k, Type::Body, &says))
            .child(bar),
    );
    let button = match (timer["can_go"] == true, timer["can_hold"] == true) {
        (true, _) => Some(("go", "Let the clock run")),
        (_, true) => Some(("hold", "Stop the clock")),
        _ => None,
    };
    if let Some((does, label)) = button {
        let key = format!("answer-clock-{does}");
        let busy = preview || crate::table::busy();
        column = column.child(row().child(parts::button_gated(
            k,
            Rank::Normal,
            label,
            key,
            !busy,
            move |s: &mut Studio| {
                let path = match s.desk_face {
                    DeskFace::Gm => "/api/gm/act",
                    _ => "/api/act",
                };
                s.status.clear();
                s.desk_act(path, json!({"type": "clock", "do": does}));
            },
        )));
    }
    Some(column)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_says_whose_time_it_is_and_why_it_stands_still() {
        let clock =
            |stopped: Value, own: bool| json!({"left": 12_400, "stopped": stopped, "own": own});
        let said = |stopped: Value, own: bool, left: i64| says(&clock(stopped, own), left);
        assert_eq!(
            said(Value::Null, true, 12_400),
            "You have 13 seconds left to answer."
        );
        assert_eq!(
            said(Value::Null, true, 900),
            "You have 1 second left to answer."
        );
        assert_eq!(
            said(Value::Null, false, 125_000),
            "2:05 minutes left for the others to answer."
        );
        assert_eq!(said(Value::Null, true, 0), "Time is up.");
        assert!(said(json!("away"), false, 5_000).contains("a player who is away"));
        assert!(said(json!("held"), true, 5_000).contains("is stopped"));
        // A clock that stands still is not counted down between the news.
        assert_eq!(left(&clock(json!("held"), true)), 12_400);
        assert!(left(&clock(Value::Null, true)) <= 12_400);
    }
}
