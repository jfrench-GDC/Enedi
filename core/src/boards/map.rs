//! Reads a board and a game's changes into places and crossings.

use super::model::*;
use super::Refusal;
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Enough to start repairing. A large broken board would list thousands.
const MAX_PROBLEMS: usize = 50;

pub(super) type Cost = Arc<[i64]>;

/// A board as it stands now, ready to be asked.
pub struct Map {
    pub(super) surfaces: Vec<Surface>,
    pub(super) places: Vec<Place>,
    pub(super) index: HashMap<String, usize>,
    /// Places of square and hex layouts by surface and grid position.
    pub(super) cells: HashMap<(usize, i64, i64), usize>,
    pub(super) out: Vec<Vec<Crossing>>,
    pub(super) pieces: Vec<Stood>,
    /// Which pieces stand on each place.
    pub(super) on: Vec<Vec<usize>>,
    /// The kinds of price, in the order every cost is kept.
    pub(super) kinds: Vec<String>,
    pub(super) marks: Vec<String>,
    pub(super) regions: Vec<(String, Vec<usize>)>,
}

pub(super) struct Surface {
    pub id: String,
    pub shape: Shape,
    pub step: Cost,
    pub touching: Touching,
}

pub(super) struct Place {
    pub id: String,
    pub surface: usize,
    pub cell: Option<(i64, i64)>,
    pub price: Cost,
    pub spot: Spot,
    pub marks: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Made {
    /// By two cells that share a side.
    Side,
    /// By two squares that share only a corner.
    Corner,
    /// By a lane, a tile or a link.
    Joined,
}

pub(super) struct Crossing {
    pub name: Option<String>,
    pub to: usize,
    pub made: Made,
    pub price: Cost,
    pub open: bool,
    pub sees: Sees,
    pub cover: u8,
    pub marks: Vec<usize>,
}

pub(super) struct Stood {
    pub piece: Piece,
    pub point: Option<(usize, Point)>,
}

/// A way from one place straight to another.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Neighbour {
    pub place: String,
    pub by: String,
    pub open: bool,
}

/// The sides of a cell, clockwise. Opposite sides are half the list apart.
pub(super) fn sides(grid: Grid) -> &'static [(i64, i64)] {
    match grid {
        Grid::Squares => &[(0, -1), (1, 0), (0, 1), (-1, 0)],
        Grid::Hexes => &[(0, -1), (1, -1), (1, 0), (0, 1), (-1, 1), (-1, 0)],
    }
}

const CORNERS: [(i64, i64); 4] = [(1, -1), (1, 1), (-1, 1), (-1, -1)];

pub(super) fn turned(grid: Grid, cell: (i64, i64), turn: u8) -> (i64, i64) {
    (0..turn).fold(cell, |(a, b), _| match grid {
        Grid::Squares => (-b, a),
        Grid::Hexes => (-b, a + b),
    })
}

/// Hex cells are counted along two sides, so that every step is one addition.
pub(super) fn hex_from_grid(stagger: Stagger, column: i64, row: i64) -> (i64, i64) {
    let (c, r) = (column - 1, row - 1);
    match stagger {
        Stagger::Rows => (c - r.div_euclid(2), r),
        Stagger::Columns => (c, r - c.div_euclid(2)),
    }
}

/// The column and row of a cell on a grid that tiles are laid on.
pub(super) fn grid_from_cell(grid: Grid, (a, b): (i64, i64)) -> (i64, i64) {
    match grid {
        Grid::Squares => (a + 1, b + 1),
        Grid::Hexes => (a + b.div_euclid(2) + 1, b + 1),
    }
}

fn plain_word(id: &str) -> bool {
    let letters = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    !id.is_empty() && id.len() <= 64 && id.chars().all(letters)
}

fn read_cell(id: &str) -> Option<(u32, u32)> {
    let (column, row) = id.split_once(',')?;
    let cell = (column.parse().ok()?, row.parse().ok()?);
    (format!("{},{}", cell.0, cell.1) == id).then_some(cell)
}

/// A board with its copies written out. Each row keeps its place in the list that
/// the author wrote, which is where a fault in it is repaired.
struct Whole {
    /// With the field that gives each one its id, which is all that a copy has of
    /// its own.
    layouts: Vec<(usize, String, Layout)>,
    edges: Vec<(usize, Link)>,
    links: Vec<(usize, Link)>,
    regions: Vec<(usize, Region)>,
}

/// A copy has the edges, links and regions inside the layout it repeats.
fn with_copies(board: &Board, problems: &mut Vec<Diagnostic>) -> Whole {
    let mut whole = Whole {
        layouts: (board.layouts.iter().cloned().enumerate())
            .map(|(n, layout)| (n, format!("/layouts/{n}"), layout))
            .collect(),
        edges: board.edges.iter().cloned().enumerate().collect(),
        links: board.links.iter().cloned().enumerate().collect(),
        regions: board.regions.iter().cloned().enumerate().collect(),
    };
    for (n, copy) in board.copies.iter().enumerate() {
        let mut layouts = board.layouts.iter().enumerate();
        let Some((at, source)) = layouts.find(|(_, row)| row.id == copy.of) else {
            let text = format!("There is no layout {} to copy.", copy.of);
            problems.push(Diagnostic::error(
                format!("/copies/{n}/of"),
                "UNKNOWN_LAYOUT",
                text,
            ));
            continue;
        };
        let mut layout = source.clone();
        layout.id = copy.id.clone();
        whole.layouts.push((at, format!("/copies/{n}"), layout));
        let moved = |place: &str| {
            let (layout, spot) = place.split_once('/')?;
            (layout == copy.of).then(|| format!("{}/{spot}", copy.id))
        };
        let inside = |(n, row): (usize, &Link)| {
            let (from, to) = (moved(&row.from)?, moved(&row.to)?);
            let id = format!("{}.{}", copy.id, row.id);
            let row = row.clone();
            Some((
                n,
                Link {
                    id,
                    from,
                    to,
                    ..row
                },
            ))
        };
        whole
            .edges
            .extend(board.edges.iter().enumerate().filter_map(inside));
        whole
            .links
            .extend(board.links.iter().enumerate().filter_map(inside));
        whole
            .regions
            .extend(board.regions.iter().enumerate().filter_map(|(n, region)| {
                let places = region.places.iter().map(|place| moved(place));
                Some((
                    n,
                    Region {
                        id: format!("{}.{}", copy.id, region.id),
                        name: region.name.clone(),
                        places: places.collect::<Option<_>>()?,
                        worth: region.worth,
                    },
                ))
            }));
    }
    whole
}

/// Everything that could make the work large, before any of it is done.
fn too_large(board: &Board, live: &Live) -> Option<Diagnostic> {
    let refuse = |path: &str, text: String| Some(Diagnostic::error(path, "TOO_LARGE", text));
    if board.layouts.len().saturating_add(board.copies.len()) > MAX_LAYOUTS {
        let text = format!("A board may have at most {MAX_LAYOUTS} layouts and copies.");
        return refuse("/layouts", text);
    }
    let copies = |id: &str| 1 + board.copies.iter().filter(|copy| copy.of == id).count() as u64;
    let mut places = 0u64;
    let mut rows = [0u64; 4];
    for (n, layout) in board.layouts.iter().enumerate() {
        let times = copies(&layout.id);
        let path = format!("/layouts/{n}");
        let listed = layout.spots.len() as u64;
        rows[0] += listed * times;
        let here = match &layout.shape {
            Shape::Squares { columns, rows, .. } | Shape::Hexes { columns, rows, .. } => {
                u64::from(*columns) * u64::from(*rows)
            }
            Shape::Tiles { columns, rows, .. } => {
                // Its own cells are not places, but a far corner must stay near.
                if u64::from(*columns).max(u64::from(*rows)) > MAX_PLACES as u64 {
                    let text = format!("A side may be at most {MAX_PLACES} cells long.");
                    return refuse(&format!("{path}/shape"), text);
                }
                0
            }
            Shape::Points { lanes } => {
                let steps = lanes.iter().map(|lane| 1 + lane.spots.len() as u64);
                rows[1] += steps.sum::<u64>() * times;
                listed
            }
            Shape::Measured { obstacles, .. } => {
                if obstacles.len() > MAX_OBSTACLES {
                    let text = format!("A layout may have at most {MAX_OBSTACLES} obstacles.");
                    return refuse(&format!("{path}/shape/obstacles"), text);
                }
                listed
            }
        };
        places = places.saturating_add(here.saturating_mul(times));
    }
    for laid in &live.tiles {
        if let Some(tile) = board.tiles.iter().find(|tile| tile.id == laid.tile) {
            places = places.saturating_add(tile.spots.len() as u64);
        }
    }
    if places > MAX_PLACES as u64 {
        let text = format!("This board has {places} places. It may have at most {MAX_PLACES}.");
        return refuse("/layouts", text);
    }
    let times = 1 + board.copies.len() as u64;
    rows[2] = (board.edges.len() + board.links.len()) as u64 * times;
    let in_regions = board.regions.iter().map(|row| 1 + row.places.len() as u64);
    rows[3] = in_regions.sum::<u64>() * times;
    let on_tile = |t: &Tile| t.cells.len() + t.spots.len() + t.links.len() + t.ports.len();
    let on_tiles: u64 = board
        .tiles
        .iter()
        .map(|tile| 1 + on_tile(tile) as u64)
        .sum();
    let laid = live.tiles.iter().map(|laid| {
        let tile = board.tiles.iter().find(|tile| tile.id == laid.tile);
        1 + tile.map_or(0, on_tile) as u64
    });
    let lists = [
        ("/layouts", rows[0]),
        ("/layouts", rows[1]),
        ("/links", rows[2]),
        ("/regions", rows[3]),
        ("/tiles", on_tiles),
        ("/live/tiles", laid.sum()),
        ("/live/crossings", live.crossings.len() as u64),
    ];
    for (path, count) in lists {
        if count > MAX_ROWS as u64 {
            let text = format!("This list has {count} rows. It may have at most {MAX_ROWS}.");
            return refuse(path, text);
        }
    }
    if live.pieces.len() > MAX_PIECES {
        let text = format!("A board may hold at most {MAX_PIECES} pieces.");
        return refuse("/live/pieces", text);
    }
    None
}

/// Every price on the board, to find which kinds there are.
fn prices<'a>(board: &'a Board, live: &'a Live) -> impl Iterator<Item = &'a Price> {
    let spots = |rows: &'a [Spot]| rows.iter().map(|spot| &spot.price);
    let links = |rows: &'a [Link]| rows.iter().filter_map(|link| link.price.as_ref());
    let layouts = board.layouts.iter().flat_map(move |layout| {
        let diagonal = match &layout.shape {
            Shape::Squares { diagonal_step, .. } => diagonal_step.as_ref(),
            _ => None,
        };
        [&layout.step]
            .into_iter()
            .chain(diagonal)
            .chain(spots(&layout.spots))
    });
    let tiles = board
        .tiles
        .iter()
        .flat_map(move |tile| spots(&tile.spots).chain(links(&tile.links)));
    let changed = live.crossings.values().filter_map(|row| row.price.as_ref());
    layouts
        .chain(tiles)
        .chain(links(&board.edges))
        .chain(links(&board.links))
        .chain(changed)
}

/// One side of a laid tile that something can leave by.
struct Door<'a> {
    kind: &'a str,
    place: Option<usize>,
}

struct Builder<'a> {
    map: Map,
    problems: Vec<Diagnostic>,
    /// Where each named crossing is: the place it leaves and its row there.
    named: HashMap<String, Vec<(usize, usize)>>,
    /// Crossings whose tile is not on the table now.
    waiting: HashSet<&'a str>,
    /// The crossings that an edge has changed.
    edged: HashSet<(usize, usize)>,
}

impl<'a> Builder<'a> {
    fn problem(&mut self, path: impl Into<String>, code: &'static str, text: impl Into<String>) {
        // A copy repeats the faults of its layout, which has one place to repair.
        let path = path.into();
        let told = |row: &Diagnostic| row.path == path && row.code == code;
        if self.problems.len() < MAX_PROBLEMS && !self.problems.iter().any(told) {
            self.problems.push(Diagnostic::error(path, code, text));
        }
    }

    fn check_id(&mut self, path: &str, id: &str) {
        if !plain_word(id) {
            let text = "An id is 1 to 64 letters, digits, dashes or underscores.";
            self.problem(format!("{path}/id"), "BAD_ID", text);
        }
    }

    fn cost(&mut self, path: &str, price: &Price) -> Cost {
        if price.values().any(|n| !(0..=MAX_PRICE).contains(n)) {
            let text = format!("A price is a whole number from 0 to {MAX_PRICE}.");
            self.problem(path, "BAD_PRICE", text);
        }
        let kinds = self.map.kinds.iter();
        kinds
            .map(|kind| price.get(kind).copied().unwrap_or(0))
            .collect()
    }

    fn marks(&mut self, names: &[String]) -> Vec<usize> {
        let marks = &mut self.map.marks;
        let mut found = Vec::new();
        for name in names {
            let at = marks.iter().position(|mark| mark == name);
            found.push(at.unwrap_or_else(|| {
                marks.push(name.clone());
                marks.len() - 1
            }));
        }
        found
    }

    fn place(
        &mut self,
        path: &str,
        surface: usize,
        prefix: &str,
        spot: &Spot,
        cell: Option<(i64, i64)>,
    ) -> Option<usize> {
        let id = format!("{}/{prefix}{}", self.map.surfaces[surface].id, spot.id);
        let at = self.map.places.len();
        if self.map.index.contains_key(&id) {
            self.problem(path, "DUPLICATE_ID", format!("There are two of {id}."));
            return None;
        }
        self.map.index.insert(id.clone(), at);
        if let Some((a, b)) = cell {
            self.map.cells.insert((surface, a, b), at);
        }
        let price = self.cost(&format!("{path}/price"), &spot.price);
        let marks = self.marks(&spot.marks);
        let spot = spot.clone();
        self.map.places.push(Place {
            id,
            surface,
            cell,
            price,
            spot,
            marks,
        });
        self.map.out.push(Vec::new());
        Some(at)
    }

    fn cross(&mut self, from: usize, to: usize, made: Made, price: Cost) {
        let plain = |row: &Crossing| row.to == to && row.name.is_none();
        if self.map.out[from].iter().any(plain) {
            return;
        }
        self.map.out[from].push(Crossing {
            name: None,
            to,
            made,
            price,
            open: true,
            sees: Sees::WhenOpen,
            cover: 0,
            marks: Vec::new(),
        });
    }

    fn layout(&mut self, path: String, named: &str, layout: &Layout) {
        self.check_id(named, &layout.id);
        if self.map.surfaces.iter().any(|row| row.id == layout.id) {
            let text = format!("There are two layouts {}.", layout.id);
            self.problem(format!("{named}/id"), "DUPLICATE_ID", text);
            return;
        }
        let step = self.cost(&format!("{path}/step"), &layout.step);
        let surface = self.map.surfaces.len();
        self.map.surfaces.push(Surface {
            id: layout.id.clone(),
            shape: layout.shape.clone(),
            step: step.clone(),
            touching: layout.touching,
        });
        for (s, spot) in layout.spots.iter().enumerate() {
            let measured = matches!(layout.shape, Shape::Measured { .. });
            if spot.at.is_some() != measured {
                let text = match measured {
                    true => "A named point needs its place on the table.",
                    false => "Only a spot on a measured layout has a point.",
                };
                self.problem(format!("{path}/spots/{s}/at"), "BAD_POINT", text);
            }
        }
        match &layout.shape {
            Shape::Points { lanes } => {
                self.listed(&path, surface, layout);
                self.lanes(&path, surface, lanes, &step);
            }
            Shape::Squares {
                columns,
                rows,
                diagonals,
                diagonal_step,
            } => {
                let corner = match diagonal_step {
                    Some(price) => self.cost(&format!("{path}/shape/diagonal_step"), price),
                    None => step.clone(),
                };
                let corner = (*diagonals != Diagonals::No).then_some(corner);
                self.grid(&path, surface, layout, (*columns, *rows), |c, r| {
                    (c - 1, r - 1)
                });
                self.grid_crossings(surface, Grid::Squares, &step, corner);
            }
            Shape::Hexes {
                columns,
                rows,
                stagger,
            } => {
                self.grid(&path, surface, layout, (*columns, *rows), |c, r| {
                    hex_from_grid(*stagger, c, r)
                });
                self.grid_crossings(surface, Grid::Hexes, &step, None);
            }
            Shape::Tiles { columns, rows, .. } => {
                self.sized(&path, *columns, *rows);
                if !layout.spots.is_empty() {
                    let text = "This grid has no cells of its own. Its places are on its tiles.";
                    self.problem(format!("{path}/spots"), "UNKNOWN_CELL", text);
                }
            }
            Shape::Measured {
                parts,
                width,
                height,
                obstacles,
                ..
            } => {
                let size = 1..=MAX_COORDINATE;
                for (name, value) in [("parts", parts), ("width", width), ("height", height)] {
                    if !size.contains(value) {
                        let text = format!("This must be from 1 to {MAX_COORDINATE}.");
                        self.problem(format!("{path}/shape/{name}"), "BAD_SIZE", text);
                    }
                }
                let mut seen = HashSet::new();
                for (o, obstacle) in obstacles.iter().enumerate() {
                    let path = format!("{path}/shape/obstacles/{o}");
                    self.check_id(&path, &obstacle.id);
                    if !seen.insert(&obstacle.id) {
                        let text = format!("There are two obstacles {}.", obstacle.id);
                        self.problem(format!("{path}/id"), "DUPLICATE_ID", text);
                    }
                    if let Some(text) = super::measured::wrong_outline(&obstacle.outline) {
                        self.problem(format!("{path}/outline"), "BAD_OUTLINE", text);
                    }
                }
                let on_table =
                    |p: Point| (0..=*width).contains(&p.x) && (0..=*height).contains(&p.y);
                for (s, spot) in layout.spots.iter().enumerate() {
                    if spot.at.is_some_and(|at| !on_table(at)) {
                        let text = format!("{} is off the table.", spot.id);
                        self.problem(format!("{path}/spots/{s}/at"), "BAD_POINT", text);
                    }
                }
                self.listed(&path, surface, layout);
            }
        }
    }

    fn listed(&mut self, path: &str, surface: usize, layout: &Layout) {
        for (n, spot) in layout.spots.iter().enumerate() {
            let path = format!("{path}/spots/{n}");
            self.check_id(&path, &spot.id);
            if !spot.gone {
                self.place(&path, surface, "", spot, None);
            }
        }
    }

    fn sized(&mut self, path: &str, columns: u32, rows: u32) {
        if columns == 0 || rows == 0 {
            let text = "A grid needs at least one column and one row.";
            self.problem(format!("{path}/shape"), "BAD_SIZE", text);
        }
    }

    fn grid(
        &mut self,
        path: &str,
        surface: usize,
        layout: &Layout,
        (columns, rows): (u32, u32),
        cell: impl Fn(i64, i64) -> (i64, i64),
    ) {
        self.sized(path, columns, rows);
        let mut written = HashMap::new();
        for (n, spot) in layout.spots.iter().enumerate() {
            let path = format!("{path}/spots/{n}");
            match read_cell(&spot.id) {
                Some((c, r)) if (1..=columns).contains(&c) && (1..=rows).contains(&r) => {
                    if written.insert((c, r), (path.clone(), spot)).is_some() {
                        let text = format!("There are two of {}.", spot.id);
                        self.problem(format!("{path}/id"), "DUPLICATE_ID", text);
                    }
                }
                _ => {
                    let text = format!(
                        "{} is not a cell of this grid. A cell is written column,row from 1,1 to {columns},{rows}.",
                        spot.id
                    );
                    self.problem(format!("{path}/id"), "UNKNOWN_CELL", text);
                }
            }
        }
        for r in 1..=rows {
            for c in 1..=columns {
                let at = Some(cell(c.into(), r.into()));
                match written.get(&(c, r)) {
                    Some((_, spot)) if spot.gone => {}
                    Some((path, spot)) => {
                        self.place(path, surface, "", spot, at);
                    }
                    None => {
                        self.place(path, surface, "", &Spot::plain(format!("{c},{r}")), at);
                    }
                }
            }
        }
    }

    fn grid_crossings(&mut self, surface: usize, grid: Grid, step: &Cost, corner: Option<Cost>) {
        for from in 0..self.map.places.len() {
            let place = &self.map.places[from];
            let Some((a, b)) = place.cell.filter(|_| place.surface == surface) else {
                continue;
            };
            let straight = sides(grid).iter().map(|d| (d, Made::Side, step));
            let corners = corner
                .iter()
                .flat_map(|price| CORNERS.iter().map(move |d| (d, Made::Corner, price)));
            for ((x, y), made, price) in straight.chain(corners) {
                if let Some(&to) = self.map.cells.get(&(surface, a + x, b + y)) {
                    self.cross(from, to, made, price.clone());
                }
            }
        }
    }

    fn lanes(&mut self, path: &str, surface: usize, lanes: &[Lane], step: &Cost) {
        let layout = self.map.surfaces[surface].id.clone();
        for (n, lane) in lanes.iter().enumerate() {
            let path = format!("{path}/shape/lanes/{n}");
            if lane.spots.len() < 2 {
                let text = "A lane needs at least two spots.";
                self.problem(format!("{path}/spots"), "BAD_LANE", text);
                continue;
            }
            let mut found = Vec::new();
            for (s, spot) in lane.spots.iter().enumerate() {
                match self.map.index.get(&format!("{layout}/{spot}")) {
                    Some(&at) => found.push(at),
                    None => {
                        let text = format!("This layout has no spot {spot}.");
                        self.problem(format!("{path}/spots/{s}"), "UNKNOWN_PLACE", text);
                    }
                }
            }
            if found.len() != lane.spots.len() {
                continue;
            }
            if lane.loops {
                found.push(found[0]);
            }
            for pair in found.windows(2) {
                if pair[0] == pair[1] {
                    let text = "A spot cannot lead to itself.";
                    self.problem(format!("{path}/spots"), "BAD_LANE", text);
                    continue;
                }
                self.cross(pair[0], pair[1], Made::Joined, step.clone());
                if lane.both_ways {
                    self.cross(pair[1], pair[0], Made::Joined, step.clone());
                }
            }
        }
    }

    /// Checks every kind of tile, laid or not.
    fn tile_kinds(&mut self, tiles: &[Tile]) {
        let mut seen = HashSet::new();
        for (n, tile) in tiles.iter().enumerate() {
            let path = format!("/tiles/{n}");
            self.check_id(&path, &tile.id);
            if !seen.insert(&tile.id) {
                let text = format!("There are two tiles {}.", tile.id);
                self.problem(format!("{path}/id"), "DUPLICATE_ID", text);
            }
            let around = sides(tile.grid);
            let cells: HashSet<Cell> = tile.cells.iter().copied().collect();
            let near = |n: i64| n.unsigned_abs() <= MAX_ROWS as u64;
            if cells.is_empty() || cells.len() != tile.cells.len() {
                let text = "A tile covers at least one cell, and each cell once.";
                self.problem(format!("{path}/cells"), "BAD_TILE", text);
            }
            if !cells.iter().all(|c| near(c.across) && near(c.down)) {
                let text = format!("A cell may be at most {MAX_ROWS} from the first.");
                self.problem(format!("{path}/cells"), "BAD_TILE", text);
                continue;
            }
            let mut spots = HashSet::new();
            for (s, spot) in tile.spots.iter().enumerate() {
                let path = format!("{path}/spots/{s}");
                self.check_id(&path, &spot.id);
                if !spots.insert(spot.id.as_str()) {
                    let text = format!("There are two of {}.", spot.id);
                    self.problem(format!("{path}/id"), "DUPLICATE_ID", text);
                }
                if spot.at.is_some() || spot.gone {
                    let text = "A spot on a tile has no point and cannot be a hole.";
                    self.problem(path, "BAD_TILE", text);
                }
            }
            let mut links = HashSet::new();
            for (l, link) in tile.links.iter().enumerate() {
                let path = format!("{path}/links/{l}");
                self.check_id(&path, &link.id);
                if !links.insert(&link.id) {
                    let text = format!("There are two links {}.", link.id);
                    self.problem(format!("{path}/id"), "DUPLICATE_ID", text);
                }
                for (end, spot) in [("from", &link.from), ("to", &link.to)] {
                    if !spots.contains(spot.as_str()) {
                        let text = format!("This tile has no spot {spot}.");
                        self.problem(format!("{path}/{end}"), "UNKNOWN_PLACE", text);
                    }
                }
            }
            let mut ports = HashSet::new();
            for (p, port) in tile.ports.iter().enumerate() {
                let path = format!("{path}/ports/{p}");
                let Some(&(x, y)) = around.get(usize::from(port.side)) else {
                    let text = format!("A side is from 0 to {}.", around.len() - 1);
                    self.problem(format!("{path}/side"), "BAD_PORT", text);
                    continue;
                };
                let faces = Cell {
                    across: port.cell.across.saturating_add(x),
                    down: port.cell.down.saturating_add(y),
                };
                if !cells.contains(&port.cell) || cells.contains(&faces) {
                    let text = "A port sits on a cell of the tile and faces off it.";
                    self.problem(format!("{path}/cell"), "BAD_PORT", text);
                }
                if !ports.insert((port.cell, port.side)) {
                    self.problem(&path, "BAD_PORT", "This side already has a port.");
                }
                if port.kind.is_empty() {
                    let text = "A port needs a kind, such as road.";
                    self.problem(format!("{path}/kind"), "BAD_PORT", text);
                }
                let spot = port.spot.as_deref();
                if spot.is_some_and(|spot| !spots.contains(spot)) {
                    let text = "This port leads to a spot that the tile does not have.";
                    self.problem(format!("{path}/spot"), "UNKNOWN_PLACE", text);
                }
            }
            if tile
                .turns
                .iter()
                .any(|turn| usize::from(*turn) >= around.len())
            {
                let text = format!("A turn is from 0 to {}.", around.len() - 1);
                self.problem(format!("{path}/turns"), "BAD_TILE", text);
            }
        }
    }

    fn laid_tiles(&mut self, board: &Board, live: &'a Live) {
        let kinds: HashMap<&str, (usize, &Tile)> = (board.tiles.iter().enumerate())
            .map(|(n, tile)| (tile.id.as_str(), (n, tile)))
            .collect();
        let mut ids = HashSet::new();
        // Which tile covers each cell, and what shows on its sides.
        let mut covered: HashMap<(usize, i64, i64), usize> = HashMap::new();
        let mut doors: HashMap<(usize, i64, i64, usize), Door> = HashMap::new();
        for (n, laid) in live.tiles.iter().enumerate() {
            let path = format!("/live/tiles/{n}");
            self.check_id(&path, &laid.id);
            if !ids.insert((laid.layout.as_str(), laid.id.as_str())) {
                let text = format!("There are two laid tiles {}.", laid.id);
                self.problem(format!("{path}/id"), "DUPLICATE_ID", text);
                continue;
            }
            let Some(&(kind, tile)) = kinds.get(laid.tile.as_str()) else {
                let text = format!("This board has no tile {}.", laid.tile);
                self.problem(format!("{path}/tile"), "UNKNOWN_TILE", text);
                continue;
            };
            let surfaces = &self.map.surfaces;
            let surface = surfaces.iter().position(|row| row.id == laid.layout);
            let shape = surface.map(|at| (at, surfaces[at].shape.clone()));
            let Some((surface, shape)) = shape else {
                let text = format!("This board has no layout {}.", laid.layout);
                self.problem(format!("{path}/layout"), "UNKNOWN_LAYOUT", text);
                continue;
            };
            let Shape::Tiles {
                columns,
                rows,
                grid,
                ..
            } = shape
            else {
                let text = format!("Tiles cannot be laid on {}.", laid.layout);
                self.problem(format!("{path}/layout"), "WRONG_GRID", text);
                continue;
            };
            if grid != tile.grid {
                let text = format!("{} does not fit this kind of grid.", tile.id);
                self.problem(format!("{path}/tile"), "WRONG_GRID", text);
                continue;
            }
            let around = sides(grid);
            let allowed = tile.turns.is_empty() || tile.turns.contains(&laid.turn);
            if usize::from(laid.turn) >= around.len() || !allowed {
                let text = format!("{} cannot be laid with this turn.", tile.id);
                self.problem(format!("{path}/turn"), "BAD_TURN", text);
                continue;
            }
            let (column, row) = (i64::from(laid.column), i64::from(laid.row));
            let first = match grid {
                Grid::Squares => (column - 1, row - 1),
                Grid::Hexes => hex_from_grid(Stagger::Rows, column, row),
            };
            let on_board = |cell: Cell| {
                let (a, b) = turned(grid, (cell.across, cell.down), laid.turn);
                (first.0 + a, first.1 + b)
            };
            let mut fits = true;
            for cell in &tile.cells {
                let (a, b) = on_board(*cell);
                let (c, r) = grid_from_cell(grid, (a, b));
                let inside = (1..=i64::from(columns)).contains(&c);
                if !inside || !(1..=i64::from(rows)).contains(&r) {
                    self.problem(&path, "OFF_BOARD", format!("{} is off the grid.", laid.id));
                    fits = false;
                    break;
                }
                if let Some(other) = covered.insert((surface, a, b), n) {
                    let other = &live.tiles[other].id;
                    let text = format!("{} and {other} cover the same cell.", laid.id);
                    self.problem(&path, "OVERLAP", text);
                    fits = false;
                    break;
                }
            }
            if !fits || !laid.revealed {
                continue;
            }
            let prefix = format!("{}.", laid.id);
            let mut spots = HashMap::new();
            for (s, spot) in tile.spots.iter().enumerate() {
                let path = format!("/tiles/{kind}/spots/{s}");
                if let Some(at) = self.place(&path, surface, &prefix, spot, None) {
                    spots.insert(spot.id.as_str(), at);
                }
            }
            for (l, link) in tile.links.iter().enumerate() {
                let ends = (spots.get(link.from.as_str()), spots.get(link.to.as_str()));
                if let (Some(&from), Some(&to)) = ends {
                    let name = format!("{}/{prefix}{}", laid.layout, link.id);
                    self.link(&format!("/tiles/{kind}/links/{l}"), name, link, from, to);
                }
            }
            for port in &tile.ports {
                let side = usize::from(port.side);
                if side < around.len() {
                    let (a, b) = on_board(port.cell);
                    let side = (side + usize::from(laid.turn)) % around.len();
                    let place = port.spot.as_deref().and_then(|id| spots.get(id)).copied();
                    let kind = port.kind.as_str();
                    doors.insert((surface, a, b, side), Door { kind, place });
                }
            }
        }
        let shown =
            |at: &(usize, i64, i64)| covered.get(at).copied().filter(|&n| live.tiles[n].revealed);
        let mut all: Vec<_> = covered.keys().copied().collect();
        all.sort_unstable();
        for (surface, a, b) in all {
            let Shape::Tiles {
                grid, sides: rule, ..
            } = self.map.surfaces[surface].shape
            else {
                continue;
            };
            let Some(here) = shown(&(surface, a, b)) else {
                continue;
            };
            let around = sides(grid);
            for (side, (x, y)) in around.iter().enumerate() {
                let facing = (surface, a + x, b + y);
                let Some(there) = shown(&facing).filter(|there| *there != here) else {
                    continue;
                };
                let other = (side + around.len() / 2) % around.len();
                let mine = doors.get(&(surface, a, b, side));
                let theirs = doors.get(&(facing.0, facing.1, facing.2, other));
                let same = mine.map(|door| door.kind) == theirs.map(|door| door.kind);
                if !same {
                    if rule == Sides::Match && here > there {
                        let (one, two) = (&live.tiles[here].id, &live.tiles[there].id);
                        let text = format!("The sides of {one} and {two} do not match.");
                        self.problem(format!("/live/tiles/{here}"), "MISMATCH", text);
                    }
                    continue;
                }
                let ends = (mine.and_then(|d| d.place), theirs.and_then(|d| d.place));
                if let (Some(from), Some(to)) = ends {
                    let step = self.map.surfaces[surface].step.clone();
                    self.cross(from, to, Made::Joined, step);
                }
            }
        }
    }

    fn link(&mut self, path: &str, name: String, link: &Link, from: usize, to: usize) {
        if from == to {
            self.problem(path, "BAD_LINK", "A place cannot lead to itself.");
            return;
        }
        let marks = self.marks(&link.marks);
        let written = link.price.as_ref();
        let written = written.map(|price| self.cost(&format!("{path}/price"), price));
        let back = (!link.one_way).then_some((to, from));
        for (from, to) in [(from, to)].into_iter().chain(back) {
            let surface = self.map.places[from].surface;
            // A measured layout's step is a price for length, not for a crossing.
            let step = match self.map.surfaces[surface].shape {
                Shape::Measured { .. } => self.map.kinds.iter().map(|_| 0).collect(),
                _ => self.map.surfaces[surface].step.clone(),
            };
            let row = self.map.out[from].len();
            self.named
                .entry(name.clone())
                .or_default()
                .push((from, row));
            self.map.out[from].push(Crossing {
                name: Some(name.clone()),
                to,
                made: Made::Joined,
                price: written.clone().unwrap_or(step),
                open: link.open,
                sees: link.sees,
                cover: link.cover,
                marks: marks.clone(),
            });
        }
    }

    /// A place may be missing without fault only where tiles bring the places.
    fn may_be_missing(&self, place: &str) -> bool {
        let layout = place.split('/').next().unwrap_or_default();
        let found = self.map.surfaces.iter().find(|row| row.id == layout);
        found.is_some_and(|row| matches!(row.shape, Shape::Tiles { .. })) && place.contains('/')
    }

    fn ends(&mut self, path: &str, link: &'a Link) -> Option<(usize, usize)> {
        let mut known = [None, None];
        for (n, (end, place)) in [("from", &link.from), ("to", &link.to)].iter().enumerate() {
            known[n] = self.map.index.get(*place).copied();
            if known[n].is_none() && !self.may_be_missing(place) {
                let text = format!("This board has no place {place}.");
                self.problem(format!("{path}/{end}"), "UNKNOWN_PLACE", text);
            }
        }
        let both = known[0].zip(known[1]);
        if both.is_none() {
            self.waiting.insert(&link.id);
        }
        both
    }

    fn written_crossings(&mut self, board: &'a Whole) {
        let mut names = HashSet::new();
        let rows = board.edges.iter().map(|(n, row)| (true, n, row));
        let links = board.links.iter().map(|(n, row)| (false, n, row));
        for (edge, n, row) in rows.chain(links) {
            let path = match edge {
                true => format!("/edges/{n}"),
                false => format!("/links/{n}"),
            };
            // A copy's own rows join two checked words with a dot.
            let words = row.id.splitn(2, '.');
            if !words.into_iter().all(plain_word) {
                self.check_id(&path, "");
            }
            if !names.insert(&row.id) {
                let text = format!("There are two crossings {}.", row.id);
                self.problem(format!("{path}/id"), "DUPLICATE_ID", text);
                continue;
            }
            let Some((from, to)) = self.ends(&path, row) else {
                continue;
            };
            if !edge {
                self.link(&path, row.id.clone(), row, from, to);
                continue;
            }
            let back = (!row.one_way).then_some((to, from));
            for (from, to) in [(from, to)].into_iter().chain(back) {
                self.edge(&path, row, from, to);
            }
        }
    }

    fn edge(&mut self, path: &str, edge: &Link, from: usize, to: usize) {
        if !self.edged.insert((from, to)) {
            let text = "Another edge already changes this crossing.";
            self.problem(path, "CONTRADICTION", text);
            return;
        }
        let plain = |row: &Crossing| row.to == to && row.name.is_none();
        let Some(at) = self.map.out[from].iter().position(plain) else {
            // A lane may run one way only, so its edge has no way back to change.
            let other_way = self.map.out[to].iter().any(|row| row.to == from);
            // Two laid tiles may be turned away from each other for now.
            let laid = self.may_be_missing(&edge.from);
            if !laid && (edge.one_way || !other_way) {
                let (from, to) = (&edge.from, &edge.to);
                let text = format!("{from} and {to} are not neighbours. Use a link to join them.");
                self.problem(path, "NOT_NEIGHBOURS", text);
            }
            return;
        };
        let price = edge.price.as_ref();
        let price = price.map(|price| self.cost(&format!("{path}/price"), price));
        let marks = self.marks(&edge.marks);
        let row = &mut self.map.out[from][at];
        row.name = Some(edge.id.clone());
        row.open = edge.open;
        row.sees = edge.sees;
        row.cover = edge.cover;
        row.marks = marks;
        if let Some(price) = price {
            row.price = price;
        }
        let places = self.named.entry(edge.id.clone()).or_default();
        places.push((from, at));
    }

    fn changes(&mut self, live: &Live) {
        for (id, change) in &live.crossings {
            let path = format!("/live/crossings/{id}");
            let mut found = self.named.get(id).cloned().unwrap_or_default();
            if let Some((from, to)) = id.split_once('>').filter(|_| found.is_empty()) {
                let ends = self.map.index.get(from).zip(self.map.index.get(to));
                if let Some((&from, &to)) = ends {
                    let plain = |row: &Crossing| row.to == to && row.name.is_none();
                    let at = self.map.out[from].iter().position(plain);
                    found.extend(at.map(|at| (from, at)));
                } else if [from, to].iter().any(|place| self.may_be_missing(place)) {
                    continue;
                }
            }
            // The link of a tile that is not shown is named after its layout.
            let later = self.waiting.contains(id.as_str()) || self.may_be_missing(id);
            if found.is_empty() && !later {
                self.problem(
                    &path,
                    "UNKNOWN_CROSSING",
                    format!("There is no crossing {id}."),
                );
            }
            let price = change.price.as_ref();
            let price = price.map(|price| self.cost(&format!("{path}/price"), price));
            for (from, at) in found {
                let row = &mut self.map.out[from][at];
                row.open = change.open.unwrap_or(row.open);
                if let Some(price) = &price {
                    row.price = price.clone();
                }
            }
        }
    }

    fn pieces(&mut self, live: &Live) {
        let mut ids = HashSet::new();
        for (n, piece) in live.pieces.iter().enumerate() {
            let path = format!("/live/pieces/{n}");
            if piece.id.is_empty() || !ids.insert(&piece.id) {
                let text = "Every piece needs an id of its own.";
                self.problem(format!("{path}/id"), "DUPLICATE_ID", text);
            }
            if !(0..=MAX_COORDINATE).contains(&piece.radius) {
                let text = format!("A base is from 0 to {MAX_COORDINATE}.");
                self.problem(format!("{path}/radius"), "BAD_SIZE", text);
            }
            match self.map.find(&piece.at) {
                Ok((place, point)) => {
                    if let Some(place) = place {
                        self.map.on[place].push(self.map.pieces.len());
                    }
                    let piece = piece.clone();
                    self.map.pieces.push(Stood { piece, point });
                }
                Err(refusal) => self.problem(format!("{path}/at"), refusal.code, refusal.message),
            }
        }
    }

    fn regions(&mut self, board: &Whole) {
        let mut ids = HashSet::new();
        for (n, region) in &board.regions {
            let path = format!("/regions/{n}");
            if region.id.is_empty() || !ids.insert(&region.id) {
                let text = "Every region needs an id of its own.";
                self.problem(format!("{path}/id"), "DUPLICATE_ID", text);
            }
            let mut places = Vec::new();
            for (p, place) in region.places.iter().enumerate() {
                match self.map.index.get(place) {
                    Some(&at) => places.push(at),
                    None if self.may_be_missing(place) => {}
                    None => {
                        let text = format!("This board has no place {place}.");
                        self.problem(format!("{path}/places/{p}"), "UNKNOWN_PLACE", text);
                    }
                }
            }
            places.sort_unstable();
            places.dedup();
            self.map.regions.push((region.id.clone(), places));
        }
    }
}

impl Map {
    /// Reads a board as a game has it now. `Live::default()` checks the board
    /// alone. Every problem names the field to repair, under `/live` for a
    /// game's own part.
    pub fn new(board: &Board, live: &Live) -> Result<Map, Vec<Diagnostic>> {
        if let Some(problem) = too_large(board, live) {
            return Err(vec![problem]);
        }
        let mut problems = Vec::new();
        let whole = with_copies(board, &mut problems);
        let kinds: BTreeSet<&String> = prices(board, live).flat_map(|p| p.keys()).collect();
        if kinds.len() > MAX_KINDS || kinds.iter().any(|kind| kind.is_empty()) {
            let text = format!("A board may use at most {MAX_KINDS} kinds of price, each named.");
            return Err(vec![Diagnostic::error("", "BAD_PRICE", text)]);
        }
        let mut builder = Builder {
            map: Map {
                surfaces: Vec::new(),
                places: Vec::new(),
                index: HashMap::new(),
                cells: HashMap::new(),
                out: Vec::new(),
                pieces: Vec::new(),
                on: Vec::new(),
                kinds: kinds.into_iter().cloned().collect(),
                marks: Vec::new(),
                regions: Vec::new(),
            },
            problems,
            named: HashMap::new(),
            waiting: HashSet::new(),
            edged: HashSet::new(),
        };
        builder.check_id("", &board.id);
        if board.layouts.is_empty() {
            builder.problem("/layouts", "EMPTY", "A board needs at least one layout.");
        }
        for (at, named, layout) in &whole.layouts {
            let path = format!("/layouts/{at}");
            builder.layout(path, named, layout);
        }
        builder.tile_kinds(&board.tiles);
        // A wrong board is repaired first. Reading a game onto it would only
        // repeat its problems.
        if builder.problems.is_empty() {
            builder.laid_tiles(board, live);
        }
        builder.written_crossings(&whole);
        builder.regions(&whole);
        if builder.problems.is_empty() {
            builder.map.on = vec![Vec::new(); builder.map.places.len()];
            builder.changes(live);
            builder.pieces(live);
        }
        match builder.problems.is_empty() {
            true => Ok(builder.map),
            false => Err(builder.problems),
        }
    }

    /// The place or the exact point that a position names. A point that has a
    /// name is both.
    #[allow(clippy::type_complexity)]
    pub(super) fn find(
        &self,
        at: &Position,
    ) -> Result<(Option<usize>, Option<(usize, Point)>), Refusal> {
        match at {
            Position::Place(id) => {
                let place = self.place(id)?;
                let row = &self.places[place];
                Ok((Some(place), row.spot.at.map(|point| (row.surface, point))))
            }
            Position::Point { layout, x, y } => {
                let (surface, width, height) = self.table(layout)?;
                let point = Point { x: *x, y: *y };
                if !(0..=width).contains(x) || !(0..=height).contains(y) {
                    return Err(Refusal::new("OFF_BOARD", "That point is off the table."));
                }
                let here = |row: &Place| row.surface == surface && row.spot.at == Some(point);
                Ok((self.places.iter().position(here), Some((surface, point))))
            }
        }
    }

    pub(super) fn place(&self, id: &str) -> Result<usize, Refusal> {
        let text = || format!("This board has no place {id}.");
        let found = self.index.get(id).copied();
        found.ok_or_else(|| Refusal::new("UNKNOWN_PLACE", text()))
    }

    /// A measured layout by its id, with its width and height.
    pub(super) fn table(&self, layout: &str) -> Result<(usize, i64, i64), Refusal> {
        let at = self.surfaces.iter().position(|row| row.id == layout);
        match at.map(|at| (at, &self.surfaces[at].shape)) {
            Some((at, Shape::Measured { width, height, .. })) => Ok((at, *width, *height)),
            _ => {
                let text = format!("{layout} is not a measured layout of this board.");
                Err(Refusal::new("UNKNOWN_LAYOUT", text))
            }
        }
    }

    /// The cell as far beyond `over` as `over` is from `from`, in a straight line.
    pub(super) fn beyond(&self, from: &str, over: &str) -> Option<String> {
        let (from, over) = (self.place(from).ok()?, self.place(over).ok()?);
        let (one, two) = (&self.places[from], &self.places[over]);
        let ((a, b), (c, d)) = one.cell.zip(two.cell)?;
        let cell = (one.surface, 2 * c - a, 2 * d - b);
        let found = self
            .cells
            .get(&cell)
            .filter(|_| one.surface == two.surface)?;
        Some(self.places[*found].id.clone())
    }

    pub(super) fn crossing_id(&self, from: usize, crossing: &Crossing) -> String {
        let places = &self.places;
        let plain = || format!("{}>{}", places[from].id, places[crossing.to].id);
        crossing.name.clone().unwrap_or_else(plain)
    }

    pub(super) fn to_price(&self, kinds: &[String], cost: &[i64]) -> Price {
        let named = kinds.iter().cloned().zip(cost.iter().copied());
        named.collect()
    }

    /// Every place on the board now, in the order it was written.
    pub fn places(&self) -> impl Iterator<Item = &str> {
        self.places.iter().map(|place| place.id.as_str())
    }

    /// Every way straight out of a place, closed ones included.
    pub fn neighbours(&self, place: &str) -> Result<Vec<Neighbour>, Refusal> {
        let from = self.place(place)?;
        let rows = self.out[from].iter().map(|row| Neighbour {
            place: self.places[row.to].id.clone(),
            by: self.crossing_id(from, row),
            open: row.open,
        });
        Ok(rows.collect())
    }

    pub(super) fn all_pieces(&self) -> Vec<Piece> {
        self.pieces.iter().map(|row| row.piece.clone()).collect()
    }

    /// The pieces that stand on a place.
    pub fn pieces_on(&self, place: &str) -> Result<Vec<&Piece>, Refusal> {
        let place = self.place(place)?;
        let pieces = self.on[place].iter();
        Ok(pieces.map(|&n| &self.pieces[n].piece).collect())
    }
}
