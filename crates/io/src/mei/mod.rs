//! Explicit MEI interoperability boundary.
//!
//! The supported subset is intentionally small and loss-aware: score title, measures, multiple
//! staves, up to four layers per measure, pitched notes, rests, accidentals, tuplets, and
//! power-of-two durations. Other MEI content is not represented by the canonical `Score` and is
//! therefore outside this API.

use crate::chord_label::parse_chord_label;
use crate::{Diagnostic, Error, ImportReport};
use acorde_core::{
    AccidentalDisplay, Articulation, Barline, BeamState, ChordBarre, ChordDefinition,
    ChordDefinitionMember, ChordSymbol, Clef, Duration, Dynamic, FiguredBassFigure, HairpinKind,
    KeySignature, Measure, Note, NoteAddr, OttavaKind, Part, PartGroup, PartGroupSymbol, Pitch,
    Score, Staff, StaffGroup, Step, StyledText, TextStyle, TimeSignature, TupletInfo,
    compute_beams,
};
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;
use std::collections::{HashMap, HashSet};

mod values;
use values::*;
mod diagnostics;
use diagnostics::*;
mod parse;
pub use parse::*;
mod serialize;
pub use serialize::*;
mod irregular;
use irregular::*;
mod export_diagnostics;
pub use export_diagnostics::*;

const MAX_MEI_BYTES: usize = 64 * 1024 * 1024;
const MAX_MEI_ELEMENTS: usize = 500_000;
const MAX_MEI_MEASURES: usize = 10_000;
const MAX_MEI_NOTES: usize = 100_000;
const MAX_MEI_DIAGNOSTICS: usize = 1_024;
const MAX_MEI_STAVES: usize = 32;

#[cfg(test)]
mod tests;
