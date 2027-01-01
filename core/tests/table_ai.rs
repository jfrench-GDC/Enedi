//! A model runs a native table through the same desk the players use.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use enedi_core::native_host::{serve, serve_forever, NativeHost};
use enedi_core::table_ai::TableAi;
use enedi_core::typed_line::ASKING;
use serde_json::{json, Value};

const KEY: &str = "a-key-nobody-may-see";

/// A model server. Each reply waits until the test sends its words. Asked what
/// a line does, it answers at once: with the next choice a test has set, or none.
struct Model {
    url: String,
    asked: Receiver<String>,
    say: Sender<String>,
    choose: Sender<&'static str>,
    decided: Receiver<String>,
}

fn model() -> Model {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (heard, asked) = channel();
    let (say, words) = channel::<String>();
    let (choose, choices) = channel::<&'static str>();
    let (weighed, decided) = channel();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let request = read_message(&mut stream);
            let words = if request.contains("You check one thing") {
                // Everything a test has the player ask for is meant, but this.
                let meant = !request.contains("WORDS: Mind the bell");
                json!({"words": "", "same": meant}).to_string()
            } else if request.contains(ASKING) {
                // A choice is set by its words, and answered by its number.
                let wanted = choices.try_recv().unwrap_or("None of these");
                let sent: Value =
                    serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
                let asked = sent["messages"][0]["content"].as_str().unwrap().to_string();
                let listed = asked.split_once("CHOICES\n").unwrap().1;
                let row = listed
                    .lines()
                    .find(|row| {
                        row.split_once(". ")
                            .is_some_and(|(_, label)| label.starts_with(wanted))
                    })
                    .unwrap_or_else(|| panic!("{wanted} is not offered: {listed}"));
                let number: usize = row.split_once(". ").unwrap().0.parse().unwrap();
                weighed.send(asked).unwrap();
                json!({"asks": wanted, "to": 0, "choice": number}).to_string()
            } else {
                heard.send(request).unwrap();
                let Ok(words) = words.recv() else { return };
                words
            };
            let body = json!({"choices": [{"message": {"content": words}}]}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    Model {
        url,
        asked,
        say,
        choose,
        decided,
    }
}

fn read_message(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if body.len() >= length {
                return text;
            }
        }
        let read = stream.read(&mut chunk).unwrap();
        assert!(read > 0, "the request ended early");
        bytes.extend_from_slice(&chunk[..read]);
    }
}

fn ai(url: &str) -> Option<TableAi> {
    TableAi::from_settings(|name| match name {
        "DM_PROVIDER" => Some("openai".into()),
        "DM_OPENAI_URL" => Some(url.into()),
        "DM_OPENAI_KEY" => Some(KEY.into()),
        "DM_OPENAI_MODEL" => Some("house-model".into()),
        _ => None,
    })
}

fn campaign() -> Value {
    let scenario = json!({
        "id": "harbour",
        "title": "The Harbour",
        "starting_location": "quay",
        "locations": [
            {"id": "quay", "name": "The Quay", "description": "Wet boards.", "exits": ["loft"]},
            {"id": "loft", "name": "The Loft", "exits": ["quay"]}
        ],
        "objectives": [{"name": "Find the boat"}],
        "party": [{"id": "ada", "name": "Ada"}, {"id": "bram", "name": "Bram"}]
    });
    let seats = vec!["ada".to_string(), "bram".to_string()];
    let mut campaign = json!({
        "id": "harbour",
        "title": "The Harbour",
        "current_location": "quay",
        "locations": scenario["locations"],
        "seats": seats,
        "turn_order": seats,
        "facts": [],
        "document": {"procedures": []},
    });
    campaign["progress"] = enedi_core::scenario_play::start(&scenario, &seats);
    campaign["scenario"] = scenario;
    enedi_core::scenario_play::begin(&mut campaign);
    campaign
}

struct Table {
    host: Arc<NativeHost>,
    addr: SocketAddr,
    path: String,
    _folder: Folder,
}

struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn table(name: &str, ai: Option<TableAi>) -> Table {
    table_of(name, ai, campaign())
}

fn table_of(name: &str, ai: Option<TableAi>, campaign: Value) -> Table {
    let folder = std::env::temp_dir().join(format!("enedi-table-ai-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("table.sqlite").to_string_lossy().into_owned();
    let host = NativeHost::open(&path, "harbour", campaign)
        .unwrap()
        .with_ai(ai);
    host.request(
        json!({"op": "tokens", "host_token": "host-secret", "guest_token": "guest-invite"}),
    )
    .unwrap();
    let host = Arc::new(host);
    let listener = serve(Arc::clone(&host), "127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let serving = Arc::clone(&host);
    thread::spawn(move || serve_forever(serving, listener));
    Table {
        host,
        addr,
        path,
        _folder: Folder(folder),
    }
}

/// One browser. It keeps its cookies.
#[derive(Clone)]
struct Browser {
    addr: SocketAddr,
    cookies: Vec<(String, String)>,
}

impl Browser {
    fn open(table: &Table, token: &str) -> Self {
        Self {
            addr: table.addr,
            cookies: vec![("dm_token".into(), token.into())],
        }
    }

    fn seated(table: &Table, seat: &str) -> Self {
        let mut browser = Self::open(table, "guest-invite");
        let (status, body) = browser.send("POST", "/api/seats/claim", json!({"seat": seat}));
        assert_eq!(status, 200, "{body}");
        browser
    }

    fn send(&mut self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let body = if method == "GET" {
            String::new()
        } else {
            body.to_string()
        };
        let cookies: Vec<String> = self
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        let mut stream = TcpStream::connect(self.addr).unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: table\r\nCookie: {}\r\nContent-Length: {}\r\n\r\n{body}",
            cookies.join("; "),
            body.len()
        )
        .unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        let (head, body) = reply.split_once("\r\n\r\n").unwrap();
        for line in head.lines() {
            let Some(pair) = line.strip_prefix("Set-Cookie: ") else {
                continue;
            };
            let (name, value) = pair.split(';').next().unwrap().split_once('=').unwrap();
            self.cookies.retain(|(held, _)| held != name);
            self.cookies.push((name.into(), value.into()));
        }
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, serde_json::from_str(body).unwrap())
    }

    fn state(&mut self) -> Value {
        self.send("GET", "/api/state", json!({})).1
    }
}

fn spoken(state: &Value) -> Vec<(String, String)> {
    state["transcript"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["role"].as_str().unwrap().to_string(),
                row["text"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn line(role: &str, text: &str) -> (String, String) {
    (role.into(), text.into())
}

const SOON: Duration = Duration::from_secs(20);

#[test]
fn the_chosen_model_answers_a_player_and_every_seat_hears_it() {
    let model = model();
    let table = table("answers", ai(&model.url));
    let mut ada = Browser::seated(&table, "ada");
    let mut bram = Browser::seated(&table, "bram");
    model.say.send("Water slaps the boards.".into()).unwrap();

    let (status, state) = ada.send("POST", "/api/turn", json!({"text": "I listen."}));
    assert_eq!(status, 200, "{state}");
    let heard = vec![
        line("player", "I listen."),
        line("gm", "Water slaps the boards."),
    ];
    assert_eq!(spoken(&state), heard);
    assert_eq!(spoken(&bram.state()), heard);

    let asked = model.asked.recv_timeout(SOON).unwrap();
    assert!(asked.starts_with("POST /v1/chat/completions"), "{asked}");
    assert!(asked.contains(&format!("Authorization: Bearer {KEY}")));
    assert!(asked.contains("house-model"), "{asked}");
    assert!(asked.contains("Ada: I listen."), "{asked}");

    // The reply is saved with the table, and the key is not.
    let reopened = NativeHost::open(&table.path, "harbour", json!({})).unwrap();
    assert_eq!(
        reopened.snapshot()["transcript"][1]["text"],
        "Water slaps the boards."
    );
    assert!(!reopened.snapshot().to_string().contains(KEY));
    assert!(!state.to_string().contains(KEY));
    // The host's own connection has left the table.
    let connections = table.host.snapshot()["connections"].to_string();
    assert!(!connections.contains("table-ai"), "{connections}");
}

#[test]
fn the_other_seat_plays_on_while_the_model_writes() {
    let model = model();
    let table = table("pending", ai(&model.url));
    let mut ada = Browser::seated(&table, "ada");
    let mut bram = Browser::seated(&table, "bram");
    let mut asking = ada.clone();
    let turn = thread::spawn(move || asking.send("POST", "/api/turn", json!({"text": "I wait."})));
    model.asked.recv_timeout(SOON).unwrap();

    assert_eq!(
        bram.send("GET", "/api/turn-status", json!({})),
        (200, json!({"pending": true}))
    );
    let state = bram.state();
    assert_eq!(state["turn_pending"], true);
    assert_eq!(spoken(&state), vec![line("player", "I wait.")]);
    let (status, moved) = bram.send("POST", "/api/move", json!({"to": "loft"}));
    assert_eq!(status, 200, "{moved}");
    // A refused line leaves the first one waiting, so the next is refused too.
    for _ in 0..2 {
        let (status, busy) = bram.send("POST", "/api/turn", json!({"text": "Me too."}));
        assert_eq!(status, 409, "{busy}");
        assert_eq!(bram.state()["turn_pending"], true);
    }

    model.say.send("The tide goes out.".into()).unwrap();
    let (status, state) = turn.join().unwrap();
    assert_eq!(status, 200, "{state}");
    assert_eq!(
        spoken(&ada.state()),
        vec![line("player", "I wait."), line("gm", "The tide goes out.")]
    );
    assert_eq!(ada.state()["turn_pending"], false);
    assert_eq!(ada.state()["location"]["id"], "loft");
}

#[test]
fn a_reply_can_be_stopped_and_arrives_to_nobody() {
    let model = model();
    let table = table("stopped", ai(&model.url));
    let mut ada = Browser::seated(&table, "ada");
    let mut bram = Browser::seated(&table, "bram");
    let mut gm = Browser::open(&table, "host-secret");
    let stop = |browser: &mut Browser| browser.send("POST", "/api/turn/stop", json!({}));
    assert_eq!(ada.state()["can_stop_turn"], true);
    let (status, idle) = stop(&mut ada);
    assert_eq!(status, 409, "{idle}");

    // First the player who spoke stops it, then the GM stops the second try.
    for by_gm in [false, true] {
        let mut asking = ada.clone();
        let turn = thread::spawn(move || {
            asking.send("POST", "/api/turn", json!({"text": "I climb the mast."}))
        });
        model.asked.recv_timeout(SOON).unwrap();
        assert_eq!(bram.state()["can_stop_turn"], false);
        let (status, refused) = stop(&mut bram);
        assert_eq!(status, 409, "{refused}");
        assert_eq!(bram.state()["turn_pending"], true);

        let by = if by_gm { &mut gm } else { &mut ada };
        assert_eq!(by.state()["can_stop_turn"], true);
        assert_eq!(stop(by), (200, json!({"ok": true})));
        let (status, body) = turn.join().unwrap();
        assert_eq!(status, 409, "{body}");
        assert!(body["error"].as_str().unwrap().contains("was stopped"));
        assert_eq!(
            spoken(&body["state"]),
            vec![line("player", "I climb the mast.")]
        );
        // The model finishes afterwards, and the table never hears it.
        model.say.send("You fall into the sea.".into()).unwrap();
        assert_eq!(ada.state()["turn_pending"], false);
    }

    model.say.send("The mast holds.".into()).unwrap();
    let (status, state) = ada.send("POST", "/api/turn", json!({"text": "I climb the mast."}));
    assert_eq!(status, 200, "{state}");
    assert_eq!(
        spoken(&state),
        vec![
            line("player", "I climb the mast."),
            line("gm", "The mast holds.")
        ]
    );
}

#[test]
fn a_scripted_gm_answers_with_no_model() {
    let gm = TableAi::from_settings(|name| (name == "DM_PROVIDER").then(|| "scripted".into()));
    let table = table("scripted", gm);
    let mut ada = Browser::seated(&table, "ada");
    let (status, body) = ada.send("POST", "/api/turn", json!({"text": "I listen."}));
    assert_eq!(status, 200, "{body}");
    let (_, state) = ada.send("GET", "/api/state", Value::Null);
    let holding = "The moment hangs. The group waits, and the world holds its breath.";
    assert_eq!(spoken(&state).last(), Some(&line("gm", holding)), "{state}");
}

#[test]
fn a_model_that_is_down_keeps_the_line_and_says_so() {
    let gone = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/v1", listener.local_addr().unwrap())
    };
    let table = table("down", ai(&gone));
    let mut ada = Browser::seated(&table, "ada");
    for _ in 0..2 {
        // The desk puts the words back in the box, so sending them again must
        // not say them twice.
        let (status, body) = ada.send("POST", "/api/turn", json!({"text": "Hello?"}));
        assert_eq!(status, 502, "{body}");
        let error = body["error"].as_str().unwrap();
        assert!(error.contains("house-model did not answer"), "{error}");
        assert!(!body.to_string().contains(KEY));
        assert!(!body.to_string().contains(&gone), "{body}");
        assert_eq!(spoken(&body["state"]), vec![line("player", "Hello?")]);
        assert_eq!(body["state"]["turn_pending"], false);
    }
}

#[test]
fn the_model_moves_the_party_only_when_the_gm_allowed_it() {
    let model = model();
    let table = table("moves", ai(&model.url));
    let mut ada = Browser::seated(&table, "ada");
    let mut gm = Browser::open(&table, "host-secret");
    let climb = "You climb to the loft.\n```json\n{\"actions\": [{\"type\": \"move\", \"location\": \"loft\"}]}\n```";

    model.say.send(climb.into()).unwrap();
    let (_, body) = ada.send("POST", "/api/turn", json!({"text": "Up we go."}));
    assert!(
        body["error"].as_str().unwrap().contains("Nobody moved"),
        "{body}"
    );
    assert_eq!(body["state"]["location"]["id"], "quay");
    // Prose about an arrival that did not happen is not read out.
    assert_eq!(spoken(&body["state"]), vec![line("player", "Up we go.")]);

    let (status, allowed) = gm.send(
        "POST",
        "/api/gm/act",
        json!({"op": "ai_permissions", "type": "ai_permissions", "allow": ["move"]}),
    );
    assert_eq!(status, 200, "{allowed}");
    model.say.send(climb.into()).unwrap();
    let (status, state) = ada.send("POST", "/api/turn", json!({"text": "Up, then."}));
    assert_eq!(status, 200, "{state}");
    assert_eq!(state["location"]["id"], "loft");
    assert_eq!(
        spoken(&state).last(),
        Some(&line("gm", "You climb to the loft."))
    );
}

#[test]
fn a_reply_with_an_impossible_move_changes_nothing_at_all() {
    let model = model();
    let table = table("half", ai(&model.url));
    let mut ada = Browser::seated(&table, "ada");
    let mut gm = Browser::open(&table, "host-secret");
    let allow =
        json!({"op": "ai_permissions", "type": "ai_permissions", "allow": ["move", "objective"]});
    let (status, allowed) = gm.send("POST", "/api/gm/act", allow);
    assert_eq!(status, 200, "{allowed}");
    let say = |place: &str| {
        let actions = json!({"actions": [
            {"type": "objective", "name": "Find the boat", "status": "failed"},
            {"type": "move", "location": place},
        ]});
        format!("The boat is gone.\n```json\n{actions}\n```")
    };

    model.say.send(say("moon")).unwrap();
    let (_, body) = ada.send("POST", "/api/turn", json!({"text": "Where to?"}));
    let error = body["error"].as_str().unwrap();
    assert!(error.contains("nothing else changed"), "{body}");
    assert_eq!(body["state"]["objectives"][0]["status"], "open");

    model.say.send(say("loft")).unwrap();
    let (status, state) = ada.send("POST", "/api/turn", json!({"text": "Up, then."}));
    assert_eq!(status, 200, "{state}");
    assert_eq!(state["location"]["id"], "loft");
    assert_eq!(state["objectives"][0]["status"], "failed");
}

#[test]
fn only_the_gm_desk_speaks_as_the_gm() {
    let table = table("voice", None);
    let mut ada = Browser::seated(&table, "ada");
    let mut gm = Browser::open(&table, "host-secret");
    let (status, state) = ada.send(
        "POST",
        "/api/turn",
        json!({"text": "The door opens.", "as": "gm", "role": "gm"}),
    );
    assert_eq!(status, 200, "{state}");
    assert_eq!(spoken(&state), vec![line("player", "The door opens.")]);
    let (status, state) = gm.send(
        "POST",
        "/api/turn",
        json!({"text": "It does not.", "as": "gm"}),
    );
    assert_eq!(status, 200, "{state}");
    assert_eq!(spoken(&state).last(), Some(&line("gm", "It does not.")));
    let state = ada.state();
    assert_eq!(state["transcript"][0]["seat"], "ada");
}

/// The harbour with a guard to fight and to question, in an adventure's own rules.
fn guarded() -> Value {
    let mut table = campaign();
    let quay = &mut table["scenario"]["locations"][0];
    quay["features"] = json!([{"id": "crate", "name": "A tarred crate", "text": "Rope."}]);
    table["scenario"]["npcs"] = json!([
        {"id": "mara", "name": "Mara", "location": "quay", "knowledge": ["The tide is late."]}]);
    table["document"] = json!({
        "tracks": [{"id": "alarm", "label": "Alarm", "max": 4, "initial": 0}],
        "procedures": [
            {"id": "ring", "label": "Ring the bell", "player_action": true, "steps": [
                {"op": "advance", "track": "alarm", "by": 1}]}]});
    table["session"] = json!({"document": table["document"]});
    table
}

fn typed(browser: &mut Browser, words: &str) -> (u16, Value) {
    browser.send("POST", "/api/turn", json!({"text": words}))
}

#[test]
fn a_typed_line_plays_the_button_it_means_and_the_gm_hears_the_result() {
    let model = model();
    let table = table_of("typed", ai(&model.url), guarded());
    let mut ada = Browser::seated(&table, "ada");

    model.choose.send("Ring the bell").unwrap();
    model
        .say
        .send("The bell shakes the boards.".into())
        .unwrap();
    let (status, state) = typed(&mut ada, "I haul on the bell rope.");
    assert_eq!(status, 200, "{state}");
    assert_eq!(state["authored"]["tracks"][0]["current"], 1, "{state}");
    assert_eq!(
        spoken(&state),
        vec![
            line("player", "I haul on the bell rope."),
            line("system", "Ada: Ring the bell."),
            line("gm", "The bell shakes the boards."),
        ]
    );
    let told = model.asked.recv_timeout(SOON).unwrap();
    assert!(told.contains("Alarm: 1 of 4, was 0 of 4"), "{told}");
    assert!(told.contains("Alarm 1 of 4"), "{told}");
    // The second question knew that the bell had been rung.
    let first = model.decided.recv_timeout(SOON).unwrap();
    assert!(first.contains("Ring the bell"), "{first}");
    let second = model.decided.recv_timeout(SOON).unwrap();
    assert!(second.contains("ALREADY DONE"), "{second}");
    assert!(second.contains("Ring the bell (already done)"), "{second}");
}

#[test]
fn a_typed_line_goes_where_it_says_with_no_leave_from_the_gm() {
    let model = model();
    let table = table_of("walks", ai(&model.url), guarded());
    let mut ada = Browser::seated(&table, "ada");
    model.choose.send("Go to The Loft").unwrap();
    model.say.send("Dust hangs in the rafters.".into()).unwrap();
    let (status, state) = typed(&mut ada, "I climb up to the loft.");
    assert_eq!(status, 200, "{state}");
    assert_eq!(state["location"]["id"], "loft");
    let told = model.asked.recv_timeout(SOON).unwrap();
    assert!(told.contains("Where they are: The Loft"), "{told}");
    // Mara stayed below, so she is not in the scene.
    assert!(!told.contains("Mara"), "{told}");
}

#[test]
fn a_question_presses_nothing_and_changes_nothing() {
    let model = model();
    let table = table_of("asks", ai(&model.url), guarded());
    let mut ada = Browser::seated(&table, "ada");
    model
        .say
        .send("Mara: \"The tide is late.\"".into())
        .unwrap();
    let (status, state) = typed(&mut ada, "Mara, should I ring the bell?");
    assert_eq!(status, 200, "{state}");
    assert_eq!(state["authored"]["tracks"][0]["current"], 0);
    let weighed = model.decided.recv_timeout(SOON).unwrap();
    assert!(!weighed.contains("Ring the bell"), "{weighed}");
    let told = model.asked.recv_timeout(SOON).unwrap();
    assert!(told.contains("these words changed nothing"), "{told}");
    assert!(told.contains("What Mara knows"), "{told}");
}

#[test]
fn a_question_put_to_somebody_else_does_not_ask_this_person() {
    let model = model();
    let mut set = guarded();
    let people = set["scenario"]["npcs"].as_array_mut().unwrap();
    people.push(json!({"id": "oren", "name": "Oren", "location": "loft", "knowledge": []}));
    let ask = json!({"id": "den", "label": "Ask what waits in the loft", "player_action": true,
                     "journey": {"kind": "topic", "with": "mara"},
                     "steps": [{"op": "advance", "track": "alarm", "by": 1}]});
    for document in ["/document", "/session/document"] {
        let rules = set.pointer_mut(document).unwrap()["procedures"].as_array_mut();
        rules.unwrap().push(ask.clone());
    }
    let table = table_of("asked", ai(&model.url), set);
    let mut ada = Browser::seated(&table, "ada");
    // Oren is not even here, and the words name the topic in full.
    for (words, reply, alarm) in [
        (
            "Oren, go and ask her what waits in the loft.",
            "The boards creak.",
            0,
        ),
        (
            "Mara, tell me what waits in the loft.",
            "Mara: \"Only dust.\"",
            1,
        ),
    ] {
        model.choose.send("Ask what waits in the loft").unwrap();
        model.say.send(reply.into()).unwrap();
        let (status, state) = typed(&mut ada, words);
        assert_eq!(status, 200, "{state}");
        let track = &state["authored"]["tracks"][0]["current"];
        assert_eq!(track, alarm, "{words} {state}");
    }
}

#[test]
fn a_line_the_table_played_stands_when_the_model_then_fails() {
    let model = model();
    let table = table_of("stands", ai(&model.url), guarded());
    let mut ada = Browser::seated(&table, "ada");
    model.choose.send("Ring the bell").unwrap();
    // Both tries speak of someone nobody has heard of.
    for _ in 0..2 {
        model
            .say
            .send("The old man Grimshaw wakes.".into())
            .unwrap();
    }
    let (status, state) = typed(&mut ada, "I ring the bell.");
    assert_eq!(status, 200, "{state}");
    assert_eq!(state["authored"]["tracks"][0]["current"], 1);
    let last = spoken(&state).last().unwrap().clone();
    assert_eq!(last.0, "system");
    assert!(last.1.ends_with("What you did was played."), "{last:?}");
}

#[test]
fn a_misread_line_presses_nothing() {
    let model = model();
    let table = table_of("misread", ai(&model.url), guarded());
    let mut ada = Browser::seated(&table, "ada");
    model.choose.send("Ring the bell").unwrap();
    model.say.send("The boards creak.".into()).unwrap();
    let (status, state) = typed(&mut ada, "Mind the bell. It might wake them.");
    assert_eq!(status, 200, "{state}");
    assert_eq!(state["authored"]["tracks"][0]["current"], 0, "{state}");
    // The model was asked once more, without the choice it got wrong.
    model.decided.recv_timeout(SOON).unwrap();
    let second = model.decided.recv_timeout(SOON).unwrap();
    assert!(!second.contains("Ring the bell"), "{second}");
}

#[test]
fn someone_spoken_to_as_you_answers() {
    let model = model();
    let table = table_of("you", ai(&model.url), guarded());
    let mut ada = Browser::seated(&table, "ada");
    let reply = "Mara: \"The tide is late.\"";
    model.say.send(reply.into()).unwrap();
    let (status, state) = typed(&mut ada, "Who are you?");
    assert_eq!(status, 200, "{state}");
    assert_eq!(spoken(&state).last().unwrap(), &line("gm", reply));
    // The same words again do not answer a new question.
    model.say.send(reply.into()).unwrap();
    model.say.send("Mara: \"Go home.\"".into()).unwrap();
    let (status, state) = typed(&mut ada, "And what are you waiting for?");
    assert_eq!(status, 200, "{state}");
    assert_eq!(
        spoken(&state).last().unwrap(),
        &line("gm", "Mara: \"Go home.\"")
    );
    // A repeat is read out after all when the second try says nothing.
    model.say.send(reply.into()).unwrap();
    model.say.send("Ada: \"Tell me.\"".into()).unwrap();
    let (status, state) = typed(&mut ada, "What are you waiting for, Mara?");
    assert_eq!(status, 200, "{state}");
    assert_eq!(spoken(&state).last().unwrap(), &line("gm", reply));
    // Someone who asks to hear it again gets it at once.
    model.say.send(reply.into()).unwrap();
    let (status, state) = typed(&mut ada, "Can you tell me that again?");
    assert_eq!(status, 200, "{state}");
    assert_eq!(spoken(&state).last().unwrap(), &line("gm", reply));
}

#[test]
fn a_speech_is_not_given_twice() {
    let model = model();
    let table = table_of("speech", ai(&model.url), guarded());
    let mut ada = Browser::seated(&table, "ada");
    let say = |words: &str| model.say.send(words.into()).unwrap();
    say("Mara looks up. \"The tide is late, and I will not wait.\"");
    typed(&mut ada, "Who are you?");
    say("Mara shrugs. \"The tide is late, and I will not wait.\"");
    say("Mara says nothing.");
    let (status, state) = typed(&mut ada, "And what do you want?");
    assert_eq!(status, 200, "{state}");
    assert_eq!(
        spoken(&state).last().unwrap(),
        &line("gm", "Mara says nothing.")
    );
}

#[test]
fn the_same_answer_twice_presses_a_button_once() {
    let model = model();
    let table = table_of("once", ai(&model.url), guarded());
    let mut ada = Browser::seated(&table, "ada");
    for _ in 0..2 {
        model.choose.send("Ring the bell").unwrap();
    }
    model
        .say
        .send("The bell shakes the boards.".into())
        .unwrap();
    let (status, state) = typed(&mut ada, "I ring the bell.");
    assert_eq!(status, 200, "{state}");
    assert_eq!(state["authored"]["tracks"][0]["current"], 1, "{state}");
}
