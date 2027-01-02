//! Boards: where a piece may stand, how it gets from one place to another and
//! what that costs.
//!
//! An author writes one [`Board`]. It holds one or more layouts: points joined
//! by links (which also make sections, tracks and lanes), squares, hexes, tiles
//! laid during play, or an open table measured in units. Links join places in
//! the same layout or in two layouts, so a board may have levels. [`Live`] is
//! what a game adds: pieces, laid tiles and crossings that changed.
//!
//! [`Map::new`] checks both and refuses a board that is wrong or too large. The
//! map then answers questions and changes nothing. A search that grows past its
//! limit is refused whole, so a short list is never shown as the full one.
//!
//! [`play`] binds this to a game: who has which pieces, and what a `board` step
//! may do. The answers use all of `Live`, hidden pieces included. Whoever shows one to a
//! seat must first take out what that seat may not know.

pub mod aim;
mod map;
pub mod measure;
mod measured;
mod model;
pub mod pick;
pub mod play;
mod route;
pub(crate) mod set;
mod sight;
mod space;
#[cfg(test)]
mod tests;
pub mod tiles;
pub mod unseen;
pub(crate) mod words;

pub use map::{Map, Neighbour};
pub use measured::Travel;
pub use model::*;
pub use route::{Arrival, Mover, Step};
pub use sight::Sight;
pub use space::Metric;

use serde::Serialize;
use std::fmt;

/// Why a question has no answer, or a move is not allowed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Refusal {
    /// Stable, so a page can look it up.
    pub code: &'static str,
    pub message: String,
    /// The step of the submitted path that failed, counted from 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
}

impl Refusal {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            step: None,
        }
    }

    fn at(mut self, step: usize) -> Self {
        self.step = Some(step);
        self
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.message)
    }
}
