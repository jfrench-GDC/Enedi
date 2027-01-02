//! One screen for several players.
//!
//! A player hands the screen on from their panel. Everything of theirs leaves it at
//! once: the view of the table, half-made answers and typed words. Until the next
//! player says that they are there, the screen shows only their name.
use crate::model::DeskFace;
use crate::{Studio, paper, shell};
use rune::*;
use rune_kit::*;
use serde_json::{Value, json};

/// Whose turn at the screen it is, once it has been handed on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hand {
    /// The next player's seat and name.
    pub to: Option<(String, String)>,
    /// They said that they have the screen now.
    pub here: bool,
    /// The seats to choose from when theirs could not be had.
    pub instead: Vec<(String, String)>,
}

/// A browser page that is loaded again in between stays covered.
#[cfg(target_arch = "wasm32")]
const KEY: &str = "com.dungeonmaster.studio.hand";

impl Hand {
    /// The hand as an earlier visit to this page left it.
    pub fn left() -> Hand {
        #[cfg(target_arch = "wasm32")]
        if let Some((id, name)) = crate::net::stored(KEY)
            .as_deref()
            .and_then(|kept| kept.split_once('\n'))
        {
            return Hand {
                to: Some((id.to_owned(), name.to_owned())),
                ..Hand::default()
            };
        }
        Hand::default()
    }

    fn keep(&self) {
        #[cfg(target_arch = "wasm32")]
        {
            let kept =
                (self.to.as_ref().filter(|_| !self.here)).map(|(id, name)| format!("{id}\n{name}"));
            let _ = crate::net::store(KEY, kept.as_deref());
        }
    }
}

/// Drafts that belong to whoever made them.
const PRIVATE: [&str; 2] = ["@pick:", "@authored-words:"];

/// Whether one person runs this table and plays any seat of it.
fn alone(s: &Studio) -> bool {
    s.desk.as_ref().is_some_and(|desk| !desk.is_guest())
        && s.table.company == Some(crate::model::Company::Solo)
}

/// The seats that can be played on this screen besides the one shown.
fn others(s: &Studio, state: &Value) -> Vec<(String, String)> {
    let alone = alone(s);
    (state["places"].as_array().into_iter().flatten())
        .filter(|seat| seat["id"] != state["seat"] && (seat["open"] == true || alone))
        .filter_map(named)
        .collect()
}

fn named(seat: &Value) -> Option<(String, String)> {
    let id = seat["id"].as_str()?;
    Some((
        id.to_owned(),
        seat["name"].as_str().unwrap_or(id).to_owned(),
    ))
}

/// Whether a view that arrived may be kept. Until the next player says that they have
/// the screen nothing of the table is, and after that only their own seat's view.
pub fn shows(s: &mut Studio, state: &Value) -> bool {
    let Some((id, _)) = s
        .hand
        .to
        .as_ref()
        .filter(|_| s.desk_face == DeskFace::Player)
    else {
        return true;
    };
    if !s.hand.here {
        return false;
    }
    if state["seat"] == id.as_str() || state["seated"] == false {
        s.hand = Hand::default();
        return true;
    }
    let own = state["seat"].as_str().unwrap_or("").to_owned();
    s.hand.instead = (state["places"].as_array().into_iter().flatten())
        .filter(|seat| seat["open"] == true || seat["id"] == own.as_str())
        .filter_map(named)
        .collect();
    false
}

/// Take everything that belongs to this player off the screen and ask for the next.
pub fn pass(s: &mut Studio, id: &str, name: &str) {
    if crate::table::busy() {
        return;
    }
    s.drafts
        .retain(|key, _| !PRIVATE.iter().any(|part| key.starts_with(part)));
    s.rules_numbers
        .retain(|key, _| !PRIVATE.iter().any(|part| key.starts_with(part)));
    s.desk_line = TextEdit::new("");
    s.desk_pack_find = TextEdit::new("");
    for words in [
        &mut s.status,
        &mut s.desk_voice_note,
        &mut s.desk_tab,
        &mut s.desk_journal,
        &mut s.desk_type_key,
    ] {
        words.clear();
    }
    s.desk_story = "narrative".into();
    s.desk_open.clear();
    s.desk_seen.clear();
    s.desk_typed_primed = false;
    s.desk_reaction = None;
    s.desk_ability = None;
    s.desk_recording = None;
    s.desk_transcription = None;
    s.desk_live = None;
    s.desk_theater_seen = [None, None];
    s.theater_dice_until = None;
    s.rail_snap = None;
    s.rail_pulse.clear();
    s.rail_ack.clear();
    s.table_state = None;
    s.hand = Hand {
        to: Some((id.to_owned(), name.to_owned())),
        ..Hand::default()
    };
    s.hand.keep();
    let resume = alone(s);
    s.desk_act("/api/seats/claim", json!({"seat": id, "resume": resume}));
}

/// The next player has the screen: ask the table for their view.
fn arrive(s: &mut Studio) {
    s.hand.here = true;
    s.hand.keep();
    s.refresh_desk();
}

/// What is shown instead of the table while the screen changes hands.
pub fn cover(s: &Studio, k: &Kit) -> Option<El> {
    let (_, name) = s.hand.to.as_ref()?;
    if s.desk_face != DeskFace::Player {
        return None;
    }
    let page = col()
        .key("desk-cover")
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .gap(14.0)
        .padding(24.0);
    if !s.hand.here {
        return Some(
            page.child(shell::stack_title(k, &format!("Give the screen to {name}")))
                .child(shell::prose(
                    k,
                    "The table stays hidden until they have it. A time limit keeps running.",
                ))
                .child(
                    Button::new(format!("I am {name}"))
                        .variant(ButtonVariant::Submit)
                        .on_press(arrive)
                        .build(k)
                        .press_on_return()
                        .key("desk-cover-here"),
                ),
        );
    }
    if s.hand.instead.is_empty() {
        return Some(page.child(shell::prose(k, &format!("Opening the table for {name}."))));
    }
    let why = format!("The table did not give this screen {name}'s seat. Who plays here now?");
    let choices = s.hand.instead.iter().map(|(id, name)| {
        let (id, name) = (id.clone(), name.clone());
        let key = format!("desk-cover-{id}");
        Button::new(name.clone())
            .variant(ButtonVariant::Outline)
            .disabled(crate::table::busy())
            .on_press(move |s: &mut Studio| pass(s, &id, &name))
            .build(k)
            .press_on_return()
            .key(key)
    });
    Some(
        page.child(shell::prose(k, &why))
            .child(row().gap(6.0).flex_wrap().children(choices)),
    )
}

/// The buttons that hand the screen on, when more than one seat is played here.
pub fn panel(s: &Studio, k: &Kit, state: &Value) -> Option<El> {
    let others = others(s, state);
    if others.is_empty() {
        return None;
    }
    let mut line = row().w_full().gap(6.0).flex_wrap();
    for (id, name) in others {
        let key = format!("desk-pass-{id}");
        line = line.child(
            Button::new(name.clone())
                .variant(ButtonVariant::Outline)
                .disabled(crate::table::busy())
                .on_press(move |s: &mut Studio| pass(s, &id, &name))
                .build(k)
                .press_on_return()
                .key(key),
        );
    }
    Some(
        col()
            .key("desk-pass")
            .w_full()
            .gap(4.0)
            .child(shell::kicker(k, "Hand the screen to"))
            .child(line)
            .child(paper::hairline()),
    )
}
