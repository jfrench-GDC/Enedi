//! A table for the tests to play at, inside one process and with named dice.
//!
//! It reads one JSON request a line and answers each with one line. It is built
//! only for tests: no package holds it, and it adds nothing to the rules. Every
//! action goes through the same desk that a browser uses.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::path::Path;

use enedi_core::native_desk;
use enedi_core::native_host::{HttpMessage, NativeHost};
use enedi_core::scenario_seed::campaign_from_scenario;
use serde_json::{json, Map, Value};

const HOST: &str = "host-token";
const GUEST: &str = "guest-token";

struct Table {
    host: NativeHost,
    jars: HashMap<String, BTreeMap<String, String>>,
}

fn text(body: &Value, key: &str) -> String {
    body[key].as_str().unwrap_or("").to_string()
}

/// Open a table from its file. A browser that was there before keeps its cookies.
fn open(body: &Value, before: Option<Table>) -> Result<Table, String> {
    let jars = before.map(|table| table.jars).unwrap_or_default();
    let (scenario, id) = (text(body, "scenario"), text(body, "campaign"));
    let mut campaign = campaign_from_scenario(Path::new(&scenario), &id)?;
    if !body["seed"].is_null() {
        campaign["seed"] = body["seed"].clone();
    }
    let host = NativeHost::open(&text(body, "db"), &id, campaign)?.with_scenario(&scenario, false);
    host.follow_scenario()?;
    if !host.has_table_tokens() {
        host.request(json!({"op": "tokens", "host_token": HOST, "guest_token": GUEST}))?;
    }
    Ok(Table { host, jars })
}

impl Table {
    /// One request from someone's browser. `who` is a seat, or "gm".
    fn ask(&mut self, body: &Value) -> Result<Value, String> {
        let who = text(body, "who");
        let jar = self.jars.entry(who.clone()).or_default();
        let token = if who == "gm" { HOST } else { GUEST };
        jar.entry("dm_token".into()).or_insert(token.into());
        let cookies: Vec<String> = jar.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let sent = match &body["body"] {
            Value::Null => String::new(),
            sent => sent.to_string(),
        };
        let path = text(body, "path");
        let (path, query) = path.split_once('?').unwrap_or((&path, ""));
        let http = HttpMessage {
            method: if sent.is_empty() { "GET" } else { "POST" }.into(),
            path: path.into(),
            query: query.into(),
            headers: format!(
                "Cookie: {}\r\nContent-Type: application/json\r\n",
                cookies.join("; ")
            ),
            raw: sent.clone().into_bytes(),
            body: sent,
        };
        let reply = native_desk::handle(&self.host, &http).ok_or("the desk has no such page")?;
        for cookie in &reply.cookies {
            let pair = cookie.split(';').next().unwrap_or("");
            if let Some((name, value)) = pair.split_once('=') {
                jar.insert(name.trim().into(), value.trim().into());
            }
        }
        let said = serde_json::from_slice(&reply.body)
            .unwrap_or_else(|_| json!(String::from_utf8_lossy(&reply.body)));
        Ok(json!({"status": reply.status, "body": said}))
    }

    /// The campaign as the rules hold it, without the commands already settled.
    fn campaign(&self) -> Value {
        self.host.table()["campaigns"][&self.host.campaign_id].clone()
    }

    /// Lay out the campaign by hand, as a test's starting point.
    fn keep(&self, campaign: &Value) -> Result<Value, String> {
        let mut campaign = campaign.clone();
        let whole = self.host.snapshot();
        let log = &whole["campaigns"][&self.host.campaign_id]["session"]["command_log"];
        if campaign["session"].is_object() && !log.is_null() {
            campaign["session"]["command_log"] = log.clone();
        }
        self.host
            .request(json!({"op": "save", "campaign": campaign}))?;
        Ok(Value::Null)
    }
}

/// The opening screen of each seat when a book is tried out.
fn tried(document: &Value, table: &Value) -> Result<Value, String> {
    use enedi_core::journeys::desk::{Desk, Person};
    let people: Vec<Person> =
        serde_json::from_value(table["people"].clone()).map_err(|err| err.to_string())?;
    let desk = Desk::new(document, people, &text(table, "seed"))?;
    let seats = desk.people().iter().filter(|person| person.kind == "pc");
    seats
        .map(|person| Ok((person.id.clone(), desk.panel(&person.id)?)))
        .collect::<Result<Map<_, _>, String>>()
        .map(Value::Object)
}

/// A question to the rules that needs no table.
fn call(name: &str, args: &Value) -> Result<Value, String> {
    use enedi_core as core;
    let word = |at: usize| args[at].as_str().unwrap_or("");
    let json = |at: usize| args[at].to_string();
    let list = |value: Vec<core::procedure_diagnose::Diagnostic>| {
        let rows = value
            .iter()
            .map(|row| json!({"path": row.path, "message": row.message}));
        Value::from_iter(rows).to_string()
    };
    let said = match name {
        "apply_command" => core::executor::apply_command(&json(0), &json(1))?,
        "author" => core::compile_json(&json(0)).map_err(|err| err.to_string())?,
        "authoring_schema" => core::schema().to_string(),
        "bundle" => core::document::compile_bundle(&args[0]).to_string(),
        "complete" => core::executor::complete_command(&json(0), &json(1))?,
        "creation" => match word(0) {
            "check" => core::creation_plan::check(&args[1], &args[2]).to_string(),
            "form" => core::creation_plan::form(&args[1], &args[2]).to_string(),
            _ => {
                let found = core::creation_plan::faults(&args[1]);
                let rows = found
                    .iter()
                    .map(|row| json!({"path": row.path, "message": row.message}));
                Value::from_iter(rows).to_string()
            }
        },
        "dispatch" => core::try_it::dispatch(&args[0]).to_string(),
        "evaluate" => core::executor::evaluate(&json(0), word(1), word(2))?,
        "fingerprint" => core::replay::fingerprint(&json(0))?,
        "import_checks" => core::migration::import_checks(&args[0])?.to_string(),
        "input_faults" => list(core::procedure_diagnose::input_sources(&args[0])),
        "offers" => core::offers::offers(&json(0))?,
        "plan_book" => {
            let owners = serde_json::from_value(args[1].clone()).map_err(|err| err.to_string())?;
            core::book_plan::compile(&args[0], &owners, word(2)).to_string()
        }
        "rehearse" => {
            let plan = serde_json::from_value(args[0].clone()).map_err(|err| err.to_string())?;
            let case = serde_json::from_value(args[1].clone()).map_err(|err| err.to_string())?;
            core::rehearsal::rehearse(&plan, case)?.to_string()
        }
        "replay_logged" => core::executor::replay_logged(&json(0), &json(1))?,
        "replay_traverse" => core::replay::traverse(&json(0), &json(1))?,
        "resume" => core::executor::resume(&json(0), &json(1), false)?,
        "sheet_read" => core::sheet::read(&args[0], &args[1])?.to_string(),
        "sheet_write" => core::sheet::write(&args[0], &args[1], &args[2])?.to_string(),
        "split_outputs" => core::disclosure::split(&json(0))?,
        "tick" => core::executor::tick(&json(0))?,
        "unplayable" => list(core::procedure_diagnose::unplayable(&args[0])),
        "wave3" => core::wave3::document(word(0))?.to_string(),
        "zones" => {
            let gm = args[3].as_bool().unwrap_or(false);
            core::piles::project_zones(&args[0], &args[1], word(2), gm).to_string()
        }
        "host_plan" => core::document::host_plan(&args[0]).to_string(),
        "diagnose" => list(core::procedure_diagnose::diagnose(&args[0])),
        "problems" => json!(core::journeys::diagnose(&args[0])).to_string(),
        "run" => core::executor::start(
            &args[0].to_string(),
            args[1].as_str().unwrap_or(""),
            &args[2].to_string(),
            args[3].as_str().unwrap_or("table"),
            &args[4].to_string(),
            false,
        )?,
        "lower" => core::input_sources::lower(args[0].clone())?.to_string(),
        "try" => tried(&args[0], &args[1])?.to_string(),
        "gather" => core::journeys::gather(&args[0], &args[1], &args[2])?.to_string(),
        "expand" => core::journeys::expand(&args[0])?.to_string(),
        "revision" => json!(core::rules_file::revision(args[0].as_str().unwrap_or(""))).to_string(),
        "save_rules" => {
            let root = args[0].as_str().unwrap_or("");
            core::rules_file::save(Path::new(root), &args[1])?.to_string()
        }
        other => return Err(format!("no call named {other}")),
    };
    serde_json::from_str(&said).map_err(|err| err.to_string())
}

fn answer(tables: &mut HashMap<String, Table>, body: &Value) -> Result<Value, String> {
    let op = body["op"].as_str().unwrap_or("");
    let name = text(body, "table");
    match op {
        "call" => return call(&text(body, "name"), &body["args"]),
        "open" => {
            let before = tables.remove(&name);
            tables.insert(name, open(body, before)?);
            return Ok(Value::Null);
        }
        "close" => {
            tables.remove(&name);
            return Ok(Value::Null);
        }
        _ => {}
    }
    let table = tables.get_mut(&name).ok_or("that table is not open")?;
    match op {
        "ask" => table.ask(body),
        "campaign" => Ok(table.campaign()),
        "keep" => table.keep(&body["campaign"]),
        "dice" => {
            table.host.set_out_dice(&body["faces"]);
            Ok(Value::Null)
        }
        "request" => table.host.request(body["request"].clone()),
        other => Err(format!("no request named {other}")),
    }
}

fn main() {
    let mut tables = HashMap::new();
    let mut out = std::io::stdout();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let said = serde_json::from_str::<Value>(&line)
            .map_err(|err| err.to_string())
            .and_then(|body| answer(&mut tables, &body));
        let mut reply = Map::new();
        match said {
            Ok(value) => reply.insert("ok".into(), value),
            Err(why) => reply.insert("error".into(), json!(why)),
        };
        writeln!(out, "{}", Value::Object(reply)).expect("the test is listening");
        out.flush().expect("the test is listening");
    }
}
