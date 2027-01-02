//! What the screens show, read from the table's live graph.
//!
//! Where everyone is, who has found and learned what, who holds a thing and
//! which ways are open all come from the graph. The campaign gives only the
//! author's words for them. A player's screen, the GM's desk and the AI GM
//! therefore tell of one table.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::knowledge::{learned, visible_fact};
use crate::scenario_play::{
    bare_name, document, every_feature, feature_text, flag, lock_on, place, place_name, place_text,
    rows, text,
};
use crate::scene_graph::{fight_node, names, SceneGraph};

impl SceneGraph {
    /// A list that the graph keeps for one seat, such as its `known_places`.
    fn listed<'a>(&'a self, seat: &str, list: &str) -> impl Iterator<Item = &'a str> {
        names(&self.node(seat)[list])
    }

    fn noticed(&self, seat: &str, item: &str) -> bool {
        self.known(seat, "noticed").any(|(id, _)| id == item)
    }

    fn status_of(&self, aim: &str) -> &str {
        match text(self.node(&format!("aim:{aim}")), "status") {
            "" => "open",
            status => status,
        }
    }

    /// What one seat may see of the scenario. An empty seat is a spectator.
    pub fn view(&self, campaign: &Value, seat: &str) -> Value {
        let here = self.here();
        let reached = self.reach(seat);
        let known: Vec<&str> = self.listed(seat, "known_places").collect();
        let found: Vec<&str> = self.listed(seat, "found").collect();
        let place = place(campaign, here);
        let exits: Vec<Value> = self
            .known(here, "leads_to")
            .filter(|_| !seat.is_empty())
            .map(|(to, way)| {
                let seen = known.contains(&to);
                let lock = lock_on(campaign, here, to);
                let locked = lock.is_some() && !names(&way["open_to"]).any(|open| open == seat);
                json!({
                    "id": to,
                    "name": if seen { place_name(campaign, to) } else { "Unknown".into() },
                    "known": seen,
                    "locked": locked,
                    "hint": if locked { lock.map_or("", |lock| text(lock, "hint")) } else { "" },
                })
            })
            .collect();
        let features: Vec<Value> = place
            .into_iter()
            .flat_map(|row| rows(row, "features"))
            .filter(|row| reached.contains(&self.feature(text(row, "id"))))
            .map(|row| {
                let seen = found.contains(&text(row, "id"));
                json!({
                    "id": text(row, "id"),
                    "name": text(row, "name"),
                    "found": seen,
                    "text": if seen { feature_text(row) } else { "" },
                })
            })
            .collect();
        let places: Vec<Value> = known
            .iter()
            .map(|id| json!({"id": id, "name": place_name(campaign, id)}))
            .collect();
        // What this seat has looked at stays filed after it leaves the room.
        let evidence: Vec<Value> = every_feature(campaign)
            .filter(|row| found.contains(&text(row, "id")))
            .map(|row| {
                json!({
                    "id": text(row, "id"),
                    "title": text(row, "name"),
                    "text": feature_text(row),
                })
            })
            .collect();
        let present: Vec<Value> = rows(document(campaign), "npcs")
            .filter(|row| self.stands_here(text(row, "id")))
            .map(|row| json!({"id": text(row, "id"), "name": text(row, "name")}))
            .collect();
        json!({
            "location": place.map(|row| json!({
                "id": here,
                "name": place_name(campaign, here),
                "description": place_text(row),
                "exits": exits,
                "features": features,
            })),
            "places": places,
            "evidence": evidence,
            "present": present,
            "items": self.lying_here(campaign, seat),
            "held": self.held_by(campaign, seat),
            "objectives": self.aims_of(campaign, seat),
            "journal": self.journal(campaign, seat),
        })
    }

    fn lying_here(&self, campaign: &Value, seat: &str) -> Vec<Value> {
        rows(document(campaign), "items")
            .filter(|item| {
                let id = text(item, "id");
                let here = !self.here().is_empty()
                    && self
                        .known(id, "located_at")
                        .any(|(at, _)| at == self.here());
                here && self.noticed(seat, id)
            })
            .map(|item| self.item_row(item, seat))
            .collect()
    }

    fn held_by(&self, campaign: &Value, seat: &str) -> Vec<Value> {
        if seat.is_empty() {
            return Vec::new();
        }
        rows(document(campaign), "items")
            .filter(|item| self.holder_of(text(item, "id")) == Some(seat))
            .map(|item| self.item_row(item, seat))
            .collect()
    }

    fn item_row(&self, item: &Value, seat: &str) -> Value {
        let id = text(item, "id");
        let page = text(item, "text");
        let read = self
            .listed(seat, "found")
            .any(|name| name.strip_prefix("page:") == Some(id));
        json!({
            "id": id,
            "name": text(item, "name"),
            "readable": !page.is_empty(),
            "text": if read { page } else { "" },
        })
    }

    /// The journal one seat opens: passages, places, evidence, foes and gear. An entry
    /// is new until this player opens it, and updated once its words change after that.
    pub fn codex(&self, campaign: &Value, seat: &str) -> Value {
        if seat.is_empty() {
            return json!({"scenario": [], "locations": [], "evidence": [], "enemies": [], "gear": []});
        }
        let read = &self.node(seat)["read"];
        let card = |page: &str, id: &str, title: &str, words: &str| {
            json!({"id": format!("{page}:{id}"), "section": page, "text": words,
            "title": if title.is_empty() { id } else { title }})
        };
        let marked = |mut cards: Vec<Value>| {
            for card in &mut cards {
                let status = match read[text(card, "id")].as_str() {
                    None => "new",
                    Some(words) if words == words_of(card) => "reviewed",
                    Some(_) => "updated",
                };
                card["status"] = json!(status);
            }
            cards
        };
        let passages = self
            .journal(campaign, seat)
            .iter()
            .map(|row| {
                let mut card = card(
                    "scenario",
                    text(row, "id"),
                    text(row, "title"),
                    text(row, "text"),
                );
                card["expansions"] = row["expansions"].clone();
                card
            })
            .collect();
        let places = self
            .listed(seat, "known_places")
            .map(|id| {
                // A place the seat has only heard of is a name.
                let row = place(campaign, id).filter(|_| self.node(id)["visited"] == true);
                let words = row.map_or("", |row| match text(row, "journal") {
                    "" => place_text(row),
                    words => words,
                });
                card("location", id, &place_name(campaign, id), words)
            })
            .collect();
        // What this seat has looked at or read stays filed after it leaves the room.
        let found: Vec<&str> = self.listed(seat, "found").collect();
        let looked = every_feature(campaign)
            .filter(|row| found.contains(&text(row, "id")))
            .map(|row| {
                card(
                    "evidence",
                    text(row, "id"),
                    text(row, "name"),
                    feature_text(row),
                )
            });
        let pages = rows(document(campaign), "items")
            .filter(|item| found.contains(&format!("page:{}", text(item, "id")).as_str()))
            .map(|item| {
                card(
                    "evidence",
                    text(item, "id"),
                    text(item, "name"),
                    text(item, "text"),
                )
            });
        let gear = rows(document(campaign), "items")
            .filter(|item| self.holder_of(text(item, "id")) == Some(seat))
            .map(|item| {
                let mut card = card(
                    "gear",
                    text(item, "id"),
                    text(item, "name"),
                    text(item, "description"),
                );
                card["kind"] = json!(match text(item, "kind") {
                    "" => "item",
                    kind => kind,
                });
                card
            })
            .collect();
        json!({
            "scenario": marked(passages),
            "locations": marked(places),
            "evidence": marked(looked.chain(pages).collect()),
            "enemies": marked(self.foes_met(campaign)),
            "gear": marked(gear),
        })
    }

    /// Every kind of foe the party has met, once each. What it took to beat one is
    /// written down when one falls.
    fn foes_met(&self, campaign: &Value) -> Vec<Value> {
        let mut cards: Vec<Value> = Vec::new();
        for (at, fight) in rows(document(campaign), "encounters").enumerate() {
            let now = rows(self.node(&fight_node(at)), "foes");
            for (foe, now) in rows(fight, "enemies").zip(now) {
                if now["met"] != true || flag(foe, "hidden") {
                    continue;
                }
                let name = match text(foe, "name") {
                    "" => text(now, "id"),
                    name => name,
                };
                let id = format!("enemy:{name}");
                let known = cards.iter().position(|card| card["id"] == id.as_str());
                let at = known.unwrap_or_else(|| {
                    let words = [text(foe, "journal"), text(foe, "description")]
                        .into_iter()
                        .find(|words| !words.is_empty())
                        .unwrap_or("");
                    let mut card = json!({"id": id, "section": "enemy", "kind": "enemy",
                    "title": name, "name": name, "text": words, "expansions": []});
                    for key in ["tier", "art"] {
                        if !text(foe, key).is_empty() {
                            card[key] = foe[key].clone();
                        }
                    }
                    cards.push(card);
                    cards.len() - 1
                });
                if now["beaten"] == true && cards[at].get("hp").is_none() {
                    if let Some(health) =
                        foe.get("max_hp").or(foe.get("hp")).and_then(Value::as_i64)
                    {
                        cards[at]["hp"] = json!(health);
                        cards[at]["expansions"] =
                            json!([{"text": format!("Total health: {health}")}]);
                    }
                }
            }
        }
        cards
    }

    /// What every seat at the table may hear said aloud. One seat's private find
    /// stays off it, so a line written from this view tells nobody a secret.
    pub fn shared(&self, campaign: &Value) -> Value {
        let names = self.seats();
        let mut views = names.iter().map(|seat| self.view(campaign, seat));
        let Some(mut open) = views.next() else {
            return self.view(campaign, "");
        };
        for other in views {
            for list in [
                "/location/features",
                "/places",
                "/evidence",
                "/items",
                "/objectives",
                "/journal",
            ] {
                let theirs = other.pointer(list).cloned().unwrap_or(json!([]));
                if let Some(rows) = open.pointer_mut(list).and_then(Value::as_array_mut) {
                    rows.retain(|row| holds_row(&theirs, row));
                }
            }
            // A way is named only when both seats know it. It stays listed either way.
            let theirs = other
                .pointer("/location/exits")
                .cloned()
                .unwrap_or(json!([]));
            for exit in open
                .pointer_mut("/location/exits")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                let same = theirs
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|row| row["id"] == exit["id"]);
                if let Some(same) = same.filter(|row| row["known"] == json!(false)) {
                    *exit = same.clone();
                } else if same.is_some_and(|row| row["locked"] == json!(true)) {
                    exit["locked"] = json!(true);
                }
            }
        }
        let mut carried = Vec::new();
        for seat in names {
            for item in self.held_by(campaign, seat) {
                let noticed = names
                    .iter()
                    .all(|other| self.noticed(other, text(&item, "id")));
                if noticed {
                    carried.push(json!({"id": item["id"], "name": item["name"], "seat": seat}));
                }
            }
        }
        let facts: Vec<Value> = self
            .facts()
            .filter(|fact| names.iter().all(|seat| visible_fact(fact, seat)))
            .map(|fact| json!({"id": text(fact, "id"), "text": text(fact, "text")}))
            .collect();
        open["held"] = json!(carried);
        open["facts"] = json!(facts);
        open
    }

    /// The names and secrets a line said to the whole table must not contain.
    pub fn unspoken(&self, campaign: &Value) -> Vec<String> {
        let doc = document(campaign);
        let open = self.shared(campaign);
        let names = self.seats();
        let known = |list: &str, id: &str| {
            !names.is_empty()
                && names
                    .iter()
                    .all(|seat| self.listed(seat, list).any(|row| row == id))
        };
        let mut hidden: Vec<String> = Vec::new();
        for row in rows(doc, "locations") {
            let id = text(row, "id");
            if !known("known_places", id) && id != self.here() {
                hidden.push(place_name(campaign, id));
            }
            for feature in rows(row, "features") {
                if flag(feature, "hidden") && !known("found", text(feature, "id")) {
                    hidden.push(text(feature, "name").to_string());
                }
            }
        }
        for item in rows(doc, "items") {
            if !names
                .iter()
                .all(|seat| self.noticed(seat, text(item, "id")))
            {
                hidden.push(text(item, "name").to_string());
            }
        }
        for person in rows(doc, "npcs").filter(|row| flag(row, "hidden")) {
            hidden.push(text(person, "name").to_string());
        }
        for fact in self.facts() {
            if !open["facts"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| row["id"] == fact["id"])
            {
                hidden.push(text(fact, "text").trim_end_matches('.').to_string());
            }
        }
        // A name the table already reads somewhere is not a secret. An id is not read.
        let mut said = Vec::new();
        read_aloud(&open, &mut said);
        hidden
            .into_iter()
            .map(|name| bare_name(&name).to_string())
            .filter(|name| {
                !name.is_empty()
                    && !said
                        .iter()
                        .any(|words| crate::provider::phrase_in_sentence(words, name))
            })
            .collect()
    }

    /// The whole scenario for the GM, linked by id.
    pub fn world(&self, campaign: &Value) -> Value {
        let doc = document(campaign);
        let here = self.here();
        let knows = |place: &str| {
            self.seats()
                .iter()
                .any(|seat| self.listed(seat, "known_places").any(|id| id == place))
        };
        let locations: Vec<Value> = rows(doc, "locations")
            .map(|row| {
                let id = text(row, "id");
                json!({
                    "id": id,
                    "name": place_name(campaign, id),
                    "description": place_text(row),
                    "exits": self
                        .known(id, "leads_to")
                        .map(|(to, _)| json!({"id": to, "name": place_name(campaign, to)}))
                        .collect::<Vec<_>>(),
                    "features": rows(row, "features")
                        .map(|feature| json!({
                            "id": text(feature, "id"),
                            "name": text(feature, "name"),
                            "text": feature_text(feature),
                            "hidden": flag(feature, "hidden"),
                        }))
                        .collect::<Vec<_>>(),
                    "known": knows(id),
                    "here": id == here,
                })
            })
            .collect();
        let facts: Vec<Value> = self
            .facts()
            .map(|fact| {
                let mut row = fact.clone();
                row["secret"] = json!(text(fact, "kind") == "gm_secret");
                row
            })
            .collect();
        let objectives: Vec<Value> = rows(doc, "objectives")
            .map(|aim| {
                json!({
                    "name": text(aim, "name"),
                    "description": text(aim, "description"),
                    "status": self.status_of(text(aim, "name")),
                    "requires_fact": text(aim, "requires_fact"),
                    "when": aim.get("when").cloned().unwrap_or(json!("start")),
                })
            })
            .collect();
        let placed = |row: &Value, now: &Value| {
            let mut row = row.clone();
            if !row["location"].is_null() || now["stands"] != "" {
                row["location"] = now["stands"].clone();
            }
            row
        };
        let people: Vec<Value> = rows(doc, "npcs")
            .map(|row| placed(row, self.node(text(row, "id"))))
            .collect();
        let encounters: Vec<Value> = rows(doc, "encounters")
            .enumerate()
            .map(|(at, row)| {
                let now = self.node(&fight_node(at));
                let mut row = placed(row, now);
                row["state"] = json!(match now["beaten"] == true {
                    true => "defeated",
                    false => "waiting",
                });
                row
            })
            .collect();
        json!({
            "locations": locations,
            "npcs": people,
            "items": doc.get("items").cloned().unwrap_or(json!([])),
            "encounters": encounters,
            "facts": facts,
            "objectives": objectives,
            "links": self.links(campaign),
            "journal": doc.get("journal").cloned().unwrap_or(json!([])),
            "journal_open": campaign["progress"]["journal"].clone(),
            "ai_permissions": campaign["progress"].get("ai").cloned().unwrap_or(json!([])),
        })
    }

    /// The scenario's authored graph, and whether each link is true yet.
    pub fn links(&self, campaign: &Value) -> Vec<Value> {
        let doc = document(campaign);
        let known = |fact: &str| {
            self.facts()
                .find(|row| text(row, "id") == fact)
                .is_some_and(|row| self.seats().iter().any(|seat| learned(row, seat)))
        };
        let mut out = Vec::new();
        for place in rows(doc, "locations") {
            let from = text(place, "id");
            for (to, way) in self.known(from, "leads_to") {
                let open =
                    lock_on(campaign, from, to).is_none() || rows(way, "open_to").next().is_some();
                out.push(json!({"from": from, "to": to, "kind": "exit", "met": open}));
            }
        }
        for person in rows(doc, "npcs") {
            for fact in names(&person["reacts_to"]) {
                out.push(json!({
                    "from": text(person, "id"),
                    "to": fact,
                    "kind": "reacts_to",
                    "met": known(fact),
                }));
            }
        }
        for aim in rows(doc, "objectives") {
            let fact = text(aim, "requires_fact");
            if !fact.is_empty() {
                out.push(json!({
                    "from": text(aim, "name"),
                    "to": fact,
                    "kind": "requires_fact",
                    "met": known(fact),
                }));
            }
        }
        out
    }

    fn journal(&self, campaign: &Value, seat: &str) -> Vec<Value> {
        let open: Vec<&str> = self.listed(seat, "journal").collect();
        let entry =
            |id: &str| rows(document(campaign), "journal").find(|row| text(row, "id") == id);
        open.iter()
            .filter_map(|id| entry(id))
            .filter(|row| text(row, "expands").is_empty())
            .map(|row| {
                let id = text(row, "id");
                let more: Vec<Value> = open
                    .iter()
                    .filter_map(|other| entry(other))
                    .filter(|other| text(other, "expands") == id)
                    .map(|other| json!({"id": text(other, "id"), "text": text(other, "text")}))
                    .collect();
                let title = if text(row, "title").is_empty() {
                    id
                } else {
                    text(row, "title")
                };
                json!({"id": id, "title": title, "text": text(row, "text"), "expansions": more})
            })
            .collect()
    }

    fn aims_of(&self, campaign: &Value, seat: &str) -> Vec<Value> {
        let known = |id: &str| {
            self.facts()
                .any(|fact| text(fact, "id") == id && learned(fact, seat))
        };
        let pursues = |name: &str| {
            let aim = format!("aim:{name}");
            self.known(seat, "pursues").any(|(id, _)| id == aim)
        };
        rows(document(campaign), "objectives")
            .filter(|aim| pursues(text(aim, "name")))
            .map(|aim| {
                let name = text(aim, "name");
                let words = rows(aim, "updates")
                    .filter(|step| known(text(step, "requires_fact")))
                    .map(|step| text(step, "description"))
                    .rfind(|words| !words.is_empty())
                    .unwrap_or(text(aim, "description"));
                json!({
                    "name": name,
                    "description": words,
                    "status": self.status_of(name),
                })
            })
            .collect()
    }
}

/// A short mark of an entry's words, to tell whether they changed since it was read.
pub(crate) fn words_of(card: &Value) -> String {
    let words = json!([card["text"], card["expansions"]]).to_string();
    let digest = format!("{:x}", Sha256::digest(words.as_bytes()));
    digest[..16].to_string()
}

fn read_aloud<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
    match value {
        Value::String(words) => out.push(words),
        Value::Array(rows) => rows.iter().for_each(|row| read_aloud(row, out)),
        Value::Object(rows) => rows
            .iter()
            .filter(|(key, _)| *key != "id")
            .for_each(|(_, row)| read_aloud(row, out)),
        _ => {}
    }
}

fn holds_row(list: &Value, row: &Value) -> bool {
    list.as_array().is_some_and(|rows| rows.contains(row))
}
