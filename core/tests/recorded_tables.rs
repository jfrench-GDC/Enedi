//! Requirement 24: a built-in game's live table answers, saves and starts again
//! as it did when the Python table agreed. `engine/tests/record_table.py` keeps
//! what the table said. This starts the real host on a computer without Python.

use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use regex::{Captures, Regex};
use rusqlite::{types::ValueRef, Connection};
use serde_json::{json, Map, Value};

#[path = "support/recorded.rs"]
mod recorded;
use recorded::{change, files, read};

const STATS: &str = "ENEDI_RECORDED_STATS";

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn pattern(found: &'static OnceLock<Regex>, words: &str) -> &'static Regex {
    found.get_or_init(|| Regex::new(words).unwrap())
}

/// New ids, by the order they were first told in. The recording has its own.
struct Ids {
    folder: String,
    told: Vec<String>,
}

impl Ids {
    fn made() -> &'static Regex {
        static FOUND: OnceLock<Regex> = OnceLock::new();
        pattern(
            &FOUND,
            r"(^|[^0-9A-Za-z])([0-9a-f]{12}|\d{8}-\d{6}-[0-9a-f]{4})\b",
        )
    }

    /// Times, and where the host listens.
    fn passing() -> &'static Regex {
        static FOUND: OnceLock<Regex> = OnceLock::new();
        pattern(
            &FOUND,
            r"\d{4}-\d\d-\d\dT[0-9:.]+(?:Z|\+00:00)?|127\.0\.0\.1:\d+",
        )
    }

    fn plain(&mut self, text: &str) -> String {
        let mut text = text.replace(&self.folder, "$folder");
        if cfg!(windows) && text.contains("$folder") {
            text = text.replace('\\', "/");
        }
        let text = Self::made().replace_all(&text, |found: &Captures| {
            let at = self.told.iter().position(|id| *id == found[2]);
            let at = at.unwrap_or_else(|| {
                self.told.push(found[2].to_string());
                self.told.len() - 1
            });
            format!("{}n{at}", &found[1])
        });
        Self::passing().replace_all(&text, "then").into_owned()
    }

    /// Facts are read back from a save by their new ids. This puts them in the order of what
    /// they say, and those that say the same in the order they were told in.
    fn sort(&self, facts: &mut [Value]) {
        facts.sort_by_cached_key(|fact| {
            let mut says = fact.clone();
            let id = match &mut says {
                Value::Object(row) => row.get_mut("id").map(Value::take).unwrap_or_default(),
                _ => says.take(),
            };
            (
                Self::says(&says),
                self.told(id.as_str().unwrap_or_default()),
            )
        });
    }

    fn says(row: &Value) -> String {
        let text = row.to_string();
        let text = Self::made().replace_all(&text, "");
        Self::passing().replace_all(&text, "").into_owned()
    }

    fn told(&self, id: &str) -> Option<usize> {
        self.told.iter().position(|told| id.ends_with(told))
    }

    /// The rows by the names of their keys.
    fn named(&mut self, rows: &Map<String, Value>) -> Map<String, Value> {
        let rows = rows.iter().filter(|(key, _)| *key != "elapsed_s");
        rows.map(|(key, row)| (self.plain(key), row.clone()))
            .collect()
    }

    /// A save lists some rows by their new ids. This tells the new ids of a save in the order
    /// of what their rows say. Two lines with the same words come in the order they were said.
    fn meet(&mut self, save: &Value) {
        let mut met = Vec::new();
        Self::rows(&save["utterances"], &mut met);
        Self::rows(save, &mut met);
        let mut said: Vec<(&str, Vec<String>)> = Vec::new();
        for (id, says) in met {
            if self.told(id).is_some() {
                continue;
            }
            // `utt_1` and `qutt:utt_1` are the same line.
            let id = Self::made().find(id).unwrap().as_str();
            match said.iter_mut().find(|row| row.0 == id) {
                Some(row) => row.1.push(says),
                None => said.push((id, vec![says])),
            }
        }
        said.iter_mut().for_each(|row| row.1.sort());
        said.sort_by(|a, b| a.1.cmp(&b.1));
        for (id, _) in said {
            self.plain(id);
        }
    }

    fn rows<'a>(value: &'a Value, met: &mut Vec<(&'a str, String)>) {
        match value {
            Value::Object(rows) => {
                for (key, row) in rows {
                    if Self::made().is_match(key) {
                        met.push((key, Self::says(row)));
                    }
                    Self::rows(row, met);
                }
                if let Some(id) = value["id"].as_str().filter(|id| Self::made().is_match(id)) {
                    met.push((id, Self::says(value)));
                }
            }
            Value::Array(rows) => rows.iter().for_each(|row| Self::rows(row, met)),
            _ => {}
        }
    }

    /// What the recording's question is called at this table.
    fn here(&self, kept: &Ids, asked: &Value) -> Value {
        let asked = asked.to_string();
        let asked = Self::made().replace_all(&asked, |found: &Captures| {
            let at = kept.told.iter().position(|id| *id == found[2]);
            let ours = at.and_then(|at| self.told.get(at)).map(String::as_str);
            format!("{}{}", &found[1], ours.unwrap_or(&found[2]))
        });
        serde_json::from_str(&asked).unwrap()
    }
}

struct Compared<'a> {
    ours: &'a mut Ids,
    kept: &'a mut Ids,
    found: Vec<String>,
}

impl Compared<'_> {
    /// Collect every place the two differ, so that a failure names the field.
    fn look(&mut self, ours: &Value, kept: &Value, path: &str) {
        match (ours, kept) {
            (Value::Object(a), Value::Object(b)) => {
                let (a, b) = (self.ours.named(a), self.kept.named(b));
                for key in b.keys().filter(|key| !a.contains_key(*key)) {
                    self.found.push(format!("{path}.{key}: not there now"));
                }
                for (key, row) in &a {
                    match b.get(key) {
                        Some(kept) => self.look(row, kept, &format!("{path}.{key}")),
                        None => self.found.push(format!("{path}.{key}: not there before")),
                    }
                }
            }
            (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
                let mut both = [(a.clone(), &*self.ours), (b.clone(), &*self.kept)];
                if path.ends_with(".facts") {
                    both.iter_mut().for_each(|(rows, ids)| ids.sort(rows));
                }
                let [(a, _), (b, _)] = both;
                for (at, (a, b)) in a.iter().zip(&b).enumerate() {
                    self.look(a, b, &format!("{path}[{at}]"));
                }
            }
            (Value::String(a), Value::String(b)) if self.ours.plain(a) == self.kept.plain(b) => {}
            _ if ours == kept => {}
            _ => self.found.push(format!("{path}: now {ours}, kept {kept}")),
        }
    }
}

struct Browser {
    token: String,
    cookies: HashMap<String, String>,
}

impl Browser {
    fn ask(&mut self, addr: &str, path: &str, body: &Value) -> (u64, Value) {
        let mut stream = TcpStream::connect(addr).unwrap();
        let (method, body) = match body {
            Value::Null => ("GET", String::new()),
            body => ("POST", body.to_string()),
        };
        let cookies = self
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"));
        let cookies = cookies.collect::<Vec<_>>().join("; ");
        let (token, long) = (&self.token, body.len());
        let request = format!(
            "{method} {path}?k={token} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n\
             Cookie: {cookies}\r\nContent-Length: {long}\r\nConnection: close\r\n\r\n{body}"
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        let (head, body) = reply.split_once("\r\n\r\n").expect("an answer");
        for line in head.lines() {
            let Some((name, value)) = line.split_once(": ") else {
                continue;
            };
            if name.eq_ignore_ascii_case("set-cookie") {
                let (name, value) = value.split(';').next().unwrap().split_once('=').unwrap();
                self.cookies.insert(name.into(), value.into());
            }
        }
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, serde_json::from_str(body).unwrap())
    }
}

/// The games as Python played them, by their older rules. Their sounds and pictures are
/// still beside the shipped scenarios, so files of the same names stand in for those.
fn older() -> &'static Path {
    static SHELF: OnceLock<PathBuf> = OnceLock::new();
    SHELF.get_or_init(|| {
        let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine");
        let shelf = std::env::temp_dir().join(format!("enedi-older-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&shelf);
        for name in ["scenarios", "scenarios/fixtures", "rulesets"] {
            let to = shelf.join(name);
            std::fs::create_dir_all(&to).unwrap();
            for entry in std::fs::read_dir(engine.join("tests/python_games").join(name)).unwrap() {
                let from = entry.unwrap();
                if from.path().is_file() {
                    std::fs::copy(from.path(), to.join(from.file_name())).unwrap();
                }
            }
        }
        for folder in std::fs::read_dir(engine.join("scenarios")).unwrap() {
            let folder = folder.unwrap();
            let to = shelf.join("scenarios").join(folder.file_name());
            if !folder.path().is_dir() || to.is_dir() {
                continue;
            }
            std::fs::create_dir_all(&to).unwrap();
            for entry in std::fs::read_dir(folder.path()).unwrap() {
                std::fs::write(to.join(entry.unwrap().file_name()), "").unwrap();
            }
        }
        shelf
    })
}

struct Table {
    folder: PathBuf,
    host: Option<(Child, String)>,
}

impl Table {
    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        let root = older();
        command
            .env("DM_CONTENT", root.canonicalize().unwrap())
            .env("DM_PYTHON", "/no/python/here");
        // A rulebook that was changed or copied is in the author's own folder.
        if self.folder.join("rulesets").is_dir() {
            command.env("ENEDI_TABLE_CONTENT", &self.folder);
        }
        command
    }

    fn path(&self, name: &str) -> PathBuf {
        match name.strip_prefix("shipped/") {
            Some(name) => older().join("scenarios").join(name),
            None => self.folder.join(name),
        }
    }

    fn ids(&self) -> Ids {
        Ids {
            folder: self.folder.to_string_lossy().into_owned(),
            told: Vec::new(),
        }
    }

    fn close(&mut self) {
        if let Some((mut host, _)) = self.host.take() {
            host.kill().unwrap();
            host.wait().unwrap();
        }
    }

    fn open(&mut self, scenario: &str, gm: &Value) {
        self.close();
        let mut command = self.command(Path::new(env!("CARGO_BIN_EXE_enedi_host")));
        match gm.as_object() {
            Some(gm) => command.envs(gm.iter().map(|(key, value)| (key, text(value)))),
            None => command.env("DM_TABLE_MANUAL", "1"),
        };
        let mut host = command
            .args(["--campaign", "table", "--db"])
            .arg(self.folder.join("table.sqlite"))
            .arg("--scenario")
            .arg(self.path(scenario))
            .env("ENEDI_HOST_TOKEN", "host-of-this-test")
            .env("ENEDI_GUEST_TOKEN", "guest-of-this-test")
            .env("ENEDI_CATALOG_SEED", "5")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(host.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let addr = line.strip_prefix("enedi-host ").expect("a table").trim();
        self.host = Some((host, addr.to_string()));
    }

    /// Stats reads where the rulebooks are from its own surroundings, so it gets a process.
    fn stats(&self, save: &str, args: &Value) -> Value {
        let words = args.as_array().unwrap().iter().map(text);
        let mut args: Vec<String> = words.map(String::from).collect();
        if let Some(at) = args.iter().position(|word| word == "--scenario") {
            args[at + 1] = self.path(&args[at + 1]).to_string_lossy().into_owned();
        }
        let question = json!([self.folder.join(save), args]);
        let answer = self.folder.join("answer.json");
        let asked = self
            .command(&std::env::current_exe().unwrap())
            .args(["--exact", "stats_answers_in_a_process_of_its_own"])
            .env(STATS, json!([question, answer]).to_string())
            .output()
            .unwrap();
        assert!(
            asked.status.success(),
            "{}",
            String::from_utf8_lossy(&asked.stdout)
        );
        serde_json::from_slice(&std::fs::read(answer).unwrap()).unwrap()
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        self.close();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn stats_answers_in_a_process_of_its_own() {
    let Ok(asked) = std::env::var(STATS) else {
        return;
    };
    let asked: Value = serde_json::from_str(&asked).unwrap();
    let args = asked[0][1].as_array().unwrap().iter();
    let args: Vec<String> = args.map(|word| text(word).to_string()).collect();
    let root = older().join("scenarios");
    let answer = enedi_core::stats::query(text(&asked[0][0]), root.to_str().unwrap(), &args);
    let answer = answer.unwrap().unwrap_or_default();
    std::fs::write(text(&asked[1]), answer.to_string()).unwrap();
}

/// Every row of a save, by table, with written-out JSON opened.
fn rows(database: &Path) -> Value {
    let saved = Connection::open(database).unwrap();
    let mut named = saved
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap();
    let names = named.query_map([], |row| row.get::<_, String>(0)).unwrap();
    let mut tables = Map::new();
    for name in names.map(Result::unwrap) {
        let mut all = saved.prepare(&format!("SELECT * FROM \"{name}\"")).unwrap();
        let columns: Vec<String> = all.column_names().map(|key| key.to_string()).collect();
        let mut found = all.query([]).unwrap();
        let mut kept = Vec::new();
        while let Some(row) = found.next().unwrap() {
            let cells = columns.iter().enumerate();
            let cells = cells.map(|(at, key)| (key.clone(), cell(row.get_ref(at).unwrap())));
            kept.push(Value::Object(cells.collect()));
        }
        tables.insert(name, Value::Array(kept));
    }
    Value::Object(tables)
}

fn cell(value: ValueRef) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(number) => json!(number),
        ValueRef::Real(number) => json!(number),
        ValueRef::Blob(bytes) => {
            json!(bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
        }
        ValueRef::Text(text) => {
            let text = std::str::from_utf8(text).unwrap();
            let open = text.starts_with(['{', '[']);
            let opened = open.then(|| serde_json::from_str(text).ok()).flatten();
            opened.unwrap_or_else(|| json!(text))
        }
    }
}

/// Play one recorded table again. The count of questions, or the first difference.
fn play(name: &str, tape: &Value) -> Result<usize, String> {
    let unique = format!(
        "enedi-tape-{}-{}",
        std::process::id(),
        name.replace('/', "-")
    );
    let folder = std::env::temp_dir().join(unique);
    let mut table = Table { folder, host: None };
    for (file, words) in tape["files"].as_object().unwrap() {
        let file = table.folder.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text(words)).unwrap();
    }
    std::fs::create_dir_all(&table.folder).unwrap();
    let (mut ours, mut kept) = (table.ids(), table.ids());
    let mut browsers: Vec<Browser> = Vec::new();
    let mut told: HashMap<String, Value> = HashMap::new();
    let mut played = 0;
    for (at, step) in tape["steps"].as_array().unwrap().iter().enumerate() {
        if let Some(scenario) = step["open"].as_str() {
            table.open(scenario, &step["gm"]);
            continue;
        }
        let mut answered = |key: &str| {
            let before = told.remove(key).unwrap_or_default();
            let now = change(&before, &step["told"]);
            told.insert(key.into(), now.clone());
            now
        };
        let (answer, recorded, what) = if let Some(path) = step["ask"].as_str() {
            let who = step["who"].as_u64().unwrap() as usize;
            if who == browsers.len() {
                browsers.push(Browser {
                    token: text(&step["token"]).into(),
                    cookies: HashMap::new(),
                });
            }
            let body = ours.here(&kept, &step["body"]);
            let addr = &table.host.as_ref().unwrap().1;
            let (status, answer) = browsers[who].ask(addr, path, &body);
            played += 1;
            (
                json!([status, answer]),
                json!([step["status"], answered(&format!("{who} {path}"))]),
                format!("{path} {body}"),
            )
        } else if let Some(save) = step["rows"].as_str() {
            table.close();
            let answer = rows(&table.folder.join(save));
            ours.meet(&answer);
            kept.meet(&step["told"]);
            (answer, step["told"].clone(), save.to_string())
        } else {
            table.close();
            let args = ours.here(&kept, &step["stats"]);
            played += 1;
            let answer = table.stats(text(&step["save"]), &args);
            (answer, answered("stats"), args.to_string())
        };
        let mut compared = Compared {
            ours: &mut ours,
            kept: &mut kept,
            found: Vec::new(),
        };
        compared.look(&answer, &recorded, "");
        if !compared.found.is_empty() {
            compared.found.truncate(8);
            return Err(format!("step {at}, {what}: {:#?}", compared.found));
        }
    }
    Ok(played)
}

/// The games of a save, by rulebook.
fn rulebooks(tape: &Value) -> impl Iterator<Item = &str> {
    let steps = tape["steps"].as_array().unwrap().iter();
    let saves = steps.filter_map(|step| step["told"]["campaigns"].as_array());
    saves.flatten().filter_map(|game| game["ruleset"].as_str())
}

/// Every shipped game that has rules of its own.
fn shipped() -> BTreeSet<String> {
    let rules = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/table_rules.zip");
    let shelf = zip::ZipArchive::new(File::open(rules).unwrap()).unwrap();
    let names = shelf.file_names().map(|name| name.unwrap().into_owned());
    let names = names.filter_map(|name| Some(name.strip_suffix(".json")?.to_string()));
    names.filter(|name| !name.starts_with('_')).collect()
}

/// Every shipped game, and rulebooks edited or copied from them, start, play, save and
/// replay as they did when the Python rules agreed.
#[test]
fn requirement_24_every_shipped_game_plays_a_whole_table_without_python() {
    let games: Vec<_> = files("recorded_tables")
        .iter()
        .flat_map(|file| read(file))
        .collect();
    let recorded: BTreeSet<&str> = games.iter().flat_map(|game| rulebooks(&game.1)).collect();
    for name in shipped() {
        assert!(recorded.contains(&*name), "no table of {name} was recorded");
    }
    for copied in ["my-d20", "my-pool", "my-storyteller", "our-relay"] {
        assert!(
            recorded.contains(copied),
            "no table of {copied} was recorded"
        );
    }
    let next = AtomicUsize::new(0);
    let wrong = Mutex::new(Vec::new());
    std::thread::scope(|room| {
        for _ in 0..4 {
            room.spawn(|| {
                while let Some((name, tape)) = games.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match play(name, tape) {
                        Ok(played) => assert!(played > 0, "{name} asks nothing"),
                        Err(why) => wrong.lock().unwrap().push(format!("{name}, {why}")),
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Git ends lines with `\r\n` on Windows. A shipped rulebook that was only saved that way
/// is not an edited one.
#[test]
fn a_shipped_rulebook_with_windows_line_ends_plays_the_same() {
    let name = "test_a_live_table_plays_without_python_and_saves_what_python_saves[vampire_smoke]";
    let files = files("recorded_tables");
    let mut games = files.iter().flat_map(|file| read(file));
    let mut tape = games.find(|game| game.0.starts_with(name)).unwrap().1;
    let shelf = older().join("rulesets");
    let book = std::fs::read_to_string(shelf.join("vampire-masquerade.json")).unwrap();
    let book = book.replace("\r\n", "\n").replace('\n', "\r\n");
    tape["files"]["rulesets/vampire-masquerade.json"] = json!(book);
    assert!(play("windows-line-ends", &tape).unwrap() > 0);
}

/// The comparison leaves out new ids and times, and nothing else.
#[test]
fn a_different_save_is_noticed() {
    let save = |id: &str, hour: &str, hp: i64| {
        json!({"said": {format!("utt_{id}"): {"text": "Hello", "at": format!("2026-01-01T{hour}:00:00Z")}},
            "last": format!("utt_{id}"), "hp": hp})
    };
    let differ = |ours: &Value, kept: &Value| {
        let ids = || Ids {
            folder: "/a-folder".into(),
            told: Vec::new(),
        };
        let mut compared = Compared {
            ours: &mut ids(),
            kept: &mut ids(),
            found: Vec::new(),
        };
        compared.ours.meet(ours);
        compared.kept.meet(kept);
        compared.look(ours, kept, "");
        compared.found
    };
    let kept = save("0123456789ab", "10", 9);
    assert!(differ(&save("ba9876543210", "11", 9), &kept).is_empty());
    assert_eq!(differ(&save("ba9876543210", "11", 8), &kept).len(), 1);
    let mut other = save("ba9876543210", "11", 9);
    other["last"] = json!("utt_aaaaaaaaaaaa");
    other["said"]["utt_ba9876543210"]["text"] = json!("Goodbye");
    assert_eq!(differ(&other, &kept).len(), 2);
}
