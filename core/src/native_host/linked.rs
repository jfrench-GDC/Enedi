//! The other tables that play the same deal as this one.
//!
//! One program serves them all. Each is a host of its own with its own save, its
//! own invite and its own GM link, and a request goes to the table whose link it
//! carries. The first table is the home of the rest: it starts them, and starts
//! them again after the program has been closed.

use std::sync::Arc;

use serde_json::{json, Value};

use super::{clock, locked, persist, NativeHost};
use crate::linked_tables::{self, PART};
use crate::store::Store;

const WAITS: &str = "The GM seats every table first, and then deals to all of them";

/// The record that a table belongs to, once it has been dealt to.
fn deal_of(campaign: &Value) -> Option<(&str, &str)> {
    let note = &campaign[PART];
    Some((note["of"].as_str()?, note["table"].as_str()?))
}

/// Whether this table still waits for the deal. A GM can say that it plays alone.
fn undealt(campaign: &Value) -> bool {
    linked_tables::used(&campaign["document"]) && campaign[PART].is_null()
}

/// Why nobody can play here yet.
pub(crate) fn waits(campaign: &Value) -> Option<&'static str> {
    undealt(campaign).then_some(WAITS)
}

fn seats(campaign: &Value) -> Vec<Value> {
    let party = campaign["scenario"]["party"].as_array();
    let name = |id: &str| {
        let row = party.into_iter().flatten().find(|row| row["id"] == id);
        row.and_then(|row| row["name"].as_str())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(id)
            .to_string()
    };
    let all = ["seats", "turn_order"];
    let all = all.iter().find_map(|key| {
        let rows = campaign[*key].as_array()?.iter();
        let ids: Vec<&str> = rows
            .filter_map(|row| row.as_str().or(row["id"].as_str()))
            .collect();
        (!ids.is_empty()).then_some(ids)
    });
    let all = all.unwrap_or_default().into_iter();
    all.map(|id| json!({"id": id, "name": name(id)})).collect()
}

impl NativeHost {
    /// The record as it stands for this table: the one it was dealt with, or the
    /// one that the GM still fills in.
    fn linked_record(&self, campaign: &Value) -> Result<Option<(String, Value)>, String> {
        if let Some((of, _)) = deal_of(campaign) {
            let held = Store::open(&self.path)?.linked(of)?;
            return Ok(held.map(|held| (of.to_string(), held)));
        }
        if !undealt(campaign) {
            return Ok(None);
        }
        let before = Store::open(&self.path)?.linked(&self.campaign_id)?;
        let fresh = self.linked_start(campaign, &before.unwrap_or_default());
        Ok(Some((self.campaign_id.clone(), fresh)))
    }

    fn linked_start(&self, campaign: &Value, before: &Value) -> Value {
        let document = &campaign["document"];
        linked_tables::start(document, &self.campaign_id, &seats(campaign), before)
    }

    /// What a desk at this table shows of the others. `link` makes an address of
    /// one table's host, for the GM.
    pub(crate) fn linked_view(
        &self,
        campaign: &Value,
        gm: bool,
        link: impl Fn(&NativeHost) -> Value,
    ) -> Option<Value> {
        let (_, record) = self.linked_record(campaign).ok()??;
        let here = deal_of(campaign).map_or("1", |(_, table)| table);
        let mut shown = linked_tables::shown(&record, here, gm);
        if gm {
            shown["may_deal"] = json!(undealt(campaign));
            for other in locked(&self.beside).iter() {
                let id = &other.campaign_id;
                let rows = record["tables"].as_array().into_iter().flatten();
                let Some(at) = rows.clone().position(|row| row["campaign"] == **id) else {
                    continue;
                };
                shown["tables"][at]["links"] = link(other);
            }
        }
        Some(shown)
    }

    /// Something the GM does with the tables as a whole.
    pub(crate) fn linked_act(&self, id: &str, body: &Value) -> Result<String, String> {
        match body["do"].as_str() {
            Some("deal") => {
                // Names that the GM typed last are seated before anything is dealt.
                for seat in body["names"].as_array().into_iter().flatten().take(200) {
                    let mut seat = seat.clone();
                    seat["do"] = json!("name");
                    self.linked_act("", &seat)?;
                }
                return self.deal();
            }
            Some("alone") => return self.play_alone(),
            _ => {}
        }
        let campaign = self.world().campaign;
        let (key, fresh) = (self.linked_record(&campaign)?).ok_or("These rules use one table")?;
        let said = Store::open(&self.path)?.change_linked(&key, |held| {
            // Until the deal, the record follows the book and the characters.
            if undealt(&campaign) || held.is_null() {
                *held = fresh;
            }
            linked_tables::act(held, id, body)
        })?;
        Ok(said)
    }

    /// Nobody compares this game with another one.
    fn play_alone(&self) -> Result<String, String> {
        self.note_deal(json!({"alone": true}))?;
        Ok("This table plays by itself".into())
    }

    /// Give every table its own copy of the game as it is before the first move.
    fn deal(&self) -> Result<String, String> {
        let mut state = locked(&self.state);
        let campaign = state["campaigns"][&self.campaign_id].clone();
        if deal_of(&campaign).is_some() {
            return Ok("The cards are dealt".into());
        }
        if !undealt(&campaign) {
            return Err("These rules use one table".into());
        }
        if crate::session_host::begun(&campaign).is_some() {
            return Err("This game has begun. Start a new one first".into());
        }
        let (_, mut record) = self.linked_record(&campaign)?.ok_or("There is no deal")?;
        if let Some(clash) = linked_tables::clashes(&record).first() {
            return Err(clash["text"].as_str().unwrap_or("").to_string());
        }
        let of = crate::native_desk::fresh_id("deal");
        let count = record["tables"].as_array().map_or(0, Vec::len);
        let mut others = Vec::new();
        for at in 0..count {
            let table = record["tables"][at]["id"].clone();
            let mut own = campaign.clone();
            own[PART] = json!({"of": of, "table": table});
            if at == 0 {
                record["tables"][at]["campaign"] = json!(self.campaign_id);
                state_with(&mut state, &self.campaign_id, own.clone());
                continue;
            }
            let id = format!("{}--{of}-{}", self.campaign_id, at + 1);
            let label = record["tables"][at]["label"].as_str().unwrap_or("");
            own["title"] = json!(format!(
                "{} ({label})",
                campaign["title"].as_str().unwrap_or(&self.campaign_id)
            ));
            own["id"] = json!(id);
            record["tables"][at]["campaign"] = json!(id);
            others.push((id, own));
        }
        let next = state.clone();
        // Until the last of these is saved, the table still waits for its deal.
        state["campaigns"][&self.campaign_id] = campaign;
        record["stage"] = json!("playing");
        Store::open(&self.path)?.change_linked(&of, |held| {
            *held = record;
            Ok(())
        })?;
        let mut opened = Vec::new();
        for (id, own) in others {
            opened.push(self.open_beside(&id, own)?);
        }
        let next = self.whole(&next);
        persist(&self.path, &self.campaign_id, &next)?;
        self.hold(&mut state, next);
        *locked(&self.beside) = opened;
        Ok("Every table has the same deal".into())
    }

    fn note_deal(&self, note: Value) -> Result<(), String> {
        let mut state = locked(&self.state);
        if !undealt(&state["campaigns"][&self.campaign_id]) {
            return Err("The cards are dealt already".into());
        }
        let mut next = self.whole(&state);
        next["campaigns"][&self.campaign_id][PART] = note;
        persist(&self.path, &self.campaign_id, &next)?;
        self.hold(&mut state, next);
        Ok(())
    }

    fn open_beside(&self, id: &str, campaign: Value) -> Result<Arc<NativeHost>, String> {
        let running = locked(&self.running).clone();
        let mut host = NativeHost::open(&self.path, id, campaign)?
            .with_ai(self.ai.clone())
            .with_invites(&self.public_url, self.lan);
        host.running = std::sync::Mutex::new(running);
        if !host.has_table_tokens() {
            host.request(json!({"op": "tokens",
                "host_token": crate::host_http::random_secret(),
                "guest_token": crate::host_http::random_secret()}))?;
        }
        let host = Arc::new(host);
        clock::tick(&host);
        Ok(host)
    }

    /// Put the other tables of the game that is on this one in reach again.
    pub(super) fn gather(&self) -> Result<(), String> {
        let campaign = self.world().campaign;
        let mut opened = Vec::new();
        if let (Some((_, "1")), Some((_, record))) =
            (deal_of(&campaign), self.linked_record(&campaign)?)
        {
            let tables = record["tables"].as_array().into_iter().flatten();
            for id in tables.skip(1).filter_map(|row| row["campaign"].as_str()) {
                opened.push(self.open_beside(id, json!({}))?);
            }
        }
        *locked(&self.beside) = opened;
        Ok(())
    }

    /// The table that holds this link or this connection, when it is another one.
    pub(super) fn whose(&self, tokens: &[&str]) -> Option<Arc<NativeHost>> {
        let beside = locked(&self.beside);
        let mut given = tokens.iter().filter(|token| !token.is_empty());
        given.find_map(|token| {
            let found = beside.iter().find(|host| host.knows(token));
            found.cloned()
        })
    }

    fn knows(&self, token: &str) -> bool {
        self.host_token_matches(token)
            || self.guest_token_matches(token)
            || locked(&self.state)["connection_tokens"]
                .as_object()
                .is_some_and(|all| all.values().any(|held| held == token))
    }

    /// Hand in the final score once the game at this table is over. A failed save
    /// is tried again with the next request.
    pub(super) fn hand_in(&self, state: &Value) {
        let campaign = &state["campaigns"][&self.campaign_id];
        let Some((of, table)) = deal_of(campaign) else {
            return;
        };
        let settled = &campaign["session"][crate::scoring::KEPT]["settled"];
        if settled.is_null() || locked(&self.handed).as_deref() == Some(of) {
            return;
        }
        let teams = &campaign["session"]["seating"]["team"];
        let done = Store::open(&self.path).and_then(|mut store| {
            store.change_linked(of, |held| {
                let scores = linked_tables::scores(&held["plan"], settled, teams);
                linked_tables::hand_in(held, table, &scores);
                Ok(())
            })
        });
        if done.is_ok() {
            *locked(&self.handed) = Some(of.to_string());
        }
    }

    /// Why the game here cannot be replaced by a new one yet.
    pub(super) fn held_by_others(&self, campaign: &Value) -> Result<(), String> {
        let Some((_, table)) = deal_of(campaign) else {
            return Ok(());
        };
        if table != "1" {
            return Err("The next game starts at Table 1, for every table".into());
        }
        match self.linked_record(campaign)? {
            Some((_, record)) if !linked_tables::over(&record) => Err(
                "Other tables play the same deal. Let them finish first, or say that \
                     nobody waits for them"
                    .into(),
            ),
            _ => Ok(()),
        }
    }
}

fn state_with(state: &mut Value, id: &str, campaign: Value) {
    state["campaigns"][id] = campaign;
}
