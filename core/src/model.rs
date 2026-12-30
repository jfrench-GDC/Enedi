//! Saved authoring format. No implicit Dicebound fields or synthetic resource IDs.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! record {
    ($(#[$attr:meta])* $name:ident { $($key:ident : $ty:ty),* $(,)? }) => {
        $(#[$attr])*
        #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $(pub $key: $ty),* }
    };
}
macro_rules! choices {
    ($name:ident { $($key:ident),* }) => {
        #[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
        #[serde(rename_all="snake_case")]
        pub enum $name { $($key),* }
    };
}
/// The only saved authoring document format.
pub const AUTHORING_FORMAT: &str = "authoring_v2";
choices!(Version { AuthoringV2 });
choices!(Scope {
    Character,
    Party,
    Object,
    Location,
    Global
});
choices!(Access { Player, Gm, Helper });
choices!(Visibility { Owner, Gm, Public });
choices!(MissingPolicy { Optional, Required });
choices!(ReadWhen {
    Seed,
    Execution,
    Linked
});
choices!(Window {
    Before,
    After,
    Action,
    Reaction
});
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Automation {
    Manual,
    Assisted,
    Adjudicated,
    #[default]
    Automated,
}

record!(Ruleset {
    format: Version,
    rules: Rules,
    presentation: Presentation,
});
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub owners: Vec<Owner>,
    pub fields: Vec<Field>,
    pub facts: Vec<Fact>,
    pub tracks: Vec<Balance>,
    pub resources: Vec<Balance>,
    pub dice: Vec<Die>,
    pub zones: Vec<Zone>,
    pub decks: Vec<Deck>,
    pub object_types: Vec<ObjectType>,
    pub templates: Vec<Template>,
    pub places: Vec<Place>,
    pub connections: Vec<Connection>,
    pub climates: Vec<Climate>,
    pub conditions: Vec<Condition>,
    pub clocks: Vec<Clock>,
    pub tables: Vec<Table>,
    pub values: Vec<Field>,
    pub procedures: Vec<Procedure>,
    pub actions: Vec<Action>,
    pub seats: Vec<Seat>,
    pub book_entries: Vec<BookEntry>,
    pub book_links: Vec<BookLink>,
    /// Played cards, with the icons a pile reading counts. Empty when none are declared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<Card>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub id: String,
    pub owner: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub icons: BTreeMap<String, i64>,
}
record!(Owner {
    id: String,
    scope: Scope
});
record!(Field {
    id: String,
    owner: String,
    initial: TypedValue
});
record!(Fact {
    id: String,
    owner: String
});
record!(BookEntry {
    chapter: String,
    id: String
});
record!(BookLink {
    procedure: String,
    chapter: String,
    entry: String
});
// A numeric seed from a single, explicitly selected field on this owner.
record!(SheetBinding {
    source: String,
    field: String
});

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Balance {
    pub id: String,
    pub owner: String,
    pub min: i64,
    pub max: i64,
    pub initial: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<SheetBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_write: Option<bool>,
    /// Tracks are shared unless explicitly stored once per character.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_character: Option<bool>,
    /// Who may see this balance. Absent keeps the current seat view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    /// What a missing sheet value does. Absent leaves the starting value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<MissingPolicy>,
    /// Whether the sheet seeds once, is read at execution, or keeps the number itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<ReadWhen>,
    /// Kept off the play panel, because only the rules use it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aside: Option<bool>,
    /// One number for every name in a table on the sheet, such as each skill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub each: Option<bool>,
    /// Counts as run out here. Absent means at its minimum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_at: Option<i64>,
}
record!(Die {id:String,owner:String,faces:Vec<Face>});
record!(Face {
    value: FaceValue,
    weight: u32
});
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub id: String,
    pub owner: String,
    pub visibility: Visibility,
    pub capacity: u32,
    /// Cards placed here when the zone is declared. Empty when it starts bare.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<String>,
    /// Only these icon totals may defend against an action targeting the owner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opposed_icons: Vec<String>,
    /// Cards each actor starts with. Empty uses `cards` for every actor.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub starts: BTreeMap<String, Vec<String>>,
}

/// A stored procedure expression. The host document keeps the original shape.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(transparent)]
pub struct JsonExpr(pub serde_json::Value);

impl JsonSchema for JsonExpr {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "JsonExpr".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "A stored number, boolean, or condition the procedure names.",
            "oneOf": [
                {"type": "object"},
                {"type": "array"},
                {"type": "boolean"},
                {"type": "integer"},
                {"type": "number"},
                {"type": "string"},
                {"type": "null"}
            ]
        })
    }
}
record!(Deck {id:String,owner:String,zone:String,cards:Vec<String>});
record!(ObjectType {id:String,owner:String,fields:Vec<String>});
record!(Template {id:String,owner:String,object_type:String,abilities:Vec<Ability>});
record!(Ability {id:String,window:Window,costs:Vec<Cost>,effects:Vec<Effect>});
record!(Cost {
    account: String,
    amount: Amount
});
record!(Place {id:String,owner:String,on_enter:Vec<Effect>});
record!(Connection {id:String,owner:String,from:String,to:String,costs:Vec<Cost>});
record!(Climate {id:String,owner:String,modifiers:Vec<Modifier>});
record!(Condition {id:String,owner:String,modifiers:Vec<Modifier>,turns:u32});
record!(Modifier {
    target: String,
    delta: Amount
});
record!(Clock {id:String,owner:String,segments:u32,complete:Vec<Effect>});
record!(Table {id:String,owner:String,min:i64,max:i64,rows:Vec<Band>});
record!(Band {
    low: i64,
    high: i64,
    result: TypedValue
});
record!(Action {
    id: String,
    owner: String,
    procedure: String,
    seat: String
});
record!(Seat {
    id: String,
    owner: String,
    role: Access
});
record!(Presentation {title:String,labels:BTreeMap<String,String>,advice:Vec<String>,panels:Vec<Panel>});
record!(Panel {seat:String,bindings:Vec<String>});

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Procedure {
    pub id: String,
    pub owner: String,
    pub access: Access,
    #[serde(default)]
    pub automation_level: Automation,
    pub steps: Vec<Step>,
    /// Paid when the procedure opens. Empty when the author set no cost.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub costs: Vec<Cost>,
    /// When the procedure may be offered. Absent when it is always available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available: Option<Guard>,
    /// An explicit audience for actions that select someone in the scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ProcedureTarget>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProcedureTarget {
    OtherActor,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum FaceValue {
    Number(i64),
    Symbol(String),
    Blank,
    /// Named pips on one character-die face. Numbers on an instrument still
    /// use `Number`; a face's pip count is not its numerical roll value.
    Pips(BTreeMap<String, i64>),
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TypedValue {
    Number(i64),
    Switch(bool),
    Text(String),
    List(Vec<String>),
    Instrument(String),
    Lookup(String),
}
#[derive(Debug, Clone, PartialEq)]
pub enum Amount {
    Literal(i64),
    Read {
        read: String,
        reading: Option<String>,
        at: Option<Box<serde_json::Value>>,
    },
}

impl Serialize for Amount {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        match self {
            Self::Literal(number) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("literal", number)?;
                map.end()
            }
            Self::Read { read, reading, at } => {
                let mut map = serializer.serialize_map(Some(
                    1 + usize::from(reading.is_some()) + usize::from(at.is_some()),
                ))?;
                map.serialize_entry("read", read)?;
                if let Some(reading) = reading {
                    map.serialize_entry("reading", reading)?;
                }
                if let Some(at) = at {
                    map.serialize_entry("at", at)?;
                }
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        if let Some(number) = value.get("literal").and_then(serde_json::Value::as_i64) {
            return Ok(Self::Literal(number));
        }
        if let Some(read) = value.get("read").and_then(serde_json::Value::as_str) {
            return Ok(Self::Read {
                read: read.to_string(),
                reading: value
                    .get("reading")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string),
                at: match value.get("at") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(node) => Some(Box::new(node.clone())),
                },
            });
        }
        Err(serde::de::Error::custom(
            "expected a literal or a read amount",
        ))
    }
}

impl JsonSchema for Amount {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Amount".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "oneOf": [
                {
                    "type": "object",
                    "properties": {
                        "literal": {"type": "integer", "format": "int64"}
                    },
                    "required": ["literal"],
                    "additionalProperties": false
                },
                {
                    "type": "object",
                    "properties": {
                        "read": {"type": "string"},
                        "reading": {"type": "string"},
                        "at": {
                            "oneOf": [
                                {"type": "string"},
                                {"type": "object"}
                            ]
                        }
                    },
                    "required": ["read"],
                    "additionalProperties": false
                }
            ]
        })
    }
}

impl Amount {
    pub fn read(key: impl Into<String>) -> Self {
        Self::Read {
            read: key.into(),
            reading: None,
            at: None,
        }
    }

    pub fn pile(
        key: impl Into<String>,
        reading: impl Into<String>,
        at: Option<serde_json::Value>,
    ) -> Self {
        Self::Read {
            read: key.into(),
            reading: Some(reading.into()),
            at: at.map(Box::new),
        }
    }

    pub fn read_key(&self) -> Option<&str> {
        match self {
            Self::Read { read, .. } => Some(read),
            Self::Literal(_) => None,
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Rel {
    Eq,
    Gt,
    Lt,
    Gte,
    Lte,
}
/// A procedure is offered only while this holds.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Guard {
    Compare {
        op: Rel,
        left: Amount,
        right: Amount,
    },
    Fact {
        fact: String,
    },
    After {
        procedure: String,
    },
    /// Every listed guard must hold. One failed guard refuses before the cost.
    All {
        of: Vec<Guard>,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    AdjustOther {
        account: String,
        delta: i64,
    },
    Assign {
        account: String,
        value: Amount,
    },
    Adjust {
        account: String,
        delta: Amount,
    },
    Call {
        procedure: String,
    },
    Apply {
        condition: String,
    },
    /// Grant one declared fact to the acting character. A branch cannot do this.
    Grant {
        fact: String,
    },
    /// Move one card from one zone to another. A branch cannot do this.
    Move {
        card: String,
        from: String,
        to: String,
    },
    /// Raise one pip on a declared face. A branch cannot do this.
    Face {
        die: String,
        index: u32,
        attribute: String,
        cap: u32,
        account: String,
    },
    /// Replace this seat's pool with the attributes on the faces just shown.
    /// A branch cannot do this.
    Pool,
    /// Spend this seat's pool and roll its die against a pending blow.
    /// A branch cannot do this.
    React {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        die: Option<String>,
        blow: String,
        attribute: String,
        cost: u32,
        defence: u32,
    },
    /// Resolve an authored paid check against the other seat.
    /// Unversioned experimental pins lack a check and retain legacy resolution.
    Strike {
        attribute: String,
        damage: u32,
        ac: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        check: Option<PaidRoll>,
    },
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PaidRoll {
    pub cost: u32,
    pub sides: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_hit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_miss: Option<u32>,
}

record!(ChoiceOption { id:String, label:String, effects:Vec<Effect> });
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Choice {
        seat: String,
        prompt: String,
        options: Vec<ChoiceOption>,
        /// Seats that answer together. Empty when only `seat` answers.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        participants: Vec<String>,
    },
    Check {
        die: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        again: Option<i64>,
        against: Amount,
        capture: String,
        output: String,
    },
    Pay {
        cost: Cost,
    },
    Effect {
        effect: Effect,
    },
    Roll {
        die: String,
    },
    /// The sum of one die. A single face is that sum. Insight is a later step.
    Sum {
        die: String,
        capture: String,
    },
    /// Add a captured sum and another amount. The die is not compared here.
    Add {
        capture: String,
        right: Amount,
        output: String,
    },
    /// Store `left - right`. Success is a later step.
    Margin {
        left: String,
        right: Amount,
        capture: String,
    },
    /// A stored margin succeeds when it is zero or higher.
    Pass {
        margin: String,
        output: String,
    },
    /// Keep a number the procedure names as an output.
    Remember {
        amount: Amount,
        output: String,
    },
    Travel {
        connection: String,
    },
    Tick {
        clock: String,
        amount: Amount,
    },
    Lookup {
        table: String,
        input: Amount,
    },
    Invoke {
        ability: String,
        window: Window,
        /// A before or after window can always be passed. A reaction uses this
        /// flag: true lets the seat pass, false requires the play.
        #[serde(default = "default_true")]
        optional: bool,
    },
    Compare {
        left: Amount,
        right: Amount,
        pass: Vec<Effect>,
        fail: Vec<Effect>,
    },
    /// Run one effect list when a check output is true, and the other when it is false.
    When {
        output: String,
        pass: Vec<Effect>,
        fail: Vec<Effect>,
    },
    /// Store a compared margin. Later steps read the named result.
    Diff {
        name: String,
        left: Amount,
        right: Amount,
    },
    /// Store a named number or boolean for a later branch.
    Hold {
        name: String,
        kind: String,
        value: JsonExpr,
    },
    /// Run one effect list when a stored condition holds.
    WhenCalc {
        when: JsonExpr,
        pass: Vec<Effect>,
        fail: Vec<Effect>,
    },
}

fn default_true() -> bool {
    true
}
