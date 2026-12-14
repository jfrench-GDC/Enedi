//! Rollable dice, in three layers that know nothing of each other's insides:
//!
//! - `geometry`: the solid — vertices, faces, orientation, the reading face.
//! - `appearance`: ink, fill, rim, engraving (`Pattern`) and wear over a body.
//! - `content`: what is printed on the reading face, and where it sits.
//!
//! The engine settles the result first; the renderer only turns the die toward it. The
//! same three layers draw the player table, forge, roll tray, die chart, sheet and rules editor.

mod appearance;
mod art;
mod content;
mod geometry;

pub use appearance::*;
pub use art::dicebound_face;
pub use content::*;
pub use geometry::*;
