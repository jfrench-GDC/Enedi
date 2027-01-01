//! A player stops the GM's reply while the model is still thinking.

use crate::desk::{self, JOIN};
use enedi_browser::{keys, scratch, until, Kind, Page, Query, Table};
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};

const SCENARIO: &str = "
id: harbour
title: The Harbour
ruleset: harbour-rules
starting_location: quay
locations:
- {id: quay, name: The Quay, description: Wet boards., exits: []}
party: [{id: ada, name: Ada}]
procedures:
- id: wait
  steps: [{op: emit, event: waited, for: narrative}]
";

/// Stands in for the language model, and holds every reply until the test lets it speak.
struct Model {
    url: String,
    held: Arc<Mutex<Vec<TcpStream>>>,
}

fn speak(mut to: TcpStream, words: &str) -> std::io::Result<()> {
    let body = json!({ "choices": [{ "message": { "content": words } }] }).to_string();
    let length = body.len();
    write!(to, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}")
}

fn asked(stream: &TcpStream) -> std::io::Result<String> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim_end().is_empty() {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

impl Model {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let url = format!("http://{}/v1", listener.local_addr().expect("an address"));
        let held = Arc::new(Mutex::new(Vec::new()));
        let holding = held.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let Ok(words) = asked(&stream) else { continue };
                // The table first asks which press a line means. Here it means none.
                if words.contains("You match a player's typed words") {
                    let _ = speak(stream, r#"{"choice": 0, "to": 0}"#);
                } else {
                    holding
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(stream);
                }
            }
        });
        Model { url, held }
    }

    /// Waits for the one question that is being held.
    fn thinking(&self) {
        until(20, "the model was never asked", || {
            let count = self
                .held
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len();
            assert!(count < 2, "the model was asked {count} times");
            (count == 1).then_some(())
        });
    }

    fn say(&self, words: &str) {
        let to = self
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(0);
        // The table may have hung up on a reply that nobody wants.
        let _ = speak(to, words);
    }
}

fn send(page: &Page) {
    page.focus(&Query::button("Send"));
    page.type_text(&keys::ENTER.to_string());
}

pub fn a_player_stops_the_gms_reply_and_asks_again(kind: Kind) {
    let folder = scratch();
    let scenario = folder.write("harbour.yaml", SCENARIO);
    let db = folder.path().join("table.sqlite");
    let model = Model::start();
    let args = [
        "--db",
        &db.to_string_lossy(),
        "--campaign",
        "harbour",
        "--scenario",
        &scenario.to_string_lossy(),
    ];
    let settings = [
        ("DM_PROVIDER", "openai"),
        ("DM_OPENAI_URL", model.url.as_str()),
        ("DM_OPENAI_KEY", "unused"),
    ];
    let table = Table::start(&args, &settings);
    let page = desk::page(kind, &table, 720);
    page.goto(JOIN);
    desk::agreed(
        &page,
        &Query::role_like("button", "Ada"),
        "/api/seats/claim",
    );

    // Studio draws its own fields, so a line is typed and not filled in.
    let line = Query::field("Talk, look, act…");
    let words = "I listen at the door.";
    page.focus(&line);
    page.type_text(words);
    send(&page);
    model.thinking();
    let stop = Query::button("Stop the GM");
    desk::agreed(&page, &stop, "/api/turn/stop");
    page.wait(20, &Query::words("The GM was stopped"));
    page.wait_gone(5, &stop);

    // The late reply is for nobody. The line is back in its box, to ask again.
    model.say("You fall into the sea.");
    until(5, "the line is not back in its box", || {
        (page.value(&line).as_deref() == Some(words)).then_some(())
    });
    send(&page);
    model.thinking();
    model.say("Someone hums behind it.");
    page.wait(20, &Query::words("Someone hums behind it"));
    assert!(!page.has(&Query::words("fall into the sea")));
}
