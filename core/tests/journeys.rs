//! Authored journeys at a table: offered, played, refused, reloaded, replayed.
//! The driver below is the host's part and nothing more. It keeps the state a
//! receipt returns and passes it back.
use enedi_core::executor::{apply_command, resume};
use enedi_core::journeys::{bring, diagnose, expand, gather, misshapen};
use enedi_core::offers::offers;
use serde_json::{json, Map, Value};

struct Desk {
    doc: Value,
    state: Map<String, Value>,
    cast: Value,
    facts: Vec<String>,
    seed: String,
    rolls: Vec<i64>,
    count: usize,
}

impl Desk {
    fn new(authored: Value) -> Self {
        assert_eq!(
            diagnose(&authored),
            vec![],
            "the authored document is sound"
        );
        Self {
            doc: expand(&authored).unwrap(),
            state: Map::new(),
            cast: json!({
                "ada": {"kind": "pc", "name": "Ada", "location": "here", "alive": true, "hidden": false},
                "bo": {"kind": "pc", "name": "Bo", "location": "here", "alive": true, "hidden": false}
            }),
            facts: Vec::new(),
            seed: "seven".into(),
            rolls: Vec::new(),
            count: 0,
        }
    }

    fn with(mut self, id: &str, row: Value) -> Self {
        self.cast[id] = row;
        self
    }

    fn journey(&self) -> Value {
        let mut journey = self.state.get("journey").cloned().unwrap_or(json!({}));
        journey["cast"] = self.cast.clone();
        journey["seed"] = json!(self.seed);
        journey
    }

    fn by_id(&self, list: &str) -> Value {
        let mut out = Map::new();
        for row in self.doc[list].as_array().into_iter().flatten() {
            out.insert(row["id"].as_str().unwrap().into(), row.clone());
        }
        Value::Object(out)
    }

    fn view(&self, actor: &str) -> Value {
        let people: Vec<Value> = self
            .cast
            .as_object()
            .unwrap()
            .iter()
            .map(|(id, row)| {
                let mut row = row.clone();
                row["id"] = json!(id);
                row
            })
            .collect();
        json!({
            "actor": actor, "kind": self.cast[actor]["kind"], "present": true, "alive": true,
            "ended": false, "location": self.cast[actor]["location"],
            "seats": people.iter().filter(|row| row["kind"] == "pc").collect::<Vec<_>>(),
            "scene_actors": people,
            "procedures": self.doc["procedures"], "presents": self.doc["presents"],
            "resources": self.by_id("resources"), "tracks": self.by_id("tracks"),
            "zones": self.state.get("zones").cloned().unwrap_or(json!({})),
            "zone_meta": self.doc.get("zones").cloned().unwrap_or(json!([])),
            "cards": self.doc.get("cards").cloned().unwrap_or(json!([])),
            "values": self.state.get("values").cloned().unwrap_or(json!({})),
            "conditions": self.state.get("conditions").cloned().unwrap_or(json!([])),
            "condition_meta": self.doc.get("conditions").cloned().unwrap_or(json!([])),
            "profile": {}, "known_facts": self.facts, "scenario_facts": self.story_facts(),
            "done_procs": [], "journeys": self.doc["journeys"], "journey": self.journey()
        })
    }

    fn story_facts(&self) -> Vec<String> {
        self.doc["facts"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| row["id"].as_str().unwrap().to_string())
            .collect()
    }

    fn panel(&self, actor: &str) -> Value {
        serde_json::from_str(&offers(&self.view(actor).to_string()).unwrap()).unwrap()
    }

    fn offer(&self, actor: &str, action: &str) -> Option<Value> {
        self.panel(actor)["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == action)
            .cloned()
    }

    fn blocked(&self, actor: &str, action: &str) -> String {
        self.offer(actor, action)
            .unwrap_or_else(|| panic!("{action} is offered"))["blocked"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn session(&self) -> Value {
        let mut session = Value::Object(self.state.clone());
        session["document"] = self.doc.clone();
        session["journey"] = self.journey();
        session["seats"] = json!(["ada", "bo"]);
        session["facts"] = json!(self.facts);
        session["external_roller"] = json!(true);
        session
    }

    fn keep(&mut self, body: &Value) {
        self.state = body["receipt"]["state"].as_object().unwrap().clone();
        for (id, place) in self.state["journey"]["at"]
            .as_object()
            .into_iter()
            .flatten()
        {
            self.cast[id]["location"] = place.clone();
        }
        for fact in body["receipt"]["grants"].as_array().unwrap() {
            self.facts.push(fact.as_str().unwrap().into());
        }
    }

    /// Play to the end, answering each choice and each roll in turn.
    fn play(
        &mut self,
        actor: &str,
        action: &str,
        target: Option<&str>,
        answers: &[&str],
    ) -> Result<Value, String> {
        self.count += 1;
        let mut command = json!({
            "schema": 1, "type": "play", "procedure": action, "actor": actor,
            "view": self.view(actor), "inputs": {"actor": actor}, "facts": self.story_facts(),
            "id": format!("command-{}", self.count)
        });
        if let Some(target) = target {
            command["target"] = json!(target);
        }
        let raw = apply_command(&self.session().to_string(), &command.to_string())?;
        let mut body: Value = serde_json::from_str(&raw).unwrap();
        let mut answers = answers.iter();
        loop {
            match body["status"].as_str().unwrap() {
                "waiting_roll" => {
                    let waiting = &body["waiting"];
                    let faces: Vec<i64> = (0..waiting["count"].as_i64().unwrap())
                        .map(|_| self.rolls.remove(0))
                        .collect();
                    let raw = resume(
                        &body["session"].to_string(),
                        &json!({"faces": faces}).to_string(),
                        false,
                    )?;
                    body = serde_json::from_str(&raw).unwrap();
                    body = serde_json::from_str(&enedi_core::executor::complete_command(
                        &body.to_string(),
                        &command.to_string(),
                    )?)
                    .unwrap();
                }
                "waiting_choice" => {
                    let answer = answers.next().unwrap_or_else(|| {
                        panic!("{action} asks for a choice: {}", body["waiting"])
                    });
                    let mut session = body["session"].clone();
                    // A pause is saved and reopened between the two commands.
                    session = serde_json::from_str(&session.to_string()).unwrap();
                    let mut next = json!({"schema": 1, "type": "answer",
                        "choice": {"option": answer}, "facts": self.story_facts()});
                    if target.is_some() {
                        next["view"] = command["view"].clone();
                    }
                    body = serde_json::from_str(&apply_command(
                        &session.to_string(),
                        &next.to_string(),
                    )?)
                    .unwrap();
                }
                "completed" => break,
                other => return Err(format!("{other}: {}", body["reason"])),
            }
        }
        assert!(answers.next().is_none(), "every answer was asked for");
        self.keep(&body);
        Ok(body)
    }

    fn end_turn(&mut self) -> Result<Value, String> {
        let raw = apply_command(
            &self.session().to_string(),
            &json!({"schema": 1, "type": "end_turn", "facts": self.story_facts()}).to_string(),
        )?;
        let body: Value = serde_json::from_str(&raw).unwrap();
        self.keep(&body);
        Ok(body)
    }

    fn value(&self, actor: &str, resource: &str) -> i64 {
        self.panel(actor)["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == resource)
            .unwrap()["current"]
            .as_i64()
            .unwrap()
    }

    fn clock(&self, track: &str) -> i64 {
        self.panel("ada")["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == track)
            .unwrap()["current"]
            .as_i64()
            .unwrap()
    }

    fn refuses(&mut self, actor: &str, action: &str, target: Option<&str>) -> String {
        let before = json!(self.state);
        let reason = self.play(actor, action, target, &[]).unwrap_err();
        assert_eq!(json!(self.state), before, "a refusal changes nothing");
        reason
    }
}

fn base(journeys: Value) -> Value {
    json!({
        "version": 1, "revision": "1",
        "resources": [
            {"id": "coin", "label": "Coin", "min": 0, "max": 20, "initial": 3, "owner": "personal"},
            {"id": "grit", "label": "Grit", "min": 0, "max": 10, "initial": 6, "owner": "personal"},
            {"id": "store", "label": "Store", "min": 0, "max": 20, "initial": 5, "owner": "shared"},
            {"id": "wits", "label": "Wits", "min": 0, "max": 10, "initial": 2, "owner": "personal"}
        ],
        "tracks": [
            {"id": "tide", "label": "Tide", "min": 0, "max": 3, "initial": 0},
            {"id": "deeds", "label": "Deeds", "min": 0, "max": 9, "initial": 0, "owner": "personal"}
        ],
        "conditions": [{"id": "wet", "label": "Wet"}, {"id": "stunned", "label": "Stunned"}],
        "facts": [{"id": "key", "label": "The key", "type": "fact"},
                  {"id": "name", "label": "A name", "type": "fact"}],
        "procedures": [
            {"id": "study", "label": "Study", "player_action": true,
             "steps": [{"op": "advance", "track": "deeds", "amount": 2}]},
            {"id": "signal", "label": "Signal", "player_action": true,
             "steps": [{"op": "adjust", "resource": "store", "amount": {"lit": 1}}]}
        ],
        "journeys": journeys
    })
}

fn world() -> Value {
    json!({
        "climates": {"dry": {"label": "Dry"}, "storm": {"label": "Storm"}},
        "places": {
            "quay": {"name": "The quay", "climate": "dry", "connections": [
                {"to": "tower", "label": "Climb the stair",
                 "cost": [{"resource": "coin", "amount": 2}, {"resource": "store", "amount": 1}],
                 "needs": [{"is": "fact", "fact": "key"}]},
                {"to": "cave", "directed": true}
            ]},
            "tower": {"name": "The tower", "climate": "storm",
                      "enter": [{"do": "clock", "track": "tide", "by": 1},
                                {"do": "status", "status": "wet", "turns": 2}]},
            "cave": {"name": "The cave", "climate": "dry"}
        }
    })
}

fn travelling() -> Value {
    gather(
        &base(json!({"version": 1, "travel": {"start": "quay"},
                     "climates": [{"id": "storm", "each_turn": [
                         {"do": "change", "resource": "grit", "by": -1}]}]})),
        &world(),
        &json!({}),
    )
    .unwrap()
}

#[test]
fn travel_follows_one_place_graph() {
    let mut desk = Desk::new(travelling());
    assert_eq!(desk.panel("ada")["journey"]["place"]["name"], "The quay");
    assert_eq!(
        desk.blocked("ada", "travel-quay-tower"),
        "You have not learned enough yet"
    );
    desk.refuses("ada", "travel-quay-tower", None);
    assert!(desk.offer("ada", "travel-tower-quay").is_none());
    assert_eq!(
        desk.refuses("ada", "travel-tower-quay", None),
        "That is not possible here"
    );
    desk.facts.push("key".into());
    desk.play("ada", "travel-quay-tower", None, &[]).unwrap();
    assert_eq!(desk.value("ada", "coin"), 1, "their own coin");
    assert_eq!(desk.value("ada", "store"), 4, "and the shared store");
    assert_eq!(desk.value("bo", "coin"), 3, "nobody else pays");
    assert_eq!(desk.clock("tide"), 1, "arriving moves the clock");
    let seen = desk.panel("ada");
    assert_eq!(seen["journey"]["place"]["id"], "tower");
    assert_eq!(seen["journey"]["climate"]["label"], "Storm");
    assert_eq!(seen["journey"]["statuses"], json!(["Wet"]));
    assert_eq!(desk.panel("bo")["journey"]["place"]["id"], "quay");
    // The way back exists because the connection is not one way.
    assert_eq!(
        desk.blocked("ada", "travel-tower-quay"),
        "Insufficient Coin"
    );
    // The storm is felt only where it is.
    desk.end_turn().unwrap();
    assert_eq!(desk.value("ada", "grit"), 5);
    assert_eq!(desk.value("bo", "grit"), 6);
    // One way means there is no way back.
    desk.play("bo", "travel-quay-cave", None, &[]).unwrap();
    assert!(desk.offer("bo", "travel-cave-quay").is_none());
}

/// The same travel, played through the desk of a table that Rust hosts.
#[test]
fn a_hosted_table_travels_the_authored_map() {
    use enedi_core::native_host::NativeHost;
    let dir = std::env::temp_dir().join(format!("enedi-journey-host-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let place = |id: &str| json!({"id": id, "name": id, "description": "Wet boards."});
    let scenario = json!({
        "id": "map", "title": "Map", "starting_location": "quay",
        "locations": [place("quay"), place("tower"), place("cave")],
        "facts": [{"id": "key", "text": "The key.", "known_by": ["ada", "bo"]}],
        "party": [{"id": "ada", "name": "Ada"}, {"id": "bo", "name": "Bo"}],
    });
    let beside = json!({"procedures": travelling()});
    let campaign = enedi_core::scenario_seed::campaign_from_parts(
        std::path::Path::new("map.yaml"),
        Some(scenario),
        beside.as_object().unwrap(),
        "map",
    )
    .unwrap();
    let path = dir.join("table.sqlite");
    let host = NativeHost::open(path.to_str().unwrap(), "map", campaign).unwrap();
    let mut turn = 0;
    let mut act = |seat: &str, kind: &str, action: &str| {
        turn += 1;
        host.request(json!({"op": "submit", "connection_id": seat, "command": {
            "type": kind, "schema": 1, "id": format!("turn-{turn}"), "procedure": action,
            "actor": seat, "inputs": {}}}))
            .unwrap()
    };
    let saved = || host.snapshot()["campaigns"]["map"].clone();
    let value = |seat: &str, id: &str| {
        saved()["session"]["values"][format!("[\"{seat}\", \"{id}\"]")].clone()
    };
    for seat in ["ada", "bo"] {
        host.request(json!({"op": "join", "connection_id": seat, "seat": seat,
            "claim_id": format!("claim-{seat}")}))
            .unwrap();
    }
    let went = act("ada", "play", "travel-quay-tower");
    assert_eq!(went["code"], "APPLIED", "{went}");
    assert_eq!(value("ada", "coin"), 1);
    assert_eq!(saved()["session"]["journey"]["at"]["ada"], "tower");
    assert_eq!(saved()["current_location"], "quay", "Bo is still there");
    let twice = act("ada", "play", "travel-quay-tower");
    assert_eq!(twice["code"], "REFUSED", "{twice}");
    assert_eq!(act("ada", "end_turn", "")["code"], "APPLIED");
    assert_eq!(value("ada", "grit"), 5, "the storm is felt where it is");
    let went = act("bo", "play", "travel-quay-tower");
    assert_eq!(went["code"], "APPLIED", "{went}");
    assert_eq!(saved()["current_location"], "tower");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_story_move_and_a_table_move_agree() {
    let mut desk = Desk::new(travelling());
    desk.play("bo", "travel-quay-cave", None, &[]).unwrap();
    desk.cast["bo"]["location"] = json!("tower");
    assert_eq!(desk.panel("bo")["journey"]["place"]["id"], "tower");
    assert!(desk.offer("bo", "travel-tower-quay").is_some());
}

fn growing() -> Value {
    base(json!({"version": 1, "rewards": [
        {"id": "second", "label": "Second circle", "limit": 1,
         "needs": [{"is": "clock", "track": "deeds", "at_least": 4}],
         "gives": [{"do": "grant", "ability": "signal"}],
         "choose": [{"id": "body", "label": "Body", "gives": [{"do": "change", "resource": "grit", "by": 2}]},
                    {"id": "mind", "label": "Mind", "gives": [{"do": "change", "resource": "wits", "by": 1}]}]},
        {"id": "train", "label": "Train", "limit": 2,
         "cost": [{"resource": "coin", "amount": 1}],
         "gives": [{"do": "change", "resource": "wits", "by": 1}]}
    ]}))
}

#[test]
fn levels_are_claimed_once_and_budgets_are_spent() {
    let mut desk = Desk::new(growing());
    assert!(desk.offer("ada", "signal").is_none(), "not granted yet");
    desk.refuses("ada", "signal", None);
    assert_eq!(desk.blocked("ada", "reward-second"), "Deeds must reach 4");
    desk.play("ada", "study", None, &[]).unwrap();
    desk.refuses("ada", "reward-second", None);
    desk.play("ada", "study", None, &[]).unwrap();
    assert_eq!(
        desk.play("ada", "reward-second", None, &["luck"])
            .unwrap_err(),
        "Unknown option"
    );
    desk.play("ada", "reward-second", None, &["mind"]).unwrap();
    assert_eq!(desk.value("ada", "wits"), 3);
    assert_eq!(
        desk.value("ada", "grit"),
        6,
        "the other choice is not taken"
    );
    assert!(desk.offer("ada", "reward-second").is_none(), "claimed once");
    assert_eq!(desk.blocked("ada", "signal"), "");
    assert!(
        desk.offer("bo", "signal").is_none(),
        "only the one who earned it"
    );
    desk.play("ada", "signal", None, &[]).unwrap();
    assert_eq!(desk.value("ada", "store"), 6);
    desk.play("bo", "reward-train", None, &[]).unwrap();
    desk.play("bo", "reward-train", None, &[]).unwrap();
    assert_eq!(desk.value("bo", "coin"), 1);
    assert_eq!(desk.value("bo", "wits"), 4);
    assert!(desk.offer("bo", "reward-train").is_none());
}

fn talking() -> Value {
    base(json!({"version": 1, "topics": [
        {"id": "ask", "label": "Ask about the lamp", "person": "keeper", "limit": 1,
         "cost": [{"resource": "coin", "amount": 1, "refund": true}],
         "boost": {"resource": "grit", "max": 2, "adds": 3},
         "check": {"dice": {"count": 1, "sides": 6}, "plus": ["wits"], "against": 8},
         "success": [{"do": "learn", "fact": "key"}],
         "failure": [{"do": "clock", "track": "tide", "by": 1}],
         "says": "It was never lit."},
        {"id": "press", "label": "Press them", "person": "keeper",
         "needs": [{"is": "fact", "fact": "key"}],
         "gives": [{"do": "change", "resource": "store", "by": 2}]}
    ]}))
}

fn keeper() -> Value {
    json!({"kind": "npc", "name": "Someone", "location": "here", "alive": true, "hidden": false})
}

#[test]
fn a_topic_is_checked_paid_for_and_remembered() {
    let mut desk = Desk::new(talking()).with("keeper", keeper());
    assert_eq!(desk.blocked("ada", "talk-ask"), "");
    assert_eq!(
        desk.blocked("ada", "talk-press"),
        "You have not learned enough yet"
    );
    desk.rolls = vec![1];
    let lost = desk.play("ada", "talk-ask", None, &["0"]).unwrap();
    assert_eq!(lost["outputs"]["success"], false);
    assert_eq!(desk.value("ada", "coin"), 3, "the coin comes back");
    assert_eq!(desk.clock("tide"), 1);
    desk.rolls = vec![2];
    let won = desk.play("bo", "talk-ask", None, &["2"]).unwrap();
    assert_eq!(won["outputs"]["success"], true, "2 + 2 wits + 6 spent");
    assert_eq!(desk.value("bo", "coin"), 2);
    assert_eq!(desk.value("bo", "grit"), 4);
    assert!(won["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["id"] == "say" && row["payload"]["text"] == "It was never lit."));
    desk.play("bo", "talk-press", None, &[]).unwrap();
    assert_eq!(desk.value("ada", "store"), 7);
}

#[test]
fn a_topic_needs_its_person_not_their_name() {
    let mut desk = Desk::new(talking()).with("keeper", keeper());
    desk.cast["keeper"]["name"] = json!("Renamed");
    assert!(desk.offer("ada", "talk-ask").is_some());
    desk.cast["keeper"]["hidden"] = json!(true);
    assert!(desk.offer("ada", "talk-ask").is_none());
    desk.refuses("ada", "talk-ask", None);
    desk.cast["keeper"]["hidden"] = json!(false);
    desk.cast["keeper"]["location"] = json!("elsewhere");
    assert!(desk.offer("ada", "talk-ask").is_none());
}

/// The author says which things wait for a quiet moment and which need a fight.
#[test]
fn a_foe_beside_you_closes_what_the_author_says_it_does() {
    let mut doc = fighting();
    doc["journeys"]["topics"] = json!([
        {"id": "chat", "label": "Chat", "person": "keeper", "needs": [{"is": "foe", "not": true}],
         "gives": [{"do": "change", "resource": "store", "by": 1}]},
        {"id": "plead", "label": "Plead", "person": "keeper", "needs": [{"is": "foe"}]},
        {"id": "nod", "label": "Nod", "person": "keeper"}
    ]);
    let (clear, foe) = ("Only while a foe is on you", "Not while a foe is on you");
    let mut desk = Desk::new(doc).with("keeper", keeper()).with("beast", eel());
    let told =
        |desk: &Desk| ["chat", "plead", "nod"].map(|id| desk.blocked("ada", &format!("talk-{id}")));
    assert_eq!(told(&desk), [foe, "", ""]);
    assert_eq!(desk.refuses("ada", "talk-chat", None), foe);
    // A foe nobody has seen is not given away, and one elsewhere holds nobody up.
    for (key, away, back) in [
        ("hidden", json!(true), json!(false)),
        ("location", json!("elsewhere"), json!("here")),
        ("alive", json!(false), json!(true)),
    ] {
        desk.cast["beast"][key] = away;
        assert_eq!(told(&desk), ["", clear, ""], "{key}");
        desk.cast["beast"][key] = back;
        assert_eq!(told(&desk), [foe, "", ""], "{key}");
    }
    desk.cast["beast"]["alive"] = json!(false);
    desk.play("ada", "talk-chat", None, &[]).unwrap();
}

#[test]
fn clocks_schedules_and_tables_have_consequences() {
    let mut doc = base(json!({"version": 1,
        "climates": [{"id": "gale", "label": "Gale", "bonuses": [{"to": "reward-forage", "by": -2}]}],
        "statuses": [{"id": "wet", "each_turn": [{"do": "change", "resource": "grit", "by": -1}]}],
        "alarms": [{"id": "flood", "track": "tide", "at": 3, "resets": true, "says": "Water.",
                    "gives": [{"do": "climate", "climate": "gale"},
                              {"do": "status", "status": "wet", "turns": 1},
                              {"do": "change", "resource": "store", "by": -2}]}],
        "beats": [{"id": "moon", "label": "Moon", "turns": 1,
                   "needs": [{"is": "climate", "climate": "gale", "not": true}],
                   "gives": [{"do": "clock", "track": "tide", "by": 1}]}],
        "tables": [{"id": "finds", "label": "Finds", "dice": {"count": 1, "sides": 4}, "rows": [
            {"from": 1, "to": 3, "label": "Nothing much", "gives": [{"do": "change", "resource": "coin", "by": 1}]},
            {"from": 4, "to": 4, "label": "A name", "gives": [{"do": "learn", "fact": "name"}]}]}],
        "rewards": [{"id": "forage", "label": "Forage",
                     "check": {"dice": {"count": 1, "sides": 6}, "against": 3},
                     "success": [{"do": "table", "table": "finds"}]}]
    }));
    let mut desk = Desk::new(doc.clone());
    desk.rolls = vec![3, 4];
    desk.play("ada", "reward-forage", None, &[]).unwrap();
    assert_eq!(desk.facts, ["name"]);
    desk.end_turn().unwrap();
    desk.end_turn().unwrap();
    assert_eq!(desk.clock("tide"), 2);
    let rang = desk.end_turn().unwrap();
    assert!(rang["events"].to_string().contains("Water."));
    assert_eq!(desk.clock("tide"), 0, "the clock starts again");
    assert_eq!(desk.value("ada", "store"), 3, "once for the table");
    assert_eq!(desk.panel("ada")["journey"]["climate"]["id"], "gale");
    // The gale makes the same face fall short.
    desk.rolls = vec![3];
    let missed = desk.play("ada", "reward-forage", None, &[]).unwrap();
    assert_eq!(missed["outputs"]["success"], false);
    desk.end_turn().unwrap();
    assert_eq!(desk.clock("tide"), 0, "the schedule waits out the gale");
    // Changing the authored row changes only what it says.
    doc["journeys"]["tables"][0]["rows"][0]["gives"][0]["by"] = json!(2);
    let mut other = Desk::new(doc);
    other.rolls = vec![3, 1];
    other.play("ada", "reward-forage", None, &[]).unwrap();
    assert_eq!(other.value("ada", "coin"), 5);
    assert_eq!(other.value("ada", "store"), 5);
}

fn carrying() -> Value {
    let mut doc = base(json!({"version": 1,
        "slots": [{"id": "hands", "label": "Hands", "holds": 2},
                  {"id": "head", "label": "Head", "holds": 1, "swaps": true}],
        "items": [
            {"id": "lamp", "label": "Lamp", "slot": "hands", "charges": 2, "gift": true,
             "grants": ["signal"], "starts": [{"who": "ada", "count": 2}],
             "used": {"label": "Burn oil", "gives": [{"do": "clock", "track": "tide", "by": 1}]}},
            {"id": "pike", "label": "Pike", "slot": "hands", "size": 2, "starts": [{"worn": true}]},
            {"id": "hood", "label": "Hood", "slot": "head", "starts": [{"worn": true}],
             "bonuses": [{"to": "", "by": 2}]},
            {"id": "helm", "label": "Helm", "slot": "head", "starts": [{}]}
        ],
        "rewards": [{"id": "listen", "label": "Listen",
                     "check": {"dice": {"count": 1, "sides": 6}, "against": 5},
                     "success": [{"do": "gain", "item": "helm"}]}]
    }));
    doc["procedures"][1]["label"] = json!("Signal");
    doc
}

#[test]
fn equipment_fits_grants_and_counts_each_copy() {
    let mut desk = Desk::new(carrying());
    assert_eq!(desk.blocked("ada", "equip-lamp"), "Hands is full");
    desk.refuses("ada", "equip-lamp", None);
    assert!(desk.offer("ada", "signal").is_none());
    desk.play("ada", "stow-pike", None, &[]).unwrap();
    desk.play("ada", "equip-lamp", None, &[]).unwrap();
    assert_eq!(desk.blocked("ada", "signal"), "");
    assert!(desk.offer("bo", "signal").is_none());
    desk.play("ada", "use-lamp", None, &[]).unwrap();
    assert_eq!(desk.clock("tide"), 1);
    let charges = |desk: &Desk| -> Vec<i64> {
        desk.panel("ada")["journey"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["item"] == "lamp")
            .map(|row| row["charges"].as_i64().unwrap())
            .collect()
    };
    assert_eq!(charges(&desk), [1, 2], "the other lamp is untouched");
    desk.play("ada", "equip-lamp", None, &[]).unwrap();
    let copies: Vec<String> = desk.state["journey"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["item"] == "lamp")
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect();
    // Two lamps that differ are the player's to choose between.
    desk.play("ada", "stow-lamp", None, &[&copies[0]]).unwrap();
    desk.play("ada", "give-lamp", Some("bo"), &[]).unwrap();
    assert_eq!(charges(&desk), [2]);
    desk.play("ada", "stow-lamp", None, &[]).unwrap();
    assert!(
        desk.offer("ada", "signal").is_none(),
        "stowing takes it back"
    );
    desk.refuses("ada", "signal", None);
    assert!(desk.offer("ada", "use-lamp").is_none());
    // The hood helps a roll until the helm replaces it.
    desk.rolls = vec![3];
    let heard = desk.play("ada", "reward-listen", None, &[]).unwrap();
    assert_eq!(heard["outputs"]["success"], true);
    desk.play("ada", "equip-helm", None, &[]).unwrap();
    desk.rolls = vec![3];
    let missed = desk.play("ada", "reward-listen", None, &[]).unwrap();
    assert_eq!(missed["outputs"]["success"], false);
}

fn fighting() -> Value {
    base(json!({"version": 1,
        "slots": [{"id": "hands", "label": "Hands", "holds": 1}],
        "items": [{"id": "hook", "label": "Hook", "slot": "hands", "starts": [{"who": "ada", "worn": true}]}],
        "tokens": [{"id": "burn", "label": "Burn", "fades": 1,
                    "each_turn": [{"do": "change", "resource": "grit", "by": -1}]}],
        "fight": {
            "attacks": [{"id": "gaff", "label": "Gaff", "weapon": "hook", "aims": true,
                         "check": {"dice": {"count": 1, "sides": 6}, "against": 1, "opposed": "wits"},
                         "harm": {"resource": "grit", "amount": 0, "dice": {"count": 1, "sides": 4}},
                         "success": [{"do": "token", "token": "burn", "by": 1, "who": "target"}]}],
            "defences": [
                {"id": "duck", "label": "Duck", "cost": [{"resource": "coin", "amount": 1}], "avoids": true},
                {"id": "brace", "label": "Brace", "lessens": 1,
                 "check": {"dice": {"count": 1, "sides": 6}, "against": 4}}],
            "foes": [{"id": "eel", "label": "Eel", "health": "grit", "starts": {"grit": 6, "wits": 1},
                      "parts": [{"id": "eye", "label": "Eye", "harm": 1,
                                 "gives": [{"do": "status", "status": "stunned", "turns": 1, "who": "target"}]},
                                {"id": "tail", "label": "Tail", "harm": 0,
                                 "needs": [{"is": "status", "status": "wet"}]}],
                      "moves": [{"id": "lash", "label": "Lash", "copies": 1,
                                 "harm": {"resource": "grit", "amount": 3},
                                 "gives": [{"do": "status", "status": "wet", "turns": 3}]}],
                      "falls": [{"do": "change", "resource": "store", "by": 5}]}]
        }
    }))
}

fn eel() -> Value {
    json!({"kind": "enemy", "name": "Thing", "template": "eel", "location": "here", "alive": true, "hidden": false})
}

#[test]
fn a_fight_uses_weapons_parts_defences_and_a_foe_deck() {
    let mut desk = Desk::new(fighting()).with("beast", eel());
    assert!(
        desk.offer("bo", "attack-gaff").is_none(),
        "bo holds no hook"
    );
    let offer = desk.offer("ada", "attack-gaff").unwrap();
    assert_eq!(offer["targets"].as_array().unwrap().len(), 1, "{offer}");
    assert_eq!(offer["targets"][0]["id"], "beast");
    desk.refuses("ada", "attack-gaff", Some("bo"));
    assert_eq!(desk.end_turn().unwrap_err(), "A foe has not acted yet");
    assert_eq!(desk.blocked("ada", "end-turn"), "A foe has not acted yet");

    desk.rolls = vec![2, 3];
    desk.play("ada", "attack-gaff", Some("beast"), &["eye"])
        .unwrap();
    let foe = desk.panel("ada")["journey"]["foes"][0].clone();
    assert_eq!(foe["health"]["current"], 2, "3 rolled and 1 for the eye");

    // Duck costs a coin and stops everything.
    desk.play("bo", "foe-turn", None, &["duck"]).unwrap();
    assert_eq!((desk.value("bo", "grit"), desk.value("bo", "coin")), (6, 2));
    assert!(desk.offer("ada", "foe-turn").is_none(), "it has acted");
    desk.end_turn().unwrap();
    let foe = desk.panel("ada")["journey"]["foes"][0].clone();
    assert_eq!(foe["health"]["current"], 1, "it burned");

    // Brace needs its own roll, and lessens the blow without stopping the rest.
    desk.rolls = vec![4];
    desk.play("ada", "foe-turn", None, &["brace"]).unwrap();
    assert_eq!(desk.value("ada", "grit"), 4);
    assert_eq!(desk.panel("ada")["journey"]["statuses"], json!(["Wet"]));
    desk.rolls = vec![2, 1];
    desk.play("ada", "attack-gaff", Some("beast"), &["tail"])
        .unwrap();
    let foe = desk.panel("ada")["journey"]["foes"][0].clone();
    assert_eq!(foe["down"], true);
    assert_eq!(
        desk.value("ada", "store"),
        10,
        "its fall pays the store once"
    );
    assert_eq!(desk.blocked("ada", "attack-gaff"), "No available target");
    desk.end_turn().unwrap();
}

fn dealing() -> Value {
    let mut doc = base(json!({"version": 1, "cards": {
        "shuffled": ["supply"],
        "deals": [{"from": "supply", "to": "row", "count": 2}, {"from": "deck", "to": "hand", "count": 2}],
        "capacity": {"hand": 3},
        "reshuffle": {"deck": "spent"},
        "face_down": ["deck", "supply"],
        "draws": [{"id": "one", "label": "Draw", "from": "deck", "to": "hand", "count": 1}],
        "plays": [{"id": "spark", "label": "Play Spark", "card": "spark", "from": "hand", "to": "spent",
                   "gives": [{"do": "change", "resource": "coin", "by": 1}]}],
        "markets": [{"id": "stall", "label": "Buy", "from": "row", "to": "spent", "pays": "coin",
                     "prices": {"wave": 2, "gull": 9}, "refill": "supply"}],
        "commits": [{"id": "face", "label": "Face them", "from": "hand", "to": "spent", "icon": "sun",
                     "most": 2, "against": 0, "opposes": "hand",
                     "success": [{"do": "change", "resource": "store", "by": 1}],
                     "failure": [{"do": "clock", "track": "tide", "by": 1}]}],
        "passes": [{"id": "slip", "label": "Slip a card", "from": "hand", "to": "hand"}],
        "triggers": [{"id": "splash", "card": "wave", "enters": "spent",
                      "gives": [{"do": "status", "status": "wet", "turns": 1}]}]
    }}));
    doc["cards"] = json!([
        {"id": "spark", "label": "Spark", "icons": {"sun": 1}},
        {"id": "wave", "label": "Wave", "icons": {"sun": 3}},
        {"id": "gull", "label": "Gull", "icons": {}}
    ]);
    doc["presents"] = json!({"studio_piles": {"hand": "Hand"}});
    doc["zones"] = json!([
        {"id": "deck", "owner": "personal", "visibility": "owner", "initial": ["spark", "spark", "spark"]},
        {"id": "hand", "owner": "personal", "visibility": "owner", "initial": [], "opposed_icons": ["sun"]},
        {"id": "spent", "owner": "personal", "visibility": "public", "initial": []},
        {"id": "row", "initial": []},
        {"id": "supply", "initial": ["wave", "wave", "wave", "wave"]}
    ]);
    doc
}

fn pile<'a>(panel: &'a Value, id: &str) -> &'a Value {
    panel["zones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap()
}

#[test]
fn a_deck_is_dealt_drawn_bought_committed_and_kept_private() {
    let mut desk = Desk::new(dealing());
    let seen = desk.panel("ada");
    assert_eq!(pile(&seen, "hand")["cards"][0]["label"], "Spark");
    assert_eq!(pile(&seen, "hand")["count"], 2);
    assert_eq!(pile(&seen, "deck")["count"], 1);
    assert!(pile(&seen, "deck").get("cards").is_none(), "face down");
    assert_eq!(pile(&seen, "row")["count"], 2, "the market opens");
    desk.play("ada", "draw-one", None, &[]).unwrap();
    assert_eq!(desk.blocked("ada", "draw-one"), "Hand is full");
    desk.refuses("ada", "draw-one", None);
    desk.play("ada", "play-spark", None, &[]).unwrap();
    assert_eq!(desk.value("ada", "coin"), 4);
    assert_eq!(
        desk.play("ada", "buy-stall", None, &["gull"]).unwrap_err(),
        "Unknown option"
    );
    desk.play("ada", "buy-stall", None, &["wave"]).unwrap();
    assert_eq!(desk.value("ada", "coin"), 2);
    let seen = desk.panel("ada");
    assert_eq!(pile(&seen, "row")["count"], 2, "refilled");
    assert_eq!(
        seen["journey"]["statuses"],
        json!(["Wet"]),
        "the card's trigger"
    );
    // The empty deck is refilled from the spent pile, bought card included.
    desk.play("ada", "draw-one", None, &[]).unwrap();
    assert_eq!(pile(&desk.panel("ada"), "deck")["count"], 1);
    // Two suns from ada against two sparks in bo's hand is a tie, and a tie loses.
    desk.play("ada", "pass-slip", Some("bo"), &["spark"])
        .unwrap();
    assert_eq!(pile(&desk.panel("bo"), "hand")["count"], 3);
    assert_eq!(desk.clock("tide"), 0);
    desk.play("ada", "commit-face", Some("bo"), &["spark", "done"])
        .unwrap();
    assert_eq!(desk.clock("tide"), 1);
    assert_eq!(desk.value("ada", "store"), 5);
}

#[test]
fn no_seat_is_sent_another_hand() {
    let mut doc = dealing();
    doc["zones"][0]["starts"] = json!({"bo": ["wave", "gull", "gull"]});
    let desk = Desk::new(doc);
    let seen = desk.panel("ada").to_string();
    assert!(!seen.contains("Gull"), "{seen}");
    assert!(desk.panel("bo").to_string().contains("Gull"));
}

#[test]
fn the_same_seed_deals_the_same_table_and_reload_keeps_it() {
    let deal = |seed: &str| {
        let mut doc = dealing();
        doc["zones"][4]["initial"] = json!(["wave", "gull", "spark", "wave", "gull", "spark"]);
        let mut desk = Desk::new(doc);
        desk.seed = seed.into();
        desk
    };
    assert_eq!(deal("a").panel("ada"), deal("a").panel("ada"));
    let orders: std::collections::BTreeSet<String> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|seed| pile(&deal(seed).panel("ada"), "row").to_string())
        .collect();
    assert!(orders.len() > 1, "another seed deals another table");
    let mut desk = deal("a");
    desk.play("ada", "play-spark", None, &[]).unwrap();
    let saved = json!(desk.state).to_string();
    desk.state = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        pile(&desk.panel("ada"), "hand")["count"],
        1,
        "not dealt twice"
    );
}

#[test]
fn a_conditional_cost_is_owed_only_while_it_holds() {
    let mut desk = Desk::new(base(json!({"version": 1, "rewards": [
        {"id": "row", "label": "Row out",
         "cost": [{"resource": "grit", "amount": 1},
                  {"resource": "store", "amount": 2, "when": {"is": "clock", "track": "tide", "at_least": 1}}],
         "gives": [{"do": "clock", "track": "tide", "by": 1}]}
    ]})));
    let cost = |desk: &Desk| desk.offer("ada", "reward-row").unwrap()["cost"].clone();
    assert_eq!(cost(&desk), json!({"grit": 1}));
    desk.play("ada", "reward-row", None, &[]).unwrap();
    assert_eq!(desk.value("ada", "store"), 5);
    assert_eq!(cost(&desk), json!({"grit": 1, "store": 2}));
    desk.play("ada", "reward-row", None, &[]).unwrap();
    assert_eq!(desk.value("ada", "store"), 3);
}

#[test]
fn problems_name_their_control_and_a_repair() {
    let broken = base(json!({"version": 1,
        "topics": [{"id": "ask", "label": "", "person": "",
                    "failure": [{"do": "learn", "fact": "gone"}], "extra": 4}],
        "alarms": [{"id": "never", "track": "tide", "at": 9,
                    "gives": [{"do": "table", "table": "none"}]}],
        "items": [{"id": "ring", "label": "Ring", "grants": ["study"]}],
        "tokens": [{"id": "chip", "label": "Chip"}]
    }));
    let found = diagnose(&broken);
    let at = |path: &str| {
        found
            .iter()
            .any(|row| row.path.starts_with(path) && !row.repair.is_empty())
    };
    for path in [
        "journeys.topics.0.label",
        "journeys.topics.0.person",
        "journeys.topics.0.failure",
        "journeys.topics.0.extra",
        "journeys.alarms.0",
        "journeys.alarms.0.gives.0",
        "journeys.items.0",
        "journeys.tokens.0",
    ] {
        assert!(at(path), "{path} in {found:#?}");
    }
}

#[test]
fn renaming_every_key_changes_no_result() {
    // Keys and labels are the author's. Only the wiring between them matters.
    let text = fighting()
        .to_string()
        .replace("\"hook\"", "\"thing-a\"")
        .replace("\"grit\"", "\"thing-b\"")
        .replace("\"eel\"", "\"thing-c\"")
        .replace("\"burn\"", "\"thing-d\"")
        .replace("\"Gaff\"", "\"Kiss\"")
        .replace("\"Duck\"", "\"Attack\"");
    let mut beast = eel();
    beast["template"] = json!("thing-c");
    let mut desk = Desk::new(serde_json::from_str(&text).unwrap()).with("beast", beast);
    desk.rolls = vec![2, 3];
    desk.play("ada", "attack-gaff", Some("beast"), &["eye"])
        .unwrap();
    assert_eq!(
        desk.panel("ada")["journey"]["foes"][0]["health"]["current"],
        2
    );
}

#[test]
fn a_document_without_journeys_is_untouched() {
    let mut doc = base(json!(null));
    doc.as_object_mut().unwrap().remove("journeys");
    assert_eq!(expand(&doc).unwrap(), doc);
    assert_eq!(diagnose(&doc), vec![]);
}

#[test]
fn a_tried_table_plays_by_the_same_rules() {
    use enedi_core::journeys::desk::{Desk as Trial, Person};
    let person = |id: &str, kind: &str, template: &str| Person {
        id: id.into(),
        name: id.into(),
        kind: kind.into(),
        template: template.into(),
        location: String::new(),
        ..Default::default()
    };
    let people = vec![person("ada", "pc", ""), person("bo", "pc", "")];
    let mut trial = Trial::new(&dealing(), people, "seven").unwrap();
    let table = Desk::new(dealing());
    for seat in ["ada", "bo"] {
        assert_eq!(
            trial.panel(seat).unwrap()["zones"],
            table.panel(seat)["zones"],
            "both open on one hand"
        );
    }
    let before = trial.clone();
    assert_eq!(
        trial.press("ada", "draw-none", None).unwrap_err(),
        "Unknown action"
    );
    assert_eq!(trial, before);
    assert_eq!(
        trial.press("ada", "buy-stall", None).unwrap().waiting,
        "Buy"
    );
    assert_eq!(trial.asking(), Some("ada"));
    // It is held as plain data, and opens again where it stopped.
    let mut trial: Trial = serde_json::from_str(&serde_json::to_string(&trial).unwrap()).unwrap();
    let answer = trial.panel("ada").unwrap()["actions"][0]["id"].clone();
    trial.press("ada", answer.as_str().unwrap(), None).unwrap();
    assert_eq!(trial.asking(), None);
    assert_eq!(trial.panel("ada").unwrap()["resources"][0]["current"], 1);

    let people = vec![person("ada", "pc", ""), person("beast", "enemy", "eel")];
    let mut trial = Trial::new(&fighting(), people, "seven").unwrap();
    assert_eq!(
        trial.press("ada", "end-turn", None).unwrap_err(),
        "A foe has not acted yet"
    );
    let told = trial.press("ada", "attack-gaff", Some("beast")).unwrap();
    assert!(!told.waiting.is_empty() || !told.rolls.is_empty());
}

#[test]
fn a_place_keeps_its_own_number() {
    let mut document = travelling();
    let oil =
        json!({"id": "oil", "label": "Oil", "min": 0, "max": 9, "initial": 1, "owner": "location"});
    document["resources"].as_array_mut().unwrap().push(oil);
    document["journeys"]["places"] = json!([
        {"id": "quay", "name": "The quay", "ways": [{"id": "out", "label": "Climb", "to": "tower"}]},
        {"id": "tower", "name": "The tower", "holds": {"oil": 4}}
    ]);
    document["journeys"]["rewards"] = json!([{"id": "fill", "label": "Fill",
        "cost": [{"resource": "oil", "amount": 1}],
        "gives": [{"do": "change", "resource": "coin", "by": 1}]}]);
    let mut desk = Desk::new(document.clone());
    let oil = |desk: &Desk, actor: &str| {
        let shown = desk.panel(actor);
        let rows = shown["resources"].as_array().unwrap().clone();
        rows.iter().find(|row| row["id"] == "oil").unwrap()["current"].clone()
    };
    desk.play("ada", "travel-out", None, &[]).unwrap();
    assert_eq!((oil(&desk, "ada"), oil(&desk, "bo")), (json!(4), json!(1)));
    desk.play("ada", "reward-fill", None, &[]).unwrap();
    desk.play("bo", "travel-out", None, &[]).unwrap();
    assert_eq!(oil(&desk, "bo"), json!(3), "bo finds what ada left");

    document["journeys"]["places"][1]["holds"] = json!({"coin": 4});
    let found = diagnose(&document);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(!found[0].repair.is_empty());
}

#[test]
fn a_tag_is_asked_for_and_an_ability_is_taken_back() {
    let document = |tag: &str| {
        let mut document = base(json!({
            "version": 1,
            "slots": [{"id": "hands", "label": "Hands"}],
            "items": [{"id": "lamp", "label": "Lamp", "slot": "hands", "tags": [tag], "starts": [{}]}],
            "rewards": [
                {"id": "flash", "label": "Flash", "gives": [{"do": "grant", "ability": "signal"}],
                 "needs": [{"is": "tag", "tag": "Bright", "worn": true}]},
                {"id": "hush", "label": "Hush", "gives": [{"do": "grant", "ability": "signal", "remove": true}]}
            ]
        }));
        document["procedures"] = json!([{"id": "signal", "label": "Signal", "actor": "self",
            "player_action": true, "inputs": [], "outputs": [],
            "steps": [{"op": "adjust", "resource": "store", "amount": {"lit": 1}}]}]);
        document
    };
    let mut desk = Desk::new(document("Bright"));
    desk.refuses("ada", "reward-flash", None);
    desk.play("ada", "equip-lamp", None, &[]).unwrap();
    desk.play("ada", "reward-flash", None, &[]).unwrap();
    assert!(desk.offer("ada", "signal").is_some());
    desk.play("ada", "reward-hush", None, &[]).unwrap();
    desk.refuses("ada", "signal", None);

    let found = diagnose(&document("Heavy"));
    assert_eq!(found.len(), 1, "nothing carries that tag: {found:?}");
}

#[test]
fn an_empty_pile_is_refused_before_it_is_paid_for() {
    let mut document = dealing();
    document["journeys"]["cards"]["reshuffle"] = json!({});
    document["journeys"]["cards"]["capacity"] = json!({});
    document["journeys"]["cards"]["draws"][0]["cost"] = json!([{"resource": "coin", "amount": 1}]);
    let mut desk = Desk::new(document);
    desk.play("ada", "draw-one", None, &[]).unwrap();
    let coin = desk.value("ada", "coin");
    assert_eq!(desk.blocked("ada", "draw-one"), "Deck is empty");
    desk.refuses("ada", "draw-one", None);
    assert_eq!(desk.value("ada", "coin"), coin);
}

#[test]
fn the_acting_seat_is_told_that_its_roll_waits() {
    let desk = Desk::new(talking()).with("keeper", keeper());
    let seen = |actor: &str| {
        let mut view = desk.view(actor);
        view["pending"] = json!({"actor": "ada", "pause": {"kind": "waiting_roll"}});
        let panel: Value = serde_json::from_str(&offers(&view.to_string()).unwrap()).unwrap();
        panel["waiting"].clone()
    };
    assert_eq!(seen("ada"), "Waiting for the roll");
    assert_ne!(seen("bo"), "Waiting for the roll");
}

/// An adventure for the book that [`fighting`] writes.
fn adventure() -> Value {
    json!({
        "party": [{"id": "ada", "inventory": ["bell"]}, {"id": "bo", "inventory": [{"id": "rope"}]}],
        "objectives": [{"name": "Cross the bar"}],
        "locations": [{"id": "here", "name": "Here"}],
        "facts": [{"id": "ford", "text": "Where the ford is."}],
        "items": [{"id": "bell", "name": "A hand bell"}],
        "encounters": [{"name": "Eels", "enemies": [{"id": "old-eel", "name": "The old eel"}]}],
        "play": {
            "topics": [{"id": "sing", "person": "beast", "label": "Sing to it",
                        "gives": [{"do": "calm"}, {"do": "learn", "fact": "ford"},
                                  {"do": "aim", "aim": "Cross the bar", "status": "complete"}]}],
            "items": [{"id": "bell", "used": {"label": "Ring it",
                        "gives": [{"do": "end", "outcome": "won"}]}}],
            "fight": {"foes": [{"id": "old-eel", "health": "grit", "starts": {"grit": 2}}]}
        }
    })
}

#[test]
fn an_adventure_brings_its_own_talk_items_and_foes() {
    let book = fighting();
    assert_eq!(bring(&book, &json!({"party": []})).unwrap(), book);
    let joined = bring(&book, &adventure()).unwrap();
    let rules = &joined["journeys"];
    assert_eq!(rules["aims"], json!(["Cross the bar"]));
    assert_eq!(rules["places"][0]["id"], "here");
    let ids = |rows: &Value| -> Vec<String> {
        let rows = rows.as_array().unwrap().iter();
        rows.map(|row| row["id"].as_str().unwrap().into()).collect()
    };
    assert_eq!(ids(&rules["items"]), ["hook", "bell"]);
    assert_eq!(rules["items"][1]["label"], "A hand bell");
    assert_eq!(rules["items"][1]["starts"][0]["who"], "ada");
    assert_eq!(ids(&rules["fight"]["foes"]), ["eel", "old-eel"]);
    assert_eq!(rules["fight"]["foes"][1]["label"], "The old eel");
    assert_eq!(
        book["journeys"].get("aims"),
        None,
        "the book keeps no names"
    );

    // The same id takes the place of the book's own entry.
    let mut other = adventure();
    other["play"]["items"][0]["id"] = json!("hook");
    let rules = bring(&book, &other).unwrap()["journeys"].take();
    assert_eq!(ids(&rules["items"]), ["hook"]);
    assert!(rules["items"][0]["used"].is_object());

    // Its form is checked as the adventure is saved.
    assert_eq!(misshapen(&adventure()), Vec::<String>::new());
    let mut other = adventure();
    other["play"]["topix"] = json!([]);
    other["play"]["fight"]["defeat"] = json!({});
    other["play"]["items"][0]["worn"] = json!(true);
    assert_eq!(misshapen(&other).len(), 3, "{:?}", misshapen(&other));

    // A name the adventure does not have is said where it was written.
    let mut other = adventure();
    other["play"]["topics"][0]["gives"][2]["aim"] = json!("Cross the sea");
    let found = json!(diagnose(&bring(&book, &other).unwrap())).to_string();
    assert!(found.contains("The aim this uses is gone."), "{found}");
    let mut other = adventure();
    other["play"]["topics"][0]["gives"][2]["status"] = json!("sideways");
    let found = json!(diagnose(&bring(&book, &other).unwrap())).to_string();
    assert!(found.contains("what becomes of the aim"), "{found}");
}

#[test]
fn a_foe_talked_down_an_aim_and_an_ending_are_kept() {
    let mut desk = Desk::new(bring(&fighting(), &adventure()).unwrap()).with("beast", eel());
    assert_eq!(desk.blocked("ada", "end-turn"), "A foe has not acted yet");
    let body = desk.play("ada", "talk-sing", None, &[]).unwrap();
    let aim = body["events"].as_array().unwrap().iter();
    let aim = aim.clone().find(|row| row["id"] == "aim").unwrap();
    assert_eq!(
        aim["payload"],
        json!({"aim": "Cross the bar", "status": "complete"})
    );
    assert_eq!(aim["for"], "scenario");
    let foe = desk.panel("ada")["journey"]["foes"][0].clone();
    assert_eq!((&foe["calm"], &foe["down"]), (&json!(true), &json!(false)));
    assert_eq!(desk.blocked("ada", "attack-gaff"), "No available target");
    desk.refuses("ada", "attack-gaff", Some("beast"));
    desk.end_turn().expect("a calm foe holds nobody up");

    assert!(desk.offer("bo", "use-bell").is_none(), "ada has the bell");
    let body = desk.play("ada", "use-bell", None, &[]).unwrap();
    assert_eq!(body["ended"], "won");
}

/// Foes that strike back, a blow that can land twice as hard, and a way to lose.
fn answering(answered: &str) -> Value {
    let roll = |calc: &str, face: i64| json!({"calc": calc, "of": [{"read": "die", "reading": "highest"}, {"lit": face}]});
    let mut doc = fighting();
    doc["procedures"].as_array_mut().unwrap().push(json!({
        "id": "swing", "label": "Swing", "player_action": false,
        "outputs": [{"name": "success", "type": "boolean"}, {"name": "critical", "type": "boolean"}],
        "steps": [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "success", "type": "boolean", "value": roll("gte", 3)},
            {"op": "set", "name": "critical", "type": "boolean", "value": roll("eq", 6)}
        ]
    }));
    let fight = &mut doc["journeys"]["fight"];
    fight["attacks"][0] = json!({"id": "gaff", "label": "Gaff", "check": {"uses": "swing"},
        "answered": answered, "harm": {"resource": "grit", "amount": 2, "twice": "critical"}});
    fight["defences"] = json!([]);
    fight["defeat"] = json!({"resource": "grit", "says": "The eels have you."});
    doc
}

#[test]
fn a_defence_can_strike_back_with_a_roll_that_reads_the_foe() {
    let mut doc = answering("never");
    let swing = doc["procedures"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap();
    assert_eq!(swing["id"], "swing");
    swing["steps"][0]["against"] = json!({"ref": "aim.resource.grit"});
    swing["steps"][1]["value"] =
        json!({"calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]});
    let harm = json!({"resource": "grit", "amount": 2, "twice": "critical"});
    doc["journeys"]["fight"]["defences"] = json!([{"id": "riposte", "label": "Riposte",
        "check": {"uses": "swing"}, "avoids": true, "harm": harm}]);
    doc["journeys"]["fight"]["foes"][0]["moves"] = json!([{"id": "bite", "label": "Bites",
        "harm": {"resource": "grit", "amount": 1}}]);
    doc["journeys"]["fight"]["attacks"][0]
        .as_object_mut()
        .unwrap()
        .remove("answered");
    assert_eq!(diagnose(&doc), []);
    let mut desk = Desk::new(doc.clone()).with("beast", eel());
    let foe = |desk: &Desk| desk.panel("ada")["journey"]["foes"][0]["health"]["current"].clone();
    assert_eq!(foe(&desk), 6);
    for (die, answer, left, held) in [
        (5, "riposte", 6, 5),
        (6, "none", 6, 4),
        (6, "riposte", 2, 4),
    ] {
        desk.rolls = vec![die];
        desk.play("ada", "foe-turn", None, &[answer]).unwrap();
        assert_eq!(
            (foe(&desk), desk.value("ada", "grit")),
            (json!(left), held),
            "{die} {answer}"
        );
        desk.end_turn().unwrap();
    }
    // A blow that has to be answered leaves out "Take it". With one way to
    // answer it, there is nothing to ask.
    let mut held = doc.clone();
    held["journeys"]["fight"]["foes"][0]["moves"][0]["answered"] = json!(true);
    let mut desk = Desk::new(held.clone()).with("beast", eel());
    desk.rolls = vec![6];
    desk.play("ada", "foe-turn", None, &[]).unwrap();
    assert_eq!((foe(&desk), desk.value("ada", "grit")), (json!(2), 6));
    held["journeys"]["fight"]["defences"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "duck", "label": "Duck", "avoids": true}));
    let mut desk = Desk::new(held).with("beast", eel());
    desk.play("ada", "foe-turn", None, &["duck"]).unwrap();
    assert_eq!((foe(&desk), desk.value("ada", "grit")), (json!(6), 6));
    doc["journeys"]["fight"]["defences"][0]["harm"]["twice"] = json!("superb");
    assert!(json!(diagnose(&doc))
        .to_string()
        .contains("result that doubles this"));
}

/// A book may let a number run lower than where it counts as run out, and
/// armour takes its part off each blow.
#[test]
fn a_foe_falls_where_the_book_says_and_armour_softens_the_blow() {
    let mut doc = answering("never");
    doc["resources"].as_array_mut().unwrap().push(
        json!({"id": "hide", "label": "Hide", "min": 0, "max": 9, "initial": 0, "owner": "personal"}),
    );
    let grit = doc["resources"].as_array().unwrap().iter();
    let grit = grit.clone().position(|row| row["id"] == "grit").unwrap();
    doc["resources"][grit]["min"] = json!(-9);
    doc["resources"][grit]["out_at"] = json!(1);
    doc["journeys"]["fight"]["foes"][0]["starts"]["hide"] = json!(1);
    let attack = &mut doc["journeys"]["fight"]["attacks"][0];
    attack["harm"] = json!({"resource": "grit", "amount": 3, "less": "hide"});
    attack.as_object_mut().unwrap().remove("answered");
    assert_eq!(diagnose(&doc), []);
    let mut desk = Desk::new(doc.clone()).with("beast", eel());
    let foe = |desk: &Desk| {
        let foe = desk.panel("ada")["journey"]["foes"][0].clone();
        (foe["health"]["current"].clone(), foe["down"] == true)
    };
    for (left, down) in [(4, false), (2, false), (0, true)] {
        desk.rolls = vec![6];
        desk.play("ada", "attack-gaff", Some("beast"), &[]).unwrap();
        assert_eq!(foe(&desk), (json!(left), down));
    }
    // A number spent any other way brings a foe down too.
    let slip =
        json!({"op": "adjust", "resource": "grit", "target": "other", "amount": {"lit": -5}});
    let slip = json!({"id": "slip", "label": "Slip", "target": "other_actor", "player_action": true, "steps": [slip]});
    let mut other = doc.clone();
    other["resources"][grit]["other_write"] = json!(true);
    other["procedures"].as_array_mut().unwrap().push(slip);
    let mut desk = Desk::new(other).with("beast", eel());
    desk.play("ada", "slip", Some("beast"), &[]).unwrap();
    assert_eq!(foe(&desk), (json!(1), true));
    doc["resources"][grit]["out_at"] = json!(99);
    let faults = enedi_core::procedure_diagnose::diagnose(&doc);
    assert!(format!("{faults:?}").contains("between the minimum"));
    doc["journeys"]["fight"]["attacks"][0]["harm"]["less"] = json!("fur");
    assert_ne!(diagnose(&doc), []);
}

#[test]
fn a_foes_turn_can_roll_a_check_that_reads_whoever_it_strikes() {
    let mut doc = fighting();
    doc["procedures"].as_array_mut().unwrap().push(json!({
        "id": "lunge", "label": "Lunge", "player_action": false,
        "outputs": [{"name": "success", "type": "boolean"}],
        "steps": [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum",
             "against": {"ref": "aim.resource.grit"}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]}}
        ]
    }));
    doc["journeys"]["fight"]["defences"] = json!([]);
    doc["journeys"]["fight"]["foes"][0]["moves"] = json!([{"id": "lunge", "label": "Lunges",
        "check": {"uses": "lunge"}, "harm": {"resource": "grit", "amount": 1}}]);
    let mut desk = Desk::new(doc).with("beast", eel());
    for (die, left) in [(5, 6), (6, 5), (5, 4)] {
        desk.rolls = vec![die];
        desk.play("ada", "foe-turn", None, &[]).unwrap();
        assert_eq!(desk.value("ada", "grit"), left);
        desk.end_turn().unwrap();
    }
}

#[test]
fn a_check_can_work_out_the_harm_itself() {
    let mut doc = answering("never");
    let swing = doc["procedures"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap();
    swing["outputs"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "force", "type": "number"}));
    swing["steps"].as_array_mut().unwrap().push(json!(
        {"op": "set", "name": "force", "type": "number",
         "value": {"calc": "sub", "of": [{"read": "die", "reading": "highest"}, {"lit": 2}]}}));
    let harm = json!({"resource": "grit", "amount": 0, "from": "force", "twice": "critical"});
    let attack = doc["journeys"]["fight"]["attacks"][0]
        .as_object_mut()
        .unwrap();
    attack.remove("answered");
    doc["journeys"]["fight"]["attacks"][0]["harm"] = harm;
    assert!(diagnose(&doc).is_empty(), "{}", json!(diagnose(&doc)));
    let mut desk = Desk::new(doc.clone()).with("beast", eel());
    let foe = |desk: &Desk| desk.panel("ada")["journey"]["foes"][0]["health"]["current"].clone();
    for (die, left) in [(3, 5), (2, 5), (4, 3)] {
        desk.rolls = vec![die];
        desk.play("ada", "attack-gaff", Some("beast"), &[]).unwrap();
        assert_eq!(foe(&desk), left);
    }
    // A harder blow can make more of the dice alone, or let them all show their highest.
    for (sharper, left) in [("dice", 6 - 1 - 4 * 2), ("most", 6 - 1 - 4)] {
        let mut doc = doc.clone();
        doc["journeys"]["fight"]["attacks"][0]["harm"] = json!({"resource": "grit", "amount": 1,
            "dice": {"count": 1, "sides": 4}, "twice": "critical", "sharper": sharper});
        assert!(diagnose(&doc).is_empty(), "{}", json!(diagnose(&doc)));
        let mut desk = Desk::new(doc).with("beast", eel());
        desk.rolls = vec![6, if sharper == "dice" { 4 } else { 2 }];
        desk.play("ada", "attack-gaff", Some("beast"), &[]).unwrap();
        assert_eq!(foe(&desk), left.max(0), "{sharper}");
    }
    doc["journeys"]["fight"]["attacks"][0]["harm"] =
        json!({"resource": "grit", "amount": 1, "times": "force"});
    let mut desk = Desk::new(doc.clone()).with("beast", eel());
    desk.rolls = vec![5];
    desk.play("ada", "attack-gaff", Some("beast"), &[]).unwrap();
    assert_eq!(foe(&desk), 3, "three times one");
    doc["journeys"]["fight"]["attacks"][0]["harm"]["from"] = json!("critical");
    let found = json!(diagnose(&doc)).to_string();
    assert!(found.contains("the number this harm is"), "{found}");
}

/// An answer can stand for a number, be offered only when it applies, and a rule
/// can tell a fight from a quiet moment.
#[test]
fn answers_give_numbers_and_rules_see_a_fight() {
    let mut doc = fighting();
    doc["resources"].as_array_mut().unwrap().push(json!(
        {"id": "wits", "label": "Wits", "min": -9, "max": 9, "initial": 4, "owner": "personal", "aside": true}));
    let has = |least: i64| json!({"calc": "gte", "of": [{"ref": "resource.wits"}, {"lit": least}]});
    let quiet = json!({"calc": "eq", "of": [{"ref": "fight.foes"}, {"lit": 0}]});
    let list = doc["procedures"].as_array_mut().unwrap();
    list.push(json!({"id": "ponder", "label": "Ponder", "player_action": true,
        "outputs": [{"name": "worth", "type": "number"}], "steps": [
            {"op": "choice", "as": "worth", "type": "number", "prompt": "With what?", "options": [
                {"id": "wits", "label": "Wits", "value": {"ref": "resource.wits"}, "when": has(1)},
                {"id": "lore", "label": "Lore", "value": 7, "when": has(5)},
                {"id": "luck", "label": "Luck", "value": {"calc": "add", "of": [{"ref": "resource.wits"}, {"lit": 1}]}}]}]}));
    list.push(json!({"id": "nap", "label": "Nap", "player_action": true, "outputs": [],
        "available": quiet, "steps": [{"op": "adjust", "resource": "wits", "amount": {"ref": "fight.foes"}}]}));
    let mut desk = Desk::new(doc.clone()).with("beast", eel());
    let shown = desk.panel("ada")["resources"].to_string();
    assert!(!shown.contains("Wits"), "the rules keep it to themselves");
    for (answer, worth) in [("wits", 4), ("luck", 5)] {
        let body = desk.play("ada", "ponder", None, &[answer]).unwrap();
        assert_eq!(body["outputs"]["worth"], worth);
    }
    assert!(desk.play("ada", "ponder", None, &["lore"]).is_err());
    assert_ne!(desk.blocked("ada", "nap"), "");
    assert_eq!(Desk::new(doc.clone()).blocked("ada", "nap"), "");
    let at = doc["procedures"].as_array().unwrap().len() - 2;
    doc["procedures"][at]["steps"][0]["options"][0]["value"] = json!({"ref": "resource.gone"});
    doc["procedures"][at]["steps"][0]["options"][1]["when"] = json!({"ref": "resource.wits"});
    let found = enedi_core::procedure_diagnose::diagnose(&doc);
    let found: Vec<String> = found
        .iter()
        .map(|row| format!("{} {}", row.path, row.message))
        .collect();
    assert!(
        found
            .iter()
            .any(|row| row.ends_with("missing reference resource.gone")),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|row| row.ends_with("this answer needs a boolean")),
        "{found:?}"
    );
}

/// One rule asks for any skill on the sheet, reads its number and wears it down.
#[test]
fn one_rule_serves_every_name_on_the_sheet() {
    let mut doc = fighting();
    doc["resources"].as_array_mut().unwrap().push(json!(
        {"id": "skill", "label": "Skills", "min": 0, "max": 99, "initial": 0, "owner": "personal",
         "sheet": {"entry": "skills"}, "read": "seed", "each": true}));
    let by = |name: &str| json!({"ref": "resource.skill", "by": {"lit": name}});
    let list = doc["procedures"].as_array_mut().unwrap();
    list.push(json!({"id": "try", "label": "Try", "player_action": true,
        "available": {"calc": "gte", "of": [by("Climb"), {"lit": 5}]},
        "outputs": [{"name": "worth", "type": "number"}, {"name": "best", "type": "number"}], "steps": [
            {"op": "choice", "as": "worth", "name_as": "which", "type": "number", "prompt": "Which?",
             "options": [{"id": "any", "each": "skill"}, {"id": "luck", "label": "Luck", "value": 1}]},
            {"op": "adjust", "resource": "skill", "by": {"ref": "which"}, "amount": {"lit": -3}},
            {"op": "set", "name": "best", "type": "number", "value": by("Climb")}]}));
    let mut desk = Desk::new(doc.clone());
    desk.state.insert(
        "values".into(),
        json!({"[\"ada\", \"skill.Climb\"]": 8, "[\"ada\", \"skill.Lore (Sea)\"]": 2,
               "[\"ada\", \"skill.Ride\"]": 0, "[\"bo\", \"skill.Swim\"]": 9}),
    );
    let shown = desk.panel("ada")["resources"].to_string();
    assert!(shown.contains("Lore (Sea)") && !shown.contains("Swim"));
    assert_ne!(desk.blocked("bo", "try"), "");
    let body = desk
        .play("ada", "try", None, &["skill.Lore (Sea)"])
        .unwrap();
    assert_eq!(body["outputs"], json!({"worth": 2, "best": 8}));
    assert_eq!(
        desk.value("ada", "skill.Lore (Sea)"),
        0,
        "never below least"
    );
    for shut in ["skill.Ride", "skill.Swim", "skill.Lore (Sea)"] {
        assert!(desk.play("ada", "try", None, &[shut]).is_err(), "{shut}");
    }
    let body = desk.play("ada", "try", None, &["skill.Climb"]).unwrap();
    assert_eq!(body["outputs"], json!({"worth": 8, "best": 5}));

    // Some of the names, and a number play itself keeps for each name.
    let mut some = doc.clone();
    some["resources"].as_array_mut().unwrap().push(json!(
        {"id": "marked", "label": "Marked", "min": 0, "max": 1, "initial": 0, "owner": "personal", "each": true}));
    let steps = &mut some["procedures"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap()["steps"];
    steps[0]["options"][0]["only"] = json!("Lore or Swim");
    steps[1] =
        json!({"op": "adjust", "resource": "marked", "by": {"ref": "which"}, "amount": {"lit": 1}});
    let mut desk = Desk::new(some);
    desk.state.insert(
        "values".into(),
        json!({"[\"ada\", \"skill.Climb\"]": 8, "[\"ada\", \"skill.Lore (Sea)\"]": 2}),
    );
    assert!(desk.play("ada", "try", None, &["skill.Climb"]).is_err());
    desk.play("ada", "try", None, &["skill.Lore (Sea)"])
        .unwrap();
    assert_eq!(desk.value("ada", "marked.Lore (Sea)"), 1);

    let at = doc["resources"].as_array().unwrap().len() - 1;
    doc["resources"][at]["each"] = json!(false);
    let found = enedi_core::procedure_diagnose::diagnose(&doc);
    assert!(found.iter().any(|row| row.path.ends_with("options.0.each")));
    assert!(found.iter().any(|row| row.path.ends_with("steps.1.by")));
}

#[test]
fn a_struck_foe_answers_and_the_last_to_fall_ends_the_game() {
    let mut desk = Desk::new(answering("hit")).with("beast", eel());
    let foe = |desk: &Desk| desk.panel("ada")["journey"]["foes"][0]["health"]["current"].clone();
    assert!(desk.offer("ada", "foe-turn").is_none());
    desk.end_turn().expect("a foe that answers takes no turn");

    desk.rolls = vec![2];
    let body = desk.play("ada", "attack-gaff", Some("beast"), &[]).unwrap();
    assert_eq!(body["outputs"]["success"], false);
    assert_eq!(
        (foe(&desk), desk.value("ada", "grit")),
        (json!(6), 6),
        "a miss"
    );
    desk.rolls = vec![6];
    let body = desk.play("ada", "attack-gaff", Some("beast"), &[]).unwrap();
    assert_eq!(
        body["outputs"]["success"], true,
        "the attack keeps its result"
    );
    assert_eq!(
        (foe(&desk), desk.value("ada", "grit")),
        (json!(2), 3),
        "twice as hard"
    );
    desk.rolls = vec![4];
    desk.play("ada", "attack-gaff", Some("beast"), &[]).unwrap();
    assert_eq!(foe(&desk), 0);
    assert_eq!(desk.value("ada", "grit"), 3, "the fallen do not answer");

    let mut desk = Desk::new(answering("always")).with("beast", eel());
    desk.rolls = vec![1; 4];
    for ended in [false, false, false, true] {
        let who = if desk.value("ada", "grit") > 0 {
            "ada"
        } else {
            "bo"
        };
        let body = desk.play(who, "attack-gaff", Some("beast"), &[]).unwrap();
        assert_eq!(body["ended"] == "lost", ended, "{}", body["ended"]);
    }

    let mut doc = answering("hit");
    doc["journeys"]["fight"]["attacks"][0]["harm"]["twice"] = json!("superb");
    let found = json!(diagnose(&doc)).to_string();
    assert!(found.contains("result that doubles this"), "{found}");
}

/// A life gate wrapped in front of an authored journey guard still hides that
/// action and still gives the author's reason.
#[test]
fn a_life_gate_keeps_an_authored_journey_guard() {
    let guarded = |quiet: bool| {
        let mut doc = base(json!({
            "version": 1,
            "body": {"health": "coin", "keeps": ["grit"]}
        }));
        doc["procedures"].as_array_mut().unwrap().push(json!({
            "id": "whisper",
            "label": "Whisper",
            "player_action": true,
            "available": {"journey": {
                "quiet": quiet,
                "needs": [{"is": "fact", "fact": "key"}]
            }},
            "steps": [{"op": "adjust", "resource": "store", "amount": {"lit": 1}}]
        }));
        doc
    };

    let quiet = Desk::new(guarded(true));
    assert!(
        quiet.offer("ada", "whisper").is_none(),
        "the author's quiet guard still hides the action"
    );
    let mut heard = Desk::new(guarded(true));
    heard.facts.push("key".into());
    assert_eq!(heard.blocked("ada", "whisper"), "");

    let told = Desk::new(guarded(false));
    assert_eq!(
        told.blocked("ada", "whisper"),
        "You have not learned enough yet"
    );
    assert_eq!(told.blocked("ada", "signal"), "");
}
