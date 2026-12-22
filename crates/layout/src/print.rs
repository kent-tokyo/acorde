use crate::engine::build_rows;
use crate::{LayoutConfig, RowLayout, SpanMark, compute_layout, notation_density_units};
use acorde_core::{Barline, NoteAddr, PartGroupSymbol, Score, StyledText, TextStyle};
use serde::{Deserialize, Serialize};

mod glyphs;
pub use glyphs::*;
mod config;
pub use config::*;
mod result;
pub use result::*;
mod collect;
pub(crate) use collect::*;
mod publication;
use publication::*;
mod density;
use density::*;
mod measured;
pub use measured::*;
mod compute;
pub use compute::*;

#[cfg(test)]
mod tests;
