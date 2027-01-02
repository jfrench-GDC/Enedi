//! Places, climates, items and foes keep one home each: the World page and the
//! Kit. This copies what play needs from there into the journeys section.
use super::{Climate, Deed, Journeys, Place, Way};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn text(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn way(from: &str, edge: &Value, to: &str, name: &str) -> Result<Way, String> {
    let mut deed: Deed = match edge {
        Value::Object(map) => {
            let mut own = map.clone();
            own.remove("to");
            own.remove("directed");
            serde_json::from_value(Value::Object(own))
                .map_err(|err| format!("the way from {from} to {to}: {err}"))?
        }
        _ => Deed::default(),
    };
    deed.id = format!("{from}-{to}");
    if deed.label.trim().is_empty() {
        deed.label = format!("Go to {name}");
    }
    Ok(Way {
        deed,
        to: to.into(),
    })
}

/// Two ways between the same places are two choices. The first keeps the plain id
/// and every further one is numbered.
fn tell_apart(places: &mut [Place]) {
    let ids = places.iter().flat_map(|place| &place.ways);
    let mut taken: BTreeSet<String> = ids.map(|way| way.deed.id.clone()).collect();
    for place in places {
        let mut met = BTreeSet::new();
        for way in &mut place.ways {
            if met.insert(way.to.clone()) {
                continue;
            }
            let plain = way.deed.id.clone();
            let free = (2..).map(|nth| format!("{plain}-{nth}"));
            let mut free = free.skip_while(|id| taken.contains(id));
            way.deed.id = free.next().unwrap_or(plain);
            taken.insert(way.deed.id.clone());
        }
    }
}

fn places(world: &Value) -> Result<Vec<Place>, String> {
    let Some(rows) = world.get("places").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let mut ids: Vec<&String> = rows.keys().collect();
    ids.sort();
    let name = |id: &str| {
        let given = text(rows.get(id).and_then(|row| row.get("name")));
        if given.is_empty() {
            id.to_string()
        } else {
            given
        }
    };
    let mut out: Vec<Place> = Vec::new();
    for id in &ids {
        let row = &rows[*id];
        let enter = match row.get("enter") {
            Some(list) => serde_json::from_value(list.clone())
                .map_err(|err| format!("arriving in {id}: {err}"))?,
            None => Vec::new(),
        };
        let holds = match row.get("holds") {
            Some(map) => serde_json::from_value(map.clone())
                .map_err(|err| format!("what {id} holds: {err}"))?,
            None => BTreeMap::new(),
        };
        out.push(Place {
            id: (*id).clone(),
            name: name(id),
            climate: text(row.get("climate")),
            ways: Vec::new(),
            enter,
            holds,
        });
    }
    let mut back: Vec<(String, Value, String)> = Vec::new();
    for id in &ids {
        for edge in rows[*id]
            .get("connections")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let to = edge
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| text(edge.get("to")));
            if to.is_empty() {
                continue;
            }
            let made = way(id, edge, &to, &name(&to))?;
            if let Some(place) = out.iter_mut().find(|place| &place.id == *id) {
                place.ways.push(made);
            }
            if edge.get("directed") != Some(&json!(true)) {
                // The way back costs and needs the same, under the other name.
                // Where several lead there, each says which one it is.
                let mut home = edge.clone();
                let links = rows[*id]["connections"].as_array();
                let goes =
                    |one: &&Value| one.as_str().unwrap_or(one["to"].as_str().unwrap_or("")) == to;
                let several = links.is_some_and(|links| links.iter().filter(goes).count() > 1);
                if let Some(map) = home.as_object_mut() {
                    if let Some(label) = map.remove("label").filter(|_| several) {
                        let label = label.as_str().unwrap_or("").trim().to_string();
                        if !label.is_empty() {
                            map.insert(
                                "label".into(),
                                json!(format!("Go to {} ({label})", name(id))),
                            );
                        }
                    }
                }
                back.push((to, home, (*id).clone()));
            }
        }
    }
    // Every way back is there, unless the author wrote ways of their own from
    // that place.
    let own: BTreeSet<(String, String)> = (out.iter())
        .flat_map(|place| {
            place
                .ways
                .iter()
                .map(|way| (place.id.clone(), way.to.clone()))
        })
        .collect();
    for (from, edge, to) in back {
        if own.contains(&(from.clone(), to.clone())) {
            continue;
        }
        if let Some(place) = out.iter_mut().find(|place| place.id == from) {
            place.ways.push(way(&from, &edge, &to, &name(&to))?);
        }
    }
    tell_apart(&mut out);
    Ok(out)
}

/// The document with its journeys section completed from the World and the Kit.
/// A document with no journeys section comes back as it was.
pub fn gather(doc: &Value, world: &Value, kit: &Value) -> Result<Value, String> {
    let Some(mut section) = Journeys::of(doc)? else {
        return Ok(doc.clone());
    };
    section.places = if section.travel.is_some() {
        places(world)?
    } else {
        Vec::new()
    };
    if let Some(rows) = world.get("climates").and_then(Value::as_object) {
        for climate in &mut section.climates {
            if let Some(row) = rows.get(&climate.id) {
                let label = text(row.get("label"));
                if !label.is_empty() {
                    climate.label = label;
                }
            }
        }
        for place in &section.places {
            if place.climate.is_empty()
                || section.climates.iter().any(|row| row.id == place.climate)
            {
                continue;
            }
            if let Some(row) = rows.get(&place.climate) {
                let label = text(row.get("label"));
                section.climates.push(Climate {
                    id: place.climate.clone(),
                    label: if label.is_empty() {
                        place.climate.clone()
                    } else {
                        label
                    },
                    ..Climate::default()
                });
            }
        }
    }
    let named = |table: &str, id: &str| {
        let label = text(kit.pointer(&format!("/{table}/{id}/name")));
        (!label.is_empty()).then_some(label)
    };
    for item in &mut section.items {
        if let Some(label) = named("items", &item.id) {
            item.label = label;
        }
    }
    for foe in section.fight.iter_mut().flat_map(|fight| &mut fight.foes) {
        if let Some(label) = named("enemies", &foe.id) {
            foe.label = label;
        }
    }
    let mut out = doc.clone();
    out["journeys"] = serde_json::to_value(&section).map_err(|err| err.to_string())?;
    Ok(out)
}
