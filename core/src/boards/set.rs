//! Boards in a saved test: how it sets them up, and what it finds on them.

use std::collections::BTreeMap;

use super::play::{self, Table};
use serde_json::{json, Value};

use super::*;

/// Put one player's pieces of a kind exactly where `value` lists, and the rest of
/// them off the board, or open or close a crossing.
pub fn set(
    document: &Value,
    boards: &Value,
    (board, id): (&str, &str),
    who: &str,
    value: &Value,
) -> Result<Value, String> {
    let gone = |what: &str| format!("The case starts with {what} that is not in this book");
    let mut table = Table::new(document, boards, board, who).map_err(|_| gone("a board"))?;
    if let Some(how @ ("open" | "close")) = value.as_str() {
        table
            .open(id, how)
            .map_err(|_| gone(&format!("a crossing ({id})")))?;
    } else {
        let listed = match value {
            Value::String(place) => vec![place.as_str()],
            _ => value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect(),
        };
        let own = |token: &&play::Token| token.stock == id && token.owner == who;
        let pieces: Vec<String> = (table.kept.pieces.iter().filter(own))
            .map(|token| token.id.clone())
            .collect();
        if pieces.is_empty() {
            return Err(gone(&format!("a piece ({id})")));
        }
        if listed.len() > pieces.len() {
            return Err(format!("There are only {} of {id}", pieces.len()));
        }
        for place in &listed {
            let found = table.map.place(place);
            found.map_err(|_| gone(&format!("a place ({place})")))?;
        }
        for (n, piece) in pieces.iter().enumerate() {
            table.put(piece, listed.get(n).copied());
        }
    }
    unseen::remember(&table.board, &mut table.kept);
    let mut all = boards.clone();
    all[&table.key] = json!(table.kept);
    Ok(all)
}

/// Where every piece stands, by who has it, and each crossing and laid tile that
/// the game has changed.
pub fn told(document: &Value, boards: &Value) -> Vec<(String, String, Value)> {
    let mut out = Vec::new();
    for (key, kept) in boards.as_object().into_iter().flatten() {
        let (id, holder) = key.split_once('@').unwrap_or((key, ""));
        let Ok(table) = Table::new(document, boards, id, holder) else {
            continue;
        };
        let mut stand: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        for token in &table.kept.pieces {
            let all = stand
                .entry((token.owner.clone(), format!("piece.{id}.{}", token.stock)))
                .or_default();
            if let Some(Position::Place(place)) = &token.at {
                all.push(place.clone());
            }
        }
        // Which of several alike pieces moved last says nothing here.
        for ((who, what), mut places) in stand {
            places.sort();
            out.push((who, what, json!(places)));
        }
        for link in table.board.crossings() {
            let change = table.kept.crossings.get(&link.id);
            let open = change.and_then(|row| row.open).unwrap_or(link.open);
            let open = if open { "open" } else { "close" };
            out.push((
                holder.into(),
                format!("crossing.{id}.{}", link.id),
                json!(open),
            ));
        }
        if let Some(tiles) = kept["tiles"].as_array() {
            out.push((holder.into(), format!("tiles.{id}"), json!(tiles)));
        }
    }
    out
}
