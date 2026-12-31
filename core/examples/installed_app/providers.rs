//! What the installed app can do with a model or a download, and how it plays on
//! without them. Each part is optional, so none belongs to the journey.
//!
//! The models here are stand-ins in this process that speak Ollama's and OpenAI's
//! forms. Settings such as `DM_PROVIDER` in this program's own environment add a line
//! played with that real model, and `DM_PARAKEET_DIR` or `--download` add a spoken line
//! heard by the real speech model.

use std::net::TcpListener;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use enedi_core::typed_line::ASKING;

use super::*;

const KEY: &str = "a-key-nobody-may-see";
/// "Open the vault and light the lamp.", said by a synthetic voice.
const CLIP: &[u8] = include_bytes!("../../tests/clips/open-the-vault.wav");
/// What Studio passes to a table for its model.
const SETTINGS: &[&str] = &[
    "DM_PROVIDER",
    "DM_MODEL",
    "DM_NARRATOR_MODEL",
    "DM_DECIDER_MODEL",
    "DM_OLLAMA_URL",
    "DM_OPENAI_MODEL",
    "DM_OPENAI_URL",
    "DM_OPENAI_KEY",
];

/// How the stand-in answers, and what it was asked.
#[derive(Default)]
struct Script {
    /// The next thing the narrator says.
    says: String,
    /// The choice that a typed line means. Empty is none of them.
    means: &'static str,
    /// It hangs up on every question.
    down: bool,
    /// It keeps the narrator's words to itself until this ends.
    slow: bool,
    /// Path, headers and body of each question.
    asked: Vec<(String, String, Value)>,
}

#[derive(Clone)]
struct Model {
    address: String,
    script: Arc<(Mutex<Script>, Condvar)>,
}

impl Model {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let model = Self {
            address: format!("http://{}", listener.local_addr().unwrap()),
            script: Arc::default(),
        };
        let serving = model.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let model = serving.clone();
                std::thread::spawn(move || model.answer(stream));
            }
        });
        model
    }

    fn script(&self) -> MutexGuard<'_, Script> {
        self.script.0.lock().unwrap()
    }

    fn set(&self, change: impl FnOnce(&mut Script)) {
        change(&mut self.script());
        self.script.1.notify_all();
    }

    /// The questions since the last time this was asked.
    fn asked(&self) -> Vec<(String, String, Value)> {
        std::mem::take(&mut self.script().asked)
    }

    fn answer(&self, mut stream: TcpStream) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            if reader.read_line(&mut head).unwrap_or(0) == 0 {
                return;
            }
        }
        let length = head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .map_or(0, |(_, size)| size.trim().parse().unwrap());
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let path = head.split(' ').nth(1).unwrap().to_string();
        let mut script = self.script();
        script.asked.push((path.clone(), head, body.clone()));
        self.script.1.notify_all();
        if script.down {
            return;
        }
        let question = body["messages"].to_string();
        let words = if question.contains("You check one thing") {
            json!({"words": "", "same": true}).to_string()
        } else if question.contains(ASKING) {
            choose(&body, script.means)
        } else {
            while script.slow {
                script = self.script.1.wait(script).unwrap();
            }
            script.says.clone()
        };
        drop(script);
        let reply = match path.as_str() {
            "/api/tags" => json!({"models": []}),
            "/api/chat" => json!({"message": {"role": "assistant", "content": words}}),
            "/v1/chat/completions" => json!({"choices": [{"message": {"content": words}}]}),
            _ => panic!("the app asked a model server for {path}"),
        }
        .to_string();
        // A table that stopped waiting has hung up.
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{reply}",
            reply.len()
        );
    }
}

/// The number of the choice that starts with these words, as a model would send it.
fn choose(body: &Value, means: &str) -> String {
    let asked = body["messages"][0]["content"].as_str().unwrap();
    let listed = asked.split_once("CHOICES\n").unwrap().1;
    let wanted = if means.is_empty() {
        "None of these"
    } else {
        means
    };
    let number: usize = listed
        .lines()
        .filter_map(|row| row.split_once(". "))
        .find(|(_, label)| label.starts_with(wanted))
        .map(|(number, _)| number.parse().unwrap())
        .unwrap_or_else(|| panic!("{wanted} is not offered: {listed}"));
    json!({"asks": wanted, "to": 0, "choice": number}).to_string()
}

fn heard(state: &Value) -> Vec<String> {
    let rows = state["transcript"].as_array().unwrap();
    rows.iter()
        .map(|row| row["text"].as_str().unwrap().to_string())
        .collect()
}

fn says(browser: &mut Browser, table: &Table, words: &str) -> (u16, Value) {
    browser.tries(table, "/api/turn", &json!({"text": words}))
}

/// Try each optional feature. `packaged` is false for a build with no speech library.
/// `download` has the app fetch the speech model, as the person at the desk would.
pub fn providers(app: &App, root: &Path, packaged: bool, download: bool) -> Vec<Value> {
    let begun = Instant::now();
    let mut told: Vec<Value> = Vec::new();
    let mut done = |step: &str, what: String| {
        println!("{:>6.1}s  {step}: {what}", begun.elapsed().as_secs_f32());
        told.push(json!({"step": step, "result": what}));
    };
    let traps = Traps::set(root);
    #[cfg(unix)]
    traps.works();
    let home = |name: &str, model: &[(&'static str, &str)]| {
        let home = Home {
            app,
            traps: &traps,
            folder: root.join(name),
            model: model.iter().map(|(k, v)| (*k, v.to_string())).collect(),
        };
        put(
            &home.content().join("rulesets/tide-rules.json"),
            RULES.as_bytes(),
        );
        put(
            &home.content().join("scenarios/night-dock.yaml"),
            SCENARIO.as_bytes(),
        );
        home
    };
    let open = |home: &Home| {
        let game = home.content().join("scenarios/night-dock.yaml");
        home.table("night", "night", &game)
    };
    // What a table with no answering model must still do.
    let plays_on = |table: &Table, ada: &mut Browser| {
        let seen = ada.does(table, "/api/examine", json!({"feature": "crate"}));
        assert!(seen.to_string().contains("It holds rope."), "{seen}");
        ada.does(table, "/api/take", json!({"item": "ledger"}));
        let state = ada.does(table, "/api/move", json!({"location": "vault"}));
        assert_eq!(state["location"]["id"], "vault", "{state}");
    };

    // A model on this computer, with a small one that decides what a line does.
    let model = Model::start();
    {
        let settings = [
            ("DM_PROVIDER", "routed"),
            ("DM_NARRATOR_MODEL", "the-teller"),
            ("DM_DECIDER_MODEL", "the-small-one"),
            ("DM_OLLAMA_URL", &model.address),
        ];
        let table = open(&home("ollama", &settings));
        let mut ada = Browser::sits(&table, "ada");
        let mut bram = Browser::sits(&table, "bram");
        model.set(|script| script.says = "Water slaps the boards.".into());
        let (status, state) = says(&mut ada, &table, "I listen.");
        assert_eq!(status, 200, "{state}");
        let both = ["I listen.", "Water slaps the boards."];
        assert_eq!(heard(&state), both);
        assert_eq!(heard(&bram.get(&table, "/api/state")), both);
        let asked = model.asked();
        for (path, _, _) in &asked {
            assert_eq!(path, "/api/chat");
        }
        let asked: Vec<&str> = asked
            .iter()
            .map(|(_, _, body)| body["model"].as_str().unwrap())
            .collect();
        assert!(asked.contains(&"the-small-one"), "{asked:?}");
        assert_eq!(asked.last(), Some(&"the-teller"), "{asked:?}");
        model.set(|script| {
            script.means = "Go to The Vault";
            script.says = "The vault is dry and dark.".into();
        });
        let (status, state) = says(&mut ada, &table, "I go to the vault.");
        assert_eq!(status, 200, "{state}");
        assert_eq!(state["location"]["id"], "vault", "{state}");
        model.set(|script| script.means = "");
        done(
            "A model on this computer",
            "it was heard at both seats, and a typed line moved the party".into(),
        );
    }

    // A service that needs a key.
    let service = format!("{}/v1", model.address);
    let keyed = [
        ("DM_PROVIDER", "openai"),
        ("DM_OPENAI_URL", service.as_str()),
        ("DM_OPENAI_KEY", KEY),
        ("DM_OPENAI_MODEL", "house-model"),
    ];
    let house = home("openai", &keyed);
    model.asked();
    {
        let table = open(&house);
        let mut gm = Browser::with(GM);
        gm.get(&table, "/api/state");
        let mut ada = Browser::sits(&table, "ada");
        let mut bram = Browser::sits(&table, "bram");
        model.set(|script| script.says = "A gull cries.".into());
        let (status, state) = says(&mut ada, &table, "I look up.");
        assert_eq!(status, 200, "{state}");
        assert_eq!(heard(&state), ["I look up.", "A gull cries."]);
        let asked = model.asked();
        assert!(!asked.is_empty());
        for (path, head, body) in &asked {
            assert_eq!(path, "/v1/chat/completions");
            assert!(head.contains(&format!("Authorization: Bearer {KEY}")));
            assert_eq!(head.matches(KEY).count(), 1);
            assert!(!body.to_string().contains(KEY), "the key is in a prompt");
        }
        for (browser, path) in [
            (&mut gm, "/api/state"),
            (&mut ada, "/api/state"),
            (&mut bram, "/api/state"),
        ] {
            let shown = browser.get(&table, path);
            assert!(!shown.to_string().contains(KEY), "a page was sent the key");
        }
        let world = gm.get(&table, "/api/gm/world");
        assert!(
            !world.to_string().contains(KEY),
            "the GM's desk was sent the key"
        );
        done(
            "A service with a key",
            "it answered, and the key went to that service alone".into(),
        );

        // The model proposes, and the table decides.
        ada.does(&table, "/api/examine", json!({"feature": "crate"}));
        for place in ["vault", "the-moon"] {
            let act = json!({"actions": [{"type": "move", "location": place}]});
            model.set(|script| script.says = format!("You are there.\n```json\n{act}\n```"));
            let (status, body) = says(&mut ada, &table, "Onward.");
            assert_eq!(status, 502, "{body}");
            let why = body["error"].as_str().unwrap_or_default();
            assert!(why.contains("Nobody moved"), "{body}");
            assert_eq!(body["state"]["location"]["id"], "pier");
            assert!(!body.to_string().contains("You are there."), "{body}");
        }
        let act = json!({"actions": [
            {"type": "take", "item": "ledger"},
            {"type": "objective", "name": "Open the vault", "status": "complete"},
        ]});
        let mut aim = |words: &str, said: &str| {
            model.set(|script| script.says = format!("{said}\n```json\n{act}\n```"));
            let (status, state) = says(&mut ada, &table, words);
            assert_eq!(status, 200, "{state}");
            assert_eq!(heard(&state).last().unwrap(), said);
            assert_eq!(state["pc"]["inventory"], json!([]), "a model gave an item");
            state["objectives"][0]["status"].clone()
        };
        assert_eq!(aim("I wait.", "Rain starts."), "open");
        let allow =
            json!({"op": "ai_permissions", "type": "ai_permissions", "allow": ["objective"]});
        gm.does(&table, "/api/gm/act", allow);
        assert_eq!(aim("I wait on.", "The rain stops."), "complete");
        done(
            "What a model may not do",
            "moves, a gift and a finished aim changed nothing until the GM allowed aims".into(),
        );

        // A reply that takes too long is stopped, and the other seat plays meanwhile.
        model.asked();
        model.set(|script| {
            script.slow = true;
            script.says = "Far too late.".into();
        });
        std::thread::scope(|scope| {
            let mut asking = ada.clone();
            let table = &table;
            let turn = scope.spawn(move || says(&mut asking, table, "I call out."));
            let waiting = Instant::now();
            while bram.get(table, "/api/state")["turn_pending"] != true
                || !model.script().asked.iter().any(|(_, _, body)| {
                    let question = body["messages"].to_string();
                    !question.contains(ASKING) && !question.contains("You check one thing")
                })
            {
                assert!(waiting.elapsed() < Duration::from_secs(30), "nobody asked");
                std::thread::sleep(Duration::from_millis(50));
            }
            let seen = bram.does(table, "/api/examine", json!({"feature": "crate"}));
            assert!(seen.to_string().contains("It holds rope."), "{seen}");
            ada.does(table, "/api/turn/stop", json!({}));
            let (status, body) = turn.join().unwrap();
            assert_eq!(status, 409, "{body}");
        });
        model.set(|script| script.slow = false);
        std::thread::sleep(Duration::from_millis(300));
        let state = ada.get(&table, "/api/state");
        assert!(!state.to_string().contains("Far too late."), "{state}");
        done(
            "Stop a slow reply",
            "the other seat played on, and the late words were not heard".into(),
        );

        // The service goes away, and comes back.
        model.set(|script| script.down = true);
        let (status, body) = says(&mut ada, &table, "Is anyone there?");
        assert_eq!(status, 502, "{body}");
        let why = body["error"].as_str().unwrap();
        assert!(why.contains("house-model did not answer"), "{why}");
        for private in [KEY, model.address.as_str()] {
            assert!(!body.to_string().contains(private), "{body}");
        }
        plays_on(&table, &mut ada);
        model.set(|script| {
            script.down = false;
            script.says = "The vault hums.".into();
        });
        let (status, state) = says(&mut ada, &table, "Is anyone there?");
        assert_eq!(status, 200, "{state}");
        assert_eq!(heard(&state).last().unwrap(), "The vault hums.");
    }
    {
        // Opened again without the model, by the person who runs it.
        let by_hand = Home {
            model: Vec::new(),
            folder: house.folder.clone(),
            ..house
        };
        let table = open(&by_hand);
        let state = Browser::with(GM).get(&table, "/api/state");
        assert_eq!(state["location"]["id"], "vault", "{state}");
        assert_eq!(heard(&state).last().unwrap(), "The vault hums.");
        let (status, _) = Browser::with(GM).send(&table, "GET", "/api/turn-status", "");
        assert_eq!(status, 200);
    }
    for path in every_file(&house.folder) {
        let bytes = std::fs::read(&path).unwrap();
        let found = bytes.windows(KEY.len()).any(|at| at == KEY.as_bytes());
        assert!(!found, "{} holds the key", path.display());
    }
    done(
        "A service that stops answering",
        "the line was kept, the buttons worked, it answered again later, the game opened \
         without it, and no file holds the key"
            .into(),
    );

    // Nobody chose a model, and none runs on this computer.
    {
        let nowhere = {
            let port = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", port.local_addr().unwrap())
        };
        let settings = [("DM_PROVIDER", "auto"), ("DM_OLLAMA_URL", nowhere.as_str())];
        let table = open(&home("nothing", &settings));
        let mut ada = Browser::sits(&table, "ada");
        let (status, state) = says(&mut ada, &table, "I listen.");
        assert_eq!(status, 200, "{state}");
        assert_eq!(heard(&state), ["I listen."]);
        plays_on(&table, &mut ada);
        done("No model", "the line was kept for a person as GM".into());
    }
    {
        let table = open(&home("scripted", &[("DM_PROVIDER", "scripted")]));
        let mut ada = Browser::sits(&table, "ada");
        let (status, state) = says(&mut ada, &table, "I listen.");
        assert_eq!(status, 200, "{state}");
        assert_eq!(heard(&state).len(), 2, "{state}");
        plays_on(&table, &mut ada);
        done("The scripted GM", "it answered with no model".into());
    }

    // A real one, when this program was started with its settings.
    let real: Vec<(&'static str, String)> = SETTINGS
        .iter()
        .filter_map(|name| Some((*name, std::env::var(name).ok()?)))
        .collect();
    if real.iter().any(|(name, _)| *name == "DM_PROVIDER") {
        let settings: Vec<(&'static str, &str)> =
            real.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let table = open(&home("real", &settings));
        let mut ada = Browser::sits(&table, "ada");
        let mut lines = Vec::new();
        for words in ["I look at the crate.", "I go to the vault."] {
            let (status, state) = says(&mut ada, &table, words);
            assert_eq!(status, 200, "{state}");
            let heard = heard(&state);
            let place = state["location"]["name"].as_str().unwrap();
            lines.push(format!("{words} [{place}] {}", heard.last().unwrap()));
        }
        assert_eq!(
            ada.get(&table, "/api/state")["location"]["id"],
            "vault",
            "{lines:?}"
        );
        done("A real model", lines.join(" / "));
    }

    dictation(&home, &open, packaged, download, &mut done);
    traps.untouched();
    told
}

/// A spoken line. The speech model is a download of 500 MB, so without it the app says
/// what is missing.
fn dictation<'a>(
    home: &impl Fn(&str, &[(&'static str, &str)]) -> Home<'a>,
    open: &impl Fn(&Home) -> Table,
    packaged: bool,
    download: bool,
    done: &mut impl FnMut(&str, String),
) {
    let speaks = |browser: &mut Browser, table: &Table| {
        let (status, reply) = browser.sends(table, "POST", "/api/transcribe", "audio/wav", CLIP);
        let reply: Value = serde_json::from_str(&reply).unwrap();
        (status, reply)
    };
    let quiet = home("quiet", &[]);
    let table = open(&quiet);
    let mut gm = Browser::with(GM);
    gm.get(&table, "/api/state");
    let mut ada = Browser::sits(&table, "ada");
    let ready = gm.get(&table, "/api/voice");
    assert_eq!(ready["ok"], false, "{ready}");
    let (status, refused) = speaks(&mut ada, &table);
    let why = refused["error"].as_str().unwrap().to_string();
    assert_eq!(status, 400, "{refused}");
    let missing = if packaged {
        "has not downloaded the dictation model"
    } else {
        "isn't installed in this copy"
    };
    assert!(why.contains(missing), "{why}");
    ada.does(&table, "/api/move", json!({"location": "vault"}));
    done(
        "Dictation without its model",
        "a player was told so, nothing was downloaded, and play went on".into(),
    );
    let understood = |said: &Value| {
        let words = said["text"].as_str().unwrap_or_default().to_lowercase();
        assert!(
            words.contains("vault") && words.contains("lamp"),
            "the speech model heard {said}"
        );
        words
    };
    if let Some(folder) = std::env::var("DM_PARAKEET_DIR").ok().filter(|_| packaged) {
        let given = home(
            "given",
            &[("DM_PARAKEET_DIR", &folder), ("DM_TABLE_MANUAL", "1")],
        );
        let table = open(&given);
        let mut ada = Browser::sits(&table, "ada");
        assert_eq!(ada.get(&table, "/api/voice")["ok"], true);
        let (status, said) = speaks(&mut ada, &table);
        assert_eq!(status, 200, "{said}");
        let words = understood(&said);
        assert!(heard(&ada.get(&table, "/api/state")).is_empty());
        done("Dictation", format!("heard: {words}"));
    }
    if download {
        // The person at the desk speaks first, and that starts the download.
        let (_, reply) = speaks(&mut gm, &table);
        assert!(reply["error"].as_str().unwrap().contains("Downloading"));
        let waiting = Instant::now();
        while gm.get(&table, "/api/voice")["ok"] != true {
            let state = gm.get(&table, "/api/voice");
            let detail = state["detail"].as_str().unwrap().to_string();
            assert!(!detail.contains("Could not"), "{detail}");
            assert!(waiting.elapsed() < Duration::from_secs(900), "{detail}");
            std::thread::sleep(Duration::from_secs(2));
        }
        let (status, said) = speaks(&mut ada, &table);
        assert_eq!(status, 200, "{said}");
        let words = understood(&said);
        done("Dictation after its download", format!("heard: {words}"));
    }
}
