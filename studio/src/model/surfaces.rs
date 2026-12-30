//! The pages of the window and the shelves on them.

use super::*;

/// One-shot toast: top-center pill that fades away.
#[derive(Clone, Debug)]
pub struct FlashNotice {
    pub text: String,
    pub at: web_time::Instant,
    pub seq: u64,
}

/// Where the window is. Play setup, the player desk, and the GM desk live here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Home,
    Play,
    Library,
    Board,
    Rules,
    Exchange,
    News,
    Custom,
    Assets,
    /// Drive / local pack → review queue → scenario import.
    PackImport,
    /// Who sits at this machine, and which model the next table asks.
    Account,
    /// The live player or GM desk. The table engine stays the server.
    Desk,
    /// Admin: Enedi accounts.
    Users,
    /// Admin: community store submissions and reports.
    Review,
}

/// Which shelf of the shop is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShopSection {
    Scenarios,
    Rules,
    Assets,
}

/// Which shelf of the asset library is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Shelf,
    Sfx,
    Music,
    Amb,
    Art,
    Portraits,
    Locations,
    Icons,
    Docs,
}

/// The GM workspace's own controls. The world itself is `Studio::gm_world`.
pub struct GmScreen {
    /// Story, Table, Combat, Map, Battle, Notes, Tables, Sound, or Show.
    pub stage: String,
    /// The entity open in the inspector: (kind, id).
    pub pick: Option<(String, String)>,
    pub search: TextEdit,
    pub closed: std::collections::HashSet<String>,
    pub amount: TextEdit,
    pub condition: TextEdit,
    pub fact: TextEdit,
    pub formula: TextEdit,
    pub public_roll: bool,
    pub note: Option<String>,
    pub note_title: TextEdit,
    pub note_body: TextEdit,
    pub sticky: TextEdit,
    pub table_edit: Option<String>,
    pub table_name: TextEdit,
    pub table_rows: TextEdit,
    pub show_title: TextEdit,
    pub show_text: TextEdit,
    pub set_name: TextEdit,
    pub marker: TextEdit,
    /// The place whose battle map is open; empty follows the party.
    pub battle_at: String,
    /// Move, Reveal, Hide, or Measure.
    pub battle_tool: String,
    pub battle_token: Option<String>,
    pub measure: Option<(i64, i64)>,
    pub measured: Option<String>,
    pub shop_size: i64,
}

impl Default for GmScreen {
    fn default() -> Self {
        Self {
            stage: "story".into(),
            pick: None,
            search: TextEdit::new(""),
            closed: ["bestiary", "library", "kit_items"]
                .into_iter()
                .map(String::from)
                .collect(),
            amount: TextEdit::new("1"),
            condition: TextEdit::new(""),
            fact: TextEdit::new(""),
            formula: TextEdit::new("1d20"),
            public_roll: false,
            note: None,
            note_title: TextEdit::new(""),
            note_body: TextEdit::new(""),
            sticky: TextEdit::new(""),
            table_edit: None,
            table_name: TextEdit::new(""),
            table_rows: TextEdit::new(""),
            show_title: TextEdit::new(""),
            show_text: TextEdit::new(""),
            set_name: TextEdit::new(""),
            marker: TextEdit::new(""),
            battle_at: String::new(),
            battle_tool: "move".into(),
            battle_token: None,
            measure: None,
            measured: None,
            shop_size: 5,
        }
    }
}

/// Which face of the live table is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeskFace {
    Player,
    Gm,
}

impl DeskFace {
    pub fn screen_id(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Gm => "gm",
        }
    }
}

/// Who is at the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Company {
    Solo,
    Group,
}

/// Who runs the session. Solo play is the AI GM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    Ai,
    Human,
}

/// A table the home screen can set. It does not start the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePlan {
    pub company: Option<Company>,
    pub guide: Guide,
    pub scenario: Option<String>,
}

/// The scenario board's outline, in the same order as the browser editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Locations,
    People,
    Items,
    Weapons,
    Flow,
    Sheets,
    Stats,
    /// The adventure's own talk, usable items, foes and events.
    Rules,
}

impl Section {
    pub fn index(self) -> usize {
        match self {
            Section::Locations => 0,
            Section::People => 1,
            Section::Items => 2,
            Section::Weapons => 3,
            Section::Flow => 4,
            Section::Sheets => 5,
            Section::Stats => 6,
            Section::Rules => 7,
        }
    }

    pub fn from_index(index: usize) -> Section {
        match index {
            0 => Section::Locations,
            1 => Section::People,
            2 => Section::Items,
            3 => Section::Weapons,
            4 => Section::Flow,
            5 => Section::Sheets,
            7 => Section::Rules,
            _ => Section::Stats,
        }
    }
}

/// One destination on the authoring rail, in the order a blank ruleset is built.
/// `ALL` is the original four tools the shelf and the build guide still treat as the working set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesignTool {
    Overview,
    Engine,
    Values,
    Characters,
    Kit,
    World,
    Table,
    Book,
    Scenario,
    TryIt,
    Review,
    GmDesk,
}

impl DesignTool {
    pub const ALL: [DesignTool; 4] = [
        DesignTool::Table,
        DesignTool::Kit,
        DesignTool::Engine,
        DesignTool::World,
    ];

    /// The twelve authoring destinations, in the order the rail shows them.
    pub const ORDER: [DesignTool; 12] = [
        DesignTool::Overview,
        DesignTool::Book,
        DesignTool::Engine,
        DesignTool::Values,
        DesignTool::Characters,
        DesignTool::Kit,
        DesignTool::World,
        DesignTool::Table,
        DesignTool::Scenario,
        DesignTool::GmDesk,
        DesignTool::TryIt,
        DesignTool::Review,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DesignTool::Overview => "Overview",
            DesignTool::Engine => "Engine",
            DesignTool::Values => "Engine values",
            DesignTool::Characters => "Characters",
            DesignTool::Kit => "Kit",
            DesignTool::World => "World",
            DesignTool::Table => "Table Designer",
            DesignTool::Book => "Book",
            DesignTool::Scenario => "Scenario",
            DesignTool::TryIt => "Try It",
            DesignTool::Review => "Review",
            DesignTool::GmDesk => "GM desk",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            DesignTool::Overview => "nav-design-overview",
            DesignTool::Engine => "nav-design-engine",
            DesignTool::Values => "nav-design-values",
            DesignTool::Characters => "nav-design-characters",
            DesignTool::Kit => "nav-design-kit",
            DesignTool::World => "nav-design-world",
            DesignTool::Table => "nav-design-table",
            DesignTool::Book => "nav-design-book",
            DesignTool::Scenario => "nav-design-scenario",
            DesignTool::TryIt => "nav-design-try",
            DesignTool::Review => "nav-design-review",
            DesignTool::GmDesk => "nav-design-gm",
        }
    }

    /// What the ruleset picker says while no ruleset is open in this tool.
    pub fn pick_line(self) -> &'static str {
        match self {
            DesignTool::Overview => {
                "Pick a ruleset to see its map: what it runs, and where each part lives."
            }
            DesignTool::Engine => "Pick a ruleset to read the procedures it runs.",
            DesignTool::Values => {
                "Pick a ruleset to read the numbers and switches its procedures use."
            }
            DesignTool::Characters => "Pick a ruleset to bind the characters it ships.",
            DesignTool::Kit => {
                "Pick a ruleset to build its kit: items, people, enemies, puzzles and cards."
            }
            DesignTool::World => "Pick a ruleset to write its climates, clocks and triggers.",
            DesignTool::Table => {
                "Pick a ruleset to lay out its player and GM screens, dice and waiting room."
            }
            DesignTool::Book => "Pick a ruleset to read the book a player uses at the table.",
            DesignTool::Scenario => "Pick a ruleset to see the scenarios that run on it.",
            DesignTool::TryIt => "Pick a ruleset to run one of its procedures.",
            DesignTool::Review => "Pick a ruleset to see what is ready and what is still missing.",
            DesignTool::GmDesk => "Pick a ruleset to open its scenes and start a live desk.",
        }
    }
}

/// What the inspector is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    None,
    Scenario(String),
    StatsOverview,
    Playthrough(String),
    Place(String),
    Feature {
        place: String,
        id: String,
    },
    Person(String),
    Item(String),
    Fact(String),
    Aim(usize),
    Threat(String),
    Sheet(String),
    Reaction(String),
    Entry {
        book: String,
        chapter: String,
        id: String,
    },
    /// A block on a ruleset's player or GM screen.
    ScreenBlock {
        face: String,
        id: String,
    },
    /// A template in the open ruleset's Kit.
    KitEntry {
        kind: String,
        id: String,
    },
}
