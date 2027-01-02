//! Obligations: a list built from what is on the table, done in order until one
//! cannot be.
//!
//! An `obey` step takes everything its `from` collections hold at that moment.
//! Before each it asks whether that one can be done. What was done stays done.
//! The first that cannot runs the steps of `fails` once and ends the list.

use serde_json::{json, Value};

/// Who orders the things that came from one collection.
pub const ORDERS: [&str; 2] = ["listed", "chosen"];
/// What later steps can read, beside the thing itself.
pub const PARTS: [(&str, &str); 3] = [("kept", "boolean"), ("left", "number"), ("list", "number")];
/// The question, where the author writes none.
pub const ASKS: &str = "Choose what comes next";
pub const MOST: usize = 64;

/// The list, one row to a thing, with the number of the collection it came from.
pub fn lined_up(lists: Vec<Vec<Value>>) -> Vec<Value> {
    let lists = lists.into_iter().enumerate();
    lists
        .flat_map(|(at, rows)| {
            rows.into_iter()
                .map(move |row| json!({"row": row, "list": at + 1}))
        })
        .collect()
}

/// The things that can come next: the rest of the collection that is being done.
pub fn siblings(line: &[Value], at: usize) -> usize {
    let list = line.get(at).map(|row| &row["list"]);
    let rest = line.iter().skip(at);
    rest.take_while(|row| Some(&row["list"]) == list).count()
}

/// What is wrong with a list of obligations, and where.
pub fn faults(step: &Value) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = vec![];
    let mut fault = |field: &str, text: &'static str| out.push((field.to_string(), text));
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("as", "name each one so the steps can read it");
    }
    let order = &step["order"];
    if !order.is_null() && !order.as_str().is_some_and(|name| ORDERS.contains(&name)) {
        fault("order", "choose who orders them");
    }
    if step["steps"].as_array().is_none_or(Vec::is_empty) {
        fault("steps", "say what has to be done for each");
    }
    out
}
