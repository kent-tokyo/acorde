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

/// Room a system needs besides its bars: clef, key and time signatures and margins.
const LYRIC_FIT_MARGIN_U: f32 = 14.0;

/// The most bars a system of a screen rendering holds, up to the requested number, with
/// every group's syllables side by side. Scores without lyrics keep the requested number.
/// A bar too wide for a whole system on its own is not counted: fewer bars cannot help it.
pub(crate) fn lyric_fitting_measures_per_system(
    score: &Score,
    options: &SvgRenderOptions,
) -> usize {
    let requested = options.measures_per_system.max(1);
    let room = options.width / options.staff_size - LYRIC_FIT_MARGIN_U;
    let demand: Vec<f32> = (0..score.measure_count())
        .map(|measure| lyric_text_width_u(score, measure))
        .map(|width| if width > room { 0.0 } else { width })
        .collect();
    if demand.iter().all(|&width| width <= 0.0) {
        return requested;
    }
    (2..=requested)
        .rev()
        .find(|&count| {
            demand
                .chunks(count)
                .all(|system| system.iter().sum::<f32>() <= room)
        })
        .unwrap_or(1)
}

/// The width of a bar's syllables set side by side, in its widest voice.
fn lyric_text_width_u(score: &Score, measure: usize) -> f32 {
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure))
        .flat_map(|bar| &bar.voices)
        .map(|voice| {
            voice
                .iter()
                .filter_map(|note| {
                    note.lyric
                        .iter()
                        .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
                        .map(|lyric| {
                            lyric_collision_width_with_char_width_u(&lyric.text, LYRIC_CHAR_WIDTH_U)
                        })
                        .reduce(f32::max)
                })
                .sum::<f32>()
        })
        .fold(0.0, f32::max)
}
