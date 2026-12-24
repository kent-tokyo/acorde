//! Walks a `Score` + `LayoutResult` and emits pixel coordinates as SVG. No music-semantic
//! decisions are made here (row breaks, beam/tuplet grouping, courtesy vs. mandatory
//! accidentals all come from `acorde-layout`) — this module only converts already-decided
//! logical content into `x, y` and glyph strings.

use std::collections::HashMap;
use std::fmt::Write as _;

#[cfg(test)]
use acorde_core::Articulation;
use acorde_core::{
    Barline, Clef, Duration, Measure, Note, Score, StyledText, TablatureRhythmDisplay, TextStyle,
    TimeSignature, TimeSymbol,
};
use acorde_layout::{LayoutResult, SpanMark, notation_density_units};

use crate::annotations;
use crate::beams;
#[cfg(test)]
use crate::collision;
use crate::geometry;
use crate::glyphs::{self, f};
use crate::smufl;
use crate::tuplets;
use crate::{
    AddressBounds, HarmonyRangeMetadata, NoteSemanticMetadata, RenderAnnotation,
    RenderAnnotationError, RenderError, RenderMetadata, SVG_ANNOTATION_COLLISION_GAP_PX,
    SVG_CONTRACT_VERSION, ScoreTextMetadata, SvgAnnotation, SvgAnnotationCollisionPolicy,
    SvgAnnotationMetrics, SvgRenderConfig, SvgRenderOptions, TablatureChangeMetadata,
    TablatureStaffMetadata, TablatureTechniqueConnectionMetadata, TextAnnotation, tab_fret_metrics,
};
use crate::{spans, tab_technique};

mod scopes;
mod staff_facts;
pub(crate) use scopes::*;
mod row_geometry;
pub(crate) use row_geometry::*;
mod document;
pub(crate) use document::*;
mod metadata;
use metadata::*;
mod collect;
pub(crate) use collect::*;
mod annotation_collisions;
use annotation_collisions::*;
mod validate;
use validate::*;
mod part_groups;
use part_groups::*;
mod margins;
pub(crate) use margins::*;
mod navigation_text;
pub(crate) use navigation_text::*;
mod signatures;
use signatures::*;
mod barlines;
use barlines::*;
mod measure;
use measure::*;
mod columns;
pub(crate) use columns::*;
mod tuplet_lyric;
pub(crate) use tuplet_lyric::*;
mod beam_plan;
use beam_plan::*;
mod measure_text;
pub(crate) use measure_text::*;
mod spacing;
pub(crate) use spacing::*;
mod all_spans;
pub(crate) use all_spans::*;
mod slurs;
use slurs::*;
mod ties;
pub(crate) use ties::*;
mod note;
use note::*;
mod tab;
use tab::*;
mod note_marks;
pub(crate) use note_marks::*;
mod pitched;
use pitched::*;

/// Vertical distance between lyric verse lines, in staff spaces.
pub(crate) const LYRIC_VERSE_SPACING: f32 = 2.4;
pub(crate) const LYRIC_FONT_SIZE_U: f32 = 1.6;
/// Print-only lyric size, while screen SVGs retain the existing font size.
pub(crate) const PRINT_LYRIC_FONT_SIZE_U: f32 = 1.9;
thread_local! {
    static MEASURED_MEASURE_LIMIT_U: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    static MEASURED_LINE_FACTOR: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
    static CONDENSE_EMPTY_STAVES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CONDENSE_KEEPS_OPENING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ROW_TEXT_END_X: std::cell::Cell<f32> = const { std::cell::Cell::new(f32::INFINITY) };
    /// Whether the pedal line being drawn hides its "Ped." (MusicXML `sign="no"`):
    /// it starts with a hook instead, as a bracket.
    static PEDAL_LINE_UNSIGNED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ROW_RUN_ON_TEXTS: std::cell::RefCell<Vec<(usize, acorde_layout::GlyphPlacement)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Each drawn bar's shared beat grid, `(part, measure) -> [(beat, x)]`, from every staff
    /// of its part. A staff with no notes of its own in a bar (its music written across from
    /// the other staff) places its timed text on this grid.
    static PART_BEAT_GRIDS: std::cell::RefCell<PartBeatGrids> =
        std::cell::RefCell::new(HashMap::new());
}

type PartBeatGrids = HashMap<(usize, usize), Vec<(f64, f32)>>;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod piano_brace_tests;
