//! M20. Several tables play the same deal, each with its own copy, and nobody learns
//! how another one did before all of them have finished.

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::sync::Arc;

use enedi_core::native_host::{serve, serve_forever, NativeHost};
use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, published, ref_to, refused_publication, resource, Project,
};
use crate::table::*;

/// Everybody is dealt four of twelve stones and then gathers points.
fn hunt(linked: Value) -> Value {
    let stones: Vec<String> = (1..=12).map(|n| format!("stone-{n}")).collect();
    let cards: Vec<Value> = (stones.iter())
        .map(|id| json!({"id": id, "label": id}))
        .collect();
    let gain = |more: i64| json!([adjust("gold", more, json!({}))]);
    book(
        "hunt",
        json!([
            action("dig", gain(1), json!({})),
            action("haul", gain(3), json!({})),
            action("rest", gain(0), json!({})),
        ]),
        json!({
            "resources": [resource("gold", 0, 9, "personal", json!({}))],
            "cards": cards,
            "zones": [
                {"id": "bag", "owner": "shared", "initial": stones},
                {"id": "hand", "owner": "personal", "initial": []},
            ],
            "presents": {"studio_piles": {"bag": "Bag", "hand": "Hand"}},
            "turns": {"phases": [{"id": "day", "label": "Day", "who": "each"}]},
            "scoring": {
                "lines": [{"id": "gold", "label": "Gold", "count": ref_to("resource.gold")}],
                "endings": [{"id": "rich", "label": "Somebody is rich", "last": "round",
                    "needs": [{"count": ref_to("resource.gold"), "is": "at_least", "than": 3}]}],
            },
            "journeys": {"version": 1, "cards": {"shuffled": ["bag"],
                "deals": [{"from": "bag", "to": "hand", "count": 4}]}},
            "linked": linked,
        }),
    )
}

/// The program that hosts a game, and the browsers at it.
struct Served {
    table: Project,
    port: u16,
    jars: BTreeMap<String, BTreeMap<String, String>>,
    links: BTreeMap<String, String>,
    sent: usize,
}

impl Served {
    fn new(linked: Value) -> Served {
        let seats = ["ada", "bo"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
        let table = published(&hunt(linked), Dice::Seed(1), &json!(seats), &Value::Null);
        let links = [("gm1", "host-token"), ("t1", "guest-token")];
        let links = links.map(|(who, token)| (who.to_string(), token.to_string()));
        let mut served = Served {
            table,
            port: 0,
            jars: BTreeMap::new(),
            links: links.into(),
            sent: 0,
        };
        served.restart();
        served
    }

    /// Start the program again from its file. The browsers keep their cookies.
    fn restart(&mut self) {
        let engine = &self.table.engine;
        let (file, key) = (engine.file.to_str().unwrap(), &engine.key);
        let host = NativeHost::open(file, key, json!({})).unwrap();
        let host = Arc::new(host.with_scenario(&engine.scenario(), false));
        let listener = serve(Arc::clone(&host), "127.0.0.1:0").unwrap();
        self.port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || serve_forever(host, listener));
    }

    /// One request. `who` is a seat and its table, such as `ada2`, or `gm1`.
    fn ask(&mut self, who: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let table = &who[who.len() - 1..];
        let link = match who.starts_with("gm") {
            true => &self.links[who],
            false => &self.links[&format!("t{table}")],
        };
        let jar = self.jars.entry(who.to_string()).or_default();
        jar.insert("dm_token".into(), link.clone());
        let cookies: Vec<String> = jar.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let sent = body.as_ref().map_or(String::new(), Value::to_string);
        let verb = if body.is_some() { "POST" } else { "GET" };
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        write!(
            stream,
            "{verb} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nCookie: {}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{sent}",
            self.port,
            cookies.join("; "),
            sent.len()
        )
        .unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        let (head, body) = reply.split_once("\r\n\r\n").unwrap();
        for cookie in head
            .lines()
            .filter_map(|line| line.strip_prefix("Set-Cookie: "))
        {
            let pair = cookie.split(';').next().unwrap().split_once('=').unwrap();
            jar.insert(pair.0.into(), pair.1.into());
        }
        let status = head[9..12].parse().unwrap();
        (status, serde_json::from_str(body).unwrap_or_default())
    }

    fn sit(&mut self, who: &str) {
        let seat = &who[..who.len() - 1];
        let (status, said) = self.ask(who, "/api/seats/claim", Some(json!({"seat": seat})));
        assert_eq!(status, 200, "{who}: {said}");
    }

    fn see(&mut self, who: &str) -> Value {
        let (status, said) = self.ask(who, "/api/state", None);
        assert_eq!(status, 200, "{who}: {said}");
        said
    }

    fn act(&mut self, who: &str, name: &str) -> (u16, Value) {
        self.sent += 1;
        let id = format!("h{}", self.sent);
        let body = json!({"type": "kernel_action", "action": name, "command_id": id});
        self.ask(who, "/api/act", Some(body))
    }

    /// One turn each at a table.
    fn round(&mut self, table: u8, ada: &str, bo: &str) {
        for (seat, name) in [("ada", ada), ("bo", bo)] {
            for name in [name, "end-turn"] {
                let (status, said) = self.act(&format!("{seat}{table}"), name);
                assert_eq!(status, 200, "{seat}{table} {name}: {}", said["error"]);
            }
        }
    }

    fn gm(&mut self, who: &str, id: &str, body: Value) -> Result<Value, String> {
        let body = merged(body, json!({"op": "linked", "command_id": id}));
        let (status, said) = self.ask(who, "/api/gm/act", Some(body));
        match status {
            200 => Ok(said["linked"].clone()),
            _ => Err(said["error"].as_str().unwrap_or("").to_string()),
        }
    }

    /// Deal to every table, and learn the links of the second one.
    fn deal(&mut self) {
        let shown = self.gm("gm1", "deal", json!({"do": "deal"})).unwrap();
        self.keep_links(&shown);
        for who in ["ada2", "bo2"] {
            self.sit(who);
        }
    }

    fn keep_links(&mut self, shown: &Value) {
        let links = &shown["tables"][1]["links"];
        let token = |link: &Value| link.s().split("k=").nth(1).unwrap().to_string();
        self.links.insert("t2".into(), token(&links["invite"]));
        self.links.insert("gm2".into(), token(&links["gm"]));
    }

    fn hand(&mut self, who: &str) -> Value {
        let zones = self.see(who)["authored"]["zones"].clone();
        by_id(&zones, "hand")["cards"].clone()
    }
}

#[test]
fn two_tables_play_one_deal_and_compare_when_both_are_done() {
    let mut at = Served::new(json!({"tables": 2, "rotate": true, "correct": true}));
    at.sit("ada1");
    at.sit("bo1");
    // Nobody plays before the deal, and nobody sits at two tables.
    let (status, said) = at.act("ada1", "dig");
    assert_eq!(status, 400, "{said}");
    assert!(said["error"].s().contains("seats every table"), "{said}");
    let name = |table: &str, seat: &str, name: &str| json!({"do": "name", "table": table, "seat": seat, "name": name});
    for (table, seat, who) in [("1", "ada", "Kim"), ("1", "bo", "Lee"), ("2", "ada", "Kim")] {
        at.gm("gm1", "", name(table, seat, who)).unwrap();
    }
    let why = at.gm("gm1", "d0", json!({"do": "deal"})).unwrap_err();
    assert!(why.contains("Kim sits twice"), "{why}");
    at.gm("gm1", "", name("2", "ada", "Max")).unwrap();
    at.gm("gm1", "", name("2", "bo", "Noa")).unwrap();
    assert_eq!(
        at.ask(
            "ada1",
            "/api/gm/act",
            Some(json!({"op": "linked", "do": "deal"}))
        )
        .0,
        403
    );
    at.deal();

    // The same seat has the same stones at both tables, and its neighbour others.
    let dealt = at.hand("ada1");
    assert_eq!(dealt.len(), 4, "{dealt}");
    assert_eq!(at.hand("ada2"), dealt);
    assert_ne!(at.hand("bo1"), dealt);
    at.round(1, "haul", "dig");
    assert_eq!(at.see("ada1")["status"], "ended");

    // The first table is done. Nobody is told how, also after a restart.
    at.round(2, "dig", "dig");
    at.restart();
    for who in ["ada2", "gm2", "ada1", "gm1"] {
        let linked = at.see(who)["linked"].clone();
        assert_eq!(linked["tables"][0]["state"], "done", "{who}: {linked}");
        assert_eq!(
            (&linked["open"], &linked["compared"]),
            (&json!(false), &Value::Null)
        );
    }
    let early = json!({"do": "correct", "table": "1", "side": "ada", "points": 9, "why": "x"});
    assert!(at.gm("gm1", "e", early).unwrap_err().contains("Table 2"));
    assert!(at
        .gm("gm1", "r", json!({"do": "release"}))
        .unwrap_err()
        .contains("Table 2"));
    assert_eq!(at.hand("ada2"), dealt, "what one table plays stays there");

    at.round(2, "haul", "haul");
    let linked = at.see("ada2")["linked"].clone();
    // As Ada 3 against 4, and as Bo 1 against 4. Ada of one table is Bo of the other.
    let ranking = linked["compared"]["ranking"].clone();
    let won = |row: &Value| (row["name"].s().to_string(), row["total"].clone());
    assert_eq!(won(&ranking[0]), ("Kim, Noa".into(), json!(2)), "{linked}");
    assert_eq!(won(&ranking[1]), ("Lee, Max".into(), json!(-2)));

    // One correction counts once and leaves both games as they were played.
    let log = |at: &Served| {
        let host = NativeHost::open(
            at.table.engine.file.to_str().unwrap(),
            &at.table.engine.key,
            json!({}),
        );
        host.unwrap().snapshot()["campaigns"][&at.table.engine.key]["session"].clone()
    };
    let before = log(&at);
    let fix =
        json!({"do": "correct", "table": "1", "side": "bo", "points": 7, "why": "Miscounted"});
    at.gm("gm1", "fix", fix.clone()).unwrap();
    let fixed = at.gm("gm2", "fix", fix).unwrap()["compared"].clone();
    assert_eq!(fixed["changes"].len(), 1, "{fixed}");
    assert_eq!(fixed["ranking"][0]["name"], "Lee, Max");
    assert_eq!(fixed["ranking"][0]["total"], 4);
    assert_eq!(log(&at), before);

    // The next game starts from Table 1, for everybody.
    let (status, said) = at.ask("gm2", "/api/reset", Some(json!({})));
    assert!(
        status == 400 && said["error"].s().contains("Table 1"),
        "{said}"
    );
}

#[test]
fn a_table_that_never_finishes_does_not_hold_up_the_rest() {
    let mut at = Served::new(json!({"tables": 2, "score": "places", "release": "gm",
        "missing": "last"}));
    at.sit("ada1");
    at.sit("bo1");
    at.deal();
    at.round(1, "haul", "dig");
    let (status, _) = at.ask("gm1", "/api/reset", Some(json!({})));
    assert_eq!(status, 400, "the other table still plays");
    at.gm("gm1", "gone", json!({"do": "missing", "table": "2"}))
        .unwrap();
    let shown = at.see("ada1")["linked"].clone();
    assert_eq!(
        (&shown["open"], &shown["tables"][1]["state"]),
        (&json!(false), &json!("missing"))
    );
    at.gm("gm1", "open", json!({"do": "release"})).unwrap();
    let shown = at.see("bo1")["linked"].clone();
    // Nobody is better than a table that is not there counts as level with the worst.
    assert!(
        shown["compared"]["ranking"]
            .rows()
            .iter()
            .all(|row| row["total"] == 1),
        "{shown}"
    );
    let (status, said) = at.ask("gm1", "/api/reset", Some(json!({})));
    assert_eq!(status, 200, "{said}");
    assert_eq!(at.see("ada1")["linked"]["stage"], "setting");
}

#[test]
fn a_game_can_be_played_at_one_table_after_all() {
    let mut at = Served::new(json!({"tables": 2}));
    at.sit("ada1");
    at.sit("bo1");
    at.gm("gm1", "a", json!({"do": "alone"})).unwrap();
    at.round(1, "haul", "dig");
    let seen = at.see("ada1");
    assert!(
        seen["status"] == "ended" && seen["linked"].is_null(),
        "{}",
        seen["linked"]
    );
    let mut odd = hunt(json!({"tables": 1}));
    odd["procedures"]["scoring"] = Value::Null;
    let faults = text(refused_publication(&odd));
    assert!(
        faults.contains("two to eight") && faults.contains("something to compare"),
        "{faults}"
    );
}
