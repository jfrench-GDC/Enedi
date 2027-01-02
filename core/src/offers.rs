//! Seat offers for a procedure table. The host supplies the campaign snapshot.
use serde_json::{json, Map, Value};

const END_TURN: &str = "end-turn";
const PASS: &str = "pass-turn";
const TURN_BLOCKED: &str = "Resolve the open choice before the turn ends";

pub fn offers(view: &str) -> Result<String, String> {
    let view: Value = serde_json::from_str(view).map_err(|err| err.to_string())?;
    let mut view = crate::journeys::offer::seat(&view)?;
    if view["pending"]["pause"]["talk"].is_object() {
        name_people(view.to_mut());
    }
    let view: &Value = &view;
    let mut body = json!({
        "waiting": seat_waiting(view),
        "zones": zone_rows(view),
        "actions": action_list(view)?,
        "resources": resource_rows(view),
        "tracks": track_rows(view),
    });
    let worked = derived_rows(view);
    if !worked.is_empty() {
        body["derived"] = json!(worked);
    }
    let pots = pot_rows(view);
    if !pots.is_empty() {
        body["pots"] = json!(pots);
    }
    let pushed = crate::skill_tests::boards(&view["surfaces"], &view["pushed"], |seat| {
        name_of(view, seat)
    });
    if !pushed.is_empty() {
        body["pushed"] = json!(pushed);
    }
    if let Some(journey) = crate::journeys::offer::summary(view) {
        body["journey"] = journey;
    }
    let sees = (view["kind"] != "gm").then(|| view["actor"].as_str().unwrap_or(""));
    let drawings = crate::sketches::shown(&view["canvases"], &view["drawings"], sees, |seat| {
        name_of(view, seat)
    });
    if !drawings.is_empty() {
        body["drawings"] = json!(drawings);
    }
    let things = crate::props::lines(view, &view["physical"], |seat| name_of(view, seat));
    if !things.is_empty() {
        body["things"] = json!(things);
    }
    let told = view["actor"].as_str().unwrap_or("").to_string();
    let told = crate::table_talk::shown(&view["signals"], &told, |seat| name_of(view, seat));
    if !told.is_empty() {
        body["signals"] = json!(told);
    }
    let reads = (view["kind"] != "gm").then(|| view["actor"].as_str().unwrap_or(""));
    let log = crate::table_talk::log(&view["observed"], reads, |seat| name_of(view, seat));
    if !log.is_empty() {
        body["written_down"] = json!(log);
    }
    if let Some(turn) = turn(view) {
        body["turn"] = turn.shown(&view["seats"]);
    }
    if let Some(boards) = crate::boards::play::shown(view) {
        body["boards"] = boards;
    }
    if view["score"].is_object() {
        body["score"] = view["score"].clone();
    }
    if crate::teams::used(view) {
        let actor = view["actor"].as_str().unwrap_or("");
        body["table"] = json!(crate::teams::shown(view, &view["seating"], actor));
    }
    serde_json::to_string(&body).map_err(|err| err.to_string())
}

/// The question that has a player push a piece along a board.
fn launch_row(view: &Value, decision: &str, pause: &Value) -> Option<Value> {
    let board = pause["launch"].as_object()?;
    let asked = text(pause.get("prompt"));
    let asked = if asked.is_empty() {
        "Push a piece"
    } else {
        &asked
    };
    let mut row = chip(&format!("answer-{decision}-launch"), asked, json!({}), "");
    row["launch"] = json!(board);
    for piece in row["launch"]["pieces"].as_array_mut().into_iter().flatten() {
        piece["who"] = json!(name_of(view, piece["by"].as_str().unwrap_or("")));
    }
    Some(row)
}

/// The question that picks from a collection, with what is there to pick.
fn pick_row(view: &Value, decision: &str, pause: &Value) -> Option<Value> {
    let limits = pause["pick"].as_object()?;
    let asked = text(pause.get("prompt"));
    let asked = if asked.is_empty() { "Choose" } else { &asked };
    let mut row = chip(&format!("answer-{decision}-pick"), asked, json!({}), "");
    row["pick"] = json!(limits);
    let named = |id: &Value| {
        let people = ["seats", "scene_actors"].map(|part| view[part].as_array());
        let mut people = people.into_iter().flatten().flatten();
        people
            .find(|row| row["id"] == *id)
            .map(|row| row["name"].clone())
    };
    row["pick"]["things"] = (pause["options"].as_array().into_iter().flatten())
        .map(|thing| {
            let label = named(&thing["id"]).unwrap_or_else(|| thing["label"].clone());
            json!({"id": thing["id"], "label": label})
        })
        .collect();
    Some(row)
}

/// Where the table stands in its round, when the book says whose turn it is.
fn turn(view: &Value) -> Option<crate::turns::Now<'_>> {
    crate::turns::now(view, &view["seating"], &[])
}

/// What a seat reads off the table, without what it may do.
pub(crate) fn standing(view: &Value) -> Result<Value, String> {
    let view = crate::journeys::offer::seat(view)?;
    let view: &Value = &view;
    let mut body = json!({
        "zones": zone_rows(view),
        "resources": resource_rows(view),
        "tracks": track_rows(view),
    });
    if let Some(journey) = crate::journeys::offer::summary(view) {
        body["journey"] = journey;
    }
    Ok(body)
}

/// The player screen is not showing Actions or Authored actions.
pub const SHELVED_ACTIONS: &str = "Put Actions on the player screen in Studio";
pub const NO_INCOMING_ATTACK: &str = "You have no incoming attack";

pub fn unaffordable_pool(attribute: &str, need: i64, have: i64) -> String {
    let short = need - have;
    format!(
        "Your dice this round don't cover the {attribute} x{short} that needs. Roll the next round to try again."
    )
}

/// The player-facing reason a play command must be refused. An empty string means it may run.
pub fn action_blocked(view: &Value, action_id: &str) -> Result<String, String> {
    if action_id.is_empty() {
        return Ok("Unknown action".into());
    }
    let view = crate::journeys::offer::seat(view)?;
    let view: &Value = &view;
    let Some(row) = procedures(view)
        .into_iter()
        .find(|row| text(row.get("id")) == action_id)
    else {
        return Ok("Unknown action".into());
    };
    if !to_start(&row) {
        return Ok("Unknown action".into());
    }
    // The editor report publishes player procedures on player faces only.
    if view.get("kind").and_then(Value::as_str) == Some("gm") {
        return Ok("Unknown action".into());
    }
    if layout_hides_actions(view) {
        return Ok(SHELVED_ACTIONS.into());
    }
    if crate::journeys::offer::hidden(view, text(view.get("actor")).as_str(), &row) {
        return Ok("That is not possible here".into());
    }
    blocked(view, text(view.get("actor")).as_str(), &row)
}

/// Whether a player can start this. An answer is played only when something asks for it.
fn to_start(row: &Value) -> bool {
    row["player_action"] == true && row["responds"].is_null()
}

/// `None` when this view has no layout. `true` when both action controls are off the screen.
fn layout_hides_actions(view: &Value) -> bool {
    let Some(layout) = view.get("layout") else {
        return false;
    };
    let Some(zones) = layout.as_object() else {
        return true;
    };
    !zones.iter().any(|(zone, items)| {
        zone != "off"
            && items.as_array().is_some_and(|rows| {
                rows.iter()
                    .any(|item| matches!(item.as_str(), Some("actions" | "authored_actions")))
            })
    })
}

/// A number or permission of this character, worked out now.
fn derived(view: &Value, actor: &str, id: &str) -> Result<crate::modifiers::Worked, String> {
    crate::modifiers::value(view, id, &mut |node, rule| match rule {
        true => Ok(json!(truth(view, actor, &Value::Null, node)?)),
        false => eval(view, actor, &Value::Null, node),
    })
}

/// The worked out values the author shows players, each with how it came about.
/// One that cannot be worked out for this seat is left out.
fn derived_rows(view: &Value) -> Vec<Value> {
    let actor = text(view.get("actor"));
    let rows = view["derived"].as_array().into_iter().flatten();
    let shown = rows.filter(|row| row["shown"] == true);
    let told = shown.filter_map(|row| {
        let id = row["id"].as_str()?;
        let worked = derived(view, &actor, id).ok()?;
        Some(
            json!({"id": id, "label": row["label"].as_str().unwrap_or(id),
            "current": worked.value, "why": crate::modifiers::says(&worked)}),
        )
    });
    told.collect()
}

fn resource_rows(view: &Value) -> Vec<Value> {
    let actor = text(view.get("actor"));
    let gm = view.get("kind").and_then(Value::as_str) == Some("gm");
    view.get("resources")
        .and_then(Value::as_object)
        .map(|rows| {
            rows.iter()
                .filter(|(_, meta)| {
                    gm || meta.get("visibility").and_then(Value::as_str) != Some("gm")
                })
                // The rules read a number kept aside. The sheet is where players see it.
                .filter(|(_, meta)| meta["aside"] != true)
                .filter(|(rid, _)| unread(&view["unread"], rid, &actor).is_none())
                .flat_map(|(rid, meta)| {
                    let row = |id: &str, label: &str| {
                        json!({
                            "id": id, "label": label,
                            "maximum": meta.get("max").and_then(i64_of).unwrap_or(0),
                            "current": amount(view, id, &actor),
                        })
                    };
                    if meta["each"] == true {
                        let start = crate::sheet::entry_id(rid, "");
                        let mut names = numbers_named(view, &start, &actor);
                        names.sort();
                        let named = names.iter();
                        return named
                            .map(|name| row(&format!("{start}{name}"), name))
                            .collect();
                    }
                    let label = meta.get("label").and_then(Value::as_str);
                    vec![row(rid, label.unwrap_or(rid))]
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The names this character has a number for in one table.
fn numbers_named(view: &Value, start: &str, actor: &str) -> Vec<String> {
    let values = view["values"].as_object().into_iter().flat_map(Map::keys);
    values
        .filter(|key| key.contains(start))
        .filter_map(|key| {
            let parts: Vec<Value> = serde_json::from_str(key).ok()?;
            let name = parts.get(1)?.as_str()?.strip_prefix(start)?;
            (parts[0] == actor).then(|| name.to_string())
        })
        .collect()
}

fn track_rows(view: &Value) -> Vec<Value> {
    let Some(rows) = view.get("tracks").and_then(Value::as_object) else {
        return Vec::new();
    };
    let gm = view.get("kind").and_then(Value::as_str) == Some("gm");
    rows.iter()
        .filter(|(_, meta)| gm || meta.get("visibility").and_then(Value::as_str) != Some("gm"))
        .map(|(tid, meta)| {
            let current = track_value(view, tid);
            let maximum = meta.get("max").and_then(i64_of).unwrap_or(0);
            json!({
                "id": tid,
                "label": meta.get("label").and_then(Value::as_str).unwrap_or(tid),
                "kind": "clock",
                "current": current,
                "maximum": maximum,
                "filled": current == maximum,
            })
        })
        .collect()
}

fn name_of(view: &Value, seat: &str) -> String {
    let mut rows = view["seats"].as_array().into_iter().flatten();
    let row = rows.find(|row| row["id"] == seat);
    let name = row.and_then(|row| row["name"].as_str());
    name.unwrap_or(seat).to_string()
}

/// An open question that tells what others said calls them by their names.
fn name_people(view: &mut Value) {
    let named = json!({"seats": view["seats"]});
    let name = |seat: &str| name_of(&named, seat);
    if let Some(pause) = view.pointer_mut("/pending/pause") {
        crate::table_talk::name_prompt(pause, name);
    }
}

fn action_list(view: &Value) -> Result<Vec<Value>, String> {
    let actor = text(view.get("actor"));
    let pending = view.get("pending").filter(|row| row.is_object());
    let mut actions = Vec::new();
    if let Some(cancel) = cancel_row(pending, &actor) {
        actions.push(cancel);
    }
    if let Some(pending) = pending {
        let pause = pending.get("pause").cloned().unwrap_or(json!({}));
        let simultaneous = pause
            .get("participants")
            .and_then(Value::as_array)
            .is_some_and(|seats| {
                seats
                    .iter()
                    .any(|seat| seat.as_str() == Some(actor.as_str()))
                    && pause
                        .get("answers")
                        .and_then(Value::as_object)
                        .is_none_or(|rows| !rows.contains_key(&actor))
            });
        let voted = pause["answers"]
            .as_object()
            .is_some_and(|rows| rows.contains_key(&actor));
        let acting = pending.get("actor").and_then(Value::as_str) == Some(actor.as_str());
        let acting = crate::questions::waits_for(&pause, &actor).unwrap_or(acting);
        let decision = text(pending.get("decision"));
        if let Some(rows) = crate::commitments::offers(&pause, &actor, &decision) {
            actions.extend(rows.iter().map(|row| {
                let mut press = chip(&text(row.get("id")), &text(row.get("label")), json!({}), "");
                for key in ["write", "number", "sketch"] {
                    if !row[key].is_null() {
                        press[key] = row[key].clone();
                    }
                }
                press
            }));
        } else if (acting && !voted) || simultaneous {
            let pause = pending.get("pause").cloned().unwrap_or(json!({}));
            if pause.get("kind").and_then(Value::as_str) == Some("waiting_reaction") {
                let window = pause.get("window").and_then(Value::as_str);
                if matches!(window, Some("before" | "after")) {
                    actions.push(reaction_chip(view, &actor, &pause, "play", "Play")?);
                    actions.push(chip("pass", "Pass", json!({}), ""));
                } else if let Some(procedure) = pause
                    .get("procedure")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                {
                    actions.push(reaction_chip(view, &actor, &pause, procedure, "")?);
                    if pause.get("optional") == Some(&json!(true)) {
                        actions.push(chip("pass", "Pass", json!({}), ""));
                    }
                } else if pause.get("optional") == Some(&json!(true)) {
                    actions.push(chip("pass", "Pass", json!({}), ""));
                }
            } else if pause
                .get("participant")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
            {
                let decision = text(pending.get("decision"));
                if let Some(most) = pause.get("write") {
                    let asked = text(pause.get("prompt"));
                    let asked = if asked.is_empty() {
                        "Write your answer"
                    } else {
                        &asked
                    };
                    let mut row = chip(&format!("answer-{decision}-write"), asked, json!({}), "");
                    row["write"] = most.clone();
                    actions.push(row);
                }
                if let Some(row) = pick_row(view, &decision, &pause) {
                    actions.push(row);
                }
                if let Some(row) = launch_row(view, &decision, &pause) {
                    actions.push(row);
                }
                let listed = pause["pick"].is_null();
                for (index, item) in pause
                    .get("options")
                    .filter(|_| listed)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    let id = item.get("id").and_then(Value::as_str).unwrap_or("");
                    let label = item
                        .get("label")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(id);
                    let label = match item["whose"].as_str().filter(|seat| !seat.is_empty()) {
                        Some(seat) => {
                            let name = crate::boards::play::seat_name(view, seat);
                            format!("{name}'s {label}")
                        }
                        None => label.to_string(),
                    };
                    let id = format!("answer-{decision}-{index}");
                    let mut row = chip(&id, &label, json!({}), "");
                    // Where on a board this answer is, so that pressing it there gives it.
                    if item["to"].is_string() {
                        row["to"] = item["to"].clone();
                        row["board"] = pause["board"].clone();
                    }
                    actions.push(row);
                }
            }
        }
    }
    let procedures = view
        .get("procedures")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let gm = view.get("kind").and_then(Value::as_str) == Some("gm");
    if !gm && !layout_hides_actions(view) {
        for row in procedures.iter().filter(|row| to_start(row)) {
            if crate::journeys::offer::hidden(view, &actor, row) {
                continue;
            }
            let id = text(row.get("id"));
            let mut action = chip(
                &id,
                text(row.get("label")).as_str(),
                cost_of(view, &actor, row)?,
                &blocked(view, &actor, row)?,
            );
            let target = target_use(view, row);
            if target.another {
                if view.get("include_sheet_request") == Some(&Value::Bool(true)) && target.sheet {
                    action["target_sheet"] = json!(true);
                }
                action["target"] = json!("other");
                action["targets"] = json!(aimable(view, row, target.audience));
            }
            actions.push(action);
        }
    }
    if !actions
        .iter()
        .any(|row| row.get("id").and_then(Value::as_str) == Some(END_TURN))
    {
        let turn = turn(view);
        let waits = turn
            .as_ref()
            .and_then(|now| now.waits(&actor, &view["seats"]));
        let closes = |pass| turn.clone().is_none_or(|now| now.end(&actor, pass).1 > 0);
        let blocked = |pass: bool| {
            if pending.is_some() {
                TURN_BLOCKED.to_string()
            } else if let Some(waits) = &waits {
                waits.clone()
            } else if let Some(owed) = turn.as_ref().and_then(|now| owed(view, &actor, now, pass)) {
                owed
            } else if closes(pass) && crate::journeys::offer::foe_waits(view) {
                crate::executor::FOE_WAITS.to_string()
            } else {
                String::new()
            }
        };
        actions.push(chip(END_TURN, "End turn", json!({}), &blocked(false)));
        if turn.as_ref().is_some_and(|now| now.passes()) {
            actions.push(chip(PASS, "Pass", json!({}), &blocked(true)));
        }
    }
    Ok(actions)
}

/// What this seat must do before its turn is over, if the rules let it.
pub(crate) fn owed(
    view: &Value,
    actor: &str,
    now: &crate::turns::Now<'_>,
    pass: bool,
) -> Option<String> {
    let view = crate::journeys::offer::seat(view).ok()?;
    let view: &Value = &view;
    now.owes(actor, pass, |id| {
        let mut rows = view["procedures"].as_array().into_iter().flatten();
        rows.find(|row| row["id"] == id).is_some_and(|row| {
            let target = target_use(view, row);
            let aims = !target.another || !aimable(view, row, target.audience).is_empty();
            // The same answer a press gets, so an action nobody is shown is not owed.
            aims && matches!(action_blocked(view, id), Ok(reason) if reason.is_empty())
        })
    })
}

/// Who an action may aim at.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Audience {
    /// Another party seat.
    #[default]
    Party,
    /// A foe first, then a party seat.
    Strike,
    /// Everyone in the scene.
    Scene,
}

#[derive(Default)]
pub(crate) struct TargetUse {
    pub another: bool,
    pub audience: Audience,
    sheet: bool,
}

/// The person a topic is asked of.
pub(crate) fn spoken_to(row: &Value) -> Option<&str> {
    row.pointer("/journey/with").and_then(Value::as_str)
}

/// A card an earlier answer names. The step that asked offers only cards that
/// are there.
fn picked(card: &Value) -> bool {
    card["ref"]
        .as_str()
        .is_some_and(|name| !name.contains('.') && !name.is_empty())
}

/// Walk the same call graph for the offer, sheet request and submission.
/// A literal object is data even if it contains a step-shaped value.
pub(crate) fn target_use(doc: &Value, row: &Value) -> TargetUse {
    // Whoever a topic is asked of is the target, so there is nobody to choose.
    // A defence rolled in a foe's turn faces the foe that struck.
    if spoken_to(row).is_some() || row["journey"]["kind"] == "foe" {
        return TargetUse::default();
    }
    let scene = row["target"] == "other_actor";
    let strike = row["steps"]
        .as_array()
        .is_some_and(|steps| steps.iter().any(|step| step["op"] == "strike"));
    let mut usage = TargetUse {
        another: scene,
        audience: match (scene, strike) {
            (true, _) => Audience::Scene,
            (_, true) => Audience::Strike,
            _ => Audience::Party,
        },
        ..TargetUse::default()
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut pending = vec![&row["steps"]];
    while let Some(node) = pending.pop() {
        match node {
            Value::Object(map) if !map.contains_key("lit") => {
                let op = map.get("op").and_then(Value::as_str);
                if op == Some("strike") {
                    usage.another = true;
                }
                if (matches!(
                    op,
                    Some("advance" | "condition" | "turn" | "seat" | "respond")
                ) && node["target"] == "other")
                    || (op == Some("seat") && (node["do"] == "give" || node["do"] == "take"))
                    || (op == Some("respond") && node["who"] == "target")
                    || (matches!(op, Some("choice" | "select" | "pay"))
                        && node["ask"]["who"] == "target")
                    || crate::table_talk::needs_aim(node)
                    || crate::selection::needs_aim(node)
                    || node["ref"]
                        .as_str()
                        .is_some_and(|r| r.starts_with("aim.zone.") || r.starts_with("aim.seat."))
                {
                    usage.another = true;
                }
                if (matches!(op, Some("adjust" | "pot")) && node["target"] == "other")
                    || node["ref"].as_str().is_some_and(|r| {
                        r.starts_with("aim.resource.") || r.starts_with("aim.derived.")
                    })
                {
                    usage.another = true;
                    usage.sheet = true;
                    break;
                }
                // A foe's own roll faces the character it was called against.
                if op == Some("call") && node["by"].is_null() {
                    if let Some(id) = node["procedure"].as_str().filter(|id| seen.insert(*id)) {
                        if let Some(helper) = doc["procedures"]
                            .as_array()
                            .and_then(|rows| rows.iter().find(|r| r["id"] == id))
                        {
                            pending.push(&helper["steps"]);
                        }
                    }
                }
                pending.extend(map.values());
            }
            Value::Array(rows) => pending.extend(rows),
            _ => {}
        }
    }
    usage
}

/// Only the host supplies this scene snapshot. Never trust a client target list.
fn eligible_targets(view: &Value, audience: Audience) -> Vec<Value> {
    let scene_actor = audience == Audience::Scene;
    let rows = view[if scene_actor { "scene_actors" } else { "seats" }]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let origin = if scene_actor {
        rows.iter()
            .find(|row| row["id"] == view["actor"] && row["kind"] == "pc" && row["alive"] == true)
    } else {
        Some(view)
    };
    let Some(here) = origin
        .and_then(|row| row.get("location"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    else {
        return Vec::new();
    };
    let mut targets: Vec<Value> = rows
        .iter()
        .filter(|seat| match seat["kind"].as_str() {
            Some("pc") => true,
            Some("enemy") => audience != Audience::Party,
            Some("npc") => scene_actor,
            _ => false,
        })
        .filter(|seat| {
            seat.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty() && id != text(view.get("actor")))
                && seat.get("location").and_then(Value::as_str) == Some(here)
                && seat.get("alive").and_then(Value::as_bool) == Some(true)
                && seat.get("hidden").and_then(Value::as_bool) == Some(false)
        })
        .map(|seat| json!({"id": seat["id"], "name": seat["name"], "kind": seat["kind"]}))
        .collect();
    if audience == Audience::Strike {
        targets.sort_by_key(|seat| seat["kind"] != "enemy");
    }
    targets
}

fn aimable(view: &Value, row: &Value, audience: Audience) -> Vec<Value> {
    eligible_targets(view, audience)
        .into_iter()
        .filter(|seat| {
            crate::journeys::offer::may_aim(view, row, seat["id"].as_str().unwrap_or(""))
        })
        .collect()
}

pub(crate) fn permits_other_write(resource: &Value) -> bool {
    resource.get("owner").and_then(Value::as_str) == Some("personal")
        && resource.get("other_write").and_then(Value::as_bool) == Some(true)
}

/// A condition reaches another seat only when the author allows it.
pub(crate) fn permits_other_condition(conditions: &Value, id: &str) -> bool {
    conditions
        .as_array()
        .into_iter()
        .flatten()
        .any(|row| row["id"] == id && row["other_write"] == true)
}

pub(crate) fn require_target(
    view: &Value,
    actor: &str,
    aim: &str,
    audience: Audience,
) -> Result<(), String> {
    let view = crate::journeys::offer::seat(view)?;
    let view: &Value = &view;
    if view.get("actor").and_then(Value::as_str) != Some(actor)
        || view.get("kind").and_then(Value::as_str) != Some("pc")
        || view.get("alive").and_then(Value::as_bool) != Some(true)
        || view.get("present").and_then(Value::as_bool) != Some(true)
        || view.get("ended").and_then(Value::as_bool) != Some(false)
        || !eligible_targets(view, audience)
            .iter()
            .any(|seat| seat["id"] == aim)
    {
        return Err("No available target".into());
    }
    Ok(())
}

fn chip(id: &str, label: &str, cost: Value, blocked: &str) -> Value {
    json!({
        "id": id,
        "label": label,
        "target": "self",
        "cost": cost,
        "targets": [],
        "blocked": blocked,
    })
}

fn cancel_row(pending: Option<&Value>, actor: &str) -> Option<Value> {
    let pending = pending?;
    if pending.get("actor").and_then(Value::as_str) != Some(actor) {
        return None;
    }
    let pause = pending.get("pause")?;
    if pause.get("participant").and_then(Value::as_str) == Some("gm")
        || !truthy(pause.get("automation"))
    {
        return None;
    }
    Some(chip("cancel", "Cancel", json!({}), ""))
}

fn blocked(view: &Value, actor: &str, row: &Value) -> Result<String, String> {
    if let Some(pending) = view.get("pending").filter(|row| row.is_object()) {
        let others = crate::questions::waiting(&pending["pause"], actor, &view["seats"]);
        return Ok(others.unwrap_or_else(|| waiting(pending, actor)));
    }
    let present = view.get("present") == Some(&json!(true));
    let alive = view.get("alive") == Some(&json!(true));
    let kind = view.get("kind").and_then(Value::as_str).unwrap_or("");
    let alive = alive || (view["down"] == true && asks_about_health(view, row));
    if !present || kind != "pc" || !alive || view.get("ended") == Some(&json!(true)) {
        return Ok("Actor unavailable".into());
    }
    if !crate::teams::plays_on(&view["seating"], actor) {
        return Ok(crate::teams::OUT.into());
    }
    let id = text(row.get("id"));
    if let Some(reason) = turn(view).and_then(|now| now.refuses(actor, &id, &view["seats"])) {
        return Ok(reason);
    }
    let target = target_use(view, row);
    if target.another && aimable(view, row, target.audience).is_empty() {
        return Ok("No available target".into());
    }
    if let Some(reason) = unread_reason(view, actor, row) {
        return Ok(reason);
    }
    if let Some(reason) = crate::journeys::offer::reason(view, actor, row) {
        return Ok(reason);
    }
    for need in row["must"].as_array().into_iter().flatten() {
        let label = need["label"].as_str().unwrap_or("");
        if !label.is_empty() && matches!(truth(view, actor, row, &need["when"]), Ok(false)) {
            return Ok(format!("This takes {label}"));
        }
    }
    if let Some(available) = row.get("available").filter(|node| !node.is_null()) {
        match truth(view, actor, row, available) {
            Ok(false) => return Ok("Requirement not met".into()),
            Ok(true) => {}
            Err(_) => return Ok("Check the action bindings in Studio".into()),
        }
    }
    if let Some(reason) = crate::commitments::blocked(&view["sealed"], row, actor) {
        return Ok(reason.into());
    }
    if let Some(reason) = crate::props::blocked(view, &view["physical"], row)
        .or_else(|| crate::sketches::blocked(&view["drawings"], row, actor))
    {
        return Ok(reason);
    }
    if let Some(reason) = crate::table_talk::blocked(&view["observed"], row, actor) {
        return Ok(reason);
    }
    let unfinished = view["unfinished"].as_array().into_iter().flatten();
    if unfinished.into_iter().any(|stuck| *stuck == id) {
        return Ok(crate::whole::NO_WAY.into());
    }
    if nothing_to_pick(view, actor, row) {
        return Ok("You have nothing to choose here".into());
    }
    let number = |node: &Value| eval(view, actor, row, node).ok();
    if let Some(reason) = crate::boards::play::stuck(view, actor, row, &number) {
        return Ok(reason);
    }
    if let Some(reason) = cannot_settle(view, actor, row) {
        return Ok(reason);
    }
    if let Err(reason) = check_path(view, row, &[], &json!({})) {
        if reason.starts_with("Bind the input ")
            || reason.starts_with("a face may hold")
            || reason.starts_with(NO_INCOMING_ATTACK)
            || reason.starts_with("Your dice this round don't cover")
        {
            return Ok(reason);
        }
        return Ok("Check the action bindings in Studio".into());
    }
    let steps = row
        .get("steps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let has_work = steps
        .iter()
        .any(|step| step.get("op").and_then(Value::as_str) != Some("commit"));
    if !has_work
        && cost_of(view, actor, row)?
            .as_object()
            .is_none_or(|map| map.is_empty())
    {
        return Ok("Add a step in Studio".into());
    }
    shortage(view, actor, row)
}

/// Why the first payment of an action cannot be made, before anything else in it
/// could change that. A payment it only makes later is settled when it comes.
fn cannot_settle(view: &Value, actor: &str, row: &Value) -> Option<String> {
    let steps = row["steps"].as_array()?;
    let step = steps.iter().find(|step| step["op"] != "commit")?;
    let named = arr_row(&view["pots"], &step["pot"]);
    let label = named["label"].as_str().or(step["pot"].as_str());
    let label = label.unwrap_or("").to_string();
    let amount = |node: &Value| Ok(i64_of(&eval(view, actor, row, node)?).unwrap_or(0));
    let short = |price: &std::collections::BTreeMap<String, i64>| {
        price.iter().any(|(id, need)| {
            let least = i64_of(&view["resources"][id]["min"]).unwrap_or(0);
            *need > 0 && self::amount(view, id, actor) - need < least
        })
    };
    if step["op"] == "pay" {
        let own = step["ask"].is_null() && step["none"] != "skip" && step["may"] != true;
        // A rule this page cannot read yet is settled when the action runs.
        let closed = |way: &Value| {
            let shut = matches!(truth(view, actor, row, &way["when"]), Ok(false));
            let price = crate::payments::price(&way["costs"], amount);
            (!way["when"].is_null() && shut) || price.is_ok_and(|price| short(&price))
        };
        let ways = step["ways"].as_array()?;
        return (own && ways.iter().all(closed)).then(|| "You cannot pay for this".into());
    }
    if step["op"] != "pot" {
        return None;
    }
    let pot = text(step.get("pot"));
    let held = crate::payments::shares(view["values"].as_object()?, &pot);
    let locked = pot_locked(view, &pot);
    match step["do"].as_str()? {
        "add" | "take_back" | "lock" if locked => Some(format!("{label} is locked")),
        "add" if step["target"].is_null() || step["target"] == "self" => {
            let need = match &step["amount"] {
                Value::Null => 1,
                node => amount(node).ok()?,
            };
            let price = [(text(step.get("resource")), need)].into();
            (need < 1 || short(&price)).then(|| format!("There is not enough to put into {label}"))
        }
        "take_back" if crate::payments::total(&held, None, Some(actor)) == 0 => {
            Some(format!("You have nothing in {label}"))
        }
        "settle" => {
            let price = crate::payments::price(&step["costs"], amount).ok()?;
            let under =
                |(id, need): (&String, &i64)| crate::payments::total(&held, Some(id), None) < *need;
            if held.is_empty() {
                return Some(format!("There is nothing in {label}"));
            }
            (price.iter().any(under)).then(|| format!("There is not enough in {label}"))
        }
        _ => None,
    }
}

fn arr_row<'a>(rows: &'a Value, id: &Value) -> &'a Value {
    let mut rows = rows.as_array().into_iter().flatten();
    rows.find(|row| row["id"] == *id).unwrap_or(&Value::Null)
}

fn pot_locked(view: &Value, pot: &str) -> bool {
    let key = py_key(&crate::payments::lock(pot));
    i64_of(&view["values"][&key]).unwrap_or(0) > 0
}

/// What a rule reads from a pot.
fn of_pot(view: &Value, actor: &str, node: &Value) -> Value {
    let pot = text(node.get("pot"));
    if node["locked"] == true {
        return json!(pot_locked(view, &pot));
    }
    let none = Map::new();
    let held = crate::payments::shares(view["values"].as_object().unwrap_or(&none), &pot);
    let own = (node["of"] == "own").then_some(actor);
    json!(crate::payments::total(
        &held,
        node["resource"].as_str(),
        own
    ))
}

/// The pots that hold something, with who put in what.
fn pot_rows(view: &Value) -> Vec<Value> {
    let (Some(pots), Some(values)) = (view["pots"].as_array(), view["values"].as_object()) else {
        return vec![];
    };
    let told = pots.iter().map(|pot| {
        let id = pot["id"].as_str().unwrap_or("");
        let held = crate::payments::shares(values, id);
        let held = held
            .iter()
            .filter(|row| !for_the_gm(&view["resources"][&row.resource]));
        let rows = held.map(|row| {
            let who = &arr_row(&view["scene_actors"], &json!(row.who))["name"];
            let what = &view["resources"][&row.resource]["label"];
            json!({"who": who.as_str().unwrap_or(&row.who), "amount": row.amount,
                "what": what.as_str().unwrap_or(&row.resource)})
        });
        json!({"id": id, "label": pot["label"].as_str().unwrap_or(id),
            "locked": pot_locked(view, id), "rows": rows.collect::<Vec<_>>()})
    });
    told.filter(|pot| pot["rows"] != json!([])).collect()
}

/// Whether the first thing an action asks is which of the character's own numbers to
/// use, and the character has none of them.
fn nothing_to_pick(view: &Value, actor: &str, row: &Value) -> bool {
    let mut steps = row["steps"].as_array().into_iter().flatten();
    let Some(first) = steps.find(|step| step["op"] != "set") else {
        return false;
    };
    let options = first["options"].as_array().filter(|rows| !rows.is_empty());
    let Some(options) = options.filter(|_| first["op"] == "choice") else {
        return false;
    };
    options.iter().all(|option| {
        let table = option["each"].as_str().unwrap_or("dice");
        let values = view["values"].as_object().into_iter().flatten();
        if let Some(trick) = table.strip_prefix("trick.") {
            return !crate::card_play::may_play(view, trick, actor);
        }
        table != "dice"
            && !table.starts_with("zone.")
            && crate::sheet::own_entries(values, table, option, actor).is_empty()
    })
}

/// An action whose own requirement reads the sheet's hit points decides for itself
/// whether a character with none left may take it, as a death save does.
fn asks_about_health(view: &Value, row: &Value) -> bool {
    fn reads(view: &Value, node: &Value) -> bool {
        let named = node["ref"]
            .as_str()
            .and_then(|name| name.strip_prefix("resource."))
            .is_some_and(|id| crate::sheet::is_health(&view["resources"][id]));
        named
            || match node {
                Value::Array(rows) => rows.iter().any(|row| reads(view, row)),
                Value::Object(map) => map.values().any(|row| reads(view, row)),
                _ => false,
            }
    }
    reads(view, &row["available"])
}

/// A number only the GM sees. Neither its name nor its size is told to a player.
fn for_the_gm(meta: &Value) -> bool {
    meta["visibility"] == "gm"
}

/// Why this seat's sheet gives no number for a resource, when it should.
pub(crate) fn unread<'a>(rows: &'a Value, resource: &str, actor: &str) -> Option<&'a str> {
    rows.get(actor)?.get(resource)?.as_str()
}

/// The first number an action, or a helper it calls, needs from a sheet that lacks it.
fn unread_reason(view: &Value, actor: &str, row: &Value) -> Option<String> {
    let missing = view["unread"].get(actor)?.as_object()?;
    let mut seen = std::collections::BTreeSet::new();
    let mut rows = vec![row.clone()];
    while let Some(row) = rows.pop() {
        // An older book fills an input from the resource that shares its name.
        let named = row["inputs"].as_array().into_iter().flatten();
        let mut read: Vec<String> = named
            .map(|slot| match slot["source"]["ref"].as_str() {
                Some(source) => source.trim_start_matches("resource.").to_string(),
                None => text(slot.get("name")),
            })
            .collect();
        let mut nodes: Vec<&Value> = ["cost", "available", "steps", "calculate", "effects"]
            .iter()
            .map(|part| &row[*part])
            .collect();
        let mut worked = std::collections::BTreeSet::new();
        while let Some(node) = nodes.pop() {
            match node {
                Value::Object(map) if !map.contains_key("lit") => {
                    if let Some(name) = (node["ref"].as_str())
                        .and_then(|name| name.strip_prefix("derived."))
                        .filter(|name| worked.insert(name.to_string()))
                    {
                        nodes.extend(crate::modifiers::rests_on(view, name));
                    }
                    if let Some(name) = node["ref"]
                        .as_str()
                        .and_then(|name| name.strip_prefix("resource."))
                    {
                        read.push(name.into());
                    }
                    if node["target"] != "other" {
                        read.extend(node["resource"].as_str().map(str::to_string));
                        read.extend(node["penalty"].as_str().map(str::to_string));
                    }
                    if node["op"] == "call" {
                        let id = text(node.get("procedure"));
                        if seen.insert(id.clone()) {
                            rows.extend(procedures(view).into_iter().find(|r| r["id"] == id));
                        }
                    }
                    nodes.extend(map.values());
                }
                Value::Array(items) => nodes.extend(items),
                _ => {}
            }
        }
        if let Some(rid) = read.iter().find(|rid| missing.contains_key(*rid)) {
            if for_the_gm(&view["resources"][rid]) {
                return Some("The GM needs to finish your character sheet".into());
            }
            return missing[rid].as_str().map(str::to_string);
        }
    }
    None
}

/// The first balance this seat cannot pay from, or nothing.
fn shortage(view: &Value, actor: &str, row: &Value) -> Result<String, String> {
    for (rid, need) in cost_pairs(view, actor, row)? {
        let meta = &view["resources"][&rid];
        let min = meta.get("min").and_then(i64_of).unwrap_or(0);
        if amount(view, &rid, actor) - need < min {
            if for_the_gm(meta) {
                return Ok("Requirement not met".into());
            }
            return Ok(format!(
                "Insufficient {}",
                meta["label"].as_str().unwrap_or(rid.as_str())
            ));
        }
    }
    Ok(String::new())
}

/// One reaction this seat may play. An optional one it cannot pay for is shown with the reason.
/// A required one stays open, because the table could not go on without an answer.
fn reaction_chip(
    view: &Value,
    actor: &str,
    pause: &Value,
    id: &str,
    label: &str,
) -> Result<Value, String> {
    let name = text(pause.get("procedure"));
    let row = procedures(view)
        .into_iter()
        .find(|row| text(row.get("id")) == name)
        .unwrap_or(Value::Null);
    let blocked = if pause["optional"] == json!(true) {
        shortage(view, actor, &row)?
    } else {
        String::new()
    };
    let label = row["label"]
        .as_str()
        .filter(|text| !text.is_empty() && label.is_empty())
        .unwrap_or(if label.is_empty() { id } else { label });
    let cost = cost_of(view, actor, &row)?;
    Ok(chip(id, label, cost, &blocked))
}

fn seat_waiting(view: &Value) -> String {
    let Some(pending) = view.get("pending").filter(|row| row.is_object()) else {
        return String::new();
    };
    waiting(pending, text(view.get("actor")).as_str())
}

fn pile_doc(view: &Value) -> Value {
    json!({
        "zones": view.get("zone_meta").cloned().unwrap_or_else(|| json!([])),
        "cards": view.get("cards").cloned().unwrap_or_else(|| json!([])),
    })
}

fn pile<'a>(view: &'a Value, zone: &str) -> Option<&'a Value> {
    let zones = view.get("zones")?.as_object()?;
    let actor = text(view.get("actor"));
    let key = crate::piles::stored_key(&pile_doc(view), zones, zone, &actor);
    zones.get(&key).or_else(|| zones.get(zone))
}

fn zone_rows(view: &Value) -> Vec<Value> {
    let actor = text(view.get("actor"));
    let gm = view.get("kind").and_then(Value::as_str) == Some("gm");
    let zones = if view.get("zone_meta").is_some() {
        crate::piles::project_zones(
            &pile_doc(view),
            view.get("zones").unwrap_or(&Value::Null),
            &actor,
            gm,
        )
    } else {
        view.get("zones").cloned().unwrap_or_else(|| json!({}))
    };
    zones
        .as_object()
        .map(|rows| {
            rows.iter()
                .map(|(id, cards)| {
                    let mut pile = json!({
                        "id": id,
                        "count": cards.as_array().map(|cards| cards.len()).unwrap_or(0),
                    });
                    if let Some(name) = view["presents"]["studio_piles"][id].as_str() {
                        pile["label"] = json!(name);
                    }
                    if let Some(shown) = crate::journeys::offer::cards_shown(view, id, cards) {
                        pile["cards"] = shown;
                    }
                    crate::card_play::show(view, &mut pile, cards);
                    pile
                })
                .collect()
        })
        .unwrap_or_default()
}

fn waiting(pending: &Value, actor: &str) -> String {
    // A player is not shown what the GM is asked, only that the GM is.
    let Some(pause) = pending.get("pause").filter(|pause| pause.is_object()) else {
        return "Waiting for the GM".into();
    };
    if pause.get("participant").and_then(Value::as_str) == Some("gm") {
        return "Waiting for the GM".into();
    }
    let voted = pause["answers"]
        .as_object()
        .is_some_and(|rows| rows.contains_key(actor));
    if voted {
        return "Waiting for the other seats".into();
    }
    let mine = pending.get("actor").and_then(Value::as_str) == Some(actor);
    if mine && pause["kind"] == "waiting_roll" {
        return "Waiting for the roll".into();
    }
    if mine {
        return pause
            .get("prompt")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .unwrap_or("Choose how to continue")
            .to_string();
    }
    if pause
        .get("participants")
        .and_then(Value::as_array)
        .is_some_and(|seats| seats.iter().any(|seat| seat.as_str() == Some(actor)))
    {
        return pause
            .get("prompt")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .unwrap_or("Choose at the same time.")
            .to_string();
    }
    "Waiting for the acting player".into()
}

fn react_room(view: &Value, step: &Value) -> Result<(), String> {
    let actor = text(view.get("actor"));
    let owned = |key: &str| view.get(key).and_then(|rows| rows.get(&actor));
    crate::resolution::reaction_width(step, owned("blows"), owned("pool"), owned("dice"))?;
    Ok(())
}

fn check_path(view: &Value, row: &Value, path: &[String], bindings: &Value) -> Result<(), String> {
    let id = text(row.get("id"));
    if path.iter().any(|seen| seen == &id) || path.len() >= 8 {
        return Err("Recursive action".into());
    }
    if row.get("actor").and_then(Value::as_str).unwrap_or("self") != "self"
        || row
            .get("visibility")
            .and_then(Value::as_str)
            .unwrap_or("public")
            != "public"
    {
        return Err("Action needs a different provider".into());
    }
    for slot in row
        .get("inputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let name = text(slot.get("name"));
        if name == "actor" {
            continue;
        }
        if !path.is_empty() && bindings.get(&name).is_some() {
            continue;
        }
        let number = slot.get("type").and_then(Value::as_str) == Some("number");
        let known_resource = view
            .get("resources")
            .and_then(|rows| rows.get(&name))
            .is_some();
        let profile_int = view
            .get("profile")
            .and_then(|profile| profile.get(&name))
            .is_some_and(|value| i64_of(value).is_some() && !value.is_boolean());
        if !path.is_empty() || !number || (!known_resource && !profile_int) {
            return Err(format!("Bind the input {name} in Studio"));
        }
    }
    check_steps(view, row, path, bindings)?;
    Ok(())
}

fn check_steps(view: &Value, row: &Value, path: &[String], bindings: &Value) -> Result<(), String> {
    let steps = row
        .get("steps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for step in &steps {
        let op = step.get("op").and_then(Value::as_str).unwrap_or("");
        if step
            .get("visibility")
            .and_then(Value::as_str)
            .unwrap_or("public")
            != "public"
        {
            return Err("Private action".into());
        }
        if op == "roll" {
            check_roll(view, step)?;
        }
        if op == "branch" {
            check_nested(view, row, path, bindings, step.get("then"))?;
            check_nested(view, row, path, bindings, step.get("else"))?;
        } else if op == "repeat" {
            let max = step.get("max").and_then(i64_of).unwrap_or(1);
            if !(1..=32).contains(&max) {
                return Err("Check the loop limit".into());
            }
            check_nested(view, row, path, bindings, step.get("steps"))?;
        } else if op == "each_answer" {
            check_nested(view, row, path, bindings, step.get("steps"))?;
        } else if op == "call" {
            let inputs = step.get("inputs").cloned().unwrap_or(json!({}));
            let procedure = text(step.get("procedure"));
            let known = procedures(view)
                .iter()
                .any(|item| text(item.get("id")) == procedure);
            if inputs.get("actor").is_some() || !known {
                return Err("Call needs safe input bindings".into());
            }
            let mut next = path.to_vec();
            next.push(text(row.get("id")));
            let called = procedures(view)
                .into_iter()
                .find(|item| text(item.get("id")) == procedure)
                .ok_or_else(|| "Call needs safe input bindings".to_string())?;
            check_path(view, &called, &next, &inputs)?;
        } else if op == "adjust" || op == "advance" {
            match step.get("target") {
                None | Some(Value::Null) => {}
                Some(target) if target == "self" || target == "party" => {}
                Some(target) if target == "other" || crate::selection::finds_seats(target) => {
                    let (field, section) = if op == "advance" {
                        ("track", "tracks")
                    } else if step.get("track").is_none() {
                        ("resource", "resources")
                    } else {
                        return Err("Choose a self action".into());
                    };
                    let balance = step[field]
                        .as_str()
                        .and_then(|id| view.get(section)?.get(id));
                    if !balance.is_some_and(permits_other_write) {
                        return Err("This balance cannot be changed by another seat".into());
                    }
                }
                _ => return Err("Choose a self action".into()),
            }
            if let Some(track) = step
                .get("track")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                let known = match view.get("tracks") {
                    Some(Value::Object(map)) => map.contains_key(track),
                    Some(Value::Array(rows)) => {
                        rows.iter().any(|item| item.as_str() == Some(track))
                    }
                    _ => false,
                };
                if !known {
                    return Err("Missing track".into());
                }
            } else if view
                .get("resources")
                .and_then(|rows| rows.get(text(step.get("resource")).as_str()))
                .is_none()
            {
                return Err("Missing resource".into());
            }
        } else if op == "choice" {
            let external = step.get("external").cloned().unwrap_or(json!({}));
            let options = step.get("options").and_then(Value::as_array);
            let local = !truthy(step.get("external"))
                && step
                    .get("participant")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .is_empty()
                && (step["write"].is_i64()
                    || step["sealed"]["amount"].is_object()
                    || options.is_some_and(|rows| {
                        !rows.is_empty()
                            && rows.iter().all(|option| {
                                option
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .is_some_and(|id| !id.is_empty())
                            })
                    }));
            if local {
                continue;
            }
            let hold = step.get("participant").and_then(Value::as_str) == Some("gm")
                && step.get("type").and_then(Value::as_str) == Some("number")
                && external.get("timeout").and_then(Value::as_str) == Some("hold")
                && external.get("continuation").and_then(Value::as_str) == Some("resume");
            if !hold {
                return Err("Missing decision provider".into());
            }
        } else if op == "place" || op == "amend" {
            let zone = text(step.get("zone"));
            if op == "place" && pile(view, &zone).is_none() {
                return Err("Missing card zone".into());
            }
            let named = picked(&step["card"]) || !text(step.get("card")).is_empty();
            if !named && step["new"] != true {
                return Err("Unavailable card".into());
            }
        } else if op == "shuffle" {
            for key in ["zone", "into"] {
                let zone = step[key].as_str();
                if zone.is_some_and(|zone| pile(view, zone).is_none()) {
                    return Err("Missing card zone".into());
                }
            }
        } else if op == "draw" || op == "move" {
            // A picked card can be taken from wherever it lies.
            let anywhere = op == "move" && picked(&step["card"]) && step["from"].is_null();
            for key in ["from", "to"] {
                let zone = text(step.get(key));
                if key == "from" && anywhere {
                    continue;
                }
                if pile(view, &zone).is_none() {
                    return Err("Missing card zone".into());
                }
            }
            if op == "move" && !picked(&step["card"]) {
                let zone = text(step.get("from"));
                // Accept the same static card identifier as op_move. Dynamic
                // expressions need a resolved projection before they can be offered.
                let card = match &step["card"] {
                    Value::String(id) => Some(id.as_str()),
                    Value::Object(obj)
                        if obj.keys().all(|k| matches!(k.as_str(), "lit" | "type"))
                            && obj.get("type").is_none_or(|v| v == "card") =>
                    {
                        obj.get("lit").and_then(Value::as_str)
                    }
                    _ => None,
                }
                .filter(|id| !id.is_empty())
                .ok_or("Unavailable card")?;
                let present = pile(view, &zone)
                    .and_then(Value::as_array)
                    .is_some_and(|cards| {
                        cards.iter().any(|item| crate::piles::card_id(item) == card)
                    });
                if !present {
                    return Err("Unavailable card".into());
                }
            }
        } else if op == "face" && (step["new"] == true || !step["picked"].is_null()) {
            // The question before this offers only faces that are there.
        } else if op == "face" {
            let resource = step
                .get("resource")
                .and_then(Value::as_str)
                .and_then(|key| view.get("resources")?.get(key));
            if resource
                .is_none_or(|row| row.get("owner").and_then(Value::as_str) != Some("personal"))
            {
                return Err("Bind a personal resource in Studio".into());
            }
            let actor = text(view.get("actor"));
            let id = text(step.get("die"));
            let index = step
                .get("index")
                .and_then(i64_of)
                .and_then(|n| usize::try_from(n).ok());
            crate::symbol_dice::saved_raise(
                view.get("dice").and_then(|dice| dice.get(&actor)),
                &id,
                index,
                &text(step.get("attribute")),
            )?;
        } else if op == "pool" {
            let actor = text(view.get("actor"));
            let dice = view
                .get("dice")
                .and_then(|dice| dice.get(&actor))
                .and_then(Value::as_array)
                .ok_or_else(|| "no such die".to_string())?;
            crate::symbol_dice::pool_draw(dice.iter().map(crate::symbol_dice::saved_die_width))?;
        } else if op == "react" {
            react_room(view, step)?;
        } else if op == "strike" {
            let (attribute, rule, _, _) = crate::resolution::strike_terms(step)?;
            let actor = text(view.get("actor"));
            let have = view
                .get("pool")
                .and_then(|pool| pool.get(&actor))
                .and_then(|pool| pool.get(attribute))
                .and_then(i64_of)
                .unwrap_or(0);
            rule.balance_after(attribute, have)?;
        } else if op == "wait" {
            if !matches!(
                step.get("kind").and_then(Value::as_str),
                Some("reaction" | "before" | "after")
            ) {
                return Err("This step needs another table adapter".into());
            }
            let procedure = text(step.get("procedure"));
            let mut next = path.to_vec();
            next.push(text(row.get("id")));
            let called = procedures(view)
                .into_iter()
                .find(|item| text(item.get("id")) == procedure)
                .ok_or_else(|| "Call needs safe input bindings".to_string())?;
            check_path(view, &called, &next, &json!({}))?;
        } else if op == "condition" {
            match step.get("target") {
                None | Some(Value::Null) => {}
                Some(target) if target == "self" => {}
                Some(target) if target == "other" || crate::selection::finds_seats(target) => {
                    let id = text(step.get("id").or_else(|| step.get("as")));
                    if !permits_other_condition(&view["condition_meta"], &id) {
                        return Err("This condition cannot be changed by another seat".into());
                    }
                }
                _ => return Err("Choose a self action".into()),
            }
        } else if op == "emit" {
            let fact = step
                .get("payload")
                .and_then(|payload| payload.get("fact"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if step.get("for").and_then(Value::as_str) != Some("scenario")
                || step.get("event").and_then(Value::as_str) != Some("learn")
                || fact.trim().is_empty()
            {
                return Err("Missing event consumer".into());
            }
            let known = view
                .get("scenario_facts")
                .and_then(Value::as_array)
                .is_some_and(|rows| rows.iter().any(|item| item.as_str() == Some(fact)));
            if !known {
                return Err("Missing scenario fact".into());
            }
        } else if op == "end" && view["ends"] == true {
            // This table closes the game when an action says it is over.
        } else if op == "reroll" {
            check_reroll(&steps, step)?;
        } else if op == "effect" {
            check_effect(view, step)?;
        } else if matches!(
            op,
            "token_draw" | "token_face" | "token_return" | "token_transfer"
        ) {
            // Tokens are in the book's own piles, which every table holds.
        } else if !matches!(
            op,
            "roll"
                | "read"
                | "compare"
                | "set"
                | "commit"
                | "cancel"
                | "journey"
                | "turn"
                | "board"
                | "seat"
                | "unseal"
                | "observe"
                | "launch"
                | "physical"
                | "sketch"
                | "trick"
                | "send"
                | "climb"
                | "lay"
                | "gather"
                | "select"
                | "recheck"
                | "contest"
                | "grade"
                | "spin"
                | "pay"
                | "pot"
                | "respond"
                | "affect"
        ) {
            return Err("This step needs another table adapter".into());
        }
    }
    Ok(())
}

/// A reroll draws plain dice, so it names their size and leaves named dice alone.
pub(crate) fn check_reroll(steps: &[Value], step: &Value) -> Result<(), String> {
    if step.get("sides").and_then(i64_of).is_none_or(|n| n < 2) {
        return Err("Name the die to roll again".into());
    }
    if steps.iter().any(|row| {
        row["op"] == "roll" && row["as"] == step["roll"] && truthy(row.get("instrument"))
    }) {
        return Err("A named die cannot be rolled again".into());
    }
    Ok(())
}

/// A lasting effect belongs to the acting seat and watches a balance this table holds.
fn check_effect(view: &Value, step: &Value) -> Result<(), String> {
    if step.get("owner").is_some_and(|owner| !owner.is_null()) {
        return Err("Choose a self action".into());
    }
    if !matches!(
        step.get("listen").and_then(Value::as_str),
        Some("adjust" | "gain" | "draw")
    ) {
        return Err("Missing event consumer".into());
    }
    match step.get("resource").filter(|id| !id.is_null()) {
        Some(id) if view["resources"].get(text(Some(id)).as_str()).is_none() => {
            Err("Missing resource".into())
        }
        _ => Ok(()),
    }
}

pub(crate) fn check_roll(view: &Value, step: &Value) -> Result<(), String> {
    match step.get("instrument") {
        Some(Value::String(name)) if name == "family" => check_family_roll(step),
        Some(Value::String(name)) if name == "storyteller" => check_storyteller_roll(step),
        Some(value) => crate::executor::live_instrument(
            view,
            value.as_str().ok_or("Invalid roll instrument")?,
            step,
        )
        .map(|_| ()),
        None if truthy(step.get("again")) || truthy(step.get("explode")) => {
            let sides = step.get("sides").and_then(Value::as_i64).unwrap_or(10);
            let threshold = if truthy(step.get("again")) {
                step.get("again").and_then(Value::as_i64).unwrap_or(0)
            } else {
                sides
            };
            if !(2..=sides).contains(&threshold) {
                return Err("Check the explosion threshold".into());
            }
            Ok(())
        }
        None => Ok(()),
    }
}

fn check_family_roll(step: &Value) -> Result<(), String> {
    let family = step
        .get("family")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or("Unsupported roll instrument")?;
    let call = step
        .get("call")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or("Unsupported roll instrument")?;
    if !crate::catalogues::known(family, call) {
        return Err(format!("missing reference {family}.{call}"));
    }
    if step.get("with").is_some_and(|value| !value.is_object()) {
        return Err("Unsupported roll instrument".into());
    }
    // Family calls ignore these keys. Offering them would draw and then grade
    // a different rule from the one the author wrote.
    const IGNORED: &[&str] = &[
        "difficulty",
        "again",
        "cancel_ones",
        "botch",
        "marginal_at",
        "complete_at",
        "exceptional_at",
        "success_at",
        "modifiers",
        "extra",
        "keep",
        "keep_n",
        "explode",
    ];
    if IGNORED.iter().any(|key| step.get(*key).is_some()) {
        return Err("Unsupported roll instrument".into());
    }
    if step.get("against").is_some() {
        let named = step.get("with").and_then(Value::as_object);
        let bound = named.is_some_and(|params| {
            ["dc", "difficulty", "ac", "target"]
                .iter()
                .any(|key| params.contains_key(*key))
        });
        if !bound {
            return Err("ignored argument against".into());
        }
    }
    Ok(())
}

fn check_storyteller_roll(step: &Value) -> Result<(), String> {
    if truthy(step.get("explode")) {
        return Err("Unsupported roll instrument".into());
    }
    if let Some(again) = step.get("again") {
        if !matches!(again, Value::Null | Value::Bool(false)) && again != &json!(0) {
            let threshold = again.as_i64().ok_or("Check the explosion threshold")?;
            if !(2..=10).contains(&threshold) {
                return Err("Check the explosion threshold".into());
            }
        }
    }
    Ok(())
}

fn check_nested(
    view: &Value,
    row: &Value,
    path: &[String],
    bindings: &Value,
    steps: Option<&Value>,
) -> Result<(), String> {
    let mut nested = row.clone();
    nested["steps"] = steps.cloned().unwrap_or(json!([]));
    check_steps(view, &nested, path, bindings)
}

fn truth(view: &Value, actor: &str, row: &Value, node: &Value) -> Result<bool, String> {
    if let Some(map) = node.as_object() {
        if let Some(guard) = map.get("journey") {
            return Ok(crate::journeys::offer::refusal(view, actor, guard)?.is_none());
        }
        if let Some(below) = map.get("below") {
            let track = text(below.get("track"));
            let than = eval(
                view,
                actor,
                row,
                below.get("than").unwrap_or(&json!({"lit": 0})),
            )?;
            return Ok(track_value(view, &track) < i64_of(&than).unwrap_or(0));
        }
        if map.contains_key("fact") && !map.contains_key("lit") && !map.contains_key("ref") {
            return Ok(known_fact(view, text(map.get("fact")).as_str()));
        }
        if map.contains_key("not") && !map.contains_key("lit") {
            return Ok(!truth(view, actor, row, &map["not"])?);
        }
        if let Some(rows) = map.get("all").and_then(Value::as_array) {
            for part in rows {
                if !truth(view, actor, row, part)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        if let Some(rows) = map.get("any").and_then(Value::as_array) {
            for part in rows {
                if truth(view, actor, row, part)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if let Some(after) = map.get("after").and_then(Value::as_str) {
            return Ok(view
                .get("done_procs")
                .and_then(Value::as_array)
                .is_some_and(|rows| rows.iter().any(|item| item.as_str() == Some(after))));
        }
    }
    let value = eval(view, actor, row, node)?;
    Ok(match value {
        Value::Bool(flag) => flag,
        Value::Number(number) => {
            number.as_i64().unwrap_or(0) != 0 || number.as_f64().unwrap_or(0.0) != 0.0
        }
        Value::String(text) => !text.is_empty(),
        Value::Null => false,
        Value::Array(rows) => !rows.is_empty(),
        Value::Object(map) => !map.is_empty(),
    })
}

fn eval(view: &Value, actor: &str, row: &Value, node: &Value) -> Result<Value, String> {
    let Some(map) = node.as_object() else {
        return Ok(node.clone());
    };
    if map.contains_key("lit")
        && !map.contains_key("calc")
        && !map.contains_key("ref")
        && !map.contains_key("read")
    {
        return Ok(map["lit"].clone());
    }
    if let (Some(reference), Some(by)) = (map.get("ref").and_then(Value::as_str), map.get("by")) {
        let named = crate::sheet::entry_id(reference, &text(Some(&eval(view, actor, row, by)?)));
        return resolve(view, actor, row, &named);
    }
    if let Some(reference) = map.get("ref").and_then(Value::as_str) {
        if let Some(reading) = map.get("reading").and_then(Value::as_str) {
            let at = match map.get("at") {
                Some(node) if node.is_object() => Some(eval(view, actor, row, node)?),
                Some(node) => Some(node.clone()),
                None => None,
            };
            if reading == "matching" {
                let resource = reference
                    .strip_prefix("resource.")
                    .ok_or_else(|| "a matching reading needs a resource".to_string())?;
                let want = at.as_ref().and_then(|value| value.as_i64()).unwrap_or(0);
                return Ok(json!(matching_count(view, resource, want)));
            }
            if reference.starts_with("aim.zone.") {
                return Err("an opposed pile is read when the action resolves".into());
            }
            let doc = json!({
                "zones": view.get("zone_meta").cloned().unwrap_or_else(|| json!([])),
                "cards": view.get("cards").cloned().unwrap_or_else(|| json!([])),
            });
            return crate::piles::read_ref(
                &doc,
                view.get("zones").unwrap_or(&Value::Null),
                actor,
                reference,
                reading,
                at.as_ref(),
            );
        }
        return resolve(view, actor, row, reference);
    }
    if map.contains_key("calc") {
        let mut args = Vec::new();
        for arg in map
            .get("of")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            args.push(eval(view, actor, row, arg)?);
        }
        let rounding = map.get("round").and_then(Value::as_str).unwrap_or("floor");
        return calc(text(map.get("calc")).as_str(), &args, rounding);
    }
    if map.contains_key("done") {
        let seats = view["seats"].as_array().into_iter().flatten();
        let seats: Vec<String> = seats.map(|row| text(row.get("id"))).collect();
        let seats = crate::history::whose(node, actor, &seats);
        let kept = &view["values"][crate::history::key()];
        return Ok(crate::history::read(
            kept,
            node,
            seats.as_deref(),
            view,
            &view["seating"],
        ));
    }
    if map.contains_key("pot") {
        return Ok(of_pot(view, actor, node));
    }
    if map.contains_key("fact") {
        return Ok(json!(known_fact(view, text(map.get("fact")).as_str())));
    }
    if let Some(what) = map.get("pieces") {
        let mut eval = |node: &Value| eval(view, actor, row, node);
        let boards = &view["on_boards"];
        let count = crate::boards::pick::count(view, boards, what, actor, None, None, &mut eval)?;
        return Ok(json!(count));
    }
    Err("unsupported offer expression".into())
}

fn resolve(view: &Value, actor: &str, row: &Value, reference: &str) -> Result<Value, String> {
    if let Some(name) = reference.strip_prefix("input.") {
        return Ok(inputs(view, actor, row)
            .get(name)
            .cloned()
            .unwrap_or(Value::Null));
    }
    if let Some(name) = reference.strip_prefix("resource.") {
        return Ok(json!(amount(view, name, actor)));
    }
    if let Some(name) = reference.strip_prefix("derived.") {
        return Ok(derived(view, actor, name)?.value);
    }
    if let Some(name) = reference.strip_prefix("condition.") {
        let mut held = view["conditions"].as_array().into_iter().flatten();
        let has = held.any(|row| row["id"] == name && row["owner"] == actor);
        return Ok(json!(has));
    }
    if let Some(name) = reference.strip_prefix("value.") {
        return view
            .get("profile")
            .and_then(|profile| profile.get(name))
            .cloned()
            .ok_or_else(|| format!("missing reference {reference}"));
    }
    if reference == crate::journeys::FOES_NEAR {
        let book = crate::journeys::Journeys::shared(view)?;
        let near = (book.as_ref().zip(view["journey"].as_object()))
            .map(|(book, state)| crate::journeys::state::foes_near(book, state, actor));
        return Ok(json!(near.unwrap_or(0)));
    }
    if let Some(name) = reference.strip_prefix("track.") {
        return Ok(json!(track_value(view, name)));
    }
    crate::teams::read(&view["seating"], reference, actor, "")
        .or_else(|| turn(view)?.read(reference, actor))
        .map(|number| json!(number))
        .ok_or_else(|| format!("missing reference {reference}"))
}

fn calc(op: &str, args: &[Value], rounding: &str) -> Result<Value, String> {
    let left = args.first().cloned().unwrap_or(Value::Null);
    let right = args.get(1).cloned().unwrap_or(Value::Null);
    let compared = match op {
        "eq" => Some(left == right),
        "gt" => cmp(&left, &right).map(|order| order.is_gt()),
        "lt" => cmp(&left, &right).map(|order| order.is_lt()),
        "gte" => cmp(&left, &right).map(|order| order.is_ge()),
        "lte" => cmp(&left, &right).map(|order| order.is_le()),
        _ => None,
    };
    if let Some(flag) = compared {
        return Ok(json!(flag));
    }
    let numbers: Result<Vec<i64>, String> = args.iter().map(number_arg).collect();
    let numbers = numbers?;
    let value = match op {
        "add" => numbers.iter().sum(),
        "sub" => numbers.first().copied().unwrap_or(0) - numbers.iter().skip(1).sum::<i64>(),
        _ => return crate::executor::calc(op, args, rounding),
    };
    Ok(json!(value))
}

fn cmp(left: &Value, right: &Value) -> Option<std::cmp::Ordering> {
    Some(i64_of(left)?.cmp(&i64_of(right)?))
}

fn number_arg(value: &Value) -> Result<i64, String> {
    if value.is_boolean() {
        return Err("a boolean is not a number".into());
    }
    i64_of(value).ok_or_else(|| "a boolean is not a number".into())
}

fn inputs(view: &Value, actor: &str, row: &Value) -> serde_json::Map<String, Value> {
    let mut values = serde_json::Map::new();
    values.insert("actor".into(), json!(actor));
    for slot in row
        .get("inputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let name = text(slot.get("name"));
        if name == "actor" {
            continue;
        }
        if let Some(source) = slot["source"]["ref"].as_str() {
            if let Ok(value) = resolve(view, actor, row, source) {
                values.insert(name, value);
            }
        } else if view
            .get("resources")
            .and_then(|rows| rows.get(&name))
            .is_some()
        {
            values.insert(name.clone(), json!(amount(view, &name, actor)));
        } else if let Some(value) = view.get("profile").and_then(|profile| profile.get(&name)) {
            values.insert(name, value.clone());
        }
    }
    values
}

fn matching_count(view: &Value, resource: &str, want: i64) -> i64 {
    let mut actors = std::collections::BTreeSet::new();
    if let Some(actor) = view.get("actor").and_then(Value::as_str) {
        if !actor.is_empty() {
            actors.insert(actor.to_string());
        }
    }
    if let Some(seats) = view.get("seats").and_then(Value::as_array) {
        for seat in seats {
            if let Some(id) = seat.get("id").and_then(Value::as_str) {
                if !id.is_empty() {
                    actors.insert(id.to_string());
                }
            }
        }
    }
    actors
        .into_iter()
        .filter(|actor| {
            unread(&view["unread"], resource, actor).is_none()
                && amount(view, resource, actor) == want
        })
        .count() as i64
}

pub(crate) fn amount(view: &Value, resource: &str, actor: &str) -> i64 {
    let owner = view
        .get("resources")
        .and_then(|rows| crate::sheet::balance_of(|id| rows.get(id), resource))
        .and_then(|meta| meta.get("owner"))
        .and_then(Value::as_str)
        .unwrap_or("personal");
    let book = (owner == "location")
        .then(|| crate::journeys::Journeys::shared(view).ok().flatten())
        .flatten();
    let state = view.get("journey").and_then(Value::as_object);
    let keeper = crate::journeys::state::keeper(book.as_deref(), state, owner, actor);
    let key = py_key(&[json!(keeper), json!(resource)]);
    if let Some(value) = view
        .get("values")
        .and_then(|values| values.get(&key))
        .and_then(i64_of)
    {
        return value;
    }
    view.get("resources")
        .and_then(|rows| rows.get(resource))
        .and_then(|meta| meta.get("initial"))
        .and_then(i64_of)
        .unwrap_or(0)
}

fn track_value(view: &Value, track: &str) -> i64 {
    track_of(view, track, &text(view.get("actor")))
}

pub(crate) fn track_of(view: &Value, track: &str, actor: &str) -> i64 {
    let meta = &view["tracks"][track];
    let key = py_key(&track_slot(meta, track, actor));
    view.get("values")
        .and_then(|values| values.get(&key))
        .and_then(i64_of)
        .or_else(|| meta.get("initial").and_then(i64_of))
        .unwrap_or(0)
}

pub(crate) fn track_slot(meta: &Value, track: &str, actor: &str) -> Vec<Value> {
    if meta["owner"] == "personal" {
        vec![json!("track"), json!(actor), json!(track)]
    } else {
        vec![json!("track"), json!(track)]
    }
}

pub(crate) fn known_fact(view: &Value, fact: &str) -> bool {
    view.get("known_facts")
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.iter().any(|item| item.as_str() == Some(fact)))
}

fn procedures(view: &Value) -> Vec<Value> {
    view.get("procedures")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn cost_of(view: &Value, actor: &str, row: &Value) -> Result<Value, String> {
    let mut cost = serde_json::Map::new();
    for (rid, need) in cost_pairs(view, actor, row)? {
        if !for_the_gm(&view["resources"][&rid]) {
            cost.insert(rid, json!(need));
        }
    }
    Ok(Value::Object(cost))
}

fn cost_pairs(view: &Value, actor: &str, row: &Value) -> Result<Vec<(String, i64)>, String> {
    let mut totals: Vec<(String, i64)> = Vec::new();
    for entry in row
        .get("cost")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(when) = entry.get("when") {
            if !truth(view, actor, row, when)? {
                continue;
            }
        }
        let rid = text(entry.get("resource"));
        let amount = entry.get("amount").and_then(i64_of).unwrap_or(1);
        if let Some(found) = totals.iter_mut().find(|(id, _)| id == &rid) {
            found.1 += amount;
        } else {
            totals.push((rid, amount));
        }
    }
    Ok(totals)
}

pub(crate) fn py_key(parts: &[Value]) -> String {
    let mut out = String::from("[");
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        if let Some(text) = part.as_str() {
            out.push_str(&serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into()));
        }
    }
    out.push(']');
    out
}

fn text(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or("").to_string()
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0) != 0,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(rows)) => !rows.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

fn i64_of(value: &Value) -> Option<i64> {
    if value.is_boolean() {
        return None;
    }
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|number| number as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(layout: Option<Value>, pending: Option<Value>) -> Value {
        let mut body = json!({
            "actor": "pc",
            "kind": "pc",
            "present": true,
            "alive": true,
            "ended": false,
            "procedures": [
                {
                    "id": "mark",
                    "label": "Mark",
                    "player_action": true,
                    "steps": [{"op": "set", "name": "note"}]
                },
                {
                    "id": "helper",
                    "label": "Helper",
                    "player_action": false,
                    "steps": [{"op": "set", "name": "note"}]
                }
            ]
        });
        if let Some(layout) = layout {
            body["layout"] = layout;
        }
        if let Some(pending) = pending {
            body["pending"] = pending;
        }
        body
    }

    fn ids(view: &Value) -> Vec<String> {
        let parsed: Value = serde_json::from_str(&offers(&view.to_string()).unwrap()).unwrap();
        parsed["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn a_must_that_the_seat_is_not_shown_does_not_hold_its_turn() {
        let owes = |change: &dyn Fn(&mut Value)| {
            let mut view = seat(None, None);
            view["seats"] = json!([{"id": "pc", "kind": "pc", "name": "Ada"}]);
            view["seating"] = json!({"order": ["pc"]});
            view["turns"] = json!({
                "phases": [{"id": "go", "label": "Go", "who": "each"}],
                "kinds": [{"id": "main", "label": "Main", "actions": ["mark"],
                    "limit": 1, "must": true}],
            });
            change(&mut view);
            let now = turn(&view).unwrap();
            owed(&view, "pc", &now, false)
        };
        assert_eq!(owes(&|_| {}).as_deref(), Some("Take a Main first"));
        assert_eq!(
            owes(&|view| view["layout"] = json!({"off": ["actions"]})),
            None
        );
        let helper = |view: &mut Value| view["procedures"][0]["player_action"] = json!(false);
        assert_eq!(owes(&helper), None);
    }

    #[test]
    fn a_layout_without_actions_hides_the_procedure_and_keeps_the_answer() {
        let open = seat(None, None);
        let open_ids = ids(&open);
        assert!(open_ids.contains(&"mark".to_string()));
        assert!(!open_ids.contains(&"helper".to_string()));
        assert!(open_ids.contains(&"end-turn".to_string()));
        assert_ne!(action_blocked(&open, "mark").unwrap(), SHELVED_ACTIONS);

        let shown = seat(Some(json!({"play": ["actions"], "off": []})), None);
        assert!(ids(&shown).contains(&"mark".to_string()));

        let shelved = seat(
            Some(json!({"play": ["scene"], "off": ["actions", "authored_actions"]})),
            None,
        );
        let shelved_ids = ids(&shelved);
        assert!(
            shelved["procedures"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "mark"),
            "the authored procedure stays on the seat snapshot"
        );
        assert!(!shelved_ids.contains(&"mark".to_string()));
        assert!(shelved_ids.contains(&"end-turn".to_string()));
        assert_eq!(action_blocked(&shelved, "mark").unwrap(), SHELVED_ACTIONS);

        let waiting = seat(
            Some(json!({"off": ["actions", "authored_actions"]})),
            Some(json!({
                "decision": "kept",
                "actor": "pc",
                "pause": {"options": [{"id": "yes", "label": "Yes"}]}
            })),
        );
        let waiting_ids = ids(&waiting);
        assert!(waiting_ids.contains(&"answer-kept-0".to_string()));
        assert!(!waiting_ids.contains(&"mark".to_string()));
        assert!(waiting_ids.contains(&"end-turn".to_string()));

        let reaction = seat(
            Some(json!({"off": ["actions", "authored_actions"]})),
            Some(json!({
                "actor": "pc",
                "pause": {
                    "kind": "waiting_reaction",
                    "procedure": "riposte",
                    "optional": true
                }
            })),
        );
        let reaction_ids = ids(&reaction);
        assert!(reaction_ids.contains(&"riposte".to_string()));
        assert!(reaction_ids.contains(&"pass".to_string()));
        assert!(!reaction_ids.contains(&"mark".to_string()));

        let timing = seat(
            Some(json!({"off": ["actions", "authored_actions"]})),
            Some(json!({
                "actor": "pc",
                "pause": {
                    "kind": "waiting_reaction",
                    "window": "before",
                    "procedure": "brace",
                    "optional": true
                }
            })),
        );
        let timing_ids = ids(&timing);
        assert!(timing_ids.contains(&"play".to_string()));
        assert!(timing_ids.contains(&"pass".to_string()));
        assert!(!timing_ids.contains(&"brace".to_string()));
        assert!(!timing_ids.contains(&"mark".to_string()));

        let mut other = timing.clone();
        other["actor"] = json!("bo");
        let other_ids = ids(&other);
        assert!(!other_ids.contains(&"play".to_string()));
        assert!(!other_ids.contains(&"pass".to_string()));
    }

    #[test]
    fn a_before_or_after_window_does_not_block_the_parent_action() {
        for window in ["before", "after"] {
            let view = json!({
                "actor": "ada",
                "kind": "pc",
                "present": true,
                "alive": true,
                "ended": false,
                "procedures": [
                    {
                        "id": "search",
                        "player_action": true,
                        "steps": [{
                            "op": "wait",
                            "kind": window,
                            "procedure": "brace",
                            "optional": true
                        }]
                    },
                    {
                        "id": "brace",
                        "player_action": false,
                        "steps": [{"op": "set", "name": "note"}]
                    }
                ]
            });
            assert_eq!(action_blocked(&view, "search").unwrap(), "");
        }
    }

    fn roll_seat(step: Value) -> Value {
        json!({
            "actor": "ada",
            "kind": "pc",
            "present": true,
            "alive": true,
            "ended": false,
            "procedures": [{
                "id": "cast",
                "label": "Cast",
                "player_action": true,
                "steps": [step]
            }]
        })
    }

    #[test]
    fn a_known_family_or_storyteller_roll_is_offered() {
        let family = roll_seat(json!({
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20,
            "instrument": "family", "family": "ember", "call": "check",
            "with": {"modifier": {"lit": 1}, "dc": {"lit": 12}}
        }));
        assert_eq!(action_blocked(&family, "cast").unwrap(), "");

        let story = roll_seat(json!({
            "op": "roll", "as": "check", "count": {"lit": 3}, "sides": 10,
            "instrument": "storyteller", "difficulty": {"lit": 6}, "again": 10
        }));
        assert_eq!(action_blocked(&story, "cast").unwrap(), "");
    }

    #[test]
    fn a_repeat_or_exploding_numeric_roll_is_still_offered() {
        let again = roll_seat(json!({
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "again": 5
        }));
        assert_eq!(action_blocked(&again, "cast").unwrap(), "");

        let explode = roll_seat(json!({
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "explode": true
        }));
        assert_eq!(action_blocked(&explode, "cast").unwrap(), "");
    }

    #[test]
    fn an_unknown_family_call_or_a_private_family_roll_stays_blocked() {
        let unknown = roll_seat(json!({
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6,
            "instrument": "family", "family": "ember", "call": "not-a-call"
        }));
        assert_ne!(action_blocked(&unknown, "cast").unwrap(), "");

        let ignored = roll_seat(json!({
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20,
            "instrument": "family", "family": "ember", "call": "check",
            "explode": true,
            "with": {"modifier": {"lit": 0}, "dc": {"lit": 10}}
        }));
        assert_ne!(action_blocked(&ignored, "cast").unwrap(), "");

        let secret = roll_seat(json!({
            "op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20,
            "instrument": "family", "family": "ember", "call": "check",
            "visibility": "gm",
            "with": {"modifier": {"lit": 0}, "dc": {"lit": 10}}
        }));
        assert_ne!(action_blocked(&secret, "cast").unwrap(), "");
    }

    #[test]
    fn a_condition_aimed_at_another_seat_is_not_offered() {
        let view = json!({
            "actor": "ada",
            "kind": "pc",
            "present": true,
            "alive": true,
            "ended": false,
            "location": "hall",
            "seats": [
                {"id": "ada", "name": "Ada", "kind": "pc", "location": "hall", "alive": true, "hidden": false},
                {"id": "bo", "name": "Bo", "kind": "pc", "location": "hall", "alive": true, "hidden": false}
            ],
            "procedures": [{
                "id": "hex",
                "label": "Hex",
                "player_action": true,
                "steps": [{"op": "condition", "id": "sprain", "target": "bo"}]
            }]
        });
        assert_ne!(action_blocked(&view, "hex").unwrap(), "");
        let offered: Value = serde_json::from_str(&offers(&view.to_string()).unwrap()).unwrap();
        let hex = offered["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "hex")
            .unwrap();
        assert_eq!(hex["target"], "self");
        assert!(hex["targets"].as_array().unwrap().is_empty());
    }
}
