//! Every remaining field of every step, drawn from one table.
//!
//! `procedure_wave3` draws the steps most books use by hand. This file lists the
//! rest, so a new step or field in the Rust rules fails a test until an author can
//! reach it here. It writes the same document and decides no rule.
use super::*;

/// A choice of something the book already defines.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Of {
    Resources,
    /// Balances each character holds for themselves.
    Personal,
    Tracks,
    Zones,
    Cards,
    Dice,
    Conditions,
    Procedures,
    Facts,
    /// An earlier roll or comparison.
    Results,
    /// An earlier token drawn in this procedure.
    Tokens,
    /// A pile, or an earlier list of characters.
    Lists,
    /// A die face the player chose earlier.
    Faces,
}

#[derive(Clone, Copy)]
pub(super) enum Input {
    /// A whole number. It starts at the last value when the field is empty.
    Whole(i64, i64, i64),
    /// A whole number the author may leave out.
    Maybe(i64, i64),
    /// A yes or no rule the author may leave out.
    Rule,
    Pick(Of),
    /// The same, and the author may leave it out. The words say what that means.
    PickOr(Of, &'static str),
    /// The same, stored as a reference to work out.
    Refer(Of),
    One(&'static [(&'static str, &'static str)]),
    /// The same, where leaving it out means the first.
    First(&'static [(&'static str, &'static str)]),
    /// On or off, and what an unset field means.
    Flag(bool),
    Words,
    /// A short name with no spaces.
    Name,
    /// One of the marks the book's dice show, or a new one.
    Mark,
    /// Something with its own shape. The match in `special` draws it.
    Special,
}
use Input::*;

pub(super) struct Entry {
    pub(super) key: &'static str,
    pub(super) label: &'static str,
    pub(super) input: Input,
}

macro_rules! entry {
    ($key:expr, $label:expr, $input:expr $(,)?) => {
        Entry {
            key: $key,
            label: $label,
            input: $input,
        }
    };
}

/// Every step an author can add, in the order the list shows them.
pub(super) const STEPS: &[(&str, &str)] = &[
    ("roll", "Roll dice"),
    ("reroll", "Roll some dice again"),
    ("read", "Read a result"),
    ("compare", "Compare values"),
    ("set", "Store a value"),
    ("adjust", "Change a resource"),
    ("pay", "Pay a price, one way or another"),
    ("pot", "Pay into a pot, or settle one"),
    ("advance", "Advance a track"),
    ("condition", "Apply or remove a condition"),
    ("effect", "Start a lasting effect"),
    ("choice", "Ask a player to choose"),
    ("wait", "Open a window for another procedure"),
    ("call", "Run another procedure"),
    ("branch", "Add a branch"),
    ("repeat", "Repeat some steps"),
    ("target", "Choose who a step is about"),
    ("gather", "Find some characters, cards or dice"),
    ("select", "Ask a player to pick, share or assign"),
    ("recheck", "Check a pick again"),
    ("contest", "Several characters roll against each other"),
    ("grade", "Turn a number into a result"),
    ("spin", "Turn a spinner"),
    ("respond", "Let others answer before it happens"),
    ("affect", "Change what this answers"),
    ("turn", "Change whose turn comes next"),
    ("board", "Do something on a board"),
    ("seat", "Change a character's team, role or player"),
    ("unseal", "Open sealed answers"),
    ("each_answer", "Go through the answers"),
    ("commit", "Commit changes"),
    ("cancel", "Cancel the action"),
    ("emit", "Teach a fact or announce an event"),
    ("unlock", "Unlock an ability"),
    ("end", "End the game"),
    ("draw", "Draw cards"),
    ("shuffle", "Shuffle a pile"),
    ("move", "Move a card"),
    ("place", "Place a card"),
    ("amend", "Change a card"),
    ("search", "Find a card"),
    ("reveal", "Reveal a card"),
    ("exchange", "Swap two cards"),
    ("exhaust", "Exhaust a card"),
    ("ready", "Ready a card"),
    ("send", "Send cards to a pile"),
    ("attach", "Put a card with another in play"),
    ("shift", "Move a card between columns"),
    ("register", "Check a list a player built"),
    ("perform", "Use a part of each card"),
    ("slide", "Move cards along a line"),
    ("pull", "Draw with bonus cards"),
    ("prove", "Prove nobody can beat these cards"),
    ("draft", "Draft cards from packs"),
    ("refill", "Fill an offer again"),
    ("trick", "Play a card to a trick"),
    ("climb", "Play cards in a climb, or pass"),
    ("lay", "Lay cards down in a group"),
    ("token_draw", "Draw a token"),
    ("token_transfer", "Give a token to someone"),
    ("token_face", "Turn a token to a face"),
    ("token_return", "Put a token back"),
    ("pool", "Roll the character's own dice into a pool"),
    ("face", "Improve a face on a character's die"),
    ("strike", "Strike with a pool"),
    ("react", "Defend with a pool"),
];

const LISTENS: &[(&str, &str)] = &[
    ("adjust", "A balance changes"),
    ("gain", "Someone else gains"),
    ("draw", "Cards are drawn"),
];
const TARGETS: &[(&str, &str)] = &[
    ("self", "The acting character"),
    ("ally", "The first ally"),
    ("opponent", "The first opponent"),
    ("object", "The first object"),
    ("everyone", "Everyone listed"),
    ("random", "One at random"),
];
/// What a question's answer can be.
const ANSWERS: &[(&str, &str)] = &[
    ("boolean", "Yes or no"),
    ("number", "A number"),
    ("card", "A card in a pile"),
    ("entity", "A pile to move a card to"),
    ("face", "A face of their own dice"),
    ("text", "The player's own words"),
];
/// The longest answer a player may write.
const MOST_WORDS: i64 = 500;
const WINDOWS: &[(&str, &str)] = &[
    ("before", "Before this step"),
    ("after", "After this step"),
    ("reaction", "Reaction"),
];

/// The fields the hand-drawn controls leave out.
pub(super) fn entries(op: &str) -> &'static [Entry] {
    const CARD: &[Entry] = &[entry!("card", "Card", Pick(Of::Cards))];
    const REROLL: &[Entry] = &[
        entry!("roll", "Roll", Pick(Of::Results)),
        entry!("sides", "Die sides", Whole(2, 1000, 6)),
        entry!("count", "Dice to roll again, from the first", Maybe(1, 100)),
        entry!("indices", "Or name the dice", Special),
        entry!("picked", "Or let the player pick", Special),
        entry!(
            "success_at",
            "Success on, for a roll that counts successes",
            Maybe(0, 1000),
        ),
        entry!("as", "Name of the new faces", Name),
    ];
    match op {
        "roll" => &[
            entry!("modifiers", "Bonuses and penalties", Special),
            entry!("zero", "Count this face as zero", Maybe(1, 1000)),
            entry!("explode", "The highest face rolls again", Flag(false)),
            entry!("again", "Or roll again at or above", Maybe(2, 1000)),
        ],
        "reroll" => REROLL,
        "adjust" => &[entry!("track", "Track", Pick(Of::Tracks))],
        "advance" => &[entry!("target", "Whose track", Special)],
        "condition" => &[
            entry!("id", "Condition", Special),
            entry!("target", "Whose condition", Special),
            entry!("remove", "Remove it instead", Flag(false)),
            entry!("duration", "How long it lasts", Special),
        ],
        "effect" => &[
            entry!("id", "Name of the effect", Name),
            entry!("listen", "Acts when", One(LISTENS)),
            entry!("resource", "Watch", PickOr(Of::Resources, "Any balance"),),
            entry!("add", "Add (below zero takes away)", Whole(-9999, 9999, 1)),
            entry!("replace", "Or replace the change with", Maybe(-9999, 9999)),
            entry!(
                "when_other",
                "The character gains when another character does",
                Flag(false),
            ),
            entry!("while", "Only while", Rule),
            entry!("duration", "How long it lasts", Special),
            entry!("priority", "Order (lowest acts first)", Whole(-999, 999, 0)),
            entry!("on_expire", "When it runs out", Special),
        ],
        "choice" => &[
            entry!("as", "Name of the answer", Name),
            entry!("participant", "Who is asked", Special),
            entry!("options", "Answers", Special),
            entry!("name_as", "Also keep what the answer is called as", Name),
        ],
        "wait" => &[entry!("prompt", "Words the player sees", Words)],
        "call" => &[
            entry!("as", "Name of this run", Name),
            entry!("inputs", "Values to pass in", Special),
            entry!("max_depth", "Most times it may call itself", Maybe(1, 32)),
        ],
        "repeat" => &[
            entry!("max", "Most times", Whole(1, 32, 2)),
            entry!(
                "over",
                "Once for each",
                PickOr(Of::Lists, "Repeat by count only"),
            ),
            entry!("as", "Name of the current one", Name),
            entry!("stop_when", "Stop early when", Rule),
            entry!("steps", "Repeated steps", Special),
        ],
        "cancel" => &[
            entry!("refund", "Give back", Special),
            entry!("stop", "Stop the procedure here", Flag(true)),
        ],
        "place" | "amend" => &[
            entry!("label", "Card name", Words),
            entry!("as", "Name for later steps", Name),
            entry!("icons", "Symbols on the card", Special),
        ],
        "exchange" => &[
            entry!("left", "First card", Pick(Of::Cards)),
            entry!("right", "Second card", Pick(Of::Cards)),
        ],
        "exhaust" | "ready" => CARD,
        "token_draw" => &[
            entry!("from", "Draw from", Pick(Of::Zones)),
            entry!("reveal", "Show it to everyone", Flag(true)),
            entry!("keep_in", "Put it straight back", Flag(false)),
            entry!(
                "empty",
                "When nothing is left",
                First(&[
                    ("skip", "Go on without one"),
                    ("refuse", "Do not allow this action"),
                    ("refill", "Fill it again from a pile"),
                ]),
            ),
            entry!("refill", "Fill it from", Pick(Of::Zones)),
            entry!("as", "Name of the token", Name),
        ],
        "token_transfer" => &[
            entry!("token", "Token", Refer(Of::Tokens)),
            entry!("to", "Give it to", Special),
        ],
        "token_face" => &[
            entry!("token", "Token", Refer(Of::Tokens)),
            entry!("face", "Face to show", Words),
        ],
        "token_return" => &[
            entry!("token", "Token", Refer(Of::Tokens)),
            entry!("to", "Put it in", Pick(Of::Zones)),
        ],
        "emit" => &[
            entry!("payload", "Fact the character learns", Special),
            entry!("event", "Event", Name),
            entry!("for", "Who hears it", Special),
        ],
        "end" => &[entry!("outcome", "How it ended", Name)],
        "unlock" => &[
            entry!("ability", "Ability", Name),
            entry!("target", "Who gains it", Special),
        ],
        "send" => &[
            entry!("from", "Take cards from", Pick(Of::Zones)),
            entry!("cards", "Which cards", Special),
            entry!("to", "Put them in", Pick(Of::Zones)),
            entry!("seat", "Whose pile", Special),
            entry!(
                "at",
                "Where in the pile",
                First(&[
                    ("last", "Drawn last"),
                    ("next", "Drawn next"),
                    ("before", "Before a card"),
                    ("after", "After a card"),
                ])
            ),
            entry!("beside", "Which card", Special),
            entry!("turned", "Turn their order round", Flag(false)),
            entry!("down", "Lay them face down", Flag(false)),
            entry!("copy", "Put copies there and leave the cards", Flag(false)),
            entry!(
                "reshuffle_from",
                "When it runs out, go on with",
                Pick(Of::Zones)
            ),
            entry!(
                "in_order",
                "Turn that pile over without a shuffle",
                Flag(false)
            ),
        ],
        "attach" => &[
            entry!("cards", "Which cards", Special),
            entry!("from", "Take them from", Pick(Of::Zones)),
            entry!("to", "The other card is in", Pick(Of::Zones)),
            entry!("onto", "The other card", Special),
            entry!("how", "How they lie", Special),
            entry!("side", "Side that shows", Special),
        ],
        "shift" => &[
            entry!("card", "Card to move", Special),
            entry!("to", "Where to", Special),
        ],
        "register" => &[entry!("of", "Which list", Special)],
        "draft" => &[
            entry!("prompt", "Words the players see", Words),
            entry!("from", "The packs are in", Pick(Of::Zones)),
            entry!("to", "What they pick goes to", Pick(Of::Zones)),
            entry!("again", "Let go of earlier picks each round", Flag(false)),
            entry!("picks", "Cards to pick each round", Whole(1, 12, 1)),
            entry!(
                "rounds",
                "Most rounds (empty until the packs are gone)",
                Maybe(1, 99)
            ),
            entry!(
                "pass",
                "Pass the packs to",
                First(&[
                    ("next", "The next player"),
                    ("previous", "The player before")
                ])
            ),
            entry!(
                "change",
                "A pick can be changed until it is locked in",
                Flag(false)
            ),
            entry!("left", "Put what is left in", Pick(Of::Zones)),
        ],
        "refill" => &[entry!("of", "Which offer", Special)],
        "perform" => &[
            entry!("cards", "Which cards", Special),
            entry!("prompt", "Words the player sees", Words),
            entry!("from", "The cards are in", Pick(Of::Zones)),
            entry!("to", "Used cards go to", Pick(Of::Zones)),
            entry!("differ", "Use each part once", Flag(false)),
            entry!(
                "instead",
                "Instead of any part",
                PickOr(Of::Procedures, "Nothing")
            ),
            entry!("skip", "The player may stop early", Flag(false)),
        ],
        "slide" => &[
            entry!("of", "Which line", Special),
            entry!("card", "Put in this card", Special),
            entry!("from", "Take it from", Pick(Of::Zones)),
            entry!("at", "At place", Special),
            entry!(
                "way",
                "Which way cards move",
                First(&[("up", "To higher places"), ("down", "To lower places")])
            ),
            entry!("by", "How many places", Special),
            entry!("as", "Name of how many left the line", Name),
        ],
        "pull" => &[
            entry!("from", "Draw from", Pick(Of::Zones)),
            entry!("to", "Lay them in", Pick(Of::Zones)),
            entry!("count", "How many", Special),
            entry!("more", "Draw another for each", Special),
            entry!("stop", "Stop at the first", Special),
            entry!(
                "empty",
                "When no card is left",
                One(&[
                    ("stop", "Go on with what was drawn"),
                    ("refuse", "The action cannot be done"),
                    ("reshuffle", "Shuffle a pile into it"),
                ])
            ),
            entry!("reshuffle_from", "Shuffle back in", Pick(Of::Zones)),
            entry!("as", "Name of the cards", Name),
        ],
        "prove" => &[
            entry!("pile", "Cards each player lays in", Pick(Of::Zones)),
            entry!(
                "against",
                "Against",
                First(&[
                    ("next", "The next player"),
                    ("target", "The selected player")
                ])
            ),
            entry!("size", "Cards in a full set", Whole(1, 5, 3)),
            entry!("groups", "Shapes, the best first", Special),
            entry!("rank", "Then the highest total of", Special),
            entry!("ties", "An equal set beats it too", Flag(false)),
            entry!("as", "Name of the answer", Name),
        ],
        "climb" => &[
            entry!("of", "Which climb", Special),
            entry!("pass", "The player passes", Flag(false)),
            entry!("cards", "Cards to play", Special),
            entry!("as", "Name of the winner", Name),
        ],
        "lay" => &[
            entry!("of", "Where", Special),
            entry!("cards", "Cards to lay down", Special),
            entry!("onto", "Add them to the group with", Special),
        ],
        "board" => &[
            entry!("do", "What happens", Special),
            entry!("prompt", "Words the player sees", Words),
            entry!("as", "Name of the result", Name),
        ],
        "trick" => &[
            entry!("trick", "Which trick", Special),
            entry!("card", "Card to play", Special),
            entry!("as", "Name of the winner", Name),
        ],
        "turn" => &[
            entry!("do", "What happens", Special),
            entry!("target", "Whose turn", Special),
        ],
        "seat" => &[
            entry!("do", "What happens", Special),
            entry!("target", "Which character", Special),
        ],
        "unseal" => &[
            entry!("asked", "Answers to", Special),
            entry!("whose", "Whose answers", Special),
            entry!("as", "Name of the answer", Name),
        ],
        "each_answer" => &[
            entry!("asked", "Answers to", Special),
            entry!("as", "Name of the answer", Name),
            entry!("order", "Whose comes first", Special),
            entry!("steps", "What happens for each", Special),
        ],
        "target" => &[
            entry!("who", "Choose", One(TARGETS)),
            entry!("of", "From", Refer(Of::Lists)),
            entry!("as", "Name of the choice", Name),
        ],
        "pool" => &[entry!("gives", "What the dice add to", Special)],
        "face" => &[
            entry!("new", "Add a blank die instead", Flag(false)),
            entry!("sides", "Sides on the new die", Whole(2, 100, 4)),
            entry!(
                "picked",
                "Which face",
                PickOr(Of::Faces, "The die and number named here"),
            ),
            entry!("clear", "Rub it blank instead", Flag(false)),
            entry!("die", "Die", Pick(Of::Dice)),
            entry!("index", "Face number, from zero", Whole(0, 999, 0)),
            entry!("attribute", "Mark to add", Mark),
            entry!(
                "resource",
                "Balance to raise for a new mark",
                Pick(Of::Personal)
            ),
        ],
        "strike" => &[
            entry!("attribute", "Pay with", Mark),
            entry!("cost", "Marks to pay", Whole(1, 999, 1)),
            entry!("sides", "Die sides", Whole(2, 1000, 20)),
            entry!("ac", "Hit at or above", Whole(1, 9999, 10)),
            entry!("damage", "Damage on a hit", Whole(1, 9999, 1)),
            entry!("auto_hit", "Face that always hits", Maybe(1, 1000)),
            entry!("auto_miss", "Face that always misses", Maybe(1, 1000)),
            entry!(
                "penalty",
                "Balance that lowers the roll",
                PickOr(Of::Resources, "Nothing lowers it"),
            ),
        ],
        "react" => &[
            entry!("blow", "Incoming attack", Name),
            entry!("die", "Die to roll", PickOr(Of::Dice, "The largest die")),
            entry!("attribute", "Pay with", Mark),
            entry!("cost", "Marks to pay", Whole(1, 999, 1)),
            entry!("defence", "Defence added on a success", Whole(1, 9999, 1)),
        ],
        "spin" => memory::entries(),
        op @ ("pay" | "pot") => pay::entries(op),
        op @ ("respond" | "affect") => answers::entries(op),
        op => compose::entries(op),
    }
}

/// Whether a field means anything on this step as it stands.
fn matters(step: &Value, key: &str) -> bool {
    match (through(step, "op"), key) {
        ("face", _) => {
            let (new, picked) = (step["new"] == true, !step["picked"].is_null());
            match key {
                "new" => true,
                "sides" => new,
                "picked" => !new,
                "clear" => picked && !new,
                "attribute" => !new && !(picked && step["clear"] == true),
                _ => !new && !picked,
            }
        }
        ("gather" | "select" | "contest", _) => compose::matters(step, key),
        ("pay" | "pot", _) => pay::matters(step, key),
        ("respond" | "affect", _) => answers::matters(step, key),
        ("token_draw", "refill") => step["empty"] == "refill",
        ("place", "as") => step["new"] == true,
        ("send", "reshuffle_from") => !step["cards"]["first"].is_null(),
        ("draft", "picks") => step["again"] != true,
        ("slide", "from" | "at") => !step["card"].is_null(),
        ("slide", "by") => step["card"].is_null(),
        ("pull", "reshuffle_from") => step["empty"] == "reshuffle",
        ("send", "in_order") => !step["reshuffle_from"].is_null(),
        ("send", "beside") => matches!(through(step, "at"), "before" | "after"),
        ("climb", "cards") => step["pass"] != true,
        ("amend", "as") => false,
        ("choice", "name_as") => step["sealed"].is_null(),
        ("unseal", "as") => step["whose"] == "self" && step["next"] == true,
        // The words come from an earlier answer.
        ("place" | "amend", "label") => !step["label"]["ref"].is_string(),
        _ => true,
    }
}

/// The fields of one step this file draws, for the test that looks for them.
#[cfg(test)]
pub(crate) fn keys(step: &Value) -> Vec<&'static str> {
    let op = through(step, "op");
    entries(op)
        .iter()
        .filter(|row| matters(step, row.key))
        .chain(common(op))
        .map(|row| row.key)
        .collect()
}

#[cfg(test)]
pub(crate) fn fresh_step(op: &str, doc: &Value) -> Value {
    doc.as_object()
        .and_then(|doc| fresh(op, "result_1", doc, Some("roll_1")))
        .unwrap_or_default()
}

/// Fields the panel beside the step list draws, which a step inside a branch or
/// a loop does not reach.
fn nested_entries(op: &str) -> &'static [Entry] {
    match op {
        "choice" => &[entry!("prompt", "Question", Words)],
        "wait" => &[
            entry!("kind", "When", One(WINDOWS)),
            entry!("procedure", "Procedure", Pick(Of::Procedures)),
            entry!("optional", "Can be passed", Flag(false)),
        ],
        "call" => &[entry!("procedure", "Procedure", Pick(Of::Procedures))],
        _ => &[],
    }
}

/// What every step can carry. Most authors never open it.
fn common(op: &str) -> Vec<&'static Entry> {
    const LABEL: Entry = entry!("label", "Name shown to people", Words);
    const SIGHT: Entry = entry!(
        "visibility",
        "Who sees the result",
        One(&[
            ("public", "Everyone"),
            ("owner", "The acting character"),
            ("selected", "The chosen characters"),
            ("gm", "Only the GM"),
        ]),
    );
    const SCOPE: Entry = entry!(
        "scope",
        "Where the result is kept",
        One(&[
            ("procedure", "This procedure"),
            ("parent", "The procedure that called this one"),
            ("turn", "This turn"),
            ("encounter", "This encounter"),
            ("session", "This session"),
            ("campaign", "The whole campaign"),
        ]),
    );
    const LIFETIME: Entry = entry!(
        "lifetime",
        "How long it is kept",
        One(&[
            ("temporary", "Until the procedure ends"),
            ("retained", "Until it is replaced"),
            ("persistent", "In the saved game"),
        ]),
    );
    const SOURCE: Entry = entry!("source", "Page or rule it comes from", Words);
    static ALL: [Entry; 5] = [LABEL, SIGHT, SCOPE, LIFETIME, SOURCE];
    ALL.iter()
        .filter(|row| match row.key {
            // A stored result names itself beside its value. A card has its own name.
            "label" => !matches!(
                op,
                "roll" | "read" | "compare" | "set" | "place" | "amend" | "respond"
            ),
            "visibility" => {
                matches!(
                    op,
                    "roll" | "set" | "choice" | "compare" | "read" | "contest" | "spin"
                )
            }
            "scope" | "lifetime" => op == "set",
            _ => true,
        })
        .collect()
}

/// A new step that already runs where the book has what it needs.
pub(super) fn fresh(
    op: &str,
    name: &str,
    doc: &serde_json::Map<String, Value>,
    capture: Option<&str>,
) -> Option<Value> {
    let ids = |group: &str| -> Vec<String> {
        doc.get(group)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| row.as_str().map_or_else(|| pid(row), str::to_owned))
            .filter(|id| !id.is_empty())
            .collect()
    };
    let first = |group: &str| ids(group).into_iter().next().unwrap_or_default();
    let mark = marks(doc).into_iter().next().unwrap_or_default().0;
    let mut zones = ids("zones").into_iter();
    let zone = zones.next().unwrap_or_default();
    let other = zones.next().unwrap_or_else(|| zone.clone());
    let list = if zone.is_empty() {
        json!({"ref": ""})
    } else {
        json!({"ref": format!("zone.{zone}")})
    };
    Some(match op {
        "roll" => {
            json!({"op":"roll", "as":name, "sides":6, "count":literal("number",1), "mode":"sum"})
        }
        "read" => json!({"op":"read", "as":name, "roll":capture?, "reading":"sum"}),
        "reroll" => json!({"op":"reroll", "as":name, "roll":capture?, "sides":6, "count":1}),
        "compare" => {
            json!({"op":"compare", "as":name, "left":literal("number",0), "right":literal("number",0)})
        }
        "set" => json!({"op":"set", "name":name, "type":"number", "value":literal("number",0)}),
        "adjust" => {
            json!({"op":"adjust", "resource":first("resources"), "amount":literal("number",0)})
        }
        "advance" => json!({"op":"advance", "track":first("tracks"), "amount":literal("number",1)}),
        "condition" => {
            json!({"op":"condition", "id":first("conditions"), "target":"self", "duration":{"turns":1}})
        }
        "effect" => {
            json!({"op":"effect", "id":name, "listen":"adjust", "resource":first("resources"), "add":1, "duration":{"rounds":1}})
        }
        "choice" => {
            json!({"op":"choice", "as":name, "type":"boolean", "prompt":"Accept or refuse?",
            "options":[{"id":"accept", "label":"Accept", "value":true}, {"id":"refuse", "label":"Refuse", "value":false}]})
        }
        "wait" => {
            json!({"op":"wait", "kind":"reaction", "procedure":"", "optional":true, "prompt":"Play a reaction or pass."})
        }
        "call" => json!({"op":"call", "procedure":"", "inputs":{}}),
        "branch" => json!({"op":"branch", "when":literal("boolean",0), "then":[], "else":[]}),
        "repeat" => json!({"op":"repeat", "max":2, "steps":[]}),
        "turn" => json!({"op":"turn", "do":"again"}),
        "shift" => json!({"op":"shift", "card":{"ref":""}, "to":{"ref":""}}),
        "attach" => {
            let areas = doc.get("in_play").and_then(Value::as_array);
            let row = areas
                .and_then(|rows| rows.first())
                .cloned()
                .unwrap_or_default();
            json!({"op":"attach", "cards":{"picked":""}, "from":zone,
                "to":row["piles"][0].as_str().unwrap_or(""), "onto":{"picked":""},
                "how":row["joins"][0]["id"].as_str().unwrap_or("")})
        }
        "register" => json!({"op":"register", "of":first("lists")}),
        "draft" => json!({"op":"draft", "prompt":"Pick a card", "from":zone, "to":other}),
        "refill" => json!({"op":"refill", "of":first("offers")}),
        "perform" => {
            json!({"op":"perform", "cards":{"picked":""}, "from":zone, "to":other, "differ":true})
        }
        "slide" => {
            json!({"op":"slide", "of":first("offers"), "from":zone, "at":literal("number",1),
                "by":literal("number",1), "as":name})
        }
        "pull" => {
            json!({"op":"pull", "as":name, "from":zone, "to":other, "count":literal("number",1),
                "empty":"stop"})
        }
        "prove" => {
            let shapes = doc
                .get("groups")
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            let shapes: Vec<&Value> = shapes.map(|row| &row["id"]).collect();
            json!({"op":"prove", "as":name, "pile":zone, "size":3, "groups":shapes, "rank":""})
        }
        "send" => {
            json!({"op":"send", "cards":{"first":literal("number",1)}, "from":zone, "to":other})
        }
        "climb" => {
            json!({"op":"climb", "of":first("climbs"), "cards":{"picked":""}, "as":name})
        }
        "lay" => json!({"op":"lay", "of":first("layouts"), "cards":{"picked":""}}),
        "board" => super::board_steps::fresh(doc, name),
        "seat" => json!({"op":"seat", "do":"out"}),
        "unseal" => json!({"op":"unseal", "asked":""}),
        "each_answer" => json!({"op":"each_answer", "asked":"", "as":name, "steps":[]}),
        "trick" => {
            json!({"op":"trick", "trick":first("tricks"), "card":{"ref":""}, "as":name})
        }
        "target" => json!({"op":"target", "as":name, "who":"self", "of":list}),
        "cancel" => json!({"op":"cancel", "refund":["cost", "staged"]}),
        "emit" => {
            json!({"op":"emit", "event":"learn", "for":"scenario", "payload":{"fact":first("facts")}})
        }
        "unlock" => json!({"op":"unlock", "ability":name}),
        "end" => json!({"op":"end", "outcome":"ended"}),
        "draw" => json!({"op":"draw", "from":zone, "to":other, "count":1}),
        "shuffle" => json!({"op":"shuffle", "zone":zone, "into":zone}),
        "move" => json!({"op":"move", "card":first("cards"), "from":zone, "to":other}),
        "place" | "search" | "reveal" => json!({"op":op, "card":first("cards"), "zone":zone}),
        "amend" | "exhaust" | "ready" => json!({"op":op, "card":first("cards")}),
        "exchange" => {
            let cards = ids("cards");
            json!({"op":"exchange", "left":cards.first(), "right":cards.get(1).or(cards.first())})
        }
        "token_draw" => json!({"op":"token_draw", "as":name, "from":zone}),
        "token_transfer" => json!({"op":"token_transfer", "token":{"ref":""}}),
        "token_face" => json!({"op":"token_face", "token":{"ref":""}, "face":""}),
        "token_return" => json!({"op":"token_return", "token":{"ref":""}, "to":zone}),
        "commit" | "pool" => json!({"op":op}),
        "face" => {
            json!({"op":"face", "die":first("dice"), "index":0, "attribute":mark, "resource":""})
        }
        "strike" => {
            json!({"op":"strike", "attribute":mark, "cost":1, "sides":20, "ac":10, "damage":1})
        }
        "react" => json!({"op":"react", "blow":"", "attribute":mark, "cost":1, "defence":1}),
        "spin" => memory::fresh(name),
        op @ ("pay" | "pot") => {
            return pay::fresh(op, name, &first("resources"), &first("pots"));
        }
        op @ ("respond" | "affect") => return answers::fresh(op, name, doc),
        op => return compose::fresh(op, name),
    })
}

/// Every mark a pool can hold: what the book's pool, dice and strikes already name.
fn marks(doc: &serde_json::Map<String, Value>) -> Vec<(String, String)> {
    fn gather(node: &Value, found: &mut BTreeSet<String>) {
        match node {
            Value::Object(row) => {
                if matches!(
                    row.get("op").and_then(Value::as_str),
                    Some("face" | "strike" | "react")
                ) && let Some(id) = row.get("attribute").and_then(Value::as_str)
                {
                    found.insert(id.to_owned());
                }
                row.values().for_each(|child| gather(child, found));
            }
            Value::Array(rows) => rows.iter().for_each(|child| gather(child, found)),
            _ => {}
        }
    }
    let mut found = BTreeSet::new();
    if let Some(pool) = doc.get("pool").and_then(Value::as_object) {
        found.extend(pool.keys().cloned());
    }
    for die in doc
        .get("dice")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for face in die["faces"].as_array().into_iter().flatten() {
            if let Some(face) = face.as_object() {
                found.extend(face.keys().cloned());
            }
        }
    }
    if let Some(procedures) = doc.get("procedures") {
        gather(procedures, &mut found);
    }
    found.remove("");
    found.into_iter().map(|id| (id.clone(), id)).collect()
}

pub(super) fn string_list(rows: &Value) -> Vec<String> {
    (rows.as_array().into_iter().flatten())
        .filter_map(|row| row.as_str().map(str::to_owned))
        .collect()
}

/// The marks a player may put on dice while making a character.
pub(crate) fn sheet_marks(creation: &Value) -> Vec<String> {
    (creation["sections"].as_array().into_iter().flatten())
        .filter(|part| part["kind"] == "dice")
        .flat_map(|part| string_list(&part["attributes"]))
        .collect()
}

/// Change what a question's answers give, and give each a value that fits.
/// `pile` is where a picked card comes from.
pub(super) fn answer_with(step: &mut serde_json::Map<String, Value>, kind: &str, pile: &str) {
    let was = step.get("type").and_then(Value::as_str);
    let was = was.unwrap_or("boolean").to_owned();
    let was = was.as_str();
    let listed = |kind: &str| matches!(kind, "card" | "face" | "text" | "entity");
    if was != kind && (listed(was) || listed(kind)) {
        let options = match kind {
            "card" => json!([{"id": "any", "each": format!("zone.{pile}")}]),
            "face" => json!([{"id": "any", "each": "dice"}]),
            "entity" => json!([{"id": "any", "each": "onto."}]),
            _ => json!([{"id": "accept", "label": "Accept", "value": true},
                        {"id": "refuse", "label": "Refuse", "value": false}]),
        };
        step.remove("write");
        step.insert("options".into(), options);
    }
    // A question nobody has worded yet follows what it now asks for.
    let ask = |kind: &str| match kind {
        "text" => "What do you say?",
        "card" => "Which card?",
        "entity" => "Where to?",
        "face" => "Which face?",
        "number" => "How many?",
        _ => "Accept or refuse?",
    };
    if step.get("prompt").and_then(Value::as_str) == Some(ask(was)) {
        step.insert("prompt".into(), json!(ask(kind)));
    }
    step.insert("type".into(), json!(kind));
    if listed(kind) {
        // These are the acting player's own to give.
        for key in ["participant", "participants", "external"] {
            step.remove(key);
        }
        if let Some(ask) = step.get_mut("ask").and_then(Value::as_object_mut) {
            // The answer that stood for nobody is no longer one of these.
            ask.remove("none");
        }
        if kind == "text" {
            step.remove("options");
            step.remove("name_as");
            step.entry("write").or_insert(json!(200));
        }
        return;
    }
    let number = kind == "number";
    let options = step.get_mut("options").and_then(Value::as_array_mut);
    for (i, option) in options.into_iter().flatten().enumerate() {
        if number && !option["each"].is_null() {
            continue;
        }
        if number != (option["value"].is_number() || option["value"].is_object()) {
            option["value"] = if number { json!(i) } else { json!(i == 0) };
        }
        if let (false, Some(row)) = (number, option.as_object_mut()) {
            row.remove("each");
            row.remove("at_least");
            row.remove("only");
            row.entry("label")
                .or_insert_with(|| json!("Another answer"));
        }
    }
}

/// A short id from what the author typed.
fn short(words: &str) -> String {
    words
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(64)
        .collect()
}

impl Editor<'_> {
    /// Every control for one step, wherever it sits.
    pub(super) fn whole(&self, site: &Site, step: &Value, known: &Bindings, nested: bool) -> El {
        let op = through(step, "op").to_owned();
        let known = &compose::about_target(step, known);
        let mut panel = column();
        if let Some(fields) = self.step(site, step, known, nested) {
            panel = panel.child(fields);
        }
        if nested {
            for row in nested_entries(&op) {
                panel = panel.child(self.entry(site, step, row, known));
            }
            let place = site.clone();
            panel = panel.child(crate::procedure_ui::piles::step_controls(
                self.s,
                self.k,
                &site.key("pile"),
                step,
                &earlier_of(known),
                move |s, field, value| place.put(s, field, value),
            ));
        }
        let track = step.get("track").is_some();
        for row in entries(&op) {
            // A resource change keeps its own controls. Only an older step names a track.
            if (op == "adjust" && !track) || !matters(step, row.key) {
                continue;
            }
            panel = panel.child(self.entry(site, step, row, known));
        }
        if op == "adjust" && track {
            panel = panel.child(self.expression(
                site,
                "amount",
                "Advance by",
                &step["amount"],
                known,
                "number",
                1,
            ));
        }
        let more = site.key("more");
        let open = self
            .s
            .drafts
            .get(&more)
            .is_some_and(|draft| draft.text == "open");
        let menu = more.clone();
        panel = panel.child(press(
            self.k,
            "More about this step",
            more,
            open,
            move |s| remember(s, &menu, if open { "" } else { "open" }),
        ));
        if open {
            for row in common(&op) {
                panel = panel.child(self.entry(site, step, row, known));
            }
        }
        panel
    }

    /// The steps inside a branch or a loop.
    pub(super) fn list(
        &self,
        site: &Site,
        step: &Value,
        field: &'static str,
        title: &str,
        known: &Bindings,
    ) -> El {
        let mut earlier = known.clone();
        let list = site.child(field);
        let mut panel = column()
            .key(site.key(field))
            .child(shell::kicker(self.k, title));
        let children = step[field]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let last = children.len();
        for (i, child) in children.iter().enumerate() {
            let at = list.child(i);
            let key = at.key("expand");
            let open = self
                .s
                .drafts
                .get(&key)
                .is_some_and(|draft| draft.text == "open");
            let caption = format!("{}. {}", i + 1, step_sentence(child));
            let menu = key.clone();
            panel = panel.child(press(self.k, &caption, key, open, move |s| {
                remember(s, &menu, if open { "" } else { "open" });
            }));
            if open {
                panel = panel.child(self.whole(&at, child, &earlier, true));
                let mut moves = row().w_full().gap(6.0).flex_wrap();
                for (name, title, to) in [
                    ("up", "Move up", i.checked_sub(1)),
                    ("down", "Move down", Some(i + 1).filter(|to| *to < last)),
                ] {
                    let Some(to) = to else { continue };
                    let rows = list.clone();
                    moves = moves.child(press(self.k, title, at.key(name), false, move |s| {
                        rows.edit(s, |rows| {
                            if let Some(rows) = rows.as_array_mut()
                                && i.max(to) < rows.len()
                            {
                                rows.swap(i, to);
                            }
                        })
                    }));
                }
                let remove = list.clone();
                panel = panel.child(moves.child(press(
                    self.k,
                    "Remove this step",
                    at.key("remove"),
                    false,
                    move |s| {
                        remove.edit(s, |rows| {
                            if let Some(rows) = rows.as_array_mut().filter(|rows| i < rows.len()) {
                                rows.remove(i);
                            }
                        });
                    },
                )));
            }
            self.learn(child, &mut earlier);
        }
        let place = site.clone();
        panel.child(self.adder(
            &list.key("add-step"),
            "Add a step",
            &earlier,
            move |s, new| {
                place.edit(s, |step| {
                    if !step[field].is_array() {
                        step[field] = json!([]);
                    }
                    if let Some(rows) = step[field].as_array_mut() {
                        rows.push(new);
                    }
                });
            },
        ))
    }

    /// The list of steps to add. A step that needs an earlier roll waits for one.
    pub(super) fn adder(
        &self,
        key: &str,
        title: &str,
        known: &Bindings,
        add: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        let name = next_result(self.proc);
        let capture = known
            .iter()
            .find(|(_, item)| item.capture.is_some())
            .map(|(id, _)| id.clone());
        let mut operations = choices(STEPS);
        operations.retain(|(op, _)| {
            compose::can_follow(op, known)
                && answers::can_follow(op, known)
                && fresh(op, &name, &self.doc, capture.as_deref()).is_some()
        });
        let known = known.clone();
        let doc = self.doc.clone();
        let joint: Vec<Value> = ["unseal", "each_answer"]
            .into_iter()
            .filter_map(|op| fresh(op, &name, &self.doc, None))
            .map(|new| self.aimed(new, &known))
            .collect();
        chooser(self.s, self.k, key, title, &operations, "", move |s, op| {
            let aimed = joint.iter().find(|new| new["op"] == op).cloned();
            if let Some(mut new) = aimed.or_else(|| fresh(op, &name, &doc, capture.as_deref())) {
                compose::follow(&mut new, &known);
                add(s, new);
            }
        })
    }

    /// What a step leaves for the ones after it, with a called procedure's results.
    pub(super) fn learn(&self, step: &Value, known: &mut Bindings) {
        if step["op"] == "unseal" {
            return self.learn_opened(step, known);
        }
        bind(step, known);
        let id = through(step, "as");
        let kind = match through(step, "op") {
            "token_draw" => "token",
            "target" if step["who"] == "everyone" => "collection",
            "target" => "entity",
            "call" => {
                let Some(callee) = self
                    .definitions("procedures")
                    .find(|row| row["id"] == step["procedure"])
                else {
                    return;
                };
                for out in callee["outputs"].as_array().into_iter().flatten() {
                    let kind = match out["type"].as_str() {
                        Some("boolean") => "boolean",
                        Some("collection") => "collection",
                        Some("number") => "number",
                        _ => continue,
                    };
                    let Some(name) = out["name"].as_str() else {
                        continue;
                    };
                    // A run with its own name keeps its results apart from another's.
                    let (id, label) = if id.is_empty() {
                        (name.to_owned(), pretty(name))
                    } else {
                        let label = format!("{} · {}", pretty(id), pretty(name));
                        (format!("{id}.{name}"), label)
                    };
                    known.insert(id, plain(label, kind));
                }
                return;
            }
            _ => return,
        };
        if !id.is_empty() {
            known.insert(id.into(), plain(pretty(id), kind));
        }
    }

    fn available(&self, of: Of, known: &Bindings) -> Vec<(String, String)> {
        let named = |group: &str| -> Vec<(String, String)> {
            self.definitions(group)
                .map(|row| match row.as_str() {
                    Some(id) => (id.to_owned(), pretty(id)),
                    None => (pid(row), label_of(row)),
                })
                .filter(|(id, _)| !id.is_empty())
                .collect()
        };
        let earlier = |kind: &str| -> Vec<(String, String)> {
            known
                .iter()
                .filter(|(_, row)| row.kind == kind)
                .map(|(id, row)| (id.clone(), format!("Earlier result · {}", row.label)))
                .collect()
        };
        match of {
            Of::Resources => named("resources"),
            Of::Personal => self
                .definitions("resources")
                .filter(|row| row["owner"] == "personal")
                .map(|row| (pid(row), label_of(row)))
                .collect(),
            Of::Tracks => named("tracks"),
            Of::Zones => named("zones"),
            Of::Cards => crate::procedure_ui::piles::card_options(&Value::Object(self.doc.clone())),
            Of::Dice => named("dice"),
            Of::Conditions => named("conditions"),
            Of::Facts => named("facts"),
            Of::Procedures => named("procedures")
                .into_iter()
                .filter(|(id, _)| *id != pid(self.proc))
                .collect(),
            Of::Results => known
                .iter()
                .filter(|(_, row)| row.capture == Some("roll"))
                .map(|(id, row)| (id.clone(), row.label.clone()))
                .collect(),
            Of::Tokens => earlier("token"),
            Of::Faces => earlier("face"),
            Of::Lists => named("zones")
                .into_iter()
                .map(|(id, label)| (format!("zone.{id}"), format!("Pile · {label}")))
                .chain(earlier("collection"))
                .collect(),
        }
    }

    fn entry(&self, site: &Site, step: &Value, row: &'static Entry, known: &Bindings) -> El {
        let Entry { key, label, input } = row;
        let (key, input) = (*key, *input);
        let now = &step[key];
        let at = site.key(key);
        let place = site.clone();
        let put = move |s: &mut Studio, value: Value| place.put(s, key, value);
        match input {
            Whole(low, high, start) => pickers::number(
                self.k,
                self.s,
                &at,
                label,
                now.as_i64().unwrap_or(start),
                low..=high,
                move |s, n| put(s, json!(n)),
            ),
            Maybe(low, high) => pickers::number_opt(
                self.k,
                self.s,
                &at,
                label,
                now.as_i64(),
                low..=high,
                true,
                move |s, n| put(s, n.map_or(Value::Null, |n| json!(n))),
            ),
            Rule => {
                if now.is_null() {
                    return press(
                        self.k,
                        &format!("Add a rule: {}", label.to_lowercase()),
                        at,
                        false,
                        move |s| put(s, literal("boolean", 0)),
                    );
                }
                column()
                    .child(self.expression(site, key, label, now, known, "boolean", 0))
                    .child(press(
                        self.k,
                        &format!("Remove the rule: {}", label.to_lowercase()),
                        at,
                        false,
                        move |s| put(s, Value::Null),
                    ))
            }
            Pick(of) => self.pick(&at, label, of, now.as_str().unwrap_or(""), known, None, put),
            PickOr(of, none) => {
                // A loop stores what it walks as a reference.
                let refer = matches!(of, Of::Lists | Of::Faces);
                let current = if refer { &now["ref"] } else { now };
                self.pick(
                    &at,
                    label,
                    of,
                    current.as_str().unwrap_or(""),
                    known,
                    Some(none),
                    move |s, id| {
                        put(
                            s,
                            if refer && !id.is_null() {
                                json!({"ref": id})
                            } else {
                                id
                            },
                        )
                    },
                )
            }
            Refer(of) => self.pick(
                &at,
                label,
                of,
                now["ref"].as_str().unwrap_or(""),
                known,
                None,
                move |s, id| put(s, json!({"ref": id})),
            ),
            One(options) | First(options) => chooser(
                self.s,
                self.k,
                &at,
                label,
                &choices(options),
                now.as_str().unwrap_or(match input {
                    First(options) => options[0].0,
                    _ => "",
                }),
                move |s, id| put(s, json!(id)),
            ),
            Flag(unset) => {
                let on = now.as_bool().unwrap_or(unset);
                pickers::switch(self.k, label, &at, on, move |s| {
                    // Leave out a field that says what its absence says.
                    put(s, if on == unset { json!(!on) } else { Value::Null })
                })
            }
            Words => self.words(&at, label, now.as_str().unwrap_or(""), move |s, words| {
                put(
                    s,
                    if words.is_empty() {
                        Value::Null
                    } else {
                        json!(words)
                    },
                )
            }),
            Name => self.words(&at, label, now.as_str().unwrap_or(""), move |s, words| {
                put(s, json!(short(&words)))
            }),
            Mark => {
                let current = now.as_str().unwrap_or("").to_owned();
                let choose = put.clone();
                let marks = self.own_marks();
                let none = marks.is_empty();
                let mut panel = column();
                if !marks.is_empty() {
                    panel = panel.child(chooser(
                        self.s,
                        self.k,
                        &at,
                        label,
                        &marks,
                        &current,
                        move |s, id| choose(s, json!(id)),
                    ));
                }
                panel.child(self.words(
                    &site.key(&format!("{key}-name")),
                    if none { label } else { "Or name a new mark" },
                    &current,
                    move |s, words| put(s, json!(short(&words))),
                ))
            }
            Special => self.special(site, step, key, label, known),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pick(
        &self,
        at: &str,
        label: &str,
        of: Of,
        current: &str,
        known: &Bindings,
        none: Option<&str>,
        put: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        let mut options = self.available(of, known);
        let empty = options.is_empty();
        if let Some(none) = none {
            options.insert(0, (String::new(), none.to_owned()));
        }
        let panel = column().child(chooser(
            self.s,
            self.k,
            at,
            label,
            &options,
            current,
            move |s, id| {
                put(
                    s,
                    if id.is_empty() {
                        Value::Null
                    } else {
                        json!(id)
                    },
                )
            },
        ));
        if !empty || none.is_some() {
            return panel;
        }
        panel.child(shell::prose(
            self.k,
            match of {
                Of::Resources | Of::Personal => {
                    "Add a resource on the Tracks tab, then choose it here."
                }
                Of::Tracks => "Add a track on the Tracks tab, then choose it here.",
                Of::Zones | Of::Lists => "Add a pile on the Cards tab, then choose it here.",
                Of::Cards => "Add a card on the Cards tab, then choose it here.",
                Of::Dice => "Add a die on the Dice tab, then choose it here.",
                Of::Conditions => "Press New condition, then choose it here.",
                Of::Procedures => "Add another procedure, then choose it here.",
                Of::Facts => "Add a fact on the Tracks tab, then choose it here.",
                Of::Results => "Add a roll earlier in this path.",
                Of::Tokens => "Draw a token earlier in this path.",
                Of::Faces => "Ask for a face of their own dice earlier in this path.",
            },
        ))
    }

    /// One line of words, showing what is saved until the author types over it.
    pub(super) fn words(
        &self,
        key: &str,
        label: &str,
        saved: &str,
        put: impl Fn(&mut Studio, String) + 'static,
    ) -> El {
        let initial = rune::TextEdit::new(saved.to_owned());
        let draft = self.s.drafts.get(key).unwrap_or(&initial);
        let (saved, edit_key, commit_key) = (saved.to_owned(), key.to_owned(), key.to_owned());
        rune_kit::Field::new()
            .label(label)
            .control(
                rune_kit::TextInput::new(draft)
                    .label(label)
                    .width(None)
                    .on_edit(move |s: &mut Studio| {
                        if !s.drafts.contains_key(&edit_key) {
                            s.drafts
                                .insert(edit_key.clone(), rune::TextEdit::new(saved.clone()));
                        }
                        s.draft_mut(&edit_key)
                    })
                    .on_change(move |s: &mut Studio, _| {
                        let words = s
                            .drafts
                            .get(&commit_key)
                            .map(|edit| edit.text.trim().to_string())
                            .unwrap_or_default();
                        put(s, words);
                    })
                    .build(self.k)
                    .key(key.to_string()),
            )
            .build(self.k)
    }

    /// The fields with a shape of their own.
    fn special(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        let at = site.key(key);
        let now = &step[key];
        let place = site.clone();
        let put = move |s: &mut Studio, value: Value| place.put(s, key, value);
        match (through(step, "op"), key) {
            ("gather" | "select" | "recheck" | "contest" | "grade", _) => {
                self.composing(site, step, key, label, known)
            }
            ("spin", _) => self.parts(site, step, label, known),
            ("pay" | "pot", _) => self.paying(site, step, key, label, known),
            ("respond" | "affect", _) => self.answering(site, step, key, label, known),
            ("roll", "modifiers") => self.modifiers(site, now, known),
            ("reroll", "picked") => {
                let mut picks = choices(&[("", "The player does not pick")]);
                picks.extend(compose::dice_picks(known));
                let now = now.as_str().unwrap_or("");
                chooser(self.s, self.k, &at, label, &picks, now, move |s, pick| {
                    let pick = Some(pick).filter(|pick| !pick.is_empty());
                    put(s, pick.map_or(Value::Null, |pick| json!(pick)));
                })
            }
            ("reroll", "indices") => {
                let shown = now
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64)
                    .map(|n| (n + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                self.words(
                    &at,
                    "Or name the dice, such as 1, 3",
                    &shown,
                    move |s, words| {
                        let dice: Vec<u64> = words
                            .split(|c: char| !c.is_ascii_digit())
                            .filter_map(|n| n.parse::<u64>().ok()?.checked_sub(1))
                            .collect();
                        put(
                            s,
                            if dice.is_empty() {
                                Value::Null
                            } else {
                                json!(dice)
                            },
                        )
                    },
                )
            }
            ("condition", "id") => self.condition(site, now.as_str().unwrap_or(""), known),
            ("condition", "target") => {
                self.permitted(site, step, known, "conditions", "id", "condition")
            }
            ("advance", "target") => self.permitted(site, step, known, "tracks", "track", "track"),
            ("condition" | "effect", "duration") => {
                self.lasting(site, now, through(step, "op") == "condition")
            }
            ("effect", "on_expire") => {
                let clock = now["clock"].as_str().unwrap_or("").to_owned();
                let advance = now["advance"].as_i64().unwrap_or(1);
                let set = put.clone();
                let mut panel = column().child(self.pick(
                    &at,
                    label,
                    Of::Tracks,
                    &clock,
                    known,
                    Some("Nothing more happens"),
                    move |s, id| {
                        set(
                            s,
                            if id.is_null() {
                                id
                            } else {
                                json!({"clock": id, "advance": advance})
                            },
                        )
                    },
                ));
                if !clock.is_empty() {
                    panel = panel.child(pickers::number(
                        self.k,
                        self.s,
                        &site.key("on_expire-advance"),
                        "Advance that track by",
                        advance,
                        -999..=999,
                        move |s, n| put(s, json!({"clock": clock, "advance": n})),
                    ));
                }
                panel
            }
            ("choice", "participant") => self.who_is_asked(site, step, known),
            ("choice", "options") => self.answers(site, step, known),
            ("pool", "gives") => self.gives(site, now),
            ("call", "inputs") => self.passed(site, step, known),
            ("repeat", "steps") => {
                let mut inside = known.clone();
                if let Some(id) = step["as"].as_str().filter(|_| !step["over"].is_null()) {
                    inside.insert(id.into(), plain(pretty(id), "entity"));
                }
                self.list(site, step, "steps", label, &inside)
            }
            ("cancel", "refund") => {
                let chosen: Vec<String> = now
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|row| row.as_str().map(str::to_owned))
                    .collect();
                let current = chosen.clone();
                column().key(at.clone()).child(pickers::choice_chips(
                    self.k,
                    label,
                    &at,
                    &choices(&[
                        ("cost", "The action's cost"),
                        ("staged", "Changes made by its steps"),
                        ("effect", "Changes made by lasting effects"),
                    ]),
                    &chosen,
                    move |s, id| {
                        let mut next = current.clone();
                        match next.iter().position(|row| row == id) {
                            Some(index) => {
                                next.remove(index);
                            }
                            None => next.push(id.to_owned()),
                        }
                        put(s, json!(next));
                    },
                ))
            }
            ("place" | "amend", "icons") => {
                let doc = Value::Object(self.doc.clone());
                let icons = crate::procedure_ui::piles::icon_options(&doc);
                if icons.is_empty() {
                    return shell::prose(
                        self.k,
                        "Add a symbol on the Cards tab to change what this card shows.",
                    )
                    .key(at);
                }
                let mut panel = column().key(at).child(shell::kicker(self.k, label));
                for (icon, name) in icons {
                    let put = put.clone();
                    let current = now.clone();
                    panel = panel.child(pickers::number_opt(
                        self.k,
                        self.s,
                        &site.key(&format!("icons-{icon}")),
                        &name,
                        now[&icon].as_i64(),
                        0..=99,
                        true,
                        move |s, n| {
                            let mut row = current.as_object().cloned().unwrap_or_default();
                            match n {
                                Some(n) => row.insert(icon.clone(), json!(n)),
                                None => row.remove(&icon),
                            };
                            put(
                                s,
                                if row.is_empty() {
                                    Value::Null
                                } else {
                                    Value::Object(row)
                                },
                            )
                        },
                    ));
                }
                panel
            }
            ("board", "do") => self.on_board(site, step, known),
            ("turn", "do") => self.turn_does(site, step, label),
            ("climb" | "lay" | "register" | "refill" | "slide", "of") => {
                self.played_in(site, step, label)
            }
            ("attach", "cards") => self.picked_cards(site, step, label, known),
            ("attach", "onto") => self.put_with(site, step, label, known),
            ("attach", "how") => self.put_how(site, step, label),
            ("attach", "side") => self.put_side(site, step, label),
            ("climb" | "lay" | "perform", "cards") => self.picked_cards(site, step, label, known),
            ("lay", "onto") => self.onto(site, step, label, known),
            ("slide", "card") => self.slid_card(site, step, label, known),
            ("slide", "at" | "by") | ("pull", "count") => {
                self.how_many(site, step, key, label, known)
            }
            ("pull", "more" | "stop") | ("prove", "rank") => self.card_mark(site, step, key, label),
            ("prove", "groups") => self.ranked_shapes(site, step, label),
            ("shift", "card") => self.moved_card(site, step, label, known),
            ("shift", "to") => self.moved_to(site, step, label, known),
            ("send", "cards") => self.sent_cards(site, step, label, known),
            ("send", "seat") => self.sent_to(site, step, label, known),
            ("send", "beside") => self.beside(site, step, label, known),
            ("turn" | "seat", "target") => self.turn_of(site, step, label, known),
            ("seat", "do") => self.seat_does(site, step, label),
            ("unseal" | "each_answer", "asked") => self.whose_answers(site, step, label, known),
            ("unseal", "whose") => self.opens(site, step, label),
            ("each_answer", "order") => self.answer_order(site, step, label, known),
            ("each_answer", "steps") => self.for_each_answer(site, step, label, known),
            ("trick", "trick") => self.trick_played(site, step, label),
            ("trick", "card") => self.trick_card(site, step, label, known),
            ("token_transfer", "to") | ("unlock", "target") => {
                let mut people = character_seats(self.s);
                people.insert(0, (String::new(), "The acting character".into()));
                chooser(
                    self.s,
                    self.k,
                    &at,
                    label,
                    &people,
                    now.as_str().unwrap_or(""),
                    move |s, id| {
                        put(
                            s,
                            if id.is_empty() {
                                Value::Null
                            } else {
                                json!(id)
                            },
                        )
                    },
                )
            }
            ("emit", "payload") => {
                let place = site.clone();
                self.pick(
                    &at,
                    label,
                    Of::Facts,
                    now["fact"].as_str().unwrap_or(""),
                    known,
                    Some("Only announce an event"),
                    move |s, id| {
                        place.edit(s, |step| {
                            if id.is_null() {
                                step.as_object_mut().map(|row| row.remove("payload"));
                            } else {
                                // A table teaches a fact only through this event.
                                step["event"] = json!("learn");
                                step["for"] = json!("scenario");
                                step["payload"] = json!({"fact": id});
                            }
                        })
                    },
                )
            }
            ("emit", "for") => chooser(
                self.s,
                self.k,
                &at,
                label,
                &choices(&[
                    ("narrative", "The story"),
                    ("table", "The table"),
                    ("world", "The world"),
                    ("scenario", "The scenario"),
                ]),
                now.as_str().unwrap_or("narrative"),
                move |s, id| put(s, json!(id)),
            ),
            _ => shell::prose(self.k, label),
        }
    }

    /// Choose, rename or start a condition without leaving the step.
    fn condition(&self, site: &Site, id: &str, known: &Bindings) -> El {
        let place = site.clone();
        let mut panel = column();
        if self.definitions("conditions").next().is_some() {
            panel = panel.child(self.pick(
                &site.key("id"),
                "Condition",
                Of::Conditions,
                id,
                known,
                None,
                move |s, id| place.put(s, "id", id),
            ));
        }
        if let Some(row) = self.definitions("conditions").find(|row| pid(row) == id) {
            let (place, id) = (site.clone(), id.to_owned());
            panel = panel.child(self.words(
                &site.key(&format!("{id}-name")),
                "Condition name",
                &label_of(row),
                move |s, words| {
                    place.book(s, |doc| {
                        if let Some(row) = doc
                            .get_mut("conditions")
                            .and_then(Value::as_array_mut)
                            .and_then(|rows| rows.iter_mut().find(|row| pid(row) == id))
                        {
                            row["label"] = json!(words);
                        }
                    })
                },
            ));
        }
        let place = site.clone();
        let used: BTreeSet<String> = self.definitions("conditions").map(pid).collect();
        let new = (1..)
            .map(|n| format!("condition-{n}"))
            .find(|id| !used.contains(id))
            .unwrap_or_default();
        panel.child(press(
            self.k,
            "New condition",
            site.key("new-condition"),
            false,
            move |s| {
                place.book(s, |doc| {
                    let rows = doc.entry("conditions").or_insert_with(|| json!([]));
                    if let Some(rows) = rows.as_array_mut() {
                        rows.push(json!({"id": new, "label": "New condition"}));
                    }
                });
                place.put(s, "id", json!(new));
            },
        ))
    }

    /// Self or another character, with the permission that a shared change needs.
    #[allow(clippy::too_many_arguments)]
    fn permitted(
        &self,
        site: &Site,
        step: &Value,
        known: &Bindings,
        group: &'static str,
        field: &str,
        noun: &str,
    ) -> El {
        let id = through(step, field).to_owned();
        let row = self.definitions(group).find(|row| pid(row) == id);
        let allowed = row.is_some_and(|row| row["other_write"] == true);
        // A track the whole table shares has no other owner to choose.
        let own = group == "conditions" || row.is_some_and(|row| row["owner"] == "personal");
        let held = Self::target_key(step);
        let other = held == "other";
        let mut targets = choices(&[("self", "The acting character")]);
        if (allowed && own) || other {
            targets.push(("other".into(), "The selected other character".into()));
        }
        if (allowed && own) || held != "self" {
            targets.extend(self.answerers(known));
        }
        let (place, write) = (site.clone(), self.target_node(known));
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("target"),
            &format!("Whose {noun}"),
            &targets,
            &held,
            move |s, pick| place.put(s, "target", write(pick)),
        ));
        if row.is_none() || !own {
            return panel;
        }
        let root = site.clone();
        panel = panel.child(pickers::switch(
            self.k,
            &format!("Other characters can change this {noun}"),
            &site.key("permit"),
            allowed,
            move |s| {
                root.book(s, |doc| {
                    if let Some(row) = doc
                        .get_mut(group)
                        .and_then(Value::as_array_mut)
                        .and_then(|rows| rows.iter_mut().find(|row| pid(row) == id))
                    {
                        row["other_write"] = json!(!allowed);
                    }
                })
            },
        ));
        panel.child(shell::prose(
            self.k,
            &format!("That permission applies to this {noun} in every procedure."),
        ))
    }

    fn lasting(&self, site: &Site, now: &Value, condition: bool) -> El {
        let unit = ["turns", "rounds"]
            .into_iter()
            .find(|unit| now[*unit].is_i64())
            .unwrap_or("");
        let mut units = choices(&[("", "Until something removes it")]);
        if condition {
            units.push(("turns".into(), "A number of turns".into()));
        }
        units.push(("rounds".into(), "A number of rounds".into()));
        let place = site.clone();
        let length = now[unit].as_i64().unwrap_or(1);
        let panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("duration"),
            "How long it lasts",
            &units,
            unit,
            move |s, unit| {
                place.put(
                    s,
                    "duration",
                    if unit.is_empty() {
                        Value::Null
                    } else {
                        json!({(unit): length})
                    },
                )
            },
        ));
        if unit.is_empty() {
            return panel;
        }
        let place = site.clone();
        panel.child(pickers::number(
            self.k,
            self.s,
            &site.key("duration-length"),
            if unit == "turns" { "Turns" } else { "Rounds" },
            length,
            1..=9999,
            move |s, n| place.put(s, "duration", json!({(unit): n})),
        ))
    }

    fn modifiers(&self, site: &Site, now: &Value, known: &Bindings) -> El {
        let list = site.child("modifiers");
        let mut panel = column().child(shell::kicker(self.k, "Bonuses and penalties"));
        for (i, modifier) in now.as_array().into_iter().flatten().enumerate() {
            let at = list.child(i);
            let place = at.clone();
            panel = panel
                .child(self.words(
                    &at.key("label"),
                    "Bonus name",
                    through(modifier, "label"),
                    move |s, words| place.put(s, "label", json!(words)),
                ))
                .child(self.expression(
                    &at,
                    "value",
                    "Add to the total",
                    &modifier["value"],
                    known,
                    "number",
                    0,
                ));
            let rows = list.clone();
            panel = panel.child(press(
                self.k,
                "Remove this bonus",
                at.key("remove"),
                false,
                move |s| rows.drop_row(s, i),
            ));
        }
        let place = site.clone();
        panel.child(press(
            self.k,
            "Add a bonus or penalty",
            site.key("modifiers"),
            false,
            move |s| {
                place.push(
                    s,
                    "modifiers",
                    json!({"label": "Bonus", "value": literal("number", 1)}),
                )
            },
        ))
    }

    fn answers(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let list = site.child("options");
        let kind = step["type"].as_str().unwrap_or("boolean").to_owned();
        if step["sealed"]["amount"].is_object() {
            // The limits above say what a player can give.
            return column().key(site.key("options"));
        }
        let mut panel = column().child(shell::kicker(self.k, "Answers"));
        if step["participant"] == "gm" {
            return panel.key(site.key("options")).child(shell::prose(
                self.k,
                "The GM answers with a number between the lowest and highest you set.",
            ));
        }
        let options = step["options"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if !super::joint::shares(step) {
            let place = site.clone();
            let pile = self.definitions("zones").next().map(pid);
            let pile = pile.unwrap_or_default();
            panel = panel.child(chooser(
                self.s,
                self.k,
                &site.key("gives"),
                "Each answer gives",
                &choices(ANSWERS),
                &kind,
                move |s, next| {
                    place.edit(s, |step| {
                        if let Some(step) = step.as_object_mut() {
                            answer_with(step, next, &pile);
                        }
                    })
                },
            ));
        }
        if kind == "text" {
            let place = site.clone();
            return panel.child(pickers::number(
                self.k,
                self.s,
                &site.key("write"),
                "Longest answer, in letters",
                step["write"].as_i64().unwrap_or(200),
                1..=MOST_WORDS,
                move |s, n| place.put(s, "write", json!(n)),
            ));
        }
        for (i, option) in options.iter().enumerate() {
            let at = list.child(i);
            let place = at.clone();
            if kind == "card" && !option["each"].is_null() {
                panel = panel.child(chooser(
                    self.s,
                    self.k,
                    &at.key("each"),
                    "Any card in",
                    &self.card_sources(),
                    option["each"].as_str().unwrap_or(""),
                    move |s, id| place.put(s, "each", json!(id)),
                ));
            } else if kind == "entity" && !option["each"].is_null() {
                panel = panel.child(self.goes_to(&at, option, known));
            } else if kind == "face" && !option["each"].is_null() {
                panel = panel.child(self.shows(&at, option));
            }
            let place = at.clone();
            if kind == "number" {
                panel = panel.child(self.from_table(&at, option));
            }
            if !option["each"].is_null() {
                panel = panel.child(self.offered(&at, step, option, known));
                if options.len() > 1 {
                    panel = panel.child(self.drop_answer(&at, &list, i));
                }
                continue;
            }
            panel = panel.child(self.words(
                &at.key("label"),
                &format!("Answer {}", i + 1),
                option["label"].as_str().or(option.as_str()).unwrap_or(""),
                move |s, words| place.put(s, "label", json!(words)),
            ));
            let place = at.clone();
            if kind == "boolean" {
                let on = option["value"] == true;
                panel = panel.child(pickers::switch(
                    self.k,
                    "This answer means yes",
                    &at.key("value"),
                    on,
                    move |s| place.put(s, "value", json!(!on)),
                ));
            } else if kind == "number" && option["value"].is_object() {
                let (value, was) = (&option["value"], option["value"]["lit"].as_i64());
                panel = panel
                    .child(self.expression(
                        &at,
                        "value",
                        "Number it gives",
                        value,
                        known,
                        "number",
                        0,
                    ))
                    .child(press(
                        self.k,
                        "Give a fixed number instead",
                        at.key("fixed"),
                        false,
                        move |s| place.put(s, "value", json!(was.unwrap_or(0))),
                    ));
            } else if kind == "number" {
                let (own, n) = (at.clone(), option["value"].as_i64().unwrap_or(0));
                panel = panel.child(press(
                    self.k,
                    "Give a number the character has",
                    at.key("worked"),
                    false,
                    move |s| own.put(s, "value", literal("number", n)),
                ));
                panel = panel.child(pickers::number(
                    self.k,
                    self.s,
                    &at.key("value"),
                    "Number it gives",
                    option["value"].as_i64().unwrap_or(0),
                    -9999..=9999,
                    move |s, n| place.put(s, "value", json!(n)),
                ));
            }
            panel = panel.child(self.offered(&at, step, option, known));
            if options.len() > 1 {
                panel = panel.child(self.drop_answer(&at, &list, i));
            }
        }
        let used: BTreeSet<&str> = options
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        let id = (1..)
            .map(|n| format!("answer-{n}"))
            .find(|id| !used.contains(id.as_str()))
            .unwrap_or_default();
        // One list of a character's own dice covers them all.
        if kind == "face" || kind == "entity" {
            return panel.key(site.key("options"));
        }
        let place = site.clone();
        let words = if kind == "card" {
            "Add another pile"
        } else {
            "Add an answer"
        };
        let pile = options.first().map(|row| row["each"].clone());
        panel.child(press(self.k, words, site.key("options"), false, move |s| {
            let mut new = json!({"id": id, "label": "Another answer"});
            match kind.as_str() {
                "card" => new = json!({"id": id, "each": pile}),
                "boolean" => new["value"] = json!(false),
                "number" => new["value"] = json!(0),
                _ => {}
            }
            place.push(s, "options", new)
        }))
    }

    /// Which faces of their own dice a player may choose.
    fn shows(&self, at: &Site, option: &Value) -> El {
        let marks = self.own_marks();
        let now = string_list(&option["shows"]);
        let (place, held) = (at.clone(), now.clone());
        column()
            .child(pickers::choice_chips(
                self.k,
                "Only faces showing",
                &at.key("shows"),
                &marks,
                &now,
                move |s, id| {
                    let mut next = held.clone();
                    match next.iter().position(|row| row == id) {
                        Some(index) => {
                            next.remove(index);
                        }
                        None => next.push(id.to_owned()),
                    }
                    let none = next.is_empty();
                    place.put(s, "shows", if none { Value::Null } else { json!(next) })
                },
            ))
            .child(shell::prose(
                self.k,
                "With no mark chosen, the player sees every face that has room for one more.",
            ))
    }

    /// The marks on the book's dice, and on the dice players make for themselves.
    fn own_marks(&self) -> Vec<(String, String)> {
        let mut found = marks(&self.doc);
        let book = self.s.book.as_deref();
        let book = self
            .s
            .books
            .iter()
            .find(|row| Some(row.id.as_str()) == book);
        for name in book
            .map(|row| sheet_marks(&row.creation))
            .unwrap_or_default()
        {
            if !found.iter().any(|(id, _)| *id == name) {
                found.push((name.clone(), name));
            }
        }
        found
    }

    /// Where each mark the dice show is counted.
    fn gives(&self, site: &Site, now: &Value) -> El {
        let mut panel = column()
            .key(site.key("gives"))
            .child(shell::kicker(self.k, "What the dice add to"));
        let marks = self.own_marks();
        if marks.is_empty() {
            return panel.child(shell::prose(
                self.k,
                "Give the characters dice with marks on them, then say what each mark sets.",
            ));
        }
        for (mark, name) in marks {
            let (place, current) = (site.clone(), now.clone());
            let id = mark.clone();
            panel = panel.child(self.pick(
                &site.key(&format!("gives-{mark}")),
                &format!("{name} sets"),
                Of::Personal,
                now[&mark].as_str().unwrap_or(""),
                &Bindings::new(),
                Some("Nothing, only the pool"),
                move |s, to| {
                    let mut row = current.as_object().cloned().unwrap_or_default();
                    row.remove(&id);
                    if !to.is_null() {
                        row.insert(id.clone(), to);
                    }
                    let none = row.is_empty();
                    place.put(
                        s,
                        "gives",
                        if none {
                            Value::Null
                        } else {
                            Value::Object(row)
                        },
                    )
                },
            ));
        }
        panel
    }

    fn drop_answer(&self, at: &Site, list: &Site, i: usize) -> El {
        let rows = list.clone();
        let words = format!("Remove answer {}", i + 1);
        press(self.k, &words, at.key("remove"), false, move |s| {
            rows.drop_row(s, i)
        })
    }

    /// When an answer is offered. Players who answer together all see the same ones.
    fn offered(&self, at: &Site, step: &Value, option: &Value, known: &Bindings) -> El {
        let mut panel = column();
        if super::joint::shares(step) {
            return panel;
        }
        let (now, place) = (&option["when"], at.clone());
        let (words, rule) = if now.is_null() {
            ("Offer this answer only when…", literal("boolean", 1))
        } else {
            let label = "Offered only when";
            panel = panel.child(self.expression(at, "when", label, now, known, "boolean", 0));
            ("Always offer this answer", Value::Null)
        };
        panel.child(press(self.k, words, at.key("offered"), false, move |s| {
            place.put(s, "when", rule.clone())
        }))
    }

    /// One answer for every name the sheet has a number for, such as each skill.
    fn from_table(&self, at: &Site, option: &Value) -> El {
        let tables: Vec<(String, String)> = (self.definitions("resources"))
            .filter(|row| row["each"] == true)
            .map(|row| (pid(row), format!("Any of {}", label_of(row))))
            .collect();
        if tables.is_empty() && option["each"].is_null() {
            return column();
        }
        let mut rows = choices(&[("", "One answer")]);
        rows.extend(tables);
        let (place, id) = (at.clone(), option["id"].clone());
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &at.key("each"),
            "Offers",
            &rows,
            option["each"].as_str().unwrap_or(""),
            move |s, table| {
                let next = if table.is_empty() {
                    json!({"id": id, "label": "Another answer", "value": 0})
                } else {
                    json!({"id": id, "each": table})
                };
                place.edit(s, |row| *row = next);
            },
        ));
        if !option["each"].is_null() {
            let place = at.clone();
            panel = panel.child(pickers::number(
                self.k,
                self.s,
                &at.key("at-least"),
                "Leave out numbers below",
                option["at_least"].as_i64().unwrap_or(1),
                -9999..=9999,
                move |s, n| place.put(s, "at_least", json!(n)),
            ));
            let place = at.clone();
            let only = option["only"].as_str().unwrap_or("");
            panel = panel.child(self.words(
                &at.key("only"),
                "Only these, such as Climb or Swim",
                only,
                move |s, words| {
                    let words = words.trim();
                    place.put(
                        s,
                        "only",
                        if words.is_empty() {
                            Value::Null
                        } else {
                            json!(words)
                        },
                    )
                },
            ));
        }
        panel
    }

    /// The values a call hands over: one for each input the other procedure asks for.
    fn passed(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let mut panel = column()
            .key(site.key("inputs"))
            .child(shell::kicker(self.k, "Values to pass in"));
        let callee = self
            .definitions("procedures")
            .find(|row| row["id"] == step["procedure"]);
        let inputs: Vec<&Value> = callee
            .and_then(|row| row["inputs"].as_array())
            .into_iter()
            .flatten()
            .filter(|input| input["source"].is_null())
            .collect();
        if inputs.is_empty() {
            return panel.child(shell::prose(
                self.k,
                if callee.is_some() {
                    "This procedure needs no values from here."
                } else {
                    "Choose the procedure to run first."
                },
            ));
        }
        let list = site.child("inputs");
        for input in inputs {
            let Some(name) = input["name"].as_str() else {
                continue;
            };
            let kind = if input["type"] == "boolean" {
                "boolean"
            } else {
                "number"
            };
            let node = &step["inputs"][name];
            let at = list.child(name);
            if node.is_null() {
                let (place, name) = (site.clone(), name.to_owned());
                panel = panel.child(press(
                    self.k,
                    &format!("Set {}", label_of(input)),
                    at.key("set"),
                    false,
                    move |s| {
                        place.edit(s, |step| {
                            if !step["inputs"].is_object() {
                                step["inputs"] = json!({});
                            }
                            step["inputs"][name.as_str()] = literal(kind, 1);
                        })
                    },
                ));
            } else {
                panel = panel.child(self.expr(&at, node, &label_of(input), known, kind, 1, None));
            }
        }
        panel
    }
}

fn plain(label: String, kind: &'static str) -> Binding {
    Binding {
        label,
        kind,
        capture: None,
    }
}

impl Site {
    /// Set one field, or leave it out when there is nothing to say.
    pub(super) fn put(&self, s: &mut Studio, field: &str, value: Value) {
        self.edit(s, |node| {
            if let Some(row) = node.as_object_mut() {
                if value.is_null() {
                    row.remove(field);
                } else {
                    row.insert(field.into(), value);
                }
            }
        });
    }

    pub(super) fn push(&self, s: &mut Studio, field: &str, value: Value) {
        self.edit(s, |node| {
            if !node[field].is_array() {
                node[field] = json!([]);
            }
            if let Some(rows) = node[field].as_array_mut() {
                rows.push(value);
            }
        });
    }

    pub(super) fn drop_row(&self, s: &mut Studio, index: usize) {
        self.edit(s, |rows| {
            if let Some(rows) = rows.as_array_mut().filter(|rows| index < rows.len()) {
                rows.remove(index);
            }
        });
        // What was typed belongs to the row that moved up, not to this place.
        let typed = format!("{}{}/", self.prefix, self.path);
        s.drafts.retain(|key, _| !key.starts_with(&typed));
    }

    fn book(&self, s: &mut Studio, edit: impl FnOnce(&mut serde_json::Map<String, Value>)) {
        if !s.book_editable() || open_id(s) != self.procedure {
            return;
        }
        let mut doc = document_map(s);
        snapshot(s);
        edit(&mut doc);
        save_document(s, doc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enedi_core::procedure_diagnose::{OPS, step_keys};

    /// Fields drawn by hand, in the other step editors, and what draws them.
    fn drawn_elsewhere(op: &str) -> &'static [&'static str] {
        match op {
            "roll" => &[
                "label",
                "as",
                "count",
                "sides",
                "mode",
                "instrument",
                "cancel_ones",
                "botch",
                "success_at",
                "against",
                "keep",
                "keep_n",
            ],
            "read" => &["as", "label", "roll", "reading", "at"],
            "compare" => &["as", "label", "left", "right", "lower_wins"],
            "set" => &["as", "label", "name", "value", "type"],
            "adjust" => &["resource", "by", "amount", "set", "target"],
            "advance" => &["track", "amount"],
            "choice" => &[
                "type",
                "write",
                "participants",
                "prompt",
                "external",
                "ask",
                "sealed",
            ],
            "unseal" => &["next"],
            "each_answer" => &["low_first", "rounds"],
            "wait" => &["kind", "procedure", "optional"],
            "call" => &["procedure"],
            "branch" => &["when", "then", "else"],
            "draw" => &["from", "to", "count", "reshuffle_from"],
            "shuffle" => &["zone", "into"],
            "move" => &["card", "from", "to"],
            "place" => &["card", "new", "zone", "text", "cites", "keep_cites", "gap"],
            "amend" => &["card", "text", "cites", "keep_cites", "gap"],
            "reveal" | "search" => &["card", "zone"],
            "board" => &[
                "board", "piece", "points", "spaces", "exact", "optional", "crossing", "open",
                "whose", "from", "to", "into", "all", "toward", "over", "capture", "tile",
                "beside", "hidden", "area", "sees", "way", "trail",
            ],
            "turn" => &["kind", "amount", "phase"],
            "seat" => &["team", "role"],
            _ => &[],
        }
    }

    /// Fields an author has no use for, each with the reason.
    fn left_out(op: &str, key: &str) -> Option<&'static str> {
        match (op, key) {
            (_, "op") => Some("the step itself"),
            (_, "version") => Some("a note an importer leaves"),
            ("roll", "family" | "call" | "with") => Some("one family's roll, only in older books"),
            ("roll", "difficulty" | "marginal_at" | "complete_at" | "exceptional_at" | "extra") => {
                Some("one family's roll, only in older books")
            }
            ("effect", "owner") => Some("a table refuses an effect on anyone else"),
            (_, "as") if !names_a_result(op) => Some("this step leaves no result"),
            (_, "visibility") => Some("this step leaves no result"),
            (_, "scope" | "lifetime") if op != "set" => Some("only a stored value is kept"),
            _ => None,
        }
    }

    fn names_a_result(op: &str) -> bool {
        matches!(
            op,
            "roll"
                | "read"
                | "compare"
                | "set"
                | "choice"
                | "board"
                | "repeat"
                | "unseal"
                | "each_answer"
                | "reroll"
                | "target"
                | "token_draw"
                | "trick"
                | "climb"
                | "gather"
                | "select"
                | "contest"
                | "grade"
                | "spin"
                | "slide"
                | "pull"
                | "prove"
                | "pay"
        )
    }

    #[test]
    fn an_author_can_add_every_step_and_reach_every_field() {
        let mut offered: Vec<&str> = STEPS.iter().map(|(op, _)| *op).collect();
        let mut known: Vec<&str> = OPS.to_vec();
        offered.sort_unstable();
        known.sort_unstable();
        assert_eq!(offered, known, "every step the rules run can be added");
        let mut missing = vec![];
        for op in OPS {
            let here: BTreeSet<&str> = entries(op)
                .iter()
                .chain(nested_entries(op))
                .map(|row| row.key)
                .chain(common(op).into_iter().map(|row| row.key))
                .chain(drawn_elsewhere(op).iter().copied())
                .collect();
            let keys = step_keys(op);
            for key in &keys {
                if !here.contains(key) && left_out(op, key).is_none() {
                    missing.push(format!("{op}.{key}"));
                }
            }
            for key in here {
                assert!(
                    keys.contains(&key),
                    "{op}.{key} is not a field the rules read"
                );
            }
        }
        assert!(missing.is_empty(), "no control for {}", missing.join(", "));
    }

    #[test]
    fn a_new_step_carries_only_fields_the_rules_read() {
        let doc = json!({
            "resources": [{"id": "grit", "owner": "personal"}], "tracks": [{"id": "tide"}],
            "zones": [{"id": "deck"}, {"id": "hand"}], "cards": ["one", "two"],
            "conditions": [{"id": "wet"}], "facts": [{"id": "word"}],
            "dice": [{"id": "bone", "cap": 3, "faces": [{"Tide": 1}, {}]}],
        });
        for op in OPS {
            let step = fresh(op, "result_1", doc.as_object().unwrap(), Some("roll_1")).expect(op);
            assert_eq!(step["op"], *op);
            for key in step.as_object().unwrap().keys() {
                assert!(step_keys(op).contains(&key.as_str()), "{op}.{key}");
            }
        }
    }
}
