//! Studio's library, board and rules in a browser, served by the native host. Build both first:
//! `(cd core && cargo build --bin enedi_host)` and `bash studio/web/build.sh`.
//! Each test starts its own host on its own library, so nothing here is shared.

use enedi_browser::{
    in_every_browser, keys, pause, scratch, until, Kind, Page, Query, Relay, Scratch, Table,
};
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;

in_every_browser!(
    the_library_the_board_and_the_rules_open_for_the_host_alone,
    a_saved_scenario_is_on_the_host_and_a_stale_page_is_refused,
    rows_added_on_the_board_are_there_when_it_opens_again,
    pictures_and_sounds_are_stored_played_and_removed,
    a_chapter_added_to_a_shipped_ruleset_is_kept,
    a_rule_written_in_the_book_moves_to_the_engine_with_the_keyboard,
    studio_fits_a_laptop_window_and_a_phone,
    a_scenario_is_exported,
    nothing_wakes_studio_while_it_waits_on_a_request,
    every_page_of_studio_opens,
);

const QUAY: &str = "id: quay
title: Quay
ruleset: ember-lite
starting_location: quay
locations:
- {id: quay, name: The quay, description: Wet stone., exits: [pier]}
- {id: pier, name: The pier, description: Old boards., exits: [quay]}
";

/// The table that serves the pages. Its rules travel with it, so it needs no other program.
const HARBOUR: &str = "id: harbour
title: The Harbour
ruleset: harbour-rules
starting_location: quay
locations: [{id: quay, name: The Quay}]
objectives: [{name: Wait for the tide}]
party: [{id: ada, name: Ada}]
procedures:
- id: wait
  steps: [{op: emit, event: waited, for: scenario, payload: {}}]
";

/// One pixel, so a decoder has something real to read.
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M/wHwAEBgIApD5fRAAAAABJRU5ErkJggg==";

struct Studio {
    page: Page,
    folder: Scratch,
    table: Table,
}

fn studio(kind: Kind) -> Studio {
    let folder = scratch();
    folder.write("content/scenarios/quay.yaml", QUAY);
    fs::create_dir_all(folder.path().join("content/rulesets")).expect("a folder");
    let scenario = folder.write("harbour.yaml", HARBOUR);
    let db = folder.path().join("table.sqlite");
    let content = folder.path().join("content");
    let table = Table::start(
        &[
            "--db",
            &db.to_string_lossy(),
            "--campaign",
            "harbour",
            "--scenario",
            &scenario.to_string_lossy(),
            "--reset",
        ],
        &[("DM_CONTENT", &content.to_string_lossy())],
    );
    let page = Page::open(kind, Relay::table(&table.address), 1280, 1000);
    Studio {
        page,
        folder,
        table,
    }
}

// Studio draws on a canvas and mirrors its controls into the page for assistive technology. The control with the focus
// has a second mirror, which has no place of its own.
const PLACED: &str = "[role=button]:not([id^=rune-focus]), button";

fn button(name: &str) -> Query {
    Query::button(name).and_css(PLACED)
}

fn button_like(pattern: &str) -> Query {
    Query::role_like("button", pattern).and_css(PLACED)
}

fn row(name: &str) -> Query {
    Query::role("listitem", name)
}

/// A page of the open scenario, in the menu beside the bar. The row also says how much it holds.
fn menu_row(name: &str) -> Query {
    Query::role_like("listitem", &format!("^{name}( |,|$)")).nth(0)
}

fn text(field: &Query, page: &Page, wanted: &str) {
    let mut last = None;
    until(10, &format!("{field:?} does not say {wanted:?}"), || {
        last = page.value(field);
        (last.as_deref() == Some(wanted)).then_some(())
    });
}

impl Studio {
    fn file(&self, name: &str) -> PathBuf {
        self.folder.path().join("content").join(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.file(name)).unwrap_or_default()
    }

    fn saved(&self, name: &str, words: &str) {
        until(
            10,
            &format!("{name} was never saved with {words:?}"),
            || self.read(name).contains(words).then_some(()),
        );
    }

    fn open(&self, path: &str) {
        self.page.goto(&format!("{path}?k=host-token"));
        self.page.wait(45, &button_like("^Enedi"));
    }

    fn press(&self, name: &str) {
        self.page.press(&button(name));
    }

    fn write_over(&self, field: &Query, words: &str) {
        self.page.focus(field);
        self.page.select_all();
        self.page.type_text(words);
    }
}

/// The status of a request from somebody with no browser and no seat.
fn status(address: &str, path: &str) -> u16 {
    let mut stream = TcpStream::connect(address).expect("the host");
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )
    .expect("a request");
    let mut reply = String::new();
    let _ = stream.take(256).read_to_string(&mut reply);
    let status = reply.split_whitespace().nth(1).and_then(|s| s.parse().ok());
    status.expect("a status")
}

fn the_library_the_board_and_the_rules_open_for_the_host_alone(kind: Kind) {
    let studio = studio(kind);
    studio.open("/app");
    studio.page.wait(10, &button_like("^Vestry Lamp\\."));
    studio.open("/edit");
    text(&Query::field("Description"), &studio.page, "Wet stone.");
    studio.open("/rules");
    studio.page.wait(10, &button_like("^Dicebound\\."));
    for path in ["/app", "/studio", "/edit", "/rules", "/api/studio/assets"] {
        let asked = format!("{path}?k=guest-token");
        assert_eq!(status(&studio.table.address, &asked), 403, "{path}");
    }
}

fn a_saved_scenario_is_on_the_host_and_a_stale_page_is_refused(kind: Kind) {
    let studio = studio(kind);
    let file = "scenarios/quay.yaml";
    let words = Query::field("Description");
    studio.open("/edit");
    studio.write_over(&words, "Dry at last.");
    studio.press("Save");
    studio.saved(file, "Dry at last.");
    studio.open("/edit");
    text(&words, &studio.page, "Dry at last.");

    let elsewhere = studio.read(file).replace("Old boards.", "New boards.");
    fs::write(studio.file(file), &elsewhere).expect("the file");
    studio.write_over(&words, "Lost words.");
    studio.press("Save");
    studio.page.wait(10, &Query::words("changed on disk"));
    assert_eq!(studio.read(file), elsewhere);
}

fn rows_added_on_the_board_are_there_when_it_opens_again(kind: Kind) {
    let studio = studio(kind);
    let (page, file) = (&studio.page, "scenarios/quay.yaml");
    // People and aims are rows of a list, named kind first.
    let person = Query::role_like("listitem", "^Person New");
    let aim = Query::role_like("listitem", "^Aim New aim");
    studio.open("/edit");
    page.press(&menu_row("People"));
    page.press(&button("Add").nth(0));
    // A new NPC opens on their sheet, and the cards are one press away.
    page.wait(10, &Query::field("Mannerisms"));
    studio.press("All people");
    page.wait(10, &person);
    page.press(&menu_row("Facts and aims"));
    page.press(&button("Add").nth(0));
    page.focus(&Query::field("Text"));
    page.type_text("The tide turns at nine.");
    page.press(&button("Add").nth(1));
    page.wait(10, &aim);
    studio.press("Save");
    studio.saved(file, "The tide turns at nine.");
    assert!(studio.read(file).contains("kind: world"));

    studio.open("/edit");
    page.press(&menu_row("Facts and aims"));
    page.wait(
        10,
        &Query::role_like("listitem", "^(Known|GM only) The tide turns at nine\\."),
    );
    page.wait(10, &aim);
    page.press(&menu_row("People"));
    studio.press("All people");
    page.wait(10, &person);
}

/// Two seconds of a plain note.
fn tone() -> Vec<u8> {
    let rate: u32 = 8000;
    let data: Vec<u8> = (0..rate * 2)
        .flat_map(|i| ((8000.0 * (f64::from(i) / 3.0).sin()).round() as i16).to_le_bytes())
        .collect();
    let length = data.len() as u32;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + length).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(length.to_le_bytes());
    wav.extend(data);
    wav
}

fn pictures_and_sounds_are_stored_played_and_removed(kind: Kind) {
    use base64::Engine as _;
    let studio = studio(kind);
    let page = &studio.page;
    let shelf = |kind: &str| {
        let list = fs::read_dir(studio.file(&format!("scenarios/library.{kind}")));
        let mut names: Vec<String> = list
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let holds = |kind: &str, wanted: &[&str]| {
        until(
            10,
            &format!("the {kind} shelf never held just {wanted:?}"),
            || (shelf(kind) == wanted).then_some(()),
        );
    };
    let pixel = base64::engine::general_purpose::STANDARD
        .decode(PIXEL)
        .expect("a picture");
    studio.open("/edit");
    studio.press("Assets");
    page.press(&Query::role("radio", "Icons"));
    page.next_files(&[("My pier (1).png", "image/png", &pixel)]);
    studio.press("Add");
    holds("icons", &["My-pier--1.png"]);

    page.press(&Query::role("radio", "Ambience"));
    page.next_files(&[("tide.wav", "audio/wav", &tone())]);
    studio.press("Add");
    holds("audio", &["tide.loop.json", "tide.wav"]);
    studio.press("Play");
    let heard = until(10, "the sound was never asked for", || {
        let log = page.relay.log();
        log.into_iter().find(|e| {
            e.method == "GET"
                && (e.path.contains("tide.wav") || e.query.contains("tide.wav"))
                && e.status.is_some()
        })
    });
    assert!(heard.ok(), "{heard:?}");
    page.wait(10, &button("Stop"));

    studio.press("Delete tide.wav");
    assert!(shelf("audio").contains(&"tide.wav".to_string()));
    studio.press("Confirm delete tide.wav");
    holds("audio", &[]);
}

fn a_chapter_added_to_a_shipped_ruleset_is_kept(kind: Kind) {
    let studio = studio(kind);
    let (page, file) = (&studio.page, "rulesets/ember-lite.json");
    studio.open("/rules");
    page.press(&button_like("^Ember-Lite\\."));
    page.press(&row("Book"));
    let title = Query::field("Chapter title");
    // The new chapter is a button of the same name.
    page.press_for(&button("New chapter"), &Query::button("New chapter").nth(1));
    text(&title, page, "New chapter");
    studio.press("GM");
    page.wait(10, &Query::css("[id^=rune-focus][aria-label=GM]"));
    studio.press("Save");
    studio.saved(file, "}");
    let saved: Value = until(5, "the ruleset is not whole", || {
        serde_json::from_str(&studio.read(file)).ok()
    });
    let order = saved["chapter_order"].as_array().expect("chapters");
    assert_eq!(order.last(), Some(&json!("chapter-8")));
    let words = json!({ "title": "New chapter", "audience": "gm" });
    assert_eq!(saved["chapter_words"]["chapter-8"], words);

    studio.open("/rules");
    page.press(&button_like("^Ember-Lite\\."));
    page.press(&row("Book"));
    // One is the chapter. The other adds another.
    until(10, "the chapter is not in the list", || {
        (page.count(&Query::button("New chapter")) == 2).then_some(())
    });
}

fn a_rule_written_in_the_book_moves_to_the_engine_with_the_keyboard(kind: Kind) {
    let studio = studio(kind);
    let page = &studio.page;
    let rules =
        json!({ "id": "wall", "name": "Wall Rules", "family": "blank", "sheet": "written" });
    fs::write(studio.file("rulesets/wall.json"), rules.to_string()).expect("the rules");
    let reach = |query: &Query| {
        page.focus(query);
        page.type_text(&keys::ENTER.to_string());
    };
    // The field with the focus is drawn last, over the others with its name.
    let write = |name: &str, words: &str| {
        let field = Query::field(name);
        page.wait(10, &field);
        page.focus(&field.clone().nth(page.count(&field) - 1));
        page.type_text(words);
    };
    studio.open("/rules");
    reach(&button_like("^Wall Rules\\."));
    page.press(&row("Book"));
    if !page.has(&button("+ Resolution")) {
        reach(&button("New chapter"));
    }
    reach(&button("+ Resolution"));
    page.wait(10, &Query::field("Die"));
    write("Title", "Climb the wall");
    write("Die", "20");
    write("Count", "1");
    let across = button("Move this rule to Engine");
    reach(&across);
    page.wait(10, &Query::words("Give this check a target\\."));
    write("Target", "12");
    reach(&across);
    page.wait(
        10,
        &Query::words("The rule is in Engine\\. The wording stays here\\."),
    );
    page.wait(10, &button("Open in Engine · Climb the wall"));
    studio.press("Save");
    studio.saved("rulesets/wall.json", "\"player_action\"");
}

fn studio_fits_a_laptop_window_and_a_phone(kind: Kind) {
    let studio = studio(kind);
    let page = &studio.page;
    let fills = |width: f64, height: f64| {
        until(
            10,
            &format!("Studio does not fill {width} by {height}"),
            || {
                let [_, _, w, h] = page.place(&Query::css("canvas"))?;
                (w == width && h == height).then_some(())
            },
        );
    };
    page.resize(1280, 700);
    studio.open("/edit");
    fills(1280.0, 700.0);
    page.resize(390, 844);
    page.wait(10, &button("Show sidebar"));
    fills(390.0, 844.0);
    // The phone gives the board the whole screen, and the navigation is one press away.
    page.wait_gone(10, &button("News"));
    studio.press("Show sidebar");
    page.wait(10, &button("News"));

    // A player on a phone can reach the line they type on.
    page.goto("/join?k=guest-token");
    page.wait(45, &button("Play as Ada"));
    studio.press("Play as Ada");
    let send = button("Send");
    page.wait(15, &send);
    let [_, y, _, h] = page.place(&send).expect("Send");
    assert!(y + h <= 844.0, "Send is off the screen, at {y}");
}

fn a_scenario_is_exported(kind: Kind) {
    let studio = studio(kind);
    studio.open("/edit");
    studio.page.press(&menu_row("About"));
    // The last thing on the page, below the window's edge.
    studio.page.focus(&button("JSON"));
    studio.page.type_text(&keys::ENTER.to_string());
    let (name, text) = until(10, "nothing was offered to save", || {
        studio.page.downloads().pop()
    });
    assert!(name.ends_with(".json"), "{name}");
    let saved: Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(saved["locations"].as_array().map(Vec::len), Some(2));
}

/// Studio waits on some requests in the middle of a frame. Firefox runs queued tasks and messages meanwhile, and one
/// that woke Studio there stopped it with "RefCell already borrowed".
fn nothing_wakes_studio_while_it_waits_on_a_request(kind: Kind) {
    let studio = studio(kind);
    let page = &studio.page;
    page.goto("/app?k=host-token");
    until(60, "Studio never loaded", || {
        (page.eval("return !document.querySelector('#status')", json!([])) == true).then_some(())
    });
    let ran = page.eval_later(
        "return new Promise((done) => {
           requestAnimationFrame(() => {
             const seen = [];
             let waiting = false;
             const note = (name) => () => seen.push(waiting ? `${name} too early` : name);
             const { port1, port2 } = new MessageChannel();
             port1.onmessage = note('message');
             port2.postMessage(null);
             const scheduler = window.scheduler;
             const calledOff = new AbortController();
             if (scheduler) {
               void scheduler.postTask(note('task'));
               scheduler.postTask(note('task called off'), { signal: calledOff.signal }).catch(() => {});
             }
             const request = new XMLHttpRequest();
             request.open('GET', '/api/library', false);
             waiting = true;
             request.send();
             waiting = false;
             calledOff.abort();
             setTimeout(() => done([scheduler ? '' : 'task', ...seen].filter(Boolean).sort()), 500);
           });
         });",
        json!([]),
    );
    assert_eq!(ran, json!(["message", "task"]));
}

fn every_page_of_studio_opens(kind: Kind) {
    let studio = studio(kind);
    let page = &studio.page;
    studio.open("/rules");
    page.press(&button_like("^Ember-Lite\\."));
    // The open ruleset has a list of pages of its own.
    page.wait(10, &row("Review"));
    let names = page.names("listitem");
    assert!(names.iter().any(|n| n == "Try It"), "{names:?}");
    let folded = button("Show sidebar");
    for name in names
        .iter()
        .filter(|n| !n.is_empty() && !n.starts_with("Play"))
    {
        // The GM desk folds the sidebar away.
        until(20, &format!("{name} is not in the list"), || {
            if page.has(&row(name)) {
                return Some(());
            }
            if page.has(&folded) {
                page.press(&folded);
            }
            pause(200);
            None
        });
        page.press(&row(name));
        // Two frames: one to change the page and one to draw it.
        page.eval_later(
            "await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));",
            json!([]),
        );
        assert_eq!(page.errors(), Vec::<String>::new(), "{name}");
    }
    // The bar holds the same places whichever page is open.
    let places = ["Scenarios", "Rulesets", "Assets", "Shop", "News", "Account"];
    for name in places {
        studio.press(name);
        page.eval_later(
            "await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));",
            json!([]),
        );
        for other in places {
            page.wait(10, &button(other));
        }
        assert_eq!(page.errors(), Vec::<String>::new(), "{name}");
    }
}
