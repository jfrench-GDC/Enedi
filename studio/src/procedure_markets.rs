//! The controls for markets: what can be bought there, what it costs, and what it
//! opens or closes. A market belongs to the book, and is made where it is used.
use super::*;
use enedi_core::contests;
use enedi_core::markets;
use fields::{Entry, Input};

const DOES: &[(&str, &str)] = &[
    ("buy", "The player buys"),
    ("sell", "The player sells back"),
];
const NONE: &[(&str, &str)] = &[
    ("refuse", "Refuse the action"),
    ("skip", "Go on with nothing traded"),
];
const REPRICE: &[(&str, &str)] = &[
    ("each", "After each one"),
    ("all", "After the whole lot is paid"),
];

pub(super) fn entries() -> &'static [Entry] {
    const fn entry(key: &'static str, label: &'static str, input: Input) -> Entry {
        Entry { key, label, input }
    }
    static MARKET: [Entry; 10] = [
        entry("market", "Which market", Input::Special),
        entry("do", "What happens", Input::One(DOES)),
        entry("goods", "Only these", Input::Special),
        entry("amount", "How many at once", Input::Special),
        entry(
            "choose",
            "The player picks how many, up to that",
            Input::Flag(false),
        ),
        entry("prompt", "Question", Input::Words),
        entry("ask", "Who trades", Input::Special),
        entry("may", "They may decline", Input::Flag(false)),
        entry("none", "If nothing can be traded", Input::First(NONE)),
        entry("as", "Name of the trade", Input::Name),
    ];
    &MARKET
}

pub(super) fn matters(step: &Value, key: &str) -> bool {
    key != "choose" || !step["amount"].is_null()
}

pub(super) fn fresh(name: &str, market: &str) -> Value {
    json!({"op":"market", "as":name, "market":market, "do":"buy"})
}

/// A trade leaves how many changed hands, what was paid, and which it was.
pub(super) fn bind(step: &Value, known: &mut Bindings) {
    let name = through(step, "as");
    if name.is_empty() {
        return;
    }
    let label = step["label"].as_str();
    let label = label.map_or_else(|| pretty(name), str::to_owned);
    for (id, words, kind) in [
        (name.to_owned(), format!("{label}, how many"), "number"),
        (
            format!("{name}.paid"),
            format!("{label}, the price"),
            "number",
        ),
        (contests::ledger(name), label.clone(), "grade"),
    ] {
        let (label, capture) = (words, None);
        known.insert(
            id,
            Binding {
                label,
                kind,
                capture,
            },
        );
    }
}

pub(crate) fn sentence(step: &Value) -> String {
    match step["do"] == "sell" {
        true => "Sell something back to a market".into(),
        false => "Buy something at a market".into(),
    }
}

/// What the buyer gets, as one pick from the book's items and its numbers.
fn pick_of(row: &Value) -> String {
    match row["item"].as_str() {
        Some(item) => format!("item/{item}"),
        None => format!("resource/{}", through(row, "resource")),
    }
}

fn prices(good: &Value) -> String {
    let steps = good["steps"].as_array().into_iter().flatten();
    let steps: Vec<String> = steps.map(Value::to_string).collect();
    steps.join(", ")
}

/// The prices an author wrote. What is not a number says nothing.
fn read_prices(words: &str) -> Value {
    let words = words.split(|mark: char| !mark.is_ascii_digit());
    let steps: Vec<i64> = words.filter_map(|word| word.parse().ok()).collect();
    match steps.is_empty() {
        true => Value::Null,
        false => json!(steps),
    }
}

impl Editor<'_> {
    pub(super) fn first_market(&self) -> String {
        let first = self.named("markets").into_iter().next();
        first.map(|(id, _)| id).unwrap_or_default()
    }

    /// Every way a trade can end, for a rule that asks which one it was.
    pub(super) fn trades(&self, step: &Value) -> Vec<(String, String)> {
        let market = self.market(through(step, "market"));
        let market = market.map_or(Value::Null, |(_, row)| row);
        let goods = markets::goods(&market, step).into_iter();
        let goods = goods.map(|row| (pid(row), label_of(row)));
        goods
            .chain([(markets::NOTHING.into(), "nothing was traded".into())])
            .collect()
    }

    fn market(&self, id: &str) -> Option<(usize, Value)> {
        let mut rows = self.definitions("markets").enumerate();
        let found = rows.find(|(_, row)| row["id"] == id);
        found.map(|(at, row)| (at, row.clone()))
    }

    /// Whatever a good can give: the book's items, and its numbers.
    fn things(&self) -> Vec<(String, String)> {
        let items = self
            .doc
            .get("journeys")
            .and_then(|play| play["items"].as_array());
        let items = items.into_iter().flatten();
        let items = items.map(|row| (format!("item/{}", pid(row)), label_of(row)));
        let numbers = self.named("resources").into_iter();
        let numbers = numbers.map(|(id, label)| (format!("resource/{id}"), label));
        items.chain(numbers).collect()
    }

    pub(super) fn trading(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        let place = site.clone();
        match key {
            "ask" => self.who_picks(site, step, label, known),
            "market" => self.which_market(site, step),
            "goods" => self.only_these(site, step, label),
            "amount" => self.maybe(site, step, key, label, known, literal("number", 1)),
            _ => press(self.k, label, site.key(key), false, move |s| {
                place.put(s, key, Value::Null)
            }),
        }
    }

    /// Which of its goods a step is about. With none chosen it is all of them.
    fn only_these(&self, site: &Site, step: &Value, label: &str) -> El {
        let rows = self.market(through(step, "market"));
        let rows = rows.map_or(Value::Null, |(_, row)| row["goods"].clone());
        let goods: Vec<(String, String)> = { rows.as_array().into_iter().flatten() }
            .map(|row| (pid(row), label_of(row)))
            .collect();
        if goods.len() < 2 {
            // With one good or none there is nothing to tell apart.
            return shell::prose(self.k, "The player can trade all that this market has.")
                .key(site.key("goods"));
        }
        self.ticks(site, step, "goods", label, &goods)
    }

    /// A list of names that are on or off.
    fn ticks(
        &self,
        site: &Site,
        node: &Value,
        field: &'static str,
        label: &str,
        rows: &[(String, String)],
    ) -> El {
        let mut panel = column().child(shell::kicker(self.k, label));
        let held = node[field].as_array().cloned().unwrap_or_default();
        for (id, name) in rows {
            let on = held.iter().any(|row| row == id.as_str());
            let (place, pick, held) = (site.clone(), id.clone(), held.clone());
            panel = panel.child(press(
                self.k,
                name,
                site.key(&format!("{field}/{id}")),
                on,
                move |s| {
                    let mut held = held.clone();
                    match on {
                        true => held.retain(|row| *row != pick.as_str()),
                        false => held.push(json!(pick)),
                    }
                    let none = held.is_empty();
                    place.put(s, field, if none { Value::Null } else { json!(held) });
                },
            ));
        }
        panel
    }

    fn which_market(&self, site: &Site, step: &Value) -> El {
        let now = through(step, "market").to_owned();
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("market"),
            "Which market",
            &self.named("markets"),
            &now,
            move |s, id| {
                place.put(s, "goods", Value::Null);
                place.put(s, "market", json!(id));
            },
        ));
        if let Some((at, market)) = self.market(&now) {
            panel = panel.child(self.stall(at, &market));
        }
        let place = site.clone();
        let (paid, thing) = (self.named("resources"), self.things());
        panel.child(press(
            self.k,
            "Make a new market",
            site.key("market-new"),
            false,
            move |s| {
                if !s.book_editable() {
                    return;
                }
                let mut doc = document_map(s);
                let mut rows = doc.get("markets").and_then(Value::as_array).cloned();
                let rows = rows.get_or_insert_default();
                let id = pay::new_id(rows, "market");
                let pays = paid.first().map(|(id, _)| id.clone()).unwrap_or_default();
                rows.push(json!({"id": id, "label": pretty(&id), "pays": pays,
                    "goods": [new_good(&[], &pays, &thing)]}));
                doc.insert("markets".into(), json!(rows));
                snapshot(s);
                save_document(s, doc);
                place.put(s, "goods", Value::Null);
                place.put(s, "market", json!(id));
            },
        ))
    }

    /// A market and everything in it. It stays folded until the author opens it.
    fn stall(&self, at: usize, market: &Value) -> El {
        let site = Site {
            procedure: BOOK.into(),
            prefix: format!("w3-{}-", self.s.book.as_deref().unwrap_or("")),
            path: format!("/markets/{at}"),
        };
        let place = site.clone();
        let paid = site.clone();
        let goods = market["goods"].as_array().cloned().unwrap_or_default();
        let mut panel = column()
            .child(self.words(
                &site.key("label"),
                "Name of this market",
                &label_of(market),
                move |s, words| place.put(s, "label", json!(words)),
            ))
            .child(chooser(
                self.s,
                self.k,
                &site.key("pays"),
                "Paid with",
                &self.named("resources"),
                through(market, "pays"),
                move |s, id| paid.put(s, "pays", json!(id)),
            ));
        for (row, good) in goods.iter().enumerate() {
            panel = panel.child(self.good(&site, &goods, row, good));
        }
        let pays = through(market, "pays").to_owned();
        let things = self.things();
        panel.child(press(
            self.k,
            "Add something to buy",
            site.key("good-new"),
            false,
            move |s| site.push(s, "goods", new_good(&goods, &pays, &things)),
        ))
    }

    fn good(&self, market: &Site, goods: &[Value], row: usize, good: &Value) -> El {
        let site = market.child("goods").child(row);
        let menu = site.key("open");
        let open = (self.s.drafts.get(&menu)).is_some_and(|draft| draft.text == "open");
        let name = label_of(good);
        let head = {
            let menu = menu.clone();
            press(self.k, &name, menu.clone(), open, move |s| {
                remember(s, &menu, if open { "" } else { "open" })
            })
        };
        if !open {
            return head;
        }
        let none = Bindings::new();
        let words = site.clone();
        let mut panel = column().child(head).child(self.words(
            &site.key("label"),
            "What it is called",
            &name,
            move |s, words_now| words.put(s, "label", json!(words_now)),
        ));
        panel = panel.child(self.what_it_gives(&site, good));
        let costs = site.clone();
        panel = match good["costs"].is_null() {
            true => {
                let first = self.named("resources").into_iter().next();
                let first = first.map(|(id, _)| id).unwrap_or_default();
                panel.child(press(
                    self.k,
                    "A fixed price…",
                    site.key("costs"),
                    false,
                    move |s| costs.put(s, "costs", json!([pay::cost(&first)])),
                ))
            }
            false => panel
                .child(self.costs(&site.child("costs"), &good["costs"], &none))
                .child(press(
                    self.k,
                    "Remove: a fixed price",
                    site.key("costs"),
                    false,
                    move |s| costs.put(s, "costs", Value::Null),
                )),
        };
        panel = self.moving_price(panel, &site, good);
        let back = (site.clone(), good["back"] == true);
        panel = panel.child(press(
            self.k,
            "Players can sell it back",
            site.key("back"),
            back.1,
            move |s| {
                back.0
                    .put(s, "back", if back.1 { Value::Null } else { json!(true) })
            },
        ));
        let others: Vec<(String, String)> = (goods.iter())
            .filter(|other| other["id"] != good["id"])
            .map(|other| (pid(other), label_of(other)))
            .collect();
        if !others.is_empty() {
            panel = panel
                .child(self.ticks(&site, good, "needs", "Only for who has", &others))
                .child(self.ticks(&site, good, "not_with", "Not for who has", &others));
        }
        let start = json!({"calc": "gte", "of": [literal("number", 1), literal("number", 0)]});
        panel = panel.child(self.maybe(&site, good, "when", "On offer only when", &none, start));
        let all = market.child("goods");
        panel.child(press(
            self.k,
            &format!("Remove {name}"),
            site.key("remove"),
            false,
            move |s| all.drop_row(s, row),
        ))
    }

    /// The things one of a good gives, each from one list of items and numbers.
    fn what_it_gives(&self, site: &Site, good: &Value) -> El {
        let list = site.child("gives");
        let rows = good["gives"].as_array().cloned().unwrap_or_default();
        let things = self.things();
        let mut panel = column();
        for (at, row) in rows.iter().enumerate() {
            let place = list.child(at);
            let (pick, count, all) = (place.clone(), place.clone(), list.clone());
            panel = panel
                .child(chooser(
                    self.s,
                    self.k,
                    &place.key("thing"),
                    "The buyer gets",
                    &things,
                    &pick_of(row),
                    move |s, thing| {
                        let Some((kind, id)) = thing.split_once('/') else {
                            return;
                        };
                        let other = if kind == "item" { "resource" } else { "item" };
                        pick.edit(s, |row| {
                            row[kind] = json!(id);
                            row.as_object_mut().map(|row| row.remove(other));
                        });
                    },
                ))
                .child(self.words(
                    &place.key("amount"),
                    "How many of it",
                    &row["amount"].as_i64().unwrap_or(1).to_string(),
                    move |s, words| {
                        let many = words.parse::<i64>().ok().filter(|many| *many > 0);
                        count.put(s, "amount", many.map_or(Value::Null, |many| json!(many)));
                    },
                ));
            if rows.len() > 1 {
                panel = panel.child(press(
                    self.k,
                    "Remove this from what the buyer gets",
                    place.key("remove"),
                    false,
                    move |s| all.drop_row(s, at),
                ));
            }
        }
        let place = site.clone();
        let first = things.first().map(|(thing, _)| given(thing));
        panel.child(press(
            self.k,
            "The buyer also gets…",
            site.key("gives"),
            false,
            move |s| {
                if let Some(first) = &first {
                    place.push(s, "gives", first.clone());
                }
            },
        ))
    }

    /// Prices that change as things are bought, and a stock that runs out.
    fn moving_price(&self, mut panel: El, site: &Site, good: &Value) -> El {
        let numbers = |first: &str| {
            let mut rows = vec![(String::new(), first.to_string())];
            rows.extend(self.named("resources"));
            rows
        };
        let pick = |field: &'static str, label: &str, rows: &[(String, String)]| {
            let place = site.clone();
            // The price moves after each one, until the author says otherwise.
            let now = match (through(good, field), field) {
                ("", "reprice") => "each",
                (now, _) => now,
            };
            chooser(
                self.s,
                self.k,
                &site.key(field),
                label,
                rows,
                now,
                move |s, id| {
                    place.put(
                        s,
                        field,
                        if id.is_empty() {
                            Value::Null
                        } else {
                            json!(id)
                        },
                    );
                },
            )
        };
        panel = panel.child(pick(
            "stock",
            "Taken from",
            &numbers("There is always more"),
        ));
        let place = site.clone();
        panel = panel.child(self.words(
            &site.key("steps"),
            "Prices that move, such as 2, 3, 5",
            &prices(good),
            move |s, words| place.put(s, "steps", read_prices(&words)),
        ));
        if !good["steps"].is_null() {
            let rows = numbers("Always the first price");
            panel = panel.child(pick("by", "The price follows", &rows));
            let by = &good["by"];
            let note = match (by.is_null(), *by == good["stock"]) {
                (true, _) => "Choose a number of the table to move the price.",
                (_, true) => {
                    "The first price is for the last one left, the second with two left, and so on."
                }
                _ => {
                    "The first price is for 0, the second for 1, and so on. Each one bought adds 1 to it, and each one sold takes 1 off."
                }
            };
            panel = panel.child(shell::prose(self.k, note));
            if !by.is_null() {
                panel = panel.child(pick("reprice", "The price moves", &choices(REPRICE)));
            }
        }
        if !good["stock"].is_null() {
            let start = literal("number", 1);
            let label = "With none left, still sold for";
            panel = panel.child(self.maybe(site, good, "beyond", label, &Bindings::new(), start));
        }
        panel
    }

    /// Every price a rule can read.
    fn price_readings(&self) -> Vec<(String, String, Value)> {
        let mut rows = vec![];
        for market in self.definitions("markets") {
            for good in market["goods"].as_array().into_iter().flatten() {
                let (at, id) = (pid(market), pid(good));
                let words = format!("{} at {}", label_of(good), label_of(market));
                let node = json!({"market": at, "good": id});
                rows.push((format!("{at}/{id}"), words, node));
            }
        }
        rows
    }

    pub(super) fn first_price(&self) -> Option<Value> {
        self.price_readings().into_iter().next().map(|row| row.2)
    }

    pub(super) fn of_price(
        &self,
        site: &Site,
        node: &Value,
        store: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        let rows = self.price_readings();
        let listed: Vec<_> = (rows.iter())
            .map(|(key, label, _)| (key.clone(), label.clone()))
            .collect();
        let now = format!("{}/{}", through(node, "market"), through(node, "good"));
        let key = site.key("price");
        chooser(
            self.s,
            self.k,
            &key,
            "The price of",
            &listed,
            &now,
            move |s, pick| {
                if let Some((_, _, node)) = rows.iter().find(|(key, _, _)| key == pick) {
                    store(s, node.clone());
                }
            },
        )
    }
}

fn given(thing: &str) -> Value {
    let (kind, id) = thing.split_once('/').unwrap_or(("resource", ""));
    json!({ (kind): id })
}

fn new_good(goods: &[Value], pays: &str, things: &[(String, String)]) -> Value {
    let id = pay::new_id(goods, "good");
    // Something the buyer does not pay with, where there is such a thing.
    let own = format!("resource/{pays}");
    let thing = things
        .iter()
        .find(|(thing, _)| *thing != own)
        .or(things.first());
    let thing = thing.map_or("resource/", |(thing, _)| thing.as_str());
    json!({"id": id, "label": pretty(&id), "gives": [given(thing)], "costs": [pay::cost(pays)]})
}
