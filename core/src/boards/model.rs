//! What an author writes, and what a game in progress adds to it.
//!
//! A place is named `layout/spot`. On squares and hexes the spot is
//! `column,row`, both counted from 1. On tiles it is `tile.spot`, where `tile` is
//! the laid tile's own id, so a place keeps its name when the tile turns.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_LAYOUTS: usize = 64;
/// Places on the whole board, counting every cell and every laid tile's spots.
pub const MAX_PLACES: usize = 10_000;
/// Rows an author writes in any one list.
pub const MAX_ROWS: usize = 10_000;
pub const MAX_PIECES: usize = 2_000;
/// Corners of one outline.
pub const MAX_CORNERS: usize = 100;
/// Obstacles on one measured layout.
pub const MAX_OBSTACLES: usize = 500;
/// Steps of one submitted path.
pub const MAX_PATH: usize = 1_000;
/// The most one price or allowance may say.
pub const MAX_PRICE: i64 = 1_000_000;
/// Kinds of price one board may use, such as steps and fuel.
pub const MAX_KINDS: usize = 8;
/// The far edge of a measured layout, in its smallest parts.
pub const MAX_COORDINATE: i64 = 100_000;

/// An amount for each kind of cost, such as `{"steps": 1, "fuel": 2}`.
pub type Price = BTreeMap<String, i64>;

fn yes() -> bool {
    true
}

fn one() -> u32 {
    1
}

fn is_zero(turn: &u8) -> bool {
    *turn == 0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub layouts: Vec<Layout>,
    /// The same layout again, with places, edges and links of its own.
    #[serde(default)]
    pub copies: Vec<Copied>,
    /// Changes to crossings that the layouts already make: walls, doors, rivers.
    /// A one-way edge leaves the way back as it was.
    #[serde(default)]
    pub edges: Vec<Link>,
    /// Crossings that no layout makes: roads between points, stairs, portals.
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub regions: Vec<Region>,
    /// The kinds of tile that can be laid.
    #[serde(default)]
    pub tiles: Vec<Tile>,
    /// The tiles that lie there when a game starts.
    #[serde(default)]
    pub laid: Vec<Laid>,
    /// The pieces a game starts with.
    #[serde(default)]
    pub pieces: Vec<Stock>,
    /// The rules that a moving piece sets off.
    #[serde(default)]
    pub happens: Vec<Happening>,
    /// Every player has one of these to themselves, such as a score sheet.
    #[serde(default)]
    pub each: bool,
    /// Nobody sees the one that another player has.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
    /// Players see only what their own pieces see. Without this all is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sight: Option<super::unseen::Sighted>,
}

impl Board {
    /// The board as a game starts, before any pieces stand on it.
    pub fn start(&self) -> Live {
        Live {
            tiles: self.laid.clone(),
            ..Live::default()
        }
    }

    /// Every edge and link, with those that the copies repeat. A copy names its
    /// own by the copy's id, a dot and the id of the one it repeats.
    pub fn crossings(&self) -> Vec<Link> {
        let own = || self.edges.iter().chain(&self.links);
        let mut all: Vec<Link> = own().cloned().collect();
        for copy in &self.copies {
            let there = |place: &str| {
                let (layout, spot) = place.split_once('/')?;
                (layout == copy.of).then(|| format!("{}/{spot}", copy.id))
            };
            all.extend(own().filter_map(|link| {
                Some(Link {
                    id: format!("{}.{}", copy.id, link.id),
                    from: there(&link.from)?,
                    to: there(&link.to)?,
                    ..link.clone()
                })
            }));
        }
        all
    }

    /// Every region, with those that the copies repeat under `copy.region`.
    pub fn all_regions(&self) -> Vec<Region> {
        let mut all = self.regions.clone();
        for copy in &self.copies {
            let there = |place: &String| {
                let (layout, spot) = place.split_once('/')?;
                (layout == copy.of).then(|| format!("{}/{spot}", copy.id))
            };
            all.extend(self.regions.iter().filter_map(|region| {
                Some(Region {
                    id: format!("{}.{}", copy.id, region.id),
                    places: region.places.iter().map(there).collect::<Option<_>>()?,
                    ..region.clone()
                })
            }));
        }
        all
    }
}

/// A rule that runs when a piece moves somewhere. It looks at one place or one
/// crossing, at every place with a tag, or, with neither, at all of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Happening {
    pub id: String,
    pub when: When,
    /// A place, or for `crosses` the id of an edge or a link.
    #[serde(default)]
    pub at: Option<String>,
    /// A tag of the place, or for `crosses` a mark of the crossing.
    #[serde(default)]
    pub tag: Option<String>,
    /// Only for this kind of piece.
    #[serde(default)]
    pub piece: Option<String>,
    /// The procedure that runs, for the character whose piece it is.
    pub procedure: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Leaves,
    Crosses,
    Enters,
    /// It ends its move there.
    Stops,
}

/// A kind of piece, and the ones each game starts with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stock {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub owner: Owner,
    /// How many each player has, or the table.
    #[serde(default = "one")]
    pub each: u32,
    /// Where they begin. The first piece takes the first place, and the list
    /// starts again when it runs out. With none they begin off the board.
    #[serde(default)]
    pub start: Vec<String>,
    #[serde(default)]
    pub blocks: Blocks,
    #[serde(default)]
    pub blocks_sight: bool,
    /// It stands on whatever is already there, which cannot go anywhere until it
    /// is gone.
    #[serde(default)]
    pub stacks: bool,
    /// Nobody but its player sees it, until a rule shows it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// It faces one side of its cell, so it has a front and a back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub faces: bool,
    /// The side it faces at the start, counted clockwise from the top.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub facing: u8,
    /// How well it shelters a piece behind it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cover: u8,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
    /// Every player has their own.
    #[default]
    Player,
    /// The whole table shares them.
    Table,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Copied {
    pub id: String,
    pub of: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub shape: Shape,
    /// What each crossing costs unless an edge says otherwise. On a measured
    /// layout, what each unit of length costs.
    #[serde(default)]
    pub step: Price,
    /// Every spot of a points layout. On squares and hexes, only the cells that
    /// differ. On a measured layout, named points.
    #[serde(default)]
    pub spots: Vec<Spot>,
    /// What happens when a line of sight runs exactly between two cells, or a
    /// base or line on a measured layout exactly touches something.
    #[serde(default)]
    pub touching: Touching,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    /// Spots joined only by lanes and links: node maps, sections and tracks.
    Points {
        #[serde(default)]
        lanes: Vec<Lane>,
    },
    Squares {
        columns: u32,
        rows: u32,
        #[serde(default)]
        diagonals: Diagonals,
        /// What a diagonal costs when it differs from a straight step.
        #[serde(default)]
        diagonal_step: Option<Price>,
    },
    Hexes {
        columns: u32,
        rows: u32,
        #[serde(default)]
        stagger: Stagger,
    },
    /// A grid that is empty until tiles are laid on it.
    Tiles {
        columns: u32,
        rows: u32,
        grid: Grid,
        /// Which neighbouring sides a tile may be laid against.
        #[serde(default)]
        sides: Sides,
    },
    /// An open table. Every length is a whole number of its smallest parts.
    Measured {
        /// Such as `inch`. Only words.
        unit: String,
        /// How many parts make one unit.
        parts: i64,
        width: i64,
        height: i64,
        #[serde(default)]
        obstacles: Vec<Obstacle>,
    },
}

/// Spots in order. Each one leads to the next.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lane {
    pub spots: Vec<String>,
    /// The last spot leads back to the first.
    #[serde(default)]
    pub loops: bool,
    #[serde(default)]
    pub both_ways: bool,
}

/// When a diagonal step may pass the corner between two cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Diagonals {
    #[default]
    No,
    /// Always.
    Free,
    /// When one of the two ways around the corner is clear.
    OneClear,
    /// When both are.
    BothClear,
}

/// Which lines of a hex grid are pushed half a cell along: every second row, or
/// every second column. The first is never pushed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Stagger {
    #[default]
    Rows,
    Columns,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Grid {
    Squares,
    /// With every second row pushed along.
    Hexes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Sides {
    /// Any side may meet any other. Only ports of one kind join.
    #[default]
    Any,
    /// A port must meet a port of its kind, and a plain side a plain side.
    Match,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Touching {
    #[default]
    Clear,
    Blocks,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Spot {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// What entering costs, on top of the crossing.
    #[serde(default)]
    pub price: Price,
    /// A hole in a grid. Nothing can be there.
    #[serde(default)]
    pub gone: bool,
    #[serde(default = "yes")]
    pub enter: bool,
    /// A move may go on from here. When false, a move that enters ends here.
    #[serde(default = "yes")]
    pub pass: bool,
    /// A move may end here.
    #[serde(default = "yes")]
    pub stop: bool,
    /// How many pieces fit.
    #[serde(default)]
    pub room: Option<u32>,
    /// Blocks a line of sight that crosses it.
    #[serde(default)]
    pub opaque: bool,
    /// How well it shelters a piece that stands on it or behind it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cover: u8,
    /// Ground higher than both ends of a line of sight blocks it.
    #[serde(default)]
    pub height: i64,
    /// What a mover or a rule can ask about, such as `water`.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Counted each time a route enters.
    #[serde(default)]
    pub marks: Vec<String>,
    /// Where a named point of a measured layout is.
    #[serde(default)]
    pub at: Option<Point>,
    /// Where a place that is joined by ways is drawn, across and down from 1. It is
    /// only a picture, and no rule reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawn: Option<[u8; 2]>,
}

impl Spot {
    /// An ordinary place that an author said nothing about.
    pub fn plain(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: String::new(),
            price: Price::new(),
            gone: false,
            enter: true,
            pass: true,
            stop: true,
            room: None,
            opaque: false,
            cover: 0,
            height: 0,
            tags: Vec::new(),
            marks: Vec::new(),
            at: None,
            drawn: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: i64,
    pub y: i64,
}

/// Something on a measured layout that a base cannot overlap.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Obstacle {
    pub id: String,
    /// The corners in order, either way round.
    pub outline: Vec<Point>,
    #[serde(default = "yes")]
    pub blocks_movement: bool,
    #[serde(default = "yes")]
    pub blocks_sight: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Sees {
    Always,
    #[default]
    WhenOpen,
    Never,
}

/// One crossing, and the way back unless it is `one_way`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub id: String,
    /// What players call it, such as `the bridge`.
    #[serde(default)]
    pub name: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub one_way: bool,
    #[serde(default = "yes")]
    pub open: bool,
    /// Instead of the step of the layout it leaves.
    #[serde(default)]
    pub price: Option<Price>,
    #[serde(default)]
    pub sees: Sees,
    /// How well it shelters a piece from a shot across it, such as a low wall.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cover: u8,
    /// Counted each time a route crosses, such as `lap`.
    #[serde(default)]
    pub marks: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub places: Vec<String>,
    /// What it counts for when a rule adds up regions.
    #[serde(default)]
    pub worth: i64,
}

/// A kind of tile. Its cells, ports and links turn with it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tile {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub grid: Grid,
    /// The cells it covers, counted from its first cell at 0,0. On hexes `down`
    /// runs along the side to the lower right.
    pub cells: Vec<Cell>,
    /// The places on it.
    pub spots: Vec<Spot>,
    /// Crossings between its own spots, named without layout or tile.
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub ports: Vec<Port>,
    /// The turns it may be laid with. Empty allows all.
    #[serde(default)]
    pub turns: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub across: i64,
    pub down: i64,
}

/// A way off a tile. It joins a port of the same kind on the cell it faces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Port {
    pub cell: Cell,
    /// Clockwise from 0: the top on squares, the upper left on hexes.
    pub side: u8,
    /// Such as `road`. Only the same word joins.
    pub kind: String,
    /// The tile's spot that it leads to. A port without one only has to match.
    #[serde(default)]
    pub spot: Option<String>,
}

/// What a game adds to a board. It is saved whole.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Live {
    #[serde(default)]
    pub pieces: Vec<Piece>,
    #[serde(default)]
    pub tiles: Vec<Laid>,
    /// By the id of an edge or a link, or `from>to` for any other crossing.
    #[serde(default)]
    pub crossings: BTreeMap<String, Change>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Change {
    #[serde(default)]
    pub open: Option<bool>,
    #[serde(default)]
    pub price: Option<Price>,
}

/// A tile on a layout. Until it is revealed it takes up its cells and nothing
/// else about it is known. Its sides are matched when it is revealed, so a game
/// that must match them checks before it reveals.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Laid {
    pub id: String,
    pub tile: String,
    pub layout: String,
    pub column: u32,
    pub row: u32,
    /// Quarter turns on squares and sixths on hexes, clockwise.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn: u8,
    #[serde(default = "yes")]
    pub revealed: bool,
}

/// What a piece does to others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Blocks {
    Nothing,
    /// Others may go through but not end there.
    #[default]
    Stopping,
    /// Others may end there but not go through.
    Passing,
    Everything,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    pub id: String,
    pub at: Position,
    #[serde(default)]
    pub blocks: Blocks,
    #[serde(default)]
    pub blocks_sight: bool,
    /// Its round base on a measured layout, in parts.
    #[serde(default)]
    pub radius: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cover: u8,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// A named place, or an exact point on a measured layout.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum Position {
    Place(String),
    Point { layout: String, x: i64, y: i64 },
}
