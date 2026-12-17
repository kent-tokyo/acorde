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

/// While alive, the bars' shared beat grids are recorded; dropping it clears them.
struct PartBeatGridScope;

impl PartBeatGridScope {
    fn new() -> Self {
        PART_BEAT_GRIDS.with(|grids| grids.borrow_mut().clear());
        Self
    }
}

impl Drop for PartBeatGridScope {
    fn drop(&mut self) {
        PART_BEAT_GRIDS.with(|grids| grids.borrow_mut().clear());
    }
}

fn part_beat_grid(part: usize, measure_idx: usize) -> Vec<(f64, f32)> {
    PART_BEAT_GRIDS.with(|grids| {
        grids
            .borrow()
            .get(&(part, measure_idx))
            .cloned()
            .unwrap_or_default()
    })
}

/// While alive, measured print compresses a single measure wider than `limit_u` staff
/// spaces (the narrowest system's room for notes) so that it fits a system alone.
pub(crate) struct MeasuredMeasureLimitScope(Option<f32>);

impl MeasuredMeasureLimitScope {
    pub(crate) fn new(limit_u: f32) -> Self {
        Self(MEASURED_MEASURE_LIMIT_U.with(|cell| cell.replace(Some(limit_u))))
    }
}

impl Drop for MeasuredMeasureLimitScope {
    fn drop(&mut self) {
        MEASURED_MEASURE_LIMIT_U.with(|cell| cell.set(self.0));
    }
}

/// While alive, measured print sets the white between neighbouring columns at
/// `factor` of its measured minimum (see `tighten_to_save_a_page`).
pub(crate) struct MeasuredLineFactorScope(f32);

impl MeasuredLineFactorScope {
    pub(crate) fn new(factor: f32) -> Self {
        Self(MEASURED_LINE_FACTOR.with(|cell| cell.replace(factor)))
    }
}

impl Drop for MeasuredLineFactorScope {
    fn drop(&mut self) {
        MEASURED_LINE_FACTOR.with(|cell| cell.set(self.0));
    }
}

/// While alive, measured print condenses systems: a cutaway staff that a system leaves
/// empty gives up its vertical slot instead of keeping it, as in opera and choral scores
/// printed with empty staves hidden.
/// The right end of the row whose measure words are being placed. Words that run
/// on past their bar (see `measured_measure_spacing_u`) move left to end there.
/// It also collects the words that run on past their bar in this row, so that the
/// words of the bars they cover stack clear of them.
struct RowTextEndScope(f32, Vec<(usize, acorde_layout::GlyphPlacement)>);

impl RowTextEndScope {
    fn new(end_x: f32) -> Self {
        Self(
            ROW_TEXT_END_X.with(|cell| cell.replace(end_x)),
            ROW_RUN_ON_TEXTS.with(|cell| std::mem::take(&mut *cell.borrow_mut())),
        )
    }
}

impl Drop for RowTextEndScope {
    fn drop(&mut self) {
        ROW_TEXT_END_X.with(|cell| cell.set(self.0));
        ROW_RUN_ON_TEXTS.with(|cell| *cell.borrow_mut() = std::mem::take(&mut self.1));
    }
}

pub(crate) struct CondenseEmptyStavesScope(bool, bool);

impl CondenseEmptyStavesScope {
    pub(crate) fn new() -> Self {
        Self::with_opening(false)
    }

    /// Condense every system but the score's first, which names every staff
    /// in full, as large vocal and orchestral scores are printed.
    pub(crate) fn keeping_opening() -> Self {
        Self::with_opening(true)
    }

    fn with_opening(keep: bool) -> Self {
        Self(
            CONDENSE_EMPTY_STAVES.with(|cell| cell.replace(true)),
            CONDENSE_KEEPS_OPENING.with(|cell| cell.replace(keep)),
        )
    }
}

impl Drop for CondenseEmptyStavesScope {
    fn drop(&mut self) {
        CONDENSE_EMPTY_STAVES.with(|cell| cell.set(self.0));
        CONDENSE_KEEPS_OPENING.with(|cell| cell.set(self.1));
    }
}

pub(crate) fn condense_empty_staves() -> bool {
    CONDENSE_EMPTY_STAVES.with(std::cell::Cell::get)
}

/// Whether every system names its staves: a condensed score whose systems keep
/// different staves from the first. One condensed only after a full first system
/// labels its systems as an uncondensed score does.
pub(crate) fn condense_labels_every_system() -> bool {
    condense_empty_staves() && !CONDENSE_KEEPS_OPENING.with(std::cell::Cell::get)
}

/// Whether a system is the opening one that a score condensed after its first
/// system prints in full.
fn condensed_opening_kept(measure_indices: &[usize]) -> bool {
    CONDENSE_KEEPS_OPENING.with(std::cell::Cell::get) && measure_indices.contains(&0)
}

/// Per staff reference, whether a condensed system drops it: an empty cutaway staff.
/// One staff always stays, so a system of rests keeps its first staff.
pub(crate) fn row_hidden_staves(
    score: &Score,
    refs: &[(usize, usize)],
    measure_indices: &[usize],
) -> Vec<bool> {
    if !condense_empty_staves() || condensed_opening_kept(measure_indices) {
        return vec![false; refs.len()];
    }
    let mut hidden: Vec<bool> = refs
        .iter()
        .map(|&(p, s)| {
            let staff = &score.parts[p].staves[s];
            staff.presentation.cutaway && !staff_has_visible_content(staff, measure_indices)
        })
        .collect();
    if hidden.iter().all(|&h| h)
        && let Some(first) = hidden.first_mut()
    {
        *first = false;
    }
    hidden
}

fn measured_measure_limit_u() -> Option<f32> {
    MEASURED_MEASURE_LIMIT_U.with(std::cell::Cell::get)
}

pub(crate) fn measured_print_active() -> bool {
    #[cfg(feature = "font-metrics")]
    {
        crate::font_metrics::print_active()
    }
    #[cfg(not(feature = "font-metrics"))]
    {
        false
    }
}

pub(crate) fn print_lyric_font_size_u() -> f32 {
    if measured_print_active() {
        2.25
    } else {
        PRINT_LYRIC_FONT_SIZE_U
    }
}

/// Height a syllable rises above its baseline, in staff spaces: its tallest letters
/// (ascenders, capitals) reach about 0.71 em and an accented capital 0.87 em, so
/// 0.75 em keeps every letter clear of the stem tips and marks above the words.
pub(crate) fn print_lyric_ascent_u() -> f32 {
    if measured_print_active() {
        0.75 * print_lyric_font_size_u()
    } else {
        print_lyric_font_size_u()
    }
}

pub(crate) fn lyric_verse_spacing_u() -> f32 {
    if measured_print_active() {
        2.5
    } else {
        LYRIC_VERSE_SPACING
    }
}
/// Font size of directions, chord symbols and other annotation text, in staff spaces.
pub(crate) const ANNOTATION_FONT_SIZE_U: f32 = 1.0;
/// Estimated advance of one annotation-text character, in staff spaces.
pub(crate) const ANNOTATION_CHAR_WIDTH_U: f32 = 0.58;
pub(crate) fn annotation_font_size_u() -> f32 {
    if measured_print_active() {
        1.8
    } else {
        ANNOTATION_FONT_SIZE_U
    }
}

pub(crate) fn annotation_text_width_u(text: &str) -> f32 {
    #[cfg(feature = "font-metrics")]
    if let Some(width) = crate::font_metrics::print_text_width(text, annotation_font_size_u()) {
        return width;
    }
    text.chars().count() as f32 * ANNOTATION_CHAR_WIDTH_U * annotation_font_size_u()
        / ANNOTATION_FONT_SIZE_U
}
const LYRIC_CHAR_WIDTH_U: f32 = 0.91;
pub(crate) const PRINT_LYRIC_CHAR_WIDTH_U: f32 = 1.08;
const LYRIC_WIDTH_PADDING_U: f32 = 1.0;
const LEFT_MARGIN_U: f32 = 1.0;
const RIGHT_MARGIN_U: f32 = 1.0;
// Minimum breathing room; content_margins() expands these values for extreme pitches and
// annotation stacks instead of clipping them into a fixed page box.
const TOP_MARGIN_U: f32 = 8.0;
const BOTTOM_MARGIN_U: f32 = 7.0;
const SYSTEM_GAP_U: f32 = 9.0; // extra gap between the last staff of a system and the next
const STAFF_HEIGHT_U: f32 = 4.0; // top line to bottom line
const HEADER_GAP_U: f32 = 0.4;
const MEASURE_PAD_U: f32 = 0.85; // padding at each end of a measure's content area (clears a notehead)
/// How much farther right than its notehead an unbeamed up-stem flag reaches at a rest's
/// height, beyond the white the column plan already keeps between neighbouring ink.
const FLAG_REACH_U: f32 = 0.3;
const VOICE_SEPARATION_U: f32 = 0.65; // minimum center-to-center separation for simultaneous voices
// A second in a chord puts one head on the other side of the stem: one head width, less the
// shared stem line.
const CHORD_SECOND_SHIFT_U: f32 = 2.0 * glyphs::NOTEHEAD_RX_U * 0.92;
const GRACE_SCALE: f32 = 0.68;
// Grace notes are drawn at `GRACE_SCALE`, but still need their own horizontal
// footprint.  Keeping only a visual nudge from their zero-duration anchor made
// a grace head overlap the following full-size head.
const GRACE_NOTEHEAD_CLEARANCE_U: f32 =
    glyphs::NOTEHEAD_RX_U + glyphs::NOTEHEAD_RX_U * GRACE_SCALE + 0.18;
const CONSECUTIVE_GRACE_CLEARANCE_U: f32 = glyphs::NOTEHEAD_RX_U * GRACE_SCALE * 2.0 + 0.18;

/// Accidental lookup key: (part, staff, measure, voice, note_index, pitch_index).
type AccKey = (usize, usize, usize, usize, usize, usize);
pub(crate) type NoteKey = (usize, usize, usize, usize, usize);
pub(crate) type NotePoint = (f32, f32, bool, usize);

/// Hashes the small integer tuples that address notes. Their maps are internal to one
/// rendering, so they need no protection against chosen keys, and the default SipHash
/// cost a tenth of a long score's engraving time.
#[derive(Default, Clone, Copy)]
pub(crate) struct NoteKeyHasher(u64);

impl std::hash::Hasher for NoteKeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
}

pub(crate) type NoteKeyBuildHasher = std::hash::BuildHasherDefault<NoteKeyHasher>;
/// Placed note centres by note address.
pub(crate) type NotePointMap = HashMap<NoteKey, NotePoint, NoteKeyBuildHasher>;
/// Stem or beam tip heights by note address.
pub(crate) type NoteTipMap = HashMap<NoteKey, f32, NoteKeyBuildHasher>;

/// Placed note points with lookups by part and measure and by part and system row.
///
/// Span geometry asks, for every slur, which notes of one part lie in a measure range
/// or on one system. Scanning every placed note for each slur made long scores
/// quadratic; these indexes visit only the candidates. Lookups by key go through the
/// map, whose iteration order is unspecified, so no caller depends on visiting order.
#[derive(Default)]
pub(crate) struct NotePoints {
    map: NotePointMap,
    by_measure: HashMap<(usize, usize), Vec<NoteKey>, NoteKeyBuildHasher>,
    by_row: HashMap<(usize, usize), Vec<NoteKey>, NoteKeyBuildHasher>,
}

impl NotePoints {
    pub(crate) fn insert(&mut self, key: NoteKey, point: NotePoint) {
        let (part, _, measure, _, _) = key;
        match self.map.insert(key, point) {
            None => {
                self.by_measure
                    .entry((part, measure))
                    .or_default()
                    .push(key);
                self.by_row.entry((part, point.3)).or_default().push(key);
            }
            Some(old) if old.3 != point.3 => {
                if let Some(keys) = self.by_row.get_mut(&(part, old.3)) {
                    keys.retain(|k| *k != key);
                }
                self.by_row.entry((part, point.3)).or_default().push(key);
            }
            Some(_) => {}
        }
    }

    /// Forget every point placed in `measure`, as a measure is drawn again.
    pub(crate) fn remove_measure(&mut self, measure: usize) {
        self.map.retain(|&(_, _, m, _, _), _| m != measure);
        self.by_measure.retain(|&(_, m), _| m != measure);
        for keys in self.by_row.values_mut() {
            keys.retain(|&(_, _, m, _, _)| m != measure);
        }
    }

    /// Points of `part` placed in `measure`.
    pub(crate) fn in_measure(
        &self,
        part: usize,
        measure: usize,
    ) -> impl Iterator<Item = (&NoteKey, &NotePoint)> {
        self.by_measure
            .get(&(part, measure))
            .into_iter()
            .flatten()
            .filter_map(|key| self.map.get_key_value(key))
    }

    /// Points of `part` placed on system row `row`.
    pub(crate) fn in_row(
        &self,
        part: usize,
        row: usize,
    ) -> impl Iterator<Item = (&NoteKey, &NotePoint)> {
        self.by_row
            .get(&(part, row))
            .into_iter()
            .flatten()
            .filter_map(|key| self.map.get_key_value(key))
    }

    pub(crate) fn into_map(self) -> NotePointMap {
        self.map
    }
}

impl std::ops::Deref for NotePoints {
    type Target = NotePointMap;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl From<NotePointMap> for NotePoints {
    fn from(map: NotePointMap) -> Self {
        let mut points = Self::default();
        for (key, point) in map {
            points.insert(key, point);
        }
        points
    }
}

struct DeferredMeasureText {
    part: usize,
    staff: usize,
    measure: usize,
    row: usize,
    total_beats: f64,
    content_x0: f32,
    x: f32,
    bottom_y: f32,
    width: f32,
    semantic_placements: Vec<acorde_layout::GlyphPlacement>,
    measure_body: String,
}

/// Physical print placement of the already chosen logical rows. Coordinates are in renderer
/// pixels; the caller converts them to millimetres in the page SVG viewport.
pub(crate) struct PrintRowPlacement<'a> {
    pub row_tops_px: &'a [f32],
    pub row_width_factors: &'a [f32],
    pub row_left_offsets_px: &'a [f32],
    pub canvas_height_px: f32,
    pub row_staff_gaps_u: Option<&'a [Vec<f32>]>,
    pub row_lyric_baselines_u: Option<&'a [Vec<f32>]>,
}

#[derive(Clone)]
pub(crate) struct MeasuredRowGeometry {
    pub top_u: f32,
    pub system_u: f32,
    pub bottom_u: f32,
    pub gaps_u: Vec<f32>,
    pub minimum_gaps_u: Vec<f32>,
    pub lyric_baselines_u: Vec<f32>,
    /// Staves a condensed system leaves out (see `CondenseEmptyStavesScope`).
    pub hidden: Vec<bool>,
}

/// Measures system rows of one score. Each row is measured on a copy of the score
/// holding only that row's measures; the copy's other fields come from one skeleton
/// built for the score, rather than from cloning every measure of the score per row.
pub(crate) struct RowGeometrySource<'a> {
    score: &'a Score,
    flagged: std::borrow::Cow<'a, Score>,
    skeleton: std::cell::OnceCell<Score>,
}

impl<'a> RowGeometrySource<'a> {
    pub(crate) fn new(score: &'a Score) -> Self {
        Self {
            score,
            flagged: score.with_legacy_spanner_flags(),
            skeleton: std::cell::OnceCell::new(),
        }
    }

    pub(crate) fn geometry(
        &self,
        row: &acorde_layout::RowLayout,
    ) -> Result<MeasuredRowGeometry, RenderError> {
        let skeleton = self.skeleton.get_or_init(|| {
            let mut skeleton = self.flagged.as_ref().clone();
            skeleton.spanners.clear();
            for staff in skeleton.parts.iter_mut().flat_map(|part| &mut part.staves) {
                staff.measures = Vec::new();
            }
            skeleton
        });
        measured_row_geometry_with(self.score, &self.flagged, skeleton.clone(), row)
    }
}

fn measured_row_geometry_with(
    score: &Score,
    flagged: &Score,
    mut selected: Score,
    row: &acorde_layout::RowLayout,
) -> Result<MeasuredRowGeometry, RenderError> {
    let Some(&first) = row.measure_indices.first() else {
        return Err(RenderError::EmptyScore);
    };
    for (p, part) in selected.parts.iter_mut().enumerate() {
        for (s, staff) in part.staves.iter_mut().enumerate() {
            let state = effective_state(score, p, s, first)?;
            staff.clef = state.clef;
            let source = &flagged.parts[p].staves[s].measures;
            staff.measures = row
                .measure_indices
                .iter()
                .filter_map(|&m| source.get(m).cloned())
                .collect();
        }
    }
    let all_refs = collect_staff_refs(&selected);
    let hidden = row_hidden_staves(score, &all_refs, &row.measure_indices);
    let lyric_baselines_u = all_refs
        .iter()
        .map(|&(p, s)| {
            let opening = effective_state(score, p, s, first).map_or(0, |state| state.key_fifths);
            staff_lyric_baseline_u(&selected.parts[p].staves[s], opening).0
        })
        .collect::<Vec<_>>();
    // A condensed system measures only the staves it keeps; a dropped staff has no
    // height and no gap of its own.
    for (&(p, s), &drop) in all_refs.iter().zip(&hidden) {
        if drop {
            selected.parts[p].staves[s].presentation.visible = false;
        }
    }
    let logical = acorde_layout::compute_layout(&selected, &acorde_layout::LayoutConfig::default());
    // Final per-staff ink reservations grow only the gap that needs room. A
    // score-wide hairpin maximum would unnecessarily enlarge every other gap.
    let kept_gaps_u = required_lyric_staff_gaps(&selected, 6.0);
    let refs = collect_staff_refs(&selected);
    if refs.is_empty() {
        return Err(RenderError::EmptyScore);
    }
    // The gap after each staff of the full list: a kept staff followed by another
    // kept staff keeps the gap measured between them; every other gap is empty.
    let mut kept = kept_gaps_u.iter().copied();
    let gaps_u: Vec<f32> = (0..hidden.len().saturating_sub(1))
        .map(|index| {
            if hidden[index] || hidden[index + 1..].iter().all(|&drop| drop) {
                0.0
            } else {
                kept.next().unwrap_or(0.0)
            }
        })
        .collect();
    let top_u = content_margins(&selected, &logical, &refs[..1]).0;
    let bottom_u = content_margins(&selected, &logical, &refs[refs.len() - 1..]).1;
    let system_u = refs
        .iter()
        .map(|&(p, s)| staff_height_u(score, p, s))
        .sum::<f32>()
        + gaps_u.iter().sum::<f32>();
    Ok(MeasuredRowGeometry {
        top_u,
        system_u,
        bottom_u,
        minimum_gaps_u: gaps_u.clone(),
        gaps_u,
        lyric_baselines_u,
        hidden,
    })
}

/// `opening_fifths` is the key in force before the staff's first measure.
fn staff_lyric_baseline_u(staff: &acorde_core::Staff, opening_fifths: i8) -> (f32, u8) {
    let mut baseline = 1.8 + print_lyric_ascent_u();
    let mut verses = 0;
    for index in 0..staff.measures.len() {
        for (note, low, high) in measure_note_positions(staff, index) {
            let last = note
                .additional_lyrics
                .iter()
                .filter(|v| !measured_print_active() || v.lyric.placement_above != Some(true))
                .map(|v| v.verse)
                .chain(
                    note.lyric
                        .as_ref()
                        .filter(|lyric| {
                            !measured_print_active() || lyric.placement_above != Some(true)
                        })
                        .map(|_| 1),
                )
                .max()
                .unwrap_or(0);
            verses = verses.max(last);
            let stem_down = !note.stem_up.unwrap_or(4 - low > high - 4);
            let reach = if stem_down {
                3.5
            } else {
                0.5 + lowest_accidental_drop_u(note, staff, index, low, opening_fifths)
            };
            baseline = baseline.max(-(low as f32) * 0.5 + reach + 0.6 + print_lyric_ascent_u());
        }
    }
    (baseline, verses)
}

/// Conservative upper lyric baseline, measured upward from the staff's top line.
fn staff_upper_lyric_baseline_u(part: &acorde_core::Part, target: usize) -> f32 {
    // A melisma may start on another staff and reach this staff without
    // another syllable, so reserve a usable lane for every staff in the part.
    let has_above = part.staves.iter().any(|staff| {
        staff
            .measures
            .iter()
            .flat_map(|m| &m.voices)
            .flatten()
            .any(|note| {
                note.lyric
                    .iter()
                    .chain(note.additional_lyrics.iter().map(|v| &v.lyric))
                    .any(|lyric| lyric.placement_above == Some(true))
            })
    });
    if !has_above {
        return 0.0;
    }
    let target_staff = &part.staves[target];
    let mut baseline = 8.0_f32;
    let mut clef = &target_staff.clef;
    for (measure_index, measure) in target_staff.measures.iter().enumerate() {
        if let Some(change) = &measure.clef {
            clef = change;
        }
        for (source, staff) in part.staves.iter().enumerate() {
            let Some(source_measure) = staff.measures.get(measure_index) else {
                continue;
            };
            for voice in &source_measure.voices {
                let mut beat = 0.0;
                for note in voice {
                    let note_clef = measure.clef_at(clef, beat);
                    beat += note.beats();
                    if note
                        .cross_staff
                        .as_ref()
                        .map_or(source, |cross| cross.target_staff)
                        != target
                        || note.is_rest
                        || note.pitches.is_empty()
                    {
                        continue;
                    }
                    let Ok(bottom) = geometry::clef_bottom_line(&note_clef) else {
                        continue;
                    };
                    let high = note
                        .pitches
                        .iter()
                        .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, bottom))
                        .fold(i32::MIN, i32::max);
                    baseline = baseline.max(((high - 8).max(0) as f32) * 0.5 + 3.5 + 3.0);
                }
            }
        }
    }
    baseline
}

/// Reserve inter-staff space for a hairpin and notes on the adjacent staff.
/// The bound is conservative over the span's measures; print and screen use the same gap.
pub(crate) fn required_hairpin_staff_gap(score: &Score, layout: &LayoutResult, base: f32) -> f32 {
    let staff_refs = collect_staff_refs(score);
    let mut required = base;
    for (span_index, span) in layout.spans.iter().enumerate() {
        let acorde_layout::SpanMark::Hairpin { start, end, .. } = span else {
            continue;
        };
        let Some(note) = score
            .parts
            .get(start.part)
            .and_then(|p| p.staves.get(start.staff))
            .and_then(|s| s.measures.get(start.measure))
            .and_then(|m| m.voices.get(start.voice))
            .and_then(|v| v.get(start.note))
        else {
            continue;
        };
        let physical_staff = if measured_print_active() {
            note.cross_staff
                .as_ref()
                .map_or(start.staff, |cross| cross.target_staff)
        } else {
            start.staff
        };
        let above = spans::hairpin_above(score, layout, span_index);
        let Some(index) = staff_refs
            .iter()
            .position(|&address| address == (start.part, physical_staff))
        else {
            continue;
        };
        let neighbor = if above {
            index.checked_sub(1)
        } else {
            index.checked_add(1)
        };
        let Some(&(neighbor_part, neighbor_staff)) = neighbor.and_then(|i| staff_refs.get(i))
        else {
            continue;
        };
        let (upper_part, upper_staff, lower_part, lower_staff) = if above {
            (neighbor_part, neighbor_staff, start.part, physical_staff)
        } else {
            (start.part, physical_staff, neighbor_part, neighbor_staff)
        };
        let upper = &score.parts[upper_part].staves[upper_staff];
        let lower = &score.parts[lower_part].staves[lower_staff];
        let from = start.measure.min(end.measure);
        let to = start.measure.max(end.measure).min(
            upper
                .measures
                .len()
                .max(lower.measures.len())
                .saturating_sub(1),
        );
        if from > to {
            continue;
        }
        let mut upper_edge = 1.2_f32;
        let mut lower_extent: Option<f32> = None;
        for measure_index in from..=to {
            for (staff, upper_side) in [(upper, true), (lower, false)] {
                let Some(measure) = staff.measures.get(measure_index) else {
                    continue;
                };
                let clef = staff.measures[..=measure_index]
                    .iter()
                    .rev()
                    .find_map(|measure| measure.clef.as_ref())
                    .unwrap_or(&staff.clef);
                let active_voices = measure
                    .voices
                    .iter()
                    .filter(|voice| voice.iter().any(|note| !note.is_rest))
                    .count();
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    let mut beat = 0.0;
                    for note in voice {
                        let note_clef = measure.clef_at(clef, beat);
                        beat += note.beats();
                        if note.is_rest || note.pitches.is_empty() {
                            continue;
                        }
                        let Ok(clef_bottom) = geometry::clef_bottom_line(&note_clef) else {
                            continue;
                        };
                        let positions: Vec<i32> = note
                            .pitches
                            .iter()
                            .map(|pitch| {
                                geometry::staff_position(&pitch.step, pitch.octave, clef_bottom)
                            })
                            .collect();
                        let min = *positions.iter().min().unwrap_or(&0) as f32;
                        let max = *positions.iter().max().unwrap_or(&0) as f32;
                        let (_, offset_y) = note_placement_offsets_u(note);
                        let has_stem = !matches!(
                            note.duration,
                            Duration::Whole | Duration::Breve | Duration::Longa
                        );
                        let stem_up = note.stem_up.unwrap_or_else(|| {
                            if active_voices > 1 {
                                voice_index.is_multiple_of(2)
                            } else if note.beam != acorde_core::BeamState::None {
                                !upper_side
                            } else {
                                stem_up_for_chord(&positions).unwrap_or(true)
                            }
                        });
                        let flags: u8 = match note.duration {
                            Duration::ThirtySecond => 3,
                            Duration::SixtyFourth => 4,
                            Duration::HundredTwentyEighth => 5,
                            _ => 0,
                        };
                        let stem_extent = glyphs::DEFAULT_STEM_LEN_U
                            + 0.75 * f32::from(flags.saturating_sub(2))
                            + 0.3;
                        if upper_side {
                            let mut extent = if above {
                                -min * 0.5 + 0.6 + offset_y
                            } else {
                                4.0 - min * 0.5 + offset_y
                            };
                            if has_stem && !stem_up {
                                if !above {
                                    extent += 0.75 * f32::from(flags.saturating_sub(2));
                                }
                                extent = extent.max(
                                    -max * 0.5
                                        + stem_extent
                                        + if above { 0.0 } else { 0.8 }
                                        + offset_y,
                                );
                            }
                            upper_edge = upper_edge.max(extent);
                        } else {
                            let mut extent = if above {
                                (max * 0.5 + 4.0 - offset_y).max(5.2)
                            } else {
                                max * 0.5 + 0.6 - offset_y
                            };
                            if has_stem && stem_up {
                                if above {
                                    extent += 0.75 * f32::from(flags.saturating_sub(2));
                                }
                                extent = extent.max(
                                    min * 0.5 + stem_extent + if above { 0.8 } else { 0.0 }
                                        - offset_y,
                                );
                            }
                            lower_extent = Some(lower_extent.map_or(extent, |v| v.max(extent)));
                        }
                    }
                }
            }
        }
        if let Some(extent) = lower_extent {
            required = required
                .max(upper_edge + 0.9 + extent - staff_height_u(score, lower_part, lower_staff));
        }
    }
    required
}

/// The clearance for each consecutive pair of staves. A lyric under one staff must not
/// enlarge unrelated gaps elsewhere in the system.
pub(crate) fn required_lyric_staff_gaps(score: &Score, base: f32) -> Vec<f32> {
    let staff_refs = collect_staff_refs(score);
    staff_refs
        .windows(2)
        .map(|pair| {
            let mut required = base;
            let upper = &score.parts[pair[0].0].staves[pair[0].1];
            let lower = &score.parts[pair[1].0].staves[pair[1].1];
            if measured_print_active() {
                let (baseline, verses) =
                    staff_lyric_baseline_u(upper, score.settings.key_signature.fifths);
                if verses > 0 {
                    // The lower staff's actual ink is reserved by the final skyline
                    // pass; only the lyric lane itself is a hard floor here.
                    required = required.max(
                        baseline
                            + lyric_verse_spacing_u() * f32::from(verses - 1)
                            + 0.25 * print_lyric_font_size_u()
                            + 0.4,
                    );
                }
                return required;
            }
            for index in 0..upper.measures.len().min(lower.measures.len()) {
                let mut lyric_bottom: Option<f32> = None;
                for (note, low, high) in measure_note_positions(upper, index) {
                    let verse = note
                        .additional_lyrics
                        .iter()
                        .map(|entry| entry.verse)
                        .chain(note.lyric.as_ref().map(|_| 1))
                        .max();
                    let Some(verse) = verse else { continue };
                    let stem_down = !note.stem_up.unwrap_or(4 - low > high - 4);
                    let stem = if measured_print_active() && stem_down {
                        3.5
                    } else {
                        0.5
                    };
                    let baseline =
                        (1.8_f32).max(-(low as f32) * 0.5 + stem + 0.6) + print_lyric_font_size_u();
                    let bottom = baseline
                        + lyric_verse_spacing_u() * f32::from(verse.saturating_sub(1))
                        + 0.25 * print_lyric_font_size_u();
                    lyric_bottom = Some(lyric_bottom.map_or(bottom, |value| value.max(bottom)));
                }
                let Some(lyric_bottom) = lyric_bottom else {
                    continue;
                };
                let lower_top = measure_note_positions(lower, index)
                    .map(|(note, _, high)| {
                        // An accidental can rise above the notehead into the lyric lane.
                        let accidental_clearance = note.pitches.iter().enumerate().any(|(i, p)| {
                            p.alter != 0
                                || note.accidental_display(i)
                                    != acorde_core::AccidentalDisplay::Auto
                        });
                        let stem = if measured_print_active() && note.stem_up.unwrap_or(true) {
                            3.5
                        } else {
                            0.5
                        };
                        high as f32 * 0.5 - 4.0
                            + stem
                            + if accidental_clearance { 0.75 } else { 0.0 }
                    })
                    .fold(0.0_f32, f32::max);
                required = required.max(lyric_bottom + 0.4 + lower_top);
            }
            required
        })
        .collect()
}

/// How far (u) an accidental on a note's lowest pitch hangs below its notehead: a
/// sharp or natural reaches almost a space lower. A low C sharp in Jaëll's "En ramant"
/// (v101 print holdout) touched the first letter of its syllable. A pitch the key
/// signature already alters draws no accidental unless one is written.
fn lowest_accidental_drop_u(
    note: &Note,
    staff: &acorde_core::Staff,
    index: usize,
    low: i32,
    opening_fifths: i8,
) -> f32 {
    let key = staff.measures[..=index]
        .iter()
        .rev()
        .find_map(|measure| measure.key_sig.clone())
        .unwrap_or(acorde_core::KeySignature {
            fifths: opening_fifths,
            mode: "major".into(),
        });
    let clef = staff.measures[..=index]
        .iter()
        .rev()
        .find_map(|measure| measure.clef.as_ref())
        .unwrap_or(&staff.clef);
    let Ok(clef_bottom) = geometry::clef_bottom_line(clef) else {
        return 0.0;
    };
    let altered = note.pitches.iter().enumerate().any(|(i, pitch)| {
        geometry::staff_position(&pitch.step, pitch.octave, clef_bottom) == low
            && (pitch.alter != key.alter_for_step(&pitch.step)
                || note.accidental_display(i) != acorde_core::AccidentalDisplay::Auto)
    });
    if altered { 0.75 } else { 0.0 }
}

/// Each pitched note of one measure with its lowest and highest staff position.
fn measure_note_positions(
    staff: &acorde_core::Staff,
    index: usize,
) -> impl Iterator<Item = (&Note, i32, i32)> {
    let measure = &staff.measures[index];
    let clef = staff.measures[..=index]
        .iter()
        .rev()
        .find_map(|measure| measure.clef.as_ref())
        .unwrap_or(&staff.clef);
    measure.voices.iter().flat_map(move |voice| {
        let mut beat = 0.0;
        voice.iter().filter_map(move |note| {
            let note_clef = measure.clef_at(clef, beat);
            beat += note.beats();
            if note.is_rest || note.pitches.is_empty() {
                return None;
            }
            let clef_bottom = geometry::clef_bottom_line(&note_clef).ok()?;
            let positions = note
                .pitches
                .iter()
                .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, clef_bottom));
            let (low, high) = positions.fold((i32::MAX, i32::MIN), |(low, high), position| {
                (low.min(position), high.max(position))
            });
            Some((note, low, high))
        })
    })
}

pub(crate) fn print_row_metrics(
    score: &Score,
    layout: &LayoutResult,
    staff_gaps: &[f32],
) -> Result<(f32, f32, f32), RenderError> {
    let staff_refs = collect_staff_refs(score);
    if staff_refs.is_empty() {
        return Err(RenderError::EmptyScore);
    }
    let (top, bottom) = content_margins(score, layout, &staff_refs);
    let system = staff_refs
        .iter()
        .map(|&(part, staff)| staff_height_u(score, part, staff))
        .sum::<f32>()
        + staff_gaps.iter().sum::<f32>();
    Ok((top, system, bottom))
}

pub(crate) fn print_staff_offsets(
    score: &Score,
    staff_gaps: &[f32],
    hidden: &[bool],
) -> Vec<(usize, f32, f32)> {
    let mut offset = 0.0;
    let staff_refs = collect_staff_refs(score);
    staff_refs
        .into_iter()
        .enumerate()
        .map(|(index, (part, staff))| {
            let height = if hidden.get(index).copied().unwrap_or(false) {
                0.0
            } else {
                staff_height_u(score, part, staff)
            };
            let result = (part, offset, height);
            offset += height + staff_gaps.get(index).copied().unwrap_or(0.0);
            result
        })
        .collect()
}

pub(crate) fn build_svg(
    score: &Score,
    layout: &LayoutResult,
    options: &SvgRenderOptions,
) -> Result<String, RenderError> {
    build_svg_with_config(score, layout, &SvgRenderConfig::new(options.clone()))
}

pub(crate) fn build_svg_with_config(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
) -> Result<String, RenderError> {
    build_svg_with_metadata_config(score, layout, config).map(|(svg, _)| svg)
}

pub(crate) fn build_svg_with_metadata(
    score: &Score,
    layout: &LayoutResult,
    options: &SvgRenderOptions,
) -> Result<(String, RenderMetadata), RenderError> {
    build_svg_with_metadata_config(score, layout, &SvgRenderConfig::new(options.clone()))
}

pub(crate) fn build_svg_with_metadata_config(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
) -> Result<(String, RenderMetadata), RenderError> {
    build_svg_with_metadata_placement(score, layout, config, None, None)
}

pub(crate) fn build_svg_with_metadata_placement(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
    print_placement: Option<&PrintRowPlacement<'_>>,
    lyric_space_after: Option<&mut [f32]>,
) -> Result<(String, RenderMetadata), RenderError> {
    let (svg, metadata) = build_svg_inner(
        score,
        layout,
        config,
        print_placement,
        lyric_space_after,
        true,
    )?;
    Ok((svg, metadata.ok_or(RenderError::EmptyScore)?))
}

/// The notation of `score` as the inside of the score group, without the enclosing
/// `<svg>` and `<g class="acorde-score">` elements and without the render metadata,
/// which print pages, cut from this body, do not use.
pub(crate) fn build_print_svg_body(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
    print_placement: Option<&PrintRowPlacement<'_>>,
    lyric_space_after: Option<&mut [f32]>,
) -> Result<String, RenderError> {
    Ok(build_svg_inner(
        score,
        layout,
        config,
        print_placement,
        lyric_space_after,
        false,
    )?
    .0)
}

/// With `document`, the whole SVG document and its render metadata; otherwise only the
/// body of the score group.
fn build_svg_inner(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
    print_placement: Option<&PrintRowPlacement<'_>>,
    mut lyric_space_after: Option<&mut [f32]>,
    document: bool,
) -> Result<(String, Option<RenderMetadata>), RenderError> {
    let options: &SvgRenderOptions = config;
    // Spans authored only as typed spanners are drawn from their endpoint notes' flags.
    let materialized = score.with_legacy_spanner_flags();
    let score: &Score = &materialized;
    let space = options.staff_size;
    if !options.width.is_finite() || options.width <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "width must be finite and positive".into(),
        });
    }
    if !space.is_finite() || space <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "staff_size must be finite and positive".into(),
        });
    }
    if !config.staff_gap().is_finite() || config.staff_gap() <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "staff_gap must be finite and positive".into(),
        });
    }
    if !config.measure_text_scale().is_finite() || config.measure_text_scale() <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "measure_text_scale must be finite and positive".into(),
        });
    }
    let music_font = config.glyph_source().smufl_family();
    if music_font.is_some_and(|family| {
        family.trim().is_empty()
            || family.len() > 256
            || family
                .chars()
                .any(|c| !crate::is_valid_xml_char(c) || c.is_control())
    }) {
        return Err(RenderError::InvalidOptions {
            reason: "SMuFL font family must be non-empty printable text of at most 256 bytes"
                .into(),
        });
    }
    let _music_font = smufl::scope(music_font);
    let _beat_grids = PartBeatGridScope::new();
    if options.measures_per_system == 0 {
        return Err(RenderError::InvalidOptions {
            reason: "measures_per_system must be positive".into(),
        });
    }
    let staff_refs = collect_staff_refs(score);
    if staff_refs.is_empty() {
        return Err(RenderError::EmptyScore);
    }
    validate_inputs(score, layout, &staff_refs)?;
    // Fail fast on any staff whose base clef this renderer cannot position.
    for &(pi, si) in &staff_refs {
        geometry::clef_bottom_line(&score.parts[pi].staves[si].clef)?;
    }

    let mandatory: HashMap<AccKey, i8> = layout
        .accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let courtesy: HashMap<AccKey, i8> = layout
        .courtesy_accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let (top_margin_u, bottom_margin_u) = content_margins(score, layout, &staff_refs);
    let row_edges = RowEdges::from_layout(layout);
    // Measured print reserves only the shared margin on every system; a measure
    // that needs more room when it starts a system indents only that system, so
    // one offset direction no longer narrows the whole score.
    let measured_row_start_left_u = measured_print_active()
        .then(|| measured_row_start_margins_u(score, &staff_refs, &mandatory, &courtesy));
    let (left_margin_u, right_margin_u) = match &measured_row_start_left_u {
        Some(margins) => (margins.left_u, margins.right_u),
        None => {
            content_horizontal_margins(score, &staff_refs, &mandatory, &courtesy, Some(&row_edges))
        }
    };

    let staff_gaps = config.staff_gaps();
    if let Some(gaps) = staff_gaps
        && (gaps.len() != staff_refs.len().saturating_sub(1)
            || gaps.iter().any(|gap| !gap.is_finite() || *gap <= 0.0))
    {
        return Err(RenderError::InvalidOptions {
            reason: "staff_gaps must contain one positive finite value per staff pair".into(),
        });
    }
    let staff_gap = if staff_gaps.is_some() {
        config.staff_gap()
    } else {
        required_hairpin_staff_gap(score, layout, config.staff_gap())
    };
    let staff_heights_u: Vec<f32> = staff_refs
        .iter()
        .map(|&(part, staff)| staff_height_u(score, part, staff))
        .collect();
    let system_height_u: f32 = staff_heights_u.iter().sum::<f32>()
        + staff_gaps.map_or(
            staff_refs.len().saturating_sub(1) as f32 * staff_gap,
            |gaps| gaps.iter().sum::<f32>(),
        );

    let content_width = options.width - (left_margin_u + right_margin_u) * space;
    if !content_width.is_finite() || content_width <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "content-aware margins leave no usable SVG width".into(),
        });
    }
    let calculated_height = top_margin_u * space
        + layout.rows.len().max(1) as f32 * system_height_u * space
        + layout.rows.len().saturating_sub(1) as f32 * SYSTEM_GAP_U * space
        + bottom_margin_u * space;
    let total_height = if let Some(placement) = print_placement {
        if placement.row_tops_px.len() != layout.rows.len()
            || placement.row_width_factors.len() != layout.rows.len()
            || placement.row_left_offsets_px.len() != layout.rows.len()
            || placement
                .row_left_offsets_px
                .iter()
                // Measured print may hang the shared side margin into the page margin.
                .any(|x| !x.is_finite() || *x < -left_margin_u * space - 1e-3)
            || placement.row_staff_gaps_u.is_some_and(|rows| {
                rows.len() != layout.rows.len()
                    || rows.iter().any(|gaps| {
                        gaps.len() != staff_refs.len().saturating_sub(1)
                            || gaps.iter().any(|gap| {
                                !gap.is_finite()
                                    || *gap < 0.0
                                    || (*gap == 0.0 && !condense_empty_staves())
                            })
                    })
            })
            || placement.row_lyric_baselines_u.is_some_and(|rows| {
                rows.len() != layout.rows.len()
                    || rows.iter().any(|baselines| {
                        baselines.len() != staff_refs.len()
                            || baselines.iter().any(|value| !value.is_finite())
                    })
            })
            || !placement.canvas_height_px.is_finite()
            || placement.canvas_height_px <= 0.0
            || placement
                .row_tops_px
                .iter()
                .any(|top| !top.is_finite() || *top < 0.0)
            || placement
                .row_width_factors
                .iter()
                .any(|factor| !factor.is_finite() || *factor <= 0.0 || *factor > 1.0)
        {
            return Err(RenderError::InvalidOptions {
                reason: "print row positions and canvas height must be finite and valid".into(),
            });
        }
        placement.canvas_height_px
    } else {
        calculated_height
    };

    let mut body = String::new();
    let mut note_points = NotePoints::default();
    let mut beam_tip_points: NoteTipMap = NoteTipMap::default();
    let mut staff_bottoms: HashMap<(usize, usize, usize), f32> = HashMap::new();
    // A staff's lyric baseline is a whole-staff measurement, so compute it once rather
    // than once per row; per-row recomputation made rendering quadratic in measures.
    let mut staff_lyric_baselines: HashMap<(usize, usize), f32> = HashMap::new();
    let mut measure_lefts: HashMap<(usize, usize), f32> = HashMap::new();
    let ottava_shifts = ottava_display_shifts(score);
    let mut resolved_annotation_obstacles = Vec::new();
    let mut row_extents = vec![(0.0, 0.0); layout.rows.len()];
    let mut row_edges = vec![(0.0, 0.0); layout.rows.len()];
    let mut lyric_baselines = HashMap::new();
    let mut upper_lyric_baselines = HashMap::new();
    let upper_lyric_offsets: Vec<f32> = staff_refs
        .iter()
        .map(|&(part, staff)| staff_upper_lyric_baseline_u(&score.parts[part], staff))
        .collect();
    // A volta (1st/2nd ending) still open at the end of a system, by ending number.
    let mut open_volta: Option<u8> = None;
    // Whether that open ending is unprinted (`print-object="no"`).
    let mut open_volta_hidden = false;

    let row_tops: Vec<f32> = (0..layout.rows.len())
        .map(|row_idx| {
            print_placement.map_or_else(
                || top_margin_u * space + row_idx as f32 * (system_height_u + SYSTEM_GAP_U) * space,
                |placement| placement.row_tops_px[row_idx],
            )
        })
        .collect();
    for (row_idx, row) in layout.rows.iter().enumerate() {
        if row.measure_indices.is_empty() {
            continue;
        }
        let row_top_y = row_tops[row_idx];
        let row_start_extra_u = measured_row_start_left_u.as_ref().map_or(0.0, |margins| {
            margins.row_start_extra_u(row.measure_indices[0])
        });
        let left_margin_u = left_margin_u
            + row_start_extra_u
            + print_placement.map_or(0.0, |placement| {
                placement.row_left_offsets_px[row_idx] / space
            });
        let row_content_width = content_width
            * print_placement.map_or(1.0, |placement| placement.row_width_factors[row_idx])
            - row_start_extra_u * space;

        row_edges[row_idx] = (
            left_margin_u * space,
            left_margin_u * space + row_content_width,
        );

        // Effective clef/key/time per staff as of this row's first measure.
        let row_start_measure = row.measure_indices[0];
        let mut staff_states: Vec<EffectiveState> = Vec::with_capacity(staff_refs.len());
        for &(pi, si) in &staff_refs {
            staff_states.push(effective_state(score, pi, si, row_start_measure)?);
        }
        // A cutaway staff keeps its vertical slot to preserve cross-staff coordinates, but
        // deliberately has no visual system representation when that system contains only
        // implicit rests. This lets hosts use stable addresses while still producing the
        // conventional empty-staff cutaway.
        let row_staff_visible: Vec<bool> = staff_refs
            .iter()
            .map(|&(pi, si)| {
                let staff = &score.parts[pi].staves[si];
                !staff.presentation.cutaway
                    || staff_has_visible_content(staff, &row.measure_indices)
                    || condensed_opening_kept(&row.measure_indices)
            })
            .collect();

        // Header (clef + key + time) width — same for every staff of this system, keyed off
        // the tallest header among the staves so measures still line up across staves.
        let draw_time = row_idx == 0
            || staff_refs.iter().enumerate().any(|(si_idx, &(pi, si))| {
                row_staff_visible[si_idx] && meter_changes_at(score, pi, si, row_start_measure)
            });
        let previous_keys: Vec<i8> = staff_refs
            .iter()
            .enumerate()
            .map(|(i, &(pi, si))| {
                if row_start_measure == 0 {
                    staff_states[i].key_fifths
                } else {
                    effective_state(score, pi, si, row_start_measure - 1)
                        .map(|s| s.key_fifths)
                        .unwrap_or(staff_states[i].key_fifths)
                }
            })
            .collect();
        let header_width_u = staff_states
            .iter()
            .enumerate()
            .map(|(i, s)| {
                header_width_u(
                    &s.clef,
                    s.key_fifths,
                    if draw_time { Some(&s.time_sig) } else { None },
                    s.time_symbol,
                ) + cancellation_count(previous_keys[i], s.key_fifths) as f32
                    * key_signature_step_u(0)
            })
            .fold(0.0_f32, f32::max);

        // Reserve a shared column before the notes whenever a staff changes meter inside
        // this system. All staves use the widest changed signature so their notes stay aligned.
        let mut running_times: Vec<(TimeSignature, Option<TimeSymbol>)> = staff_states
            .iter()
            .map(|state| (state.time_sig.clone(), state.time_symbol))
            .collect();
        let mut running_hidden: Vec<bool> =
            staff_states.iter().map(|s| s.time_sig_hidden).collect();
        let mut running_keys: Vec<i8> = staff_states.iter().map(|s| s.key_fifths).collect();
        let mut inline_keys = vec![vec![None; staff_refs.len()]; row.measure_indices.len()];
        let mut inline_key_widths_u = vec![0.0_f32; row.measure_indices.len()];
        let mut inline_meters = vec![vec![None; staff_refs.len()]; row.measure_indices.len()];
        let mut inline_meter_widths_u = vec![0.0_f32; row.measure_indices.len()];
        for (col, &measure_idx) in row.measure_indices.iter().enumerate().skip(1) {
            for (si_idx, &(pi, si)) in staff_refs.iter().enumerate() {
                let measure = &score.parts[pi].staves[si].measures[measure_idx];
                if let Some(key) = &measure.key_sig {
                    let old = running_keys[si_idx];
                    if old != key.fifths && row_staff_visible[si_idx] {
                        inline_keys[col][si_idx] = Some((old, key.fifths));
                        let width = cancellation_count(old, key.fifths) as f32
                            * key_signature_step_u(0)
                            + key.fifths.unsigned_abs().min(7) as f32
                                * key_signature_step_u(key.fifths.signum())
                            + 0.4;
                        inline_key_widths_u[col] = inline_key_widths_u[col].max(width);
                    }
                    running_keys[si_idx] = key.fifths;
                }
                if measure.time_sig.is_some() || measure.time_symbol.is_some() {
                    let time = measure
                        .time_sig
                        .as_ref()
                        .unwrap_or(&running_times[si_idx].0);
                    let symbol = measure.time_symbol;
                    if row_staff_visible[si_idx]
                        && !measure.time_sig_hidden
                        && (*time != running_times[si_idx].0
                            || symbol != running_times[si_idx].1
                            || running_hidden[si_idx])
                    {
                        inline_meter_widths_u[col] = inline_meter_widths_u[col]
                            .max(time_signature_width_u(time, symbol) + 0.4);
                        inline_meters[col][si_idx] = Some((time.clone(), symbol));
                    }
                    running_times[si_idx] = (time.clone(), symbol);
                    running_hidden[si_idx] = measure.time_sig_hidden;
                }
            }
        }

        let measure_area_width = row_content_width - header_width_u * space;
        if !measure_area_width.is_finite() || measure_area_width <= 0.0 {
            return Err(RenderError::InvalidOptions {
                reason: "content-aware margins and notation header leave no usable measure width"
                    .into(),
            });
        }
        // A printed system that ends before a clef change shows the new clef, small,
        // before its last barline, as engraved music does (Rachmaninoff, Corelli
        // Variations, a v58 print holdout failure). The bar before a clef change
        // reserves its room in measured spacing.
        let mut courtesy_clefs: Vec<Option<Clef>> = vec![None; staff_refs.len()];
        let mut courtesy_clef_width_u = 0.0_f32;
        if measured_print_active()
            && print_placement.is_some()
            && layout.rows.get(row_idx + 1).is_some()
            && let Some(&last) = row.measure_indices.last()
        {
            for (si_idx, &(pi, si)) in staff_refs.iter().enumerate() {
                if row_staff_visible[si_idx] {
                    courtesy_clefs[si_idx] =
                        courtesy_clef_after(&score.parts[pi].staves[si], last).cloned();
                }
            }
            if courtesy_clefs.iter().any(Option::is_some) {
                courtesy_clef_width_u = courtesy_clef_reserve_u(score, last);
            }
        }
        let rhythmic_area_width = measure_area_width
            - (inline_meter_widths_u.iter().sum::<f32>() + inline_key_widths_u.iter().sum::<f32>())
                * space;
        if rhythmic_area_width <= 0.0 {
            return Err(RenderError::InvalidOptions {
                reason: "inline time signatures leave no usable measure width".into(),
            });
        }
        let beats: Vec<f64> = row
            .measure_indices
            .iter()
            .map(|&m| measure_total_beats(score, &staff_refs[0], m))
            .collect();
        let total_beats: f64 = beats.iter().sum::<f64>().max(1e-6);
        // Physical print rows can contain bars with the same duration but very different
        // amounts of notation. Give dense bars more of the fixed row width while retaining
        // a rhythmic share (especially for pickups). Screen SVG spacing is unchanged.
        let width_weights: Vec<f64> = if print_placement.is_some() {
            let density: Vec<f64> = row
                .measure_indices
                .iter()
                .map(|&measure| notation_density_units(score, measure) as f64)
                .collect();
            let total_density = density.iter().sum::<f64>().max(1.0);
            beats
                .iter()
                .zip(&density)
                .map(|(beat, demand)| 0.4 * beat / total_beats + 0.6 * demand / total_density)
                .collect()
        } else {
            beats.iter().map(|beat| beat / total_beats).collect()
        };
        // Every measure keeps at least one staff space; the space those minimums take is
        // removed from the others instead of overflowing the row (a very short bar next to
        // long ones previously failed the whole render).
        // On print pages a measure also keeps room for its syllables side by side.
        let minimum_widths: Vec<f32> = row
            .measure_indices
            .iter()
            .map(|&measure| {
                if print_placement.is_some() {
                    (print_lyric_demand_u(score, measure) * space).max(space)
                } else {
                    space
                }
            })
            .collect();
        // Lyric minimums that exceed the whole row shrink in proportion, keeping one staff space.
        let total_minimum: f32 = minimum_widths.iter().sum();
        let minimum_widths: Vec<f32> = if total_minimum <= rhythmic_area_width {
            minimum_widths
        } else {
            minimum_widths
                .iter()
                .map(|minimum| (minimum * rhythmic_area_width / total_minimum).max(space))
                .collect()
        };
        let minimum_widths = if minimum_widths.iter().sum::<f32>() <= rhythmic_area_width {
            minimum_widths
        } else {
            vec![space; minimum_widths.len()]
        };
        let mut rhythmic_widths: Vec<f32> = width_weights
            .iter()
            .zip(&minimum_widths)
            .map(|(weight, minimum)| (rhythmic_area_width * *weight as f32).max(*minimum))
            .collect();
        for _ in 0..rhythmic_widths.len() {
            let clamped: Vec<bool> = minimum_widths
                .iter()
                .zip(&rhythmic_widths)
                .map(|(minimum, width)| *width <= minimum + f32::EPSILON)
                .collect();
            let fixed: f32 = clamped
                .iter()
                .zip(&minimum_widths)
                .filter(|(c, _)| **c)
                .map(|(_, minimum)| minimum)
                .sum();
            let free_weight: f64 = width_weights
                .iter()
                .zip(&clamped)
                .filter(|(_, c)| !**c)
                .map(|(weight, _)| *weight)
                .sum();
            let free_width = rhythmic_area_width - fixed;
            if free_weight <= 0.0 || free_width <= 0.0 {
                break;
            }
            let next: Vec<f32> = width_weights
                .iter()
                .zip(&clamped)
                .zip(&minimum_widths)
                .map(|((weight, c), minimum)| {
                    if *c {
                        *minimum
                    } else {
                        (free_width * (*weight / free_weight) as f32).max(*minimum)
                    }
                })
                .collect();
            if next == rhythmic_widths {
                break;
            }
            rhythmic_widths = next;
        }
        // Room before a bar's notes under which its first syllable may reach back: the
        // system header opening the row, inline signatures after.
        let lyric_room_u = |col: usize| {
            if col == 0 {
                header_width_u
            } else {
                inline_meter_widths_u[col] + inline_key_widths_u[col]
            }
        };
        if measured_print_active() {
            let measured = row
                .measure_indices
                .iter()
                .enumerate()
                .map(|(col, &measure)| {
                    let spacing = measured_measure_spacing_with_room_u(
                        score,
                        measure,
                        &mandatory,
                        &courtesy,
                        lyric_room_u(col),
                    );
                    acorde_layout::MeasuredSpacing {
                        minimum_mm: spacing.minimum_mm * space,
                        preferred_mm: spacing.preferred_mm * space,
                    }
                })
                .collect::<Vec<_>>();
            rhythmic_widths =
                acorde_layout::allocate_measured_widths(&measured, rhythmic_area_width).map_err(
                    |error| RenderError::InvalidOptions {
                        reason: error.to_string(),
                    },
                )?;
        }
        let measure_widths: Vec<f32> = rhythmic_widths
            .iter()
            .zip(&inline_meter_widths_u)
            .zip(&inline_key_widths_u)
            .map(|((rhythm, meter), key)| rhythm + (meter + key) * space)
            .collect();
        let allocated_measure_width: f32 = measure_widths.iter().sum();
        // Proportional widths sum to the area up to f32 rounding, which grows with the width in
        // pixels; f32::EPSILON alone rejected ordinary rows (for example a four-part Guitar Pro
        // score at the default 900 px width). Only a real overflow from the one-space minimum
        // should fail.
        let rounding_tolerance = measure_area_width * 1e-4 + 1e-3;
        if !allocated_measure_width.is_finite()
            || allocated_measure_width > measure_area_width + rounding_tolerance
        {
            return Err(RenderError::InvalidOptions {
                reason: "minimum measure widths exceed the available system width".into(),
            });
        }

        let mut staff_y: Vec<f32> = Vec::with_capacity(staff_refs.len());
        {
            let mut y = row_top_y;
            for (index, &staff_height) in staff_heights_u.iter().enumerate() {
                staff_y.push(y);
                let gap = print_placement
                    .and_then(|p| p.row_staff_gaps_u)
                    .and_then(|rows| rows.get(row_idx))
                    .map(Vec::as_slice)
                    .or(staff_gaps)
                    .and_then(|gaps| gaps.get(index))
                    .copied()
                    .unwrap_or(staff_gap);
                // A staff a condensed system leaves out gives up its slot.
                let staff_height = if condense_empty_staves() && !row_staff_visible[index] {
                    0.0
                } else {
                    staff_height
                };
                y += (staff_height + gap) * space;
            }
        }
        for (i, &(part, staff)) in staff_refs.iter().enumerate() {
            staff_bottoms.insert(
                (part, staff, row_idx),
                staff_y[i] + staff_heights_u[i] * space,
            );
            let relative = print_placement
                .and_then(|p| p.row_lyric_baselines_u)
                .and_then(|rows| rows.get(row_idx))
                .and_then(|row| row.get(i))
                .copied()
                .unwrap_or_else(|| {
                    *staff_lyric_baselines
                        .entry((part, staff))
                        .or_insert_with(|| {
                            staff_lyric_baseline_u(
                                &score.parts[part].staves[staff],
                                score.settings.key_signature.fifths,
                            )
                            .0
                        })
                });
            lyric_baselines.insert(
                (part, staff, row_idx),
                staff_y[i] + (staff_heights_u[i] + relative) * space,
            );
            let top = staff_y[i]
                + (staff_heights_u[i]
                    - f32::from(
                        staff_line_count(&score.parts[part].staves[staff]).saturating_sub(1),
                    ) * score.parts[part].staves[staff].presentation.line_distance)
                    * space;
            upper_lyric_baselines
                .insert((part, staff, row_idx), top - upper_lyric_offsets[i] * space);
        }
        let system_top_y = row_top_y;
        // The actual staff-line bounds are also the repeat-dot bounds. Keep one
        // entry per staff so cutaway systems can split or join their barlines.
        let staff_line_ranges: Vec<(f32, f32)> = staff_refs
            .iter()
            .enumerate()
            .map(|(index, _)| {
                let bottom = staff_y[index] + staff_heights_u[index] * space;
                let top = bottom
                    - f32::from(
                        staff_line_count(
                            &score.parts[staff_refs[index].0].staves[staff_refs[index].1],
                        )
                        .saturating_sub(1),
                    ) * score.parts[staff_refs[index].0].staves[staff_refs[index].1]
                        .presentation
                        .line_distance
                        * space;
                (top, bottom)
            })
            .collect();

        // Staff lines + headers for every staff in the system.
        for (si_idx, &(pi, si)) in staff_refs.iter().enumerate() {
            if !row_staff_visible[si_idx] {
                continue;
            }
            let bottom_y = staff_y[si_idx] + staff_heights_u[si_idx] * space;
            if options.interactive {
                let _ = write!(
                    body,
                    r#"<g class="acorde-staff-group" data-acorde-kind="staff-group" data-part="{}" data-staff="{}" data-row="{}">"#,
                    pi, si, row_idx
                );
            }
            write_staff_lines(
                &mut body,
                left_margin_u * space,
                left_margin_u * space + row_content_width,
                bottom_y,
                space,
                staff_line_count(&score.parts[pi].staves[si]),
                score.parts[pi].staves[si].presentation.line_distance,
            );
            let state = &staff_states[si_idx];
            let mut hx = left_margin_u * space;
            if let Some(tab) = score.parts[pi].staves[si].tablature.as_ref() {
                // Tablature staves carry a TAB clef and no key signature, as in MuseScore and
                // alphaTab; the key's space stays reserved so columns align across staves.
                hx += write_tab_clef(&mut body, hx, bottom_y, space, tab.lines);
                hx += HEADER_GAP_U * space;
            } else {
                hx += write_clef(&mut body, &state.clef, hx, bottom_y, space)?;
                hx += HEADER_GAP_U * space;
                hx += write_key_cancellations(
                    &mut body,
                    &state.clef,
                    previous_keys[si_idx],
                    state.key_fifths,
                    hx,
                    bottom_y,
                    space,
                );
                hx += write_key_signature(
                    &mut body,
                    &state.clef,
                    state.key_fifths,
                    hx,
                    bottom_y,
                    space,
                )?;
            }
            hx += HEADER_GAP_U * space;
            if draw_time && !state.time_sig_hidden {
                write_time_signature(
                    &mut body,
                    &state.time_sig,
                    state.time_symbol,
                    hx,
                    bottom_y,
                    space,
                );
            }
            if options.interactive {
                body.push_str("</g>");
            }
            let _ = (pi, si); // staff-scoped state only; part/staff used below for data-* attrs
        }
        // A system of more than one staff opens with one line joining all of them, whether
        // or not its parts are grouped; without it the staves of one system read as separate
        // systems.
        let visible_ranges: Vec<(f32, f32)> = staff_line_ranges
            .iter()
            .zip(&row_staff_visible)
            .filter_map(|(range, &visible)| visible.then_some(*range))
            .collect();
        if let (true, Some(first), Some(last)) = (
            visible_ranges.len() > 1,
            visible_ranges.first(),
            visible_ranges.last(),
        ) {
            let _ = write!(
                body,
                r#"<line class="acorde-system-barline" x1="{x}" y1="{y1}" x2="{x}" y2="{y2}" stroke="black" stroke-width="{sw}"/>"#,
                x = f(left_margin_u * space),
                y1 = f(first.0),
                y2 = f(last.1),
                sw = f(0.09 * space)
            );
        }
        if !score.part_groups.is_empty()
            || score
                .parts
                .iter()
                .any(|part| !part.staff_groups.is_empty() || implicit_piano_brace(part))
        {
            render_part_groups(
                &mut body,
                score,
                &staff_refs,
                &staff_y,
                &staff_heights_u,
                &row_staff_visible,
                row_idx,
                left_margin_u,
                space,
            );
        }

        // Measures. A clef change inside the row is drawn small at the start of its bar, and the
        // bar's notes are placed against the new clef.
        let mut row_clefs: Vec<Clef> = staff_states
            .iter()
            .map(|state| state.clef.clone())
            .collect();
        let mut mx = left_margin_u * space + header_width_u * space;
        row_extents[row_idx].0 = mx;
        // Where the current system's volta segment starts, with its number if it opens there,
        // and the finished segments (start, end, number, closing hook).
        let mut volta_start: Option<(f32, Option<u8>)> = None;
        let mut volta_segments: Vec<(f32, f32, Option<u8>, bool)> = Vec::new();
        let mut previous_barline_clefs: Vec<Option<Clef>> = vec![None; staff_refs.len()];
        for (col, &measure_idx) in row.measure_indices.iter().enumerate() {
            let mwidth = measure_widths[col];
            // Inside a measured print system, a clef change at the next barline is
            // drawn before it, as engraved music does, in the room the bar reserves for
            // a courtesy clef; the next bar then needs no clef lead of its own.
            let barline_clefs: Vec<Option<Clef>> = if col + 1 == row.measure_indices.len() {
                courtesy_clefs.clone()
            } else if measured_print_active() && print_placement.is_some() {
                staff_refs
                    .iter()
                    .enumerate()
                    .map(|(si_idx, &(pi, si))| {
                        let staff = &score.parts[pi].staves[si];
                        (row_staff_visible[si_idx] && staff.tablature_at(measure_idx + 1).is_none())
                            .then(|| courtesy_clef_after(staff, measure_idx).cloned())
                            .flatten()
                    })
                    .collect()
            } else {
                vec![None; staff_refs.len()]
            };
            // The bar's notes stop short of a clef before its barline.
            let notes_width = if col + 1 == row.measure_indices.len() {
                mwidth - courtesy_clef_width_u * space
            } else if barline_clefs.iter().any(Option::is_some) {
                mwidth - courtesy_clef_reserve_u(score, measure_idx) * space
            } else {
                mwidth
            };
            measure_lefts.insert((row_idx, measure_idx), mx);
            let saved_clefs = row_clefs.clone();
            let body_checkpoint = body.len();
            let obstacle_checkpoint = resolved_annotation_obstacles.len();
            let mut shared_alignment = true;
            loop {
                let mut text_clear = true;
                let mut deferred_texts = Vec::new();
                for (si_idx, &(pi, si)) in staff_refs.iter().enumerate() {
                    if !row_staff_visible[si_idx] {
                        continue;
                    }
                    let bottom_y = staff_y[si_idx] + staff_heights_u[si_idx] * space;
                    let staff_ref = &score.parts[pi].staves[si];
                    let mut clef_lead_u = 0.0;
                    if col > 0
                        && staff_ref.tablature_at(measure_idx).is_none()
                        && let Some(change) = staff_ref.measures[measure_idx].clef.as_ref()
                        && *change != row_clefs[si_idx]
                        && previous_barline_clefs[si_idx].as_ref() == Some(change)
                    {
                        row_clefs[si_idx] = change.clone();
                    } else if col > 0
                        && staff_ref.tablature_at(measure_idx).is_none()
                        && let Some(change) = staff_ref.measures[measure_idx].clef.as_ref()
                        && *change != row_clefs[si_idx]
                    {
                        geometry::clef_bottom_line(change)?;
                        let clef_x = mx + 0.4 * space;
                        let mut glyph = String::new();
                        let width = write_clef(&mut glyph, change, clef_x, bottom_y, space)?;
                        let _ = write!(
                            body,
                            r#"<g class="acorde-clef-change" transform="translate({x} {y}) scale(0.75) translate({nx} {ny})">{glyph}</g>"#,
                            x = f(clef_x),
                            y = f(bottom_y),
                            nx = f(-clef_x),
                            ny = f(-bottom_y)
                        );
                        clef_lead_u = 0.4 + width / space * 0.75;
                        row_clefs[si_idx] = change.clone();
                    }
                    if let Some((old, new)) = inline_keys[col][si_idx] {
                        let key_x = mx + (clef_lead_u + 0.4) * space;
                        let width = write_key_cancellations(
                            &mut body,
                            &row_clefs[si_idx],
                            old,
                            new,
                            key_x,
                            bottom_y,
                            space,
                        );
                        write_key_signature(
                            &mut body,
                            &row_clefs[si_idx],
                            new,
                            key_x + width,
                            bottom_y,
                            space,
                        )?;
                    }
                    if let Some((time, symbol)) = inline_meters[col][si_idx].as_ref() {
                        let time_x = mx + (clef_lead_u + inline_key_widths_u[col] + 0.4) * space;
                        let _ = write!(
                            body,
                            r#"<g class="acorde-time-sig-change" data-part="{pi}" data-staff="{si}" data-measure="{measure_idx}">"#
                        );
                        write_time_signature(&mut body, time, *symbol, time_x, bottom_y, space);
                        body.push_str("</g>");
                    }
                    let clef = &row_clefs[si_idx];
                    // Where this part's other staves sit, for notes written across to them,
                    // and the clefs those notes read there: the staff's clef at this bar's
                    // start, then its changes inside the bar. `row_clefs` cannot say: a
                    // staff drawn later has not applied this bar's clef change yet, and one
                    // drawn earlier has already moved on to its last mid-bar clef.
                    let mut cross_frames: HashMap<usize, CrossFrame> = HashMap::new();
                    for (other_idx, &(other_pi, other_si)) in staff_refs.iter().enumerate() {
                        let other_measure = score.parts[other_pi].staves[other_si]
                            .measures
                            .get(measure_idx);
                        let other_clef = other_measure
                            .and_then(|m| m.clef.as_ref())
                            .filter(|_| col > 0)
                            .unwrap_or(&saved_clefs[other_idx]);
                        if other_pi == pi
                            && other_si != si
                            && row_staff_visible[other_idx]
                            && let Ok(bottom_line) = geometry::clef_bottom_line(other_clef)
                        {
                            let changes = other_measure
                                .map(|m| {
                                    m.mid_clefs
                                        .iter()
                                        .filter_map(|change| {
                                            Some((
                                                change.offset.beats()?,
                                                geometry::clef_bottom_line(&change.clef).ok()?,
                                            ))
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            cross_frames.insert(
                                other_si,
                                CrossFrame {
                                    bottom_line,
                                    changes,
                                    bottom_y: staff_y[other_idx]
                                        + staff_heights_u[other_idx] * space,
                                },
                            );
                        }
                    }
                    let mut measure_body = String::new();
                    render_measure(
                        &mut measure_body,
                        score,
                        layout,
                        pi,
                        si,
                        measure_idx,
                        row_idx,
                        col > 0,
                        clef,
                        mx,
                        bottom_y,
                        notes_width,
                        clef_lead_u + inline_meter_widths_u[col] + inline_key_widths_u[col],
                        lyric_room_u(col),
                        &cross_frames,
                        space,
                        if print_placement.is_some() {
                            print_lyric_font_size_u().max(12.0 / space)
                        } else {
                            LYRIC_FONT_SIZE_U
                        },
                        if print_placement.is_some() {
                            PRINT_LYRIC_CHAR_WIDTH_U
                        } else {
                            LYRIC_CHAR_WIDTH_U
                        },
                        lyric_baselines.get(&(pi, si, row_idx)).copied(),
                        upper_lyric_baselines.get(&(pi, si, row_idx)).copied(),
                        &lyric_baselines,
                        &upper_lyric_baselines,
                        // Print chord names share the 3.24 mm expression-text floor.
                        if print_placement.is_some() {
                            annotation_font_size_u().max(1.8)
                        } else {
                            annotation_font_size_u()
                        },
                        options.interactive,
                        &mandatory,
                        &courtesy,
                        &mut note_points,
                        &mut beam_tip_points,
                        &mut resolved_annotation_obstacles,
                        &mut deferred_texts,
                        shared_alignment,
                        &ottava_shifts,
                    )?;
                    if let Some(gap) = lyric_space_after
                        .as_deref_mut()
                        .and_then(|g| g.get_mut(si_idx))
                        && let Some(text) = deferred_texts.last()
                    {
                        // Collision resolution can move a syllable below its nominal verse line.
                        for lyric in text
                            .semantic_placements
                            .iter()
                            .filter(|p| p.resource_key.starts_with("lyric:"))
                        {
                            let bottom =
                                lyric.y_mm + lyric.metrics.top_mm + lyric.metrics.height_mm;
                            *gap = gap.max((bottom - bottom_y) / space + 0.5);
                        }
                    }
                    deferred_texts
                        .last_mut()
                        .expect("each measure queues its text")
                        .measure_body = measure_body;
                    if staff_ref.tablature_at(measure_idx).is_none()
                        && let Some(change) = staff_ref.measures[measure_idx].mid_clefs.last()
                    {
                        row_clefs[si_idx] = change.clef.clone();
                    }
                }
                // Notes on every staff must be placed before inter-staff text collision checks.
                let row_end_x = deferred_texts
                    .iter()
                    .map(|text| text.x + text.width)
                    .fold(f32::NEG_INFINITY, f32::max);
                let _row_end = RowTextEndScope::new(row_end_x);
                for text in deferred_texts {
                    let mut neighbor_heads = Vec::new();
                    for &(pi, si) in &staff_refs {
                        let Some(measure) = score.parts[pi].staves[si].measures.get(text.measure)
                        else {
                            continue;
                        };
                        for (vi, voice) in measure.voices.iter().enumerate() {
                            for (ni, note) in voice.iter().enumerate() {
                                let Some(&(head_x, head_y, stem_up, row)) =
                                    note_points.get(&(pi, si, text.measure, vi, ni))
                                else {
                                    continue;
                                };
                                if row != text.row || note.is_rest {
                                    continue;
                                }
                                let positions: Vec<_> = note
                                    .pitches
                                    .iter()
                                    .map(|pitch| {
                                        geometry::staff_position(&pitch.step, pitch.octave, 0)
                                    })
                                    .collect();
                                let reference = if stem_up {
                                    positions.iter().min()
                                } else {
                                    positions.iter().max()
                                };
                                if let Some(reference) = reference {
                                    let offsets = chord_notehead_offsets(&positions, stem_up);
                                    for (position, offset) in positions.iter().zip(offsets) {
                                        neighbor_heads.push((
                                            head_x + offset * space,
                                            head_y
                                                - ((*position - *reference) as f32 * 0.5) * space,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    body.push_str(
                        text.measure_body
                            .strip_suffix("</g>")
                            .expect("measure group closes"),
                    );
                    let measure = &score.parts[text.part].staves[text.staff].measures[text.measure];
                    let above_escape = if shared_alignment
                        && print_placement.is_none()
                        && layout.rows.len() == 1
                        && row.measure_indices.len() == 1
                        && score.parts.len() == 1
                        && score.parts[0].staves.len() == 1
                        && score.parts[text.part].staves[text.staff]
                            .tablature_at(text.measure)
                            .is_none()
                        && simple_above_text_escape(score, measure)
                        && text.semantic_placements.is_empty()
                    {
                        let top = neighbor_heads
                            .iter()
                            .map(|&(_, y)| y)
                            .chain(beam_tip_points.iter().filter_map(|(&(p, s, m, _, _), &y)| {
                                (p == text.part && s == text.staff && m == text.measure)
                                    .then_some(y)
                            }))
                            .fold(
                                text.bottom_y
                                    - staff_height_u(score, text.part, text.staff) * space,
                                f32::min,
                            );
                        Some((top - 2.0 * space, options.width))
                    } else {
                        None
                    };
                    text_clear &= render_measure_text(
                        &mut body,
                        &score.parts[text.part].staves[text.staff].measures[text.measure],
                        text.part,
                        text.staff,
                        text.measure,
                        text.total_beats,
                        text.content_x0,
                        text.x,
                        text.bottom_y,
                        text.width,
                        space,
                        options.interactive,
                        config.measure_text_scale(),
                        &note_points,
                        &text.semantic_placements,
                        &neighbor_heads,
                        above_escape,
                        &placed_slur_curves(
                            score,
                            layout,
                            &note_points,
                            &beam_tip_points,
                            text.measure,
                            text.x + text.width,
                            space,
                        ),
                        default_expression_below(score, text.part, text.staff, measure),
                    )?;
                    body.push_str("</g>");
                }
                if text_clear || !shared_alignment {
                    break;
                }
                // If an aligned attempt has no usable lane, restore the previous
                // conservative spacing instead of introducing a new collision.
                body.truncate(body_checkpoint);
                resolved_annotation_obstacles.truncate(obstacle_checkpoint);
                row_clefs.clone_from(&saved_clefs);
                note_points.remove_measure(measure_idx);
                beam_tip_points.retain(|&(_, _, measure, _, _), _| measure != measure_idx);
                shared_alignment = false;
            }
            let bar_x = mx + mwidth;
            {
                for (si_idx, change) in barline_clefs.iter().enumerate() {
                    let Some(change) = change else { continue };
                    let bottom_y = staff_y[si_idx] + staff_heights_u[si_idx] * space;
                    let clef_x = mx + notes_width + 0.3 * space;
                    let mut glyph = String::new();
                    write_clef(&mut glyph, change, clef_x, bottom_y, space)?;
                    let _ = write!(
                        body,
                        r#"<g class="acorde-clef-change acorde-courtesy-clef" transform="translate({x} {y}) scale(0.75) translate({nx} {ny})">{glyph}</g>"#,
                        x = f(clef_x),
                        y = f(bottom_y),
                        nx = f(-clef_x),
                        ny = f(-bottom_y)
                    );
                }
            }
            previous_barline_clefs = barline_clefs;
            let measure =
                &score.parts[staff_refs[0].0].staves[staff_refs[0].1].measures[measure_idx];
            write_grouped_barlines(
                &mut body,
                score,
                &staff_refs,
                &row_staff_visible,
                &staff_line_ranges,
                measure_idx,
                false,
                bar_x,
                space,
            )?;
            // A bar's own left barline (a forward repeat) is drawn over the previous bar's
            // right one inside a system too, not only at its start.
            write_grouped_barlines(
                &mut body,
                score,
                &staff_refs,
                &row_staff_visible,
                &staff_line_ranges,
                measure_idx,
                true,
                mx,
                space,
            )?;
            // Bar number at the start of every system after the first.
            if col == 0 && row_idx > 0 {
                let label = measure.number.max(1).to_string();
                let measured = measured_print_active();
                let beside = measured && left_margin_u > annotation_text_width_u(&label) + 1.0;
                let number_x = (left_margin_u - if beside { 0.45 } else { 0.0 }) * space;
                let number_y = system_top_y - if measured && !beside { 3.5 } else { 1.2 } * space;
                let _ = write!(
                    body,
                    r#"<text class="acorde-measure-number" data-part="{}" data-staff="{}" data-measure="{}" x="{}" y="{}" text-anchor="{}" font-family="serif" font-style="italic" font-size="{}">{label}</text>"#,
                    staff_refs[0].0,
                    staff_refs[0].1,
                    measure_idx,
                    f(number_x),
                    f(number_y),
                    if beside { "end" } else { "start" },
                    f(if measured { 1.5 * space } else { 1.2 * space })
                );
            }
            // Volta brackets over the top staff: opened with their number, closed with a
            // hook at an ending's last bar, carried unlabelled into the next system. Drawn
            // once the system's notes are placed, clear of the highest of them.
            let begins = measure
                .volta
                .as_ref()
                .filter(|volta| matches!(volta.kind.as_str(), "begin" | "begin_end"));
            if let Some(volta) = begins {
                open_volta = Some(volta.number);
                open_volta_hidden = measure.volta_hidden;
                volta_start =
                    (!open_volta_hidden).then_some((mx + 0.2 * space, Some(volta.number)));
            } else if col == 0 && open_volta.is_some() && !open_volta_hidden {
                volta_start = Some((mx, None));
            }
            // An ending whose source never stops it closes at the repeat that sends the
            // music back (Grandval, "Les clochettes": a first ending left open ran
            // over every later system to the end of the song).
            let ends = measure
                .volta
                .as_ref()
                .is_some_and(|volta| matches!(volta.kind.as_str(), "end" | "begin_end"))
                || (open_volta.is_some()
                    && matches!(
                        measure.barline_right,
                        acorde_core::Barline::RepeatEnd | acorde_core::Barline::RepeatBoth
                    ));
            if ends && volta_start.is_none() {
                open_volta = None;
                open_volta_hidden = false;
            }
            let row_ends = col + 1 == row.measure_indices.len();
            if let Some((start_x, label)) = volta_start
                && (ends || row_ends)
            {
                volta_segments.push((start_x, mx + mwidth - 0.2 * space, label, ends));
                volta_start = None;
                if ends {
                    open_volta = None;
                }
            }
            mx += mwidth;
        }
        row_extents[row_idx].1 = mx;
        if let Some(&(top_part, top_staff)) = staff_refs.first() {
            for (start_x, end_x, label, closes) in volta_segments {
                // Clear the top staff's notes under the bracket (their anchors plus a stem).
                let highest_note = note_points
                    .iter()
                    .filter(|(key, point)| {
                        key.0 == top_part
                            && key.1 == top_staff
                            && point.3 == row_idx
                            && point.0 >= start_x - space
                            && point.0 <= end_x + space
                    })
                    .map(|(_, point)| point.1 - 3.8 * space)
                    .fold(f32::INFINITY, f32::min);
                let y = (system_top_y - 2.4 * space).min(highest_note);
                let hook = 1.8 * space;
                let mut d = if label.is_some() {
                    format!("M {} {} L {} {}", f(start_x), f(y + hook), f(start_x), f(y))
                } else {
                    format!("M {} {}", f(start_x), f(y))
                };
                let _ = write!(d, " L {} {}", f(end_x), f(y));
                if closes {
                    let _ = write!(d, " L {} {}", f(end_x), f(y + hook));
                }
                let _ = write!(
                    body,
                    r#"<path class="acorde-volta" d="{d}" fill="none" stroke="black" stroke-width="{}"/>"#,
                    f(0.1 * space)
                );
                if let Some(number) = label {
                    let _ = write!(
                        body,
                        r#"<text class="acorde-volta-number" x="{}" y="{}" font-family="serif" font-size="{}">{number}.</text>"#,
                        f(start_x + 0.3 * space),
                        f(y + 1.3 * space),
                        f(if measured_print_active() {
                            1.5 * space
                        } else {
                            1.3 * space
                        })
                    );
                }
            }
        }
    }

    if measured_print_active() {
        render_grouped_arpeggios(&mut body, score, &note_points, space);
    }
    #[cfg(feature = "font-metrics")]
    if measured_print_active() {
        crate::lyric_connections::render(
            &mut body,
            score,
            &note_points,
            &resolved_annotation_obstacles,
            &row_extents,
            &lyric_baselines,
            &upper_lyric_baselines,
            space,
        );
    }
    if !measured_print_active() {
        render_cross_measure_lyric_hyphens(
            &mut body,
            score,
            &note_points,
            &resolved_annotation_obstacles,
            space,
        );
        render_lyric_extenders(
            &mut body,
            score,
            &note_points,
            &resolved_annotation_obstacles,
            space,
            if print_placement.is_some() {
                PRINT_LYRIC_CHAR_WIDTH_U
            } else {
                LYRIC_CHAR_WIDTH_U
            },
        );
    }
    render_cross_measure_tab_technique_connections(
        &mut body,
        score,
        &note_points,
        &row_edges,
        space,
        &resolved_annotation_obstacles,
    );
    render_all_spans(
        &mut body,
        score,
        layout,
        &note_points,
        &beam_tip_points,
        &row_tops,
        &staff_bottoms,
        &measure_lefts,
        &row_edges,
        space,
        options.interactive,
        &resolved_annotation_obstacles,
    );

    if !document {
        return Ok((body, None));
    }
    let svg = format_svg(score, layout, &body, options.width, total_height);
    let metadata = build_render_metadata(
        score,
        &staff_refs,
        note_points.into_map(),
        space,
        options.width,
        total_height,
    );
    Ok((svg, Some(metadata)))
}

fn format_svg(score: &Score, layout: &LayoutResult, body: &str, width: f32, height: f32) -> String {
    let title = escape_xml(&score.metadata.title);
    let description = escape_xml(&format!(
        "{} parts, {} systems",
        score.parts.len(),
        layout.rows.len().max(1)
    ));
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" role="img"><title>{title}</title><desc>{description}</desc><g class="acorde-score">{body}</g></svg>"#,
        w = f(width),
        h = f(height),
        title = title,
        description = description,
    )
}

fn build_render_metadata(
    score: &Score,
    staff_refs: &[(usize, usize)],
    note_points: NotePointMap,
    space: f32,
    width: f32,
    total_height: f32,
) -> RenderMetadata {
    let mut address_bounds: Vec<AddressBounds> = note_points
        .into_iter()
        .map(
            |((part, staff, measure, voice, note), (x, y, _, _))| AddressBounds {
                part,
                staff,
                measure,
                voice,
                note,
                x: x - 0.6 * space,
                y: y - 0.6 * space,
                width: 1.2 * space,
                height: 1.2 * space,
            },
        )
        .collect();
    address_bounds.sort_by_key(|b| (b.part, b.staff, b.measure, b.voice, b.note));
    let measure_count = staff_refs
        .iter()
        .map(|&(part, staff)| score.parts[part].staves[staff].measures.len())
        .max()
        .unwrap_or(0);
    let note_count = address_bounds.len();
    let score_texts = collect_score_texts(score);
    let text_annotations = collect_text_annotations(score);
    let tablature_positions = collect_tablature_positions(score);
    let tablature_staves = collect_tablature_staves(score, staff_refs);
    let tablature_changes = collect_tablature_changes(score, staff_refs);
    let harmony_ranges = collect_harmony_ranges(score);
    let tablature_technique_connections = collect_tablature_technique_connections(score);
    let note_semantics = collect_note_semantics(score);
    let object_style_overrides = score.object_style_overrides.clone();
    let harp_pedal_diagrams = collect_harp_pedal_diagrams(score);
    let staff_presentations = score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(part, value)| {
            value.staves.iter().enumerate().map(move |(staff, value)| {
                crate::StaffPresentationMetadata {
                    part,
                    staff,
                    presentation: value.presentation.clone(),
                }
            })
        })
        .collect();
    let section_breaks = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map(|staff| {
            staff
                .measures
                .iter()
                .enumerate()
                .filter_map(|(measure, value)| value.section_break.then_some(measure))
                .collect()
        })
        .unwrap_or_default();
    let accessible_text = format!(
        "{}; {} parts, {} staves, {} measures, {} note events",
        score.metadata.title,
        score.parts.len(),
        staff_refs.len(),
        measure_count,
        note_count
    );
    RenderMetadata {
        contract_version: SVG_CONTRACT_VERSION,
        width,
        height: total_height,
        part_count: score.parts.len(),
        staff_count: staff_refs.len(),
        measure_count,
        note_count,
        view: None,
        accessible_text,
        address_bounds,
        score_texts,
        text_annotations,
        tablature_positions,
        tablature_staves,
        tablature_changes,
        harmony_ranges,
        tablature_technique_connections,
        note_semantics,
        object_style_overrides,
        harp_pedal_diagrams,
        section_breaks,
        staff_presentations,
    }
}

fn collect_harp_pedal_diagrams(score: &Score) -> Vec<crate::HarpPedalDiagramMetadata> {
    score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(part_index, part)| {
            part.staves
                .iter()
                .enumerate()
                .flat_map(move |(staff_index, staff)| {
                    staff
                        .measures
                        .iter()
                        .enumerate()
                        .flat_map(move |(measure_index, measure)| {
                            measure
                                .harp_pedal_diagrams
                                .iter()
                                .cloned()
                                .map(move |diagram| crate::HarpPedalDiagramMetadata {
                                    part: part_index,
                                    staff: staff_index,
                                    measure: measure_index,
                                    diagram,
                                })
                        })
                })
        })
        .collect()
}

fn collect_score_texts(score: &Score) -> Vec<ScoreTextMetadata> {
    score
        .texts
        .iter()
        .cloned()
        .map(|styled| ScoreTextMetadata {
            style: styled.style,
            text: styled.text,
            placement: styled.placement,
            offset_x: styled.offset_x,
            offset_y: styled.offset_y,
            relative_x: styled.relative_x,
            relative_y: styled.relative_y,
        })
        .collect()
}

fn collect_tablature_staves(
    score: &Score,
    staff_refs: &[(usize, usize)],
) -> Vec<TablatureStaffMetadata> {
    staff_refs
        .iter()
        .filter_map(|&(part, staff)| {
            score.parts[part].staves[staff]
                .tablature
                .as_ref()
                .map(|tab| TablatureStaffMetadata {
                    part,
                    staff,
                    lines: tab.lines,
                    tuning_midi: tab.tuning_midi.clone(),
                    capo: tab.capo,
                    rhythm_display: score.parts[part].staves[staff]
                        .presentation
                        .tablature_rhythm_display,
                    fret_mark_style: score.parts[part].staves[staff]
                        .presentation
                        .tablature_fret_mark_style,
                })
        })
        .collect()
}

fn collect_tablature_changes(
    score: &Score,
    staff_refs: &[(usize, usize)],
) -> Vec<TablatureChangeMetadata> {
    staff_refs
        .iter()
        .flat_map(|&(part, staff)| {
            score.parts[part].staves[staff]
                .measures
                .iter()
                .enumerate()
                .filter_map(move |(measure, value)| {
                    value
                        .tablature_change
                        .as_ref()
                        .map(|tab| TablatureChangeMetadata {
                            part,
                            staff,
                            measure,
                            lines: tab.lines,
                            tuning_midi: tab.tuning_midi.clone(),
                            capo: tab.capo,
                        })
                })
        })
        .collect()
}

fn collect_tablature_technique_connections(
    score: &Score,
) -> Vec<TablatureTechniqueConnectionMetadata> {
    let mut connections = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            if staff.tablature.is_none() {
                continue;
            }
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, pair) in voice.windows(2).enumerate() {
                        append_tab_technique_connections(
                            &mut connections,
                            &pair[0],
                            &pair[1],
                            (
                                part_index,
                                staff_index,
                                measure_index,
                                voice_index,
                                note_index,
                            ),
                            (
                                part_index,
                                staff_index,
                                measure_index,
                                voice_index,
                                note_index + 1,
                            ),
                            false,
                        );
                    }
                }
            }
            for measure_index in 1..staff.measures.len() {
                let previous = &staff.measures[measure_index - 1];
                let current = &staff.measures[measure_index];
                for voice_index in 0..previous.voices.len().min(current.voices.len()) {
                    let Some(previous_note) = previous.voices[voice_index].last() else {
                        continue;
                    };
                    let Some(current_note) = current.voices[voice_index].first() else {
                        continue;
                    };
                    append_tab_technique_connections(
                        &mut connections,
                        previous_note,
                        current_note,
                        (
                            part_index,
                            staff_index,
                            measure_index - 1,
                            voice_index,
                            previous.voices[voice_index].len() - 1,
                        ),
                        (part_index, staff_index, measure_index, voice_index, 0),
                        true,
                    );
                }
            }
        }
    }
    connections
}

fn append_tab_technique_connections(
    connections: &mut Vec<TablatureTechniqueConnectionMetadata>,
    previous: &Note,
    current: &Note,
    previous_key: NoteKey,
    current_key: NoteKey,
    cross_measure: bool,
) {
    let Some(technique) = current.guitar_technique.clone() else {
        return;
    };
    if previous.is_rest
        || current.is_rest
        || !matches!(
            technique,
            acorde_core::GuitarTechnique::Slide
                | acorde_core::GuitarTechnique::HammerOn
                | acorde_core::GuitarTechnique::PullOff
        )
    {
        return;
    }
    let previous_positions = if previous.tab_positions.is_empty() {
        previous.tab_position.as_slice()
    } else {
        previous.tab_positions.as_slice()
    };
    let current_positions = if current.tab_positions.is_empty() {
        current.tab_position.as_slice()
    } else {
        current.tab_positions.as_slice()
    };
    for (index, current_position) in current_positions.iter().enumerate() {
        let Some(_previous_position) = previous_positions
            .iter()
            .find(|candidate| candidate.string == current_position.string)
            .or_else(|| {
                (previous_positions.len() == current_positions.len())
                    .then(|| previous_positions.get(index))
                    .flatten()
            })
        else {
            continue;
        };
        connections.push(TablatureTechniqueConnectionMetadata {
            start: note_addr(previous_key),
            end: note_addr(current_key),
            technique: technique.clone(),
            string: current_position.string,
            cross_measure,
        });
    }
}

fn note_addr((part, staff, measure, voice, note): NoteKey) -> acorde_core::NoteAddr {
    acorde_core::NoteAddr {
        part,
        staff,
        measure,
        voice,
        note,
    }
}

fn collect_note_semantics(score: &Score) -> Vec<NoteSemanticMetadata> {
    let mut semantics = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        semantics.push(NoteSemanticMetadata {
                            part: part_index,
                            staff: staff_index,
                            measure: measure_index,
                            voice: voice_index,
                            note: note_index,
                            is_unpitched: note.is_unpitched,
                            tie_start: note.tie_start,
                            tie_end: note.tie_end,
                            duration_beats: note.beats(),
                            pitch_midi_cents: note
                                .pitches
                                .iter()
                                .map(acorde_core::Pitch::to_midi_cents)
                                .collect(),
                            offset_x: note.offset_x,
                            offset_y: note.offset_y,
                            relative_x: note.relative_x,
                            relative_y: note.relative_y,
                            dynamic: note
                                .dynamic
                                .as_ref()
                                .map(|value| value.to_musicxml_str().to_owned()),
                            lyric: note.lyric.as_ref().map(|value| value.text.clone()),
                            chord_label: note
                                .chord_symbol
                                .as_ref()
                                .map(|value| value.display_text()),
                            technique_text: note.technique_text.clone(),
                            articulations: note
                                .articulations
                                .iter()
                                .map(articulation_metadata_name)
                                .collect(),
                            guitar_technique: note.guitar_technique.clone(),
                            guitar_bend_alter_cents: note.guitar_bend_alter_cents,
                            guitar_bend_curve: note.guitar_bend_curve.clone(),
                            fingerings: if note.fingerings.is_empty() {
                                note.fingering.into_iter().collect()
                            } else {
                                note.fingerings.clone()
                            },
                            instrument_id: note.instrument_id.clone(),
                            microtone_cents: note
                                .pitches
                                .iter()
                                .map(|pitch| pitch.microtone_cents)
                                .collect(),
                        });
                    }
                }
            }
        }
    }
    semantics
}

fn articulation_metadata_name(articulation: &acorde_core::Articulation) -> String {
    match articulation {
        acorde_core::Articulation::Staccato => "staccato".to_owned(),
        acorde_core::Articulation::Staccatissimo => "staccatissimo".to_owned(),
        acorde_core::Articulation::Accent => "accent".to_owned(),
        acorde_core::Articulation::Tenuto => "tenuto".to_owned(),
        acorde_core::Articulation::Marcato => "marcato".to_owned(),
        acorde_core::Articulation::Fermata => "fermata".to_owned(),
        acorde_core::Articulation::Trill => "trill".to_owned(),
        acorde_core::Articulation::Mordent => "mordent".to_owned(),
        acorde_core::Articulation::InvertedMordent => "inverted-mordent".to_owned(),
        acorde_core::Articulation::Turn => "turn".to_owned(),
        acorde_core::Articulation::InvertedTurn => "inverted-turn".to_owned(),
        acorde_core::Articulation::Shake => "shake".to_owned(),
        acorde_core::Articulation::Tremolo(level) => format!("tremolo-{level}"),
        acorde_core::Articulation::BreathMark => "breath-mark".to_owned(),
        acorde_core::Articulation::Caesura => "caesura".to_owned(),
        acorde_core::Articulation::UpBow => "up-bow".to_owned(),
        acorde_core::Articulation::DownBow => "down-bow".to_owned(),
        acorde_core::Articulation::Harmonic => "harmonic".to_owned(),
        acorde_core::Articulation::OpenString => "open-string".to_owned(),
        acorde_core::Articulation::Stopped => "stopped".to_owned(),
        acorde_core::Articulation::SnapPizzicato => "snap-pizzicato".to_owned(),
        acorde_core::Articulation::Tap => "tap".to_owned(),
        acorde_core::Articulation::LeftHandTap => "left-hand-tap".to_owned(),
        acorde_core::Articulation::Vibrato => "vibrato".to_owned(),
        acorde_core::Articulation::Scoop => "scoop".to_owned(),
        acorde_core::Articulation::Plop => "plop".to_owned(),
        acorde_core::Articulation::Doit => "doit".to_owned(),
        acorde_core::Articulation::Falloff => "falloff".to_owned(),
        _ => "articulation".to_owned(),
    }
}

fn collect_harmony_ranges(score: &Score) -> Vec<HarmonyRangeMetadata> {
    let mut ranges = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        let Some(chord) = &note.chord_symbol else {
                            continue;
                        };
                        let Some(end) = &chord.range_end else {
                            continue;
                        };
                        ranges.push(HarmonyRangeMetadata {
                            start: acorde_core::NoteAddr {
                                part: part_index,
                                staff: staff_index,
                                measure: measure_index,
                                voice: voice_index,
                                note: note_index,
                            },
                            end: end.clone(),
                            label: chord.display_text(),
                        });
                    }
                }
            }
        }
    }
    ranges
}

fn collect_tablature_positions(score: &Score) -> Vec<crate::TablaturePositionMetadata> {
    let mut positions = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        let authored = if note.tab_positions.is_empty() {
                            note.tab_position.as_slice()
                        } else {
                            note.tab_positions.as_slice()
                        };
                        positions.extend(authored.iter().enumerate().map(|(position, tab)| {
                            crate::TablaturePositionMetadata {
                                part: part_index,
                                staff: staff_index,
                                measure: measure_index,
                                voice: voice_index,
                                note: note_index,
                                position,
                                string: tab.string,
                                fret: tab.fret,
                            }
                        }));
                    }
                }
            }
        }
    }
    positions
}

fn collect_text_annotations(score: &Score) -> Vec<TextAnnotation> {
    score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(part_index, part)| {
            part.staves
                .iter()
                .enumerate()
                .flat_map(move |(staff_index, staff)| {
                    staff
                        .measures
                        .iter()
                        .enumerate()
                        .flat_map(move |(measure_index, measure)| {
                            measure_text_entries(measure)
                                .into_iter()
                                .map(move |styled| TextAnnotation {
                                    part: part_index,
                                    staff: staff_index,
                                    measure: measure_index,
                                    style: styled.style,
                                    text: styled.text,
                                    placement: styled.placement,
                                    offset_x: styled.offset_x,
                                    offset_y: styled.offset_y,
                                    relative_x: styled.relative_x,
                                    relative_y: styled.relative_y,
                                })
                        })
                })
        })
        .collect()
}

pub(crate) fn collect_annotations(
    score: &Score,
    layout: &LayoutResult,
    metadata: &RenderMetadata,
    providers: &[&dyn RenderAnnotation],
) -> Result<Vec<SvgAnnotation>, RenderAnnotationError> {
    let mut ordered = providers.to_vec();
    ordered.sort_by_key(|provider| provider.id());
    let mut provider_ids = std::collections::BTreeSet::new();
    let mut annotations = Vec::new();
    for provider in ordered {
        let provider_id = provider.id();
        if provider_id.is_empty() {
            return Err(RenderAnnotationError::EmptyProviderId);
        }
        if !provider_ids.insert(provider_id) {
            return Err(RenderAnnotationError::DuplicateProviderId(
                provider_id.into(),
            ));
        }
        let marks = provider.annotate(score, layout, metadata);
        let count = annotations.len().saturating_add(marks.len());
        if count > crate::MAX_RENDER_ANNOTATIONS {
            return Err(RenderAnnotationError::TooManyAnnotations { count });
        }
        annotations.extend(marks.into_iter().map(|annotation| {
            let collision = provider.collision_policy(&annotation);
            (annotation, collision)
        }));
    }
    annotations.sort_by(|(a, _), (b, _)| a.id.cmp(&b.id));
    let mut ids = std::collections::BTreeSet::new();
    for (annotation, collision) in &annotations {
        if annotation.id.is_empty() {
            return Err(RenderAnnotationError::EmptyAnnotationId);
        }
        if !ids.insert(annotation.id.clone()) {
            return Err(RenderAnnotationError::DuplicateAnnotationId(
                annotation.id.clone(),
            ));
        }
        if !annotation.x.is_finite() || !annotation.y.is_finite() {
            return Err(RenderAnnotationError::NonFiniteCoordinate {
                id: annotation.id.clone(),
            });
        }
        if annotation.text.len() > crate::MAX_ANNOTATION_TEXT_BYTES {
            return Err(RenderAnnotationError::AnnotationTextTooLarge {
                id: annotation.id.clone(),
                size: annotation.text.len(),
            });
        }
        if let Some(character) = annotation
            .text
            .chars()
            .find(|&character| !crate::is_valid_xml_char(character))
        {
            return Err(RenderAnnotationError::InvalidXmlCharacter {
                id: annotation.id.clone(),
                codepoint: character as u32,
            });
        }
        if let Some((metrics, _)) = collision {
            validate_annotation_collision_metrics(&annotation.id, metrics)?;
        }
    }
    resolve_annotation_collisions(&mut annotations)?;
    Ok(annotations
        .into_iter()
        .map(|(annotation, _)| annotation)
        .collect())
}

fn validate_annotation_collision_metrics(
    id: &str,
    metrics: &SvgAnnotationMetrics,
) -> Result<(), RenderAnnotationError> {
    if !metrics.left_px.is_finite()
        || !metrics.top_px.is_finite()
        || !metrics.width_px.is_finite()
        || !metrics.height_px.is_finite()
        || metrics.width_px < 0.0
        || metrics.height_px < 0.0
    {
        return Err(RenderAnnotationError::InvalidCollisionMetrics { id: id.into() });
    }
    Ok(())
}

fn resolve_annotation_collisions(
    annotations: &mut [(
        SvgAnnotation,
        Option<(SvgAnnotationMetrics, SvgAnnotationCollisionPolicy)>,
    )],
) -> Result<(), RenderAnnotationError> {
    let selected = annotations
        .iter()
        .enumerate()
        .filter_map(|(index, (annotation, collision))| {
            collision.map(|(metrics, policy)| {
                (
                    index,
                    annotation.id.clone(),
                    annotation.x,
                    annotation.y,
                    metrics,
                    policy,
                )
            })
        })
        .collect::<Vec<_>>();
    if selected.len() < 2 {
        return Ok(());
    }
    let mut placements = selected
        .iter()
        .map(|(_, id, x, y, metrics, policy)| {
            let mut value = acorde_layout::GlyphPlacement::default();
            value.resource_key = id.clone();
            value.metrics = {
                let mut value = acorde_layout::GlyphMetrics::default();
                value.advance_mm = 0.0;
                value.left_mm = metrics.left_px;
                value.top_mm = metrics.top_px;
                value.width_mm = metrics.width_px;
                value.height_mm = metrics.height_px;
                value
            };
            value.x_mm = *x;
            value.y_mm = *y;
            value.priority = policy.priority;
            value
        })
        .collect::<Vec<_>>();
    let classes = selected
        .iter()
        .map(|(_, _, _, _, _, policy)| policy.class)
        .collect::<Vec<_>>();
    let directions = selected
        .iter()
        .map(|(_, _, _, _, _, policy)| policy.direction)
        .collect::<Vec<_>>();
    acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .map_err(|_| RenderAnnotationError::CollisionResolution {
        id: selected[0].1.clone(),
    })?;
    for ((index, id, _, _, _, _), placement) in selected.into_iter().zip(placements) {
        annotations[index].0.x = placement.x_mm;
        annotations[index].0.y = placement.y_mm;
        debug_assert_eq!(annotations[index].0.id, id);
    }
    Ok(())
}

fn validate_inputs(
    score: &Score,
    layout: &LayoutResult,
    staff_refs: &[(usize, usize)],
) -> Result<(), RenderError> {
    validate_score_content(score)?;
    validate_measure_text_constraints(score)?;
    validate_layout_references(score, layout, staff_refs)
}

fn validate_score_content(score: &Score) -> Result<(), RenderError> {
    validate_score_text(&score.metadata.title)?;
    for styled in &score.texts {
        validate_score_text(&styled.text)?;
        if styled.enclosure.as_deref().is_some_and(|v| v != "none") {
            return Err(RenderError::InvalidOptions {
                reason: "score-level text enclosures are not yet supported".into(),
            });
        }
    }
    for part in &score.parts {
        validate_score_text(&part.name)?;
        validate_score_text(&part.short_name)?;
        for staff in &part.staves {
            for measure in &staff.measures {
                for direction in &measure.timed_dynamics {
                    if !direction.position_beats.is_finite() || direction.position_beats < 0.0 {
                        return Err(RenderError::InvalidNotePlacement {
                            field: "timed_dynamic.position_beats",
                        });
                    }
                    for component in &direction.components {
                        if let acorde_core::DynamicDirectionComponent::Text(text) = component {
                            validate_score_text(text)?;
                        }
                    }
                }
                for styled in measure_text_entries(measure) {
                    validate_score_text(&styled.text)?;
                    if styled
                        .enclosure
                        .as_deref()
                        .is_some_and(|v| v != "rectangle" && v != "square" && v != "none")
                    {
                        return Err(RenderError::InvalidOptions {
                            reason: format!(
                                "unsupported text enclosure: {}",
                                styled.enclosure.as_deref().unwrap_or_default()
                            ),
                        });
                    }
                }
                for value in [
                    measure.tempo_text.as_deref(),
                    measure.rehearsal.as_deref(),
                    measure.navigation.as_deref(),
                    measure.expression_text.as_deref(),
                ]
                .into_iter()
                .flatten()
                {
                    validate_score_text(value)?;
                }
                for voice in &measure.voices {
                    for note in voice {
                        if let Some(lyric) = &note.lyric {
                            validate_score_text(&lyric.text)?;
                        }
                        for entry in &note.additional_lyrics {
                            validate_score_text(&entry.lyric.text)?;
                        }
                        if let Some(technique) = &note.technique_text {
                            validate_score_text(technique)?;
                        }
                        if let Some(chord) = &note.chord_symbol {
                            validate_score_text(&chord.display_text())?;
                        }
                        for (field, value) in [
                            ("offset_x", note.offset_x),
                            ("offset_y", note.offset_y),
                            ("relative_x", note.relative_x),
                            ("relative_y", note.relative_y),
                        ] {
                            if let Some(value) = value
                                && (!value.is_finite() || !(value as f32).is_finite())
                            {
                                return Err(RenderError::InvalidNotePlacement { field });
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn validate_measure_text_constraints(score: &Score) -> Result<(), RenderError> {
    if !score.parts.iter().all(|p| {
        p.staves
            .iter()
            .all(|s| s.measures.iter().all(|m| m.voices.len() >= 4))
    }) {
        return Err(RenderError::InvalidLayout {
            reason: "every staff measure must contain four voices".into(),
        });
    }
    for styled in &score.texts {
        validate_styled_text_constraints(styled)?;
    }
    for part in &score.parts {
        for staff in &part.staves {
            for measure in &staff.measures {
                for styled in measure_text_entries(measure) {
                    validate_styled_text_constraints(&styled)?;
                }
            }
        }
    }
    Ok(())
}

fn validate_styled_text_constraints(styled: &StyledText) -> Result<(), RenderError> {
    if styled.text.len() > crate::MAX_ANNOTATION_TEXT_BYTES {
        return Err(RenderError::MeasureTextTooLarge {
            size: styled.text.len(),
        });
    }
    for (field, value) in [
        ("position_beats", styled.position_beats),
        ("offset_x", styled.offset_x),
        ("offset_y", styled.offset_y),
        ("relative_x", styled.relative_x),
        ("relative_y", styled.relative_y),
    ] {
        if let Some(value) = value
            && (!value.is_finite() || !(value as f32).is_finite())
        {
            return Err(RenderError::InvalidMeasureTextOffset { field });
        }
    }
    Ok(())
}

fn validate_layout_references(
    score: &Score,
    layout: &LayoutResult,
    staff_refs: &[(usize, usize)],
) -> Result<(), RenderError> {
    for row in &layout.rows {
        for &measure in &row.measure_indices {
            if staff_refs
                .iter()
                .any(|&(part, staff)| measure >= score.parts[part].staves[staff].measures.len())
            {
                return Err(RenderError::InvalidLayout {
                    reason: format!("measure index {measure} is outside a staff"),
                });
            }
        }
    }
    let valid_note = |part: usize, staff: usize, measure: usize, voice: usize, note: usize| {
        score
            .parts
            .get(part)
            .and_then(|p| p.staves.get(staff))
            .and_then(|s| s.measures.get(measure))
            .and_then(|m| m.voices.get(voice))
            .and_then(|v| v.get(note))
            .is_some()
    };
    for mark in &layout.accidentals {
        if !valid_note(
            mark.part,
            mark.staff,
            mark.measure,
            mark.voice,
            mark.note_index,
        ) {
            return Err(RenderError::InvalidLayout {
                reason: "accidental points to a missing note".into(),
            });
        }
    }
    for mark in &layout.courtesy_accidentals {
        if !valid_note(
            mark.part,
            mark.staff,
            mark.measure,
            mark.voice,
            mark.note_index,
        ) {
            return Err(RenderError::InvalidLayout {
                reason: "accidental points to a missing note".into(),
            });
        }
    }
    for group in &layout.beam_groups {
        if group
            .note_indices
            .iter()
            .any(|&note| !valid_note(group.part, group.staff, group.measure, group.voice, note))
        {
            return Err(RenderError::InvalidLayout {
                reason: "beam group points to a missing note".into(),
            });
        }
    }
    for group in &layout.tuplet_groups {
        if group
            .note_indices
            .iter()
            .any(|&note| !valid_note(group.part, group.staff, group.measure, group.voice, note))
        {
            return Err(RenderError::InvalidLayout {
                reason: "tuplet group points to a missing note".into(),
            });
        }
    }
    for span in &layout.spans {
        let (start, end) = span.endpoints();
        if !valid_note(
            start.part,
            start.staff,
            start.measure,
            start.voice,
            start.note,
        ) || !valid_note(end.part, end.staff, end.measure, end.voice, end.note)
        {
            return Err(RenderError::InvalidLayout {
                reason: "span points to a missing note".into(),
            });
        }
    }
    for span in &layout.typed_spanners {
        if !valid_note(
            span.start.part,
            span.start.staff,
            span.start.measure,
            span.start.voice,
            span.start.note,
        ) || !valid_note(
            span.end.part,
            span.end.staff,
            span.end.measure,
            span.end.voice,
            span.end.note,
        ) {
            return Err(RenderError::InvalidLayout {
                reason: "typed spanner points to a missing note".into(),
            });
        }
    }
    Ok(())
}

fn validate_score_text(value: &str) -> Result<(), RenderError> {
    if let Some(character) = value
        .chars()
        .find(|&character| !crate::is_valid_xml_char(character))
    {
        return Err(RenderError::InvalidXmlCharacter {
            codepoint: character as u32,
        });
    }
    Ok(())
}

/// Keyboard names in the languages our licensed corpora use, plus a MuseScore-style
/// instrument id when import kept one.
// ponytail: fixed name list; extend it when a corpus shows another localized name.
fn is_piano_part(part: &acorde_core::Part) -> bool {
    const NAMES: &[&str] = &[
        "piano",
        "harpsichord",
        "pianoforte",
        "fortepiano",
        "klavier",
        "clavier",
        "πιάνο",
        "фортепиано",
        "пианино",
        "ピアノ",
        "钢琴",
        "鋼琴",
        "피아노",
    ];
    let name = part.name.trim().to_lowercase();
    NAMES.contains(&name.as_str())
        || part.instrument.as_ref().is_some_and(|instrument| {
            let id = instrument.id.to_lowercase();
            id.ends_with("piano") || id == "harpsichord" || id.ends_with(".harpsichord")
        })
}

/// Draw part and intra-part staff connectors at the system edge.
fn implicit_piano_brace(part: &acorde_core::Part) -> bool {
    part.staff_groups.is_empty()
        && is_piano_part(part)
        && part.staves.len() == 2
        && part.staves.iter().all(|staff| {
            staff.presentation.visible
                && staff.presentation.kind == acorde_core::StaffKind::Standard
        })
}

#[allow(clippy::too_many_arguments)]
fn render_part_groups(
    body: &mut String,
    score: &Score,
    staff_refs: &[(usize, usize)],
    staff_y: &[f32],
    staff_heights_u: &[f32],
    visible: &[bool],
    row_idx: usize,
    left_margin_u: f32,
    space: f32,
) {
    // A condensed system drops empty staves; a connector joins only the staves it keeps,
    // and a group with none of them kept draws nothing.
    let shown = |i: usize| visible.get(i).copied().unwrap_or(true);
    for group in &score.part_groups {
        if group.symbol == acorde_core::PartGroupSymbol::None {
            continue;
        }
        let indices: Vec<usize> = staff_refs
            .iter()
            .enumerate()
            .filter_map(|(i, &(part, _))| {
                (part >= group.first_part && part <= group.last_part && shown(i)).then_some(i)
            })
            .collect();
        let (Some(&first), Some(&last)) = (indices.first(), indices.last()) else {
            continue;
        };
        let top = staff_y[first];
        let bottom = staff_y[last] + staff_heights_u[last] * space;
        let x = (left_margin_u - 0.35) * space;
        write_group_connector(body, group.symbol.clone(), "part", x, top, bottom, space);
        // Print labels every part at the paper's text size; repeating the first part's
        // abbreviation here at 0.7 space would print it below the text floor.
        if row_idx == 0 && !measured_print_active() {
            let label = score
                .parts
                .get(group.first_part)
                .filter(|p| !p.short_name_hidden)
                .map(|p| p.short_name.as_str())
                .unwrap_or("");
            if !label.is_empty() {
                let _ = write!(
                    body,
                    r#"<text class="acorde-part-label" x="{}" y="{}" text-anchor="end" font-family="serif" font-size="{}">{}</text>"#,
                    f(x - 0.25 * space),
                    f(top + 1.0 * space),
                    f(0.7 * space),
                    escape_xml(label)
                );
            }
        }
    }
    for (part_index, part) in score.parts.iter().enumerate() {
        let inferred = implicit_piano_brace(part);
        let groups = part
            .staff_groups
            .iter()
            .map(|group| (group.first_staff, group.last_staff, group.symbol.clone()))
            .chain(inferred.then_some((0, 1, acorde_core::PartGroupSymbol::Brace)));
        for (first_staff, last_staff, symbol) in groups {
            if symbol == acorde_core::PartGroupSymbol::None {
                continue;
            }
            let first = staff_refs
                .iter()
                .position(|&(pi, si)| pi == part_index && si == first_staff);
            let last = staff_refs
                .iter()
                .position(|&(pi, si)| pi == part_index && si == last_staff);
            let (Some(first), Some(last)) = (first, last) else {
                continue;
            };
            if first > last {
                continue;
            }
            let kept: Vec<usize> = (first..=last).filter(|&i| shown(i)).collect();
            let (Some(&first), Some(&last)) = (kept.first(), kept.last()) else {
                continue;
            };
            // A brace or bracket over one kept staff of a staff group would join nothing.
            if first == last && first_staff != last_staff {
                continue;
            }
            let top = staff_y[first];
            let bottom = staff_y[last] + staff_heights_u[last] * space;
            let x = (left_margin_u - 0.35) * space;
            write_group_connector(body, symbol, "staff", x, top, bottom, space);
        }
    }
}

fn write_group_connector(
    body: &mut String,
    symbol: acorde_core::PartGroupSymbol,
    kind: &str,
    x: f32,
    top: f32,
    bottom: f32,
    space: f32,
) {
    let class = match symbol {
        acorde_core::PartGroupSymbol::None => return,
        acorde_core::PartGroupSymbol::Bracket => "bracket",
        acorde_core::PartGroupSymbol::Square => "square",
        acorde_core::PartGroupSymbol::Brace => "brace",
        acorde_core::PartGroupSymbol::Line => "line",
        _ => "none",
    };
    let path = match symbol {
        acorde_core::PartGroupSymbol::Brace => format!(
            "M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{}",
            f(x),
            f(top),
            f(x - 1.8 * space),
            f(top + 1.0 * space),
            f(x - 1.8 * space),
            f((top + bottom) / 2.0 - 1.0 * space),
            f(x + 0.25 * space),
            f((top + bottom) / 2.0),
            f(x - 1.8 * space),
            f((top + bottom) / 2.0 + 1.0 * space),
            f(x - 1.8 * space),
            f(bottom - 1.0 * space),
            f(x),
            f(bottom)
        ),
        acorde_core::PartGroupSymbol::Bracket => format!(
            "M {},{} Q {},{} {},{} L {},{} Q {},{} {},{}",
            f(x + 0.3 * space),
            f(top - 0.2 * space),
            f(x),
            f(top - 0.2 * space),
            f(x),
            f(top + 0.3 * space),
            f(x),
            f(bottom - 0.3 * space),
            f(x),
            f(bottom + 0.2 * space),
            f(x + 0.3 * space),
            f(bottom + 0.2 * space)
        ),
        acorde_core::PartGroupSymbol::Square => format!(
            "M {},{} L {},{} L {},{} L {},{}",
            f(x + 0.3 * space),
            f(top),
            f(x),
            f(top),
            f(x),
            f(bottom),
            f(x + 0.3 * space),
            f(bottom)
        ),
        _ => format!("M {},{} L {},{}", f(x), f(top), f(x), f(bottom)),
    };
    let _ = write!(
        body,
        r#"<path class="acorde-{}-{}" d="{}" fill="none" stroke="black" stroke-width="{}"/>"#,
        kind,
        class,
        path,
        f(match symbol {
            acorde_core::PartGroupSymbol::None => return,
            acorde_core::PartGroupSymbol::Bracket => 0.16 * space,
            acorde_core::PartGroupSymbol::Square => 0.16 * space,
            acorde_core::PartGroupSymbol::Brace => 0.15 * space,
            acorde_core::PartGroupSymbol::Line => 0.1 * space,
            _ => 0.1 * space,
        })
    );
}

// ── staff / state collection ─────────────────────────────────────────────────────

/// Compute page breathing room from the actual score content. The historical constants remain
/// minimums for ordinary scores, while extreme ledger lines and stems expand the page instead
/// of being clipped by a fixed margin.
fn content_margins(
    score: &Score,
    layout: &LayoutResult,
    staff_refs: &[(usize, usize)],
) -> (f32, f32) {
    let mut top = if measured_print_active() {
        2.5
    } else {
        TOP_MARGIN_U
    };
    let mut bottom = if measured_print_active() {
        2.0
    } else {
        BOTTOM_MARGIN_U
    };
    for &(part, staff) in staff_refs {
        let Ok(clef_bottom) = geometry::clef_bottom_line(&score.parts[part].staves[staff].clef)
        else {
            continue;
        };
        for measure in &score.parts[part].staves[staff].measures {
            if !measure.timed_dynamics.is_empty() {
                top = top.max(4.8);
                bottom = bottom.max(4.8);
            }
            let active_voices = measure
                .voices
                .iter()
                .filter(|voice| voice.iter().any(|note| !note.is_rest))
                .count();
            for (voice_index, voice) in measure.voices.iter().enumerate() {
                let voice_stem_up = active_voices <= 1 || voice_index.is_multiple_of(2);
                for note in voice {
                    let (note_top, note_bottom) =
                        note_vertical_margins(note, clef_bottom, voice_stem_up);
                    top = top.max(note_top);
                    bottom = bottom.max(note_bottom);
                }
            }
            let has_above_note_annotations = measure
                .voices
                .iter()
                .flat_map(|voice| voice.iter())
                .any(|note| note_annotation_lane_extents(note, true).0 > 0.0);
            let has_below_note_annotations = measure
                .voices
                .iter()
                .flat_map(|voice| voice.iter())
                .any(|note| note_annotation_lane_extents(note, false).1 > 0.0);
            let mut above_texts = 0usize;
            let mut below_texts = 0usize;
            for styled in measure_text_entries(measure) {
                let offset_y = measure_text_offset_y_tenths(&styled) as f32 / 10.0;
                let below = measure_text_below(
                    &styled,
                    default_expression_below(score, part, staff, measure),
                );
                if below {
                    bottom = bottom.max(
                        3.2 + below_texts as f32 * 0.95
                            + offset_y
                            + if has_below_note_annotations { 1.0 } else { 0.0 },
                    );
                    below_texts += 1;
                } else {
                    top = top.max(
                        3.2 + above_texts as f32 * 0.95 - offset_y
                            + if has_above_note_annotations { 1.0 } else { 0.0 },
                    );
                    above_texts += 1;
                }
            }
        }
    }
    for group in &layout.beam_groups {
        if measured_print_active() && !staff_refs.contains(&(group.part, group.staff)) {
            continue;
        }
        let Some(part) = score.parts.get(group.part) else {
            continue;
        };
        let Some(staff) = part.staves.get(group.staff) else {
            continue;
        };
        let Some(measure) = staff.measures.get(group.measure) else {
            continue;
        };
        let Some(notes) = measure.voices.get(group.voice) else {
            continue;
        };
        let Ok(clef_bottom) = geometry::clef_bottom_line(&staff.clef) else {
            continue;
        };
        let valid_indices: Vec<usize> = group
            .note_indices
            .iter()
            .copied()
            .filter(|&index| index < notes.len() && !notes[index].is_grace && !notes[index].is_cue)
            .collect();
        if valid_indices.len() < 2 {
            continue;
        }
        let total_beats = staff.measure_beats(group.measure, &score.settings.time_signature);
        if !total_beats.is_finite() || total_beats <= 0.0 {
            continue;
        }
        let mut beat_pos = 0.0f64;
        let mut normalized_positions = vec![0.0f32; notes.len()];
        for (index, note) in notes.iter().enumerate() {
            normalized_positions[index] = (beat_pos / total_beats) as f32;
            beat_pos += note.beats();
        }
        let xs: Vec<f32> = valid_indices
            .iter()
            .map(|&index| normalized_positions[index])
            .collect();
        let durations: Vec<Duration> = valid_indices
            .iter()
            .map(|&index| notes[index].duration.clone())
            .collect();
        let active_voices = measure
            .voices
            .iter()
            .filter(|voice| voice.iter().any(|note| !note.is_rest))
            .count();
        let voice_stem_up = active_voices <= 1 || group.voice.is_multiple_of(2);
        let stem_up = valid_indices
            .iter()
            .find_map(|&index| notes[index].stem_up)
            .unwrap_or(voice_stem_up);
        let attach_ys: Vec<f32> = valid_indices
            .iter()
            .map(|&index| {
                let note = &notes[index];
                let positions = note
                    .pitches
                    .iter()
                    .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, clef_bottom));
                // The beam must clear the chord head nearest the beam, while the
                // visible stem starts at the opposite outer head.
                let outer = if stem_up {
                    positions.max().unwrap_or(0)
                } else {
                    positions.min().unwrap_or(0)
                };
                geometry::position_y(outer, 1.0) + note_placement_offsets_u(note).1
            })
            .collect();
        let (beam_min, beam_max) = beams::vertical_extents(&durations, &xs, &attach_ys, stem_up);
        // Beam coordinates are relative to the bottom staff line. The measured
        // reservation starts at the top line, four spaces above that origin.
        let above_staff = -beam_min
            - if measured_print_active() {
                staff_height_u(score, group.part, group.staff)
            } else {
                0.0
            };
        top = top.max(above_staff);
        bottom = bottom.max(beam_max);
    }
    (top, bottom)
}

/// Compute the base annotation lanes required by one note before span-specific margins.
fn note_annotation_margins(note: &Note, voice_stem_up: bool) -> (f32, f32) {
    // Note-attached annotations are emitted at fixed staff-space offsets; font ascent and line
    // wrapping remain a host responsibility.
    let mut top = if measured_print_active() {
        0.0_f32
    } else {
        5.5
    };
    let mut bottom = if measured_print_active() {
        0.0_f32
    } else {
        4.5
    };
    if note.chord_symbol.is_some() {
        top = top.max(6.4);
    }
    if note.dynamic.is_some() {
        top = top.max(4.8);
        bottom = bottom.max(4.8);
    }
    for (verse, lyric) in note.lyric.iter().map(|lyric| (1, lyric)).chain(
        note.additional_lyrics
            .iter()
            .map(|entry| (entry.verse, &entry.lyric)),
    ) {
        let extent = 6.7 + lyric_verse_spacing_u() * f32::from(verse - 1);
        if measured_print_active() && lyric.placement_above == Some(true) {
            top = top.max(extent);
        } else {
            bottom = bottom.max(extent);
        }
    }
    if note.technique_text.is_some()
        || note.guitar_technique.is_some()
        || note.fingering.is_some()
        || !note.fingerings.is_empty()
    {
        if note.technique_text.is_some() {
            if note.stem_up.unwrap_or(voice_stem_up) {
                top = top.max(7.2);
            } else {
                bottom = bottom.max(7.2);
            }
        } else if note.fingering.is_some() || !note.fingerings.is_empty() {
            if note.stem_up.unwrap_or(voice_stem_up) {
                bottom = bottom.max(5.2);
            } else {
                top = top.max(7.6);
            }
        } else {
            top = top.max(2.6);
        }
    }
    if note.pitches.iter().any(|pitch| pitch.microtone_cents != 0) {
        top = top.max(3.9);
    }
    if note.visible_articulations().next().is_some() {
        let extent = 2.0 + note.visible_articulations().count().saturating_sub(1) as f32;
        if note.stem_up.unwrap_or(voice_stem_up) {
            top = top.max(extent);
        } else {
            bottom = bottom.max(extent);
        }
    }
    (top, bottom)
}

/// Compute the top and bottom breathing room required by one note and its attached notation.
/// Keeping this policy in one helper makes the page-margin traversal independent of the many
/// annotation kinds emitted by `render_note` while preserving the renderer's fixed-space bounds.
fn note_vertical_margins(note: &Note, clef_bottom: i32, voice_stem_up: bool) -> (f32, f32) {
    let positions: Vec<i32> = note
        .pitches
        .iter()
        .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, clef_bottom))
        .collect();
    let max_position = positions.iter().copied().max().unwrap_or(0);
    let min_position = positions.iter().copied().min().unwrap_or(0);
    // Page breathing room is reserved once by content_margins. A measured
    // note contributes its ink reach, rather than another full page margin
    // on top of each ledger-line excursion.
    let head_top = if measured_print_active() { 0.65 } else { 5.5 };
    let head_bottom = if measured_print_active() { 0.65 } else { 4.5 };
    let mut top = positions
        .iter()
        .copied()
        .map(|position| head_top + ((position - 8).max(0) as f32 / 2.0))
        .fold(head_top, f32::max);
    let mut bottom = positions
        .iter()
        .copied()
        .map(|position| head_bottom + ((-position).max(0) as f32 / 2.0))
        .fold(head_bottom, f32::max);

    let (mut annotation_top, mut annotation_bottom) = note_annotation_margins(note, voice_stem_up);
    if note.hairpin_start.is_some() || note.hairpin_end {
        annotation_top = annotation_top.max(4.8);
        annotation_bottom = annotation_bottom.max(4.8);
    }
    if note.ottava_start.is_some() || note.ottava_end {
        annotation_top = annotation_top.max(6.5);
        annotation_bottom = annotation_bottom.max(2.4);
    }
    if note.pedal_start || note.pedal_end {
        annotation_bottom = annotation_bottom.max(3.6);
    }
    if note.slur_start
        || note.slur_end
        || note.glissando_start
        || note.glissando_end
        || note.trill_line_start
        || note.trill_line_end
    {
        annotation_top = annotation_top.max(1.8);
        annotation_bottom = annotation_bottom.max(1.8);
    }
    let (lane_top, lane_bottom) = note_annotation_lane_extents(note, voice_stem_up);
    annotation_top = annotation_top.max(lane_top);
    annotation_bottom = annotation_bottom.max(lane_bottom);

    if !note.is_rest
        && !matches!(
            note.duration,
            acorde_core::Duration::Whole
                | acorde_core::Duration::Breve
                | acorde_core::Duration::Longa
        )
    {
        let stem_up = note.stem_up.unwrap_or(voice_stem_up);
        let flag_count = match note.duration {
            acorde_core::Duration::Eighth => 1,
            acorde_core::Duration::Sixteenth => 2,
            acorde_core::Duration::ThirtySecond => 3,
            acorde_core::Duration::SixtyFourth => 4,
            acorde_core::Duration::HundredTwentyEighth => 5,
            _ => 0,
        };
        // Matches the unbeamed stem: 3.5 spaces, plus 0.75 per flag beyond two.
        let flag_extent = 3.5 + (flag_count as usize).saturating_sub(2) as f32 * 0.75 + 0.25;
        let beam_levels: u8 = match note.duration {
            acorde_core::Duration::Eighth => 1,
            acorde_core::Duration::Sixteenth => 2,
            acorde_core::Duration::ThirtySecond => 3,
            acorde_core::Duration::SixtyFourth => 4,
            acorde_core::Duration::HundredTwentyEighth => 5,
            _ => 0,
        };
        let beam_extent =
            glyphs::DEFAULT_STEM_LEN_U + beam_levels.saturating_sub(1) as f32 * 0.9 + 0.25;
        let stem_extent = flag_extent.max(beam_extent);
        if stem_up {
            top = top.max(stem_extent + ((min_position - 8).max(0) as f32 / 2.0));
        } else {
            bottom = bottom.max(stem_extent + ((-max_position).max(0) as f32 / 2.0));
        }
    }
    top = top.max(annotation_top + ((max_position - 8).max(0) as f32 / 2.0));
    bottom = bottom.max(annotation_bottom + ((-min_position).max(0) as f32 / 2.0));
    let (_, offset_y) = note_placement_offsets_u(note);
    if offset_y < 0.0 {
        top += -offset_y;
    } else {
        bottom += offset_y;
    }
    (top, bottom)
}

/// Return the authored MusicXML note offsets in staff-space units. Validation guarantees that
/// the f64 values are finite and representable as f32 before this geometry path is reached.
fn note_placement_offsets_u(note: &Note) -> (f32, f32) {
    (
        ((note.offset_x.unwrap_or(0.0) + note.relative_x.unwrap_or(0.0)) as f32) / 10.0,
        ((note.offset_y.unwrap_or(0.0)
            + if note.is_rest {
                -note.relative_y.unwrap_or(0.0)
            } else {
                note.relative_y.unwrap_or(0.0)
            }) as f32)
            / 10.0,
    )
}

/// Apply authored horizontal offsets before spacing and connector coordinates are resolved.
fn apply_note_horizontal_offsets(notes: &[Note], xs: &mut [f32], space: f32) {
    for (note, x) in notes.iter().zip(xs.iter_mut()) {
        *x += note_placement_offsets_u(note).0 * space;
    }
}

/// Return the vertical extent of one staff in staff-space units. Tablature can use more than
/// the canonical five notation lines; reserving that extra line height prevents tab systems
/// from overlapping the following staff or their system barline.
fn staff_height_u(score: &Score, part: usize, staff: usize) -> f32 {
    let staff_ref = &score.parts[part].staves[staff];
    let line_height = f32::from(staff_line_count(staff_ref).saturating_sub(1))
        * staff_ref.presentation.line_distance;
    line_height.max(STAFF_HEIGHT_U) + tablature_top_clearance_u(staff_ref)
}

/// Resolve the visible line count without making a renderer infer tablature
/// semantics. Tablature's string configuration is the source of truth for its
/// physical line count; every other staff uses its presentation setting.
fn staff_line_count(staff: &acorde_core::Staff) -> u8 {
    staff
        .tablature
        .as_ref()
        .map_or(staff.presentation.lines, |tab| tab.lines)
        .clamp(1, 64)
}

/// Reserve space above a tablature staff for annotations that are intentionally drawn above
/// the highest string. The line geometry itself is still determined by the configured string
/// count; this extra clearance prevents fret labels, techniques, bends, and microtone markers
/// from colliding with the preceding staff or system boundary.
fn tablature_top_clearance_u(staff: &acorde_core::Staff) -> f32 {
    let Some(_tab) = staff.tablature.as_ref() else {
        return 0.0;
    };
    let mut clearance = 0.0_f32;
    for measure in &staff.measures {
        let active_voices = measure
            .voices
            .iter()
            .filter(|voice| voice.iter().any(|note| !note.is_rest))
            .count();
        for (voice_index, voice) in measure.voices.iter().enumerate() {
            let voice_stem_up = active_voices <= 1 || voice_index.is_multiple_of(2);
            for note in voice {
                let (annotation_top, _) = note_annotation_lane_extents(note, voice_stem_up);
                clearance = clearance.max(annotation_top);
                if note.fingering.is_some() || !note.fingerings.is_empty() {
                    clearance = clearance.max(2.7);
                }
                if note.technique_text.is_some() || note.guitar_technique.is_some() {
                    clearance = clearance.max(1.8);
                }
                if note.pitches.iter().any(|pitch| pitch.microtone_cents != 0) {
                    clearance = clearance.max(3.8);
                }
                if matches!(
                    note.guitar_technique,
                    Some(acorde_core::GuitarTechnique::Bend)
                ) {
                    clearance = clearance.max(2.8);
                }
            }
        }
    }
    clearance
}

/// Expand breathing room for measure-level annotations and first-system part labels. Font-width
/// aware line breaking remains host work, but explicit offsets must not move text outside the
/// renderer's own SVG viewBox.
/// Measures that open (`first`) and close (`last`) a system row. Only content in those measures can
/// reach past the system's left or right edge, so only they widen the page margins.
struct RowEdges {
    first: std::collections::HashSet<usize>,
    last: std::collections::HashSet<usize>,
}

impl RowEdges {
    fn from_layout(layout: &acorde_layout::LayoutResult) -> Self {
        let mut edges = Self {
            first: Default::default(),
            last: Default::default(),
        };
        for row in &layout.rows {
            if let (Some(first), Some(last)) =
                (row.measure_indices.first(), row.measure_indices.last())
            {
                edges.first.insert(*first);
                edges.last.insert(*last);
            }
        }
        edges
    }
}

fn content_horizontal_margins(
    score: &Score,
    staff_refs: &[(usize, usize)],
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    edges: Option<&RowEdges>,
) -> (f32, f32) {
    let profile = horizontal_margin_profile(score, staff_refs, mandatory, courtesy);
    let fold = |base: f32, values: &[f32], selected: Option<&std::collections::HashSet<usize>>| {
        values
            .iter()
            .enumerate()
            .filter(|(index, _)| selected.is_none_or(|set| set.contains(index)))
            .map(|(_, value)| *value)
            .fold(base, f32::max)
    };
    (
        fold(
            profile.left_u,
            &profile.row_start_left_u,
            edges.map(|e| &e.first),
        ),
        fold(
            profile.right_u,
            &profile.row_end_right_u,
            edges.map(|e| &e.last),
        ),
    )
}

/// Horizontal content margins split into the part shared by every system and the
/// extra room a measure needs when it starts or ends a system.
struct HorizontalMarginProfile {
    /// Left margin every system needs (labels, braces).
    left_u: f32,
    /// Right margin every system needs.
    right_u: f32,
    /// Left margin required when a system starts at each measure.
    row_start_left_u: Vec<f32>,
    /// Right margin required when a system ends at each measure.
    row_end_right_u: Vec<f32>,
}

/// Measured-print margins: shared left/right plus each measure's extra left room
/// when it starts a system.
pub(crate) struct MeasuredRowMargins {
    pub(crate) left_u: f32,
    pub(crate) right_u: f32,
    row_start_left_u: Vec<f32>,
}

impl MeasuredRowMargins {
    /// Extra left room beyond the shared margin when a system starts at `measure`.
    pub(crate) fn row_start_extra_u(&self, measure: usize) -> f32 {
        self.row_start_left_u
            .get(measure)
            .map_or(0.0, |left| (left - self.left_u).max(0.0))
    }
}

fn measured_row_start_margins_u(
    score: &Score,
    staff_refs: &[(usize, usize)],
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> MeasuredRowMargins {
    let profile = horizontal_margin_profile(score, staff_refs, mandatory, courtesy);
    MeasuredRowMargins {
        left_u: profile.left_u,
        // A row's last measure is only known after breaking, so keep the widest
        // right overhang on every system.
        right_u: profile
            .row_end_right_u
            .iter()
            .copied()
            .fold(profile.right_u, f32::max),
        row_start_left_u: profile.row_start_left_u,
    }
}

fn horizontal_margin_profile(
    score: &Score,
    staff_refs: &[(usize, usize)],
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> HorizontalMarginProfile {
    let measure_count = staff_refs
        .iter()
        .map(|&(part, staff)| score.parts[part].staves[staff].measures.len())
        .max()
        .unwrap_or(0);
    let mut lefts = vec![0.0_f32; measure_count];
    let mut rights = vec![0.0_f32; measure_count];
    let mut left = LEFT_MARGIN_U;
    let right = RIGHT_MARGIN_U;
    let has_brace = score
        .part_groups
        .iter()
        .any(|group| group.symbol == acorde_core::PartGroupSymbol::Brace)
        || score.parts.iter().any(|part| {
            implicit_piano_brace(part)
                || part
                    .staff_groups
                    .iter()
                    .any(|group| group.symbol == acorde_core::PartGroupSymbol::Brace)
        });
    if has_brace {
        // The wider brace must remain inside the SVG even without a part label.
        left = left.max(2.3);
    }
    for &(part, staff) in staff_refs {
        let tablature = score.parts[part].staves[staff].tablature.as_ref();
        let short_name = score.parts[part].short_name.trim();
        if !short_name.is_empty()
            && !score.parts[part].short_name_hidden
            && (!measured_print_active() || score.part_groups.iter().any(|g| g.first_part == part))
        {
            // The renderer intentionally does not resolve a host font here. Reserve a
            // conservative, deterministic estimate for the first-system part label so the
            // label and connector cannot be placed outside the SVG viewBox.
            let label_width_u = short_name.chars().count() as f32 * 0.42;
            left = left.max(LEFT_MARGIN_U + 0.35 + label_width_u + 0.25);
        }
        for (measure_index, measure) in score.parts[part].staves[staff].measures.iter().enumerate()
        {
            let (row_first, row_last) = (true, true);
            let Ok(clef_bottom) = geometry::clef_bottom_line(&score.parts[part].staves[staff].clef)
            else {
                continue;
            };
            for (voice_index, voice) in measure.voices.iter().enumerate() {
                for (note_index, note) in voice.iter().enumerate() {
                    // Only a bar's opening event can overhang a row's left edge, and only its
                    // closing event the right edge.
                    let at_left = row_first && note_index == 0;
                    let at_right = row_last && note_index + 1 == voice.len();
                    let annotation_half_width = if measured_print_active() {
                        0.0
                    } else {
                        note_annotation_width_u(note) / 2.0
                    };
                    let (offset_x, _) = note_placement_offsets_u(note);
                    let note_half_width = annotation_half_width.max(0.7);
                    if offset_x < 0.0 {
                        if at_left {
                            lefts[measure_index] =
                                lefts[measure_index].max(-offset_x + note_half_width);
                        }
                    } else if at_right {
                        rights[measure_index] =
                            rights[measure_index].max(offset_x + note_half_width);
                    }
                    if annotation_half_width > 0.0 {
                        let annotation_extent = annotation_half_width + MEASURE_PAD_U;
                        if at_left {
                            lefts[measure_index] = lefts[measure_index].max(annotation_extent);
                        }
                        if at_right {
                            rights[measure_index] = rights[measure_index].max(annotation_extent);
                        }
                    }
                    if tablature.is_some() {
                        let positions = if !note.tab_positions.is_empty() {
                            note.tab_positions.as_slice()
                        } else {
                            note.tab_position.as_slice()
                        };
                        if !positions.is_empty() {
                            let width = positions
                                .iter()
                                .map(|position| tab_fret_metrics(position.fret).advance_units)
                                .sum::<f32>()
                                + tab_fret_metrics(0).side_gap_units
                                    * positions.len().saturating_sub(1) as f32;
                            let half_width = width / 2.0 + 0.25;
                            if at_left {
                                lefts[measure_index] = lefts[measure_index].max(half_width);
                            }
                            if at_right {
                                rights[measure_index] = rights[measure_index].max(half_width);
                            }
                        }
                    }
                    if measured_print_active() && offset_x >= 0.0 {
                        continue;
                    }
                    let has_accidentals: Vec<bool> = note
                        .pitches
                        .iter()
                        .enumerate()
                        .map(|(pitch_index, pitch)| {
                            pitch.alter != 0
                                || mandatory.contains_key(&(
                                    part,
                                    staff,
                                    measure_index,
                                    voice_index,
                                    note_index,
                                    pitch_index,
                                ))
                                || courtesy.contains_key(&(
                                    part,
                                    staff,
                                    measure_index,
                                    voice_index,
                                    note_index,
                                    pitch_index,
                                ))
                        })
                        .collect();
                    if !at_left
                        || note.pitches.is_empty()
                        || !has_accidentals.iter().any(|&present| present)
                    {
                        continue;
                    }
                    let positions: Vec<i32> = note
                        .pitches
                        .iter()
                        .map(|pitch| {
                            geometry::staff_position(&pitch.step, pitch.octave, clef_bottom)
                        })
                        .collect();
                    let accidental_widths: Vec<f32> = note
                        .pitches
                        .iter()
                        .enumerate()
                        .map(|(pitch_index, pitch)| {
                            let key = (
                                part,
                                staff,
                                measure_index,
                                voice_index,
                                note_index,
                                pitch_index,
                            );
                            mandatory
                                .get(&key)
                                .or_else(|| courtesy.get(&key))
                                .copied()
                                .or((pitch.alter != 0).then_some(pitch.alter))
                                .map_or(0.0, glyphs::accidental_width_u)
                        })
                        .collect();
                    let accidental_offsets =
                        chord_accidental_offsets(&positions, &has_accidentals, &accidental_widths);
                    for (pitch_index, &has_accidental) in has_accidentals.iter().enumerate() {
                        if !has_accidental {
                            continue;
                        }
                        let width = glyphs::accidental_width_u(note.pitches[pitch_index].alter);
                        lefts[measure_index] = lefts[measure_index].max(
                            glyphs::NOTEHEAD_RX_U
                                + 0.18
                                + accidental_offsets[pitch_index]
                                + width
                                + 0.35,
                        );
                    }
                }
            }
            for styled in measure_text_entries(measure) {
                let offset_x = (styled.offset_x.unwrap_or(0.0) + styled.relative_x.unwrap_or(0.0))
                    as f32
                    / 10.0;
                let text_width = measure_text_width_u(&styled.text);
                // Measured print clamps a beat-anchored word into its measure, so an
                // authored leftward offset must not indent the whole system to make room.
                if row_first && !measured_print_active() {
                    lefts[measure_index] = lefts[measure_index].max(MEASURE_PAD_U - offset_x);
                    if offset_x < 0.0 {
                        lefts[measure_index] = lefts[measure_index].max(LEFT_MARGIN_U - offset_x);
                    }
                }
                if row_last && !measured_print_active() {
                    rights[measure_index] =
                        rights[measure_index].max(MEASURE_PAD_U + text_width + offset_x);
                    if offset_x >= 0.0 {
                        rights[measure_index] =
                            rights[measure_index].max(RIGHT_MARGIN_U + offset_x);
                    }
                }
            }
        }
    }
    HorizontalMarginProfile {
        left_u: left,
        right_u: right,
        row_start_left_u: lefts,
        row_end_right_u: rights,
    }
}

/// Conservative width for a measure-level text entry. The renderer intentionally avoids host
/// font metrics; the bound is capped so a very long entry remains a host wrapping concern
/// instead of turning a bounded score into an unrenderable canvas.
fn measure_text_width_u(text: &str) -> f32 {
    if is_navigation_sign(text) {
        return NAVIGATION_SIGN_WIDTH * 0.78 + 0.7;
    }
    #[cfg(feature = "font-metrics")]
    if let Some(width) = crate::font_metrics::print_text_width(text, 0.78) {
        return width + 0.7;
    }
    (text.chars().count() as f32 * 0.42 + 0.7).min(64.0)
}

/// Return the explicit measure text plus legacy semantic text fields in one renderer-facing
/// sequence. Explicit StyledText entries remain first; equal style/text pairs are not duplicated
/// when an importer retained both representations.
fn navigation_display_label(navigation: &str) -> &str {
    match navigation {
        "DaCapo" => "D.C.",
        "DaCapoAlFine" => "D.C. al Fine",
        "DaCapoAlCoda" => "D.C. al Coda",
        "DalSegno" => "D.S.",
        "DalSegnoAlFine" => "D.S. al Fine",
        "DalSegnoAlCoda" => "D.S. al Coda",
        "ToCoda" => "To Coda",
        // The signs print as symbols, carried as their SMuFL code points.
        "Segno" => SEGNO,
        "Coda" => CODA,
        other => other,
    }
}

const SEGNO: &str = "\u{E047}";
const CODA: &str = "\u{E048}";
/// A sign's advance as a multiple of the measure-text font size.
const NAVIGATION_SIGN_WIDTH: f32 = 1.45;

fn is_navigation_sign(text: &str) -> bool {
    text == SEGNO || text == CODA
}

/// Draws a segno or coda sign standing on `baseline` from `x`, sized for measure text
/// of font size `size`, with its ink box for print collision review.
fn render_navigation_sign(body: &mut String, text: &str, x: f32, baseline: f32, size: f32) {
    let s = 0.55 * size;
    let width = NAVIGATION_SIGN_WIDTH * size;
    let (cx, cy) = (x + width / 2.0, baseline - 2.0 * s);
    let (top, bottom) = (cy - 2.2 * s, cy + 2.2 * s);
    let _ = write!(
        body,
        r#"<g class="acorde-navigation-sign" data-sign="{}" data-print-left="{}" data-print-right="{}" data-print-top="{}" data-print-bottom="{}">"#,
        if text == SEGNO { "segno" } else { "coda" },
        f(x),
        f(x + width),
        f(top),
        f(bottom)
    );
    let p = |dx: f32, dy: f32| format!("{},{}", f(cx + dx * s), f(cy + dy * s));
    if text == SEGNO {
        let _ = write!(
            body,
            r#"<path d="M {} C {} {} {} C {} {} {} C {} {} {}" fill="none" stroke="black" stroke-width="{}" stroke-linecap="round"/><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/><circle cx="{}" cy="{}" r="{}"/><circle cx="{}" cy="{}" r="{}"/>"#,
            p(0.85, -1.25),
            p(0.5, -2.0),
            p(-1.0, -1.8),
            p(-0.8, -0.8),
            p(-0.6, 0.0),
            p(0.8, 0.0),
            p(0.8, 0.9),
            p(0.85, 1.85),
            p(-0.6, 2.0),
            p(-0.85, 1.25),
            f(0.32 * s),
            f(cx - 1.2 * s),
            f(cy + 2.0 * s),
            f(cx + 1.2 * s),
            f(cy - 2.0 * s),
            f(0.16 * s),
            f(cx - 1.05 * s),
            f(cy + 0.45 * s),
            f(0.24 * s),
            f(cx + 1.05 * s),
            f(cy - 0.45 * s),
            f(0.24 * s),
        );
    } else {
        let _ = write!(
            body,
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="none" stroke="black" stroke-width="{}"/><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
            f(cx),
            f(cy),
            f(0.95 * s),
            f(1.3 * s),
            f(0.3 * s),
            f(cx),
            f(cy - 2.2 * s),
            f(cx),
            f(cy + 2.2 * s),
            f(0.16 * s),
            f(cx - 1.3 * s),
            f(cy),
            f(cx + 1.3 * s),
            f(cy),
            f(0.16 * s),
        );
    }
    body.push_str("</g>");
}

fn navigation_text_key(text: &str) -> String {
    let normalized: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .flat_map(char::to_lowercase)
        .collect();
    match normalized.as_str() {
        "dacapo" => "dc".into(),
        "dacapoalfine" => "dcalfine".into(),
        "dacapoalcoda" => "dcalcoda".into(),
        "dalsegno" => "ds".into(),
        "dalsegnoalfine" => "dsalfine".into(),
        "dalsegnoalcoda" => "dsalcoda".into(),
        _ => normalized,
    }
}

fn default_expression_below(score: &Score, part: usize, staff: usize, measure: &Measure) -> bool {
    measured_print_active()
        && staff + 1 < score.parts[part].staves.len()
        && !measure
            .voices
            .iter()
            .flatten()
            .any(|n| n.lyric.is_some() || !n.additional_lyrics.is_empty())
}

/// A measure text's authored vertical offset in tenths, downward positive as drawn.
/// Measured print reflows the staves, so an unplaced word's upward `relative-y` nudge
/// is only a hint of the side (see [`measure_text_below`]), not a distance: applied as a
/// downward shift it pushed Grieg's "Allegro moderato" (op. 12 no. 2), nudged up
/// over its staff, under the bass staff.
///
/// A downward nudge of more than eight spaces places the text on the source's page, not
/// by its staff: the PDMX Verdi "Coro di Zingari" (v106 print holdout) moved a choir's name
/// seventy spaces down from the last bar to the page foot, and measured print set a
/// last system taller than the page.
fn measure_text_offset_y_tenths(styled: &StyledText) -> f64 {
    let nudge = styled.relative_y.unwrap_or(0.0);
    styled.offset_y.unwrap_or(0.0)
        + if nudged_up_without_placement(styled)
            || (measured_print_active() && nudge < -MEASURED_TEXT_NUDGE_LIMIT_TENTHS)
        {
            0.0
        } else {
            nudge
        }
}

/// The largest downward `relative-y` nudge measured print keeps for a measure text.
const MEASURED_TEXT_NUDGE_LIMIT_TENTHS: f64 = 80.0;

/// An unplaced word with no default position that the source engraver moved up:
/// measured print sets it above its staff, ignoring the nudge's distance.
fn nudged_up_without_placement(styled: &StyledText) -> bool {
    measured_print_active()
        && styled.placement.is_none()
        && styled.offset_y.is_none()
        && styled.relative_y.is_some_and(|y| y > 0.0)
}

fn measure_text_below(styled: &StyledText, expression_below: bool) -> bool {
    matches!(styled.style, TextStyle::FiguredBass | TextStyle::Lyrics)
        || styled
            .placement
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case("below"))
        || (expression_below
            && styled.style == TextStyle::Expression
            && styled.placement.is_none()
            && !nudged_up_without_placement(styled))
}

pub(crate) fn measure_text_entries(measure: &Measure) -> Vec<StyledText> {
    // Later metronome marks of a bar print in one line after its first mark.
    let mut entries = measure
        .texts
        .iter()
        .filter(|text| text.metronome.is_none() || measure.metronome_mark.is_none())
        .cloned()
        .collect::<Vec<_>>();
    let legacy = [
        (TextStyle::Generic, measure.tempo_text.as_deref()),
        (TextStyle::RehearsalMark, measure.rehearsal.as_deref()),
        (TextStyle::Expression, measure.expression_text.as_deref()),
        (
            TextStyle::Generic,
            measure.navigation.as_deref().map(navigation_display_label),
        ),
    ];
    for (style, text) in legacy {
        let Some(text) = text else {
            continue;
        };
        if entries
            .iter()
            .any(|entry| entry.style == style && entry.text == text)
            || (measure
                .navigation
                .as_deref()
                .is_some_and(|nav| navigation_display_label(nav) == text)
                && entries.iter().any(|entry| {
                    matches!(entry.style, TextStyle::Generic | TextStyle::Expression)
                        && navigation_text_key(&entry.text) == navigation_text_key(text)
                }))
        {
            continue;
        }
        entries.push(StyledText::new(style, text.to_owned()));
    }
    if measure.figured_bass_groups.is_empty() {
        if let Some(text) = figured_bass_display_text(measure)
            && !entries
                .iter()
                .any(|entry| entry.style == TextStyle::FiguredBass && entry.text == text)
        {
            entries.push({
                let mut value = StyledText::new(TextStyle::FiguredBass, text);
                value.placement = Some("below".to_owned());
                value
            });
        }
    } else {
        // Imported figures can have a styled text carrying source offsets, while
        // callers creating or editing groups need not maintain a parallel text.
        // Match each existing text once so equal simultaneous groups remain distinct.
        let mut used = vec![false; entries.len()];
        for group in &measure.figured_bass_groups {
            let Some(text) = figured_bass_figures_display_text(&group.figures) else {
                continue;
            };
            if let Some(index) = entries.iter().enumerate().find_map(|(index, entry)| {
                (!used[index]
                    && entry.style == TextStyle::FiguredBass
                    && entry.text == text
                    && (entry.position_beats.unwrap_or(0.0) - group.position_beats).abs() < 1e-7)
                    .then_some(index)
            }) {
                used[index] = true;
            } else {
                entries.push({
                    let mut value = StyledText::new(TextStyle::FiguredBass, text);
                    value.position_beats = Some(group.position_beats);
                    value.placement = Some("below".to_owned());
                    value
                });
                used.push(true);
            }
        }
    }
    // A figured-bass group's figures stand in one column, read top to bottom. Give each
    // figure its own entry at the group's position so the lane stacks them instead of
    // printing "4 2" as a row of separate figures.
    let mut index = 0;
    while index < entries.len() {
        if entries[index].style == TextStyle::FiguredBass {
            let figures: Vec<String> = entries[index]
                .text
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            if figures.len() > 1 {
                let template = entries[index].clone();
                for (offset, figure) in figures.into_iter().enumerate() {
                    if offset == 0 {
                        entries[index].text = figure;
                    } else {
                        let mut value = template.clone();
                        value.text = figure;
                        entries.insert(index + offset, value);
                    }
                }
            }
        }
        index += 1;
    }
    entries.extend(pedal_sign_entries(measure));
    entries
}

/// The drawn pedal signs of a bar, as words below (or above) its staff.
fn pedal_sign_entries(measure: &Measure) -> Vec<StyledText> {
    let mut entries = Vec::new();
    let pedals: Vec<_> = measure
        .timed_pedals
        .iter()
        .filter(|pedal| !pedal.hide_sign)
        .collect();
    for (index, pedal) in pedals.iter().enumerate() {
        // A release and the next press on one beat (a pedal change) read as one
        // sign, "* Ped.", on one line: as separate words the lane stacked them
        // (Fauré's "Green", Holmès's "Sérénade d'hiver", v87 and v90).
        let changes = |a: &&acorde_core::TimedPedalDirection,
                       b: &&acorde_core::TimedPedalDirection| {
            !a.down
                && b.down
                && (a.position_beats - b.position_beats).abs() < 1e-9
                && a.placement == b.placement
        };
        if index > 0 && changes(&pedals[index - 1], pedal) {
            continue;
        }
        let change = pedals
            .get(index + 1)
            .is_some_and(|next| changes(pedal, next));
        entries.push({
            let mut value = StyledText::new(
                TextStyle::Technique,
                if change {
                    "* Ped."
                } else if pedal.down {
                    "Ped."
                } else {
                    "*"
                }
                .to_owned(),
            );
            value.position_beats = Some(pedal.position_beats);
            value.placement = pedal.placement.clone().or_else(|| Some("below".to_owned()));
            value
        });
    }
    entries
}

fn figured_bass_modifier_display(value: &str) -> &str {
    acorde_core::FiguredBassFigure::modifier_display(value)
}

fn figured_bass_display_text(measure: &Measure) -> Option<String> {
    figured_bass_figures_display_text(&measure.figured_bass)
}

fn figured_bass_figures_display_text(figures: &[acorde_core::FiguredBassFigure]) -> Option<String> {
    if figures.is_empty() {
        return None;
    }
    let text = figures
        .iter()
        .map(|figure| {
            let alter = match figure.alter.as_deref() {
                Some("1") => "#",
                Some("-1") => "b",
                Some("0") => "♮",
                Some(other) => other,
                None => "",
            };
            format!(
                "{}{}{}{}",
                figured_bass_modifier_display(figure.prefix.as_deref().unwrap_or("")),
                alter,
                figure.number,
                figured_bass_modifier_display(figure.suffix.as_deref().unwrap_or(""))
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

fn collect_staff_refs(score: &Score) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (pi, part) in score.parts.iter().enumerate() {
        for (si, staff) in part.staves.iter().enumerate() {
            if staff.presentation.visible {
                out.push((pi, si));
            }
        }
    }
    out
}

/// Whether a cutaway staff needs a visual representation in a given system.
/// Plain rests are intentionally omitted; all authored visual content remains visible.
fn staff_has_visible_content(staff: &acorde_core::Staff, measure_indices: &[usize]) -> bool {
    measure_indices.iter().any(|&measure_index| {
        let Some(measure) = staff.measures.get(measure_index) else {
            return false;
        };
        measure.voices.iter().flatten().any(|note| !note.is_rest)
            || !measure.timed_dynamics.is_empty()
            || measure.timed_pedals.iter().any(|pedal| !pedal.hide_sign)
            || !measure.texts.is_empty()
            || !measure.figured_bass.is_empty()
            || !measure.harp_pedal_diagrams.is_empty()
            || measure.tempo_text.is_some()
            || measure.rehearsal.is_some()
            || measure.navigation.is_some()
            || measure.expression_text.is_some()
            || measure.multi_rest_count.is_some()
    })
}

struct EffectiveState {
    clef: Clef,
    key_fifths: i8,
    time_sig: TimeSignature,
    time_symbol: Option<TimeSymbol>,
    time_sig_hidden: bool,
}

/// Whether a measure shows a meter: one written there that differs from the meter in
/// force before it. A source that restates an unchanged meter (an exporter writing
/// `<time>` again on a later staff or measure) draws nothing, as engravers print it.
fn meter_changes_at(score: &Score, part: usize, staff: usize, measure: usize) -> bool {
    let Some(bar) = score.parts[part].staves[staff].measures.get(measure) else {
        return false;
    };
    if bar.time_sig_hidden || (bar.time_sig.is_none() && bar.time_symbol.is_none()) {
        return false;
    }
    if measure == 0 {
        return true;
    }
    let Ok(previous) = effective_state(score, part, staff, measure - 1) else {
        return true;
    };
    bar.time_sig
        .as_ref()
        .is_some_and(|t| *t != previous.time_sig)
        || bar
            .time_symbol
            .is_some_and(|symbol| Some(symbol) != previous.time_symbol)
        || (bar.time_symbol.is_none() && previous.time_symbol.is_some())
}

fn effective_state(
    score: &Score,
    part: usize,
    staff: usize,
    up_to_measure: usize,
) -> Result<EffectiveState, RenderError> {
    let s = &score.parts[part].staves[staff];
    let mut clef = s.clef.clone();
    let mut key_fifths = score.settings.key_signature.fifths;
    let mut time_sig = score.settings.time_signature.clone();
    let mut time_symbol = None;
    let mut time_sig_hidden = false;
    for (index, measure) in s.measures.iter().enumerate().take(up_to_measure + 1) {
        if let Some(c) = &measure.clef {
            clef = c.clone();
        }
        if index < up_to_measure
            && let Some(change) = measure.mid_clefs.last()
        {
            clef = change.clef.clone();
        }
        if let Some(k) = &measure.key_sig {
            key_fifths = k.fifths;
        }
        if let Some(t) = &measure.time_sig {
            time_sig = t.clone();
            time_symbol = measure.time_symbol;
            time_sig_hidden = measure.time_sig_hidden;
        } else if measure.time_symbol.is_some() {
            time_symbol = measure.time_symbol;
        }
    }
    geometry::clef_bottom_line(&clef)?;
    Ok(EffectiveState {
        clef,
        key_fifths,
        time_sig,
        time_symbol,
        time_sig_hidden,
    })
}

fn measure_total_beats(score: &Score, staff_ref: &(usize, usize), measure_idx: usize) -> f64 {
    score.parts[staff_ref.0].staves[staff_ref.1]
        .measure_beats(measure_idx, &score.settings.time_signature)
}

// ── header widths ──────────────────────────────────────────────────────────────

fn header_width_u(
    clef: &Clef,
    key_fifths: i8,
    time_sig: Option<&TimeSignature>,
    time_symbol: Option<TimeSymbol>,
) -> f32 {
    let clef_w = match clef.without_octave() {
        Clef::Treble => 2.2,
        Clef::Bass => 2.6,
        Clef::Percussion => 1.6,
        _ => 2.1,
    };
    let key_count = key_fifths.unsigned_abs().min(7) as f32;
    let key_w = if key_count > 0.0 {
        key_count * key_signature_step_u(key_fifths.signum()) + HEADER_GAP_U
    } else {
        0.0
    };
    let time_w = time_sig
        .map(|time| time_signature_width_u(time, time_symbol))
        .unwrap_or(0.0);
    clef_w + key_w + time_w
}

fn time_signature_width_u(time: &TimeSignature, symbol: Option<TimeSymbol>) -> f32 {
    if matches!(
        (symbol, time.numerator, time.denominator),
        (Some(TimeSymbol::Common), 4, 4) | (Some(TimeSymbol::Cut), 2, 2)
    ) {
        return 1.7 + HEADER_GAP_U + 0.5;
    }
    // The bold numerals want a little more air before the first note.
    digit_count(time.numerator).max(digit_count(time.denominator)) as f32 * glyphs::DIGIT_WIDTH_U
        + HEADER_GAP_U
        + 0.5
}

/// "TAB" clef: the three letters stacked over the middle of a tablature staff.
fn write_tab_clef(body: &mut String, x: f32, bottom_y: f32, space: f32, lines: u8) -> f32 {
    let span = f32::from(lines.max(2) - 1) * space;
    let letter = (span / 3.4).clamp(0.7 * space, 1.4 * space);
    let top = bottom_y - span / 2.0 - 1.5 * letter;
    let cx = x + 0.7 * space;
    let _ = write!(body, r#"<g class="acorde-clef acorde-clef-tab">"#);
    for (index, glyph) in ["T", "A", "B"].iter().enumerate() {
        let _ = write!(
            body,
            r#"<text x="{}" y="{}" text-anchor="middle" font-family="sans-serif" font-weight="bold" font-size="{}">{}</text>"#,
            f(cx),
            f(top + letter * (index as f32 + 1.0) - 0.1 * letter),
            f(letter * 1.05),
            glyph
        );
    }
    body.push_str("</g>");
    1.4 * space
}

fn write_clef(
    body: &mut String,
    clef: &Clef,
    x: f32,
    bottom_y: f32,
    space: f32,
) -> Result<f32, RenderError> {
    match clef {
        // `middle=` remaps the written staff positions; it does not alter the conventional
        // glyph selected by the clef declaration.
        Clef::AbcMiddle { base, .. } => write_clef(body, base, x, bottom_y, space),
        Clef::Treble8vb | Clef::Treble8va | Clef::Bass8vb | Clef::Bass8va => {
            let advance = write_clef(body, &clef.without_octave(), x, bottom_y, space)?;
            // The small 8 below or above the clef.
            let treble = clef.without_octave() == Clef::Treble;
            let y = match (treble, clef.octave_change() < 0) {
                (true, true) => bottom_y + 2.45 * space,
                (true, false) => bottom_y - STAFF_HEIGHT_U * space - 2.0 * space,
                (false, true) => bottom_y + 1.35 * space,
                (false, false) => bottom_y - STAFF_HEIGHT_U * space - 0.45 * space,
            };
            let _ = write!(
                body,
                r#"<text class="acorde-clef-octave" x="{}" y="{}" text-anchor="middle" font-family="serif" font-style="italic" font-size="{}">8</text>"#,
                f(x + if treble { 1.05 } else { 0.9 } * space),
                f(y),
                f(1.25 * space)
            );
            Ok(advance)
        }
        Clef::Soprano => {
            body.push_str(&glyphs::clef_c(x, bottom_y, space, 0.0));
            Ok(1.95 * space)
        }
        Clef::MezzoSoprano => {
            body.push_str(&glyphs::clef_c(x, bottom_y, space, 1.0));
            Ok(1.95 * space)
        }
        Clef::Baritone => {
            body.push_str(&glyphs::clef_c(x, bottom_y, space, 4.0));
            Ok(1.95 * space)
        }
        Clef::Treble => {
            body.push_str(&glyphs::clef_treble(x, bottom_y, space));
            Ok(2.0 * space)
        }
        Clef::Bass => {
            body.push_str(&glyphs::clef_bass(x, bottom_y, space));
            Ok(2.4 * space)
        }
        Clef::Alto => {
            body.push_str(&glyphs::clef_c(x, bottom_y, space, 2.0));
            Ok(1.95 * space)
        }
        Clef::Tenor => {
            body.push_str(&glyphs::clef_c(x, bottom_y, space, 3.0));
            Ok(1.95 * space)
        }
        Clef::Percussion => {
            body.push_str(&glyphs::clef_percussion(x, bottom_y, space));
            Ok(1.2 * space)
        }
        _ => write_clef(body, &Clef::Treble, x, bottom_y, space),
    }
}

fn cancellation_count(old: i8, new: i8) -> usize {
    let old_count = old.unsigned_abs().min(7) as usize;
    if old == 0 {
        0
    } else if new == 0 || old.signum() != new.signum() {
        old_count
    } else {
        old_count.saturating_sub(new.unsigned_abs().min(7) as usize)
    }
}

fn write_key_cancellations(
    body: &mut String,
    clef: &Clef,
    old: i8,
    new: i8,
    x: f32,
    bottom_y: f32,
    space: f32,
) -> f32 {
    let count = cancellation_count(old, new);
    if count == 0 {
        return 0.0;
    }
    let positions = key_signature_positions(clef, old > 0);
    let skip = if old.signum() == new.signum() && new != 0 {
        new.unsigned_abs().min(7) as usize
    } else {
        0
    };
    let step = key_signature_step_u(0) * space;
    body.push_str(r#"<g class="acorde-key-sig acorde-key-cancellation">"#);
    for (i, &position) in positions.iter().skip(skip).take(count).enumerate() {
        body.push_str(&glyphs::accidental(
            0,
            x + (i as f32 + 0.5) * step,
            bottom_y + geometry::position_y(position, space),
            space,
        ));
    }
    body.push_str("</g>");
    count as f32 * step
}

/// Key signature accidentals at the conventional engraved staff positions for each clef
/// (position 0 = bottom line): the treble/bass zigzag, one step lower in the alto clef, and
/// the tenor clef's sharps starting low so none leaves the staff.
fn write_key_signature(
    body: &mut String,
    clef: &Clef,
    fifths: i8,
    x: f32,
    bottom_y: f32,
    space: f32,
) -> Result<f32, RenderError> {
    let count = fifths.unsigned_abs().min(7) as usize;
    if count == 0 {
        return Ok(0.0);
    }
    let positions = key_signature_positions(clef, fifths > 0);
    let alter: i8 = if fifths > 0 { 1 } else { -1 };
    let step_u = key_signature_step_u(alter);
    body.push_str(r#"<g class="acorde-key-sig">"#);
    let mut cx = x;
    for &position in &positions[..count] {
        let y = bottom_y + geometry::position_y(position, space);
        cx += step_u / 2.0 * space;
        body.push_str(&glyphs::accidental(alter, cx, y, space));
        cx += step_u / 2.0 * space;
    }
    body.push_str("</g>");
    Ok(cx - x)
}

/// Horizontal advance of one key-signature accidental (u).
fn key_signature_step_u(alter: i8) -> f32 {
    glyphs::accidental_width_u(alter) + 0.2
}

/// Staff positions (0 = bottom line) of the seven key-signature sharps or flats, in order.
fn key_signature_positions(clef: &Clef, sharps: bool) -> [i32; 7] {
    // C clefs on the outer lines: the treble zigzag moved to the clef, each sign kept on the
    // staff.
    let shift = match clef {
        Clef::Soprano => Some(2),
        Clef::MezzoSoprano => Some(-3),
        Clef::Baritone => Some(3),
        _ => None,
    };
    if let Some(shift) = shift {
        let mut positions = key_signature_positions(&Clef::Treble, sharps);
        for position in &mut positions {
            *position += shift;
            while *position > 8 {
                *position -= 7;
            }
            while *position < 0 {
                *position += 7;
            }
        }
        return positions;
    }
    match (clef, sharps) {
        (Clef::Alto, true) => [7, 4, 8, 5, 2, 6, 3],
        (Clef::Alto, false) => [3, 6, 2, 5, 1, 4, 0],
        (Clef::Tenor, true) => [2, 6, 3, 7, 4, 8, 5],
        (Clef::Tenor, false) => [4, 7, 3, 6, 2, 5, 1],
        (_, true) => [8, 5, 9, 6, 3, 7, 4],
        (_, false) => [4, 7, 3, 6, 2, 5, 1],
    }
}

fn write_time_signature(
    body: &mut String,
    ts: &TimeSignature,
    symbol: Option<TimeSymbol>,
    x: f32,
    bottom_y: f32,
    space: f32,
) {
    let top_y = bottom_y - STAFF_HEIGHT_U * space;
    if matches!(
        (symbol, ts.numerator, ts.denominator),
        (Some(TimeSymbol::Common), 4, 4) | (Some(TimeSymbol::Cut), 2, 2)
    ) {
        let cut = symbol == Some(TimeSymbol::Cut);
        if let Some(glyph) = smufl::time_symbol(cut, x, top_y + 2.0 * space, space) {
            let _ = write!(
                body,
                r#"<g class="acorde-time-sig acorde-time-symbol" data-symbol="{}">{glyph}</g>"#,
                if cut { "cut" } else { "common" }
            );
            return;
        }
        let _ = write!(
            body,
            r#"<g class="acorde-time-sig acorde-time-symbol" data-symbol="{}"><path d="M {} {} C {} {} {} {} {} {} C {} {} {} {} {} {} C {} {} {} {} {} {} C {} {} {} {} {} {}" fill="none" stroke="black" stroke-width="{}" stroke-linecap="round"/>"#,
            if cut { "cut" } else { "common" },
            f(x + 1.45 * space),
            f(top_y + 0.95 * space),
            f(x + 1.25 * space),
            f(top_y + 0.65 * space),
            f(x + 0.95 * space),
            f(top_y + 0.5 * space),
            f(x + 0.7 * space),
            f(top_y + 0.6 * space),
            f(x + 0.15 * space),
            f(top_y + 0.85 * space),
            f(x + 0.08 * space),
            f(top_y + 1.35 * space),
            f(x + 0.08 * space),
            f(top_y + 2.0 * space),
            f(x + 0.08 * space),
            f(top_y + 2.65 * space),
            f(x + 0.15 * space),
            f(top_y + 3.15 * space),
            f(x + 0.7 * space),
            f(top_y + 3.4 * space),
            f(x + 0.95 * space),
            f(top_y + 3.5 * space),
            f(x + 1.25 * space),
            f(top_y + 3.35 * space),
            f(x + 1.45 * space),
            f(top_y + 3.05 * space),
            f(0.24 * space),
        );
        if cut {
            let _ = write!(
                body,
                r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(x + 0.82 * space),
                f(top_y + 0.15 * space),
                f(x + 0.82 * space),
                f(top_y + 3.85 * space),
                f(0.15 * space),
            );
        }
        body.push_str("</g>");
        return;
    }
    // Numerator and denominator each fill half the staff, centred on the wider of the two.
    let width = |n: u8| digit_count(n) as f32 * glyphs::DIGIT_WIDTH_U;
    let column = width(ts.numerator).max(width(ts.denominator));
    body.push_str(r#"<g class="acorde-time-sig">"#);
    write_number(
        body,
        ts.numerator,
        x + (column - width(ts.numerator)) / 2.0 * space,
        top_y,
        space,
    );
    write_number(
        body,
        ts.denominator,
        x + (column - width(ts.denominator)) / 2.0 * space,
        top_y + 2.0 * space,
        space,
    );
    body.push_str("</g>");
}

fn digit_count(n: u8) -> usize {
    n.to_string().len()
}

fn write_number(body: &mut String, n: u8, x: f32, top_y: f32, space: f32) {
    let digits: Vec<u8> = if n == 0 {
        vec![0]
    } else {
        let mut d = Vec::new();
        let mut v = n;
        while v > 0 {
            d.push(v % 10);
            v /= 10;
        }
        d.reverse();
        d
    };
    let mut dx = x;
    for d in digits {
        body.push_str(
            &smufl::time_digit(d, dx, top_y, space)
                .unwrap_or_else(|| glyphs::digit(d, dx, top_y, space)),
        );
        dx += glyphs::DIGIT_WIDTH_U * space;
    }
}

// ── staff lines / barlines ───────────────────────────────────────────────────────

fn write_staff_lines(
    body: &mut String,
    x1: f32,
    x2: f32,
    bottom_y: f32,
    space: f32,
    line_count: u8,
    line_distance: f32,
) {
    body.push_str(r#"<g class="acorde-staff">"#);
    for line in 0..usize::from(line_count) {
        let y = bottom_y - line as f32 * line_distance * space;
        let _ = write!(
            body,
            r#"<line class="acorde-staff-line" x1="{x1}" y1="{y}" x2="{x2}" y2="{y}" stroke="black" stroke-width="{sw}"/>"#,
            x1 = f(x1),
            x2 = f(x2),
            y = f(y),
            sw = f(0.06 * space)
        );
    }
    body.push_str("</g>");
}

/// Whether the source groups connect two consecutive visible staves. A containing
/// part group can connect several parts; a staff group connects within one part.
fn barline_staves_connected(score: &Score, a: (usize, usize), b: (usize, usize)) -> bool {
    if score
        .part_groups
        .iter()
        .any(|group| group.barlines_connect && group.first_part <= a.0 && b.0 <= group.last_part)
    {
        return true;
    }
    if a.0 != b.0 {
        return false;
    }
    let part = &score.parts[a.0];
    part.staff_groups
        .iter()
        .any(|group| group.barlines_connect && group.first_staff <= a.1 && b.1 <= group.last_staff)
        || (part.staff_groups.is_empty() && implicit_piano_brace(part))
}

struct StaffBarlineRun {
    kind: Barline,
    last_staff: (usize, usize),
    ranges: Vec<(f32, f32)>,
}

#[allow(clippy::too_many_arguments)]
fn write_grouped_barlines(
    body: &mut String,
    score: &Score,
    staff_refs: &[(usize, usize)],
    visible: &[bool],
    ranges: &[(f32, f32)],
    measure_index: usize,
    left: bool,
    x: f32,
    space: f32,
) -> Result<(), RenderError> {
    let mut pending: Option<StaffBarlineRun> = None;
    let flush = |body: &mut String, run: StaffBarlineRun| {
        if let (Some(first), Some(last)) = (run.ranges.first(), run.ranges.last()) {
            write_barline(body, &run.kind, x, first.0, last.1, &run.ranges, space);
        }
    };
    for (index, &(part_index, staff_index)) in staff_refs.iter().enumerate() {
        if !visible[index] {
            continue;
        }
        let measure = score
            .parts
            .get(part_index)
            .and_then(|p| p.staves.get(staff_index))
            .and_then(|s| s.measures.get(measure_index))
            .ok_or_else(|| RenderError::InvalidLayout {
                reason: "barline refers to a missing measure".into(),
            })?;
        let kind = if left {
            &measure.barline_left
        } else {
            &measure.barline_right
        };
        if *kind == Barline::Invisible || (left && *kind == Barline::Normal) {
            if let Some(run) = pending.take() {
                flush(body, run);
            }
            continue;
        }
        let staff = (part_index, staff_index);
        if let Some(run) = pending.as_mut()
            && run.kind == *kind
            && barline_staves_connected(score, run.last_staff, staff)
        {
            run.last_staff = staff;
            run.ranges.push(ranges[index]);
        } else {
            if let Some(run) = pending.take() {
                flush(body, run);
            }
            pending = Some(StaffBarlineRun {
                kind: kind.clone(),
                last_staff: staff,
                ranges: vec![ranges[index]],
            });
        }
    }
    if let Some(run) = pending {
        flush(body, run);
    }
    Ok(())
}

fn write_barline(
    body: &mut String,
    kind: &Barline,
    x: f32,
    top_y: f32,
    bottom_y: f32,
    repeat_dot_ranges: &[(f32, f32)],
    space: f32,
) {
    match kind {
        Barline::Invisible => {}
        Barline::Normal => body.push_str(&glyphs::barline(x, top_y, bottom_y, space, false)),
        Barline::Double => {
            body.push_str(&glyphs::barline(
                x - 0.15 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            body.push_str(&glyphs::barline(
                x + 0.1 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
        }
        Barline::Final => {
            body.push_str(&glyphs::barline(
                x - 0.2 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            body.push_str(&glyphs::barline(
                x + 0.05 * space,
                top_y,
                bottom_y,
                space,
                true,
            ));
        }
        Barline::Dashed | Barline::Dotted => {
            let dash = if matches!(kind, Barline::Dashed) {
                "6,4"
            } else {
                "1.5,3"
            };
            let _ = write!(
                body,
                r#"<line class="acorde-barline" x1="{x}" y1="{y1}" x2="{x}" y2="{y2}" stroke="black" stroke-width="{sw}" stroke-dasharray="{dash}"/>"#,
                x = f(x),
                y1 = f(top_y),
                y2 = f(bottom_y),
                sw = f(0.09 * space)
            );
        }
        Barline::RepeatStart => {
            body.push_str(&glyphs::barline(x, top_y, bottom_y, space, true));
            body.push_str(&glyphs::barline(
                x + 0.4 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            write_repeat_dots(body, x + 0.8 * space, repeat_dot_ranges, space);
        }
        Barline::RepeatEnd => {
            write_repeat_dots(body, x - 0.8 * space, repeat_dot_ranges, space);
            body.push_str(&glyphs::barline(
                x - 0.4 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            body.push_str(&glyphs::barline(x, top_y, bottom_y, space, true));
        }
        Barline::RepeatBoth => {
            write_repeat_dots(body, x - 0.8 * space, repeat_dot_ranges, space);
            body.push_str(&glyphs::barline(
                x - 0.4 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            body.push_str(&glyphs::barline(x, top_y, bottom_y, space, true));
            body.push_str(&glyphs::barline(
                x + 0.4 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            write_repeat_dots(body, x + 0.8 * space, repeat_dot_ranges, space);
        }
        _ => {}
    }
}

fn write_repeat_dots(body: &mut String, x: f32, staff_ranges: &[(f32, f32)], space: f32) {
    for &(top_y, bottom_y) in staff_ranges {
        let mid = (top_y + bottom_y) / 2.0;
        body.push_str(r#"<g class="acorde-repeat-dots">"#);
        // A repeat dot must remain distinct from the neighbouring thin line at
        // print size. Its diameter is larger than a duration augmentation dot.
        body.push_str(&glyphs::augmentation_dot(x, mid - 0.5 * space, 1.5 * space));
        body.push_str(&glyphs::augmentation_dot(x, mid + 0.5 * space, 1.5 * space));
        body.push_str("</g>");
    }
}

// ── measure content ──────────────────────────────────────────────────────────────

// Two simultaneous single-note voices need separate accidental columns even when their
// noteheads share a rhythmic column. Keep this narrow until chord, grace and cross-staff
// accidental geometry can be solved together.
fn opening_voice_accidental_offsets(
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> [f32; 4] {
    let mut offsets = [0.0; 4];
    let voices: Vec<_> = measure
        .voices
        .iter()
        .enumerate()
        .filter(|(_, v)| !v.is_empty())
        .collect();
    if voices.len() != 2 {
        return offsets;
    }
    let ((first_voice, first_notes), (second_voice, second_notes)) = (voices[0], voices[1]);
    let (a, b) = (&first_notes[0], &second_notes[0]);
    let simple = |n: &Note| {
        !n.is_rest
            && !n.is_unpitched
            && !n.is_grace
            && !n.is_cue
            && !n.hidden
            && n.pitches.len() == 1
            && n.cross_staff.is_none()
            && n.arpeggiate.is_none()
            && n.offset_x.unwrap_or(0.0) == 0.0
            && n.relative_x.unwrap_or(0.0) == 0.0
            && n.offset_y.unwrap_or(0.0) == 0.0
            && n.relative_y.unwrap_or(0.0) == 0.0
            && !n.is_parenthesized(0)
            && note_annotation_width_u(n) == 0.0
    };
    if !simple(a) || !simple(b) || !noncolliding_voice_noteheads(a, b) {
        return offsets;
    }
    let a_key = (part, staff, measure_idx, first_voice, 0, 0);
    let b_key = (part, staff, measure_idx, second_voice, 0, 0);
    if !(mandatory.contains_key(&a_key) || courtesy.contains_key(&a_key))
        || !(mandatory.contains_key(&b_key) || courtesy.contains_key(&b_key))
    {
        return offsets;
    }
    let distance = (geometry::diatonic_index(&a.pitches[0].step, a.pitches[0].octave)
        - geometry::diatonic_index(&b.pitches[0].step, b.pitches[0].octave))
    .abs();
    if distance <= 7 {
        offsets[first_voice] = 2.0;
    }
    offsets
}

/// Opening accidental lead for one staff, in staff spaces.
fn opening_accidental_lead(
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    offsets: &[f32; 4],
) -> f32 {
    measure
        .voices
        .iter()
        .enumerate()
        .filter_map(|(voice_idx, voice)| {
            let note_idx = voice.iter().position(|note| !note.is_grace)?;
            let note = &voice[note_idx];
            (!note.is_rest).then(|| {
                (0..note.pitches.len())
                    .filter_map(|pitch_idx| {
                        let key = (part, staff, measure_idx, voice_idx, note_idx, pitch_idx);
                        mandatory.get(&key).or_else(|| courtesy.get(&key)).copied()
                    })
                    .map(|alter| {
                        glyphs::NOTEHEAD_RX_U
                            + 0.18
                            + glyphs::accidental_width_u(alter)
                            + 0.15
                            + offsets[voice_idx]
                    })
                    .fold(0.0_f32, f32::max)
            })
        })
        .fold(MEASURE_PAD_U, f32::max)
}

/// Coordinate a simple grand-staff bar when opening accidentals require different leads.
/// Other arrangements keep their existing staff-local spacing until the general
/// inter-staff spacing solver accounts for headers, annotations and cross-staff notation.
fn grand_staff_opening_lead(
    score: &Score,
    measure_idx: usize,
    width: f32,
    space: f32,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> Option<f32> {
    if width < (2.0 + glyphs::NOTEHEAD_RX_U + 0.18 + 1.25 + 0.15 + MEASURE_PAD_U + 1.0) * space
        || score.parts.len() != 1
        || score.parts[0].staves.len() != 2
        || !score.spanners.is_empty()
        || !score.views.is_empty()
    {
        return None;
    }
    let staves = &score.parts[0].staves;
    // Most bars have no opening accidental. Avoid scanning prior measures for meter and
    // tablature in those bars; neither a second column nor differing accidental leads can exist.
    let has_opening_mark = staves.iter().enumerate().any(|(staff_idx, staff)| {
        staff.measures.get(measure_idx).is_some_and(|measure| {
            measure.voices.iter().enumerate().any(|(voice_idx, voice)| {
                voice
                    .iter()
                    .position(|note| !note.is_grace)
                    .is_some_and(|note_idx| {
                        let note = &voice[note_idx];
                        !note.is_rest
                            && (0..note.pitches.len()).any(|pitch_idx| {
                                let key =
                                    (0, staff_idx, measure_idx, voice_idx, note_idx, pitch_idx);
                                mandatory.contains_key(&key) || courtesy.contains_key(&key)
                            })
                    })
            })
        })
    });
    if !has_opening_mark {
        return None;
    }
    if staves.iter().any(|staff| {
        staff.measures.get(measure_idx).is_none()
            || staff.tablature_at(measure_idx).is_some()
            || !staff.presentation.visible
            || staff.presentation.cutaway
            || staff.presentation.kind != acorde_core::StaffKind::Standard
    }) {
        return None;
    }
    if staves[0].measures.len() != staves[1].measures.len() {
        return None;
    }
    let beats = staves[0].measure_beats(measure_idx, &score.settings.time_signature);
    let other_beats = staves[1].measure_beats(measure_idx, &score.settings.time_signature);
    if !beats.is_finite()
        || beats <= 0.0
        || !other_beats.is_finite()
        || (beats - other_beats).abs() > 1e-9
    {
        return None;
    }
    let mut lead = MEASURE_PAD_U;
    let mut needs_column = false;
    let mut local_leads = [MEASURE_PAD_U; 2];
    for (staff_idx, staff) in staves.iter().enumerate() {
        let m = &staff.measures[measure_idx];
        if (measure_idx > 0
            && (m.clef.is_some()
                || m.key_sig.is_some()
                || m.time_sig.is_some()
                || m.time_symbol.is_some()
                || m.time_sig_hidden))
            || m.barline_left != Barline::Normal
            || m.tablature_change.is_some()
            || !m.mid_clefs.is_empty()
            || m.measure_repeat.is_some()
            || !measure_text_entries(m).is_empty()
            || m.volta.is_some()
            || m.voices.iter().filter(|voice| !voice.is_empty()).count() == 0
            || m.voices
                .iter()
                .filter_map(|voice| voice.first())
                .any(|n| n.is_rest || n.is_grace || n.is_cue || n.hidden)
            || m.voices.iter().any(|voice| voice.len() > 4)
            || m.voices.iter().flatten().any(|n| {
                n.is_rest
                    || n.is_unpitched
                    || n.is_grace
                    || n.is_cue
                    || n.hidden
                    || n.pitches.len() != 1
                    || n.is_parenthesized(0)
                    || n.tuplet.is_some()
                    || n.tuplet_boundary.is_some()
                    || n.cross_staff.is_some()
                    || n.arpeggiate.is_some()
                    || n.offset_x.unwrap_or(0.0) != 0.0
                    || n.relative_x.unwrap_or(0.0) != 0.0
                    || n.offset_y.unwrap_or(0.0) != 0.0
                    || n.relative_y.unwrap_or(0.0) != 0.0
                    || note_annotation_width_u(n) != 0.0
            })
        {
            return None;
        }
        let offsets =
            opening_voice_accidental_offsets(m, 0, staff_idx, measure_idx, mandatory, courtesy);
        needs_column |= offsets.iter().any(|&offset| offset > 0.0);
        local_leads[staff_idx] =
            opening_accidental_lead(m, 0, staff_idx, measure_idx, mandatory, courtesy, &offsets);
        lead = lead.max(local_leads[staff_idx]);
    }
    needs_column |= (local_leads[0] - local_leads[1]).abs() > 1e-5;
    if !needs_column || width < (lead + MEASURE_PAD_U + 1.0) * space {
        return None;
    }
    // Do not reduce the rhythmic span when doing so would require later noteheads or
    // accidentals to be shifted independently by the per-voice spacing pass.
    let content_u = width / space - lead - MEASURE_PAD_U;
    for staff in staves {
        let mut events = Vec::new();
        for (voice_idx, voice) in staff.measures[measure_idx].voices.iter().enumerate() {
            let mut beat = 0.0;
            for note in voice {
                let duration = note.beats();
                if !duration.is_finite() || duration <= 0.0 || beat + duration > beats + 1e-9 {
                    return None;
                }
                events.push((beat, voice_idx, note));
                beat += duration;
            }
        }
        for (i, &(a_beat, a_voice, a)) in events.iter().enumerate() {
            for &(b_beat, b_voice, b) in &events[i + 1..] {
                if (a_beat - b_beat).abs() < 1e-9 {
                    if a_voice != b_voice && !noncolliding_voice_noteheads(a, b) {
                        return None;
                    }
                } else {
                    let (earlier, later) = if a_beat < b_beat { (a, b) } else { (b, a) };
                    let available = ((a_beat - b_beat).abs() / beats) as f32 * content_u;
                    if available < event_pair_clearance_u(earlier, later) {
                        return None;
                    }
                }
            }
        }
    }
    Some(lead)
}

#[allow(clippy::too_many_arguments)]
fn render_measure(
    body: &mut String,
    score: &Score,
    layout: &LayoutResult,
    part: usize,
    staff: usize,
    measure_idx: usize,
    row_idx: usize,
    follows_barline: bool,
    clef: &Clef,
    x: f32,
    bottom_y: f32,
    width: f32,
    clef_lead_u: f32,
    lyric_room_u: f32,
    cross_frames: &HashMap<usize, CrossFrame>,
    space: f32,
    lyric_font_size_u: f32,
    lyric_char_width_u: f32,
    lyric_baseline_y: Option<f32>,
    lyric_above_baseline_y: Option<f32>,
    lyric_baselines: &HashMap<(usize, usize, usize), f32>,
    upper_lyric_baselines: &HashMap<(usize, usize, usize), f32>,
    chord_size_u: f32,
    interactive: bool,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    note_points: &mut NotePoints,
    beam_tip_points: &mut NoteTipMap,
    resolved_annotation_obstacles: &mut Vec<acorde_layout::GlyphPlacement>,
    deferred_texts: &mut Vec<DeferredMeasureText>,
    allow_shared_alignment: bool,
    ottava_shifts: &HashMap<NoteKey, i32>,
) -> Result<(), RenderError> {
    let measure = &score.parts[part].staves[staff].measures[measure_idx];
    let tablature = score.parts[part].staves[staff].tablature_at(measure_idx);
    let tablature_rhythm_display = score.parts[part].staves[staff]
        .presentation
        .tablature_rhythm_display;
    let tablature_fret_mark_style = score.parts[part].staves[staff]
        .presentation
        .tablature_fret_mark_style;
    let total_beats =
        score.parts[part].staves[staff].measure_beats(measure_idx, &score.settings.time_signature);
    // Only reserve the second column when the resulting content still fits inside this bar.
    let enough_width =
        width >= (2.0 + glyphs::NOTEHEAD_RX_U + 0.18 + 1.25 + 0.15 + MEASURE_PAD_U + 1.0) * space;
    let grand_staff_lead = if allow_shared_alignment {
        grand_staff_opening_lead(score, measure_idx, width, space, mandatory, courtesy)
    } else {
        None
    };
    // A staff-local lead must not desynchronize a grand staff or another part.
    let single_staff = score
        .parts
        .iter()
        .map(|part| part.staves.len())
        .sum::<usize>()
        == 1;
    let opening_accidental_offsets = if allow_shared_alignment
        && tablature.is_none()
        && enough_width
        && (single_staff || grand_staff_lead.is_some())
    {
        opening_voice_accidental_offsets(measure, part, staff, measure_idx, mandatory, courtesy)
    } else {
        [0.0; 4]
    };
    // Accidentals on the bar's first notes sit left of their heads: start the content far enough
    // in that they clear the barline, clef or time signature before them.
    let lead_u = grand_staff_lead.unwrap_or_else(|| {
        opening_accidental_lead(
            measure,
            part,
            staff,
            measure_idx,
            mandatory,
            courtesy,
            &opening_accidental_offsets,
        )
    });
    // A clef change drawn at the bar's start also pushes its content along, as do the dots of
    // a forward repeat.
    let repeat_lead_u = if matches!(
        measure.barline_left,
        Barline::RepeatStart | Barline::RepeatBoth
    ) {
        0.8
    } else {
        0.0
    };
    // A rolled first chord's wavy line sits left of its accidentals.
    let arpeggio_lead_u = if measure.voices.iter().any(|voice| {
        voice
            .iter()
            .find(|note| !note.is_grace)
            .is_some_and(|note| note.arpeggiate.is_some() && !note.is_rest)
    }) {
        0.8
    } else {
        0.0
    };
    // Reserve room for an incoming partial tie on every staff in this column,
    // so simultaneous voices remain aligned across a grand staff.
    let partial_tie_lead_u = if score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure_idx))
        .flat_map(|bar| &bar.voices)
        .filter_map(|voice| voice.iter().find(|note| !note.is_grace))
        .any(|note| !note.is_rest && note.pitch_incoming_partial_ties.contains(&true))
    {
        1.5
    } else {
        0.0
    };
    // A first syllable is centred on its note: start the column far enough in that its left half
    // clears the barline. Every staff takes the same lead to keep the column aligned.
    let lyric_lead_u = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure_idx))
        .flat_map(|bar| &bar.voices)
        .filter_map(|voice| voice.iter().find(|note| !note.is_grace))
        .flat_map(|note| {
            note.lyric
                .iter()
                .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
        })
        .map(|lyric| lyric.text.chars().count() as f32 * LYRIC_CHAR_WIDTH_U / 2.0 + 0.3)
        .fold(0.0_f32, f32::max);
    let barline_lead_u = if follows_barline || repeat_lead_u > 0.0 {
        glyphs::NOTEHEAD_RX_U + 0.9
    } else {
        MEASURE_PAD_U
    };
    let lead_u = lead_u.max(barline_lead_u).max(lyric_lead_u)
        + clef_lead_u
        + repeat_lead_u
        + arpeggio_lead_u
        + partial_tie_lead_u;
    let columns = measured_print_active()
        .then(|| measured_columns(score, measure_idx, total_beats, mandatory, courtesy));
    let lead_u = columns.as_ref().map_or(lead_u, |plan| {
        plan.lead_with_room(lyric_room_u) + clef_lead_u
    });
    let content_x0 = x + lead_u * space;
    let content_w = (width - (lead_u + MEASURE_PAD_U) * space).max(space);
    let clef_bottom = geometry::clef_bottom_line(clef)?;
    // Mid-bar clef changes, drawn small before the first note they govern. Every staff leaves
    // the same room at each such point so the bar's columns stay aligned across the system.
    let mid_clefs: Vec<(f64, Clef)> = if tablature.is_some() {
        Vec::new()
    } else {
        measure
            .mid_clefs
            .iter()
            .filter_map(|change| Some((change.offset.beats()?, change.clef.clone())))
            .collect()
    };
    for (_, change) in &mid_clefs {
        geometry::clef_bottom_line(change)?;
    }
    let clef_gaps = measure_clef_gap_offsets(score, measure_idx, total_beats);
    let clef_gap_px = (MID_CLEF_GAP_U * space).min(0.4 * content_w / clef_gaps.len().max(1) as f32);
    let lyric_knots = if let Some(plan) = &columns {
        plan.knots(content_w / space, space)?
    } else if clef_gaps.is_empty() {
        lyric_column_knots(score, measure_idx, total_beats, content_w, space)
    } else {
        Vec::new()
    };
    let clef_gap_layout = ClefGaps {
        offsets: &clef_gaps,
        width: clef_gap_px,
        knots: &lyric_knots,
    };
    if measured_print_active() && total_beats > 0.0 {
        let mut onsets = vec![0.0f64];
        for other in &score.parts[part].staves {
            let Some(other_measure) = other.measures.get(measure_idx) else {
                continue;
            };
            for voice in &other_measure.voices {
                let mut beat = 0.0;
                for note in voice {
                    if !note.is_grace && beat < total_beats {
                        onsets.push(beat);
                    }
                    beat += note.beats();
                }
            }
        }
        onsets.sort_by(f64::total_cmp);
        onsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let grid = onsets
            .into_iter()
            .map(|beat| {
                (
                    beat,
                    clef_gap_layout.x(content_x0, content_w, total_beats, beat),
                )
            })
            .collect();
        PART_BEAT_GRIDS.with(|grids| {
            grids.borrow_mut().insert((part, measure_idx), grid);
        });
    }

    let active_voices = measure
        .voices
        .iter()
        .filter(|v| v.iter().any(|n| !n.is_rest))
        .count();
    let voice_slots: Vec<usize> = measure
        .voices
        .iter()
        .enumerate()
        .filter_map(|(index, voice)| (!voice.is_empty()).then_some(index))
        .collect();
    let mut prior_voice_events = Vec::new();

    let mut opened = String::new();
    if interactive || measured_print_active() {
        let print_left = if measured_print_active() {
            format!(r#" data-print-measure-left="{x:.4}""#)
        } else {
            String::new()
        };
        let _ = write!(
            opened,
            r#"<g class="acorde-measure" data-acorde-kind="measure" data-part="{part}" data-staff="{staff}" data-measure="{measure_idx}"{print_left}>"#
        );
    } else {
        opened.push_str(r#"<g class="acorde-measure">"#);
    }
    body.push_str(&opened);

    // Keep a full staff-height rectangle as the first child so interactive hosts can target an
    // empty measure without reconstructing geometry from staff lines and system layout. The
    // transparent fill preserves pointer events while the following notation elements remain on
    // top in SVG paint order.
    if interactive {
        let line_count = tablature
            .as_ref()
            .map(|config| config.lines)
            .unwrap_or(5)
            .max(1);
        let hit_height = (line_count.saturating_sub(1) as f32 * space).max(space);
        let hit_y = bottom_y - hit_height;
        let _ = write!(
            body,
            r#"<rect class="acorde-measure-hit-region" data-acorde-kind="measure-hit-region" data-part="{part}" data-staff="{staff}" data-measure="{measure_idx}" data-system-row="{row_idx}" x="{x:.2}" y="{hit_y:.2}" width="{width:.2}" height="{hit_height:.2}" fill="transparent" pointer-events="all"/>"#
        );
    }

    if let Some(count) = measure.measure_repeat {
        // The stored copy of the repeated notes plays back; the page shows the repeat sign.
        render_measure_repeat_sign(body, count, content_x0 + content_w / 2.0, bottom_y, space);
    } else {
        for (voice_idx, notes) in measure.voices.iter().enumerate() {
            render_measure_voice(
                body,
                measure,
                layout,
                part,
                staff,
                measure_idx,
                row_idx,
                voice_idx,
                notes,
                voice_slots.as_slice(),
                active_voices,
                total_beats,
                content_x0,
                content_w,
                clef,
                clef_bottom,
                &clef_gap_layout,
                ottava_shifts,
                bottom_y,
                cross_frames,
                space,
                interactive,
                mandatory,
                courtesy,
                tablature.as_ref(),
                tablature_rhythm_display,
                tablature_fret_mark_style,
                allow_shared_alignment,
                opening_accidental_offsets[voice_idx],
                &mut prior_voice_events,
                note_points,
                beam_tip_points,
            )?;
        }
        for (offset, change) in &mid_clefs {
            // Right-align the small clef just clear of the first note drawn on this staff at
            // or after the change (and its accidentals), whether its own or one another staff
            // of the part writes across to it; without such a note, at the change's own position.
            let mut host: Option<(f64, f32)> = None;
            for (source, source_staff) in score.parts[part].staves.iter().enumerate() {
                let Some(source_measure) = source_staff.measures.get(measure_idx) else {
                    continue;
                };
                for (voice_idx, voice) in source_measure.voices.iter().enumerate() {
                    let mut beat = 0.0;
                    for (note_idx, note) in voice.iter().enumerate() {
                        let onset = beat;
                        beat += note.beats();
                        let drawn_on = note
                            .cross_staff
                            .as_ref()
                            .map_or(source, |cross| cross.target_staff);
                        if onset < offset - 1e-9 || (source != staff && drawn_on != staff) {
                            continue;
                        }
                        if source == staff && drawn_on != staff {
                            continue;
                        }
                        let Some(point) =
                            note_points.get(&(part, source, measure_idx, voice_idx, note_idx))
                        else {
                            break;
                        };
                        // A rolled chord's wavy line stands left of its accidentals;
                        // the clef clears it too (Holmès, v90, set the clef over it).
                        let arpeggio = if note.arpeggiate.is_some() && !note.is_rest {
                            ARPEGGIO_CLEARANCE_U
                        } else {
                            0.0
                        };
                        let x = point.0
                            - (glyphs::NOTEHEAD_RX_U
                                + 0.25
                                + accidental_footprint_u(note)
                                + arpeggio)
                                * space;
                        if host
                            .is_none_or(|(b, hx)| onset < b - 1e-9 || (onset < b + 1e-9 && x < hx))
                        {
                            host = Some((onset, x));
                        }
                        break;
                    }
                }
            }
            let right_x = host
                .map(|(_, x)| x)
                .unwrap_or_else(|| clef_gap_layout.x(content_x0, content_w, total_beats, *offset));
            let mut glyph = String::new();
            let width = write_clef(&mut glyph, change, 0.0, bottom_y, space)?;
            let clef_x = right_x - width * MID_CLEF_SCALE;
            let _ = write!(
                body,
                r#"<g class="acorde-clef-change acorde-mid-clef" transform="translate({x} {y}) scale({scale}) translate(0 {ny})">{glyph}</g>"#,
                x = f(clef_x),
                y = f(bottom_y),
                scale = MID_CLEF_SCALE,
                ny = f(-bottom_y)
            );
        }
    }

    let cross_bands = cross_frames
        .iter()
        .map(
            |(
                &target,
                &CrossFrame {
                    bottom_y: bottom, ..
                },
            )| {
                (
                    target,
                    annotations::StaffBand {
                        top_y: bottom - staff_height_u(score, part, target) * space,
                        bottom_y: bottom,
                        lyric_baseline_y: measured_print_active()
                            .then(|| lyric_baselines.get(&(part, target, row_idx)).copied())
                            .flatten(),
                        lyric_above_baseline_y: measured_print_active()
                            .then(|| upper_lyric_baselines.get(&(part, target, row_idx)).copied())
                            .flatten(),
                    },
                )
            },
        )
        .collect();
    let semantic_placements = annotations::render_measure_semantic_annotations(
        body,
        measure,
        part,
        staff,
        measure_idx,
        note_points,
        space,
        lyric_font_size_u,
        lyric_char_width_u,
        chord_size_u,
        beam_tip_points,
        annotations::Kinds::ALL,
        annotations::StaffBand {
            top_y: bottom_y
                - f32::from(
                    tablature
                        .as_ref()
                        .map_or(5, |config| config.lines)
                        .max(1)
                        .saturating_sub(1),
                ) * space,
            bottom_y,
            lyric_baseline_y,
            lyric_above_baseline_y,
        },
        &cross_bands,
        (total_beats, x + width - space),
    )?;
    resolved_annotation_obstacles.extend(semantic_placements.iter().cloned());

    if tablature.is_some() {
        render_measure_tab_technique_connections(
            body,
            measure,
            part,
            staff,
            measure_idx,
            space,
            note_points,
            &semantic_placements,
        )?;
    }

    deferred_texts.push(DeferredMeasureText {
        part,
        staff,
        measure: measure_idx,
        row: row_idx,
        total_beats,
        content_x0,
        x,
        bottom_y,
        width,
        semantic_placements,
        measure_body: String::new(),
    });

    body.push_str("</g>");
    Ok(())
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct MeasureSemanticAnnotationKinds {
    lyrics: bool,
    dynamics_and_chords: bool,
    articulations: bool,
}

#[cfg(test)]
impl MeasureSemanticAnnotationKinds {
    const ALL: Self = Self {
        lyrics: true,
        dynamics_and_chords: true,
        articulations: true,
    };
}

#[cfg(test)]
enum MeasureSemanticAnnotation<'a> {
    Text {
        class: &'static str,
        text: String,
        x: f32,
        italic: bool,
    },
    Articulation {
        articulation: &'a Articulation,
        x: f32,
        direction: f32,
    },
}

/// Render lyrics, dynamics, chord symbols, and articulations through one constrained pass.
///
/// Individual annotation classes retain their semantic priority and preferred escape direction,
/// but now share vertical ownership with every other annotation emitted for a measure.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn render_measure_semantic_annotations(
    body: &mut String,
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    note_points: &NotePointMap,
    space: f32,
    kinds: MeasureSemanticAnnotationKinds,
) -> Result<Vec<acorde_layout::GlyphPlacement>, RenderError> {
    let mut annotations = Vec::new();
    let mut placements = Vec::new();
    let mut classes = Vec::new();
    let mut directions = Vec::new();

    for (voice_idx, voice) in measure.voices.iter().enumerate() {
        for (note_idx, note) in voice.iter().enumerate() {
            let Some(&(x, anchor_y, stem_up, _)) =
                note_points.get(&(part, staff, measure_idx, voice_idx, note_idx))
            else {
                continue;
            };
            if kinds.dynamics_and_chords {
                for (class, text, above, priority) in [
                    (
                        "acorde-dynamic",
                        note.dynamic
                            .as_ref()
                            .map(|value| value.to_musicxml_str().to_owned()),
                        stem_up,
                        1,
                    ),
                    (
                        "acorde-chord-symbol",
                        note.chord_symbol.as_ref().map(|value| value.display_text()),
                        true,
                        2,
                    ),
                ] {
                    let Some(text) = text else {
                        continue;
                    };
                    let distance = if class == "acorde-dynamic" { 4.0 } else { 5.6 };
                    let y = if above {
                        anchor_y - distance * space
                    } else {
                        anchor_y + distance * space
                    };
                    let width = annotation_text_width_u(&text) * space + 0.6 * space;
                    annotations.push(MeasureSemanticAnnotation::Text {
                        class,
                        text,
                        x,
                        italic: true,
                    });
                    placements.push({
                        let mut value = acorde_layout::GlyphPlacement::default();
                        value.resource_key =
                            format!("{class}:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}");
                        value.metrics = {
                            let mut value = acorde_layout::GlyphMetrics::default();
                            value.advance_mm = 0.0;
                            value.left_mm = -width / 2.0;
                            value.top_mm = -annotation_font_size_u() * space;
                            value.width_mm = width;
                            value.height_mm = 1.25 * annotation_font_size_u() * space;
                            value
                        };
                        value.x_mm = x;
                        value.y_mm = y;
                        value.priority = priority;
                        value
                    });
                    classes.push(acorde_layout::GlyphCollisionClass::Annotation);
                    directions.push(if above {
                        acorde_layout::GlyphCollisionDirection::Up
                    } else {
                        acorde_layout::GlyphCollisionDirection::Down
                    });
                }
            }
            if kinds.lyrics {
                let lyric_offset = if !stem_up && note.dynamic.is_some() {
                    5.9
                } else {
                    4.8
                };
                // Verse n sits (n - 1) lyric lines below verse 1, so a verse keeps one line
                // across notes even when an earlier verse is absent on a note.
                for entry in &note.additional_lyrics {
                    let text = entry.lyric.text.clone();
                    let width = lyric_width_u(&text) * space;
                    let verse_offset = lyric_verse_spacing_u() * f32::from(entry.verse - 1);
                    annotations.push(MeasureSemanticAnnotation::Text {
                        class: "acorde-lyric-verse",
                        text,
                        x,
                        italic: false,
                    });
                    placements.push({
                        let mut value = acorde_layout::GlyphPlacement::default();
                        value.resource_key = format!(
                            "lyric:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}:verse{}",
                            entry.verse
                        );
                        value.metrics = {
                            let mut value = acorde_layout::GlyphMetrics::default();
                            value.advance_mm = 0.0;
                            value.left_mm = -width / 2.0;
                            value.top_mm = -LYRIC_FONT_SIZE_U * space;
                            value.width_mm = width;
                            value.height_mm = 1.25 * LYRIC_FONT_SIZE_U * space;
                            value
                        };
                        value.x_mm = x;
                        value.y_mm = anchor_y + (lyric_offset + verse_offset) * space;
                        value.priority = 1;
                        value
                    });
                    classes.push(acorde_layout::GlyphCollisionClass::Annotation);
                    directions.push(acorde_layout::GlyphCollisionDirection::Down);
                }
                if let Some(lyric) = &note.lyric {
                    let text = lyric.text.clone();
                    let width = lyric_width_u(&text) * space;
                    annotations.push(MeasureSemanticAnnotation::Text {
                        class: "acorde-lyric",
                        text,
                        x,
                        italic: false,
                    });
                    placements.push({
                        let mut value = acorde_layout::GlyphPlacement::default();
                        value.resource_key =
                            format!("lyric:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}");
                        value.metrics = {
                            let mut value = acorde_layout::GlyphMetrics::default();
                            value.advance_mm = 0.0;
                            value.left_mm = -width / 2.0;
                            value.top_mm = -LYRIC_FONT_SIZE_U * space;
                            value.width_mm = width;
                            value.height_mm = 1.25 * LYRIC_FONT_SIZE_U * space;
                            value
                        };
                        value.x_mm = x;
                        value.y_mm = anchor_y + lyric_offset * space;
                        value.priority = 1;
                        value
                    });
                    classes.push(acorde_layout::GlyphCollisionClass::Annotation);
                    directions.push(acorde_layout::GlyphCollisionDirection::Down);
                }
            }
            if kinds.articulations {
                for (articulation_idx, articulation) in note.visible_articulations().enumerate() {
                    let distance = 1.2 + articulation_idx as f32;
                    let y = if stem_up {
                        anchor_y - distance * space
                    } else {
                        anchor_y + distance * space
                    };
                    annotations.push(MeasureSemanticAnnotation::Articulation {
                        articulation,
                        x,
                        direction: if stem_up { -1.0 } else { 1.0 },
                    });
                    placements.push({
                        let mut value = acorde_layout::GlyphPlacement::default();
                        value.resource_key = format!(
                            "articulation:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}:{articulation_idx}"
                        );
                        value.metrics = {
                            let mut value = acorde_layout::GlyphMetrics::default();
                            value.advance_mm = 0.0;
                            value.left_mm = -0.48 * space;
                            value.top_mm = -0.48 * space;
                            value.width_mm = 0.96 * space;
                            value.height_mm = 0.96 * space;
                            value
                        };
                        value.x_mm = x;
                        value.y_mm = y;
                        value.priority = 1;
                        value
                    });
                    classes.push(acorde_layout::GlyphCollisionClass::Annotation);
                    directions.push(if stem_up {
                        acorde_layout::GlyphCollisionDirection::Up
                    } else {
                        acorde_layout::GlyphCollisionDirection::Down
                    });
                }
            }
        }
    }
    acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        crate::SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .map_err(|_| RenderError::InvalidNotePlacement {
        field: "semantic annotation collision",
    })?;
    for (annotation, placement) in annotations.into_iter().zip(placements.iter()) {
        match annotation {
            MeasureSemanticAnnotation::Text {
                class,
                text,
                x,
                italic,
            } => write_annotation_text(body, class, &text, x, placement.y_mm, space, italic),
            MeasureSemanticAnnotation::Articulation {
                articulation,
                x,
                direction,
            } => render_articulation(body, articulation, x, placement.y_mm, direction, space),
        }
    }
    Ok(placements)
}

/// Rests of two voices that begin together on one staff would be drawn at one height and
/// overprint (a piano's lower staff ending each bar with both voices' eighth rests in
/// Tchaikovsky's op. 62 no. 4, read as one blotted rest). Engravers raise the upper voice's rest
/// and lower the other's, so each stays legible beside its own voice. Returns the voice's notes
/// with those rests moved, or `None` when nothing moves. Authored rest offsets are kept.
fn separate_coinciding_voice_rests(
    measure: &Measure,
    voice_idx: usize,
    notes: &[Note],
    up: bool,
) -> Option<Vec<Note>> {
    const VOICE_REST_SHIFT_TENTHS: f64 = 20.0;
    let rest_onsets = |voice: &[Note]| {
        let mut onset = 0.0_f64;
        let mut starts = Vec::new();
        for note in voice {
            if note.is_rest && !note.hidden && !note.is_grace && !note.is_cue {
                starts.push(onset);
            }
            if !note.is_grace && !note.is_cue {
                onset += note.beats();
            }
        }
        starts
    };
    let others: Vec<f64> = measure
        .voices
        .iter()
        .enumerate()
        .filter(|&(index, _)| index != voice_idx)
        .flat_map(|(_, voice)| rest_onsets(voice))
        .collect();
    if others.is_empty() {
        return None;
    }
    let mut shifted = notes.to_vec();
    let mut moved = false;
    let mut onset = 0.0_f64;
    for note in &mut shifted {
        let start = onset;
        if !note.is_grace && !note.is_cue {
            onset += note.beats();
        }
        if note.is_rest
            && !note.hidden
            && !note.is_grace
            && !note.is_cue
            && note.offset_y.is_none()
            && note.relative_y.is_none()
            && others.iter().any(|at| (at - start).abs() < 1e-6)
        {
            note.offset_y = Some(if up {
                -VOICE_REST_SHIFT_TENTHS
            } else {
                VOICE_REST_SHIFT_TENTHS
            });
            moved = true;
        }
    }
    moved.then_some(shifted)
}

#[allow(clippy::too_many_arguments)]
fn render_measure_voice<'a>(
    body: &mut String,
    measure: &Measure,
    layout: &LayoutResult,
    part: usize,
    staff: usize,
    measure_idx: usize,
    row_idx: usize,
    voice_idx: usize,
    notes: &'a [Note],
    voice_slots: &[usize],
    active_voices: usize,
    total_beats: f64,
    content_x0: f32,
    content_w: f32,
    clef: &Clef,
    clef_bottom: i32,
    clef_gaps: &ClefGaps<'_>,
    ottava_shifts: &HashMap<NoteKey, i32>,
    bottom_y: f32,
    cross_frames: &HashMap<usize, CrossFrame>,
    space: f32,
    interactive: bool,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    tablature: Option<&acorde_core::TablatureConfig>,
    tablature_rhythm_display: TablatureRhythmDisplay,
    tablature_fret_mark_style: acorde_core::TablatureFretMarkStyle,
    allow_shared_alignment: bool,
    opening_accidental_offset: f32,
    prior_voice_events: &mut Vec<(f32, &'a Note, f64)>,
    note_points: &mut NotePoints,
    beam_tip_points: &mut NoteTipMap,
) -> Result<(), RenderError> {
    if notes.is_empty() {
        return Ok(());
    }
    let up = active_voices <= 1 || voice_idx.is_multiple_of(2);
    let mut xs = initial_measure_voice_positions(&VoicePositionContext {
        measure,
        notes,
        voice_slots,
        voice_idx,
        total_beats,
        content_x0,
        content_w,
        space,
        clef_gaps,
        allow_shared_alignment,
    });
    // Each note is read in the clef in effect at its beat (mid-bar changes included), and
    // drawn an octave (or two) from its sounding pitch under an 8va/8vb (15ma/15mb) line:
    // shifting the note down by n steps is reading it against a bottom line n steps higher.
    let mut own_bottoms: Vec<i32> = if measure.mid_clefs.is_empty() || tablature.is_some() {
        vec![clef_bottom; notes.len()]
    } else {
        let mut beat = 0.0;
        notes
            .iter()
            .map(|note| {
                let bottom =
                    geometry::clef_bottom_line(&measure.clef_at(clef, beat)).unwrap_or(clef_bottom);
                beat += note.beats();
                bottom
            })
            .collect()
    };
    if tablature.is_none() {
        for (note_idx, bottom) in own_bottoms.iter_mut().enumerate() {
            if let Some(shift) = ottava_shifts.get(&(part, staff, measure_idx, voice_idx, note_idx))
            {
                *bottom -= shift;
            }
        }
    }
    // A lone whole rest in an otherwise empty bar is a measure rest: engravers centre it in the
    // bar whatever the time signature.
    if let [only] = notes
        && only.is_plain_whole_rest()
        && measure
            .voices
            .iter()
            .enumerate()
            .all(|(index, voice)| index == voice_idx || voice.is_empty())
    {
        xs[0] = content_x0 + content_w / 2.0;
    }
    apply_note_horizontal_offsets(notes, &mut xs, space);
    if !measured_print_active() {
        resolve_adjacent_event_spacing(notes, &mut xs, content_x0, content_w, space);
        resolve_cross_voice_event_spacing(
            notes,
            &mut xs,
            prior_voice_events,
            content_x0,
            content_w,
            space,
            allow_shared_alignment,
        );
    }
    let mut onset = 0.0;
    prior_voice_events.extend(notes.iter().zip(xs.iter()).map(|(note, &x)| {
        let event = (x, note, onset);
        if !note.is_grace && !note.is_cue {
            onset += note.beats();
        }
        event
    }));

    // A lone voice's stems follow the engraving rule when the score does not fix them: the
    // note (or beamed group) farthest below the middle line stems up, farthest above (or on
    // it) stems down. Several voices keep up/down by voice.
    let auto_stem_notes: Vec<Note>;
    let notes: &[Note] = if active_voices <= 1 && tablature.is_none() {
        auto_stem_notes = auto_stem_directions(
            layout,
            (part, staff, measure_idx, voice_idx),
            notes,
            &own_bottoms,
        );
        &auto_stem_notes
    } else {
        notes
    };
    let (beam_tips, beam_svg, stem_dirs) = plan_measure_beams(
        layout,
        part,
        staff,
        measure_idx,
        voice_idx,
        notes,
        &xs,
        up,
        &own_bottoms,
        bottom_y,
        cross_frames,
        space,
    );
    for (&index, &tip) in &beam_tips {
        beam_tip_points.insert((part, staff, measure_idx, voice_idx, index), tip);
    }
    let kneed_notes: Vec<Note>;
    let notes: &[Note] = if stem_dirs.is_empty() {
        notes
    } else {
        kneed_notes = notes
            .iter()
            .enumerate()
            .map(|(index, note)| {
                let mut note = note.clone();
                if let Some(&stem_up) = stem_dirs.get(&index) {
                    note.stem_up = Some(stem_up);
                }
                note
            })
            .collect();
        &kneed_notes
    };
    let separated_rests: Vec<Note>;
    // Voices holding only rests do not count as active, yet their rests still meet.
    let notes: &[Note] = if measured_print_active() && tablature.is_none() {
        match separate_coinciding_voice_rests(
            measure,
            voice_idx,
            notes,
            voice_idx.is_multiple_of(2),
        ) {
            Some(shifted) => {
                separated_rests = shifted;
                let earlier_events = prior_voice_events
                    .len()
                    .saturating_sub(separated_rests.len());
                // The later voice's rest stands over (or under) the earlier one's.
                let mut onset = 0.0;
                for (index, note) in separated_rests.iter().enumerate() {
                    let start = onset;
                    if !note.is_grace && !note.is_cue {
                        onset += note.beats();
                    }
                    if note.is_rest
                        && let Some(&(x, ..)) =
                            prior_voice_events[..earlier_events]
                                .iter()
                                .find(|(_, other, at)| {
                                    other.is_rest && !other.hidden && (at - start).abs() < 1e-6
                                })
                    {
                        xs[index] = x;
                    }
                }
                &separated_rests
            }
            None => notes,
        }
    } else {
        notes
    };
    // Slurs need the true ends of ordinary stems as well as beam-attached stems.
    // Grace and cue notes are scaled around their notehead anchor.
    if tablature.is_none() {
        for (index, note) in notes.iter().enumerate() {
            if beam_tips.contains_key(&index)
                || note.is_rest
                || note.hidden
                || note.pitches.is_empty()
                || matches!(
                    note.duration,
                    Duration::Whole | Duration::Breve | Duration::Longa
                )
            {
                continue;
            }
            let stem_up = note.stem_up.unwrap_or(up);
            let (clef_bottom, staff_bottom) =
                note_staff_frame(notes, index, (own_bottoms[index], bottom_y), cross_frames);
            let far_pos = note
                .pitches
                .iter()
                .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, clef_bottom))
                .reduce(|a, b| if stem_up { a.max(b) } else { a.min(b) })
                .unwrap();
            let flag_count = match note.duration {
                Duration::Eighth => 1u8,
                Duration::Sixteenth => 2,
                Duration::ThirtySecond => 3,
                Duration::SixtyFourth => 4,
                Duration::HundredTwentyEighth => 5,
                _ => 0,
            };
            let bottom = staff_bottom + note_placement_offsets_u(note).1 * space;
            let mut tip = unbeamed_stem_tip(far_pos, bottom, space, stem_up, flag_count);
            if note.is_grace || note.is_cue {
                let anchor = note_anchor_y(note, clef_bottom, stem_up, staff_bottom, space, None);
                tip = anchor + GRACE_SCALE * (tip - anchor);
            }
            beam_tip_points.insert((part, staff, measure_idx, voice_idx, index), tip);
        }
    }
    render_measure_voice_notes(
        body,
        &mut VoiceNotesRenderContext {
            part,
            staff,
            measure_idx,
            row_idx,
            voice_idx,
            notes,
            xs: &xs,
            clef,
            own_bottoms: &own_bottoms,
            bottom_y,
            cross_frames,
            space,
            voice_stem_up: up,
            beam_tips: &beam_tips,
            interactive,
            mandatory,
            courtesy,
            opening_accidental_offset,
            tablature,
            tablature_rhythm_display,
            tablature_fret_mark_style,
            note_points,
        },
    )?;
    // Beams follow standard-notation stem tips; a tablature staff shows fret numbers (and, when
    // enabled, its own stems) instead, so pitch-positioned beams would land across the strings.
    if tablature.is_none() {
        body.push_str(&beam_svg);
    }

    render_measure_voice_tuplets(
        body,
        &TupletRenderContext {
            layout,
            part,
            staff,
            measure_idx,
            voice_idx,
            notes,
            xs: &xs,
            voice_stem_up: up,
            own_bottoms: &own_bottoms,
            bottom_y,
            space,
            beam_tips: &beam_tips,
            tablature,
        },
    );
    Ok(())
}

struct VoiceNotesRenderContext<'a> {
    part: usize,
    staff: usize,
    measure_idx: usize,
    row_idx: usize,
    voice_idx: usize,
    notes: &'a [Note],
    xs: &'a [f32],
    clef: &'a Clef,
    own_bottoms: &'a [i32],
    bottom_y: f32,
    cross_frames: &'a HashMap<usize, CrossFrame>,
    space: f32,
    voice_stem_up: bool,
    beam_tips: &'a HashMap<usize, f32>,
    interactive: bool,
    mandatory: &'a HashMap<AccKey, i8>,
    courtesy: &'a HashMap<AccKey, i8>,
    opening_accidental_offset: f32,
    tablature: Option<&'a acorde_core::TablatureConfig>,
    tablature_rhythm_display: TablatureRhythmDisplay,
    tablature_fret_mark_style: acorde_core::TablatureFretMarkStyle,
    note_points: &'a mut NotePoints,
}

fn render_measure_voice_notes(
    body: &mut String,
    context: &mut VoiceNotesRenderContext<'_>,
) -> Result<(), RenderError> {
    let VoiceNotesRenderContext {
        part,
        staff,
        measure_idx,
        row_idx,
        voice_idx,
        notes,
        xs,
        clef,
        own_bottoms,
        bottom_y,
        cross_frames,
        space,
        voice_stem_up,
        beam_tips,
        interactive,
        mandatory,
        courtesy,
        opening_accidental_offset,
        tablature,
        tablature_rhythm_display,
        tablature_fret_mark_style,
        note_points,
    } = context;
    let mut previous_technique: Option<&str> = None;
    for (note_idx, original_note) in notes.iter().enumerate() {
        // A technique text that simply continues from the previous sounding note of this voice
        // (GP "let ring", "P.M." on every beat) is shown once, at its start in the measure.
        let repeats_technique = !original_note.is_rest
            && original_note.technique_text.is_some()
            && original_note.technique_text.as_deref() == previous_technique;
        if !original_note.is_rest {
            previous_technique = original_note.technique_text.as_deref();
        }
        let suppressed;
        let note = if repeats_technique {
            let mut copy = original_note.clone();
            copy.technique_text = None;
            suppressed = copy;
            &suppressed
        } else {
            original_note
        };
        let stem_up = note.stem_up.unwrap_or(*voice_stem_up);
        // A cross-staff note is drawn on the staff it is written across to.
        let (clef_bottom, bottom_y) = note_staff_frame(
            notes,
            note_idx,
            (own_bottoms[note_idx], *bottom_y),
            cross_frames,
        );
        let (clef_bottom, bottom_y) = (&clef_bottom, &bottom_y);
        let point_y = note_anchor_y(note, *clef_bottom, stem_up, *bottom_y, *space, *tablature);
        note_points.insert(
            (*part, *staff, *measure_idx, *voice_idx, note_idx),
            (xs[note_idx], point_y, stem_up, *row_idx),
        );
        render_note(
            body,
            note,
            *part,
            *staff,
            *measure_idx,
            *voice_idx,
            note_idx,
            clef,
            *clef_bottom,
            xs[note_idx],
            *bottom_y,
            *space,
            *voice_stem_up,
            beam_tips.get(&note_idx).copied(),
            *interactive,
            mandatory,
            courtesy,
            if note_idx == 0 {
                *opening_accidental_offset
            } else {
                0.0
            },
            *tablature,
            *tablature_rhythm_display,
            *tablature_fret_mark_style,
        )?;
    }
    Ok(())
}

struct VoicePositionContext<'a> {
    measure: &'a Measure,
    notes: &'a [Note],
    voice_slots: &'a [usize],
    voice_idx: usize,
    total_beats: f64,
    content_x0: f32,
    content_w: f32,
    space: f32,
    clef_gaps: &'a ClefGaps<'a>,
    allow_shared_alignment: bool,
}

/// Stem up for staff positions (0 = bottom line) whose farthest note from the middle line
/// (position 4) lies below it; a tie or the middle line itself stems down.
fn stem_up_for_positions(positions: &[i32]) -> Option<bool> {
    let highest = positions.iter().copied().max()?;
    let lowest = positions.iter().copied().min()?;
    Some(4 - lowest > highest - 4)
}

/// For an isolated chord with equally distant outer notes, compare the next outer pair.
/// This is deliberately separate from a beam's group direction.
fn stem_up_for_chord(positions: &[i32]) -> Option<bool> {
    let mut ordered = positions.to_vec();
    ordered.sort_unstable();
    let (mut low, mut high) = (0, ordered.len().checked_sub(1)?);
    while low < high {
        match (4 - ordered[low]).cmp(&(ordered[high] - 4)) {
            std::cmp::Ordering::Greater => return Some(true),
            std::cmp::Ordering::Less => return Some(false),
            std::cmp::Ordering::Equal => {
                low += 1;
                high -= 1;
            }
        }
    }
    Some(ordered[low] < 4)
}

/// `notes` with each stem left open by the score set by [`stem_up_for_positions`], a beamed
/// group taking one direction from all its notes. Rests, grace, unpitched and cross-staff notes, and
/// groups with an authored stem, are left as they are.
fn auto_stem_directions(
    layout: &LayoutResult,
    (part, staff, measure_idx, voice_idx): (usize, usize, usize, usize),
    notes: &[Note],
    own_bottoms: &[i32],
) -> Vec<Note> {
    let positions = |index: usize| -> Vec<i32> {
        notes[index]
            .pitches
            .iter()
            .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, own_bottoms[index]))
            .collect()
    };
    let open = |note: &Note| {
        note.stem_up.is_none()
            && !note.is_rest
            && !note.is_grace
            && !note.is_unpitched
            && note.cross_staff.is_none()
            && !note.pitches.is_empty()
    };
    let mut directions: Vec<Option<bool>> = (0..notes.len())
        .map(|index| {
            if open(&notes[index]) {
                stem_up_for_chord(&positions(index))
            } else {
                None
            }
        })
        .collect();
    for group in layout.beam_groups.iter().filter(|group| {
        group.part == part
            && group.staff == staff
            && group.measure == measure_idx
            && group.voice == voice_idx
    }) {
        let members: Vec<usize> = group
            .note_indices
            .iter()
            .copied()
            .filter(|&index| index < notes.len() && !notes[index].is_rest)
            .collect();
        if members.is_empty()
            || members
                .iter()
                .any(|&index| notes[index].stem_up.is_none() && !open(&notes[index]))
        {
            continue;
        }
        let authored = members
            .iter()
            .filter_map(|&index| notes[index].stem_up)
            .collect::<Vec<_>>();
        if authored.iter().any(|&up| up != authored[0]) {
            // Explicit mixed directions may describe a cross-staff or kneed beam.
            continue;
        }
        let direction = authored.first().copied().or_else(|| {
            let all: Vec<i32> = members.iter().flat_map(|&index| positions(index)).collect();
            stem_up_for_positions(&all)
        });
        for index in members {
            if open(&notes[index]) {
                directions[index] = direction;
            }
        }
    }
    notes
        .iter()
        .zip(directions)
        .map(|(note, direction)| {
            let mut note = note.clone();
            if let Some(up) = direction {
                note.stem_up = Some(up);
            }
            note
        })
        .collect()
}

/// Display sounding pitches at their written positions under staff-wide ottava lines.
fn ottava_display_shifts(score: &Score) -> HashMap<NoteKey, i32> {
    let mut shifts = HashMap::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for ((measure, voice, note), octaves) in
                acorde_core::staff_ottava_octave_shifts(staff, &score.settings.time_signature)
            {
                shifts.insert(
                    (part_index, staff_index, measure, voice, note),
                    -7 * i32::from(octaves),
                );
            }
        }
    }
    shifts
}

/// Mid-bar clef changes anywhere in a bar's column: each opens a gap of `width` px at its
/// offset (beats), taken from the rhythmic spacing of the whole bar.
struct ClefGaps<'a> {
    offsets: &'a [f64],
    width: f32,
    /// Column-wide (beat, offset px) knots that replace proportional spacing in a bar with
    /// lyrics; empty otherwise.
    knots: &'a [(f64, f32)],
}

impl ClefGaps<'_> {
    /// x of a beat in a bar whose content spans `x0..x0 + w`.
    fn x(&self, x0: f32, w: f32, total_beats: f64, beat: f64) -> f32 {
        if let Some(index) = self.knots.iter().rposition(|knot| knot.0 <= beat + 1e-9) {
            let (left_beat, left_x) = self.knots[index];
            let (right_beat, right_x) = self
                .knots
                .get(index + 1)
                .copied()
                .unwrap_or((total_beats, w));
            let span = right_beat - left_beat;
            let t = if span > 1e-9 {
                ((beat - left_beat) / span) as f32
            } else {
                0.0
            };
            return x0 + left_x + (right_x - left_x) * t.clamp(0.0, 1.0);
        }
        let gaps = self.offsets.len() as f32 * self.width;
        let before = self
            .offsets
            .iter()
            .filter(|&&offset| offset <= beat + 1e-9)
            .count() as f32;
        x0 + (w - gaps) * (beat / total_beats) as f32 + before * self.width
    }
}

/// Beat-to-offset knots for a bar column with lyrics: every onset in any staff gets a column
/// position, each gap between consecutive onsets keeps the lyric clearance its events need, and
/// only room beyond that is shared out by duration. The same knots serve every staff, so
/// simultaneous notes stay aligned. Empty when the bar has no lyrics or clearance cannot fit.
fn lyric_column_knots(
    score: &Score,
    measure_idx: usize,
    total_beats: f64,
    content_w: f32,
    space: f32,
) -> Vec<(f64, f32)> {
    let bars: Vec<&Measure> = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure_idx))
        .collect();
    let has_lyrics = bars
        .iter()
        .flat_map(|bar| bar.voices.iter().flatten())
        .any(|note| !note.hidden && (note.lyric.is_some() || !note.additional_lyrics.is_empty()));
    if !has_lyrics || total_beats <= 0.0 || content_w <= 0.0 {
        return Vec::new();
    }
    // Each voice's non-grace events with onsets.
    let mut events: Vec<Vec<(f64, &Note)>> = Vec::new();
    for bar in &bars {
        for voice in &bar.voices {
            let mut beat = 0.0;
            let mut list = Vec::new();
            for note in voice {
                if !note.is_grace && !note.is_cue {
                    list.push((beat, note));
                    beat += note.beats();
                }
            }
            if !list.is_empty() {
                events.push(list);
            }
        }
    }
    let mut onsets: Vec<f64> = events.iter().flatten().map(|event| event.0).collect();
    onsets.push(0.0);
    onsets.sort_by(f64::total_cmp);
    onsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    onsets.retain(|&onset| onset < total_beats - 1e-9);
    let index_of = |beat: f64| onsets.iter().position(|&onset| (onset - beat).abs() < 1e-9);
    // Clearance needed from each onset to the next (and from the last onset to the bar end).
    let mut needed = vec![0.0_f32; onsets.len()];
    for list in &events {
        for (position, &(beat, note)) in list.iter().enumerate() {
            let Some(from) = index_of(beat) else { continue };
            match list.get(position + 1) {
                Some(&(next_beat, next)) => {
                    let Some(to) = index_of(next_beat) else {
                        continue;
                    };
                    if to <= from {
                        continue;
                    }
                    // Spread the pair's clearance over the onset gaps it spans.
                    let gap = event_pair_clearance_u(note, next) * space;
                    let span: f64 = onsets[to] - onsets[from];
                    for index in from..to {
                        let next_onset = onsets[index + 1];
                        let share = ((next_onset - onsets[index]) / span) as f32;
                        needed[index] = needed[index].max(gap * share);
                    }
                }
                None => {
                    let half = note
                        .lyric
                        .iter()
                        .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
                        .map(|lyric| lyric.text.chars().count() as f32 * LYRIC_CHAR_WIDTH_U / 2.0)
                        .fold(0.25_f32, f32::max);
                    for item in needed.iter_mut().skip(from) {
                        *item = item.max(half * space / (onsets.len() - from) as f32);
                    }
                }
            }
        }
    }
    let rhythmic: Vec<f32> = onsets
        .iter()
        .enumerate()
        .map(|(index, &onset)| {
            let next = onsets.get(index + 1).copied().unwrap_or(total_beats);
            content_w * ((next - onset) / total_beats) as f32
        })
        .collect();
    let wanted: Vec<f32> = rhythmic
        .iter()
        .zip(&needed)
        .map(|(r, n)| r.max(*n))
        .collect();
    let total_needed: f32 = needed.iter().sum();
    let total_wanted: f32 = wanted.iter().sum();
    if total_needed > content_w || needed.iter().zip(&rhythmic).all(|(n, r)| n <= r) {
        // Clearance cannot fit, or proportional spacing already gives every gap its room.
        return Vec::new();
    }
    let gaps: Vec<f32> = if total_wanted <= content_w {
        // Widen the tight gaps and share what is left by duration.
        let total_rhythmic: f32 = rhythmic.iter().sum();
        wanted
            .iter()
            .zip(&rhythmic)
            .map(|(want, r)| want + (content_w - total_wanted) * r / total_rhythmic)
            .collect()
    } else {
        // Keep each gap's clearance and shrink only the room beyond it.
        let keep = (content_w - total_needed) / (total_wanted - total_needed);
        needed
            .iter()
            .zip(&wanted)
            .map(|(need, want)| need + (want - need) * keep)
            .collect()
    };
    let mut x = 0.0;
    onsets
        .iter()
        .zip(&gaps)
        .map(|(&onset, gap)| {
            let knot = (onset, x);
            x += gap;
            knot
        })
        .collect()
}

/// One horizontal plan shared by every staff and voice in a measure. Geometry is
/// expressed in staff spaces here and converted to mm at the layout boundary.
struct MeasuredColumns {
    onsets: Vec<f64>,
    gaps: Vec<acorde_layout::MeasuredSpacing>,
    /// The part of the lead that keeps the notes' ink and other text clear of the
    /// bar's start (forward-repeat dots included).
    ink_lead_u: f32,
    /// The lead a first syllable needs to clear the bar line; it may give up what a
    /// signature or system header before the notes already leaves (see `lead_with_room`).
    lyric_lead_u: f32,
}

impl MeasuredColumns {
    fn spacing(&self) -> acorde_layout::MeasuredSpacing {
        self.spacing_with_room(0.0)
    }

    /// A syllable is set below its staff, so it may reach back under an inline key or
    /// time signature, or under the system's clef and signatures, which stand between
    /// it and the bar line. Warlock's "Sweet Content" (v100 print holdout) changes
    /// meter in many sung bars: paying each first syllable's half width after the new
    /// signature as well as the signature set thirteen systems where Verovio sets twelve.
    fn lead_with_room(&self, room_u: f32) -> f32 {
        self.ink_lead_u.max(self.lyric_lead_u - room_u.max(0.0))
    }

    fn spacing_with_room(&self, room_u: f32) -> acorde_layout::MeasuredSpacing {
        let lead_u = self.lead_with_room(room_u);
        acorde_layout::MeasuredSpacing {
            minimum_mm: lead_u
                + MEASURE_PAD_U
                + self.gaps.iter().map(|g| g.minimum_mm).sum::<f32>(),
            preferred_mm: lead_u
                + MEASURE_PAD_U
                + self.gaps.iter().map(|g| g.preferred_mm).sum::<f32>(),
        }
    }

    fn knots(&self, available_u: f32, space: f32) -> Result<Vec<(f64, f32)>, RenderError> {
        let widths =
            acorde_layout::allocate_measured_widths(&self.gaps, available_u).map_err(|error| {
                RenderError::InvalidOptions {
                    reason: error.to_string(),
                }
            })?;
        let mut x = 0.0;
        Ok(self
            .onsets
            .iter()
            .zip(widths)
            .map(|(&beat, width)| {
                let point = (beat, x * space);
                x += width;
                point
            })
            .collect())
    }
}

fn measured_columns(
    score: &Score,
    measure_idx: usize,
    total_beats: f64,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> MeasuredColumns {
    let bars = score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .filter_map(|s| s.measures.get(measure_idx))
        .collect::<Vec<_>>();
    let mut events = Vec::new();
    let mut lanes = Vec::new();
    let mut text_lead = 0.0_f32;
    let mut lyric_lead = 0.0_f32;
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let Some(bar) = staff.measures.get(measure_idx) else {
                continue;
            };
            let voice_slots: Vec<usize> = bar
                .voices
                .iter()
                .enumerate()
                .filter_map(|(index, voice)| (!voice.is_empty()).then_some(index))
                .collect();
            // Below a staff whose barline does not continue to the next staff, a syllable
            // may cross the bar line: it only has to clear the neighbouring bar's syllables.
            let below = if staff_index + 1 < part.staves.len() {
                Some((part_index, staff_index + 1))
            } else {
                (part_index + 1 < score.parts.len()).then_some((part_index + 1, 0))
            };
            let lyrics_cross_barline = below.is_none_or(|next| {
                !barline_staves_connected(score, (part_index, staff_index), next)
            });
            for (voice_index, voice) in bar.voices.iter().enumerate() {
                let mut lane = Vec::new();
                let mut beat = 0.0;
                let mut grace_width = 0.0;
                let mut last_event = None;
                for (note_index, note) in voice.iter().enumerate() {
                    if note.is_grace {
                        grace_width += CONSECUTIVE_GRACE_CLEARANCE_U + grace_accidental_u(note);
                        continue;
                    }
                    if !note.hidden {
                        let accidental = note
                            .pitches
                            .iter()
                            .enumerate()
                            .filter_map(|(pitch_index, _)| {
                                let key = (
                                    part_index,
                                    staff_index,
                                    measure_idx,
                                    voice_index,
                                    note_index,
                                    pitch_index,
                                );
                                mandatory.get(&key).or_else(|| courtesy.get(&key))
                            })
                            .map(|&alter| glyphs::accidental_width_u(alter) + 0.4)
                            .sum::<f32>();
                        let notation =
                            note_notation_footprint_u(note) - accidental_footprint_u(note);
                        // Accidentals occupy the left side of the anchor. Adding
                        // half their width to the right as well double-counted
                        // that space between successive rhythmic columns.
                        // Rendering may separate concurrent voices around the shared
                        // rhythmic anchor, or apply an authored note offset. Include
                        // that displacement when reserving both bar-edge and
                        // inter-column ink. Use the renderer's first, shared
                        // alignment: voices whose noteheads neither collide nor
                        // carry text share one column, as in conventional engraving.
                        let voice_offset = if voice_slots.len() > 1 {
                            let rank = voice_slots
                                .iter()
                                .position(|&i| i == voice_index)
                                .unwrap_or(0);
                            (rank as f32 - voice_slots.len().saturating_sub(1) as f32 / 2.0)
                                * voice_separation_u(bar, &voice_slots, beat, true)
                        } else {
                            0.0
                        };
                        let authored_offset = note_placement_offsets_u(note).0;
                        let offset = voice_offset + authored_offset;
                        let left = (notation / 2.0 + accidental + grace_width - offset).max(0.0);
                        let right = (notation / 2.0 + offset).max(0.0);
                        let physical_staff = note
                            .cross_staff
                            .as_ref()
                            .map_or(staff_index, |c| c.target_staff);
                        last_event = Some(events.len());
                        // An unbeamed up-stem flag reaches past the notehead to the right.
                        // A rest in the next column on the staff sits at the flag's height:
                        // Siboney's bongo sixteenths (v105 print holdout) touched the
                        // sixteenth rests after them.
                        let flag_right = if !note.is_rest
                            && note.stem_up != Some(false)
                            && note.beam == acorde_core::BeamState::None
                            && matches!(
                                note.duration,
                                Duration::Eighth
                                    | Duration::Sixteenth
                                    | Duration::ThirtySecond
                                    | Duration::SixtyFourth
                                    | Duration::HundredTwentyEighth
                            ) {
                            right + FLAG_REACH_U
                        } else {
                            right
                        };
                        events.push((
                            beat,
                            left,
                            right,
                            part_index,
                            physical_staff,
                            flag_right,
                            note.is_rest,
                        ));
                        // The renderer can switch between shared and separated
                        // voice alignment. Reserve both possible endpoints so
                        // adjacent syllables cannot be pushed onto different lines.
                        let minimum_offset = authored_offset + voice_offset.min(0.0);
                        let maximum_offset = authored_offset + voice_offset.max(0.0);
                        lane.push((beat, note, minimum_offset, maximum_offset, offset));
                        if beat < 1e-9 {
                            let lyric =
                                note_below_lyric_text_u(note).filter(|_| lyrics_cross_barline);
                            let text_width = note_annotation_width_inner_u(note, lyric.is_none());
                            if text_width > 0.0 {
                                text_lead = text_lead.max(text_width / 2.0 - minimum_offset);
                            }
                            if let Some((width, _)) = lyric {
                                // Half a hyphen gap from the bar line; the lead adds 1.0.
                                lyric_lead = lyric_lead.max(
                                    width / 2.0 + LYRIC_HYPHEN_GAP_U / 2.0 - 1.0 - minimum_offset,
                                );
                            }
                        }
                    }
                    grace_width = 0.0;
                    beat += note.beats();
                }
                // Grace notes that end the measure (a turn or nachschlag after the last
                // note) stand before the bar line, after that note: reserve their width
                // on its right side rather than leaving them on top of it.
                if grace_width > 0.0
                    && let Some(index) = last_event
                {
                    let event = &mut events[index];
                    event.2 += grace_width + GRACE_NOTEHEAD_CLEARANCE_U;
                    event.5 = event.5.max(event.2);
                }
                lanes.push((lane, lyrics_cross_barline, part_index, staff_index));
            }
        }
    }
    let mut onsets = events.iter().map(|e| e.0).collect::<Vec<_>>();
    onsets.push(0.0);
    onsets.sort_by(f64::total_cmp);
    onsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    onsets.retain(|beat| *beat < total_beats - 1e-9);
    let mut lefts = vec![0.7_f32; onsets.len()];
    /// Left ink, right ink, right ink with an unbeamed flag, and whether a rest is set there.
    type StaffInkColumns = Vec<Option<(f32, f32, f32, bool)>>;
    let mut staff_columns: std::collections::BTreeMap<(usize, usize), StaffInkColumns> =
        std::collections::BTreeMap::new();
    for (beat, left, right, part, staff, flag_right, rest) in events {
        if let Some(i) = onsets.iter().position(|onset| (*onset - beat).abs() < 1e-9) {
            lefts[i] = lefts[i].max(left);
            let column = &mut staff_columns
                .entry((part, staff))
                .or_insert_with(|| vec![None; onsets.len()])[i];
            *column = Some(
                column.map_or((left, right, flag_right, rest), |(l, r, f, x)| {
                    (l.max(left), r.max(right), f.max(flag_right), x || rest)
                }),
            );
        }
    }
    let mut clef_extra = vec![0.0; onsets.len()];
    for change in bars.iter().flat_map(|bar| &bar.mid_clefs) {
        if let Some(beat) = change.offset.beats()
            && let Some(i) = onsets.iter().position(|onset| *onset >= beat - 1e-9)
        {
            clef_extra[i] = MID_CLEF_GAP_U;
        }
    }
    let repeat_lead = if bars
        .iter()
        .any(|bar| matches!(bar.barline_left, Barline::RepeatStart | Barline::RepeatBoth))
    {
        0.8
    } else {
        0.0
    };
    let ink_lead_u = (lefts.first().copied().unwrap_or(0.7)
        + clef_extra.first().copied().unwrap_or(0.0))
    .max(text_lead)
        + 1.0
        + repeat_lead;
    let lyric_lead_u = lyric_lead + 1.0 + repeat_lead;
    let lead_u = ink_lead_u.max(lyric_lead_u);
    // Interleaved onsets on different staves need rhythmic order, not another full
    // notehead-width gap. Reserve actual neighboring ink on each physical staff
    // across the shared time columns (including cross-staff notes).
    let ink_minimums = |floor: f32, clearance: f32| {
        let mut minimums = vec![floor; onsets.len()];
        for columns in staff_columns.values() {
            let occupied: Vec<_> = columns
                .iter()
                .enumerate()
                .filter_map(|(i, bounds)| bounds.map(|b| (i, b)))
                .collect();
            for (position, &(from, (_, right, flag_right, _))) in occupied.iter().enumerate() {
                // Neighbouring ink on one staff keeps a third of a space of white
                // between it, a common minimum for the shortest notes.
                let (end, needed) = occupied.get(position + 1).map_or(
                    (total_beats, right + 0.15 + clearance),
                    |&(to, (left, _, _, rest))| {
                        let right = if rest { flag_right } else { right };
                        (onsets[to], right + left + clef_extra[to] + clearance)
                    },
                );
                let span = end - onsets[from];
                if span <= 0.0 {
                    continue;
                }
                for i in from..onsets.len() {
                    if onsets[i] >= end - 1e-9 {
                        break;
                    }
                    let next = onsets.get(i + 1).copied().unwrap_or(total_beats).min(end);
                    minimums[i] = minimums[i].max(needed * ((next - onsets[i]) / span) as f32);
                }
            }
        }
        minimums
    };
    let mut minimums = ink_minimums(0.35, 0.35);
    let mut lane_minimums = vec![0.0_f32; onsets.len()];
    // Text in one lyric/annotation lane constrains the distance to the next event
    // in that voice, not the intervening piano notes on another staff.
    for (lane, lyrics_cross_barline, _, _) in &lanes {
        let lyrics_cross_barline = *lyrics_cross_barline;
        for (position, &(beat, note, _, maximum_offset, _)) in lane.iter().enumerate() {
            let Some(from) = onsets.iter().position(|onset| (*onset - beat).abs() < 1e-9) else {
                continue;
            };
            let (end, needed) = match lane.get(position + 1) {
                Some(&(next_beat, next, next_minimum_offset, _, _)) => (
                    next_beat,
                    [true, false]
                        .into_iter()
                        .map(|above| {
                            let needed = measured_lane_gap_u(note, next, above);
                            if needed == 0.0 {
                                0.0
                            } else {
                                needed + maximum_offset - next_minimum_offset
                            }
                        })
                        .fold(0.0_f32, f32::max),
                ),
                None => {
                    let lyric = note_below_lyric_text_u(note).filter(|_| lyrics_cross_barline);
                    let width = note_annotation_width_inner_u(note, lyric.is_none());
                    let mut needed =
                        width / 2.0 + 0.5 + if width > 0.0 { maximum_offset } else { 0.0 };
                    if let Some((width, hyphen)) = lyric {
                        // Half the hyphen or word gap before the bar line, beyond the
                        // measure padding that the column plan adds after the last event.
                        let gap = if hyphen {
                            LYRIC_HYPHEN_GAP_U
                        } else {
                            LYRIC_WORD_GAP_U
                        };
                        needed =
                            needed.max(width / 2.0 + gap / 2.0 - MEASURE_PAD_U + maximum_offset);
                    }
                    (total_beats, needed)
                }
            };
            if end <= beat {
                continue;
            }
            for i in from..onsets.len() {
                if onsets[i] >= end - 1e-9 {
                    break;
                }
                let next = onsets.get(i + 1).copied().unwrap_or(total_beats).min(end);
                lane_minimums[i] =
                    lane_minimums[i].max(needed * ((next - onsets[i]) / (end - beat)) as f32);
            }
        }
    }
    let mut verse_lines: std::collections::BTreeMap<(usize, usize), (Vec<_>, bool)> =
        std::collections::BTreeMap::new();
    for (lane, lyrics_cross_barline, part, staff) in &lanes {
        let line = verse_lines
            .entry((*part, *staff))
            .or_insert_with(|| (Vec::new(), *lyrics_cross_barline));
        line.1 &= *lyrics_cross_barline;
        line.0.extend(
            lane.iter()
                .copied()
                .filter(|&(_, note, _, _, _)| !below_lyrics(note).is_empty()),
        );
    }
    for (lane, lyrics_cross_barline) in verse_lines.values_mut() {
        lane.sort_by(|a, b| a.0.total_cmp(&b.0));
        let lyrics_cross_barline = *lyrics_cross_barline;
        // Each verse below the staff sets its own line, so a syllable only meets the
        // next syllable of its verse, wherever that falls: melisma notes between
        // them share the distance. Pairing the widest syllables of different verses
        // note by note, and holding a syllable's room before the next note even when
        // a melisma follows, spread "Rule, Britannia!" (v69 print holdout, six
        // verses under one melody) over a seventh system and a fourth page. A note
        // with a syllable never shares its column with another voice's note (text
        // rules out shared alignment), so its voice offset is the one it is drawn
        // at, not a range. The verse line is shared by every voice of the staff:
        // a cue note's "un" in verse 3 of Greger's "Min Schatz is en Jäger" (v70)
        // met the next verse-3 syllable of the other voice and was set below the
        // last verse.
        for (position, &(beat, note, _, _, offset)) in lane.iter().enumerate() {
            let Some(from) = onsets.iter().position(|onset| (*onset - beat).abs() < 1e-9) else {
                continue;
            };
            for (verse, lyric) in below_lyrics(note) {
                let width = lyric_width_u(&lyric.text) - LYRIC_WIDTH_PADDING_U;
                let gap = if matches!(lyric.syllabic.as_str(), "begin" | "middle") {
                    LYRIC_HYPHEN_GAP_U
                } else {
                    LYRIC_WORD_GAP_U
                };
                let next = lane.iter().skip(position + 1).find_map(
                    |&(next_beat, next, _, _, next_offset)| {
                        if next_beat <= beat + 1e-9 {
                            return None;
                        }
                        below_lyrics(next)
                            .into_iter()
                            .find(|(v, _)| *v == verse)
                            .map(|(_, l)| (next_beat, l, next_offset))
                    },
                );
                let (end, needed) = match next {
                    Some((next_beat, next_lyric, next_offset)) => (
                        next_beat,
                        (width + lyric_width_u(&next_lyric.text) - LYRIC_WIDTH_PADDING_U) / 2.0
                            + gap
                            + offset
                            - next_offset,
                    ),
                    None if lyrics_cross_barline => (
                        total_beats,
                        width / 2.0 + gap / 2.0 - MEASURE_PAD_U + offset,
                    ),
                    None => (
                        total_beats,
                        (width + LYRIC_WIDTH_PADDING_U) / 2.0 + 0.5 + offset,
                    ),
                };
                if end <= beat {
                    continue;
                }
                for i in from..onsets.len() {
                    if onsets[i] >= end - 1e-9 {
                        break;
                    }
                    let next = onsets.get(i + 1).copied().unwrap_or(total_beats).min(end);
                    lane_minimums[i] =
                        lane_minimums[i].max(needed * ((next - onsets[i]) / (end - beat)) as f32);
                }
            }
        }
    }
    let combine = |ink: Vec<f32>| -> Vec<f32> {
        ink.into_iter()
            .zip(&lane_minimums)
            .map(|(ink, lane)| ink.max(*lane))
            .collect()
    };
    minimums = combine(minimums);
    if let Some(limit) = measured_measure_limit_u() {
        let fixed = lead_u + MEASURE_PAD_U;
        if fixed + minimums.iter().sum::<f32>() > limit {
            // A measure wider than any system (a long run of the shortest notes) is
            // set alone on its system. It first gives up the white between
            // neighbouring ink, then, as a last resort, is compressed to fit.
            minimums = combine(ink_minimums(0.1, 0.0));
            let total = minimums.iter().sum::<f32>();
            if fixed + total > limit && total > 0.0 {
                let scale = ((limit - fixed) / total).clamp(0.0, 1.0);
                for minimum in &mut minimums {
                    *minimum *= scale;
                }
            }
        }
    }
    if bars
        .iter()
        .any(|bar| matches!(bar.barline_right, Barline::RepeatEnd | Barline::RepeatBoth))
        && let Some(last) = minimums.last_mut()
    {
        // Reserve the repeat dots and their clearance before the right boundary.
        *last += 0.8;
    }
    let gaps = onsets
        .iter()
        .enumerate()
        .map(|(i, &beat)| {
            let next = onsets.get(i + 1).copied().unwrap_or(total_beats);
            let minimum = minimums[i];
            acorde_layout::MeasuredSpacing {
                minimum_mm: minimum * MEASURED_LINE_FACTOR.with(std::cell::Cell::get),
                preferred_mm: minimum + 1.5 * ((next - beat).max(0.0) as f32).sqrt(),
            }
        })
        .collect();
    MeasuredColumns {
        onsets,
        gaps,
        ink_lead_u,
        lyric_lead_u,
    }
}

/// The clef a staff changes to at the start of the bar after `measure`, when it
/// differs from the clef in force at the end of `measure`: a system ending at
/// `measure` shows it as a courtesy clef.
fn courtesy_clef_after(staff: &acorde_core::Staff, measure: usize) -> Option<&Clef> {
    let change = staff.measures.get(measure + 1)?.clef.as_ref()?;
    if staff.tablature_at(measure + 1).is_some() || geometry::clef_bottom_line(change).is_err() {
        return None;
    }
    let mut current = &staff.clef;
    for bar in staff.measures.iter().take(measure + 1) {
        if let Some(clef) = &bar.clef {
            current = clef;
        }
        if let Some(mid) = bar.mid_clefs.last() {
            current = &mid.clef;
        }
    }
    (change != current).then_some(change)
}

/// Width (staff spaces) a courtesy clef takes before the last barline of a system
/// ending at `measure`, or zero when no staff changes clef after it.
fn courtesy_clef_reserve_u(score: &Score, measure: usize) -> f32 {
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| courtesy_clef_after(staff, measure))
        .filter_map(|clef| write_clef(&mut String::new(), clef, 0.0, 0.0, 1.0).ok())
        .map(|width| 0.3 + width * 0.75 + 0.3)
        .fold(0.0, f32::max)
}

/// Measured spacing (u) of bar `measure` whose notes follow `room_u` of inline
/// signatures or a system header, under which its first syllable may reach back.
pub(crate) fn measured_measure_spacing_with_room_u(
    score: &Score,
    measure: usize,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    room_u: f32,
) -> acorde_layout::MeasuredSpacing {
    let staff_refs = collect_staff_refs(score);
    let beats = staff_refs
        .iter()
        .map(|s| measure_total_beats(score, s, measure))
        .fold(0.0_f64, f64::max);
    let mut spacing =
        measured_columns(score, measure, beats, mandatory, courtesy).spacing_with_room(room_u);
    let clef = score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .filter_map(|s| s.measures.get(measure))
        .any(|m| m.clef.is_some());
    if clef && measure > 0 {
        // The bar before reserves room for this clef as a courtesy clef, which is
        // only drawn when a system ends there; otherwise this bar's clef uses it.
        // Paying both pushed Holmès's "Sérénade d'hiver", whose bass staff changes
        // clef in every bar, to two bars a system where Verovio sets three (v90).
        let extra = if courtesy_clef_reserve_u(score, measure - 1) > 0.0 {
            0.0
        } else {
            3.0
        };
        spacing.minimum_mm += extra;
        spacing.preferred_mm += extra;
    }
    // Room for a courtesy clef, should a system end here before a clef change.
    let reserve = courtesy_clef_reserve_u(score, measure);
    spacing.minimum_mm += reserve;
    spacing.preferred_mm += reserve;
    // The opening tempo, and any other heading written above the first bar's top
    // staff (a chorale's number and title, as in the v51 Bach chorales), belongs
    // above the system and may span several bars, as in published scores. Other directions
    // still reserve their real width in their own bar.
    // A word direction more than twice as wide as its bar's notes (Liszt's "(La
    // Biondina in Gondoletta) CANZONE del Cavaliere PERUCHINI" over a bar of rests,
    // v53), or in a sung bar wider than them ("Chorus to be sung after each verse"
    // over the first bar of Arne's chorus, v69), runs on over the next four bars,
    // whose own words stack clear of it, so the bar reserves only what those bars'
    // widths cannot hold. Instrumental bars keep the wider threshold: running on
    // there reshuffled the systems of Liszt's piano pieces into more pages.
    const RUN_ON_BARS: usize = 4;
    // Short labels (dynamics words, analysis symbols) keep their own bar.
    const RUN_ON_MIN_TEXT_U: f32 = 20.0;
    let natural_u = spacing.minimum_mm;
    let mut following_u: Option<f32> = None;
    let mut following_width_u = || {
        *following_u.get_or_insert_with(|| {
            let mut total = 0.0_f32;
            for next in measure + 1..=measure + RUN_ON_BARS {
                let open = staff_refs.iter().all(|&(p, s)| {
                    score.parts[p].staves[s]
                        .measures
                        .get(next)
                        .is_some_and(|bar| bar.multi_rest_count.is_none())
                });
                if !open {
                    break;
                }
                let beats = staff_refs
                    .iter()
                    .map(|s| measure_total_beats(score, s, next))
                    .fold(0.0_f64, f64::max);
                total += measured_columns(score, next, beats, mandatory, courtesy)
                    .spacing()
                    .minimum_mm;
            }
            total
        })
    };
    let sung = score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .filter_map(|staff| staff.measures.get(measure))
        .flat_map(|bar| bar.voices.iter().flatten())
        .any(|note| note.lyric.is_some() || !note.additional_lyrics.is_empty());
    let mut direction = 0.0_f32;
    for (index, staff) in score.parts.iter().flat_map(|p| &p.staves).enumerate() {
        let Some(bar) = staff.measures.get(measure) else {
            continue;
        };
        for text in measure_text_entries(bar) {
            if measure == 0
                && ((text.style == TextStyle::Generic
                    && bar.tempo_text.as_deref() == Some(text.text.as_str()))
                    || (index == 0
                        && matches!(text.style, TextStyle::Generic | TextStyle::Expression)
                        && text.placement.as_deref() == Some("above")))
                && text.placement.as_deref() != Some("below")
            {
                continue;
            }
            let mut width = measure_text_width_u(&text.text) * 3.0 + 2.0 * MEASURE_PAD_U;
            if matches!(text.style, TextStyle::Generic | TextStyle::Expression)
                && width > (if sung { 1.0 } else { 2.0 } * natural_u).max(RUN_ON_MIN_TEXT_U)
            {
                width = (width - following_width_u()).max(natural_u);
            }
            direction = direction.max(width);
        }
    }
    spacing.minimum_mm = spacing.minimum_mm.max(direction);
    spacing.preferred_mm = spacing.preferred_mm.max(direction);
    spacing
}

#[cfg(feature = "font-metrics")]
pub(crate) fn measured_print_widths(
    score: &Score,
    layout: &LayoutResult,
    space_mm: f32,
) -> Result<(Vec<acorde_layout::MeasuredSpacing>, Vec<f32>), RenderError> {
    let staff_refs = collect_staff_refs(score);
    validate_inputs(score, layout, &staff_refs)?;
    let mandatory = layout
        .accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let courtesy = layout
        .courtesy_accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let margins = measured_row_start_margins_u(score, &staff_refs, &mandatory, &courtesy);
    let count = staff_refs
        .first()
        .map_or(0, |&(p, s)| score.parts[p].staves[s].measures.len());
    let mut widths = Vec::with_capacity(count);
    let mut headers = Vec::with_capacity(count);
    for measure in 0..count {
        let mut header = 0.0_f32;
        let mut inline = 0.0_f32;
        for &(p, s) in &staff_refs {
            let state = effective_state(score, p, s, measure)?;
            let previous = effective_state(score, p, s, measure.saturating_sub(1))?;
            let draw_time = measure == 0
                || staff_refs
                    .iter()
                    .any(|&(pi, si)| meter_changes_at(score, pi, si, measure));
            let cancellation = cancellation_count(previous.key_fifths, state.key_fifths) as f32
                * key_signature_step_u(0);
            header = header.max(
                header_width_u(
                    &state.clef,
                    state.key_fifths,
                    draw_time.then_some(&state.time_sig),
                    state.time_symbol,
                ) + cancellation,
            );
            let bar = &score.parts[p].staves[s].measures[measure];
            let key_width = if bar.key_sig.is_some() && previous.key_fifths != state.key_fifths {
                cancellation
                    + state.key_fifths.unsigned_abs().min(7) as f32
                        * key_signature_step_u(state.key_fifths.signum())
                    + 0.4
            } else {
                0.0
            };
            let meter_width = if measure > 0 && draw_time {
                time_signature_width_u(&state.time_sig, state.time_symbol) + 0.4
            } else {
                0.0
            };
            inline = inline.max(key_width + meter_width);
        }
        let spacing =
            measured_measure_spacing_with_room_u(score, measure, &mandatory, &courtesy, inline);
        widths.push(acorde_layout::MeasuredSpacing {
            minimum_mm: (spacing.minimum_mm + inline) * space_mm,
            preferred_mm: (spacing.preferred_mm + inline) * space_mm,
        });
        // Opening a system, the bar's first syllable may reach back under the header
        // instead (the renderer gives it that room): the header pays for the saving.
        let opening =
            measured_measure_spacing_with_room_u(score, measure, &mandatory, &courtesy, header);
        let saving = (spacing.minimum_mm - opening.minimum_mm).max(0.0);
        // The shared side margins (brace, overhang) lie in the page margin, as in
        // conventional engraving; only a row-specific indent narrows the system.
        headers.push(((margins.row_start_extra_u(measure) + header - saving) * space_mm).max(0.0));
    }
    Ok((widths, headers))
}

/// Shared left and right system margins (u) that measured print places in the page
/// margin: the staff lines then span exactly the configured content width.
pub(crate) fn measured_side_margins_u(
    score: &Score,
    layout: &LayoutResult,
) -> Result<(f32, f32), RenderError> {
    let staff_refs = collect_staff_refs(score);
    validate_inputs(score, layout, &staff_refs)?;
    let mandatory = layout
        .accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let courtesy = layout
        .courtesy_accidentals
        .iter()
        .map(|a| {
            (
                (
                    a.part,
                    a.staff,
                    a.measure,
                    a.voice,
                    a.note_index,
                    a.pitch_index,
                ),
                a.alter,
            )
        })
        .collect();
    let margins = measured_row_start_margins_u(score, &staff_refs, &mandatory, &courtesy);
    Ok((margins.left_u, margins.right_u))
}

/// Room left in a bar for a small mid-bar clef (u).
const MID_CLEF_GAP_U: f32 = 2.4;
/// Room a rolled chord's wavy line takes left of the chord's accidentals: its offset
/// from the notehead and its half wave.
const ARPEGGIO_CLEARANCE_U: f32 = 0.45 + 0.18;
/// Size of a mid-bar clef relative to the system clef.
const MID_CLEF_SCALE: f32 = 0.75;

/// Offsets (beats) of the mid-bar clef changes on any standard staff in bar `measure_idx`.
fn measure_clef_gap_offsets(score: &Score, measure_idx: usize, total_beats: f64) -> Vec<f64> {
    let mut offsets: Vec<f64> = score
        .parts
        .iter()
        .flat_map(|part| part.staves.iter())
        .filter(|staff| staff.tablature_at(measure_idx).is_none())
        .filter_map(|staff| staff.measures.get(measure_idx))
        .flat_map(|measure| measure.mid_clefs.iter())
        .filter_map(|change| change.offset.beats())
        .filter(|&offset| offset > 0.0 && offset < total_beats)
        .collect();
    offsets.sort_by(f64::total_cmp);
    offsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    offsets
}

fn initial_measure_voice_positions(context: &VoicePositionContext<'_>) -> Vec<f32> {
    let VoicePositionContext {
        measure,
        notes,
        voice_slots,
        voice_idx,
        total_beats,
        content_x0,
        content_w,
        space,
        clef_gaps,
        allow_shared_alignment,
    } = context;
    let mut xs = Vec::with_capacity(notes.len());
    let mut beat_pos = 0.0f64;
    for (note_index, note) in notes.iter().enumerate() {
        let voice_offset = if voice_slots.len() > 1 {
            // A cue note sounding with another voice's chord at this onset (a cue member of
            // that chord) stands in the chord's column rather than beside it.
            let chord_voice = if note.is_cue && !note.is_rest {
                voice_slots.iter().copied().find(|&other| {
                    other != *voice_idx
                        && sounding_note_at(measure, other, beat_pos)
                            .is_some_and(|head| noncolliding_voice_noteheads(note, head))
                })
            } else {
                None
            };
            let voice_rank = voice_slots
                .iter()
                .position(|&index| index == chord_voice.unwrap_or(*voice_idx))
                .unwrap_or(0);
            let separation =
                voice_separation_u(measure, voice_slots, beat_pos, *allow_shared_alignment);
            (voice_rank as f32 - (voice_slots.len().saturating_sub(1) as f32 / 2.0))
                * separation
                * *space
        } else {
            0.0
        };
        let grace_offset = if note.is_grace {
            grace_note_offset(notes, note_index) * *space
        } else {
            0.0
        };
        xs.push(
            clef_gaps.x(*content_x0, *content_w, *total_beats, beat_pos)
                + voice_offset
                + grace_offset,
        );
        beat_pos += note.beats();
    }
    xs
}

struct TupletRenderContext<'a> {
    layout: &'a LayoutResult,
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    notes: &'a [Note],
    xs: &'a [f32],
    voice_stem_up: bool,
    own_bottoms: &'a [i32],
    bottom_y: f32,
    space: f32,
    beam_tips: &'a HashMap<usize, f32>,
    tablature: Option<&'a acorde_core::TablatureConfig>,
}

fn render_measure_voice_tuplets(body: &mut String, context: &TupletRenderContext<'_>) {
    let TupletRenderContext {
        layout,
        part,
        staff,
        measure_idx,
        voice_idx,
        notes,
        xs,
        voice_stem_up,
        own_bottoms,
        bottom_y,
        space,
        beam_tips,
        tablature,
    } = context;
    for group in layout.tuplet_groups.iter().filter(|g| {
        g.part == *part && g.staff == *staff && g.measure == *measure_idx && g.voice == *voice_idx
    }) {
        if group.note_indices.len() < 2 {
            continue;
        }
        let display = group
            .note_indices
            .first()
            .and_then(|&i| notes[i].tuplet_display.as_ref());
        let group_stem_up = display.and_then(|d| d.above).unwrap_or_else(|| {
            group
                .note_indices
                .iter()
                .find_map(|&i| {
                    (!notes[i].is_rest).then(|| notes[i].stem_up.unwrap_or(*voice_stem_up))
                })
                .unwrap_or(*voice_stem_up)
        });
        let beamed_fully = group
            .note_indices
            .iter()
            .all(|&i| !notes[i].is_rest && beam_tips.contains_key(&i));
        let dir = if group_stem_up { -1.0 } else { 1.0 };
        let group_xs: Vec<f32> = group.note_indices.iter().map(|&i| xs[i]).collect();
        let ref_ys: Vec<f32> = group
            .note_indices
            .iter()
            .map(|&i| {
                let notehead_y = note_anchor_y(
                    &notes[i],
                    own_bottoms[i],
                    group_stem_up,
                    *bottom_y,
                    *space,
                    *tablature,
                );
                match beam_tips.get(&i) {
                    Some(&tip) => tip,
                    None if notes[i].is_rest => notehead_y,
                    None => notehead_y + dir * glyphs::DEFAULT_STEM_LEN_U * *space,
                }
            })
            .collect();
        let plan = tuplets::plan_tuplet_with_display(
            &group_xs,
            &ref_ys,
            group.actual_notes,
            group.normal_notes,
            group_stem_up,
            beamed_fully,
            *space,
            display,
        );
        if plan.svg.is_empty() {
            continue;
        }
        if measured_print_active() {
            let [left, right, top, bottom] = plan.bounds;
            let cross_staff = group.note_indices.iter().any(|&i| {
                notes[i]
                    .cross_staff
                    .as_ref()
                    .is_some_and(|c| c.target_staff != *staff)
            });
            let physical_staves = group.note_indices.iter().map(|&i| {
                notes[i]
                    .cross_staff
                    .as_ref()
                    .map_or(*staff, |c| c.target_staff)
            });
            let first_staff = physical_staves.clone().min().unwrap_or(*staff);
            let last_staff = physical_staves.max().unwrap_or(*staff);
            let shift = if group_stem_up {
                (bottom_y - 4.4 * space - bottom).min(0.0)
            } else {
                (bottom_y + 0.4 * space - top).max(0.0)
            };
            let top = top + shift;
            let bottom = bottom + shift;
            let _ = write!(
                body,
                "<g data-print-tuplet=\"true\" data-print-cross-staff=\"{cross_staff}\" data-print-above=\"{group_stem_up}\" data-first-staff=\"{first_staff}\" data-last-staff=\"{last_staff}\" data-part=\"{part}\" data-staff=\"{staff}\" data-measure=\"{measure_idx}\" data-print-left=\"{left}\" data-print-right=\"{right}\" data-print-top=\"{top}\" data-print-bottom=\"{bottom}\" transform=\"translate(0 {shift})\">"
            );
        }
        body.push_str(&plan.svg);
        if measured_print_active() {
            body.push_str("</g>");
        }
    }
}

struct LyricHyphenContext {
    part: usize,
    staff: usize,
    voice_idx: usize,
    start_note_idx: usize,
    end_note_idx: usize,
    start_measure_idx: usize,
    end_measure_idx: usize,
    start_x: f32,
    end_x: f32,
    y: f32,
    space: f32,
}

fn render_lyric_hyphen(body: &mut String, context: &LyricHyphenContext) {
    let LyricHyphenContext {
        part,
        staff,
        voice_idx,
        start_note_idx,
        end_note_idx,
        start_measure_idx,
        end_measure_idx,
        start_x,
        end_x,
        y,
        space,
    } = *context;
    // A short hyphen centred between the two syllables, as engravers set it.
    let gap_start = start_x + 0.7 * space;
    let gap_end = end_x - 0.7 * space;
    if !gap_start.is_finite() || !gap_end.is_finite() || !y.is_finite() || gap_end <= gap_start {
        return;
    }
    let centre = (gap_start + gap_end) / 2.0;
    let half = (0.4 * space).min((gap_end - gap_start) / 2.0);
    let (x1, x2) = (centre - half, centre + half);
    let _ = write!(
        body,
        r#"<line class="acorde-lyric-hyphen" data-start-note-addr="{part}:{staff}:{start_measure_idx}:{voice_idx}:{start_note_idx}" data-end-note-addr="{part}:{staff}:{end_measure_idx}:{voice_idx}:{end_note_idx}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
        f(x1),
        f(y),
        f(x2),
        f(y),
        f(0.1 * space)
    );
}

fn render_cross_measure_lyric_hyphens(
    body: &mut String,
    score: &Score,
    points: &NotePointMap,
    placements: &[acorde_layout::GlyphPlacement],
    space: f32,
) {
    // Hyphens sit on the line where each syllable was finally placed.
    let lyric_ys: HashMap<&str, f32> = placements
        .iter()
        .filter(|placement| placement.resource_key.starts_with("lyric:"))
        .map(|placement| (placement.resource_key.as_str(), placement.y_mm))
        .collect();
    let lyric_y = |key: NoteKey| {
        let (part, staff, measure, voice, note) = key;
        lyric_ys
            .get(format!("lyric:{part}:{staff}:{measure}:{voice}:{note}").as_str())
            .copied()
    };
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        if !matches!(
                            note.lyric.as_ref().map(|lyric| lyric.syllabic.as_str()),
                            Some("begin" | "middle")
                        ) {
                            continue;
                        }
                        let mut next = None;
                        for (next_measure_index, following_measure) in
                            staff.measures.iter().enumerate().skip(measure_index)
                        {
                            let next_voice = &following_measure.voices;
                            let Some(next_notes) = next_voice.get(voice_index) else {
                                continue;
                            };
                            let start = if next_measure_index == measure_index {
                                note_index.saturating_add(1)
                            } else {
                                0
                            };
                            if let Some(next_note_index) =
                                next_notes.iter().enumerate().skip(start).find_map(
                                    |(index, candidate)| (!candidate.is_rest).then_some(index),
                                )
                            {
                                next = Some((next_measure_index, next_note_index));
                                break;
                            }
                        }
                        let Some((next_measure_index, next_note_index)) = next else {
                            continue;
                        };
                        let Some(&(start_x, start_y, _, start_row)) = points.get(&(
                            part_index,
                            staff_index,
                            measure_index,
                            voice_index,
                            note_index,
                        )) else {
                            continue;
                        };
                        let Some(&(end_x, end_y, _, end_row)) = points.get(&(
                            part_index,
                            staff_index,
                            next_measure_index,
                            voice_index,
                            next_note_index,
                        )) else {
                            continue;
                        };
                        if start_row != end_row {
                            continue;
                        }
                        render_lyric_hyphen(
                            body,
                            &LyricHyphenContext {
                                part: part_index,
                                staff: staff_index,
                                voice_idx: voice_index,
                                start_note_idx: note_index,
                                end_note_idx: next_note_index,
                                start_measure_idx: measure_index,
                                end_measure_idx: next_measure_index,
                                start_x,
                                end_x,
                                y: lyric_y((
                                    part_index,
                                    staff_index,
                                    measure_index,
                                    voice_index,
                                    note_index,
                                ))
                                .map(|baseline| baseline - 0.3 * space)
                                .unwrap_or((start_y + end_y) * 0.5 + 4.55 * space),
                                space,
                            },
                        );
                    }
                }
            }
        }
    }
}

/// Draw verse-1 melisma extenders: a baseline rule from just after the syllable to the right
/// edge of the melisma's last notehead, the melisma running on (across bars) until the next
/// note with a lyric or the next rest. A line is drawn only within the syllable's system.
fn render_lyric_extenders(
    body: &mut String,
    score: &Score,
    points: &NotePointMap,
    placements: &[acorde_layout::GlyphPlacement],
    space: f32,
    lyric_char_width_u: f32,
) {
    let lyric_ys: HashMap<&str, f32> = placements
        .iter()
        .filter(|placement| placement.resource_key.starts_with("lyric:"))
        .map(|placement| (placement.resource_key.as_str(), placement.y_mm))
        .collect();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        let Some(lyric) = note.lyric.as_ref().filter(|lyric| lyric.extend) else {
                            continue;
                        };
                        let start_key = (
                            part_index,
                            staff_index,
                            measure_index,
                            voice_index,
                            note_index,
                        );
                        let Some(&(start_x, _, _, row)) = points.get(&start_key) else {
                            continue;
                        };
                        let Some(&baseline) = lyric_ys.get(
                            format!(
                                "lyric:{part_index}:{staff_index}:{measure_index}:{voice_index}:{note_index}"
                            )
                            .as_str(),
                        ) else {
                            continue;
                        };
                        // The last note of the melisma that sits on the same system.
                        let mut end = None;
                        'melisma: for (next_measure, following_measure) in
                            staff.measures.iter().enumerate().skip(measure_index)
                        {
                            let Some(next_voice) = following_measure.voices.get(voice_index) else {
                                break;
                            };
                            let skip = if next_measure == measure_index {
                                note_index + 1
                            } else {
                                0
                            };
                            for (next_index, next) in next_voice.iter().enumerate().skip(skip) {
                                if next.is_rest || next.lyric.is_some() {
                                    break 'melisma;
                                }
                                if next.is_grace {
                                    continue;
                                }
                                match points.get(&(
                                    part_index,
                                    staff_index,
                                    next_measure,
                                    voice_index,
                                    next_index,
                                )) {
                                    Some(&(x, _, _, next_row)) if next_row == row => {
                                        end = Some((next_measure, next_index, x));
                                    }
                                    _ => break 'melisma,
                                }
                            }
                        }
                        let end_x =
                            end.map_or(start_x, |(_, _, x)| x) + glyphs::NOTEHEAD_RX_U * space;
                        let x1 = start_x
                            + lyric_width_with_char_width_u(&lyric.text, lyric_char_width_u)
                                * 0.5
                                * space;
                        if !x1.is_finite() || !end_x.is_finite() || end_x - x1 < 0.5 * space {
                            continue;
                        }
                        let (end_measure, end_note) =
                            end.map_or((measure_index, note_index), |(m, n, _)| (m, n));
                        let _ = write!(
                            body,
                            r#"<line class="acorde-lyric-extender" data-start-note-addr="{part_index}:{staff_index}:{measure_index}:{voice_index}:{note_index}" data-end-note-addr="{part_index}:{staff_index}:{end_measure}:{voice_index}:{end_note}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                            f(x1),
                            f(baseline),
                            f(end_x),
                            f(baseline),
                            f(0.1 * space)
                        );
                    }
                }
            }
        }
    }
}

/// Where a part's other staff sits in this system, for notes written across to it.
pub(crate) struct CrossFrame {
    /// Bottom-line position of the staff's clef at the bar's start.
    bottom_line: i32,
    /// Its clef changes inside the bar: (beat, bottom-line position), in order.
    changes: Vec<(f64, i32)>,
    bottom_y: f32,
}

/// The clef position and staff bottom `notes[index]` is drawn against: its own staff's, or
/// the target staff's (in that staff's clef at the note's beat) for a cross-staff note whose
/// target is shown in this system.
fn note_staff_frame(
    notes: &[Note],
    index: usize,
    own: (i32, f32),
    cross_frames: &HashMap<usize, CrossFrame>,
) -> (i32, f32) {
    let Some(frame) = notes[index]
        .cross_staff
        .as_ref()
        .and_then(|cross| cross_frames.get(&cross.target_staff))
    else {
        return own;
    };
    let mut bottom_line = frame.bottom_line;
    if !frame.changes.is_empty() {
        let beat: f64 = notes[..index].iter().map(Note::beats).sum();
        for &(offset, line) in &frame.changes {
            if offset <= beat + 1e-9 {
                bottom_line = line;
            }
        }
    }
    (bottom_line, frame.bottom_y)
}

/// The least distance, in spaces, between the up-stem and down-stem heads of a kneed
/// beam on one staff that leaves room for the beam and stems between them.
const MIN_ONE_STAFF_KNEE_U: f32 = 3.0;

/// Plan all beam groups for one voice and return both stem tips and SVG fragments.
///
/// Beam membership comes exclusively from `acorde-layout`; keeping this adapter separate from
/// note emission prevents the renderer from accidentally re-inferring rhythmic grouping.
#[allow(clippy::too_many_arguments)]
fn plan_measure_beams(
    layout: &LayoutResult,
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    notes: &[Note],
    xs: &[f32],
    up: bool,
    own_bottoms: &[i32],
    bottom_y: f32,
    cross_frames: &HashMap<usize, CrossFrame>,
    space: f32,
) -> BeamLayout {
    let mut beam_tips = HashMap::new();
    let mut stem_dirs = HashMap::new();
    let mut beam_svg = String::new();
    for group in layout.beam_groups.iter().filter(|g| {
        g.part == part && g.staff == staff && g.measure == measure_idx && g.voice == voice_idx
    }) {
        if group.note_indices.len() < 2 {
            continue; // a lone "beamed" note has nothing to connect to
        }
        let valid_indices: Vec<usize> = group
            .note_indices
            .iter()
            .copied()
            .filter(|&i| {
                i < notes.len() && !notes[i].is_grace && !notes[i].is_cue && !notes[i].hidden
            })
            .collect();
        if valid_indices.len() < 2 {
            continue;
        }
        let group_stem_up = notes[valid_indices[0]].stem_up.unwrap_or(up);
        let durations: Vec<Duration> = valid_indices
            .iter()
            .map(|&i| notes[i].duration.clone())
            .collect();
        let group_xs: Vec<f32> = valid_indices.iter().map(|&i| xs[i]).collect();
        let attach_ys: Vec<f32> = valid_indices
            .iter()
            .map(|&i| {
                let (clef_bottom, bottom_y) =
                    note_staff_frame(notes, i, (own_bottoms[i], bottom_y), cross_frames);
                note_beam_head_y(&notes[i], clef_bottom, group_stem_up, bottom_y, space)
                    + note_placement_offsets_u(&notes[i]).1 * space
            })
            .collect();
        // A group written across two staves (or with authored stems both ways) is a kneed
        // beam: upper-staff notes stem down, lower-staff notes up, to a beam between them.
        let frames: Vec<f32> = valid_indices
            .iter()
            .map(|&i| note_staff_frame(notes, i, (own_bottoms[i], bottom_y), cross_frames).1)
            .collect();
        let top_frame = frames.iter().copied().fold(f32::INFINITY, f32::min);
        let spans_staves = frames.iter().any(|&frame| (frame - top_frame).abs() > 0.5);
        let stem_ups: Vec<bool> = valid_indices
            .iter()
            .zip(&frames)
            .map(|(&i, &frame)| {
                notes[i].stem_up.unwrap_or(if spans_staves {
                    (frame - top_frame).abs() > 0.5
                } else {
                    group_stem_up
                })
            })
            .collect();
        let mut stem_ups = stem_ups;
        let mut kneed = stem_ups.iter().any(|&u| u) && stem_ups.iter().any(|&u| !u);
        if kneed && !spans_staves && measured_print_active() {
            // A knee on one staff needs its up-stem heads well below its down-stem heads;
            // otherwise the beam between them runs through the heads with no stems at all.
            // Such authored directions (an octave line over one note of a pair, say) are
            // drawn as one direction, the first note's.
            let heads: Vec<f32> = valid_indices
                .iter()
                .zip(&stem_ups)
                .map(|(&i, &stem_up)| {
                    let (clef_bottom, bottom_y) =
                        note_staff_frame(notes, i, (own_bottoms[i], bottom_y), cross_frames);
                    note_beam_head_y(&notes[i], clef_bottom, stem_up, bottom_y, space)
                        + note_placement_offsets_u(&notes[i]).1 * space
                })
                .collect();
            let highest_up = heads
                .iter()
                .zip(&stem_ups)
                .filter(|(_, u)| **u)
                .map(|(y, _)| *y)
                .fold(f32::INFINITY, f32::min);
            let lowest_down = heads
                .iter()
                .zip(&stem_ups)
                .filter(|(_, u)| !**u)
                .map(|(y, _)| *y)
                .fold(f32::NEG_INFINITY, f32::max);
            if highest_up - lowest_down < MIN_ONE_STAFF_KNEE_U * space {
                stem_ups = vec![group_stem_up; stem_ups.len()];
                kneed = false;
                for &i in &valid_indices {
                    stem_dirs.insert(i, group_stem_up);
                }
            }
        }
        // Which of the two staves each note is drawn on: 0 for the upper, 1 for the lower.
        let sides: Vec<f32> = frames
            .iter()
            .map(|&frame| {
                if (frame - top_frame).abs() > 0.5 {
                    1.0
                } else {
                    0.0
                }
            })
            .collect();
        // The note that bounds the beam on one stem side, by its attach height.
        let binding = |ys: &[f32], ups: &[bool], up: bool| {
            ys.iter()
                .zip(ups)
                .enumerate()
                .filter(|(_, (_, u))| **u == up)
                .map(|(local, (y, _))| (local, *y))
                .reduce(|a, b| {
                    // Up stems end above the highest head, down stems below the lowest.
                    if (b.1 < a.1) == up { b } else { a }
                })
                .map(|(local, _)| sides[local])
        };
        let (plan, anchor) = if kneed {
            let attach_ys: Vec<f32> = valid_indices
                .iter()
                .zip(&stem_ups)
                .map(|(&i, &stem_up)| {
                    let (clef_bottom, bottom_y) =
                        note_staff_frame(notes, i, (own_bottoms[i], bottom_y), cross_frames);
                    note_beam_head_y(&notes[i], clef_bottom, stem_up, bottom_y, space)
                        + note_placement_offsets_u(&notes[i]).1 * space
                })
                .collect();
            for (&i, &stem_up) in valid_indices.iter().zip(&stem_ups) {
                stem_dirs.insert(i, stem_up);
            }
            // A kneed beam sits midway between the clearance its up and down stems need.
            let anchor = match (
                binding(&attach_ys, &stem_ups, false),
                binding(&attach_ys, &stem_ups, true),
            ) {
                (Some(low), Some(high)) => (low + high) / 2.0,
                (Some(side), None) | (None, Some(side)) => side,
                (None, None) => 0.0,
            };
            (
                beams::plan_kneed_beam_group(
                    &durations,
                    &group_xs,
                    &attach_ys,
                    &stem_ups,
                    space,
                    spans_staves,
                ),
                anchor,
            )
        } else {
            (
                beams::plan_beam_group(&durations, &group_xs, &attach_ys, group_stem_up, space),
                binding(&attach_ys, &stem_ups, group_stem_up).unwrap_or(0.0),
            )
        };
        for (local_i, tip) in plan.tips {
            beam_tips.insert(valid_indices[local_i], tip);
        }
        if spans_staves && measured_print_active() {
            // Measured print sizes the gap between the staves from this beam's ink. The
            // beam moves with the gap by this fraction (0 with the upper staff, 1 with
            // the lower), so the gap can grow until it clears marks on either staff.
            let upper = valid_indices
                .iter()
                .map(|&i| {
                    notes[i]
                        .cross_staff
                        .as_ref()
                        .map_or(staff, |c| c.target_staff)
                })
                .min()
                .unwrap_or(staff);
            beam_svg.push_str(&format!(
                "<g data-print-gap-staff=\"{upper}\" data-print-gap-anchor=\"{anchor}\">{}</g>",
                plan.svg
            ));
        } else {
            beam_svg.push_str(&plan.svg);
        }
    }
    (beam_tips, beam_svg, stem_dirs)
}

/// Stem tips by note index, the beams' SVG, and the stem directions a kneed beam imposes.
type BeamLayout = (HashMap<usize, f32>, String, HashMap<usize, bool>);

// Pick the nearest horizontal gap in the measure, without walking through another
// obstacle after a shift. Return None when this lane has no room.
pub(crate) fn nearest_text_gap(
    x: f32,
    min: f32,
    max: f32,
    mut blocked: Vec<(f32, f32)>,
) -> Option<f32> {
    if min > max {
        return None;
    }
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (left, right) in blocked {
        if let Some(last) = merged.last_mut()
            && left <= last.1
        {
            last.1 = last.1.max(right);
        } else {
            merged.push((left, right));
        }
    }
    let initial = x.clamp(min, max);
    if let Some(&(left, right)) = merged
        .iter()
        .find(|&&(left, right)| initial > left && initial < right)
    {
        let before = (left >= min).then_some(left);
        let after = (right <= max).then_some(right);
        match (before, after) {
            (Some(a), Some(b)) => Some(if initial - a <= b - initial { a } else { b }),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    } else {
        Some(initial)
    }
}

/// Restrict vertical recovery to a score whose complete visible obstacles are known here.
/// More complex notation and print layouts keep the established conservative fallback.
fn simple_above_text_escape(score: &Score, measure: &Measure) -> bool {
    if !score.spanners.is_empty()
        || !score.texts.is_empty()
        || !measure.harp_pedal_diagrams.is_empty()
        || !measure.timed_pedals.is_empty()
        || !measure.mid_clefs.is_empty()
        || measure.measure_repeat.is_some()
        || measure.tempo_ramp_to.is_some()
        || measure.metronome_mark.is_some()
        || measure.texts.iter().any(|text| text.metronome.is_some())
        || measure.volta.is_some()
    {
        return false;
    }
    let entries = measure_text_entries(measure);
    if entries.len() != 1
        || !entries[0]
            .text
            .bytes()
            .all(|b| b == b' ' || b.is_ascii_graphic())
        || entries[0].style != TextStyle::Expression
        || entries[0]
            .placement
            .as_deref()
            .is_some_and(|v| !v.eq_ignore_ascii_case("above"))
    {
        return false;
    }
    measure.voices.iter().flatten().all(|n| {
        !n.is_rest
            && !n.is_unpitched
            && !n.hidden
            && !n.is_grace
            && !n.is_cue
            && !n.grace_slash
            && n.duration == Duration::Quarter
            && n.dot_count == 0
            && n.pitches.len() == 1
            && n.pitches[0].alter == 0
            && n.pitches[0].microtone_cents == 0
            && n.pitch_accidentals.is_empty()
            && n.pitch_parentheses.is_empty()
            && n.beam == acorde_core::BeamState::None
            && n.cross_staff.is_none()
            && n.offset_x.unwrap_or(0.0) == 0.0
            && n.relative_x.unwrap_or(0.0) == 0.0
            && n.offset_y.unwrap_or(0.0) == 0.0
            && n.relative_y.unwrap_or(0.0) == 0.0
            && n.articulations.is_empty()
            && n.dynamic.is_none()
            && n.chord_symbol.is_none()
            && n.lyric.is_none()
            && n.additional_lyrics.is_empty()
            && n.tuplet.is_none()
            && n.tuplet_boundary.is_none()
            && !n.tie_start
            && !n.tie_end
            && n.pitch_tie_starts.is_empty()
            && n.pitch_tie_ends.is_empty()
            && !n.slur_start
            && !n.slur_end
            && n.hairpin_start.is_none()
            && !n.hairpin_end
            && !n.pedal_start
            && !n.pedal_end
            && n.ottava_start.is_none()
            && !n.ottava_end
            && !n.glissando_start
            && !n.glissando_end
            && !n.trill_line_start
            && !n.trill_line_end
            && n.arpeggiate.is_none()
            && n.tremolo_pair.is_none()
            && n.technique_text.is_none()
            && n.fingering.is_none()
            && n.fingerings.is_empty()
            && n.pitch_fingerings.is_empty()
            && n.string_number.is_none()
            && n.guitar_technique.is_none()
            && n.guitar_bend_alter_cents.is_none()
            && n.guitar_bend_curve.is_empty()
    })
}

/// Render measure-level publication and navigation text after note content has been placed.
///
/// Text stacking is separate from note and beam rendering so collision policies can evolve
/// without changing the event-coordinate pipeline.
#[allow(clippy::too_many_arguments)]
fn render_measure_text(
    body: &mut String,
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    measure_beats: f64,
    content_x0: f32,
    x: f32,
    bottom_y: f32,
    width: f32,
    space: f32,
    interactive: bool,
    text_scale: f32,
    note_points: &NotePointMap,
    resolved_annotations: &[acorde_layout::GlyphPlacement],
    neighbor_heads: &[(f32, f32)],
    above_escape: Option<(f32, f32)>,
    slurs: &[SlurCurve],
    expression_below: bool,
) -> Result<bool, RenderError> {
    let mut text_clear = true;
    let mut above_texts = 0usize;
    let mut below_texts = 0usize;
    let entries = measure_text_entries(measure);
    let tempo_owner = tempo_owner_index(measure, &entries);
    let timed_pedal_start = entries
        .len()
        .saturating_sub(pedal_sign_entries(measure).len());
    let mut text_lanes = Vec::with_capacity(entries.len());
    let mut placements = resolved_annotations.to_vec();
    // Words from earlier bars of this row that run on over this one.
    placements.extend(
        measured_print_active()
            .then(|| {
                ROW_RUN_ON_TEXTS.with(|cell| {
                    cell.borrow()
                        .iter()
                        .filter(|(other, _)| *other != measure_idx)
                        .map(|(_, placement)| placement.clone())
                        .collect::<Vec<_>>()
                })
            })
            .into_iter()
            .flatten(),
    );
    let annotation_count = placements.len();
    let mut classes = vec![acorde_layout::GlyphCollisionClass::Critical; annotation_count];
    let mut directions = vec![acorde_layout::GlyphCollisionDirection::Fixed; annotation_count];
    for placement in &mut placements {
        placement.priority = u8::MAX;
    }
    placements.reserve(entries.len());
    classes.reserve(entries.len());
    directions.reserve(entries.len());
    for (text_index, styled) in entries.iter().enumerate() {
        // Older score data may have repeated words without beat positions. Spread those on
        // print pages; positioned words use their authored beat against the final note spacing.
        let same_unpositioned = |other: &StyledText| {
            styled.style == other.style
                && styled.text == other.text
                && styled.placement == other.placement
                && styled.position_beats.is_none()
                && other.position_beats.is_none()
                && styled.offset_x.is_none()
                && styled.relative_x.is_none()
                && other.offset_x.is_none()
                && other.relative_x.is_none()
        };
        let print_group = text_scale > 1.0 && styled.style == TextStyle::Expression;
        let previous_same = print_group
            .then(|| {
                entries[..text_index].iter().position(|other| {
                    same_unpositioned(other)
                        || ((styled.position_beats.is_some() || other.position_beats.is_some())
                            && styled.style == other.style
                            && styled.text == other.text
                            && styled.placement == other.placement)
                })
            })
            .flatten();
        let placement_below = measure_text_below(styled, expression_below);
        let previous_pedal = (text_index >= timed_pedal_start)
            .then(|| {
                (timed_pedal_start..text_index)
                    .find(|&index| entries[index].placement == styled.placement)
            })
            .flatten();
        let previous_figure = (styled.style == TextStyle::FiguredBass)
            .then(|| {
                entries[..text_index]
                    .iter()
                    .position(|other| other.style == TextStyle::FiguredBass)
            })
            .flatten();
        let stack_index =
            if let Some(previous) = previous_pedal.or(previous_same).or(previous_figure) {
                text_lanes[previous]
            } else if placement_below {
                let lane = below_texts;
                below_texts += 1;
                lane
            } else {
                let lane = above_texts;
                above_texts += 1;
                lane
            };
        text_lanes.push(stack_index);
        let default_y = if placement_below {
            bottom_y + (2.8 + stack_index as f32 * 0.95 * text_scale) * space
        } else {
            bottom_y - (6.2 + stack_index as f32 * 0.95 * text_scale) * space
        };
        let offset_y = measure_text_offset_y_tenths(styled);
        let offset_x = styled.offset_x.unwrap_or(0.0) + styled.relative_x.unwrap_or(0.0);
        let tempo_mark = text_metronome_mark(measure, styled, tempo_owner == Some(text_index));
        let prefix = tempo_mark.map_or(styled.text.as_str(), |mark| {
            mark.written
                .as_ref()
                .map_or(styled.text.as_str(), |w| w.before.as_str())
        });
        let base_text_width = print_text_advance(prefix, 0.78 * space * text_scale);
        let text_width = base_text_width
            + tempo_mark.map_or(0.0, |mark| {
                metronome_mark_width(
                    mark,
                    metronome_range_end(measure, mark),
                    0.78 * space * text_scale,
                ) + 0.4 * 0.78 * space * text_scale
            });
        // The grand-staff lane for below-staff words is constrained by both staves.
        // Keep its established clearance placement until beat anchoring can fit that lane.
        let is_timed_pedal = text_index >= timed_pedal_start;
        let end_anchor =
            (is_timed_pedal && measure_beats > 0.0).then_some((measure_beats, x + width - space));
        let beat_x = (is_timed_pedal
            || styled.style == TextStyle::FiguredBass
            || (!placement_below && text_scale > 1.0)
            || measured_print_active())
        .then_some(styled.position_beats)
        .flatten()
        .and_then(|beats| {
            measure_text_beat_x(
                measure,
                part,
                staff,
                measure_idx,
                beats,
                note_points,
                end_anchor,
            )
        });
        let mut text_x = beat_x.unwrap_or(content_x0) + (offset_x as f32 / 10.0) * space;
        if beat_x.is_some() && text_scale > 1.0 {
            text_x = text_x.clamp(
                content_x0,
                (x + width - text_width - 0.5 * space).max(content_x0),
            );
        }
        let row_end_x = ROW_TEXT_END_X.with(std::cell::Cell::get);
        if measured_print_active() && text_x + text_width > row_end_x - 0.5 * space {
            text_x = row_end_x - 0.5 * space - text_width;
        }
        if print_group && styled.position_beats.is_none() {
            let group_size = entries
                .iter()
                .filter(|other| same_unpositioned(other))
                .count();
            if group_size > 1 {
                let ordinal = entries[..text_index]
                    .iter()
                    .filter(|other| same_unpositioned(other))
                    .count();
                let available = (x + width - text_x - text_width - 0.5 * space).max(0.0);
                text_x += ordinal as f32 * available / (group_size + 2) as f32;
            }
        }
        let collision_y = measure_text_collision_y(&MeasureTextCollisionContext {
            measure,
            part,
            staff,
            measure_idx,
            note_points,
            default_y,
            space,
            below: placement_below,
        });
        let mut y = collision_y + (offset_y as f32 / 10.0) * space;
        if text_scale > 1.0 {
            // Source-engraver default-y is only a hint after print reflow. Do
            // not let it pull enlarged text into the staff or note lane.
            y = if placement_below {
                y.max(collision_y)
            } else {
                // Measured print clears this lane against the final ink, so
                // the word starts on the default lane over the staff instead
                // of a fixed lane above a dynamic it may never meet.
                let floor = if measured_print_active() { 6.2 } else { 8.0 };
                y.min(bottom_y - floor * space)
            };
        }
        if placement_below && text_scale > 1.0 {
            let mut note_heads = Vec::new();
            for (voice_index, voice) in measure.voices.iter().enumerate() {
                for (note_index, note) in voice.iter().enumerate() {
                    if note.is_rest || (measured_print_active() && note.cross_staff.is_some()) {
                        continue;
                    }
                    let Some(&(note_x, note_y, stem_up, _)) =
                        note_points.get(&(part, staff, measure_idx, voice_index, note_index))
                    else {
                        continue;
                    };
                    // A down-stem chord anchors its highest head; text below
                    // the staff must clear its lowest head as well.
                    let lowest_head_y = if stem_up {
                        note_y
                    } else {
                        let lowest = note
                            .pitches
                            .iter()
                            .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
                            .min()
                            .unwrap_or(0);
                        let highest = note
                            .pitches
                            .iter()
                            .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
                            .max()
                            .unwrap_or(lowest);
                        note_y + ((highest - lowest) as f32 * 0.5) * space
                    };
                    note_heads.push((note_x, lowest_head_y));
                    if note_x + 0.5 * space >= text_x && note_x - 0.5 * space <= text_x + text_width
                    {
                        y = y.max(lowest_head_y + (0.5 + 0.78 * text_scale) * space + 1.0);
                    }
                }
            }
            // Moving below-staff text farther down may collide with the next
            // staff. When it still touches a chord, move it right within the
            // measure. Sort the anchors to keep this pass deterministic.
            note_heads.sort_unstable_by(|left, right| left.0.total_cmp(&right.0));
            let text_top = y - 0.78 * space * text_scale;
            let text_bottom = y + 0.12 * space * text_scale;
            let right_limit = x + width - text_width - 0.5 * space;
            let original_text_x = text_x;
            for (note_x, note_y) in note_heads {
                let note_clearance = 0.85 * space + 2.0;
                if note_y + note_clearance > text_top
                    && note_y - note_clearance < text_bottom
                    && note_x + note_clearance > text_x
                    && note_x - note_clearance < text_x + text_width
                {
                    let shifted_x = note_x + 1.5 * space;
                    if shifted_x - original_text_x > 3.0 * space {
                        // Keep the authored measure anchor rather than sending
                        // a long direction to the far side of the bar.
                        text_x = original_text_x;
                        break;
                    }
                    if shifted_x <= right_limit {
                        text_x = text_x.max(shifted_x);
                    }
                }
            }
        }
        // The signs of one pedal line keep their written order: a sign stays
        // after the previous sign's ink and before the next sign's beat.
        let pedal_bounds = if is_timed_pedal {
            let same_lane = |index: &usize| entries[*index].placement == styled.placement;
            let after = (timed_pedal_start..text_index)
                .rev()
                .find(same_lane)
                .map(|index| {
                    let placed = &placements[annotation_count + index];
                    placed.x_mm + placed.metrics.width_mm + 0.5 * space
                })
                .unwrap_or(f32::NEG_INFINITY);
            let before = (text_index + 1..entries.len())
                .find(same_lane)
                .and_then(|index| entries[index].position_beats)
                .and_then(|beats| {
                    measure_text_beat_x(
                        measure,
                        part,
                        staff,
                        measure_idx,
                        beats,
                        note_points,
                        end_anchor,
                    )
                })
                .map_or(f32::INFINITY, |next| next - text_width - 0.5 * space);
            (after, before)
        } else {
            (f32::NEG_INFINITY, f32::INFINITY)
        };
        if pedal_bounds.0 <= pedal_bounds.1 {
            text_x = text_x.clamp(pedal_bounds.0, pedal_bounds.1);
        }
        {
            let text_top = y - 0.78 * space * text_scale;
            let text_bottom = y + 0.12 * space * text_scale;
            let clearance = 0.85 * space + 2.0;
            let mut blocked: Vec<_> = neighbor_heads
                .iter()
                .filter_map(|&(head_x, head_y)| {
                    (head_y + clearance > text_top && head_y - clearance < text_bottom)
                        .then_some((head_x - clearance - text_width, head_x + clearance))
                })
                .collect();
            for obstacle in resolved_annotations {
                let top = obstacle.y_mm + obstacle.metrics.top_mm;
                let bottom = top + obstacle.metrics.height_mm;
                if bottom > text_top && top < text_bottom {
                    let left = obstacle.x_mm + obstacle.metrics.left_mm;
                    blocked.push((
                        left - text_width - 1.0,
                        left + obstacle.metrics.width_mm + 1.0,
                    ));
                }
            }
            if blocked
                .iter()
                .any(|&(left, right)| text_x > left && text_x < right)
                && let Some(candidate) = nearest_text_gap(
                    text_x,
                    // A pedal sign keeps between its neighbours: moved left past
                    // the release it follows, a press read as coming first (Hensel,
                    // "Nachtwanderer", bar 13: "Ped. Ped. *" for "Ped. * Ped."),
                    // and moved right onto the next sign's beat, a change read as
                    // that note's. Without a lane between them it stays, and the
                    // print pass clears the ink below.
                    if is_timed_pedal {
                        pedal_bounds.0.max(x + 0.5 * space)
                    } else {
                        x + 0.5 * space
                    },
                    if is_timed_pedal {
                        pedal_bounds.1.min(x + width - text_width - 0.5 * space)
                    } else {
                        x + width - text_width - 0.5 * space
                    },
                    blocked,
                )
            {
                text_x = candidate;
            }
        }
        // A slur on the text's side of the staff bows toward it: move the text past the curve.
        for curve in slurs.iter().filter(|curve| curve.3 != placement_below) {
            let Some((curve_top, curve_bottom)) = slur_y_range(curve, text_x, text_x + text_width)
            else {
                continue;
            };
            let text_top = y - 0.78 * space * text_scale;
            let text_bottom = y + 0.12 * space * text_scale;
            if text_bottom + 0.3 * space > curve_top && text_top - 0.3 * space < curve_bottom {
                y = if placement_below {
                    curve_bottom + (0.78 * text_scale + 0.4) * space
                } else {
                    curve_top - (0.12 * text_scale + 0.4) * space
                };
            }
        }
        // Words below a sung staff never sit in the lyric lines, even in a gap
        // between syllables: they read as part of the text. Set them under the
        // last line instead.
        if measured_print_active() && placement_below {
            let lyric_band = resolved_annotations
                .iter()
                .filter(|placement| placement.resource_key.starts_with("lyric:"))
                .map(|placement| {
                    let top = placement.y_mm + placement.metrics.top_mm;
                    (top, top + placement.metrics.height_mm)
                })
                .reduce(|(top, bottom), (other_top, other_bottom)| {
                    (top.min(other_top), bottom.max(other_bottom))
                });
            if let Some((band_top, band_bottom)) = lyric_band {
                let text_top = y - 0.78 * space * text_scale;
                let text_bottom = y + 0.12 * space * text_scale;
                if text_bottom > band_top && text_top < band_bottom {
                    y = band_bottom + (0.78 * text_scale + 0.3) * space;
                }
            }
        }
        let class = match styled.style {
            acorde_core::TextStyle::RehearsalMark => acorde_layout::GlyphCollisionClass::Critical,
            acorde_core::TextStyle::FiguredBass => acorde_layout::GlyphCollisionClass::Spacing,
            _ => acorde_layout::GlyphCollisionClass::Annotation,
        };
        let priority = match styled.style {
            acorde_core::TextStyle::RehearsalMark => 2,
            acorde_core::TextStyle::ChordSymbol => 1,
            _ => 0,
        };
        placements.push({
            let mut value = acorde_layout::GlyphPlacement::default();
            value.resource_key = format!("measure-text:{part}:{staff}:{measure_idx}:{text_index}");
            value.metrics = {
                let mut value = acorde_layout::GlyphMetrics::default();
                value.advance_mm = 0.0;
                value.left_mm = 0.0;
                value.top_mm = -0.78 * space * text_scale;
                value.width_mm = text_width;
                value.height_mm = 0.9 * space * text_scale;
                value
            };
            value.x_mm = text_x;
            value.y_mm = y;
            value.priority = priority;
            value
        });
        classes.push(class);
        directions.push(if placement_below {
            acorde_layout::GlyphCollisionDirection::Down
        } else {
            acorde_layout::GlyphCollisionDirection::Up
        });
    }
    acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        crate::SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .map_err(|_| RenderError::InvalidMeasureTextOffset { field: "collision" })?;

    // Lane resolution can move text vertically into a notehead. Re-evaluate the
    // whole final lane against noteheads and other placed annotations.
    for index in annotation_count..placements.len() {
        let text = &placements[index];
        let top = text.y_mm + text.metrics.top_mm;
        let bottom = top + text.metrics.height_mm;
        let text_width = text.metrics.width_mm;
        let clearance = 0.85 * space + 2.0;
        let mut blocked: Vec<_> = neighbor_heads
            .iter()
            .filter_map(|&(head_x, head_y)| {
                (head_y + clearance > top && head_y - clearance < bottom)
                    .then_some((head_x - clearance - text_width, head_x + clearance))
            })
            .collect();
        for (other_index, other) in placements.iter().enumerate() {
            if index == other_index {
                continue;
            }
            let other_top = other.y_mm + other.metrics.top_mm;
            if other_top + other.metrics.height_mm > top && other_top < bottom {
                let left = other.x_mm + other.metrics.left_mm;
                blocked.push((left - text_width - 1.0, left + other.metrics.width_mm + 1.0));
            }
        }
        if blocked
            .iter()
            .any(|&(left, right)| text.x_mm > left && text.x_mm < right)
        {
            if let Some(candidate) = nearest_text_gap(
                text.x_mm,
                x + 0.5 * space,
                x + width - text_width - 0.5 * space,
                blocked,
            ) {
                placements[index].x_mm = candidate;
            } else if let Some((safe_bottom, canvas_width)) = above_escape {
                let candidate_y = safe_bottom - text.metrics.top_mm - text.metrics.height_mm;
                let top = candidate_y + text.metrics.top_mm;
                // The ordinary collision estimate is an average glyph width. At the canvas edge,
                // budget a full staff space per ASCII character to allow for wider serif glyphs.
                let conservative_width =
                    (entries[index - annotation_count].text.len() as f32 * space * text_scale)
                        .max(text.metrics.width_mm);
                if top >= 0.0
                    && candidate_y <= text.y_mm
                    && text.x_mm >= x + 0.3 * space
                    && text.x_mm + conservative_width <= canvas_width
                {
                    placements[index].y_mm = candidate_y;
                } else {
                    text_clear = false;
                }
            } else {
                text_clear = false;
            }
        }
    }

    if measured_print_active() {
        ROW_RUN_ON_TEXTS.with(|cell| {
            cell.borrow_mut().extend(
                placements[annotation_count..]
                    .iter()
                    .filter(|placement| placement.x_mm + placement.metrics.width_mm > x + width)
                    .map(|placement| (measure_idx, placement.clone())),
            );
        });
    }
    let mut used_figured_groups: Vec<Vec<usize>> =
        vec![Vec::new(); measure.figured_bass_groups.len()];
    for ((text_index, styled), placement) in entries
        .into_iter()
        .enumerate()
        .zip(placements.into_iter().skip(annotation_count))
    {
        let text_x = placement.x_mm;
        let y = placement.y_mm;
        let class = measure_text_class(styled.style);
        let italic = matches!(
            styled.style,
            acorde_core::TextStyle::Expression | acorde_core::TextStyle::Technique
        );
        let attributes = if interactive {
            format!(
                " data-acorde-kind=\"measure-text\" data-part=\"{part}\" data-staff=\"{staff}\" data-measure=\"{measure_idx}\" data-text-index=\"{text_index}\""
            )
        } else {
            String::new()
        };
        let style = if italic { " font-style=\"italic\"" } else { "" };
        let mark = text_metronome_mark(measure, &styled, tempo_owner == Some(text_index));
        let sign = is_navigation_sign(&styled.text);
        let displayed = if sign {
            ""
        } else {
            mark.and_then(|m| m.written.as_ref())
                .map_or(styled.text.as_str(), |w| w.before.as_str())
        };
        // MusicXML rehearsal marks default to a square; an explicit "none"
        // suppresses it. Keep the absent value absent in the score model.
        let shape = styled
            .enclosure
            .as_deref()
            .or_else(|| (styled.style == TextStyle::RehearsalMark).then_some("square"));
        let enclosure = if let Some(shape @ ("rectangle" | "square")) = shape {
            if !measured_print_active() {
                let size = 0.78 * space * text_scale;
                let mut width = print_text_advance(displayed, size) + 0.4 * size;
                let mut height = 1.3 * size;
                let mut left = text_x - 0.2 * size;
                let mut top = y - size;
                if shape == "square" {
                    let side = width.max(height);
                    left -= (side - width) / 2.0;
                    top -= (side - height) / 2.0;
                    width = side;
                    height = side;
                }
                let _ = write!(
                    body,
                    r#"<rect class="acorde-text-enclosure" x="{}" y="{}" width="{}" height="{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                    f(left),
                    f(top),
                    f(width),
                    f(height),
                    f(0.04 * size)
                );
            }
            format!(" data-acorde-enclosure=\"{shape}\"")
        } else {
            String::new()
        };
        let _ = write!(
            body,
            r#"<text class="{class}" x="{x}" y="{y}" text-anchor="start" font-family="serif" font-size="{size}"{style}{attributes}{enclosure}>{text}</text>"#,
            class = class,
            x = f(text_x),
            y = f(y),
            size = f(0.78 * space * text_scale),
            style = style,
            attributes = attributes,
            text = escape_xml(displayed),
        );
        if sign {
            render_navigation_sign(body, &styled.text, text_x, y, 0.78 * space * text_scale);
        }
        if let Some(mark) = mark {
            let size = 0.78 * space * text_scale;
            let text_width = print_text_advance(displayed, size);
            let mark_x = text_x
                + text_width
                + if displayed.is_empty() {
                    0.0
                } else {
                    0.4 * size
                };
            render_metronome_mark(body, measure, mark, mark_x, y, size);
        }
        // Each figure of a group is its own entry; find the unused figure it shows.
        let matching_figure = (styled.style == TextStyle::FiguredBass)
            .then(|| {
                measure
                    .figured_bass_groups
                    .iter()
                    .enumerate()
                    .filter(|(_, group)| {
                        (group.position_beats - styled.position_beats.unwrap_or(0.0)).abs() < 1e-7
                    })
                    .find_map(|(group_index, group)| {
                        group
                            .figures
                            .iter()
                            .enumerate()
                            .find_map(|(figure_index, figure)| {
                                (!used_figured_groups[group_index].contains(&figure_index)
                                    && figured_bass_figures_display_text(std::slice::from_ref(
                                        figure,
                                    ))
                                    .as_deref()
                                        == Some(styled.text.as_str()))
                                .then_some((group_index, figure_index))
                            })
                    })
            })
            .flatten()
            .map(|(group_index, figure_index)| {
                used_figured_groups[group_index].push(figure_index);
                let group = &measure.figured_bass_groups[group_index];
                (group, &group.figures[figure_index])
            });
        let matching_figured_group = matching_figure.map(|(group, _)| group);
        let figured_extends = matching_figure.map_or_else(
            || {
                measure.figured_bass_groups.is_empty()
                    && measure.figured_bass.iter().any(|figure| {
                        figure.extender
                            && figured_bass_figures_display_text(std::slice::from_ref(figure))
                                .as_deref()
                                == Some(styled.text.as_str())
                    })
            },
            |(_, figure)| figure.extender,
        );
        if styled.style == acorde_core::TextStyle::FiguredBass && figured_extends {
            let line_start = text_x
                + styled.text.chars().count() as f32 * 0.42 * space * text_scale
                + 0.25 * space;
            let line_end = matching_figured_group
                .and_then(|group| {
                    group
                        .duration_beats
                        .map(|duration| group.position_beats + duration)
                })
                .and_then(|beat| {
                    measure_text_beat_x(
                        measure,
                        part,
                        staff,
                        measure_idx,
                        beat,
                        note_points,
                        (measure_beats > 0.0).then_some((measure_beats, x + width - space)),
                    )
                })
                .unwrap_or(x + width - MEASURE_PAD_U * space)
                .max(line_start);
            let _ = write!(
                body,
                r#"<line class="acorde-figured-bass-extender" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(line_start),
                f(y - 0.18 * space * text_scale),
                f(line_end),
                f(y - 0.18 * space * text_scale),
                f(0.06 * space)
            );
        }
    }
    if measure.tempo_text.is_none()
        && let Some(mark) = &measure.metronome_mark
    {
        let size = 0.78 * space * text_scale;
        let y = bottom_y - 8.0 * space;
        let before = mark.written.as_ref().map_or("", |w| w.before.as_str());
        let _ = write!(
            body,
            r#"<text class="acorde-measure-text" x="{}" y="{}" font-family="serif" font-size="{}">{}</text>"#,
            f(content_x0),
            f(y),
            f(size),
            escape_xml(before)
        );
        let mark_x = content_x0
            + print_text_advance(before, size)
            + if before.is_empty() { 0.0 } else { 0.4 * size };
        render_metronome_mark(body, measure, mark, mark_x, y, size);
    }
    Ok(text_clear)
}

/// The metronome mark printed with a measure text: its own, or the bar's first mark when
/// the text is the bar's tempo words.
fn text_metronome_mark<'a>(
    measure: &'a Measure,
    styled: &'a StyledText,
    tempo_owner: bool,
) -> Option<&'a acorde_core::MetronomeMark> {
    styled.metronome.as_ref().or_else(|| {
        (tempo_owner
            && styled.style == TextStyle::Generic
            && measure.tempo_text.as_deref() == Some(styled.text.as_str()))
        .then_some(measure.metronome_mark.as_ref())
        .flatten()
    })
}

/// The entry that prints the bar's first metronome mark with its tempo words: the first
/// one. A source that repeats its tempo words (PDMX Debussy, v104) prints the mark once.
fn tempo_owner_index(measure: &Measure, entries: &[StyledText]) -> Option<usize> {
    entries.iter().position(|text| {
        text.style == TextStyle::Generic
            && text.metronome.is_none()
            && measure.tempo_text.as_deref() == Some(text.text.as_str())
    })
}

fn print_text_advance(text: &str, size: f32) -> f32 {
    if measured_print_active() {
        (measure_text_width_u(text) - 0.7) * size / 0.78
    } else {
        text.chars().count() as f32 * (0.46 / 0.78) * size
    }
}

/// The bar's last metronome mark when its first is followed by others of the same beat unit.
/// A gradual change written as successive marks prints as one range, first to last.
pub(crate) fn metronome_range_end<'a>(
    measure: &'a Measure,
    mark: &acorde_core::MetronomeMark,
) -> Option<&'a acorde_core::MetronomeMark> {
    if !measure
        .metronome_mark
        .as_ref()
        .is_some_and(|first| std::ptr::eq(first, mark))
    {
        return None;
    }
    let last = measure
        .texts
        .iter()
        .filter_map(|text| text.metronome.as_ref())
        .next_back()?;
    (last.beat_unit == mark.beat_unit && last.beat_unit_dots == mark.beat_unit_dots).then_some(last)
}

/// The printed tempo number and the words written after it. A decimal written as words
/// after a whole number (".7") completes that number.
fn metronome_value(mark: &acorde_core::MetronomeMark) -> (String, &str) {
    let mut value = mark
        .written
        .as_ref()
        .map_or_else(|| mark.per_minute.to_string(), |w| w.per_minute.clone());
    let mut after = mark.written.as_ref().map_or("", |w| w.after.as_str());
    let mut chars = after.chars();
    if !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit())
        && chars.next() == Some('.')
        && chars.next().is_some_and(|c| c.is_ascii_digit())
    {
        let end = after.find(char::is_whitespace).unwrap_or(after.len());
        value.push_str(&after[..end]);
        after = after[end..].trim_start();
    }
    (value, after)
}

pub(crate) fn metronome_equation(
    mark: &acorde_core::MetronomeMark,
    range_end: Option<&acorde_core::MetronomeMark>,
) -> String {
    let (value, after) = metronome_value(mark);
    let mut equation = if value.is_empty() {
        String::new()
    } else {
        format!("={value}")
    };
    if let Some(end) = range_end {
        let (end_value, _) = metronome_value(end);
        if !value.is_empty() && !end_value.is_empty() && end_value != value {
            equation.push('\u{2013}');
            equation.push_str(&end_value);
        }
    }
    if mark.parentheses {
        equation.push(')');
    }
    if !after.is_empty() {
        if !equation.is_empty() {
            equation.push(' ');
        }
        equation.push_str(after);
    }
    equation
}

fn metronome_mark_width(
    mark: &acorde_core::MetronomeMark,
    range_end: Option<&acorde_core::MetronomeMark>,
    size: f32,
) -> f32 {
    (1.12 + 0.25 * f32::from(mark.beat_unit_dots) + if mark.parentheses { 0.3 } else { 0.0 }) * size
        + print_text_advance(&metronome_equation(mark, range_end), size)
}

/// Draws a metronome mark; a bar's first mark spans to its last (see [`metronome_range_end`]).
fn render_metronome_mark(
    body: &mut String,
    measure: &Measure,
    mark: &acorde_core::MetronomeMark,
    x: f32,
    y: f32,
    size: f32,
) {
    let range_end = metronome_range_end(measure, mark);
    let _ = write!(
        body,
        r#"<g class="acorde-metronome" data-beat-unit="{}" data-bpm="{}" data-print-left="{}" data-print-right="{}" data-print-top="{}" data-print-bottom="{}">"#,
        mark.beat_unit.to_musicxml_type(),
        mark.per_minute,
        f(x),
        f(x + metronome_mark_width(mark, range_end, size)),
        f(y - 1.12 * size),
        f(y + 0.3 * size)
    );
    render_metronome_mark_ink(body, mark, range_end, x, y, size);
    body.push_str("</g>");
}

fn render_metronome_mark_ink(
    body: &mut String,
    mark: &acorde_core::MetronomeMark,
    range_end: Option<&acorde_core::MetronomeMark>,
    x: f32,
    y: f32,
    size: f32,
) {
    let parenthesis_width = if mark.parentheses { 0.3 * size } else { 0.0 };
    if mark.parentheses {
        let _ = write!(
            body,
            r#"<text x="{}" y="{}" font-family="serif" font-size="{}">(</text>"#,
            f(x),
            f(y),
            f(size),
        );
    }
    let head_x = x + parenthesis_width + 0.38 * size;
    let head_y = y - 0.2 * size;
    let open_head = matches!(
        mark.beat_unit,
        acorde_core::Duration::Half | acorde_core::Duration::Whole
    );
    let fill = if open_head { "white" } else { "black" };
    let _ = write!(
        body,
        r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" transform="rotate(-20 {} {})" fill="{}" stroke="black" stroke-width="{}"/>"#,
        f(head_x),
        f(head_y),
        f(0.24 * size),
        f(0.15 * size),
        f(head_x),
        f(head_y),
        fill,
        f(0.07 * size),
    );
    if !matches!(mark.beat_unit, acorde_core::Duration::Whole) {
        let stem_x = head_x + 0.22 * size;
        let stem_top = y - 1.05 * size;
        let _ = write!(
            body,
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
            f(stem_x),
            f(head_y),
            f(stem_x),
            f(stem_top),
            f(0.08 * size),
        );
        if matches!(
            mark.beat_unit,
            acorde_core::Duration::Eighth | acorde_core::Duration::Sixteenth
        ) {
            let _ = write!(
                body,
                r#"<path d="M {} {} Q {} {} {} {}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(stem_x),
                f(stem_top),
                f(stem_x + 0.52 * size),
                f(stem_top + 0.2 * size),
                f(stem_x + 0.34 * size),
                f(stem_top + 0.48 * size),
                f(0.1 * size),
            );
            if matches!(mark.beat_unit, acorde_core::Duration::Sixteenth) {
                let _ = write!(
                    body,
                    r#"<path d="M {} {} Q {} {} {} {}" fill="none" stroke="black" stroke-width="{}"/>"#,
                    f(stem_x),
                    f(stem_top + 0.2 * size),
                    f(stem_x + 0.52 * size),
                    f(stem_top + 0.4 * size),
                    f(stem_x + 0.34 * size),
                    f(stem_top + 0.68 * size),
                    f(0.1 * size),
                );
            }
        }
    }
    for dot in 0..mark.beat_unit_dots {
        let dot_x = x + parenthesis_width + (0.76 + 0.25 * f32::from(dot)) * size;
        let _ = write!(
            body,
            r#"<circle cx="{}" cy="{}" r="{}" fill="black"/>"#,
            f(dot_x),
            f(head_y),
            f(0.055 * size),
        );
    }
    let equation_x = x + parenthesis_width + (1.12 + 0.25 * f32::from(mark.beat_unit_dots)) * size;
    let _ = write!(
        body,
        r#"<text x="{}" y="{}" font-family="serif" font-size="{}">{}</text>"#,
        f(equation_x),
        f(y),
        f(size),
        escape_xml(&metronome_equation(mark, range_end)),
    );
}

/// Anchor a MusicXML direction to the note spacing actually chosen for this row. Interpolating
/// between note onsets keeps the source beat meaningful after print reflow.
pub(crate) fn measure_text_beat_x(
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    beat: f64,
    note_points: &NotePointMap,
    end_anchor: Option<(f64, f32)>,
) -> Option<f32> {
    let mut anchors = Vec::new();
    for (voice_index, voice) in measure.voices.iter().enumerate() {
        let mut cursor = 0.0;
        for (note_index, note) in voice.iter().enumerate() {
            if let Some(&(note_x, _, _, _)) =
                note_points.get(&(part, staff, measure_idx, voice_index, note_index))
            {
                anchors.push((cursor, note_x));
            }
            cursor += note.beats();
        }
    }
    if anchors.is_empty() && measured_print_active() {
        // No note of this staff is drawn in the bar: read the beat on the bar's shared grid.
        anchors = part_beat_grid(part, measure_idx);
    }
    if let Some(anchor) = end_anchor {
        anchors.push(anchor);
    }
    anchors.sort_by(|left, right| left.0.total_cmp(&right.0).then(left.1.total_cmp(&right.1)));
    let first = *anchors.first()?;
    if beat <= first.0 {
        return Some(first.1);
    }
    for pair in anchors.windows(2) {
        let (start_beat, start_x) = pair[0];
        let (end_beat, end_x) = pair[1];
        if beat <= end_beat && end_beat > start_beat {
            let fraction = ((beat - start_beat) / (end_beat - start_beat)) as f32;
            return Some(start_x + fraction * (end_x - start_x));
        }
    }
    anchors.last().map(|anchor| anchor.1)
}

struct MeasureTextCollisionContext<'a> {
    measure: &'a Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    note_points: &'a NotePointMap,
    default_y: f32,
    space: f32,
    below: bool,
}

/// Move measure-level text outside note-attached annotation lanes when its default baseline
/// would overlap them. This is deliberately font-independent; a host with exact font metrics
/// may add more clearance during final publication export.
fn measure_text_collision_y(context: &MeasureTextCollisionContext<'_>) -> f32 {
    let MeasureTextCollisionContext {
        measure,
        part,
        staff,
        measure_idx,
        note_points,
        default_y,
        space,
        below,
    } = context;
    let mut boundary = if *below {
        f32::NEG_INFINITY
    } else {
        f32::INFINITY
    };
    for (voice_idx, voice) in measure.voices.iter().enumerate() {
        for (note_idx, note) in voice.iter().enumerate() {
            if measured_print_active() && note.cross_staff.is_some() {
                continue;
            }
            let Some(&(_, anchor_y, stem_up, _)) =
                note_points.get(&(*part, *staff, *measure_idx, voice_idx, note_idx))
            else {
                continue;
            };
            let (above_extent, below_extent) = note_annotation_lane_extents(note, stem_up);
            if *below {
                if below_extent > 0.0 {
                    boundary = boundary.max(anchor_y + (below_extent + 0.8) * *space);
                }
            } else if above_extent > 0.0 {
                boundary = boundary.min(anchor_y - (above_extent + 0.8) * *space);
            }
        }
    }
    if *below {
        (*default_y).max(boundary)
    } else {
        (*default_y).min(boundary)
    }
}

/// Return the horizontal offset, in staff spaces, for one grace note in a consecutive run.
/// Grace notes are zero-duration events, so their temporal anchor is shared. Reserve the
/// scaled grace head's footprint before the following full-size head, then separate earlier
/// grace heads by their own scaled footprints.
fn grace_note_offset(notes: &[Note], index: usize) -> f32 {
    if !notes.get(index).is_some_and(|note| note.is_grace) {
        return 0.0;
    }
    let run_end = notes[index..]
        .iter()
        .position(|note| !note.is_grace)
        .map_or(notes.len(), |position| index + position);
    // Each later grace of the run stands one grace notehead plus its own written
    // accidental further right.
    let later: f32 = notes[index + 1..run_end]
        .iter()
        .map(|note| CONSECUTIVE_GRACE_CLEARANCE_U + grace_accidental_u(note))
        .sum();
    -(GRACE_NOTEHEAD_CLEARANCE_U + later)
}

/// Width of the accidentals written on a grace note, which stand left of its small
/// notehead between it and the previous grace.
fn grace_accidental_u(note: &Note) -> f32 {
    if note.is_unpitched {
        return 0.0;
    }
    note.pitches
        .iter()
        .enumerate()
        .filter(|(index, _)| {
            note.accidental_display(*index) != acorde_core::AccidentalDisplay::Auto
        })
        .map(|(_, pitch)| glyphs::accidental_width_u(pitch.alter) * GRACE_SCALE + 0.1)
        .fold(0.0, f32::max)
}

/// Return the minimum center-to-center separation for simultaneous voice events. The base
/// separation preserves the established multi-voice geometry; wider accidentals or annotations
/// expand it only when their conservative footprints would otherwise overlap.
/// The sounding (not grace or cue) note or rest of a voice that starts at `beat`.
fn sounding_note_at(measure: &Measure, voice: usize, beat: f64) -> Option<&Note> {
    let mut position = 0.0;
    for note in measure.voices.get(voice)? {
        if !note.is_grace && !note.is_cue && (position - beat).abs() < 1e-6 {
            return Some(note);
        }
        position += note.beats();
        if position > beat + 1e-6 {
            return None;
        }
    }
    None
}

fn noncolliding_voice_noteheads(left: &Note, right: &Note) -> bool {
    !left.is_rest
        && !right.is_rest
        && !left.pitches.is_empty()
        && !right.pitches.is_empty()
        && left.pitches.iter().all(|pitch| {
            right.pitches.iter().all(|other| {
                (geometry::diatonic_index(&pitch.step, pitch.octave)
                    - geometry::diatonic_index(&other.step, other.octave))
                .abs()
                    >= 2
            })
        })
}

fn shared_print_noteheads(left: &Note, right: &Note) -> bool {
    let filled = |n: &Note| {
        !matches!(
            n.duration,
            Duration::Longa | Duration::Breve | Duration::Whole | Duration::Half
        )
    };
    measured_print_active()
        && !left.hidden
        && !right.hidden
        && !left.is_rest
        && !right.is_rest
        && left.pitches == right.pitches
        && !left.pitches.is_empty()
        && filled(left)
        && filled(right)
        && left.stem_up.zip(right.stem_up).is_some_and(|(a, b)| a != b)
        && left.cross_staff == right.cross_staff
        && left.note_head == right.note_head
        && left.pitch_parentheses == right.pitch_parentheses
}

fn voice_separation_u(
    measure: &Measure,
    voice_slots: &[usize],
    target_beat: f64,
    allow_shared_alignment: bool,
) -> f32 {
    let mut notes = Vec::new();
    for &voice_index in voice_slots {
        let Some(voice) = measure.voices.get(voice_index) else {
            continue;
        };
        let mut beat = 0.0;
        for note in voice {
            // Grace and cue notes have zero duration and precede the sounding
            // event at this onset; they must not stand in for its notehead.
            if !note.is_grace && !note.is_cue && (beat - target_beat).abs() < 1e-6 {
                notes.push(note);
                break;
            }
            beat += note.beats();
        }
    }
    // An invisible rest (a voice's placeholder before its cue notes, as in
    // Greger's "Min Schatz is en Jäger", v70) has no ink for a sung note to clear.
    if notes
        .iter()
        .any(|note| note.lyric.is_some() || !note.additional_lyrics.is_empty())
    {
        notes.retain(|note| !(note.hidden && note.is_rest));
    }
    // A unison two voices share takes one notehead even when one of them carries
    // words: the sung voice's syllables keep their column. Songs write
    // a second voice in unison under the melody (Lang's "Rausche, rausche, froher
    // Bach!", v91); set side by side, the pair widened its bar and drew the
    // unison twice.
    // A slur ending on the shared head would take the other voice's stem side and
    // bow through the words below (Virginia Gabriel's "Only", v65).
    let slurred = |note: &Note| note.slur_start || note.slur_end || note.tie_start || note.tie_end;
    let annotated = notes
        .iter()
        .filter(|note| note_annotation_width_u(note) > 0.0)
        .count();
    if allow_shared_alignment
        && notes.len() >= 2
        && annotated <= 1
        && notes.iter().enumerate().all(|(index, note)| {
            notes.iter().skip(index + 1).all(|other| {
                (shared_print_noteheads(note, other)
                    && (annotated == 0 || !(slurred(note) || slurred(other))))
                    || (annotated == 0 && noncolliding_voice_noteheads(note, other))
            })
        })
    {
        return 0.0;
    }
    // Keep the established geometry for ordinary noteheads. Only events with wider visible
    // content need cross-voice expansion; otherwise the conservative footprint would make every
    // normal two-voice passage wider.
    if !notes.iter().any(|note| {
        note_annotation_width_u(note) > 0.0 || note.pitches.iter().any(|pitch| pitch.alter != 0)
    }) {
        return VOICE_SEPARATION_U;
    }
    notes
        .iter()
        .enumerate()
        .flat_map(|(index, &left)| {
            notes
                .iter()
                .skip(index + 1)
                .map(move |&right| event_pair_clearance_u(left, right))
        })
        .fold(VOICE_SEPARATION_U, f32::max)
}

/// Resolve collisions between an event in the current voice and already-positioned events in
/// earlier voices. Ordinary noteheads retain the historical voice geometry; only an accidental
/// or note-attached annotation activates the wider footprint policy. Shifts are committed as one
/// candidate so a dense measure either keeps its original coordinates or receives the full safe
/// adjustment without a partially shifted voice.
fn resolve_cross_voice_event_spacing(
    notes: &[Note],
    xs: &mut [f32],
    prior_events: &[(f32, &Note, f64)],
    content_x0: f32,
    content_w: f32,
    space: f32,
    allow_shared_alignment: bool,
) {
    if notes.is_empty() || xs.len() != notes.len() || prior_events.is_empty() {
        return;
    }
    let mut candidate = xs.to_vec();
    let mut onset = 0.0;
    for (index, note) in notes.iter().enumerate() {
        let note_onset = onset;
        if !note.is_grace && !note.is_cue {
            onset += note.beats();
        }
        let mut x = candidate[index];
        let wide_current = note_annotation_width_u(note) > 0.0
            || note.pitches.iter().any(|pitch| pitch.alter != 0);
        for &(prior_x, prior_note, prior_onset) in prior_events {
            let simultaneous = (note_onset - prior_onset).abs() < 1e-9;
            let heads_separate = noncolliding_voice_noteheads(note, prior_note);
            // Simultaneous notes with no head collision share a rhythmic column. Their written
            // pitch alterations are not evidence that either needs an extra accidental glyph.
            if allow_shared_alignment
                && simultaneous
                && heads_separate
                && note_annotation_width_u(note) == 0.0
                && note_annotation_width_u(prior_note) == 0.0
            {
                continue;
            }
            let wide_prior = note_annotation_width_u(prior_note) > 0.0
                || prior_note.pitches.iter().any(|pitch| pitch.alter != 0);
            if !wide_current && !wide_prior || prior_x > x {
                continue;
            }
            let minimum_gap = event_pair_clearance_u(prior_note, note);
            x = x.max(prior_x + minimum_gap * space);
        }
        candidate[index] = x;
        for later in candidate.iter_mut().skip(index + 1) {
            *later = (*later).max(x);
        }
    }
    let right_edge = content_x0 + content_w;
    if candidate
        .last()
        .is_some_and(|&last| last <= right_edge - 0.25 * space && last.is_finite())
    {
        xs.copy_from_slice(&candidate);
    }
}

/// Resolve horizontal clearance between adjacent events in one voice. The rhythm-derived
/// positions remain the first choice; only a collision that can be accommodated inside the
/// measure is expanded. This keeps the operation deterministic and avoids partial shifts or
/// viewBox overflow when a measure is intrinsically too dense for the requested width.
fn resolve_adjacent_event_spacing(
    notes: &[Note],
    xs: &mut [f32],
    content_x0: f32,
    content_w: f32,
    space: f32,
) {
    if notes.len() < 2 || xs.len() != notes.len() || !content_w.is_finite() || content_w <= 0.0 {
        return;
    }
    let mut candidate = xs.to_vec();
    for index in 1..notes.len() {
        if notes[index - 1].is_grace || notes[index].is_grace {
            continue;
        }
        let minimum_gap = event_pair_clearance_u(&notes[index - 1], &notes[index]);
        let required_x = candidate[index - 1] + minimum_gap * space;
        if candidate[index] < required_x {
            candidate[index] = required_x;
        }
    }
    // The last event's syllable is centred on it and must stay inside the bar too.
    let last_lyric_half_u = notes.last().map_or(0.0, |note| {
        note.lyric
            .iter()
            .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
            .map(|lyric| lyric.text.chars().count() as f32 * LYRIC_CHAR_WIDTH_U / 2.0)
            .fold(0.0_f32, f32::max)
    });
    let limit = content_x0 + content_w - last_lyric_half_u.max(0.25) * space;
    let (Some(&last), Some(&original_last)) = (candidate.last(), xs.last()) else {
        return;
    };
    if !last.is_finite() {
        return;
    }
    if last <= limit {
        xs.copy_from_slice(&candidate);
        return;
    }
    // Too dense at rhythmic spacing: keep every gap's clearance and shrink only the room some
    // gaps have beyond it (a long note before short ones) so the last event fits.
    let gaps: Vec<(f32, f32)> = (1..notes.len())
        .map(|index| {
            let rhythmic = (xs[index] - xs[index - 1]).max(0.0);
            let needed = if notes[index - 1].is_grace || notes[index].is_grace {
                rhythmic
            } else {
                event_pair_clearance_u(&notes[index - 1], &notes[index]) * space
            };
            (needed, rhythmic.max(needed))
        })
        .collect();
    let needed: f32 = gaps.iter().map(|gap| gap.0).sum();
    let surplus: f32 = gaps.iter().map(|gap| gap.1 - gap.0).sum();
    let available = limit - xs[0];
    if needed <= available && surplus > 0.0 {
        let keep = (available - needed) / surplus;
        let mut x = xs[0];
        for (slot, (needed, wanted)) in xs.iter_mut().skip(1).zip(&gaps) {
            x += needed + (wanted - needed) * keep;
            *slot = x;
        }
        return;
    }
    // Clearance alone overflows: scale every push by the same share, which keeps the events
    // in order and the last one inside the bar.
    if last > original_last && limit > original_last {
        let share = (limit - original_last) / (last - original_last);
        for (x, wanted) in xs.iter_mut().zip(&candidate) {
            *x += (wanted - *x) * share;
        }
    }
}

/// Return the clearance required for two adjacent events after separating annotation lanes.
/// Noteheads and accidentals always participate; text only participates when both annotations
/// occupy the same semantic side of the staff.
fn event_pair_clearance_u(left: &Note, right: &Note) -> f32 {
    // Accidentals sit wholly left of their notehead, so they widen only the gap before
    // their own event; halving the sum of both footprints let a wide accidental (a double
    // flat) run into the previous stem.
    // A rolled chord's wavy line takes room before its own event, like an accidental.
    let right_accidental =
        accidental_footprint_u(right) + if right.arpeggiate.is_some() { 0.8 } else { 0.0 };
    let notation = (note_notation_footprint_u(left) + note_notation_footprint_u(right)) / 2.0
        + 0.18
        + (right_accidental - accidental_footprint_u(left)).max(0.0) / 2.0
        + if right_accidental > 0.0 { 0.2 } else { 0.0 };
    let annotations = [true, false]
        .into_iter()
        .map(|above| {
            (note_annotation_lane_width_u(left, above) + note_annotation_lane_width_u(right, above))
                / 2.0
                + 0.18
        })
        .fold(0.0_f32, f32::max);
    notation.max(annotations)
}

/// Width of noteheads, accidentals, and authored tablature positions, excluding annotations.
fn note_notation_footprint_u(note: &Note) -> f32 {
    let notehead = if note.is_grace {
        0.42
    } else {
        match note.note_head {
            acorde_core::NoteHead::Normal => 2.0 * glyphs::NOTEHEAD_RX_U,
            acorde_core::NoteHead::Diamond => 1.2,
            acorde_core::NoteHead::Triangle
            | acorde_core::NoteHead::Cross
            | acorde_core::NoteHead::Slash => 1.25,
            acorde_core::NoteHead::X => 1.0,
            _ => 1.0,
        }
    };
    let accidental = accidental_footprint_u(note);
    // A second in the chord adds a displaced head column.
    let mut steps: Vec<i32> = note
        .pitches
        .iter()
        .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
        .collect();
    steps.sort_unstable();
    let second = steps.windows(2).any(|pair| pair[1] - pair[0] <= 1);
    let notation_width = notehead + accidental + if second { CHORD_SECOND_SHIFT_U } else { 0.0 };
    let tab_width = if !note.tab_positions.is_empty() {
        note.tab_positions
            .iter()
            .map(|position| tab_fret_metrics(position.fret).advance_units)
            .sum::<f32>()
            + tab_fret_metrics(0).side_gap_units * note.tab_positions.len().saturating_sub(1) as f32
    } else {
        note.tab_position
            .as_ref()
            .map(|position| tab_fret_metrics(position.fret).advance_units)
            .unwrap_or(0.0)
    };
    notation_width.max(tab_width)
}

/// Reserve the horizontal footprint of all visible accidentals in an event.
///
/// Chord accidentals may occupy separate leftward columns when their staff positions
/// collide. Summing their widths with a deterministic inter-column gap is conservative,
/// but prevents a later chord member from being placed over an earlier accidental.
fn accidental_footprint_u(note: &Note) -> f32 {
    if note.is_unpitched {
        return 0.0;
    }
    let widths: Vec<f32> = note
        .pitches
        .iter()
        .enumerate()
        .filter(|(index, pitch)| {
            pitch.alter != 0
                || note.accidental_display(*index) != acorde_core::AccidentalDisplay::Auto
        })
        .map(|(_, pitch)| glyphs::accidental_width_u(pitch.alter) + 0.15)
        .collect();
    widths.iter().sum::<f32>() + 0.25 * widths.len().saturating_sub(1) as f32
}

/// Conservative width for one annotation collision lane. When stem direction is implicit,
/// direction-sensitive annotations are reserved on both sides to avoid a false negative.
/// Gap between neighbouring syllables of one lyric lane in measured print, beyond their
/// half widths: a hyphen needs its own length plus clearance, a word break a word space.
const LYRIC_HYPHEN_GAP_U: f32 = 1.1;
const LYRIC_WORD_GAP_U: f32 = 0.65;

/// Measured-print distance (u) between the anchors of two successive lane events. Syllables
/// are set apart by their glyph widths and a hyphen or word gap; other note-attached text, or
/// text facing a syllable, keeps the padded estimate.
fn measured_lane_gap_u(left: &Note, right: &Note, above: bool) -> f32 {
    fn lyrics(note: &Note, above: bool) -> Vec<&acorde_core::Lyric> {
        note.lyric
            .iter()
            .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
            .filter(|lyric| (lyric.placement_above == Some(true)) == above)
            .collect()
    }
    let text_width = |note: &Note| {
        lyrics(note, above)
            .iter()
            .map(|lyric| lyric_width_u(&lyric.text) - LYRIC_WIDTH_PADDING_U)
            .fold(None, |widest: Option<f32>, width| {
                Some(widest.map_or(width, |w| w.max(width)))
            })
    };
    let (left_other, right_other) = (
        note_annotation_lane_width_inner_u(left, above, false),
        note_annotation_lane_width_inner_u(right, above, false),
    );
    let (left_text, right_text) = (text_width(left), text_width(right));
    let padded = |text: Option<f32>| text.map_or(0.0, |w| w + LYRIC_WIDTH_PADDING_U);
    let mut needed = 0.0_f32;
    if left_other > 0.0 || right_other > 0.0 {
        needed = needed.max((left_other + right_other) / 2.0 + 0.18);
    }
    if left_other > 0.0 && right_text.is_some() {
        needed = needed.max((left_other + padded(right_text)) / 2.0 + 0.18);
    }
    if left_text.is_some() && right_other > 0.0 {
        needed = needed.max((padded(left_text) + right_other) / 2.0 + 0.18);
    }
    // Syllables below the staff are spaced verse by verse in `measured_columns`.
    if above && (left_text.is_some() || right_text.is_some()) {
        let continues = lyrics(left, above)
            .iter()
            .any(|lyric| matches!(lyric.syllabic.as_str(), "begin" | "middle"));
        let gap = if continues {
            LYRIC_HYPHEN_GAP_U
        } else {
            LYRIC_WORD_GAP_U
        };
        needed = needed.max((left_text.unwrap_or(0.0) + right_text.unwrap_or(0.0)) / 2.0 + gap);
    }
    needed
}

fn note_annotation_lane_width_u(note: &Note, above: bool) -> f32 {
    note_annotation_lane_width_inner_u(note, above, true)
}

fn note_annotation_lane_width_inner_u(note: &Note, above: bool, include_lyrics: bool) -> f32 {
    let mut width = 0.0_f32;
    let direction = note.stem_up;
    if note.chord_symbol.is_some()
        && above
        && let Some(chord) = &note.chord_symbol
    {
        width = width.max(annotation_text_width_u(&chord.display_text()));
    }
    if let Some(dynamic) = &note.dynamic {
        reserve_annotation_lane(
            &mut width,
            direction,
            above,
            annotation_text_width_u(dynamic.to_musicxml_str()),
            true,
        );
    }
    if let Some(text) = &note.technique_text {
        reserve_annotation_lane(
            &mut width,
            direction,
            above,
            annotation_text_width_u(text),
            true,
        );
    }
    if let Some(label) = guitar_technique_label(note) {
        // Tab technique labels are rendered above the string staff.
        if note.tab_positions.is_empty() && note.tab_position.is_none() {
            reserve_annotation_lane(
                &mut width,
                direction,
                above,
                annotation_text_width_u(&label),
                true,
            );
        } else if above {
            width = width.max(annotation_text_width_u(&label));
        }
    }
    if note.fingering.is_some() || !note.fingerings.is_empty() {
        let fingering_width = 0.42 * 3.0;
        if note.tab_positions.is_empty() && note.tab_position.is_none() {
            reserve_annotation_lane(&mut width, direction, above, fingering_width, false);
        } else if above {
            width = width.max(fingering_width);
        }
    }
    for lyric in note
        .lyric
        .iter()
        .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
        .filter(|_| include_lyrics)
    {
        if (measured_print_active() && lyric.placement_above == Some(true)) == above {
            width = width.max(lyric_width_u(&lyric.text));
        }
    }
    if note.pitches.iter().any(|pitch| pitch.microtone_cents != 0) && above {
        width = width.max(
            note.pitches
                .iter()
                .filter(|pitch| pitch.microtone_cents != 0)
                .map(|pitch| format!("{:+}c", pitch.microtone_cents).len() as f32 * 0.42)
                .fold(0.0_f32, f32::max),
        );
    }
    if note.visible_articulations().next().is_some() {
        let articulation_width = note_annotation_width_u(note);
        reserve_annotation_lane(&mut width, direction, above, articulation_width, true);
    }
    width
}

fn reserve_annotation_lane(
    width: &mut f32,
    direction: Option<bool>,
    above: bool,
    value: f32,
    naturally_above: bool,
) {
    if direction.is_none() || naturally_above == above {
        *width = (*width).max(value);
    }
}

/// Conservative centered width for note-attached text. This is deliberately font-independent;
/// host typography may still choose a wider font or apply a different shaping policy.
fn note_annotation_width_u(note: &Note) -> f32 {
    note_annotation_width_inner_u(note, true)
}

/// The syllables a note sets below the staff, with their verse numbers.
fn below_lyrics(note: &Note) -> Vec<(u8, &acorde_core::Lyric)> {
    note.lyric
        .iter()
        .map(|lyric| (1, lyric))
        .chain(
            note.additional_lyrics
                .iter()
                .map(|entry| (entry.verse, &entry.lyric)),
        )
        .filter(|(_, lyric)| lyric.placement_above != Some(true))
        .collect()
}

/// Glyph width (u, without padding) of a note's widest syllable set below the staff, and
/// whether that lyric continues to the next syllable with a hyphen.
fn note_below_lyric_text_u(note: &Note) -> Option<(f32, bool)> {
    note.lyric
        .iter()
        .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
        .filter(|lyric| lyric.placement_above != Some(true))
        .map(|lyric| {
            (
                lyric_width_u(&lyric.text) - LYRIC_WIDTH_PADDING_U,
                matches!(lyric.syllabic.as_str(), "begin" | "middle"),
            )
        })
        .reduce(|(w, h), (x, k)| (w.max(x), h || k))
}

fn note_annotation_width_inner_u(note: &Note, include_lyrics: bool) -> f32 {
    let mut width = 0.0_f32;
    if include_lyrics {
        if let Some(lyric) = &note.lyric {
            width = width.max(lyric_width_u(&lyric.text));
        }
        for entry in &note.additional_lyrics {
            width = width.max(lyric_width_u(&entry.lyric.text));
        }
    } else {
        // Lyrics set above the staff keep the padded estimate.
        for lyric in note
            .lyric
            .iter()
            .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
            .filter(|lyric| lyric.placement_above == Some(true))
        {
            width = width.max(lyric_width_u(&lyric.text));
        }
    }
    if let Some(chord) = &note.chord_symbol {
        width = width.max(annotation_text_width_u(&chord.display_text()));
    }
    if let Some(dynamic) = &note.dynamic {
        width = width.max(annotation_text_width_u(dynamic.to_musicxml_str()));
    }
    if let Some(text) = &note.technique_text {
        width = width.max(annotation_text_width_u(text));
    }
    if let Some(label) = guitar_technique_label(note) {
        width = width.max(annotation_text_width_u(&label));
    }
    if note.fingering.is_some() || !note.fingerings.is_empty() {
        width = width.max(0.42 * 3.0);
    }
    for pitch in &note.pitches {
        if pitch.microtone_cents != 0 {
            width = width.max(format!("{:+}c", pitch.microtone_cents).len() as f32 * 0.42);
        }
    }
    for articulation in note.visible_articulations() {
        let text_width = match articulation {
            acorde_core::Articulation::Fermata => Some(7.0),
            acorde_core::Articulation::Trill => Some(2.0),
            acorde_core::Articulation::Mordent => Some(7.0),
            acorde_core::Articulation::InvertedMordent => Some(11.0),
            acorde_core::Articulation::Turn => Some(4.0),
            acorde_core::Articulation::InvertedTurn => Some(8.0),
            acorde_core::Articulation::Shake => Some(5.0),
            acorde_core::Articulation::Tremolo(level) => Some(8.0 + (*level).min(8) as f32 * 0.35),
            _ => None,
        };
        if let Some(text_width) = text_width {
            width = width.max(0.42 * text_width);
        }
    }
    width
}

fn measure_text_class(style: acorde_core::TextStyle) -> &'static str {
    match style {
        acorde_core::TextStyle::Expression => "acorde-measure-text acorde-measure-text-expression",
        acorde_core::TextStyle::Technique => "acorde-measure-text acorde-measure-text-technique",
        acorde_core::TextStyle::Lyrics => "acorde-measure-text acorde-measure-text-lyrics",
        acorde_core::TextStyle::ChordSymbol => {
            "acorde-measure-text acorde-measure-text-chord-symbol"
        }
        acorde_core::TextStyle::FiguredBass => {
            "acorde-measure-text acorde-measure-text-figured-bass"
        }
        acorde_core::TextStyle::RehearsalMark => {
            "acorde-measure-text acorde-measure-text-rehearsal-mark"
        }
        acorde_core::TextStyle::Generic => "acorde-measure-text acorde-measure-text-generic",
        _ => "acorde-measure-text acorde-measure-text-generic",
    }
}

/// The beat at which a note begins within its measure's voice; grace notes take no time.
fn voice_onset(score: &Score, (part, staff, measure, voice, note): NoteKey) -> Option<f64> {
    let notes = score
        .parts
        .get(part)?
        .staves
        .get(staff)?
        .measures
        .get(measure)?
        .voices
        .get(voice)?;
    Some(
        notes
            .get(..note)?
            .iter()
            .filter(|n| !n.is_grace && !n.is_cue)
            .map(Note::beats)
            .sum(),
    )
}

/// A hairpin lasts to the end of its end note. When it starts and ends at one onset (a wedge
/// under a single held note, or into a note another voice holds), draw it to the next onset on
/// that staff row or to the end of the end note's measure instead of as a zero-length tick.
pub(crate) fn hairpin_note_end_x(
    score: &Score,
    points: &NotePointMap,
    measure_lefts: &HashMap<(usize, usize), f32>,
    end: &acorde_core::NoteAddr,
    (x1, x2, row): (f32, f32, usize),
    system_right: f32,
    space: f32,
) -> f32 {
    if x2 - x1 >= 1.5 * space {
        return x2;
    }
    let measure_right = measure_lefts
        .get(&(row, end.measure + 1))
        .copied()
        .unwrap_or(system_right);
    points
        .iter()
        .filter(
            |&(&(part, staff, measure, voice, note), &(x, _, _, point_row))| {
                part == end.part
                && staff == end.staff
                && point_row == row
                && x > x2 + 0.5 * space
                // Another voice's chord set beside the end note's for its seconds shares
                // the end note's onset; the hairpin runs past it (Faisst, "Viel tausend
                // Blümlein", bar 25, drew a tick to the displaced chord).
                && (measure > end.measure
                    || measure == end.measure
                        && match (
                            voice_onset(score, (part, staff, measure, voice, note)),
                            voice_onset(
                                score,
                                (end.part, end.staff, end.measure, end.voice, end.note),
                            ),
                        ) {
                            (Some(at), Some(end_at)) => at > end_at + 1e-6,
                            _ => true,
                        })
            },
        )
        .map(|(_, (x, ..))| *x)
        .fold(measure_right, f32::min)
}

/// Render all resolved spans after note coordinates for every row are known. A span crossing a
/// system is represented by one continuation from its start to the right edge and another from
/// the left edge to its end; this avoids drawing through unrelated systems or silently dropping
/// the notation.
#[allow(clippy::too_many_arguments)]
fn render_all_spans(
    body: &mut String,
    score: &Score,
    layout: &LayoutResult,
    points: &NotePoints,
    beam_tip_points: &NoteTipMap,
    row_tops: &[f32],
    staff_bottoms: &HashMap<(usize, usize, usize), f32>,
    measure_lefts: &HashMap<(usize, usize), f32>,
    row_edges: &[(f32, f32)],
    space: f32,
    interactive: bool,
    resolved_annotation_obstacles: &[acorde_layout::GlyphPlacement],
) {
    let mut lane_offsets = spans::resolve_lane_offsets(
        score,
        layout,
        points,
        beam_tip_points,
        staff_bottoms,
        measure_lefts,
        row_edges,
        space,
        resolved_annotation_obstacles,
    );
    // In measured print a slur stays on the notes it joins: the print pass sets
    // dynamics and text outside the final curves, and the slur clears its own
    // notes' articulations itself (below). A lane escape around every mark tore a
    // short slur off its notes and hung it under the dynamics (Mozart, K. 464/ii,
    // violin 2, bar 1: the slur dropped beneath the "f" and the "p").
    if measured_print_active() {
        lane_offsets.retain(|&(span_index, _), _| {
            !matches!(layout.spans.get(span_index), Some(SpanMark::Slur { .. }))
        });
    }
    render_ties(body, score, points, measure_lefts, row_edges, space);
    // Articulation addresses are read once here, not once per slur.
    let articulation_obstacles = articulation_obstacles(resolved_annotation_obstacles);
    for (span_index, span) in layout.spans.iter().enumerate() {
        let (start, end) = span.endpoints();
        PEDAL_LINE_UNSIGNED.set(
            matches!(span, SpanMark::Pedal { .. })
                && score.spanners.iter().any(|spanner| {
                    spanner.kind == acorde_core::NotationSpannerKind::Pedal
                        && spanner.start == *start
                        && spanner.text.as_deref() == Some("")
                }),
        );
        let (Some(&(x1, y1, up1, row1)), Some(&(x2, y2, up2, row2))) = (
            points.get(&(
                start.part,
                start.staff,
                start.measure,
                start.voice,
                start.note,
            )),
            points.get(&(end.part, end.staff, end.measure, end.voice, end.note)),
        ) else {
            continue;
        };
        let x2 = if matches!(span, SpanMark::Hairpin { .. }) && row1 == row2 {
            hairpin_note_end_x(
                score,
                points,
                measure_lefts,
                end,
                (x1, x2, row2),
                row_edges[row1].1,
                space,
            )
        } else {
            x2
        };
        let span_class = match span {
            SpanMark::Hairpin { .. } => "hairpin",
            SpanMark::Ottava { .. } => "ottava",
            SpanMark::Pedal { .. } => "pedal",
            SpanMark::Slur { .. } => "slur",
            SpanMark::TrillLine { .. } => "trill-line",
            SpanMark::Glissando { .. } => "glissando",
            SpanMark::Harmony { .. } => "harmony",
            _ => "span",
        };
        let slur_above = matches!(span, SpanMark::Slur { .. })
            .then(|| spans::slur_above(score, layout, points, start, end, up1, up2, span_index));
        if interactive {
            let _ = write!(
                body,
                r#"<g class="acorde-span" data-acorde-kind="span" data-acorde-span="{}" data-start-note-addr="{}:{}:{}:{}:{}" data-end-note-addr="{}:{}:{}:{}:{}">"#,
                span_class,
                start.part,
                start.staff,
                start.measure,
                start.voice,
                start.note,
                end.part,
                end.staff,
                end.measure,
                end.voice,
                end.note
            );
        }
        let hairpin_y = |row: usize, left: f32, right: f32, fallback: f32| {
            if matches!(span, SpanMark::Hairpin { .. }) {
                spans::hairpin_baseline(
                    score,
                    layout,
                    span_index,
                    points,
                    beam_tip_points,
                    staff_bottoms,
                    start,
                    row,
                    (left, right),
                    fallback,
                    space,
                )
                .0
            } else if measured_print_active() && spans::is_labelled_span(span) {
                let right = if row == row1 {
                    spans::label_extent_right(span, left, right, space)
                } else {
                    right
                };
                spans::labelled_span_anchor(
                    score,
                    points,
                    beam_tip_points,
                    staff_bottoms,
                    span,
                    row,
                    (left, right),
                    fallback,
                    space,
                )
            } else {
                fallback
            }
        };
        if row1 != row2
            && start.part == end.part
            && row1 < row2
            && let Some(above) = slur_above
        {
            let side = if above { -1.0 } else { 1.0 };
            let select = |a: f32, b: f32| if above { a.min(b) } else { a.max(b) };
            for row in row1..=row2 {
                let offset = lane_offsets
                    .get(&(span_index, row))
                    .copied()
                    .unwrap_or_default();
                let first = row == row1;
                let last = row == row2;
                // A continuation keeps the height it had over its own staff. Moving it by
                // the systems' top difference alone assumes both systems space their
                // staves alike; a condensed system that leaves out other staves does not,
                // and the piece then floated in a gap that grew to clear it on every pass
                // (Nielsen, wind quintet op. 43: a 278 mm system, v109 print holdout).
                let staff_shift = staff_bottoms
                    .get(&(start.part, start.staff, row))
                    .zip(staff_bottoms.get(&(start.part, start.staff, row1)))
                    .map(|(here, there)| here - there);
                let (source_y, source_up, address) = if last {
                    (y2, up2, end)
                } else {
                    (
                        y1 + staff_shift.unwrap_or(row_tops[row] - row_tops[row1]),
                        up1,
                        start,
                    )
                };
                let mut anchor = source_y + offset + side * 0.65 * space;
                if first || last {
                    let key = (
                        address.part,
                        address.staff,
                        address.measure,
                        address.voice,
                        address.note,
                    );
                    if source_up == above
                        && let Some(tip) = beam_tip_points.get(&key)
                    {
                        anchor = select(anchor, tip + offset + side * 0.5 * space);
                    }
                }
                let left = if first {
                    x1 + 0.3 * space
                } else {
                    row_edges[row].0
                };
                // A slur carried over a system break resumes after the new system's
                // clef and key signature, as engravers set it, not across them (a
                // continuation drawn through a tenor clef's "8" in a Schütz motet).
                // The curve keeps its shape from the staff's edge and is cut there,
                // so it never rises higher than before.
                let resume = (!first)
                    .then(|| {
                        layout
                            .rows
                            .get(row)
                            .and_then(|r| r.measure_indices.first())
                            .and_then(|&measure| measure_lefts.get(&(row, measure)))
                            .copied()
                    })
                    .flatten()
                    .filter(|&x| x > left);
                let right = if last {
                    x2 - 0.3 * space
                } else {
                    row_edges[row].1
                };
                if right <= left {
                    continue;
                }
                let baseline_control = anchor + side * 1.8 * space;
                let mut control = baseline_control;
                for (key @ (part, staff, measure, voice, index), (x, y, stem_up, point_row)) in
                    points.in_row(start.part, row)
                {
                    if *part != start.part
                        || *staff < start.staff.min(end.staff)
                        || *staff > start.staff.max(end.staff)
                        || *point_row != row
                    {
                        continue;
                    }
                    let Some(note) = score
                        .parts
                        .get(*part)
                        .and_then(|p| p.staves.get(*staff))
                        .and_then(|s| s.measures.get(*measure))
                        .and_then(|m| m.voices.get(*voice))
                        .and_then(|v| v.get(*index))
                    else {
                        continue;
                    };
                    if note.is_rest || note.hidden {
                        continue;
                    }
                    let stem_x = if *stem_up == above && beam_tip_points.contains_key(key) {
                        x + (if *stem_up { 1.0 } else { -1.0 })
                            * glyphs::NOTEHEAD_RX_U
                            * 0.92
                            * if note.is_grace || note.is_cue {
                                GRACE_SCALE
                            } else {
                                1.0
                            }
                            * space
                    } else {
                        *x
                    };
                    let t = (stem_x - left) / (right - left);
                    if !(t > 0.0 && t < 1.0) {
                        continue;
                    }
                    // The slur's own end notes (and a chord's other notes beside them)
                    // are cleared by its anchor. Within a space of that end, a note a
                    // fraction of a space past the anchor could otherwise demand a
                    // bow of a dozen spaces (Butterworth, "The lads in their
                    // hundreds", bar 7, a continuing slur rose to the voice's lyrics).
                    let margin = space / (right - left);
                    if measured_print_active()
                        && ((first && t < margin) || (last && t > 1.0 - margin))
                    {
                        continue;
                    }
                    let note_limit = y + offset + side * 0.8 * space;
                    let desired = if *stem_up == above {
                        beam_tip_points.get(key).map_or(note_limit, |tip| {
                            select(note_limit, tip + offset + side * 0.6 * space)
                        })
                    } else {
                        note_limit
                    };
                    let remaining = 1.0 - t;
                    let required = (desired - (remaining * remaining + t * t) * anchor)
                        / (2.0 * t * remaining);
                    // Bound near-edge curvature in tightly packed notation as in same-row slurs.
                    control = select(
                        control,
                        if above {
                            // The control may lie above the viewport while the quadratic
                            // itself stays inside it. Leave at least half a space at its apex.
                            required.max((space - anchor).max(baseline_control - 12.0 * space))
                        } else {
                            required.min(baseline_control + 12.0 * space)
                        },
                    );
                }
                if measured_print_active() {
                    write_measured_slur_owner(body, score, points, start, end, row);
                }
                let (start_x, start_y, control_x, control_y) = match resume {
                    // Cut before the apex, the piece keeps its arch; a short slur
                    // cut past it is drawn whole from the resume point instead.
                    Some(x) if x < left + 0.4 * (right - left) => {
                        let t = (x - left) / (right - left);
                        let middle = (left + right) / 2.0;
                        (
                            x,
                            (1.0 - t) * (1.0 - t) * anchor
                                + 2.0 * t * (1.0 - t) * control
                                + t * t * anchor,
                            (1.0 - t) * middle + t * right,
                            (1.0 - t) * control + t * anchor,
                        )
                    }
                    Some(x) if x < right - 0.5 * space => (x, anchor, (x + right) / 2.0, control),
                    _ => (left, anchor, (left + right) / 2.0, control),
                };
                render_slur_ribbon(
                    body, start_x, start_y, control_x, control_y, right, anchor, above, space,
                );
                if measured_print_active() {
                    body.push_str("</g>");
                }
            }
            if interactive {
                body.push_str("</g>");
            }
            continue;
        }
        if row1 != row2 {
            let start_offset = lane_offsets
                .get(&(span_index, row1))
                .copied()
                .unwrap_or_default();
            let end_offset = lane_offsets
                .get(&(span_index, row2))
                .copied()
                .unwrap_or_default();
            // In measured print an ottava continuing on a later system clears
            // the ink of its staff on each system, as within one system, and
            // moves with that staff (Medtner, op. 35 no. 4, bars 115-116: an
            // "8vb" hung from a low note was drawn through the staff below).
            let labelled_staff = (measured_print_active()
                && matches!(span, SpanMark::Ottava { .. }))
            .then(|| spans::labelled_span_staff(score, span))
            .flatten();
            let anchored = |row: usize, left: f32, right: f32, y: f32| {
                if labelled_staff.is_some() {
                    spans::labelled_span_anchor(
                        score,
                        points,
                        beam_tip_points,
                        staff_bottoms,
                        span,
                        row,
                        (left, right),
                        y,
                        space,
                    )
                } else {
                    y
                }
            };
            let start_y1 = anchored(
                row1,
                x1,
                spans::label_extent_right(span, x1, row_edges[row1].1, space),
                y1,
            );
            let end_y2 = anchored(row2, row_edges[row2].0, x2, y2);
            if let Some(staff) = labelled_staff {
                let _ = write!(body, r#"<g data-print-anchor-staff="{staff}">"#);
            }
            render_span_segment(
                body,
                span,
                x1,
                hairpin_y(row1, x1, row_edges[row1].1, start_y1) + start_offset,
                up1,
                slur_above,
                row_edges[row1].1,
                space,
                true,
                (0.0, 1.0 / (row2 - row1 + 1) as f32),
            );
            if labelled_staff.is_some() {
                body.push_str("</g>");
                let _ = write!(
                    body,
                    r#"<g data-print-anchor-staff="{}">"#,
                    labelled_staff.unwrap_or_default()
                );
            }
            render_span_segment(
                body,
                span,
                row_edges[row2].0,
                hairpin_y(row2, row_edges[row2].0, x2, end_y2) + end_offset,
                up2,
                slur_above,
                x2,
                space,
                false,
                ((row2 - row1) as f32 / (row2 - row1 + 1) as f32, 1.0),
            );
            if labelled_staff.is_some() {
                body.push_str("</g>");
            }
            for middle_row in row1.saturating_add(1)..row2 {
                let y = y1 + row_tops[middle_row] - row_tops[row1];
                render_span_segment(
                    body,
                    span,
                    row_edges[middle_row].0,
                    hairpin_y(
                        middle_row,
                        row_edges[middle_row].0,
                        row_edges[middle_row].1,
                        y,
                    ),
                    up1,
                    slur_above,
                    row_edges[middle_row].1,
                    space,
                    false,
                    (
                        (middle_row - row1) as f32 / (row2 - row1 + 1) as f32,
                        (middle_row - row1 + 1) as f32 / (row2 - row1 + 1) as f32,
                    ),
                );
            }
            if interactive {
                body.push_str("</g>");
            }
            continue;
        }
        let offset = lane_offsets
            .get(&(span_index, row1))
            .copied()
            .unwrap_or_default();
        let slur_geometry = slur_above.map(|above| {
            let geometry = |offset: f32| {
                same_row_slur_geometry(
                    score,
                    points,
                    beam_tip_points,
                    (start, end),
                    (x1, y1, up1),
                    (x2, y2, up2),
                    row1,
                    above,
                    offset,
                    space,
                )
            };
            let curve = geometry(offset);
            if measured_print_active() && matches!(span, SpanMark::Slur { .. }) {
                let shift =
                    slur_articulation_shift(&curve, (start, end), &articulation_obstacles, space);
                if shift != 0.0 {
                    return geometry(offset + shift);
                }
            }
            curve
        });
        let measured_slur = measured_print_active() && matches!(span, SpanMark::Slur { .. });
        if measured_slur {
            write_measured_slur_owner(body, score, points, start, end, row1);
        }
        // An ottava above starts over the highest ink it covers on its staff,
        // not a fixed distance from its first note.
        let span_y1 = match span {
            _ if measured_print_active() && spans::is_labelled_span(span) => {
                spans::labelled_span_anchor(
                    score,
                    points,
                    beam_tip_points,
                    staff_bottoms,
                    span,
                    row1,
                    (
                        x1.min(x2),
                        spans::label_extent_right(span, x1.min(x2), x1.max(x2), space),
                    ),
                    (y1 + y2) / 2.0,
                    space,
                )
            }
            SpanMark::Ottava {
                kind: acorde_core::OttavaKind::Va8 | acorde_core::OttavaKind::Ma15,
                ..
            } => {
                let (left, right) = (x1.min(x2), x1.max(x2));
                let top = points
                    .iter()
                    .filter(|((part, staff, ..), (x, _, _, row))| {
                        *part == start.part
                            && *staff == start.staff
                            && *row == row1
                            && *x >= left - 0.5 * space
                            && *x <= right + 0.5 * space
                    })
                    .map(|(_, (_, y, stem_up, _))| {
                        if *stem_up {
                            y - 3.5 * space
                        } else {
                            y - 0.6 * space
                        }
                    })
                    .fold(y1.min(y2), f32::min);
                // The label baseline sits at least 1.2 staff spaces above that
                // ink and 3 above the span's end notes, which keeps it off the
                // staff when those notes lie inside it.
                let baseline = (top - 1.2 * space).min(y1.min(y2) - 3.0 * space);
                baseline + 5.8 * space
            }
            // An ottava below hangs its label under the lowest ink it covers.
            SpanMark::Ottava { .. } => {
                let (left, right) = (x1.min(x2), x1.max(x2));
                let bottom = points
                    .iter()
                    .filter(|((part, staff, ..), (x, _, _, row))| {
                        *part == start.part
                            && *staff == start.staff
                            && *row == row1
                            && *x >= left - 0.5 * space
                            && *x <= right + 0.5 * space
                    })
                    .map(|(_, (_, y, stem_up, _))| {
                        if *stem_up {
                            y + 0.6 * space
                        } else {
                            y + 3.5 * space
                        }
                    })
                    .fold(y1.max(y2), f32::max);
                // The label's cap height is about 1.3 staff spaces; keep its
                // top 1.0 below that ink.
                let baseline = (bottom + 2.3 * space).max(y1.max(y2) + 1.5 * space);
                baseline - 1.5 * space
            }
            _ => y1,
        };
        // Measured print keeps a pedal or ottava with the staff its lane was cleared on.
        let labelled_staff = (measured_print_active() && spans::is_labelled_span(span))
            .then(|| spans::labelled_span_staff(score, span))
            .flatten();
        if let Some(staff) = labelled_staff {
            let _ = write!(body, r#"<g data-print-anchor-staff="{staff}">"#);
        }
        render_same_row_span(
            body,
            span,
            x1,
            hairpin_y(row1, x1, x2, span_y1) + offset,
            up1,
            x2,
            y2 + offset,
            up2,
            space,
            slur_above,
            slur_geometry,
        );
        if labelled_staff.is_some() {
            body.push_str("</g>");
        }
        if measured_slur {
            body.push_str("</g>");
        }
        if interactive {
            body.push_str("</g>");
        }
    }
    // Dashed continuation lines ("cresc. - - -") are typed spanners only: draw them from
    // just after the start note to the end note on its system, below (or above) the notes.
    for span in &layout.typed_spanners {
        if span.kind != acorde_core::NotationSpannerKind::Dashes {
            continue;
        }
        let (Some(&(x1, y1, _, row1)), Some(&(x2, y2, _, row2))) = (
            points.get(&(
                span.start.part,
                span.start.staff,
                span.start.measure,
                span.start.voice,
                span.start.note,
            )),
            points.get(&(
                span.end.part,
                span.end.staff,
                span.end.measure,
                span.end.voice,
                span.end.note,
            )),
        ) else {
            continue;
        };
        let above = span.placement.as_deref() == Some("above");
        // A start note written across to the other staff is drawn there, and the word may
        // stand on either staff; measured print looks for it on the drawn one as well.
        let drawn_staff = measured_print_active()
            .then(|| spans::physical_staff(score, &span.start))
            .flatten()
            .filter(|&staff| staff != span.start.staff);
        for row in row1..=row2 {
            let anchor_y = if row == row1 {
                y1
            } else if row == row2 {
                y2
            } else {
                // Over its own staff, which a condensed system may move (see the slurs).
                y1 + staff_bottoms
                    .get(&(span.start.part, span.start.staff, row))
                    .zip(staff_bottoms.get(&(span.start.part, span.start.staff, row1)))
                    .map_or(row_tops[row] - row_tops[row1], |(here, there)| here - there)
            };
            let y = anchor_y + if above { -3.0 * space } else { 3.0 * space };
            let start_x = if row == row1 {
                x1 + 1.5 * space
            } else {
                row_edges[row].0
            };
            let end_x = if row == row2 {
                x2 + glyphs::NOTEHEAD_RX_U * space
            } else {
                row_edges[row].1
            };
            if end_x - start_x < space {
                continue;
            }
            let _ = write!(
                body,
                r#"<line class="acorde-dashes" data-acorde-span-id="{}" data-part="{}" data-staff="{}"{} data-print-above="{}" data-row="{}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}" stroke-dasharray="{},{}"/>"#,
                escape_xml(&span.id),
                span.start.part,
                span.start.staff,
                drawn_staff.map_or_else(String::new, |staff| format!(
                    r#" data-drawn-staff="{staff}""#
                )),
                above,
                row,
                f(start_x),
                f(y),
                f(end_x),
                f(y),
                f(0.1 * space),
                f(0.5 * space),
                f(0.5 * space)
            );
        }
    }
    if interactive {
        for span in &layout.typed_spanners {
            let kind = match span.kind {
                acorde_core::NotationSpannerKind::Slur => "slur",
                acorde_core::NotationSpannerKind::Glissando => "glissando",
                acorde_core::NotationSpannerKind::TrillLine => "trill-line",
                acorde_core::NotationSpannerKind::Pedal => "pedal",
                acorde_core::NotationSpannerKind::Ottava => "ottava",
                acorde_core::NotationSpannerKind::HairpinCrescendo
                | acorde_core::NotationSpannerKind::HairpinDecrescendo => "hairpin",
                acorde_core::NotationSpannerKind::Dashes => "dashes",
                _ => "spanner",
            };
            let _ = write!(
                body,
                r#"<g class="acorde-span-metadata" data-acorde-kind="span" data-acorde-span-id="{}" data-acorde-span="{}" data-start-note-addr="{}:{}:{}:{}:{}" data-end-note-addr="{}:{}:{}:{}:{}"/>"#,
                escape_xml(&span.id),
                kind,
                span.start.part,
                span.start.staff,
                span.start.measure,
                span.start.voice,
                span.start.note,
                span.end.part,
                span.end.staff,
                span.end.measure,
                span.end.voice,
                span.end.note,
            );
        }
    }
}

/// Allocate deterministic escape lanes for spans sharing a system.  This uses the same
/// class-aware constrained resolver as text and annotation lanes, while keeping each span's
/// endpoint ownership and horizontal geometry unchanged.  A cross-system span receives one
/// independently resolved lane per visible segment.
#[cfg(test)]
fn resolve_span_lane_offsets(
    layout: &LayoutResult,
    points: &NotePointMap,
    width: f32,
    left_margin_u: f32,
    right_margin_u: f32,
    space: f32,
    resolved_annotation_obstacles: &[acorde_layout::GlyphPlacement],
) -> HashMap<(usize, usize), f32> {
    let mut keys = Vec::new();
    let mut original_y = Vec::new();
    let obstacle_count = resolved_annotation_obstacles.len();
    let (mut placements, mut classes, mut directions) =
        collision::fixed_obstacles(resolved_annotation_obstacles);

    for (span_index, span) in layout.spans.iter().enumerate() {
        let (start, end) = span.endpoints();
        let (Some(&(x1, y1, up1, row1)), Some(&(x2, y2, up2, row2))) = (
            points.get(&(
                start.part,
                start.staff,
                start.measure,
                start.voice,
                start.note,
            )),
            points.get(&(end.part, end.staff, end.measure, end.voice, end.note)),
        ) else {
            continue;
        };
        let mut add_segment = |row: usize, left: f32, right: f32, anchor_y: f32, stem_up: bool| {
            let (baseline, above) = span_lane_baseline(span, anchor_y, stem_up, space);
            keys.push((span_index, row));
            original_y.push(baseline);
            placements.push({
                let mut value = acorde_layout::GlyphPlacement::default();
                value.resource_key = format!("span:{span_index}:{row}");
                value.metrics = {
                    let mut value = acorde_layout::GlyphMetrics::default();
                    value.advance_mm = 0.0;
                    value.left_mm = left.min(right);
                    value.top_mm = -0.4 * space;
                    value.width_mm = (right - left).abs().max(0.1 * space);
                    value.height_mm = 0.8 * space;
                    value
                };
                value.x_mm = 0.0;
                value.y_mm = baseline;
                value.priority = 1;
                value
            });
            classes.push(acorde_layout::GlyphCollisionClass::Annotation);
            directions.push(if above {
                acorde_layout::GlyphCollisionDirection::Up
            } else {
                acorde_layout::GlyphCollisionDirection::Down
            });
        };
        if row1 == row2 {
            add_segment(row1, x1, x2, (y1 + y2) / 2.0, up1 || up2);
        } else {
            add_segment(row1, x1, width - right_margin_u * space, y1, up1);
            add_segment(row2, left_margin_u * space, x2, y2, up2);
        }
    }
    if keys.is_empty() {
        return HashMap::new();
    }
    if acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .is_err()
    {
        return HashMap::new();
    }
    keys.into_iter()
        .zip(original_y)
        .zip(placements.into_iter().skip(obstacle_count))
        .map(|((key, original_y), placement)| (key, placement.y_mm - original_y))
        .collect()
}

#[cfg(test)]
fn span_lane_baseline(span: &SpanMark, anchor_y: f32, stem_up: bool, space: f32) -> (f32, bool) {
    match span {
        SpanMark::Hairpin { .. } => (anchor_y + (if stem_up { 2.0 } else { -4.0 }) * space, false),
        SpanMark::Pedal { .. } => (anchor_y + 2.0 * space, false),
        SpanMark::Ottava { kind, .. } => {
            let above = matches!(
                kind,
                acorde_core::OttavaKind::Va8 | acorde_core::OttavaKind::Ma15
            );
            (anchor_y + (if above { -5.8 } else { 1.5 }) * space, above)
        }
        SpanMark::Harmony { .. } => (anchor_y - 6.8 * space, true),
        SpanMark::Slur { .. } | SpanMark::TrillLine { .. } | SpanMark::Glissando { .. } => {
            (anchor_y, stem_up)
        }
        _ => (anchor_y, stem_up),
    }
}

#[allow(clippy::too_many_arguments)]
fn write_hairpin_wedge(
    body: &mut String,
    x1: f32,
    x2: f32,
    y: f32,
    halves: (f32, f32),
    space: f32,
    continuation: bool,
    ownership: (&acorde_layout::NoteAddr, &acorde_layout::NoteAddr),
) {
    let (left_half, right_half) = halves;
    let continuation_attr = if continuation {
        r#" data-continuation="true""#
    } else {
        ""
    };
    let owner_attr = if measured_print_active() {
        let (a, b) = ownership;
        format!(
            " data-start-note-addr=\"{}:{}:{}:{}:{}\" data-end-note-addr=\"{}:{}:{}:{}:{}\"",
            a.part,
            a.staff,
            a.measure,
            a.voice,
            a.note,
            b.part,
            b.staff,
            b.measure,
            b.voice,
            b.note
        )
    } else {
        String::new()
    };
    let _ = write!(
        body,
        r#"<path class="acorde-hairpin"{}{owner_attr} d="M {},{} L {},{} M {},{} L {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
        continuation_attr,
        f(x1),
        f(y - left_half),
        f(x2),
        f(y - right_half),
        f(x1),
        f(y + left_half),
        f(x2),
        f(y + right_half),
        f(0.08 * space)
    );
}

/// A drawn slur as a quadratic: start, control and end points, and whether it bows upward.
pub(crate) type SlurCurve = ((f32, f32), (f32, f32), (f32, f32), bool);

fn write_measured_slur_owner(
    body: &mut String,
    score: &Score,
    points: &NotePoints,
    start: &acorde_layout::NoteAddr,
    end: &acorde_layout::NoteAddr,
    row: usize,
) {
    let (first_staff, last_staff) = slur_physical_staves(score, points, start, end, row);
    let _ = write!(
        body,
        "<g data-print-slur=\"true\" data-row=\"{row}\" data-part=\"{}\" data-staff=\"{first_staff}\" data-end-staff=\"{last_staff}\" data-start-note-addr=\"{}:{}:{}:{}:{}\" data-end-note-addr=\"{}:{}:{}:{}:{}\">",
        start.part,
        start.part,
        start.staff,
        start.measure,
        start.voice,
        start.note,
        end.part,
        end.staff,
        end.measure,
        end.voice,
        end.note
    );
}

fn slur_physical_staves(
    score: &Score,
    points: &NotePoints,
    start: &acorde_layout::NoteAddr,
    end: &acorde_layout::NoteAddr,
    row: usize,
) -> (usize, usize) {
    let physical_staff = |address: &acorde_layout::NoteAddr| {
        score
            .parts
            .get(address.part)
            .and_then(|p| p.staves.get(address.staff))
            .and_then(|s| s.measures.get(address.measure))
            .and_then(|m| m.voices.get(address.voice))
            .and_then(|v| v.get(address.note))
            .and_then(|n| n.cross_staff.as_ref())
            .map_or(address.staff, |c| c.target_staff)
    };
    let a = physical_staff(start);
    let b = physical_staff(end);
    let (mut first, mut last) = (a.min(b), a.max(b));
    for (&(part, staff, measure, voice, note), &(_, _, _, point_row)) in
        (start.measure..=end.measure).flat_map(|measure| points.in_measure(start.part, measure))
    {
        if part != start.part
            || point_row != row
            || staff < start.staff.min(end.staff)
            || staff > start.staff.max(end.staff)
            || (voice != start.voice && voice != end.voice)
            || measure < start.measure
            || measure > end.measure
            || (measure == start.measure && note < start.note)
            || (measure == end.measure && note > end.note)
        {
            continue;
        }
        let physical = physical_staff(&acorde_layout::NoteAddr {
            part,
            staff,
            measure,
            voice,
            note,
        });
        first = first.min(physical);
        last = last.max(physical);
    }
    (first, last)
}

/// An articulation placement with the six numbers of its `articulation:` resource key
/// (part, staff, measure, voice, note and mark index).
type ArticulationObstacle<'a> = ([usize; 6], &'a acorde_layout::GlyphPlacement);

/// The articulation placements among `obstacles`, with their addresses read from their
/// resource keys. A key whose fields do not hold exactly six numbers is left out.
fn articulation_obstacles(
    obstacles: &[acorde_layout::GlyphPlacement],
) -> Vec<ArticulationObstacle<'_>> {
    obstacles
        .iter()
        .filter_map(|placement| {
            let rest = placement.resource_key.strip_prefix("articulation:")?;
            let mut fields = [0_usize; 6];
            let mut count = 0;
            for value in rest.split(':').filter_map(|v| v.parse::<usize>().ok()) {
                if count < fields.len() {
                    fields[count] = value;
                }
                count += 1;
            }
            (count == fields.len()).then_some((fields, placement))
        })
        .collect()
}

/// How far a measured-print slur must move outward so that its curve clears the
/// articulations of the notes it joins (staccato dots under a slurred run): the slur
/// is drawn outside them, as engravers set it, rather than through them.
fn slur_articulation_shift(
    curve: &SlurCurve,
    (start, end): (&acorde_layout::NoteAddr, &acorde_layout::NoteAddr),
    obstacles: &[ArticulationObstacle<'_>],
    space: f32,
) -> f32 {
    let ((x0, y0), (_, cy), (x2, y2), above) = *curve;
    let (left, right) = (x0.min(x2), x0.max(x2));
    if (x2 - x0).abs() < f32::EPSILON {
        return 0.0;
    }
    let at = |x: f32| {
        let t = ((x - x0) / (x2 - x0)).clamp(0.0, 1.0);
        (1.0 - t).powi(2) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y2
    };
    let first = (start.measure, start.note).min((end.measure, end.note));
    let last = (start.measure, start.note).max((end.measure, end.note));
    let mut shift = 0.0_f32;
    for &([part, staff, measure, voice, note, _], placement) in obstacles {
        let owned = [start, end]
            .iter()
            .any(|a| (a.part, a.staff, a.voice) == (part, staff, voice));
        if !owned || (measure, note) < first || (measure, note) > last {
            continue;
        }
        let metrics = &placement.metrics;
        let box_left = placement.x_mm + metrics.left_mm;
        let box_right = box_left + metrics.width_mm;
        if box_right < left || box_left > right {
            continue;
        }
        let top = placement.y_mm + metrics.top_mm;
        let bottom = top + metrics.height_mm;
        let curve_y = at((box_left + box_right) / 2.0);
        // A mark the curve crosses is in the way; one between the curve and the
        // notes, or already beyond the curve, is not.
        let crossed = if above {
            top < curve_y + 0.25 * space && bottom > curve_y - 0.1 * space
        } else {
            bottom > curve_y - 0.25 * space && top < curve_y + 0.1 * space
        };
        if !crossed {
            continue;
        }
        let need = if above {
            curve_y - (top - 0.25 * space)
        } else {
            (bottom + 0.25 * space) - curve_y
        };
        shift = shift.max(need);
    }
    if above { -shift } else { shift }
}

/// Same-row slurs over `measure` whose end notes are already placed, and ties leaving the
/// measure's notes, as quadratics, so measure text can keep clear of them. A tie whose next note
/// is not placed yet runs to `measure_right`.
// ponytail: span lane offsets, cross-system slurs and cross-voice chord ties are ignored; text
// checks the pre-lane curve and the tie's peak height.
fn placed_slur_curves(
    score: &Score,
    layout: &LayoutResult,
    points: &NotePoints,
    beam_tip_points: &NoteTipMap,
    measure: usize,
    measure_right: f32,
    space: f32,
) -> Vec<SlurCurve> {
    let mut curves = Vec::new();
    for (part, p) in score.parts.iter().enumerate() {
        for (staff, s) in p.staves.iter().enumerate() {
            let Some(bar) = s.measures.get(measure) else {
                continue;
            };
            for (voice, notes) in bar.voices.iter().enumerate() {
                for (index, note) in notes.iter().enumerate() {
                    if note.is_rest
                        || !(note.tie_start
                            || (0..note.pitches.len()).any(|i| note.pitch_tie_start(i)))
                    {
                        continue;
                    }
                    let Some(&(x, y, stem_up, row)) =
                        points.get(&(part, staff, measure, voice, index))
                    else {
                        continue;
                    };
                    let next_x = points
                        .get(&(part, staff, measure, voice, index + 1))
                        .or_else(|| points.get(&(part, staff, measure + 1, voice, 0)))
                        .filter(|next| next.3 == row && next.0 > x)
                        .map_or(measure_right, |next| next.0);
                    let head = glyphs::NOTEHEAD_RX_U * space;
                    let (x1, x2) = (x + head, next_x - head);
                    if x2 <= x1 {
                        continue;
                    }
                    let height = (0.35 + 0.03 * (x2 - x1) / space).min(0.8) * space;
                    let offsets =
                        pitch_offsets_from_anchor(note, s.tablature.as_ref(), stem_up, space);
                    let count = note.pitches.len();
                    for (pitch, dy) in offsets.iter().enumerate() {
                        if !(note.tie_start || note.pitch_tie_start(pitch)) {
                            continue;
                        }
                        let midi = note.pitches[pitch].to_midi();
                        let rank = note.pitches.iter().filter(|p| p.to_midi() < midi).count();
                        let doubled = 2 * rank + 1;
                        let above = if count > 1 && doubled != count {
                            doubled > count
                        } else {
                            !stem_up
                        };
                        let side = if above { -1.0 } else { 1.0 };
                        let tie_y = y + dy + side * 0.45 * space;
                        // A quadratic with its control at twice the cubic's peak height.
                        curves.push((
                            (x1, tie_y),
                            ((x1 + x2) / 2.0, tie_y + side * 2.0 * height),
                            (x2, tie_y),
                            above,
                        ));
                    }
                }
            }
        }
    }
    for (span_index, span) in layout.spans.iter().enumerate() {
        let SpanMark::Slur { start, end } = span else {
            continue;
        };
        if start.measure.min(end.measure) > measure || start.measure.max(end.measure) < measure {
            continue;
        }
        let key = |a: &acorde_layout::NoteAddr| (a.part, a.staff, a.measure, a.voice, a.note);
        let (Some(&(x1, y1, up1, row1)), Some(&(x2, y2, up2, row2))) =
            (points.get(&key(start)), points.get(&key(end)))
        else {
            continue;
        };
        if row1 != row2 || (x2 - x1).abs() < 0.6 * space {
            continue;
        }
        if measured_print_active() {
            let (first, last) = slur_physical_staves(score, points, start, end, row1);
            if first != last {
                continue;
            }
        }
        let above = spans::slur_above(score, layout, points, start, end, up1, up2, span_index);
        let curve = same_row_slur_geometry(
            score,
            points,
            beam_tip_points,
            (start, end),
            (x1, y1, up1),
            (x2, y2, up2),
            row1,
            above,
            0.0,
            space,
        );
        curves.push(curve);
    }
    curves
}

/// The highest and lowest y of a slur's curve over `[left, right]`, if it reaches that range.
fn slur_y_range(curve: &SlurCurve, left: f32, right: f32) -> Option<(f32, f32)> {
    let ((x0, y0), (_, cy), (x2, y2), _) = *curve;
    let (lo, hi) = (x0.min(x2), x0.max(x2));
    if right < lo || left > hi || (x2 - x0).abs() < f32::EPSILON {
        return None;
    }
    // The control sits at the chord midpoint, so x is linear in t.
    let t_at = |x: f32| ((x.clamp(lo, hi) - x0) / (x2 - x0)).clamp(0.0, 1.0);
    let (ta, tb) = (t_at(left), t_at(right));
    let (ta, tb) = (ta.min(tb), ta.max(tb));
    let mut range = (f32::INFINITY, f32::NEG_INFINITY);
    for step in 0..=8 {
        let t = ta + (tb - ta) * step as f32 / 8.0;
        let y = (1.0 - t) * (1.0 - t) * y0 + 2.0 * t * (1.0 - t) * cy + t * t * y2;
        range = (range.0.min(y), range.1.max(y));
    }
    Some(range)
}

/// The quadratic control height of a same-row slur.
fn slur_control_y(
    above: bool,
    (y1, y2): (f32, f32),
    (start_y, end_y): (f32, f32),
    slur_extreme: Option<f32>,
    slur_clearance_control: Option<f32>,
    max_bow: f32,
    space: f32,
) -> f32 {
    let side = if above { -1.0 } else { 1.0 };
    let extreme = slur_extreme.unwrap_or(if above { y1.min(y2) } else { y1.max(y2) });
    // A quadratic passes halfway between its control and the midpoint of
    // its endpoints. Placing the control beyond an intermediate note is
    // therefore not enough to keep the curve itself beyond that note.
    let baseline_control = extreme + side * 2.4 * space;
    let clearance_control = 2.0 * (extreme + side * 0.8 * space) - (start_y + end_y) / 2.0;
    let control_y = if above {
        baseline_control.min(clearance_control)
    } else {
        baseline_control.max(clearance_control)
    };
    // Keep very close endpoints from producing an unbounded bow. The cap
    // makes clearance best-effort when notation is already too crowded.
    match slur_clearance_control {
        Some(required) if above => control_y.min(required.max(control_y - max_bow)),
        Some(required) => control_y.max(required.min(control_y + max_bow)),
        None => control_y,
    }
}

/// Farthest a single slur end is lifted to clear another voice's stem over it.
const MAX_SINGLE_END_LIFT_U: f32 = 5.0;

/// The bow beyond which a long slur starts over its end chords' stems instead, in spaces.
const MAX_SLUR_APEX_U: f32 = 6.0;

/// Lifts a long slur's end beside a note it could clear only with a spike (see
/// [`same_row_slur_geometry`]) to that note's height, and bows from there.
#[allow(clippy::too_many_arguments)]
fn raise_slur_end_beside_high_note(
    points: &NotePointMap,
    part: usize,
    row: usize,
    above: bool,
    mut start: (f32, f32),
    mut end: (f32, f32),
    control_y: f32,
    space: f32,
) -> ((f32, f32), (f32, f32), f32) {
    let side = if above { -1.0 } else { 1.0 };
    let (left, right) = (start.0.min(end.0), start.0.max(end.0));
    if right - left < space {
        return (start, end, control_y);
    }
    let obstacles: Vec<(f32, f32)> = points
        .iter()
        .filter(|&(&(p, ..), &(x, _, _, r))| {
            p == part && r == row && x > left + 0.5 * space && x < right - 0.5 * space
        })
        .map(|(_, &(x, y, ..))| ((x - start.0) / (end.0 - start.0), y + side * space))
        .collect();
    let beyond = |a: f32, b: f32| if above { a.min(b) } else { a.max(b) };
    let required = |s: f32, e: f32| {
        obstacles
            .iter()
            .filter(|&&(t, _)| t > 0.0 && t < 1.0)
            .map(|&(t, desired)| {
                (
                    (desired - (1.0 - t).powi(2) * s - t * t * e) / (2.0 * t * (1.0 - t)),
                    t,
                    desired,
                )
            })
            .fold(None, |acc: Option<(f32, f32, f32)>, item| match acc {
                Some(best) if beyond(best.0, item.0) == best.0 => Some(best),
                _ => Some(item),
            })
    };
    let apex = |s: f32, e: f32, c: f32| (c - (s + e) / 2.0).abs() / 2.0;
    let mut control_y = control_y;
    for _ in 0..2 {
        if apex(start.1, end.1, control_y) <= MAX_SLUR_APEX_U * space {
            break;
        }
        let Some((_, t, desired)) = required(start.1, end.1) else {
            break;
        };
        if t < 0.5 {
            start.1 = beyond(start.1, desired);
        } else {
            end.1 = beyond(end.1, desired);
        }
        let outer = beyond(start.1, end.1) + side * 1.2 * space;
        control_y = required(start.1, end.1).map_or(outer, |(c, ..)| beyond(c, outer));
    }
    (start, end, control_y)
}

/// Final same-row slur geometry, shared by span drawing and text placement.
#[allow(clippy::too_many_arguments)]
fn same_row_slur_geometry(
    score: &Score,
    points: &NotePoints,
    beam_tip_points: &NoteTipMap,
    ends: (&acorde_layout::NoteAddr, &acorde_layout::NoteAddr),
    first: (f32, f32, bool),
    last: (f32, f32, bool),
    row1: usize,
    above: bool,
    offset: f32,
    space: f32,
) -> SlurCurve {
    let curve = same_row_slur_geometry_with(
        score,
        points,
        beam_tip_points,
        ends,
        first,
        last,
        row1,
        above,
        offset,
        space,
        false,
    );
    // A slur whose end lies inside another voice's chord can only clear that
    // chord's stem from beside the notehead by rising in a narrow spike. Only
    // then does that end start over the stem tip instead.
    let ((left, start_y), (_, control_y), (right, end_y), _) = curve;
    let apex = (control_y - (start_y + end_y) / 2.0).abs() / 2.0;
    // However long the slur, a bow past `MAX_SLUR_APEX_U` spaces is such a spike too
    // (Schumann, "Bittendes Kind", bar 11: a slur from an inner voice of the upper staff
    // to the bass rose twenty spaces over the melody it had to clear near its start).
    if measured_print_active()
        && apex > (3.0 * space).max((0.6 * (right - left).abs()).min(MAX_SLUR_APEX_U * space))
    {
        let (start, (control_x, control_y), end, side) = same_row_slur_geometry_with(
            score,
            points,
            beam_tip_points,
            ends,
            first,
            last,
            row1,
            above,
            offset,
            space,
            true,
        );
        // Still bow outward beyond the lifted end, so the slur never sags back
        // toward the notes it leaves.
        let control_y = if above {
            control_y.min(start.1.min(end.1) - 1.2 * space)
        } else {
            control_y.max(start.1.max(end.1) + 1.2 * space)
        };
        // A quadratic from a low end can clear a high note just beside it only by a
        // spike many spaces over every note (Schumann, "Bittendes Kind", bar 11, bowed
        // twenty spaces over the melody). Raise that end to the note instead and bow
        // from there, as an engraver starts such a slur over the notes it must clear.
        let (start, end, control_y) = raise_slur_end_beside_high_note(
            points,
            ends.0.part,
            row1,
            above,
            start,
            end,
            control_y,
            space,
        );
        (start, (control_x, control_y), end, side)
    } else {
        curve
    }
}

#[allow(clippy::too_many_arguments)]
fn same_row_slur_geometry_with(
    score: &Score,
    points: &NotePoints,
    beam_tip_points: &NoteTipMap,
    (start, end): (&acorde_layout::NoteAddr, &acorde_layout::NoteAddr),
    (x1, y1, up1): (f32, f32, bool),
    (x2, y2, up2): (f32, f32, bool),
    row1: usize,
    above: bool,
    offset: f32,
    space: f32,
    lift_single_end: bool,
) -> SlurCurve {
    if measured_print_active()
        && x2 > x1
        && start.part == end.part
        && start.staff == end.staff
        && start.measure == end.measure
        && start.voice == end.voice
        && start.note < end.note
        && let Some(notes) = score
            .parts
            .get(start.part)
            .and_then(|p| p.staves.get(start.staff))
            .and_then(|s| s.measures.get(start.measure))
            .and_then(|m| m.voices.get(start.voice))
            .and_then(|v| v.get(start.note..=end.note))
        && let (Some(first), Some(last)) = (notes.first(), notes.last())
        && (first.is_grace || last.is_grace)
        && notes[1..notes.len() - 1].iter().all(|note| note.is_grace)
        && notes.iter().all(|note| note.cross_staff.is_none())
        && notes.iter().enumerate().all(|(index, note)| {
            !note.is_grace
                || points
                    .get(&(
                        start.part,
                        start.staff,
                        start.measure,
                        start.voice,
                        start.note + index,
                    ))
                    .is_some_and(|(_, _, stem_up, _)| *stem_up != above)
        })
    {
        let scale = |note: &Note| if note.is_grace { GRACE_SCALE } else { 1.0 };
        let first_scale = scale(first);
        let last_scale = scale(last);
        let left = x1
            + if above && up1 {
                (glyphs::NOTEHEAD_RX_U * 0.92 * first_scale + 0.2) * space
            } else {
                0.3 * first_scale * space
            };
        let right = x2
            - if !above && !up2 {
                (glyphs::NOTEHEAD_RX_U * 0.92 * last_scale + 0.2) * space
            } else {
                0.3 * last_scale * space
            };
        if right > left {
            // Grace connectors attach beside heads. A main note with its stem
            // toward the slur must not pull the endpoint to the far stem tip.
            let side = if above { -1.0 } else { 1.0 };
            let start_y = y1 + offset + side * 0.65 * first_scale * space;
            let end_y = y2 + offset + side * 0.65 * last_scale * space;
            let outer = if above {
                start_y.min(end_y)
            } else {
                start_y.max(end_y)
            };
            let mut control_y = outer + side * (0.8 * space).min(0.6 * (right - left));
            for (index, note) in notes.iter().enumerate().skip(1).take(notes.len() - 2) {
                if let Some(&(x, y, _, _)) = points.get(&(
                    start.part,
                    start.staff,
                    start.measure,
                    start.voice,
                    start.note + index,
                )) {
                    let t = (x - left) / (right - left);
                    if t > 0.0 && t < 1.0 {
                        let remaining = 1.0 - t;
                        let desired = y + offset + side * 0.9 * scale(note) * space;
                        let required = (desired - remaining.powi(2) * start_y - t * t * end_y)
                            / (2.0 * t * remaining);
                        control_y = if above {
                            control_y.min(required)
                        } else {
                            control_y.max(required)
                        };
                    }
                }
            }
            return (
                (left, start_y),
                ((left + right) / 2.0, control_y),
                (right, end_y),
                above,
            );
        }
    }
    let mut single_end_lift = false;
    let slur_anchors = {
        let side = if above { -1.0 } else { 1.0 };
        let anchor = |addr: &acorde_layout::NoteAddr, y: f32, stem_up: bool| {
            let normal = y + offset + side * 0.65 * space;
            let key = (addr.part, addr.staff, addr.measure, addr.voice, addr.note);
            let grace = measured_print_active()
                && score
                    .parts
                    .get(addr.part)
                    .and_then(|p| p.staves.get(addr.staff))
                    .and_then(|s| s.measures.get(addr.measure))
                    .and_then(|m| m.voices.get(addr.voice))
                    .and_then(|v| v.get(addr.note))
                    .is_some_and(|note| note.is_grace);
            if stem_up == above
                && !grace
                && let Some(tip) = beam_tip_points.get(&key)
            {
                let clearance = tip + offset + side * 0.5 * space;
                return if above {
                    normal.min(clearance)
                } else {
                    normal.max(clearance)
                };
            }
            normal
        };
        let (mut a1, mut a2) = (anchor(start, y1, up1), anchor(end, y2, up2));
        // An unprinted rest has no ink to attach to: measured print draws the slur's end
        // there level with its printed end instead of from the rest's nominal height.
        if measured_print_active() {
            let unprinted = |addr: &acorde_layout::NoteAddr| {
                score
                    .parts
                    .get(addr.part)
                    .and_then(|p| p.staves.get(addr.staff))
                    .and_then(|s| s.measures.get(addr.measure))
                    .and_then(|m| m.voices.get(addr.voice))
                    .and_then(|v| v.get(addr.note))
                    .is_some_and(|note| note.is_rest && note.hidden)
            };
            match (unprinted(start), unprinted(end)) {
                (false, true) => a2 = a1,
                (true, false) => a1 = a2,
                _ => {}
            }
            // A slur running on from a grace note past its principal note
            // starts beside the principal's stem. When that stem points
            // toward the slur, the curve cannot clear its tip from the grace
            // head without a spike: the end leaves below the stem tip instead.
            let side = if above { -1.0 } else { 1.0 };
            let grace_at = |addr: &acorde_layout::NoteAddr| {
                score
                    .parts
                    .get(addr.part)
                    .and_then(|p| p.staves.get(addr.staff))
                    .and_then(|s| s.measures.get(addr.measure))
                    .and_then(|m| m.voices.get(addr.voice))
                    .and_then(|v| v.get(addr.note))
                    .is_some_and(|note| note.is_grace)
            };
            let clear_principal = |anchor: &mut f32, x: f32, key: NoteKey| {
                if let Some(&(px, _, stem_up, _)) = points.get(&key)
                    && stem_up == above
                    && (px - x).abs() <= 2.0 * space
                    && let Some(tip) = beam_tip_points.get(&key)
                {
                    let clearance = tip + offset + side * 0.5 * space;
                    *anchor = if above {
                        anchor.min(clearance)
                    } else {
                        anchor.max(clearance)
                    };
                }
            };
            let same_voice = start.part == end.part
                && start.staff == end.staff
                && start.measure == end.measure
                && start.voice == end.voice;
            if same_voice && grace_at(start) && end.note > start.note + 1 {
                clear_principal(
                    &mut a1,
                    x1,
                    (
                        start.part,
                        start.staff,
                        start.measure,
                        start.voice,
                        start.note + 1,
                    ),
                );
            }
            if same_voice && grace_at(end) && end.note > start.note + 1 {
                clear_principal(
                    &mut a2,
                    x2,
                    (end.part, end.staff, end.measure, end.voice, end.note - 1),
                );
            }
            // A slur of a lower voice set on the same side as another voice's
            // stems at its ends (an inner voice slurred above while the upper
            // voice's stems also point up) would rise from beside its noteheads
            // over those stems in a spike. When both ends stand under such
            // stems, start and end it over the stem tips, as the upper voice's
            // own slur does.
            let other_voice_tip = |addr: &acorde_layout::NoteAddr, x: f32, y: f32, strict: bool| {
                let mut found: Option<f32> = None;
                for (key, &(px, py, stem_up, _)) in points.in_measure(addr.part, addr.measure) {
                    let &(p, s, m, v, _) = key;
                    if (p, s, m) != (addr.part, addr.staff, addr.measure)
                        || v == addr.voice
                        || stem_up != above
                        || (px - x).abs() > 0.75 * space
                        || (strict && if above { py >= y } else { py <= y })
                    {
                        continue;
                    }
                    let Some(&tip) = beam_tip_points.get(key) else {
                        continue;
                    };
                    // Otherwise the other voice's stem need only reach past this
                    // note on the slur's side: a chord is placed by its far head.
                    if if above { tip >= y } else { tip <= y } {
                        continue;
                    }
                    let clearance = tip + offset + side * 0.5 * space;
                    found = Some(found.map_or(clearance, |f| {
                        if above {
                            f.min(clearance)
                        } else {
                            f.max(clearance)
                        }
                    }));
                }
                found
            };
            let strict = (
                other_voice_tip(start, x1, y1, true),
                other_voice_tip(end, x2, y2, true),
            );
            if let (Some(c1), Some(c2)) = strict {
                if above {
                    a1 = a1.min(c1);
                    a2 = a2.min(c2);
                } else {
                    a1 = a1.max(c1);
                    a2 = a2.max(c2);
                }
            } else if lift_single_end {
                // A single end inside another voice's chord, whose heads on
                // both sides of it and stem leave no way out beside the note,
                // starts over that stem tip as well: a curve left to clear the
                // chord from beside the notehead rises in a narrow arch. The
                // other end follows only as far as keeps the tilt within half
                // the slur's width. An end merely under another voice's note
                // keeps to its own note, the curve passing beneath that note.
                let (c1, c2) = (
                    other_voice_tip(start, x1, y1, false).filter(|_| strict.0.is_none()),
                    other_voice_tip(end, x2, y2, false).filter(|_| strict.1.is_none()),
                );
                let toward = |anchor: f32, target: f32| {
                    if above {
                        anchor.min(target)
                    } else {
                        anchor.max(target)
                    }
                };
                let before = (a1 - a2).abs();
                let allowed = before.max(0.5 * (x2 - x1).abs());
                // A stem tip far beyond the note belongs to music on another
                // staff (a cross-staff run), not to a chord sharing this one.
                let near =
                    |anchor: f32, c: f32| (c - anchor).abs() <= MAX_SINGLE_END_LIFT_U * space;
                let (c1, c2) = (c1.filter(|&c| near(a1, c)), c2.filter(|&c| near(a2, c)));
                match (c1, c2) {
                    (Some(c), None) => {
                        a1 = toward(a1, c);
                        if (a1 - a2).abs() > allowed {
                            a2 = toward(a2, a1 - side * allowed);
                        }
                        single_end_lift = true;
                    }
                    (None, Some(c)) => {
                        a2 = toward(a2, c);
                        if (a1 - a2).abs() > allowed {
                            a1 = toward(a1, a2 - side * allowed);
                        }
                        single_end_lift = true;
                    }
                    _ => {}
                }
            }
        }
        (a1, a2)
    };
    // An end lifted over another voice's stem bows from where it now stands,
    // as if its note sat under the stem tip; a slur tilted from a stem tip down
    // to its last note then still reads as a curve rather than a line.
    let control_ys = if single_end_lift {
        let side = if above { -1.0 } else { 1.0 };
        let note = |y: f32, anchor: f32| {
            let lifted = anchor - side * 0.65 * space;
            if above { y.min(lifted) } else { y.max(lifted) }
        };
        (note(y1, slur_anchors.0), note(y2, slur_anchors.1))
    } else {
        (y1, y2)
    };
    let mut clearance_requirements: Vec<(f32, f32)> = Vec::new();
    let (slur_extreme, slur_clearance_control) = {
        let side = if above { -1.0 } else { 1.0 };
        let direction = if x2 >= x1 { 1.0 } else { -1.0 };
        let left = x1 + direction * 0.3 * space;
        let right = x2 - direction * 0.3 * space;
        let (start_y, end_y) = slur_anchors;
        let mut extreme: Option<f32> = None;
        let mut control: Option<f32> = None;
        // Notes drawn on another staff (cross-staff notes of a keyboard voice)
        // are not under or over this slur.
        let physical_range =
            measured_print_active().then(|| slur_physical_staves(score, points, start, end, row1));
        let cross_staves = physical_range.is_some_and(|(first, last)| first != last);
        for other_voice in [false, true] {
            let own_control = slur_control_y(
                above,
                control_ys,
                slur_anchors,
                extreme,
                control,
                8.0 * space,
                space,
            );
            for (key @ (part, staff, measure, voice, index), (x, y, stem_up, row)) in
                points.in_row(start.part, row1)
            {
                if *part != start.part
                    || *staff < start.staff.min(end.staff)
                    || *staff > start.staff.max(end.staff)
                    || *row != row1
                {
                    continue;
                }
                // Voice indices are per staff: a slur joining two staves owns
                // only its start staff's voice and its end staff's voice.
                let own_voice = if measured_print_active() && start.staff != end.staff {
                    (*staff == start.staff && *voice == start.voice)
                        || (*staff == end.staff && *voice == end.voice)
                } else {
                    *voice == start.voice || *voice == end.voice
                };
                if own_voice == other_voice {
                    continue;
                }
                let Some(note) = score
                    .parts
                    .get(*part)
                    .and_then(|p| p.staves.get(*staff))
                    .and_then(|s| s.measures.get(*measure))
                    .and_then(|m| m.voices.get(*voice))
                    .and_then(|v| v.get(*index))
                else {
                    continue;
                };
                if note.is_rest || note.hidden {
                    continue;
                }
                if let Some((first, last)) = physical_range {
                    let physical = note.cross_staff.as_ref().map_or(*staff, |c| c.target_staff);
                    if physical < first || physical > last {
                        continue;
                    }
                }
                if other_voice && measured_print_active() {
                    // A lower voice's authored upward slur may sit between voices.
                    // A distant upper note must not force it over the entire staff.
                    // Only an actual encounter with the provisional curve is an obstacle.
                    let at = |px: f32| {
                        let t = (px - left) / (right - left);
                        (t > 0.0 && t < 1.0).then(|| {
                            (1.0 - t).powi(2) * start_y
                                + 2.0 * t * (1.0 - t) * own_control
                                + t * t * end_y
                        })
                    };
                    let offsets = pitch_offsets_from_anchor(
                        note,
                        score.parts[*part].staves[*staff].tablature.as_ref(),
                        *stem_up,
                        space,
                    );
                    let low = offsets.iter().copied().fold(*y, |a, dy| a.min(y + dy));
                    let high = offsets.iter().copied().fold(*y, |a, dy| a.max(y + dy));
                    let head_hit = at(*x).is_some_and(|curve_y| {
                        curve_y >= low - 0.7 * space && curve_y <= high + 0.7 * space
                    });
                    let stem_x = x + if *stem_up { 1.0 } else { -1.0 }
                        * glyphs::NOTEHEAD_RX_U
                        * 0.92
                        * space;
                    let stem_hit = beam_tip_points.get(key).is_some_and(|tip| {
                        at(stem_x).is_some_and(|curve_y| {
                            curve_y >= low.min(*tip) - 0.2 * space
                                && curve_y <= high.max(*tip) + 0.2 * space
                        })
                    });
                    if !head_hit && !stem_hit {
                        continue;
                    }
                }
                let select = |a: f32, b: f32| if above { a.min(b) } else { a.max(b) };
                if *x >= x1.min(x2) && *x <= x1.max(x2) {
                    let note_y = *y + offset;
                    let value = if *stem_up == above && !(measured_print_active() && note.is_grace)
                    {
                        beam_tip_points
                            .get(key)
                            .map_or(note_y, |tip| select(note_y, tip + offset))
                    } else {
                        note_y
                    };
                    extreme = Some(extreme.map_or(value, |a| select(a, value)));
                }
                if (right - left).abs() < f32::EPSILON {
                    continue;
                }
                // Beam tips sit at the stem, not at the notehead center.
                let clearance_x = if *stem_up == above
                    && !(measured_print_active() && note.is_grace)
                    && beam_tip_points.contains_key(key)
                {
                    x + (if *stem_up { 1.0 } else { -1.0 })
                        * glyphs::NOTEHEAD_RX_U
                        * 0.92
                        * if note.is_grace || note.is_cue {
                            GRACE_SCALE
                        } else {
                            1.0
                        }
                        * space
                } else {
                    *x
                };
                // A long slur climbing across staves is steep: keep it clear
                // of both edges of the head, not only of its center.
                // The slur's own end notes are left to its anchors.
                let half = (glyphs::NOTEHEAD_RX_U + 0.3) * space;
                let edges = if cross_staves
                    && (x2 - x1).abs() > 12.0 * space
                    && clearance_x == *x
                    && (x - x1).abs() > 2.0 * half
                    && (x - x2).abs() > 2.0 * half
                {
                    vec![*x - half, *x, *x + half]
                } else {
                    vec![clearance_x]
                };
                for clearance_x in edges {
                    let t = (clearance_x - left) / (right - left);
                    // Grace and cue heads are drawn smaller; a full-size head's
                    // clearance near a slur endpoint can force a disproportionate bow.
                    let head_scale = if measured_print_active() && (note.is_grace || note.is_cue) {
                        GRACE_SCALE
                    } else {
                        1.0
                    };
                    let desired_note = y + offset + side * 0.8 * head_scale * space;
                    let desired =
                        if *stem_up == above && !(measured_print_active() && note.is_grace) {
                            beam_tip_points.get(key).map_or(desired_note, |tip| {
                                select(desired_note, tip + offset + side * 0.6 * space)
                            })
                        } else {
                            desired_note
                        };
                    if !(t > 0.0 && t < 1.0) {
                        // A stem or beam standing at an end (another voice's
                        // beamed note above a bass note) only constrains where
                        // a climbing slur may leave that end.
                        let margin = space / (right - left).abs().max(space);
                        if t > -margin && t <= 0.0 {
                            clearance_requirements.push((0.0, desired));
                        } else if t >= 1.0 && t < 1.0 + margin {
                            clearance_requirements.push((1.0, desired));
                        }
                        continue;
                    }
                    let remaining = 1.0 - t;
                    let value = (desired - remaining * remaining * start_y - t * t * end_y)
                        / (2.0 * t * remaining);
                    clearance_requirements.push((t, desired));
                    control = Some(control.map_or(value, |a| select(a, value)));
                }
            }
        }
        (extreme, control)
    };
    // A slur whose notes cross to another staff may have to climb over a
    // whole staff of notes; its bow may then grow with its length. A slur
    // joining two staves' own lines (from a right-hand note to a left-hand
    // one) keeps the usual limit rather than diving around a distant bass.
    let max_bow = if measured_print_active() && start.staff == end.staff && {
        let (first, last) = slur_physical_staves(score, points, start, end, row1);
        first != last
    } {
        (8.0 * space).max(0.6 * (x2 - x1).abs())
    } else {
        8.0 * space
    };
    let mut control = slur_control_y(
        above,
        control_ys,
        slur_anchors,
        slur_extreme,
        slur_clearance_control,
        max_bow,
        space,
    );
    // A slur climbing from a note on a lower staff to one on a higher staff
    // (a bass note joined to the top of a rising arpeggio) cannot bow far
    // enough to clear the climb from the bass note itself. Its inner end then
    // leaves the note to rise with the climb, as engravers draw it.
    let mut anchors = slur_anchors;
    let physical = |address: &acorde_layout::NoteAddr| {
        score
            .parts
            .get(address.part)
            .and_then(|p| p.staves.get(address.staff))
            .and_then(|s| s.measures.get(address.measure))
            .and_then(|m| m.voices.get(address.voice))
            .and_then(|v| v.get(address.note))
            .and_then(|n| n.cross_staff.as_ref())
            .map_or(address.staff, |c| c.target_staff)
    };
    if measured_print_active() && start.part == end.part && physical(start) != physical(end) {
        let side = if above { -1.0 } else { 1.0 };
        // The end lying further inside the curve is the one to move.
        let start_inner = (anchors.0 - anchors.1) * side < 0.0;
        // A short climb past an obstacle beside its inner end would need a
        // spike-like bow from the end note itself. Keep the bow gentle and let
        // the inner end rise with the climb instead.
        let outer_anchor = if start_inner { anchors.1 } else { anchors.0 };
        let gentle = outer_anchor + side * (0.4 * (x2 - x1).abs()).max(1.5 * space);
        // Only a short arch climbing from the lower staff to the upper one: a
        // long one lifted at its inner end would float free of its note.
        let spiked = above
            && physical(start) > physical(end)
            && (x2 - x1).abs() <= 8.0 * space
            && (control - outer_anchor) * side > (1.2 * (x2 - x1).abs()).max(6.0 * space);
        let spike = control;
        if spiked {
            control = gentle;
        }
        for &(t, desired) in &clearance_requirements {
            let (t, inner, outer) = if start_inner {
                (t, anchors.0, anchors.1)
            } else {
                (1.0 - t, anchors.1, anchors.0)
            };
            let remaining = 1.0 - t;
            if remaining <= f32::EPSILON {
                continue;
            }
            let needed =
                (desired - 2.0 * t * remaining * control - t * t * outer) / (remaining * remaining);
            // Never past the other end.
            let lifted = if above {
                needed.max(outer)
            } else {
                needed.min(outer)
            };
            if (lifted - inner) * side > 0.0 {
                if start_inner {
                    anchors.0 = lifted;
                } else {
                    anchors.1 = lifted;
                }
            }
        }
        if spiked {
            // Whatever the lifted end cannot clear still bends the curve.
            for &(t, desired) in &clearance_requirements {
                if t > 0.0 && t < 1.0 {
                    let remaining = 1.0 - t;
                    let value = (desired - remaining * remaining * anchors.0 - t * t * anchors.1)
                        / (2.0 * t * remaining);
                    if (value - control) * side > 0.0 {
                        control = value;
                    }
                }
            }
            // Never bow further than before the end was lifted.
            if (control - spike) * side > 0.0 {
                control = spike;
            }
        }
    }
    let direction = if x2 >= x1 { 1.0 } else { -1.0 };
    (
        (x1 + direction * 0.3 * space, anchors.0),
        ((x1 + x2) / 2.0, control),
        (x2 - direction * 0.3 * space, anchors.1),
        above,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_same_row_span(
    body: &mut String,
    span: &SpanMark,
    x1: f32,
    y1: f32,
    up1: bool,
    x2: f32,
    y2: f32,
    up2: bool,
    space: f32,
    slur_above: Option<bool>,
    slur_geometry: Option<SlurCurve>,
) {
    let (left, right) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
    match span {
        SpanMark::Hairpin { kind, start, end } => {
            let y = y1;
            let crescendo = matches!(kind, acorde_core::HairpinKind::Crescendo);
            let left_half = if crescendo { 0.0 } else { 0.45 * space };
            let right_half = if crescendo { 0.45 * space } else { 0.0 };
            write_hairpin_wedge(
                body,
                left,
                right,
                y,
                (left_half, right_half),
                space,
                false,
                (start, end),
            );
        }
        SpanMark::Slur { .. } => {
            if (x2 - x1).abs() < 0.6 * space {
                return;
            }
            let above = slur_above.unwrap_or(!up1);
            let direction = if x2 >= x1 { 1.0 } else { -1.0 };
            let side = if above { -1.0 } else { 1.0 };
            let ((start_x, start_y), (control_x, control_y), (end_x, end_y), _) = slur_geometry
                .unwrap_or_else(|| {
                    let anchors = (y1 + side * 0.65 * space, y2 + side * 0.65 * space);
                    (
                        (x1 + direction * 0.3 * space, anchors.0),
                        (
                            (x1 + x2) / 2.0,
                            slur_control_y(
                                above,
                                (y1, y2),
                                anchors,
                                None,
                                None,
                                8.0 * space,
                                space,
                            ),
                        ),
                        (x2 - direction * 0.3 * space, anchors.1),
                        above,
                    )
                });
            render_slur_ribbon(
                body, start_x, start_y, control_x, control_y, end_x, end_y, above, space,
            );
        }
        SpanMark::TrillLine { .. } | SpanMark::Glissando { .. } => {
            let y = if up1 || up2 {
                y1.min(y2) - 1.0 * space
            } else {
                y1.max(y2) + 1.0 * space
            };
            let bend = if up1 || up2 {
                -0.8 * space
            } else {
                0.8 * space
            };
            let class = if matches!(span, SpanMark::Glissando { .. }) {
                "acorde-glissando"
            } else {
                "acorde-trill-line"
            };
            let _ = write!(
                body,
                r#"<path class="{}" d="M {},{} Q {},{} {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                class,
                f(x1),
                f(y1),
                f((x1 + x2) / 2.0),
                f(y + bend),
                f(x2),
                f(y2),
                f(0.08 * space)
            );
        }
        SpanMark::Pedal { .. } if PEDAL_LINE_UNSIGNED.with(std::cell::Cell::get) => {
            let y = y1 + 2.0 * space + 0.12 * space;
            let _ = write!(
                body,
                r#"<g class="acorde-pedal" data-sign="false" data-above="false"><path d="M {},{} L {},{} L {},{}" fill="none" stroke="black" stroke-width="{}"/></g>"#,
                f(left),
                f(y - space),
                f(left),
                f(y),
                f(right),
                f(y),
                f(0.06 * space)
            );
        }
        SpanMark::Pedal { .. } => {
            let y = y1 + 2.0 * space;
            let _ = write!(
                body,
                r#"<g class="acorde-pedal" data-above="false"><text x="{}" y="{}" font-family="serif" font-size="{}">Ped.</text><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/></g>"#,
                f(left),
                f(y),
                f(SPAN_LABEL_FONT_U * space),
                f(left + span_label_advance_u("Ped.") * space),
                f(y + 0.12 * space),
                f(right),
                f(y + 0.12 * space),
                f(0.06 * space)
            );
        }
        SpanMark::Ottava { kind, .. } => {
            let label = match kind {
                acorde_core::OttavaKind::Vb8 => "8vb",
                acorde_core::OttavaKind::Ma15 => "15ma",
                acorde_core::OttavaKind::Mb15 => "15mb",
                _ => "8va",
            };
            let y = y1
                + (if matches!(
                    kind,
                    acorde_core::OttavaKind::Va8 | acorde_core::OttavaKind::Ma15
                ) {
                    -5.8
                } else {
                    1.5
                }) * space;
            let _ = write!(
                body,
                r#"<g class="acorde-ottava" data-above="{}"><text x="{}" y="{}" font-family="serif" font-style="italic" font-size="{}">{}</text>"#,
                y < y1,
                f(left),
                f(y),
                f(SPAN_LABEL_FONT_U * space),
                label,
            );
            // An octave line over a single note ends inside its own label: the label
            // alone marks it, rather than a dash drawn back through the text.
            let line_start = left + span_label_advance_u(label) * space;
            if right > line_start {
                let _ = write!(
                    body,
                    r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}" stroke-dasharray="{},{}"/>"#,
                    f(line_start),
                    f(y - SPAN_LABEL_LINE_RAISE_U * space),
                    f(right),
                    f(y - SPAN_LABEL_LINE_RAISE_U * space),
                    f(0.06 * space),
                    f(0.3 * space),
                    f(0.2 * space)
                );
            }
            body.push_str("</g>");
        }
        SpanMark::Harmony { .. } => {
            let y = y1.min(y2) - 6.8 * space;
            let _ = write!(
                body,
                r#"<line class="acorde-harmony-extender" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(left),
                f(y),
                f(right),
                f(y),
                f(0.07 * space)
            );
        }
        _ => {}
    }
}

/// Font size of the "Ped." and "8va"/"15ma" span labels, in staff spaces. It
/// matches the 3.24 mm expression-text floor at a 1.8 mm staff space.
const SPAN_LABEL_FONT_U: f32 = 1.8;

/// A continued ottava line starts this far into its system.
const OTTAVA_CONTINUATION_INDENT_U: f32 = 4.0;

/// A span label's line sits this far above the label baseline, near its x-height.
const SPAN_LABEL_LINE_RAISE_U: f32 = 0.45;

/// Where a span label's line starts after the label, in staff spaces.
pub(crate) fn span_label_advance_u(label: &str) -> f32 {
    // Serif italic digits and lowercase letters average about 0.5 em.
    label.chars().count() as f32 * 0.5 * SPAN_LABEL_FONT_U + 0.4
}

/// A tie arc from `(x1, y1)` to `(x2, y2)`: a filled crescent, thicker in the middle, whose
/// height grows a little with its length.
fn write_tie_curve(body: &mut String, x1: f32, y1: f32, x2: f32, y2: f32, above: bool, space: f32) {
    if !x1.is_finite() || !x2.is_finite() || x2 <= x1 {
        return;
    }
    let length_u = (x2 - x1) / space;
    let height = (0.35 + 0.03 * length_u).min(0.8) * space;
    let dir = if above { -1.0 } else { 1.0 };
    let thickness = 0.14 * space;
    let (c1x, c2x) = (x1 + (x2 - x1) * 0.25, x1 + (x2 - x1) * 0.75);
    let (c1y, c2y) = (y1 + dir * height * 1.33, y2 + dir * height * 1.33);
    let _ = write!(
        body,
        r#"<path class="acorde-tie" d="M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z" fill="black" stroke="black" stroke-width="{}"/>"#,
        f(x1),
        f(y1),
        f(c1x),
        f(c1y),
        f(c2x),
        f(c2y),
        f(x2),
        f(y2),
        f(c2x),
        f(c2y - dir * thickness),
        f(c1x),
        f(c1y - dir * thickness),
        f(x1),
        f(y1),
        f(0.03 * space)
    );
}

/// Vertical offset of each pitch of `note` from its rendered anchor (the outer notehead on the
/// stem side, or the first tab string), so each tied pitch gets its own tie.
fn pitch_offsets_from_anchor(
    note: &Note,
    tablature: Option<&acorde_core::TablatureConfig>,
    stem_up: bool,
    space: f32,
) -> Vec<f32> {
    if tablature.is_some() {
        let strings: Vec<u8> = (0..note.pitches.len())
            .map(|index| {
                note.tab_positions
                    .get(index)
                    .or(if index == 0 {
                        note.tab_position.as_ref()
                    } else {
                        None
                    })
                    .map_or(0, |position| position.string)
            })
            .collect();
        let first = note
            .tab_positions
            .first()
            .or(note.tab_position.as_ref())
            .map_or(0, |position| position.string);
        return strings
            .iter()
            .map(|string| {
                if *string == 0 {
                    0.0
                } else {
                    (f32::from(*string) - f32::from(first)) * space
                }
            })
            .collect();
    }
    // Staff positions differ by diatonic steps whatever the clef.
    let positions: Vec<i32> = note
        .pitches
        .iter()
        .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
        .collect();
    let outer = if stem_up {
        positions.iter().copied().min().unwrap_or(0)
    } else {
        positions.iter().copied().max().unwrap_or(0)
    };
    positions
        .iter()
        .map(|position| geometry::position_y(*position - outer, space))
        .collect()
}

/// The tied pitch pairs between two consecutive notes: every pitch of `current` that starts a
/// tie, matched to the same pitch (on tablature, the same string first) of `next`.
fn tied_pitch_pairs(current: &Note, next: &Note) -> Vec<(usize, usize)> {
    (0..current.pitches.len())
        .filter(|index| current.pitch_tie_start(*index))
        .filter_map(|index| {
            let string = current.tab_positions.get(index).map(|tab| tab.string);
            let midi = current.pitches[index].to_midi();
            let same_string = string.and_then(|string| {
                next.tab_positions
                    .iter()
                    .position(|tab| tab.string == string)
                    .filter(|other| {
                        next.pitches.get(*other).map(acorde_core::Pitch::to_midi) == Some(midi)
                    })
            });
            same_string
                .or_else(|| {
                    next.pitches
                        .iter()
                        .position(|pitch| pitch.to_midi() == midi)
                })
                .map(|other| (index, other))
        })
        .collect()
}

/// Preserve an authored outgoing tie whose matching destination is absent.
/// The short open crescent is confined to the remaining horizontal lane; it
/// never asserts a connection to an unrelated pitch or a rest.
fn render_outgoing_partial_ties(
    body: &mut String,
    note: &Note,
    point: NotePoint,
    offsets: &[f32],
    pitch_indices: &[usize],
    right_limit: f32,
    space: f32,
) {
    let (x, y, stem_up, _) = point;
    let head = glyphs::NOTEHEAD_RX_U * space;
    let start_x = x + head;
    let end_x = (x + 1.8 * space).min(right_limit);
    if end_x <= start_x + 0.2 * space {
        return;
    }
    let count = note.pitches.len();
    for &pitch_index in pitch_indices {
        let Some(pitch) = note.pitches.get(pitch_index) else {
            continue;
        };
        let rank = note
            .pitches
            .iter()
            .filter(|other| other.to_midi() < pitch.to_midi())
            .count();
        let doubled = 2 * rank + 1;
        let above = if count > 1 && doubled != count {
            doubled > count
        } else {
            !stem_up
        };
        let baseline = y
            + offsets.get(pitch_index).copied().unwrap_or(0.0)
            + if above { -0.45 } else { 0.45 } * space;
        write_tie_curve(body, start_x, baseline, end_x, baseline, above, space);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_ties(
    body: &mut String,
    score: &Score,
    points: &NotePointMap,
    measure_lefts: &HashMap<(usize, usize), f32>,
    row_edges: &[(f32, f32)],
    space: f32,
) {
    // A tie leaves the notehead on the side away from the stem (or the side given for a chord
    // member), from just past one head to just before the next, with a shallow arch.
    let draw = |body: &mut String, from: NotePoint, to: NotePoint, above: Option<bool>| {
        let (x1, y1, up1, row1) = from;
        let (x2, y2, up2, row2) = to;
        let above = above.unwrap_or(!(up1 && up2));
        let lift = if above { -0.45 } else { 0.45 } * space;
        let head = glyphs::NOTEHEAD_RX_U * space;
        if row1 == row2 {
            write_tie_curve(
                body,
                x1 + head,
                y1 + lift,
                x2 - head,
                y2 + lift,
                above,
                space,
            );
        } else {
            write_tie_curve(
                body,
                x1 + head,
                y1 + lift,
                row_edges[row1].1,
                y1 + lift,
                above,
                space,
            );
            // Resume after the new system's clef and key signature, as a carried
            // slur does, rather than across them.
            let resume = measure_lefts
                .iter()
                .filter(|((row, _), _)| *row == row2)
                .map(|(_, &x)| x)
                .fold(f32::INFINITY, f32::min);
            let resume = if resume.is_finite() {
                resume.max(row_edges[row2].0).min(x2 - head - space)
            } else {
                row_edges[row2].0
            };
            write_tie_curve(body, resume, y2 + lift, x2 - head, y2 + lift, above, space);
        }
    };
    for (part, p) in score.parts.iter().enumerate() {
        for (staff, s) in p.staves.iter().enumerate() {
            let tablature = s.tablature.as_ref();
            for voice in 0..4 {
                for measure in 0..s.measures.len() {
                    let notes = &s.measures[measure].voices[voice];
                    for (note, current) in notes.iter().enumerate() {
                        // A hidden note sounds through its tie; nothing is drawn for it.
                        if !current.tie_start || current.is_rest || current.hidden {
                            continue;
                        }
                        let Some(&a) = points.get(&(part, staff, measure, voice, note)) else {
                            continue;
                        };
                        let from_offsets =
                            pitch_offsets_from_anchor(current, tablature, a.2, space);
                        let started: Vec<usize> = (0..current.pitches.len())
                            .filter(|&index| current.pitch_tie_start(index))
                            .collect();
                        // If the voice ends, another voice can take the tie at the
                        // same beat. A later bar is eligible only at the bar boundary.
                        // A cue note's timeline is padded by hidden rests; its tie goes to
                        // the next cue note in its voice, in this bar or the next.
                        let cue_successor = || {
                            let visible = |notes: &'_ [Note], from: usize| {
                                (from..notes.len())
                                    .find(|&i| !(notes[i].is_rest && notes[i].hidden))
                            };
                            visible(notes, note + 1)
                                .map(|i| (&notes[i], (part, staff, measure, voice, i)))
                                .or_else(|| {
                                    let next = &s.measures.get(measure + 1)?.voices[voice];
                                    visible(next, 0)
                                        .map(|i| (&next[i], (part, staff, measure + 1, voice, i)))
                                })
                        };
                        let successor = if current.is_cue {
                            cue_successor()
                        } else if let Some(next) = notes.get(note + 1) {
                            Some((next, (part, staff, measure, voice, note + 1)))
                        } else if measured_print_active() {
                            let end_beat: f64 = notes[..=note].iter().map(Note::beats).sum();
                            let bar_beats =
                                s.measure_beats(measure, &score.settings.time_signature);
                            let destination = if end_beat < bar_beats - 1e-9 {
                                Some((measure, end_beat))
                            } else if (end_beat - bar_beats).abs() < 1e-9 {
                                Some((measure + 1, 0.0))
                            } else {
                                None
                            };
                            destination.and_then(|(m, beat)| {
                                let bar = s.measures.get(m)?;
                                let own_next = (m != measure)
                                    .then(|| bar.voices[voice].first())
                                    .flatten()
                                    .map(|next| (next, (part, staff, m, voice, 0)));
                                own_next.or_else(|| {
                                    bar.voices
                                        .iter()
                                        .enumerate()
                                        .filter(|(v, _)| *v != voice)
                                        .find_map(|(v, notes)| {
                                            let mut onset = 0.0;
                                            for (index, target) in notes.iter().enumerate() {
                                                let matches = !target.is_rest
                                                    && !target.is_grace
                                                    && !target.is_cue
                                                    && (onset - beat).abs() < 1e-9
                                                    && target.pitches.iter().enumerate().any(
                                                        |(pitch, p)| {
                                                            target.pitch_tie_end(pitch)
                                                                && started.iter().any(|from| {
                                                                    current.pitches[*from].to_midi()
                                                                        == p.to_midi()
                                                                })
                                                        },
                                                    );
                                                if matches {
                                                    return Some((
                                                        target,
                                                        (part, staff, m, v, index),
                                                    ));
                                                }
                                                onset += target.beats();
                                            }
                                            None
                                        })
                                })
                            })
                        } else {
                            s.measures
                                .get(measure + 1)
                                .and_then(|next_measure| next_measure.voices[voice].first())
                                .map(|next| (next, (part, staff, measure + 1, voice, 0)))
                        };
                        let Some((next, next_key, b)) = successor
                            .and_then(|(next, key)| {
                                points.get(&key).map(|&point| (next, key, point))
                            })
                            .filter(|(next, _, _)| !next.is_rest || measured_print_active())
                            .filter(|(next, _, _)| !next.hidden)
                        else {
                            if measured_print_active() {
                                render_outgoing_partial_ties(
                                    body,
                                    current,
                                    a,
                                    &from_offsets,
                                    &started,
                                    row_edges[a.3].1,
                                    space,
                                );
                            }
                            continue;
                        };
                        let to_offsets = pitch_offsets_from_anchor(next, tablature, b.2, space);
                        // Coordinates on another system are in a different horizontal lane.
                        let partial_right_limit = if a.3 == b.3 {
                            (b.0 - glyphs::NOTEHEAD_RX_U * space).min(row_edges[a.3].1)
                        } else {
                            row_edges[a.3].1
                        };
                        let pairs = if next.is_rest {
                            Vec::new()
                        } else {
                            let pairs = tied_pitch_pairs(current, next);
                            if measured_print_active() && next_key.3 != voice {
                                pairs
                                    .into_iter()
                                    .filter(|(_, to)| next.pitch_tie_end(*to))
                                    .collect()
                            } else {
                                pairs
                            }
                        };
                        if pairs.is_empty() && !measured_print_active() {
                            // Preserve the legacy respelled-chord fallback.
                            draw(body, a, b, None);
                            continue;
                        }
                        // In a chord, ties on the upper notes bow up and on the lower notes down.
                        let count = current.pitches.len();
                        let rank = |index: usize| {
                            let midi = current.pitches[index].to_midi();
                            current
                                .pitches
                                .iter()
                                .filter(|pitch| pitch.to_midi() < midi)
                                .count()
                        };
                        for &(from, to) in &pairs {
                            let dy1 = from_offsets.get(from).copied().unwrap_or(0.0);
                            let dy2 = to_offsets.get(to).copied().unwrap_or(0.0);
                            let doubled = 2 * rank(from) + 1;
                            let above = (count > 1 && doubled != count).then_some(doubled > count);
                            draw(
                                body,
                                (a.0, a.1 + dy1, a.2, a.3),
                                (b.0, b.1 + dy2, b.2, b.3),
                                above,
                            );
                        }
                        // A chord member may tie into another voice's chord at the same onset.
                        for from in (0..count).filter(|index| {
                            current.pitch_tie_start(*index)
                                && !pairs.iter().any(|(paired, _)| paired == index)
                        }) {
                            let midi = current.pitches[from].to_midi();
                            let (_, _, next_measure, next_voice, next_index) = next_key;
                            let next_onset: f64 = s.measures[next_measure].voices[next_voice]
                                [..next_index]
                                .iter()
                                .map(Note::beats)
                                .sum();
                            let target = s.measures[next_measure]
                                .voices
                                .iter()
                                .enumerate()
                                .filter(|(other, _)| *other != voice)
                                .flat_map(|(other, notes)| {
                                    notes.iter().enumerate().map(move |(index, note)| {
                                        ((part, staff, next_measure, other, index), note)
                                    })
                                })
                                .find_map(|(key, note)| {
                                    let point = points.get(&key)?;
                                    let to = note.pitches.iter().enumerate().position(
                                        |(index, pitch)| {
                                            !note.is_rest
                                                && pitch.to_midi() == midi
                                                && (!measured_print_active()
                                                    || note.pitch_tie_end(index))
                                        },
                                    )?;
                                    let same_onset = if measured_print_active() {
                                        let onset: f64 = s.measures[next_measure].voices[key.3]
                                            [..key.4]
                                            .iter()
                                            .map(Note::beats)
                                            .sum();
                                        !note.is_grace
                                            && !note.is_cue
                                            && (onset - next_onset).abs() < 1e-9
                                    } else {
                                        (point.0 - b.0).abs() < 0.5 && point.3 == b.3
                                    };
                                    same_onset.then_some((*point, note, to))
                                });
                            let Some((point, note, to)) = target else {
                                if measured_print_active() {
                                    render_outgoing_partial_ties(
                                        body,
                                        current,
                                        a,
                                        &from_offsets,
                                        &[from],
                                        partial_right_limit,
                                        space,
                                    );
                                }
                                continue;
                            };
                            let dy1 = from_offsets.get(from).copied().unwrap_or(0.0);
                            let dy2 = pitch_offsets_from_anchor(note, tablature, point.2, space)
                                .get(to)
                                .copied()
                                .unwrap_or(0.0);
                            let doubled = 2 * rank(from) + 1;
                            let above = (count > 1 && doubled != count).then_some(doubled > count);
                            draw(
                                body,
                                (a.0, a.1 + dy1, a.2, a.3),
                                (point.0, point.1 + dy2, point.2, point.3),
                                above,
                            );
                        }
                    }
                }
            }
        }
    }
    for (part, p) in score.parts.iter().enumerate() {
        for (staff, s) in p.staves.iter().enumerate() {
            for (measure, bar) in s.measures.iter().enumerate() {
                for (voice, notes) in bar.voices.iter().enumerate() {
                    for (index, note) in notes.iter().enumerate() {
                        if note.is_rest || !note.pitch_incoming_partial_ties.contains(&true) {
                            continue;
                        }
                        let Some(&(x, y, stem_up, row)) =
                            points.get(&(part, staff, measure, voice, index))
                        else {
                            continue;
                        };
                        let offsets =
                            pitch_offsets_from_anchor(note, s.tablature.as_ref(), stem_up, space);
                        for (pitch_index, incoming) in note
                            .pitch_incoming_partial_ties
                            .iter()
                            .copied()
                            .enumerate()
                            .take(note.pitches.len())
                        {
                            if !incoming {
                                continue;
                            }
                            let rank = note
                                .pitches
                                .iter()
                                .filter(|pitch| {
                                    pitch.to_midi() < note.pitches[pitch_index].to_midi()
                                })
                                .count();
                            let doubled = 2 * rank + 1;
                            let above = if note.pitches.len() > 1 && doubled != note.pitches.len() {
                                doubled > note.pitches.len()
                            } else {
                                !stem_up
                            };
                            let y = y
                                + offsets.get(pitch_index).copied().unwrap_or(0.0)
                                + if above { -0.45 * space } else { 0.45 * space };
                            let end = x - glyphs::NOTEHEAD_RX_U * space;
                            let left = measure_lefts
                                .get(&(row, measure))
                                .copied()
                                .unwrap_or(end - 1.5 * space);
                            let start = (end - 1.5 * space).max(left + 0.12 * space);
                            write_tie_curve(body, start, y, end, y, above, space);
                        }
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_span_segment(
    body: &mut String,
    span: &SpanMark,
    x1: f32,
    y1: f32,
    up: bool,
    slur_above: Option<bool>,
    x2: f32,
    space: f32,
    start: bool,
    progress: (f32, f32),
) {
    // The first segment of a pedal or ottava that continues on a later system
    // carries its "Ped." or "8va" label, like a span within one system.
    if start && matches!(span, SpanMark::Pedal { .. } | SpanMark::Ottava { .. }) {
        render_same_row_span(body, span, x1, y1, up, x2, y1, up, space, None, None);
        return;
    }
    match span {
        SpanMark::Hairpin {
            kind,
            start: start_addr,
            end,
        } => {
            let y = y1;
            let crescendo = matches!(kind, acorde_core::HairpinKind::Crescendo);
            let half_width = |t: f32| 0.45 * space * if crescendo { t } else { 1.0 - t };
            write_hairpin_wedge(
                body,
                x1,
                x2,
                y,
                (half_width(progress.0), half_width(progress.1)),
                space,
                true,
                (start_addr, end),
            );
        }
        SpanMark::Slur { .. } => {
            let above = slur_above.unwrap_or(!up);
            let side = if above { -1.0 } else { 1.0 };
            let anchor_y = y1 + side * 0.65 * space;
            let (start_x, end_x) = if start {
                (x1 + 0.3 * space, x2)
            } else {
                (x1, x2 - 0.3 * space)
            };
            let control_y = anchor_y + side * 1.8 * space;
            render_slur_ribbon(
                body,
                start_x,
                anchor_y,
                (start_x + end_x) / 2.0,
                control_y,
                end_x,
                anchor_y,
                above,
                space,
            );
        }
        SpanMark::TrillLine { .. } => {
            render_curve(body, "acorde-trill-line", x1, y1, x2, y1, up, space)
        }
        SpanMark::Glissando { .. } => {
            render_curve(body, "acorde-glissando", x1, y1, x2, y1, up, space)
        }
        SpanMark::Pedal { .. } => {
            let y = y1 + 2.0 * space;
            let _ = write!(
                body,
                r#"<g class="acorde-pedal" data-continuation="true" data-above="false"><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/></g>"#,
                f(x1),
                f(y),
                f(x2),
                f(y),
                f(0.06 * space)
            );
        }
        SpanMark::Ottava { kind, .. } => {
            let y = y1
                + (if matches!(
                    kind,
                    acorde_core::OttavaKind::Va8 | acorde_core::OttavaKind::Ma15
                ) {
                    -5.8
                } else {
                    1.5
                }) * space;
            let _ = write!(
                body,
                r#"<line class="acorde-ottava" data-continuation="true" data-above="{}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}" stroke-dasharray="{},{}"/>"#,
                y < y1,
                // Start after the clef, clear of the system's measure number.
                f((x1 + OTTAVA_CONTINUATION_INDENT_U * space).min(x2)),
                f(y - SPAN_LABEL_LINE_RAISE_U * space),
                f(x2),
                f(y - SPAN_LABEL_LINE_RAISE_U * space),
                f(0.06 * space),
                f(0.3 * space),
                f(0.2 * space)
            );
        }
        SpanMark::Harmony { .. } => {
            let y = y1 - 6.8 * space;
            let _ = write!(
                body,
                r#"<line class="acorde-harmony-extender" data-continuation="true" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(x1),
                f(y),
                f(x2),
                f(y),
                f(0.07 * space)
            );
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn render_curve(
    body: &mut String,
    class: &str,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    above: bool,
    space: f32,
) {
    let y = if above {
        y1.min(y2) - space
    } else {
        y1.max(y2) + space
    };
    let bend = if above { -0.8 * space } else { 0.8 * space };
    let _ = write!(
        body,
        r#"<path class="{}" d="M {},{} Q {},{} {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
        class,
        f(x1),
        f(y1),
        f((x1 + x2) / 2.0),
        f(y + bend),
        f(x2),
        f(y2),
        f(0.08 * space)
    );
}

/// A closed, tapered bow remains visible at print scale without square stroke
/// ends. The two coincident endpoints taper to zero; the inner control stays
/// toward the noteheads, leaving the thickest part near the middle.
#[allow(clippy::too_many_arguments)]
fn render_slur_ribbon(
    body: &mut String,
    x1: f32,
    y1: f32,
    control_x: f32,
    control_y: f32,
    x2: f32,
    y2: f32,
    above: bool,
    space: f32,
) {
    // The inner edge sits 0.36 spaces inside the outer one, across the slur's chord
    // rather than straight down: a steep slur, as from a bass note up to the next
    // note of its voice on the treble staff (Brahms, "Mein wundes Herz", bars
    // 20-22, v102 print holdout), otherwise thinned to a hairline.
    let (dx, dy) = (x2 - x1, y2 - y1);
    let length = dx.hypot(dy);
    let (mut nx, mut ny) = if length > f32::EPSILON {
        (-dy / length, dx / length)
    } else {
        (0.0, 1.0)
    };
    // Point the offset from the control point towards the chord.
    let (mx, my) = ((x1 + x2) / 2.0 - control_x, (y1 + y2) / 2.0 - control_y);
    let inward = if mx * nx + my * ny == 0.0 {
        if above { ny > 0.0 } else { ny < 0.0 }
    } else {
        mx * nx + my * ny > 0.0
    };
    if !inward {
        nx = -nx;
        ny = -ny;
    }
    let inner_x = control_x + 0.36 * space * nx;
    let inner_y = control_y + 0.36 * space * ny;
    let _ = write!(
        body,
        r#"<path class="acorde-slur" d="M {},{} Q {},{} {},{} Q {},{} {},{} Z" fill="black"/>"#,
        f(x1),
        f(y1),
        f(control_x),
        f(control_y),
        f(x2),
        f(y2),
        f(inner_x),
        f(inner_y),
        f(x1),
        f(y1),
    );
}

/// The y-coordinate of a note's stem-side notehead (for chords: whichever pitch is
/// "outermost" in the stem direction — the same pitch `render_pitched_note` attaches the
/// stem to). Used for beam planning, which needs this before any note is actually drawn.
fn note_attach_y(
    note: &Note,
    clef_bottom: i32,
    stem_up: bool,
    staff_bottom_y: f32,
    space: f32,
) -> f32 {
    let positions: Vec<i32> = note
        .pitches
        .iter()
        .map(|p| geometry::staff_position(&p.step, p.octave, clef_bottom))
        .collect();
    let outer = if stem_up {
        positions.iter().copied().min().unwrap_or(0)
    } else {
        positions.iter().copied().max().unwrap_or(0)
    };
    staff_bottom_y + geometry::position_y(outer, space)
}

/// The outer head closest to the beam, as opposed to the visible stem's starting head.
fn note_beam_head_y(
    note: &Note,
    clef_bottom: i32,
    stem_up: bool,
    staff_bottom_y: f32,
    space: f32,
) -> f32 {
    note_attach_y(note, clef_bottom, !stem_up, staff_bottom_y, space)
}

/// Return the rendered anchor point for a note, including authored placement offsets.
///
/// All note-connected geometry (hit-test metadata, lyrics, tuplets, stems, and annotations)
/// must use this helper so a MusicXML placement edit cannot leave one connected element behind.
fn note_anchor_y(
    note: &Note,
    clef_bottom: i32,
    stem_up: bool,
    staff_bottom_y: f32,
    space: f32,
    tablature: Option<&acorde_core::TablatureConfig>,
) -> f32 {
    let base = if note.is_rest {
        staff_bottom_y - 2.0 * space
    } else if let Some(tab) = tablature {
        tab_note_y(note, tab, staff_bottom_y, space)
    } else {
        note_attach_y(note, clef_bottom, stem_up, staff_bottom_y, space)
    };
    base + note_placement_offsets_u(note).1 * space
}

#[allow(clippy::too_many_arguments)]
fn render_note(
    body: &mut String,
    note: &Note,
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    note_idx: usize,
    clef: &Clef,
    clef_bottom: i32,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    voice_stem_up: bool,
    beam_tip: Option<f32>,
    interactive: bool,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    opening_accidental_offset: f32,
    tablature: Option<&acorde_core::TablatureConfig>,
    tablature_rhythm_display: TablatureRhythmDisplay,
    tablature_fret_mark_style: acorde_core::TablatureFretMarkStyle,
) -> Result<(), RenderError> {
    let (_, offset_y) = note_placement_offsets_u(note);
    let placed_staff_bottom_y = staff_bottom_y + offset_y * space;
    let addr = format!("{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}");
    let kind = if note.is_rest { "rest" } else { "note" };
    let mut special_class = String::new();
    if note.is_grace {
        special_class.push_str(" acorde-grace");
    }
    if note.is_cue {
        special_class.push_str(" acorde-cue");
    }
    // A hidden note or rest keeps its place (and its hit target when interactive) but draws
    // nothing; a host stylesheet can show `.acorde-hidden` greyed out while editing.
    let hidden = if note.hidden {
        special_class.push_str(" acorde-hidden");
        " visibility=\"hidden\""
    } else {
        ""
    };
    if note.is_unpitched {
        special_class.push_str(" acorde-unpitched");
        special_class.push_str(" acorde-percussion-notehead-");
        special_class.push_str(
            crate::percussion_notehead_resource_id(&note.note_head)
                .trim_start_matches("acorde-percussion-notehead-"),
        );
    }
    let stem_up = note.stem_up.unwrap_or(voice_stem_up);
    let anchor_y = note_anchor_y(note, clef_bottom, stem_up, staff_bottom_y, space, tablature);
    let transform = if note.is_grace || note.is_cue {
        format!(
            " transform=\"translate({} {}) scale({GRACE_SCALE}) translate({} {})\"",
            f(x),
            f(anchor_y),
            f(-x),
            f(-anchor_y)
        )
    } else {
        String::new()
    };
    let mut g = String::new();
    if interactive || measured_print_active() {
        let _ = write!(
            g,
            r#"<g class="acorde-{kind}{special_class}" data-acorde-kind="{kind}" data-part="{part}" data-staff="{staff}" data-measure="{measure_idx}" data-voice="{voice_idx}" data-note="{note_idx}" data-note-addr="{addr}"{unpitched}{instrument_id}{percussion_head}{transform}{hidden}>"#,
            unpitched = if note.is_unpitched {
                " data-acorde-unpitched=\"true\""
            } else {
                ""
            },
            instrument_id = note
                .instrument_id
                .as_deref()
                .map(|id| format!(" data-acorde-instrument-id=\"{}\"", escape_xml(id)))
                .unwrap_or_default(),
            percussion_head = if note.is_unpitched {
                format!(
                    " data-acorde-percussion-notehead=\"{}\"",
                    crate::percussion_notehead_resource_id(&note.note_head)
                )
            } else {
                String::new()
            },
        );
    } else {
        let _ = write!(
            g,
            r#"<g class="acorde-{kind}{special_class}"{transform}{hidden}>"#
        );
    }
    body.push_str(&g);

    render_note_content(
        body,
        note,
        part,
        staff,
        measure_idx,
        voice_idx,
        note_idx,
        clef,
        clef_bottom,
        x,
        placed_staff_bottom_y,
        anchor_y,
        space,
        stem_up,
        beam_tip,
        interactive,
        mandatory,
        courtesy,
        opening_accidental_offset,
        tablature,
        tablature_rhythm_display,
        tablature_fret_mark_style,
    )?;
    if !measured_print_active()
        && tablature.is_none()
        && !note.is_rest
        && !note.is_unpitched
        && let Some(upward) = note.arpeggiate
    {
        write_arpeggio(
            body,
            note,
            clef_bottom,
            x,
            placed_staff_bottom_y,
            space,
            upward,
        );
    }

    body.push_str("</g>");
    Ok(())
}

/// A rolled-chord wavy line left of the chord (and its accidentals), a little beyond its outer
/// noteheads, with an arrowhead at the foot for a downward roll.
fn write_arpeggio(
    body: &mut String,
    note: &Note,
    clef_bottom: i32,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    upward: bool,
) {
    let ys: Vec<f32> = note
        .pitches
        .iter()
        .map(|pitch| {
            staff_bottom_y
                + geometry::position_y(
                    geometry::staff_position(&pitch.step, pitch.octave, clef_bottom),
                    space,
                )
        })
        .collect();
    let (Some(top), Some(bottom)) = (
        ys.iter().copied().reduce(f32::min),
        ys.iter().copied().reduce(f32::max),
    ) else {
        return;
    };
    let (top, bottom) = (top - 0.6 * space, bottom + 0.6 * space);
    let line_x = x - (glyphs::NOTEHEAD_RX_U + 0.45 + accidental_footprint_u(note)) * space;
    write_arpeggio_span(body, line_x, top, bottom, upward, space);
}

fn write_arpeggio_span(
    body: &mut String,
    line_x: f32,
    top: f32,
    bottom: f32,
    upward: bool,
    space: f32,
) {
    let half_wave = 0.25 * space;
    let mut d = format!("M {} {}", f(line_x), f(top));
    let mut y = top;
    let mut side = 1.0;
    while y + half_wave < bottom {
        y += half_wave;
        let _ = write!(d, " L {} {}", f(line_x + side * 0.18 * space), f(y));
        side = -side;
    }
    let _ = write!(d, " L {} {}", f(line_x), f(bottom));
    let _ = write!(
        body,
        r#"<path class="acorde-arpeggio" d="{d}" fill="none" stroke="black" stroke-width="{}" stroke-linejoin="round"/>"#,
        f(0.12 * space)
    );
    if !upward {
        let _ = write!(
            body,
            r#"<path class="acorde-arpeggio-arrow" d="M {} {} L {} {} L {} {} Z" fill="black"/>"#,
            f(line_x - 0.3 * space),
            f(bottom - 0.5 * space),
            f(line_x + 0.3 * space),
            f(bottom - 0.5 * space),
            f(line_x),
            f(bottom + 0.1 * space)
        );
    }
}

/// MusicXML numbers join simultaneous rolled chords, including endpoints on
/// different staves. Use final note geometry so clefs and cross-staff placement
/// cannot shorten a group to the first chord member.
fn render_grouped_arpeggios(body: &mut String, score: &Score, points: &NotePointMap, space: f32) {
    struct Member {
        left: f32,
        top: f32,
        bottom: f32,
        group: Option<(u16, bool)>,
    }
    let mut onsets: std::collections::BTreeMap<(usize, usize, i64, i64), Vec<Member>> =
        std::collections::BTreeMap::new();
    for (p, part) in score.parts.iter().enumerate() {
        for (s, staff) in part.staves.iter().enumerate() {
            for (m, measure) in staff.measures.iter().enumerate() {
                if staff.tablature_at(m).is_some() {
                    continue;
                }
                for (v, voice) in measure.voices.iter().enumerate() {
                    let mut beat = 0.0_f64;
                    for (i, note) in voice.iter().enumerate() {
                        let start = beat;
                        beat += note.beats();
                        if note.hidden || note.is_rest || note.is_unpitched {
                            continue;
                        }
                        let Some(&(x, y, stem_up, _)) = points.get(&(p, s, m, v, i)) else {
                            continue;
                        };
                        let positions: Vec<_> = note
                            .pitches
                            .iter()
                            .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
                            .collect();
                        let Some(reference) = (if stem_up {
                            positions.iter().min()
                        } else {
                            positions.iter().max()
                        }) else {
                            continue;
                        };
                        let mut top = f32::INFINITY;
                        let mut bottom = f32::NEG_INFINITY;
                        for position in positions.iter() {
                            let py = y - (*position - *reference) as f32 * 0.5 * space;
                            top = top.min(py);
                            bottom = bottom.max(py);
                        }
                        let key = (
                            p,
                            m,
                            (start * 1_000_000.0).round() as i64,
                            if note.is_grace {
                                (x * 100.0).round() as i64
                            } else {
                                0
                            },
                        );
                        onsets.entry(key).or_default().push(Member {
                            left: x
                                - (glyphs::NOTEHEAD_RX_U + 0.45 + accidental_footprint_u(note))
                                    * space,
                            top,
                            bottom,
                            group: note
                                .arpeggiate
                                .map(|up| (note.arpeggio_number.unwrap_or(1), up)),
                        });
                    }
                }
            }
        }
    }
    for ((part, measure, _, _), members) in onsets {
        let mut groups = std::collections::BTreeMap::<(u16, bool), (f32, f32, f32)>::new();
        for member in &members {
            if let Some(group) = member.group {
                let bounds =
                    groups
                        .entry(group)
                        .or_insert((member.left, member.top, member.bottom));
                bounds.0 = bounds.0.min(member.left);
                bounds.1 = bounds.1.min(member.top);
                bounds.2 = bounds.2.max(member.bottom);
            }
        }
        for ((number, upward), (mut left, top, bottom)) in groups {
            for member in &members {
                if member.top <= bottom && member.bottom >= top {
                    left = left.min(member.left);
                }
            }
            let _ = write!(
                body,
                r#"<g data-arpeggio-number="{number}" data-part="{part}" data-measure="{measure}">"#
            );
            write_arpeggio_span(
                body,
                left,
                top - 0.6 * space,
                bottom + 0.6 * space,
                upward,
                space,
            );
            body.push_str("</g>");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_note_content(
    body: &mut String,
    note: &Note,
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    note_idx: usize,
    clef: &Clef,
    clef_bottom: i32,
    x: f32,
    placed_staff_bottom_y: f32,
    anchor_y: f32,
    space: f32,
    stem_up: bool,
    beam_tip: Option<f32>,
    interactive: bool,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    opening_accidental_offset: f32,
    tablature: Option<&acorde_core::TablatureConfig>,
    tablature_rhythm_display: TablatureRhythmDisplay,
    tablature_fret_mark_style: acorde_core::TablatureFretMarkStyle,
) -> Result<(), RenderError> {
    if note.is_rest {
        render_rest(
            body,
            &note.duration,
            note.dot_count,
            x,
            placed_staff_bottom_y,
            space,
            tablature.map_or(5, |tab| tab.lines),
        );
    } else if let Some(tab) = tablature {
        validate_tab_note(note, tab, space)?;
        render_tab_note(
            body,
            note,
            tab,
            x,
            placed_staff_bottom_y,
            space,
            interactive,
            tablature_rhythm_display,
            tablature_fret_mark_style,
            stem_up,
        );
        render_note_annotations(body, note, x, anchor_y, stem_up, space);
    } else {
        render_pitched_note(
            body,
            note,
            part,
            staff,
            measure_idx,
            voice_idx,
            note_idx,
            clef,
            clef_bottom,
            x,
            placed_staff_bottom_y,
            space,
            stem_up,
            beam_tip,
            mandatory,
            courtesy,
            opening_accidental_offset,
        )?;
        render_note_annotations(body, note, x, anchor_y, stem_up, space);
        if note.grace_slash {
            let y1 = anchor_y - if stem_up { 1.8 } else { -1.8 } * space;
            let y2 = anchor_y + if stem_up { 0.4 } else { -0.4 } * space;
            let _ = write!(
                body,
                r#"<line class="acorde-grace-slash" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(x - 0.5 * space),
                f(y1),
                f(x + 0.5 * space),
                f(y2),
                f(0.1 * space)
            );
        }
    }
    Ok(())
}

fn validate_tab_note(
    note: &Note,
    tab: &acorde_core::TablatureConfig,
    space: f32,
) -> Result<(), RenderError> {
    if tab.lines == 0 {
        return Err(RenderError::InvalidTabPosition {
            string: 0,
            lines: tab.lines,
        });
    }
    let positions = if !note.tab_positions.is_empty() {
        note.tab_positions.as_slice()
    } else {
        note.tab_position.as_slice()
    };
    for position in positions {
        if position.string == 0 || position.string > tab.lines {
            return Err(RenderError::InvalidTabPosition {
                string: position.string,
                lines: tab.lines,
            });
        }
    }
    let total_width = positions
        .iter()
        .map(|position| tab_fret_metrics(position.fret).advance_units * space)
        .sum::<f32>()
        + tab_fret_metrics(0).side_gap_units * space * positions.len().saturating_sub(1) as f32;
    if !total_width.is_finite() {
        return Err(RenderError::TabMetricsOverflow);
    }
    Ok(())
}

fn tab_note_y(note: &Note, tab: &acorde_core::TablatureConfig, bottom_y: f32, space: f32) -> f32 {
    let string = note
        .tab_positions
        .first()
        .or(note.tab_position.as_ref())
        .map(|position| position.string)
        .or(note.string_number)
        .unwrap_or(1)
        .clamp(1, tab.lines.max(1));
    bottom_y - f32::from(tab.lines.saturating_sub(string)) * space
}

/// Draw the deliberately simple rhythm layer for a tablature staff.
///
/// Beam grouping remains a logical-layout concern. This layer keeps each fret
/// independently readable and supplies the stem/flag information required by
/// the selected presentation policy without changing the score's durations.
fn render_tab_rhythm(
    body: &mut String,
    note: &Note,
    x: f32,
    anchor_y: f32,
    space: f32,
    stem_up: bool,
) {
    if matches!(
        note.duration,
        Duration::Whole | Duration::Breve | Duration::Longa
    ) {
        return;
    }
    let (stem, tip_y) = glyphs::stem(x, anchor_y, space, stem_up);
    body.push_str(&stem.replace("acorde-stem", "acorde-tab-rhythm-stem"));
    let flag_count = match note.duration {
        Duration::Eighth => 1,
        Duration::Sixteenth => 2,
        Duration::ThirtySecond => 3,
        Duration::SixtyFourth => 4,
        Duration::HundredTwentyEighth => 5,
        _ => 0,
    };
    if flag_count > 0 {
        body.push_str(r#"<g class="acorde-tab-rhythm-flag">"#);
        let direction = if stem_up { 1.0 } else { -1.0 };
        let stem_x_offset = if stem_up {
            glyphs::NOTEHEAD_RX_U * space * 0.92
        } else {
            -glyphs::NOTEHEAD_RX_U * space * 0.92
        };
        if let Some(glyph) = smufl::flags(x + stem_x_offset, tip_y, space, stem_up, flag_count) {
            body.push_str(&glyph);
        } else {
            for flag in 0..flag_count {
                body.push_str(&glyphs::flag(
                    x + stem_x_offset,
                    tip_y + direction * flag as f32 * 0.45 * space,
                    space,
                    stem_up,
                ));
            }
        }
        body.push_str("</g>");
    }
}

#[allow(clippy::too_many_arguments)]
fn render_tab_note(
    body: &mut String,
    note: &Note,
    tab: &acorde_core::TablatureConfig,
    x: f32,
    bottom_y: f32,
    space: f32,
    interactive: bool,
    rhythm_display: TablatureRhythmDisplay,
    fret_mark_style: acorde_core::TablatureFretMarkStyle,
    stem_up: bool,
) {
    let positions = if !note.tab_positions.is_empty() {
        note.tab_positions.as_slice()
    } else {
        note.tab_position.as_slice()
    };
    if positions.is_empty() {
        let y = tab_note_y(note, tab, bottom_y, space) + 0.38 * space;
        write_annotation_text(body, "acorde-tab-missing", "?", x, y, space, false);
    } else {
        // Multiple positions can belong to one chord pitch. Keep their semantic string order,
        // and allocate width from the rendered digit count so two-digit frets cannot overlap.
        // These are conservative font-independent metrics; host typography remains separate.
        let glyph_widths: Vec<f32> = positions
            .iter()
            .map(|position| tab_fret_metrics(position.fret).advance_units * space)
            .collect();
        let gap = tab_fret_metrics(0).side_gap_units * space;
        let total_width =
            glyph_widths.iter().sum::<f32>() + gap * glyph_widths.len().saturating_sub(1) as f32;
        let mut cursor = x - total_width / 2.0;
        for (position, glyph_width) in positions.iter().zip(glyph_widths) {
            let y = bottom_y - f32::from(tab.lines.saturating_sub(position.string)) * space
                + 0.38 * space;
            write_tab_fret_text(
                body,
                position,
                cursor + glyph_width / 2.0,
                y,
                space,
                interactive,
                fret_mark_style,
                note.note_head == acorde_core::NoteHead::X,
            );
            cursor += glyph_width + gap;
        }
    }
    if matches!(rhythm_display, TablatureRhythmDisplay::Stems) && !note.is_rest {
        render_tab_rhythm(
            body,
            note,
            x,
            tab_note_y(note, tab, bottom_y, space),
            space,
            stem_up,
        );
    }
    let y = tab_note_y(note, tab, bottom_y, space) + 0.38 * space;
    let fingerings = if note.fingerings.is_empty() {
        note.fingering.map(|fingering| fingering.to_string())
    } else {
        Some(
            note.fingerings
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join("/"),
        )
    };
    if let Some(fingerings) = fingerings {
        write_annotation_text(
            body,
            "acorde-tab-fingering",
            &fingerings,
            x,
            y - 2.0 * space,
            space,
            false,
        );
    }
    render_tab_bend(body, note, tab, x, bottom_y, space, interactive);
    if let Some(label) = guitar_technique_label(note) {
        write_annotation_text(
            body,
            "acorde-tab-technique",
            &label,
            x,
            y - 1.15 * space,
            space,
            true,
        );
    }
    for (pitch_index, pitch) in note.pitches.iter().enumerate() {
        if pitch.microtone_cents != 0 {
            write_microtone_marker(
                body,
                x + (0.65 + pitch_index as f32 * 0.55) * space,
                y - 3.35 * space,
                space,
                pitch_index,
                pitch.microtone_cents,
            );
        }
    }
}

fn render_tab_bend(
    body: &mut String,
    note: &Note,
    tab: &acorde_core::TablatureConfig,
    x: f32,
    bottom_y: f32,
    space: f32,
    interactive: bool,
) {
    if !matches!(
        note.guitar_technique,
        Some(acorde_core::GuitarTechnique::Bend)
    ) {
        return;
    }
    let y = tab_note_y(note, tab, bottom_y, space);
    if !note.guitar_bend_curve.is_empty() {
        let start = x - 0.35 * space;
        let end = x + 0.65 * space;
        let mut path = String::new();
        for (index, point) in note.guitar_bend_curve.iter().enumerate() {
            let progress = f32::from(point.position_per_mille) / 1000.0;
            let px = start + (end - start) * progress;
            let py = y - 0.35 * space - f32::from(point.alter_cents) / 100.0 * 0.6 * space;
            let _ = if index == 0 {
                write!(path, "M {},{}", f(px), f(py))
            } else {
                write!(path, " L {},{}", f(px), f(py))
            };
        }
        let attributes = if interactive {
            r#" data-acorde-kind="tab-bend" data-bend-curve="multi-point""#
        } else {
            ""
        };
        let _ = write!(
            body,
            r#"<path class="acorde-tab-bend acorde-tab-bend-curve" data-technique="bend"{} d="{}" fill="none" stroke="black" stroke-width="{}"/>"#,
            attributes,
            path,
            f(0.08 * space)
        );
        return;
    }
    let cents = note.guitar_bend_alter_cents.unwrap_or(100);
    let rise = (0.9 + f32::from(cents.unsigned_abs()) / 200.0 * 0.6).clamp(0.9, 2.4) * space;
    let start = x - 0.35 * space;
    let end = x + 0.65 * space;
    let attributes = if interactive {
        format!(" data-acorde-kind=\"tab-bend\" data-bend-cents=\"{cents}\"")
    } else {
        String::new()
    };
    let _ = write!(
        body,
        r#"<path class="acorde-tab-bend" data-technique="bend"{} d="M {},{} Q {},{} {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
        attributes,
        f(start),
        f(y - 0.35 * space),
        f(x + 0.1 * space),
        f(y - rise),
        f(end),
        f(y - rise * 0.82),
        f(0.08 * space)
    );
}

#[allow(clippy::too_many_arguments)]
fn write_tab_fret_text(
    body: &mut String,
    position: &acorde_core::TabPosition,
    x: f32,
    y: f32,
    space: f32,
    interactive: bool,
    fret_mark_style: acorde_core::TablatureFretMarkStyle,
    dead_note: bool,
) {
    // A dead (muted) note is written "X" on its string, as in Guitar Pro, alphaTab and MuseScore.
    let fret_label = if dead_note {
        "X".to_string()
    } else {
        tab_fret_label(position.fret, fret_mark_style)
    };
    let attributes = if interactive {
        format!(
            " data-acorde-kind=\"tab-fret\" data-string=\"{}\" data-fret=\"{}\"",
            position.string, position.fret
        )
    } else {
        String::new()
    };
    let _ = write!(
        body,
        // A white halo (stroke painted under the fill) knocks the string line out behind the
        // digits, as tablature engravers and alphaTab/MuseScore do.
        r#"<text class="acorde-tab-fret" x="{}" y="{}" text-anchor="middle" font-family="serif" font-size="{}" stroke="white" stroke-width="{}" paint-order="stroke"{}>{}</text>"#,
        f(x),
        f(y),
        f(0.72 * space),
        f(0.3 * space),
        attributes,
        escape_xml(&fret_label)
    );
}

fn tab_fret_label(fret: u8, style: acorde_core::TablatureFretMarkStyle) -> String {
    match style {
        acorde_core::TablatureFretMarkStyle::Arabic => fret.to_string(),
        acorde_core::TablatureFretMarkStyle::RomanUpper => roman_fret(fret, false),
        acorde_core::TablatureFretMarkStyle::RomanLower => roman_fret(fret, true),
        _ => fret.to_string(),
    }
}

fn roman_fret(fret: u8, lowercase: bool) -> String {
    if fret == 0 {
        return "0".to_string();
    }
    let mut value = fret;
    let mut label = String::new();
    for &(amount, numeral) in &[
        (100u8, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while value >= amount {
            label.push_str(numeral);
            value -= amount;
        }
    }
    if lowercase {
        label.to_ascii_lowercase()
    } else {
        label
    }
}

fn guitar_technique_label(note: &Note) -> Option<String> {
    note.guitar_technique
        .as_ref()
        .map(|technique| match technique {
            acorde_core::GuitarTechnique::Bend => note
                .guitar_bend_alter_cents
                .map_or_else(|| "bend".to_owned(), |cents| format!("bend {cents:+}c")),
            acorde_core::GuitarTechnique::Slide => "slide".to_owned(),
            acorde_core::GuitarTechnique::HammerOn => "h".to_owned(),
            acorde_core::GuitarTechnique::PullOff => "p".to_owned(),
            _ => "technique".to_owned(),
        })
}

/// Connect adjacent tablature events after every voice has produced stable note anchors. This
/// lets simultaneous voice connections share one deterministic collision pass instead of being
/// emitted independently while each voice is traversed.
#[allow(clippy::too_many_arguments)]
fn render_measure_tab_technique_connections(
    body: &mut String,
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    space: f32,
    note_points: &NotePointMap,
    annotation_obstacles: &[acorde_layout::GlyphPlacement],
) -> Result<(), RenderError> {
    let mut segments = Vec::new();
    for (voice_idx, notes) in measure.voices.iter().enumerate() {
        for note_index in 1..notes.len() {
            let previous = &notes[note_index - 1];
            let current = &notes[note_index];
            if previous.is_rest
                || current.is_rest
                || !has_tab_position(previous)
                || !has_tab_position(current)
            {
                continue;
            }
            let Some(technique) = current.guitar_technique.as_ref() else {
                continue;
            };
            if !matches!(
                technique,
                acorde_core::GuitarTechnique::Slide
                    | acorde_core::GuitarTechnique::HammerOn
                    | acorde_core::GuitarTechnique::PullOff
            ) {
                continue;
            }
            let Some(&(x1, anchor_y1, _, _)) =
                note_points.get(&(part, staff, measure_idx, voice_idx, note_index - 1))
            else {
                continue;
            };
            let Some(&(x2, anchor_y2, _, _)) =
                note_points.get(&(part, staff, measure_idx, voice_idx, note_index))
            else {
                continue;
            };
            let start = x1 + 0.2 * space;
            let end = x2 - 0.2 * space;
            if !start.is_finite() || !end.is_finite() || end <= start {
                continue;
            }
            let previous_positions = tab_positions(previous);
            let current_positions = tab_positions(current);
            let previous_anchor = tab_anchor_string(previous);
            let current_anchor = tab_anchor_string(current);
            for (index, current_position) in current_positions.iter().enumerate() {
                let Some(previous_position) = previous_positions
                    .iter()
                    .find(|candidate| candidate.string == current_position.string)
                    .or_else(|| {
                        (previous_positions.len() == current_positions.len())
                            .then(|| previous_positions.get(index))
                            .flatten()
                    })
                else {
                    continue;
                };
                let y1 = anchor_y1
                    + (i16::from(previous_position.string) - i16::from(previous_anchor)) as f32
                        * space;
                let y2 = anchor_y2
                    + (i16::from(current_position.string) - i16::from(current_anchor)) as f32
                        * space;
                segments.push(tab_technique::OwnedSegment {
                    technique: technique.clone(),
                    string: current_position.string,
                    start_addr: format!(
                        "{part}:{staff}:{measure_idx}:{voice_idx}:{}",
                        note_index - 1
                    ),
                    end_addr: format!("{part}:{staff}:{measure_idx}:{voice_idx}:{note_index}"),
                    start,
                    y1,
                    end,
                    y2,
                });
            }
        }
    }
    let offsets = tab_technique::resolve_lane_offsets(&segments, space, annotation_obstacles)?;
    for (segment, offset) in segments.into_iter().zip(offsets) {
        render_tab_technique_segment(
            body,
            &segment.technique,
            TabTechniqueSegment {
                string: segment.string,
                start_addr: &segment.start_addr,
                end_addr: &segment.end_addr,
                start: segment.start,
                y1: segment.y1 + offset,
                end: segment.end,
                y2: segment.y2 + offset,
                space,
            },
        );
    }
    Ok(())
}

fn tab_positions(note: &Note) -> &[acorde_core::TabPosition] {
    if note.tab_positions.is_empty() {
        note.tab_position.as_slice()
    } else {
        note.tab_positions.as_slice()
    }
}

#[cfg(test)]
#[allow(dead_code)]
struct OwnedTabTechniqueSegment {
    technique: acorde_core::GuitarTechnique,
    string: u8,
    start_addr: String,
    end_addr: String,
    start: f32,
    y1: f32,
    end: f32,
    y2: f32,
}

#[cfg(test)]
fn resolve_tab_technique_lane_offsets(
    segments: &[OwnedTabTechniqueSegment],
    space: f32,
    obstacles: &[acorde_layout::GlyphPlacement],
) -> Result<Vec<f32>, RenderError> {
    if segments.len() < 2 && obstacles.is_empty() {
        return Ok(vec![0.0; segments.len()]);
    }
    let original_y: Vec<f32> = segments
        .iter()
        .map(|segment| (segment.y1 + segment.y2) / 2.0)
        .collect();
    let obstacle_count = obstacles.len();
    let (mut placements, mut classes, mut directions) = collision::fixed_obstacles(obstacles);
    placements.extend(
        segments
            .iter()
            .enumerate()
            .map(|(index, segment)| {
                let mut value = acorde_layout::GlyphPlacement::default();
                value.resource_key = format!("tab-technique:{index}");
                value.metrics = {
                    let mut value = acorde_layout::GlyphMetrics::default();
                    value.advance_mm = 0.0;
                    value.left_mm = segment.start;
                    value.top_mm = -0.35 * space;
                    value.width_mm = (segment.end - segment.start).abs().max(0.1 * space);
                    value.height_mm = 0.7 * space;
                    value
                };
                value.x_mm = 0.0;
                value.y_mm = original_y[index];
                value.priority = 1;
                value
            })
            .collect::<Vec<_>>(),
    );
    classes.extend(vec![
        acorde_layout::GlyphCollisionClass::Annotation;
        segments.len()
    ]);
    directions.extend(vec![
        acorde_layout::GlyphCollisionDirection::Up;
        segments.len()
    ]);
    acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .map_err(|_| RenderError::InvalidNotePlacement {
        field: "tablature technique collision",
    })?;
    Ok(placements
        .into_iter()
        .skip(obstacle_count)
        .zip(original_y)
        .map(|(placement, original_y)| placement.y_mm - original_y)
        .collect())
}

/// Render tab techniques between the last note of one measure and the first note of the next.
/// System breaks use the same edge-owned continuation policy as ties and other score spans.
#[allow(clippy::too_many_arguments)]
fn render_cross_measure_tab_technique_connections(
    body: &mut String,
    score: &Score,
    note_points: &NotePointMap,
    row_edges: &[(f32, f32)],
    space: f32,
    obstacles: &[acorde_layout::GlyphPlacement],
) {
    let mut segments = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            if staff.tablature.is_none() {
                continue;
            }
            for measure_index in 1..staff.measures.len() {
                let previous_measure = &staff.measures[measure_index - 1];
                let measure = &staff.measures[measure_index];
                let voice_count = previous_measure.voices.len().min(measure.voices.len());
                for voice_index in 0..voice_count {
                    let Some(previous) = previous_measure.voices[voice_index].last() else {
                        continue;
                    };
                    let Some(current) = measure.voices[voice_index].first() else {
                        continue;
                    };
                    let Some(technique) = current.guitar_technique.as_ref() else {
                        continue;
                    };
                    if !matches!(
                        technique,
                        acorde_core::GuitarTechnique::Slide
                            | acorde_core::GuitarTechnique::HammerOn
                            | acorde_core::GuitarTechnique::PullOff
                    ) || previous.is_rest
                        || current.is_rest
                        || !has_tab_position(previous)
                        || !has_tab_position(current)
                    {
                        continue;
                    }
                    let previous_key = (
                        part_index,
                        staff_index,
                        measure_index - 1,
                        voice_index,
                        previous_measure.voices[voice_index].len() - 1,
                    );
                    let current_key = (part_index, staff_index, measure_index, voice_index, 0);
                    let Some(&(x1, anchor_y1, _, row1)) = note_points.get(&previous_key) else {
                        continue;
                    };
                    let Some(&(x2, anchor_y2, _, row2)) = note_points.get(&current_key) else {
                        continue;
                    };
                    if !x1.is_finite() || !x2.is_finite() {
                        continue;
                    }
                    let previous_positions = if !previous.tab_positions.is_empty() {
                        previous.tab_positions.as_slice()
                    } else {
                        previous.tab_position.as_slice()
                    };
                    let current_positions = if !current.tab_positions.is_empty() {
                        current.tab_positions.as_slice()
                    } else {
                        current.tab_position.as_slice()
                    };
                    let previous_anchor = tab_anchor_string(previous);
                    let current_anchor = tab_anchor_string(current);
                    let start_addr = format!(
                        "{part_index}:{staff_index}:{}:{voice_index}:{}",
                        measure_index - 1,
                        previous_measure.voices[voice_index].len() - 1
                    );
                    let end_addr =
                        format!("{part_index}:{staff_index}:{measure_index}:{voice_index}:0");
                    for current_position in current_positions {
                        let Some(previous_position) = previous_positions
                            .iter()
                            .find(|candidate| candidate.string == current_position.string)
                            .or_else(|| {
                                (previous_positions.len() == current_positions.len())
                                    .then(|| previous_positions.first())
                                    .flatten()
                            })
                        else {
                            continue;
                        };
                        let y1 = anchor_y1
                            + (i16::from(previous_position.string) - i16::from(previous_anchor))
                                as f32
                                * space;
                        let y2 = anchor_y2
                            + (i16::from(current_position.string) - i16::from(current_anchor))
                                as f32
                                * space;
                        if row1 == row2 {
                            segments.push(tab_technique::OwnedSegment {
                                technique: technique.clone(),
                                string: current_position.string,
                                start_addr: start_addr.clone(),
                                end_addr: end_addr.clone(),
                                start: x1 + 0.2 * space,
                                y1,
                                end: x2 - 0.2 * space,
                                y2,
                            });
                        } else {
                            segments.push(tab_technique::OwnedSegment {
                                technique: technique.clone(),
                                string: current_position.string,
                                start_addr: start_addr.clone(),
                                end_addr: end_addr.clone(),
                                start: x1 + 0.2 * space,
                                y1,
                                end: row_edges[row1].1,
                                y2: y1,
                            });
                            segments.push(tab_technique::OwnedSegment {
                                technique: technique.clone(),
                                string: current_position.string,
                                start_addr: start_addr.clone(),
                                end_addr: end_addr.clone(),
                                start: row_edges[row2].0,
                                y1: y2,
                                end: x2 - 0.2 * space,
                                y2,
                            });
                        }
                    }
                }
            }
        }
    }
    let Ok(offsets) = tab_technique::resolve_lane_offsets(&segments, space, obstacles) else {
        return;
    };
    for (segment, offset) in segments.into_iter().zip(offsets) {
        render_tab_technique_segment(
            body,
            &segment.technique,
            TabTechniqueSegment {
                string: segment.string,
                start_addr: &segment.start_addr,
                end_addr: &segment.end_addr,
                start: segment.start,
                y1: segment.y1 + offset,
                end: segment.end,
                y2: segment.y2 + offset,
                space,
            },
        );
    }
}

fn tab_anchor_string(note: &Note) -> u8 {
    note.tab_positions
        .first()
        .or(note.tab_position.as_ref())
        .map(|position| position.string)
        .or(note.string_number)
        .unwrap_or(1)
}

struct TabTechniqueSegment<'a> {
    string: u8,
    start_addr: &'a str,
    end_addr: &'a str,
    start: f32,
    y1: f32,
    end: f32,
    y2: f32,
    space: f32,
}

fn render_tab_technique_segment(
    body: &mut String,
    technique: &acorde_core::GuitarTechnique,
    segment: TabTechniqueSegment<'_>,
) {
    let TabTechniqueSegment {
        string,
        start_addr,
        end_addr,
        start,
        y1,
        end,
        y2,
        space,
    } = segment;
    let (class, data_technique) = match technique {
        acorde_core::GuitarTechnique::Slide => {
            ("acorde-tab-technique-connection acorde-tab-slide", "slide")
        }
        acorde_core::GuitarTechnique::HammerOn => (
            "acorde-tab-technique-connection acorde-tab-hammer-on",
            "hammer-on",
        ),
        acorde_core::GuitarTechnique::PullOff => (
            "acorde-tab-technique-connection acorde-tab-pull-off",
            "pull-off",
        ),
        acorde_core::GuitarTechnique::Bend => return,
        _ => return,
    };
    if !start.is_finite() || !end.is_finite() || end <= start {
        return;
    }
    if matches!(technique, acorde_core::GuitarTechnique::Slide) {
        let _ = write!(
            body,
            r#"<line class="{class}" data-technique="{data_technique}" data-string="{string}" data-start-note-addr="{start_addr}" data-end-note-addr="{end_addr}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
            f(start),
            f(y1),
            f(end),
            f(y2),
            f(0.08 * space)
        );
    } else {
        let control_y = tab_technique_control_y(technique, y1, y2, space);
        let _ = write!(
            body,
            r#"<path class="{class}" data-technique="{data_technique}" data-string="{string}" data-start-note-addr="{start_addr}" data-end-note-addr="{end_addr}" d="M {},{} Q {},{} {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
            f(start),
            f(y1),
            f((start + end) / 2.0),
            f(control_y),
            f(end),
            f(y2),
            f(0.08 * space)
        );
    }
}

fn tab_technique_control_y(
    technique: &acorde_core::GuitarTechnique,
    y1: f32,
    y2: f32,
    space: f32,
) -> f32 {
    if matches!(technique, acorde_core::GuitarTechnique::HammerOn) {
        y1.min(y2) - space
    } else {
        y1.max(y2) + space
    }
}

fn has_tab_position(note: &Note) -> bool {
    !note.tab_positions.is_empty() || note.tab_position.is_some()
}

/// Draw note-attached performance annotations. The semantic values are already part of the
/// score model; this layer only places stable SVG text/primitive hooks around the note.
fn render_note_annotations(
    body: &mut String,
    note: &Note,
    x: f32,
    anchor_y: f32,
    stem_up: bool,
    space: f32,
) {
    let mut lanes = AnnotationLanes::default();
    if let Some(technique) = &note.technique_text {
        write_annotation_text(
            body,
            "acorde-technique-text",
            technique,
            x,
            annotation_y(anchor_y, stem_up, 6.8, &mut lanes, space),
            space,
            true,
        );
    }
    if note.fingering.is_some() || !note.fingerings.is_empty() {
        let fingering = if note.fingerings.is_empty() {
            note.fingering
                .map(|value| value.to_string())
                .unwrap_or_default()
        } else {
            note.fingerings
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join("/")
        };
        write_annotation_text(
            body,
            "acorde-fingering",
            &fingering,
            x,
            annotation_y(anchor_y, !stem_up, 5.0, &mut lanes, space),
            space,
            false,
        );
    }
}

/// MuseScore-style measure repeat sign: a slanted bar between two dots, centered in the measure
/// on the middle staff line, with the repeated measure count above it when more than one.
fn render_measure_repeat_sign(body: &mut String, count: u8, cx: f32, bottom_y: f32, space: f32) {
    let cy = bottom_y - 2.0 * space;
    let _ = write!(
        body,
        r#"<g class="acorde-measure-repeat" data-acorde-kind="measure-repeat" data-count="{count}"><path d="M {},{} L {},{}" stroke="black" stroke-width="{}" stroke-linecap="butt"/><circle cx="{}" cy="{}" r="{}" fill="black"/><circle cx="{}" cy="{}" r="{}" fill="black"/>"#,
        f(cx - 0.75 * space),
        f(cy + 0.9 * space),
        f(cx + 0.75 * space),
        f(cy - 0.9 * space),
        f(0.4 * space),
        f(cx - 0.65 * space),
        f(cy - 0.45 * space),
        f(0.22 * space),
        f(cx + 0.65 * space),
        f(cy + 0.45 * space),
        f(0.22 * space)
    );
    if count > 1 {
        let _ = write!(
            body,
            r#"<text x="{}" y="{}" font-size="{}" text-anchor="middle">{count}</text>"#,
            f(cx),
            f(bottom_y - 5.2 * space),
            f(1.4 * space)
        );
    }
    body.push_str("</g>");
}

pub(crate) fn render_articulation(
    body: &mut String,
    articulation: &acorde_core::Articulation,
    x: f32,
    y: f32,
    dir: f32,
    space: f32,
) {
    if let Some(glyph) = smufl::articulation(articulation, x, y, dir, space) {
        body.push_str(&glyph);
        return;
    }
    match articulation {
        // Slides into and out of the note are drawn at the notehead (`render_chord_lines`).
        acorde_core::Articulation::Scoop
        | acorde_core::Articulation::Plop
        | acorde_core::Articulation::Doit
        | acorde_core::Articulation::Falloff => {}
        // Tapping: a "T" (left-hand tapping in a circle, as Guitar Pro draws it).
        acorde_core::Articulation::Tap | acorde_core::Articulation::LeftHandTap => {
            let left = matches!(articulation, acorde_core::Articulation::LeftHandTap);
            let class = if left {
                "acorde-left-hand-tap"
            } else {
                "acorde-tap"
            };
            let _ = write!(
                body,
                r#"<g class="acorde-articulation {class}"><text x="{}" y="{}" font-family="sans-serif" font-weight="bold" font-size="{}" text-anchor="middle">T</text>"#,
                f(x),
                f(y + 0.4 * space),
                f(1.1 * space)
            );
            if left {
                let _ = write!(
                    body,
                    r#"<circle cx="{}" cy="{}" r="{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                    f(x),
                    f(y),
                    f(0.6 * space),
                    f(0.07 * space)
                );
            }
            body.push_str("</g>");
        }
        // Vibrato: a short wavy line centred over the note.
        acorde_core::Articulation::Vibrato => {
            let mut d = format!("M {},{}", f(x - 0.9 * space), f(y));
            for index in 0..6 {
                let x0 = x - 0.9 * space + index as f32 * 0.3 * space;
                let bump = if index % 2 == 0 { -0.22 } else { 0.22 };
                let _ = write!(
                    d,
                    " Q {},{} {},{}",
                    f(x0 + 0.15 * space),
                    f(y + bump * space),
                    f(x0 + 0.3 * space),
                    f(y)
                );
            }
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-vibrato" d="{d}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(0.1 * space)
            );
        }
        acorde_core::Articulation::Staccato => {
            let _ = write!(
                body,
                r#"<circle class="acorde-articulation acorde-staccato" cx="{}" cy="{}" r="{}" fill="black"/>"#,
                f(x),
                f(y),
                f(0.13 * space)
            );
        }
        acorde_core::Articulation::Staccatissimo => {
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-staccatissimo" d="M {},{} L {},{} L {},{} Z" fill="black"/>"#,
                f(x - 0.28 * space),
                f(y - dir * 0.18 * space),
                f(x + 0.28 * space),
                f(y - dir * 0.18 * space),
                f(x),
                f(y + dir * 0.42 * space)
            );
        }
        acorde_core::Articulation::Accent => {
            // A horizontal wedge opening to the left (">"), in the box the mark has
            // always taken. It was drawn as an upright caret, which reads as a
            // marcato (German, "My Song Is of the Sturdy North", v81 print holdout).
            let centre = y + dir * 0.05 * space;
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-accent" d="M {},{} L {},{} L {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(x - 0.35 * space),
                f(centre - 0.2 * space),
                f(x + 0.35 * space),
                f(centre),
                f(x - 0.35 * space),
                f(centre + 0.2 * space),
                f(0.09 * space)
            );
        }
        acorde_core::Articulation::Marcato => {
            // The apex points away from the staff: upward above, downward below.
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-accent acorde-marcato" d="M {},{} L {},{} L {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(x - 0.35 * space),
                f(y - dir * 0.15 * space),
                f(x),
                f(y + dir * 0.25 * space),
                f(x + 0.35 * space),
                f(y - dir * 0.15 * space),
                f(0.09 * space)
            );
        }
        acorde_core::Articulation::Tenuto => {
            let _ = write!(
                body,
                r#"<line class="acorde-articulation acorde-tenuto" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(x - 0.35 * space),
                f(y),
                f(x + 0.35 * space),
                f(y),
                f(0.09 * space)
            );
        }
        acorde_core::Articulation::BreathMark => {
            // A comma: a round head with a tail curling down to the left. It was
            // a thin stroke slanting the other way, read as a tick (Warlock, "My
            // gostly fader", v87 print holdout).
            let _ = write!(
                body,
                r#"<g class="acorde-articulation acorde-breath-mark"><circle cx="{}" cy="{}" r="{}" fill="black"/><path d="M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z" fill="black"/></g>"#,
                f(x + 0.06 * space),
                f(y - 0.2 * space),
                f(0.21 * space),
                f(x + 0.27 * space),
                f(y - 0.22 * space),
                f(x + 0.3 * space),
                f(y + 0.15 * space),
                f(x + 0.1 * space),
                f(y + 0.38 * space),
                f(x - 0.18 * space),
                f(y + 0.5 * space),
                f(x - 0.02 * space),
                f(y + 0.3 * space),
                f(x + 0.08 * space),
                f(y + 0.12 * space),
                f(x - 0.05 * space),
                f(y - 0.05 * space)
            );
        }
        acorde_core::Articulation::Caesura => {
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-caesura" d="M {},{} L {},{} M {},{} L {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(x - 0.28 * space),
                f(y + dir * 0.45 * space),
                f(x - 0.08 * space),
                f(y - dir * 0.45 * space),
                f(x + 0.08 * space),
                f(y + dir * 0.45 * space),
                f(x + 0.28 * space),
                f(y - dir * 0.45 * space),
                f(0.1 * space)
            );
        }
        acorde_core::Articulation::DownBow => {
            // Bowing signs keep their orientation on either side of the staff.
            // A turned sign is a different SMuFL symbol, not a placement rule.
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-down-bow" d="M {},{} L {},{} L {},{} L {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(x - 0.3 * space),
                f(y + 0.3 * space),
                f(x - 0.3 * space),
                f(y - 0.25 * space),
                f(x + 0.3 * space),
                f(y - 0.25 * space),
                f(x + 0.3 * space),
                f(y + 0.3 * space),
                f(0.12 * space)
            );
        }
        acorde_core::Articulation::UpBow => {
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-up-bow" d="M {},{} L {},{} L {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(x - 0.25 * space),
                f(y - 0.35 * space),
                f(x),
                f(y + 0.35 * space),
                f(x + 0.25 * space),
                f(y - 0.35 * space),
                f(0.09 * space)
            );
        }
        acorde_core::Articulation::Harmonic | acorde_core::Articulation::OpenString => {
            let (class, radius) = if matches!(articulation, acorde_core::Articulation::Harmonic) {
                ("acorde-harmonic", 0.17)
            } else {
                ("acorde-open-string", 0.25)
            };
            let _ = write!(
                body,
                r#"<circle class="acorde-articulation {class}" cx="{}" cy="{}" r="{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(x),
                f(y),
                f(radius * space),
                f(0.08 * space)
            );
        }
        acorde_core::Articulation::Stopped => {
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-stopped" d="M {},{} L {},{} M {},{} L {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(x - 0.3 * space),
                f(y),
                f(x + 0.3 * space),
                f(y),
                f(x),
                f(y - 0.3 * space),
                f(x),
                f(y + 0.3 * space),
                f(0.1 * space)
            );
        }
        acorde_core::Articulation::SnapPizzicato => {
            // A circle with a stroke leaving it away from the note.
            let _ = write!(
                body,
                r#"<g class="acorde-articulation acorde-snap-pizzicato"><circle cx="{}" cy="{}" r="{}" fill="none" stroke="black" stroke-width="{}"/><path d="M {},{} L {},{}" stroke="black" stroke-width="{}"/></g>"#,
                f(x),
                f(y),
                f(0.22 * space),
                f(0.08 * space),
                f(x),
                f(y),
                f(x),
                f(y - dir * 0.45 * space),
                f(0.08 * space)
            );
        }
        acorde_core::Articulation::Fermata => {
            // An arc over a dot (under it, inverted, below the staff).
            let r = 0.75 * space;
            let base = y + dir * -0.3 * space;
            let sweep = if dir < 0.0 { 1 } else { 0 };
            let _ = write!(
                body,
                r#"<g class="acorde-articulation acorde-fermata"><path d="M {},{} A {},{} 0 0 {sweep} {},{}" fill="none" stroke="black" stroke-width="{}" stroke-linecap="round"/><circle cx="{}" cy="{}" r="{}" fill="black"/></g>"#,
                f(x - r),
                f(base),
                f(r),
                f(r * 0.95),
                f(x + r),
                f(base),
                f(0.16 * space),
                f(x),
                f(base + dir * 0.28 * space),
                f(0.13 * space)
            );
        }
        acorde_core::Articulation::Mordent
        | acorde_core::Articulation::InvertedMordent
        | acorde_core::Articulation::Shake => {
            // A short zigzag; the (lower) mordent is crossed by a vertical stroke.
            let peaks = if matches!(articulation, acorde_core::Articulation::Shake) {
                6
            } else {
                4
            };
            let step = 0.3 * space;
            let x0 = x - step * peaks as f32 / 2.0;
            let mut d = format!("M {},{}", f(x0), f(y + 0.15 * space));
            for index in 1..=peaks {
                let py = if index % 2 == 1 {
                    y - 0.2 * space
                } else {
                    y + 0.15 * space
                };
                let _ = write!(d, " L {},{}", f(x0 + step * index as f32), f(py));
            }
            if matches!(articulation, acorde_core::Articulation::Mordent) {
                let _ = write!(
                    d,
                    " M {},{} L {},{}",
                    f(x),
                    f(y - 0.45 * space),
                    f(x),
                    f(y + 0.45 * space)
                );
            }
            let class = match articulation {
                acorde_core::Articulation::Mordent => "acorde-mordent",
                acorde_core::Articulation::InvertedMordent => "acorde-inverted-mordent",
                _ => "acorde-shake",
            };
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-ornament {class}" d="{d}" fill="none" stroke="black" stroke-width="{}" stroke-linejoin="round"/>"#,
                f(0.13 * space)
            );
        }
        acorde_core::Articulation::Turn | acorde_core::Articulation::InvertedTurn => {
            // A turn lies on its side like a tilde with curled ends; the inverted turn is
            // mirrored and crossed by a vertical stroke.
            let s = if matches!(articulation, acorde_core::Articulation::Turn) {
                1.0
            } else {
                -1.0
            };
            let mut d = format!(
                "M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{}",
                f(x - 0.75 * space),
                f(y + s * 0.05 * space),
                f(x - 0.95 * space),
                f(y - s * 0.55 * space),
                f(x - 0.2 * space),
                f(y - s * 0.55 * space),
                f(x),
                f(y),
                f(x + 0.2 * space),
                f(y + s * 0.55 * space),
                f(x + 0.95 * space),
                f(y + s * 0.55 * space),
                f(x + 0.75 * space),
                f(y - s * 0.05 * space)
            );
            if s < 0.0 {
                let _ = write!(
                    d,
                    " M {},{} L {},{}",
                    f(x),
                    f(y - 0.5 * space),
                    f(x),
                    f(y + 0.5 * space)
                );
            }
            let class = if s > 0.0 {
                "acorde-turn"
            } else {
                "acorde-inverted-turn"
            };
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-ornament {class}" d="{d}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(0.14 * space)
            );
        }
        acorde_core::Articulation::Trill | acorde_core::Articulation::Tremolo(_) => {
            render_text_articulation(body, articulation, x, y, dir, space);
        }
        _ => {}
    }
}

/// Tremolo strokes across the stem (above or below the head of a stemless note).
pub(crate) fn write_stem_tremolo(
    body: &mut String,
    note: &Note,
    x: f32,
    anchor_y: f32,
    stem_up: bool,
    space: f32,
) {
    let Some(acorde_core::Articulation::Tremolo(strokes)) = note
        .visible_articulations()
        .find(|articulation| matches!(articulation, acorde_core::Articulation::Tremolo(_)))
    else {
        return;
    };
    let strokes = (*strokes).clamp(1, 4);
    let dir = if stem_up { -1.0 } else { 1.0 };
    let has_stem = !matches!(
        note.duration,
        Duration::Whole | Duration::Breve | Duration::Longa
    );
    let stem_x = if has_stem {
        x - dir * glyphs::NOTEHEAD_RX_U * space * 0.92
    } else {
        x
    };
    // Centre the strokes on the stem between notehead and tip (past the head when stemless).
    let centre = anchor_y + dir * if has_stem { 2.0 } else { 1.6 } * space;
    let gap = 0.45 * space;
    let first = centre - (f32::from(strokes) - 1.0) * gap / 2.0;
    let mut d = String::new();
    for index in 0..strokes {
        let y = first + f32::from(index) * gap;
        let _ = write!(
            d,
            "M {},{} L {},{} L {},{} L {},{} Z ",
            f(stem_x - 0.5 * space),
            f(y + 0.2 * space),
            f(stem_x + 0.5 * space),
            f(y - 0.2 * space),
            f(stem_x + 0.5 * space),
            f(y - 0.02 * space),
            f(stem_x - 0.5 * space),
            f(y + 0.38 * space)
        );
    }
    let _ = write!(
        body,
        r#"<path class="acorde-articulation acorde-tremolo" data-strokes="{strokes}" d="{}" fill="black"/>"#,
        d.trim_end()
    );
}

fn render_text_articulation(
    body: &mut String,
    articulation: &acorde_core::Articulation,
    x: f32,
    y: f32,
    dir: f32,
    space: f32,
) {
    // Only the trill and tremolo marks are drawn as text; the caller draws the others.
    let (class, label) = match articulation {
        acorde_core::Articulation::Trill => ("acorde-articulation acorde-trill", "tr".to_owned()),
        acorde_core::Articulation::Tremolo(level) => (
            "acorde-articulation acorde-ornament acorde-tremolo",
            format!("tremolo {level}"),
        ),
        _ => return,
    };
    write_annotation_text(body, class, &label, x, y + dir * 0.8 * space, space, true);
}

fn note_annotation_lane_extents(note: &Note, voice_stem_up: bool) -> (f32, f32) {
    let stem_up = note.stem_up.unwrap_or(voice_stem_up);
    let mut lanes = AnnotationLanes::default();
    let mut reserve = |above: bool, preferred: f32| {
        lanes.reserve(above, preferred);
    };
    if note.dynamic.is_some() {
        reserve(note.dynamic_above.unwrap_or(stem_up), 4.0);
    }
    if note.chord_symbol.is_some() {
        reserve(true, 5.6);
    }
    if note.technique_text.is_some() {
        reserve(stem_up, 6.8);
    }
    if note.fingering.is_some() || !note.fingerings.is_empty() {
        reserve(!stem_up, 5.0);
    }
    if note.lyric.is_some() {
        reserve(
            false,
            if !stem_up && note.dynamic.is_some() {
                5.9
            } else {
                4.8
            },
        );
    }
    for (index, _) in note.visible_articulations().enumerate() {
        reserve(stem_up, 1.2 + index as f32);
    }
    (
        if lanes.above_distance > 0.0 {
            lanes.above_distance + 0.5
        } else {
            0.0
        },
        if lanes.below_distance > 0.0 {
            lanes.below_distance + 0.5
        } else {
            0.0
        },
    )
}

#[derive(Default)]
struct AnnotationLanes {
    above_distance: f32,
    below_distance: f32,
}

impl AnnotationLanes {
    fn reserve(&mut self, above: bool, preferred_distance: f32) -> f32 {
        if above {
            annotation_lane_distance(preferred_distance, &mut self.above_distance)
        } else {
            annotation_lane_distance(preferred_distance, &mut self.below_distance)
        }
    }
}

fn annotation_y(
    anchor_y: f32,
    above: bool,
    preferred_distance: f32,
    lanes: &mut AnnotationLanes,
    space: f32,
) -> f32 {
    let distance = lanes.reserve(above, preferred_distance);
    if above {
        anchor_y - distance * space
    } else {
        anchor_y + distance * space
    }
}

fn annotation_lane_distance(preferred_distance: f32, previous_distance: &mut f32) -> f32 {
    let distance = preferred_distance.max(if *previous_distance > 0.0 {
        *previous_distance + 1.0
    } else {
        0.0
    });
    *previous_distance = distance;
    distance
}

pub(crate) fn write_annotation_text(
    body: &mut String,
    class: &str,
    value: &str,
    x: f32,
    y: f32,
    space: f32,
    italic: bool,
) {
    write_annotation_text_sized(
        body,
        class,
        value,
        x,
        y,
        space,
        italic,
        if class.starts_with("acorde-lyric") {
            LYRIC_FONT_SIZE_U
        } else {
            annotation_font_size_u()
        },
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_annotation_text_sized(
    body: &mut String,
    class: &str,
    value: &str,
    x: f32,
    y: f32,
    space: f32,
    italic: bool,
    font_size: f32,
) {
    let style = if italic { " font-style=\"italic\"" } else { "" };
    let _ = write!(
        body,
        r#"<text class="{}" x="{}" y="{}" text-anchor="middle" font-family="serif" font-size="{}"{}>{}</text>"#,
        class,
        f(x),
        f(y),
        f(font_size * space),
        style,
        escape_xml(value)
    );
}

/// Widest single lyric line of a measure in staff spaces: per voice, the spacing width of each
/// note's widest syllable, summed, plus the lead before the first note.
fn print_lyric_demand_u(score: &Score, measure: usize) -> f32 {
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
                            lyric_width_with_char_width_u(&lyric.text, PRINT_LYRIC_CHAR_WIDTH_U)
                        })
                        .reduce(f32::max)
                })
                .sum::<f32>()
        })
        .fold(0.0, f32::max)
        * 1.1
}

pub(crate) fn lyric_width_u(text: &str) -> f32 {
    lyric_width_with_char_width_u(text, LYRIC_CHAR_WIDTH_U)
}

pub(crate) fn lyric_width_with_char_width_u(text: &str, char_width_u: f32) -> f32 {
    #[cfg(feature = "font-metrics")]
    if let Some(width) = crate::font_metrics::print_text_width(text, print_lyric_font_size_u()) {
        return width + LYRIC_WIDTH_PADDING_U;
    }
    text.chars().count() as f32 * char_width_u + LYRIC_WIDTH_PADDING_U
}

/// A lyric collision box: the glyphs plus a small gap. It is narrower than the
/// spacing width so syllables spaced apart by the width estimate stay on one line.
pub(crate) fn lyric_collision_width_with_char_width_u(text: &str, char_width_u: f32) -> f32 {
    #[cfg(feature = "font-metrics")]
    if let Some(width) = crate::font_metrics::print_text_width(text, print_lyric_font_size_u()) {
        return width + 0.4;
    }
    text.chars().count() as f32 * char_width_u + 0.4
}

/// Emit an exact, browser-addressable microtone marker while retaining the readable fallback
/// label. The pitch index distinguishes markers on multi-pitch chords without requiring hosts to
/// infer ownership from SVG geometry.
fn write_microtone_marker(
    body: &mut String,
    x: f32,
    y: f32,
    space: f32,
    pitch_index: usize,
    cents: i16,
) {
    let label = format!("{cents:+}c");
    let _ = write!(
        body,
        r#"<text class="acorde-microtone" data-acorde-microtone-cents="{}" data-acorde-pitch-index="{}" aria-label="microtone {} cents" x="{}" y="{}" text-anchor="middle" font-family="serif" font-size="{}">{}</text>"#,
        cents,
        pitch_index,
        cents,
        f(x),
        f(y),
        f(0.72 * space),
        escape_xml(&label)
    );
}

pub(crate) fn escape_xml(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&apos;".to_string(),
            other => other.to_string(),
        })
        .collect()
}

fn render_rest(
    body: &mut String,
    duration: &Duration,
    dot_count: u8,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    lines: u8,
) {
    // Rests centre on the staff: the whole rest hangs from the line above the central space (the
    // 4th line of five), so `mid_y` is one space below that line. A six-line tab staff therefore
    // keeps its rests in the middle space too.
    let lines = lines.max(2);
    let top_y = staff_bottom_y - f32::from(lines - 1) * space;
    let mid_y = top_y + f32::from((lines - 2) / 2 + 1) * space;
    let (flags, glyph) = match duration {
        Duration::Whole => (0, glyphs::rest_whole(x, mid_y, space)),
        Duration::Half => (0, glyphs::rest_half(x, mid_y, space)),
        Duration::Quarter => (0, glyphs::rest_quarter(x, mid_y, space)),
        Duration::Eighth => (1, glyphs::rest_short(x, mid_y, space, 1)),
        Duration::Sixteenth => (2, glyphs::rest_short(x, mid_y, space, 2)),
        Duration::ThirtySecond => (3, glyphs::rest_short(x, mid_y, space, 3)),
        Duration::SixtyFourth => (4, glyphs::rest_short(x, mid_y, space, 4)),
        Duration::HundredTwentyEighth => (5, glyphs::rest_short(x, mid_y, space, 5)),
        // Long rests fill the space above the middle line. The class keeps their semantic value
        // available to CSS-capable hosts even though this minimal glyph uses the same block shape.
        Duration::Breve | Duration::Longa => (
            0,
            format!(
                r#"<rect class="acorde-rest-{}" x="{}" y="{}" width="{}" height="{}" fill="black"/>"#,
                if matches!(duration, Duration::Longa) {
                    "longa"
                } else {
                    "breve"
                },
                f(x - 0.25 * space),
                f(mid_y - space),
                f(0.5 * space),
                f(space)
            ),
        ),
        _ => (0, glyphs::rest_quarter(x, mid_y, space)),
    };
    let _ = flags;
    match smufl::rest(duration, x, mid_y, space) {
        Some(smufl_glyph) => body.push_str(&smufl_glyph),
        None => body.push_str(&glyph),
    }
    for d in 0..dot_count {
        body.push_str(&glyphs::augmentation_dot(
            x + (0.55 + 0.25 * d as f32) * space,
            mid_y - 0.25 * space,
            space,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_pitched_note(
    body: &mut String,
    note: &Note,
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    note_idx: usize,
    clef: &Clef,
    clef_bottom: i32,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    stem_up: bool,
    beam_tip: Option<f32>,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    opening_accidental_offset: f32,
) -> Result<(), RenderError> {
    let filled = matches!(
        note.duration,
        Duration::Quarter
            | Duration::Eighth
            | Duration::Sixteenth
            | Duration::ThirtySecond
            | Duration::SixtyFourth
            | Duration::HundredTwentyEighth
    );
    let has_stem = !matches!(
        note.duration,
        Duration::Whole | Duration::Breve | Duration::Longa
    );
    let flag_count = match note.duration {
        Duration::Eighth => 1,
        Duration::Sixteenth => 2,
        Duration::ThirtySecond => 3,
        Duration::SixtyFourth => 4,
        Duration::HundredTwentyEighth => 5,
        _ => 0,
    };

    let mut positions: Vec<i32> = Vec::with_capacity(note.pitches.len());
    for pitch in &note.pitches {
        positions.push(geometry::staff_position(
            &pitch.step,
            pitch.octave,
            clef_bottom,
        ));
    }
    let min_pos = *positions.iter().min().unwrap_or(&0);
    let max_pos = *positions.iter().max().unwrap_or(&0);
    let notehead_offsets = chord_notehead_offsets(&positions, stem_up);
    let has_accidentals: Vec<bool> = note
        .pitches
        .iter()
        .enumerate()
        .map(|(pitch_index, _)| {
            let key: AccKey = (part, staff, measure_idx, voice_idx, note_idx, pitch_index);
            mandatory.contains_key(&key) || courtesy.contains_key(&key)
        })
        .collect();
    let accidental_widths: Vec<f32> = note
        .pitches
        .iter()
        .enumerate()
        .map(|(pitch_index, pitch)| {
            let key: AccKey = (part, staff, measure_idx, voice_idx, note_idx, pitch_index);
            mandatory
                .get(&key)
                .or_else(|| courtesy.get(&key))
                .copied()
                .or((pitch.alter != 0).then_some(pitch.alter))
                .map_or(0.0, glyphs::accidental_width_u)
        })
        .collect();
    let mut accidental_offsets =
        chord_accidental_offsets(&positions, &has_accidentals, &accidental_widths);
    for offset in &mut accidental_offsets {
        *offset += opening_accidental_offset;
    }

    render_pitched_note_heads(
        body,
        note,
        &positions,
        &notehead_offsets,
        &accidental_offsets,
        part,
        staff,
        measure_idx,
        voice_idx,
        note_idx,
        x,
        staff_bottom_y,
        space,
        filled,
        mandatory,
        courtesy,
    )?;

    let mut stem_context = PitchedNoteStemContext {
        body,
        min_pos,
        max_pos,
        x,
        staff_bottom_y,
        space,
        stem_up,
        beam_tip,
        has_stem,
        flag_count,
    };
    render_pitched_note_stem_and_flags(&mut stem_context);
    let body = stem_context.body;
    render_pitched_note_dots(body, &positions, note.dot_count, x, staff_bottom_y, space);

    let _ = clef; // clef only needed indirectly via clef_bottom, kept for signature clarity
    Ok(())
}

/// Draw the stem and un-beamed flags shared by all pitches in a chord.
struct PitchedNoteStemContext<'a> {
    body: &'a mut String,
    min_pos: i32,
    max_pos: i32,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    stem_up: bool,
    beam_tip: Option<f32>,
    has_stem: bool,
    flag_count: u8,
}

fn unbeamed_stem_tip(
    far_pos: i32,
    staff_bottom: f32,
    space: f32,
    stem_up: bool,
    flag_count: u8,
) -> f32 {
    let far_y = staff_bottom + geometry::position_y(far_pos, space);
    let length = (3.5 + 0.75 * f32::from(flag_count.saturating_sub(2))) * space;
    if stem_up {
        (far_y - length).min(staff_bottom - 2.0 * space)
    } else {
        (far_y + length).max(staff_bottom - 2.0 * space)
    }
}

fn render_pitched_note_stem_and_flags(context: &mut PitchedNoteStemContext<'_>) {
    if !context.has_stem {
        return;
    }
    let notehead_y = if context.stem_up {
        context.staff_bottom_y + geometry::position_y(context.min_pos, context.space)
    } else {
        context.staff_bottom_y + geometry::position_y(context.max_pos, context.space)
    };
    if let Some(tip_y) = context.beam_tip {
        context.body.push_str(&glyphs::stem_to(
            context.x,
            notehead_y,
            tip_y,
            context.space,
            context.stem_up,
        ));
        return;
    }

    // An unbeamed stem runs 3.5 spaces past the chord's stem-side note, a further 0.75 per flag
    // beyond two, and reaches the middle line from notes far outside the staff.
    let far_pos = if context.stem_up {
        context.max_pos
    } else {
        context.min_pos
    };
    let tip_y = unbeamed_stem_tip(
        far_pos,
        context.staff_bottom_y,
        context.space,
        context.stem_up,
        context.flag_count,
    );
    let stem_svg = glyphs::stem_to(context.x, notehead_y, tip_y, context.space, context.stem_up);
    context.body.push_str(&stem_svg);
    let x_off = glyphs::NOTEHEAD_RX_U * context.space * 0.92;
    let stem_x = if context.stem_up {
        context.x + x_off
    } else {
        context.x - x_off
    };
    if let Some(glyph) = smufl::flags(
        stem_x,
        tip_y,
        context.space,
        context.stem_up,
        usize::from(context.flag_count),
    ) {
        context.body.push_str(&glyph);
        return;
    }
    for i in 0..context.flag_count {
        let fy = tip_y
            + if context.stem_up {
                i as f32 * 0.75 * context.space
            } else {
                -(i as f32) * 0.75 * context.space
            };
        let x_off = glyphs::NOTEHEAD_RX_U * context.space * 0.92;
        let stem_x = if context.stem_up {
            context.x + x_off
        } else {
            context.x - x_off
        };
        context
            .body
            .push_str(&glyphs::flag(stem_x, fy, context.space, context.stem_up));
    }
}

/// Draw augmentation dots for every pitch row in a chord.
fn render_pitched_note_dots(
    body: &mut String,
    positions: &[i32],
    dot_count: u8,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
) {
    if dot_count == 0 {
        return;
    }
    let dot_x = x + (glyphs::NOTEHEAD_RX_U + 0.35) * space;
    for &position in positions {
        let y = staff_bottom_y + geometry::position_y(position, space);
        // Dots sit in a space, never directly on a line — nudge up half a step if needed.
        let dot_y = if position % 2 == 0 {
            y - 0.5 * space
        } else {
            y
        };
        for dot_index in 0..dot_count {
            body.push_str(&glyphs::augmentation_dot(
                dot_x + dot_index as f32 * 0.3 * space,
                dot_y,
                space,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_pitched_note_heads(
    body: &mut String,
    note: &Note,
    positions: &[i32],
    notehead_offsets: &[f32],
    accidental_offsets: &[f32],
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    note_idx: usize,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    filled: bool,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> Result<(), RenderError> {
    // Ledger lines (union across the chord's noteheads).
    let mut ledgers: Vec<i32> = Vec::new();
    for &p in positions {
        for lp in geometry::ledger_positions(p) {
            if !ledgers.contains(&lp) {
                ledgers.push(lp);
            }
        }
    }
    for lp in ledgers {
        let y = staff_bottom_y + geometry::position_y(lp, space);
        body.push_str(&glyphs::ledger_line(x, y, space));
    }

    // Accidentals (mandatory takes precedence over courtesy; unsupported |alter|>2 errors).
    // Heads displaced left of a down stem push the accidental column further left.
    let head_left_u = -notehead_offsets.iter().copied().fold(0.0_f32, f32::min);
    for (pitch_idx, _pitch) in note.pitches.iter().enumerate() {
        if note.is_unpitched {
            // Unpitched display-step/display-octave values locate the notehead only; an
            // alter value must not turn a percussion event into a pitched accidental.
            continue;
        }
        let key: AccKey = (part, staff, measure_idx, voice_idx, note_idx, pitch_idx);
        let y = staff_bottom_y + geometry::position_y(positions[pitch_idx], space);
        // Centre the accidental half its width plus a small gap left of the notehead.
        let alter_for_width = mandatory
            .get(&key)
            .or_else(|| courtesy.get(&key))
            .copied()
            .unwrap_or(0);
        let acc_x = x
            - (glyphs::NOTEHEAD_RX_U
                + 0.18
                + glyphs::accidental_width_u(alter_for_width) / 2.0
                + head_left_u
                + accidental_offsets[pitch_idx]
                // Clear a ghost note's left parenthesis.
                + if note.is_parenthesized(pitch_idx) { 0.4 } else { 0.0 })
                * space;
        if let Some(&alter) = mandatory.get(&key) {
            if alter.unsigned_abs() > 2 {
                return Err(RenderError::UnsupportedAccidental { alter });
            }
            body.push_str(&glyphs::accidental(alter, acc_x, y, space));
        } else if let Some(&alter) = courtesy.get(&key) {
            if alter.unsigned_abs() > 2 {
                return Err(RenderError::UnsupportedAccidental { alter });
            }
            body.push_str(&courtesy_wrapped(alter, acc_x - 0.15 * space, y, space));
        }
    }

    // Noteheads.
    for (pitch_index, &p) in positions.iter().enumerate() {
        let y = staff_bottom_y + geometry::position_y(p, space);
        let head_x = x + notehead_offsets[pitch_index] * space;
        let smufl_head = smufl::notehead(&note.note_head, &note.duration, filled, head_x, y, space);
        let drew_smufl_head = smufl_head.is_some();
        body.push_str(
            &smufl_head.unwrap_or_else(|| {
                glyphs::notehead_shape(&note.note_head, head_x, y, space, filled)
            }),
        );
        if pitch_index == 0 {
            render_chord_lines(body, note, x + notehead_offsets[0] * space, y, space);
        }
        // SMuFL's `noteheadDoubleWhole` already carries the breve's bars.
        if !drew_smufl_head && matches!(note.duration, Duration::Breve | Duration::Longa) {
            // A longa uses the same bounded fallback as a breve: a whole-note head between bars.
            let cx = x + notehead_offsets[pitch_index] * space;
            for side in [-1.0_f32, 1.0] {
                for offset in [0.12_f32, 0.28] {
                    let bar_x = cx + side * (glyphs::NOTEHEAD_RX_U + offset) * space;
                    let _ = write!(
                        body,
                        r#"<line class="acorde-{}-bar" x1="{bx}" y1="{}" x2="{bx}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                        if matches!(note.duration, Duration::Longa) {
                            "longa"
                        } else {
                            "breve"
                        },
                        f(y - 0.6 * space),
                        f(y + 0.6 * space),
                        f(0.1 * space),
                        bx = f(bar_x)
                    );
                }
            }
        }
        if note.is_parenthesized(pitch_index) {
            body.push_str(&notehead_parentheses(
                x + notehead_offsets[pitch_index] * space,
                y,
                space,
            ));
        }
    }

    // Preserve exact microtonal intent visibly instead of silently reducing it to the
    // diatonic notehead/accidental subset. Hosts with a richer glyph set can replace or augment
    // this explicit marker without changing the canonical pitch data.
    for (pitch_index, pitch) in note.pitches.iter().enumerate() {
        if pitch.microtone_cents != 0 {
            let y =
                staff_bottom_y + geometry::position_y(positions[pitch_index], space) - 1.25 * space;
            write_microtone_marker(
                body,
                x + (0.65 + pitch_index as f32 * 0.55) * space,
                y,
                space,
                pitch_index,
                pitch.microtone_cents,
            );
        }
    }
    Ok(())
}

/// Horizontally separate adjacent diatonic chord tones (seconds) while leaving wider intervals
/// vertically aligned. The source pitch order is not trusted; offsets are assigned by sorted
/// staff position and then mapped back to the original pitch indexes.
///
/// As engravers do, the stem side decides the direction: with the stem up the upper head of a
/// second moves right of the stem; with the stem down the lower head moves left of it.
fn chord_notehead_offsets(positions: &[i32], stem_up: bool) -> Vec<f32> {
    let mut offsets = vec![0.0; positions.len()];
    let mut ordered: Vec<usize> = (0..positions.len()).collect();
    ordered.sort_by_key(|&index| positions[index]);
    if !stem_up {
        ordered.reverse();
    }
    let shift = if stem_up {
        CHORD_SECOND_SHIFT_U
    } else {
        -CHORD_SECOND_SHIFT_U
    };
    let mut shifted = false;
    for pair in ordered.windows(2) {
        if (positions[pair[1]] - positions[pair[0]]).abs() <= 1 {
            shifted = !shifted;
            offsets[pair[1]] = if shifted { shift } else { 0.0 };
        } else {
            shifted = false;
        }
    }
    offsets
}

/// Add leftward columns for vertically adjacent chord accidentals. Wide intervals retain the
/// ordinary single accidental column, while a cluster gets deterministic spacing without
/// changing pitch order or the notehead/stem anchor.
fn chord_accidental_offsets(
    positions: &[i32],
    has_accidentals: &[bool],
    accidental_widths: &[f32],
) -> Vec<f32> {
    let mut offsets = vec![0.0; positions.len()];
    let mut ordered: Vec<usize> = (0..positions.len()).collect();
    ordered.sort_by_key(|&index| positions[index]);
    for (ordered_index, &pitch_index) in ordered.iter().enumerate() {
        if !has_accidentals.get(pitch_index).copied().unwrap_or(false) {
            continue;
        }
        let mut column = 0usize;
        for &previous in ordered[..ordered_index].iter().rev() {
            if !has_accidentals.get(previous).copied().unwrap_or(false) {
                continue;
            }
            if (positions[pitch_index] - positions[previous]).abs() <= 1 {
                let previous_width = accidental_widths.get(previous).copied().unwrap_or(0.0);
                let current_width = accidental_widths.get(pitch_index).copied().unwrap_or(0.0);
                let required = offsets[previous] + (previous_width + current_width) / 2.0 + 0.18;
                offsets[pitch_index] = offsets[pitch_index].max(required);
                column = column.max((offsets[pitch_index] / 0.65_f32).ceil() as usize);
            } else {
                break;
            }
        }
        offsets[pitch_index] = offsets[pitch_index].max(column as f32 * 0.65);
    }
    offsets
}

/// Jazz slides at a notehead: a scoop or plop curving in from the left (below or above), a
/// doit or fall-off curving out to the right (up or down).
fn render_chord_lines(body: &mut String, note: &Note, cx: f32, cy: f32, space: f32) {
    for articulation in note.visible_articulations() {
        let (class, from_left, rise) = match articulation {
            acorde_core::Articulation::Scoop => ("acorde-scoop", true, 1.0_f32),
            acorde_core::Articulation::Plop => ("acorde-plop", true, -1.0),
            acorde_core::Articulation::Doit => ("acorde-doit", false, -1.0),
            acorde_core::Articulation::Falloff => ("acorde-falloff", false, 1.0),
            _ => continue,
        };
        let edge = (glyphs::NOTEHEAD_RX_U + 0.2) * space;
        let (near_x, far_x) = if from_left {
            (cx - edge, cx - edge - 1.6 * space)
        } else {
            (cx + edge, cx + edge + 1.6 * space)
        };
        // SVG y grows downward: a scoop starts below, a doit ends above.
        let far_y = cy + rise * 1.3 * space;
        let (control_x, control_y) = if from_left {
            (near_x - 0.4 * space, cy + rise * 0.1 * space)
        } else {
            (near_x + 0.9 * space, cy)
        };
        let _ = write!(
            body,
            r#"<path class="acorde-articulation {class}" d="M {},{} Q {},{} {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
            f(far_x),
            f(far_y),
            f(control_x),
            f(control_y),
            f(near_x),
            f(cy),
            f(0.1 * space)
        );
    }
}

/// Parentheses around a ghost note's notehead.
fn notehead_parentheses(cx: f32, cy: f32, space: f32) -> String {
    let half_w = (glyphs::NOTEHEAD_RX_U + 0.22) * space;
    let half_h = 0.6 * space;
    let bulge = 0.18 * space;
    let sw = f(0.08 * space);
    let arc = |x: f32, bow: f32| {
        format!(
            r#"<path d="M {x1},{y1} Q {xc},{yc} {x1},{y2}" fill="none" stroke="black" stroke-width="{sw}"/>"#,
            x1 = f(x),
            y1 = f(cy - half_h),
            xc = f(x + bow),
            yc = f(cy),
            y2 = f(cy + half_h)
        )
    };
    format!(
        r#"<g class="acorde-ghost">{}{}</g>"#,
        arc(cx - half_w, -bulge),
        arc(cx + half_w, bulge)
    )
}

fn courtesy_wrapped(alter: i8, cx: f32, cy: f32, space: f32) -> String {
    let glyph = glyphs::accidental(alter, cx, cy, space);
    let half_w = (glyphs::accidental_width_u(alter) / 2.0 + 0.15) * space;
    let half_h = 0.9 * space;
    let sw = f(0.07 * space);
    let left = format!(
        r#"<path d="M {x1},{y1} Q {xc},{yc} {x1},{y2}" fill="none" stroke="black" stroke-width="{sw}"/>"#,
        x1 = f(cx - half_w),
        y1 = f(cy - half_h),
        xc = f(cx - half_w - 0.15 * space),
        yc = f(cy),
        y2 = f(cy + half_h)
    );
    let right = format!(
        r#"<path d="M {x1},{y1} Q {xc},{yc} {x1},{y2}" fill="none" stroke="black" stroke-width="{sw}"/>"#,
        x1 = f(cx + half_w),
        y1 = f(cy - half_h),
        xc = f(cx + half_w + 0.15 * space),
        yc = f(cy),
        y2 = f(cy + half_h)
    );
    format!(r#"<g class="acorde-courtesy">{left}{glyph}{right}</g>"#)
}

#[cfg(test)]
mod tests {
    #[test]
    fn cross_system_ties_use_each_system_edges() {
        use acorde_core::{Duration, Note, Pitch, Score, Step};
        let mut score = Score::new("Tie", 120, 4, 4, 0, 2);
        let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
        first.tie_start = true;
        let mut second = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
        second.tie_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![first];
        score.parts[0].staves[0].measures[1].voices[0] = vec![second];
        let points = FromIterator::from_iter([
            ((0, 0, 0, 0, 0), (50.0, 40.0, true, 0)),
            ((0, 0, 1, 0, 0), (110.0, 100.0, true, 1)),
        ]);
        let mut svg = String::new();
        super::render_ties(
            &mut svg,
            &score,
            &points,
            &Default::default(),
            &[(10.0, 180.0), (73.0, 200.0)],
            10.0,
        );
        let paths: Vec<_> = svg.split("<path ").skip(1).collect();
        assert_eq!(paths.len(), 2, "{svg}");
        assert!(paths[0].contains("180.00,"), "{svg}");
        assert!(paths[1].contains("M 73.00,"), "{svg}");
    }

    #[cfg(feature = "font-metrics")]
    #[test]
    fn cross_system_slur_resumes_after_the_indented_systems_clef() {
        use acorde_core::{Duration, Note, Pitch, Score, Step};
        let mut score = Score::new("Slur", 120, 4, 4, 0, 2);
        let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
        first.slur_start = true;
        let mut second = Note::new(Pitch::new(Step::C, 4), Duration::Whole);
        second.slur_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![first];
        score.parts[0].staves[0].measures[1].voices[0] = vec![second];
        let layout = acorde_layout::compute_layout(
            &score,
            &acorde_layout::LayoutConfig {
                measures_per_row: 1,
                ..Default::default()
            },
        );
        let placement = super::PrintRowPlacement {
            row_tops_px: &[200.0, 500.0],
            row_width_factors: &[1.0, 0.8],
            row_left_offsets_px: &[0.0, 100.0],
            canvas_height_px: 900.0,
            row_staff_gaps_u: None,
            row_lyric_baselines_u: None,
        };
        let config = crate::SvgRenderConfig::new(crate::SvgRenderOptions::default());
        let (svg, _) = super::build_svg_with_metadata_placement(
            &score,
            &layout,
            &config,
            Some(&placement),
            None,
        )
        .unwrap();
        let doc = roxmltree::Document::parse(&svg).unwrap();
        let staff_lines = doc
            .descendants()
            .filter(|node| node.attribute("class") == Some("acorde-staff-line"))
            .collect::<Vec<_>>();
        let second_staff_x = staff_lines[5]
            .attribute("x1")
            .unwrap()
            .parse::<f32>()
            .unwrap();
        let slurs = doc
            .descendants()
            .filter(|node| node.attribute("class") == Some("acorde-slur"))
            .collect::<Vec<_>>();
        assert_eq!(slurs.len(), 2);
        let path = slurs[1].attribute("d").unwrap();
        let start_x = path
            .strip_prefix("M ")
            .unwrap()
            .split(',')
            .next()
            .unwrap()
            .parse::<f32>()
            .unwrap();
        // It resumes after the indented system's clef, not across it, and still
        // before the note it ends on.
        let end_x = path
            .split(' ')
            .nth(4)
            .and_then(|point| point.split(',').next())
            .and_then(|x| x.parse::<f32>().ok())
            .unwrap();
        assert!(start_x > second_staff_x + 20.0, "{path} {second_staff_x}");
        assert!(start_x < end_x, "{path}");
    }

    #[test]
    fn repeat_marks_keep_visible_print_gaps_between_ink() {
        use acorde_core::Barline;
        use quick_xml::{Reader, events::Event};
        for kind in [
            Barline::RepeatStart,
            Barline::RepeatEnd,
            Barline::RepeatBoth,
        ] {
            let mut svg = String::new();
            super::write_barline(&mut svg, &kind, 100.0, 0.0, 40.0, &[(0.0, 40.0)], 10.0);
            let mut reader = Reader::from_str(&svg);
            let mut lines = Vec::new();
            let mut dots = Vec::new();
            loop {
                match reader.read_event().unwrap() {
                    Event::Empty(element) => {
                        let value = |key: &[u8]| -> f32 {
                            element
                                .attributes()
                                .map(Result::unwrap)
                                .find(|attr| attr.key.as_ref() == key)
                                .unwrap()
                                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                .unwrap()
                                .parse()
                                .unwrap()
                        };
                        match element.name().as_ref() {
                            b"line" => lines.push((value(b"x1"), value(b"stroke-width") / 2.0)),
                            b"circle" => dots.push((value(b"cx"), value(b"r"))),
                            _ => {}
                        }
                    }
                    Event::Eof => break,
                    _ => {}
                }
            }
            assert_eq!(dots.len(), if kind == Barline::RepeatBoth { 4 } else { 2 });
            for &(cx, radius) in &dots {
                assert!(radius >= 1.5);
                for &(x, half_width) in &lines {
                    // At 1.8 mm staff space, this leaves at least 0.34 mm of white.
                    assert!((cx - x).abs() - radius - half_width >= 1.89);
                }
            }
            for (i, &(x, half_width)) in lines.iter().enumerate() {
                for &(other, other_half) in &lines[i + 1..] {
                    assert!((x - other).abs() - half_width - other_half >= 1.9);
                }
            }
        }
    }

    #[test]
    fn text_render_reports_when_no_horizontal_gap_remains() {
        let mut measure = acorde_core::Measure::empty(4, 4);
        measure.texts.push({
            let mut value = acorde_core::StyledText::new(
                acorde_core::TextStyle::Expression,
                "a long instruction",
            );
            value.placement = Some("above".into());
            value
        });
        let mut svg = String::new();
        let clear = super::render_measure_text(
            &mut svg,
            &measure,
            0,
            0,
            0,
            4.0,
            10.0,
            0.0,
            200.0,
            20.0,
            10.0,
            false,
            1.0,
            &Default::default(),
            &[],
            &[(10.0, 138.0)],
            None,
            &[],
            false,
        )
        .unwrap();
        assert!(!clear);
    }

    #[test]
    fn text_gap_selects_nearest_available_side_and_reports_no_room() {
        assert_eq!(
            super::nearest_text_gap(5.0, 0.0, 12.0, vec![(3.0, 7.0)]),
            Some(3.0)
        );
        assert_eq!(
            super::nearest_text_gap(6.0, 0.0, 12.0, vec![(3.0, 7.0), (6.0, 10.0)]),
            Some(3.0)
        );
        assert_eq!(
            super::nearest_text_gap(8.0, 0.0, 12.0, vec![(3.0, 7.0), (6.0, 10.0)]),
            Some(10.0)
        );
        assert_eq!(
            super::nearest_text_gap(5.0, 0.0, 12.0, vec![(-1.0, 13.0)]),
            None
        );
    }
    use super::{
        MeasureSemanticAnnotationKinds, Note, OwnedTabTechniqueSegment, accidental_footprint_u,
        build_svg, content_horizontal_margins, measure_text_beat_x, measure_text_width_u,
        note_anchor_y, note_notation_footprint_u, render_articulation,
        render_measure_semantic_annotations, render_measure_text, resolve_adjacent_event_spacing,
        resolve_cross_voice_event_spacing, resolve_span_lane_offsets,
        resolve_tab_technique_lane_offsets, span_lane_baseline, tab_note_y,
        tab_technique_control_y,
    };
    use crate::SvgRenderOptions;
    use acorde_core::{
        Articulation, ChordSymbol, Duration, Dynamic, GuitarTechnique, HairpinKind, Lyric, Measure,
        NotationSpanner, NotationSpannerKind, NoteAddr, NoteHead, OttavaKind, Pitch, Score, Step,
        StyledText, TabPosition, TablatureConfig, TextStyle,
    };
    use acorde_layout::{LayoutConfig, SpanMark, compute_layout};
    use std::collections::HashMap;

    #[test]
    fn bowing_signs_remain_upright_above_and_below_the_staff() {
        for dir in [-1.0, 1.0] {
            for (mark, up_bow) in [(Articulation::UpBow, true), (Articulation::DownBow, false)] {
                let mut svg = String::new();
                render_articulation(&mut svg, &mark, 10.0, 20.0, dir, 2.0);
                let doc = roxmltree::Document::parse(&svg).unwrap();
                let coordinates: Vec<f32> = doc
                    .root_element()
                    .attribute("d")
                    .unwrap()
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter_map(|s| s.parse().ok())
                    .collect();
                if up_bow {
                    assert_eq!(coordinates[1], coordinates[5]);
                    assert!(coordinates[3] > coordinates[1], "up-bow must point down");
                } else {
                    assert_eq!(coordinates[3], coordinates[5]);
                    assert_eq!(coordinates[1], coordinates[7]);
                    assert!(coordinates[3] < coordinates[1], "down-bow must open down");
                }
            }
        }
    }

    #[test]
    fn measured_accidentals_reserve_only_the_left_side_of_the_anchor() {
        let mut score = Score::new("spacing", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Half),
            Note::new(Pitch::new(Step::D, 4), Duration::Half),
        ];
        let empty = HashMap::new();
        let plain = super::measured_columns(&score, 0, 4.0, &empty, &empty);
        let accidental = FromIterator::from_iter([((0, 0, 0, 0, 0, 0), 1)]);
        let marked = super::measured_columns(&score, 0, 4.0, &accidental, &empty);
        // An accidental on the first note increases the opening clearance,
        // while the distance to the following unaltered note stays identical.
        assert!(marked.lead_with_room(0.0) > plain.lead_with_room(0.0));
        assert_eq!(marked.gaps, plain.gaps);
    }

    #[test]
    fn interleaved_staves_share_rhythmic_columns_without_full_head_gaps_between_staves() {
        let mut score = Score::new("polyrhythm", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = (0..4)
            .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
            .collect();
        let mut lower = acorde_core::Staff::new(acorde_core::Clef::Bass);
        let mut bar = Measure::empty(4, 4);
        bar.voices[0] = (0..6)
            .map(|_| {
                let mut n = Note::new(Pitch::new(Step::C, 3), Duration::Quarter);
                n.tuplet = Some(acorde_core::TupletInfo {
                    actual_notes: 3,
                    normal_notes: 2,
                });
                n
            })
            .collect();
        lower.measures.push(bar);
        score.parts[0].staves.push(lower);
        let empty = HashMap::new();
        let split = super::measured_columns(&score, 0, 4.0, &empty, &empty);
        // Every pair of consecutive notes on either actual staff retains the
        // required head clearance, even with another staff's onset between them.
        for step in [1.0, 2.0 / 3.0] {
            let mut beat = 0.0;
            while beat + step < 4.0 - 1e-8 {
                let gap: f32 = split
                    .onsets
                    .iter()
                    .zip(&split.gaps)
                    .filter(|(t, _)| **t >= beat - 1e-8 && **t < beat + step - 1e-8)
                    .map(|(_, g)| g.minimum_mm)
                    .sum();
                assert!(gap >= 1.47 - 1e-5);
                beat += step;
            }
        }
        let lower = score.parts[0].staves.pop().unwrap();
        score.parts[0].staves[0].measures[0].voices[1] = lower.measures[0].voices[0].clone();
        let combined = super::measured_columns(&score, 0, 4.0, &empty, &empty);
        assert_eq!(split.onsets, combined.onsets);
        assert!(split.spacing().minimum_mm < combined.spacing().minimum_mm);
    }

    #[test]
    fn figured_bass_standalone_accidental_uses_music_symbol() {
        let mut measure = Measure::empty(4, 4);
        measure.figured_bass.push({
            let mut value = acorde_core::FiguredBassFigure::default();
            value.prefix = Some("sharp".into());
            value
        });
        assert_eq!(
            super::figured_bass_display_text(&measure).as_deref(),
            Some("♯")
        );
    }

    #[test]
    fn figured_bass_raised_and_augmented_suffixes_print_as_signs() {
        // Corelli, op. 1 no. 6 (a v28 print holdout failure): MusicXML's
        // `backslash` and `cross` suffixes were printed as the words.
        let mut measure = Measure::empty(4, 4);
        for (number, suffix) in [("6", "backslash"), ("4", "cross"), ("5", "slash")] {
            let mut value = acorde_core::FiguredBassFigure::default();
            value.number = number.into();
            value.suffix = Some(suffix.into());
            measure.figured_bass.push(value);
        }
        assert_eq!(
            super::figured_bass_display_text(&measure).as_deref(),
            Some("6\\ 4+ 5/")
        );
    }

    #[test]
    fn hairpin_gap_does_not_expand_without_an_adjacent_hairpin() {
        let mut score = Score::new("ordinary", 120, 4, 4, 0, 1);
        let mut lower = acorde_core::Staff::new(acorde_core::Clef::Bass);
        let mut bar = Measure::empty(4, 4);
        bar.voices[0] = vec![Note::new(Pitch::new(Step::A, 5), Duration::Half)];
        lower.measures.push(bar);
        score.parts[0].staves.push(lower);
        let layout = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(
            super::required_hairpin_staff_gap(&score, &layout, 10.0),
            10.0
        );
        let notes = &mut score.parts[0].staves[0].measures[0].voices[0];
        *notes = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Half),
            Note::new(Pitch::new(Step::D, 4), Duration::Half),
        ];
        notes[0].hairpin_start = Some(HairpinKind::Crescendo);
        notes[0].hairpin_above = Some(true);
        notes[1].hairpin_end = true;
        let layout = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(
            super::required_hairpin_staff_gap(&score, &layout, 10.0),
            10.0
        );
    }

    #[test]
    fn direction_beat_tracks_reflowed_note_spacing() {
        let mut measure = Measure::empty(4, 4);
        measure.voices[0] = (0..4)
            .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
            .collect();
        let note_points = FromIterator::from_iter([
            ((0, 0, 0, 0, 0), (100.0, 200.0, true, 0)),
            ((0, 0, 0, 0, 1), (142.0, 200.0, true, 0)),
            ((0, 0, 0, 0, 2), (187.0, 200.0, true, 0)),
            ((0, 0, 0, 0, 3), (221.0, 200.0, true, 0)),
        ]);
        assert_eq!(
            measure_text_beat_x(&measure, 0, 0, 0, 1.0, &note_points, None),
            Some(142.0)
        );
        assert_eq!(
            measure_text_beat_x(&measure, 0, 0, 0, 0.5, &note_points, None),
            Some(121.0)
        );
    }

    #[test]
    fn print_direction_uses_beat_anchor_instead_of_measure_start() {
        let mut measure = Measure::empty(4, 4);
        measure.voices[0] = (0..2)
            .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
            .collect();
        measure.texts.push({
            let mut value = StyledText::new(TextStyle::Expression, "L.H.");
            value.position_beats = Some(1.0);
            value.placement = Some("above".into());
            value
        });
        let note_points = FromIterator::from_iter([
            ((0, 0, 0, 0, 0), (100.0, 200.0, true, 0)),
            ((0, 0, 0, 0, 1), (160.0, 200.0, true, 0)),
        ]);
        let mut body = String::new();
        render_measure_text(
            &mut body,
            &measure,
            0,
            0,
            0,
            4.0,
            100.0,
            90.0,
            200.0,
            200.0,
            10.0,
            false,
            3.0,
            &note_points,
            &[],
            &[],
            None,
            &[],
            false,
        )
        .expect("positioned print direction renders");
        let text_x = body
            .split("class=\"acorde-measure-text")
            .nth(1)
            .and_then(|value| value.split(" x=\"").nth(1))
            .and_then(|value| value.split('"').next())
            .and_then(|value| value.parse::<f32>().ok())
            .expect("direction x coordinate");
        assert!((text_x - 160.0).abs() < 0.01, "{body}");
    }

    #[test]
    fn technique_and_ornament_marks_have_visible_svg_geometry() {
        let visible = [
            (Articulation::Tap, "acorde-tap"),
            (Articulation::LeftHandTap, "acorde-left-hand-tap"),
            (Articulation::Vibrato, "acorde-vibrato"),
            (Articulation::Staccato, "acorde-staccato"),
            (Articulation::Staccatissimo, "acorde-staccatissimo"),
            (Articulation::Accent, "acorde-accent"),
            (Articulation::Marcato, "acorde-accent"),
            (Articulation::Tenuto, "acorde-tenuto"),
            (Articulation::BreathMark, "acorde-breath-mark"),
            (Articulation::Caesura, "acorde-caesura"),
            (Articulation::DownBow, "acorde-down-bow"),
            (Articulation::UpBow, "acorde-up-bow"),
            (Articulation::Harmonic, "acorde-harmonic"),
            (Articulation::OpenString, "acorde-open-string"),
            (Articulation::Stopped, "acorde-stopped"),
            (Articulation::SnapPizzicato, "acorde-snap-pizzicato"),
            (Articulation::Fermata, "acorde-fermata"),
            (Articulation::Mordent, "acorde-mordent"),
            (Articulation::InvertedMordent, "acorde-inverted-mordent"),
            (Articulation::Shake, "acorde-shake"),
            (Articulation::Turn, "acorde-turn"),
            (Articulation::InvertedTurn, "acorde-inverted-turn"),
            (Articulation::Trill, "acorde-trill"),
            (Articulation::Tremolo(3), "acorde-tremolo"),
        ];
        for (mark, class) in visible {
            let mut svg = String::new();
            render_articulation(&mut svg, &mark, 100.0, 50.0, -1.0, 10.0);
            assert!(svg.contains(class), "{mark:?} lost its SVG class: {svg}");
            assert!(
                !svg.contains("NaN") && !svg.contains("inf"),
                "{mark:?}: {svg}"
            );
        }

        for mark in [
            Articulation::Scoop,
            Articulation::Plop,
            Articulation::Doit,
            Articulation::Falloff,
        ] {
            let mut svg = String::new();
            render_articulation(&mut svg, &mark, 100.0, 50.0, -1.0, 10.0);
            assert!(svg.is_empty(), "{mark:?} must be drawn by chord lines");
        }
    }

    #[test]
    fn an_accent_is_a_wedge_opening_to_the_left() {
        // German, "My Song Is of the Sturdy North" (v81 print holdout): accents were
        // drawn as upright carets, which read as marcato marks.
        for dir in [-1.0, 1.0] {
            let mut svg = String::new();
            render_articulation(&mut svg, &Articulation::Accent, 100.0, 50.0, dir, 10.0);
            let points: Vec<f32> = svg
                .split("d=\"")
                .nth(1)
                .and_then(|d| d.split('"').next())
                .expect("the accent is a path")
                .split([' ', ','])
                .filter_map(|v| v.parse().ok())
                .collect();
            let [x1, y1, x2, y2, x3, y3] = points[..] else {
                panic!("the accent is not one wedge: {svg}");
            };
            assert!(
                (x1 - x3).abs() < 1e-3 && x2 > x1 + 5.0,
                "the accent's point must face right: {svg}"
            );
            assert!(
                y1 < y2 && y2 < y3 && (y2 - (y1 + y3) / 2.0).abs() < 1e-3,
                "the accent's arms must open evenly to the left: {svg}"
            );
        }
    }

    #[test]
    fn fermata_and_tremolo_render_above_and_below_with_bounded_strokes() {
        let mut above = String::new();
        let mut below = String::new();
        render_articulation(&mut above, &Articulation::Fermata, 100.0, 50.0, -1.0, 10.0);
        render_articulation(&mut below, &Articulation::Fermata, 100.0, 50.0, 1.0, 10.0);
        assert_ne!(above, below);
        assert!(above.contains("acorde-fermata") && below.contains("acorde-fermata"));

        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.articulations.push(Articulation::Tremolo(9));
        let mut strokes = String::new();
        super::write_stem_tremolo(&mut strokes, &note, 100.0, 50.0, true, 10.0);
        assert!(strokes.contains("data-strokes=\"4\""));
        assert_eq!(strokes.matches(" Z").count(), 4);
    }

    #[test]
    fn adjacent_event_spacing_is_pitch_aware_and_atomic() {
        let notes = vec![
            Note::new(Pitch::with_alter(Step::C, 5, 1), Duration::Quarter),
            Note::new(Pitch::with_alter(Step::D, 5, -1), Duration::Quarter),
        ];

        let mut positions = [0.0, 1.0];
        resolve_adjacent_event_spacing(&notes, &mut positions, 0.0, 30.0, 10.0);
        assert!(positions[1] > 1.0);

        let mut tight_positions = [0.0, 1.0];
        resolve_adjacent_event_spacing(&notes, &mut tight_positions, 0.0, 1.1, 10.0);
        assert_eq!(tight_positions, [0.0, 1.0]);
    }

    #[test]
    fn shared_lyric_lane_moves_overlapping_voice_text_downward() {
        let mut measure = Measure::empty(4, 4);
        for voice in measure.voices.iter_mut().take(2) {
            let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
            note.lyric = Some(Lyric {
                placement_above: None,
                text: "same lyric".into(),
                syllabic: "single".into(),
                extend: false,
            });
            *voice = vec![note];
        }
        let mut note_points = super::NotePointMap::default();
        note_points.insert((0, 0, 0, 0, 0), (100.0, 200.0, true, 0));
        note_points.insert((0, 0, 0, 1, 0), (100.0, 200.0, false, 0));
        assert_eq!(measure.voices[1].len(), 1);
        assert!(measure.voices[1][0].lyric.is_some());
        assert!(note_points.contains_key(&(0, 0, 0, 1, 0)));
        let mut body = String::new();
        render_measure_semantic_annotations(
            &mut body,
            &measure,
            0,
            0,
            0,
            &note_points,
            24.0,
            MeasureSemanticAnnotationKinds {
                lyrics: true,
                dynamics_and_chords: false,
                articulations: false,
            },
        )
        .expect("shared lyrics render");
        let lyric_ys = body
            .match_indices("class=\"acorde-lyric\"")
            .map(|(index, _)| {
                body[index..]
                    .split(" y=\"")
                    .nth(1)
                    .and_then(|value| value.split('"').next())
                    .and_then(|value| value.parse::<f32>().ok())
                    .expect("lyric y")
            })
            .collect::<Vec<_>>();
        assert_eq!(lyric_ys.len(), 2, "{body}");
        assert!((lyric_ys[0] - lyric_ys[1]).abs() >= 23.0);
    }

    #[test]
    fn shared_dynamic_and_chord_lanes_separate_overlapping_voice_text() {
        let mut measure = Measure::empty(4, 4);
        for voice in measure.voices.iter_mut().take(2) {
            let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
            note.dynamic = Some(Dynamic::Mf);
            note.chord_symbol = Some({
                let mut value = ChordSymbol::default();
                value.root = "C".into();
                value.kind = "major".into();
                value
            });
            *voice = vec![note];
        }
        let mut note_points = super::NotePointMap::default();
        note_points.insert((0, 0, 0, 0, 0), (100.0, 200.0, true, 0));
        note_points.insert((0, 0, 0, 1, 0), (100.0, 200.0, true, 0));
        let mut body = String::new();
        render_measure_semantic_annotations(
            &mut body,
            &measure,
            0,
            0,
            0,
            &note_points,
            24.0,
            MeasureSemanticAnnotationKinds {
                lyrics: false,
                dynamics_and_chords: true,
                articulations: false,
            },
        )
        .expect("shared dynamic/chord render");
        for class in ["acorde-dynamic", "acorde-chord-symbol"] {
            let ys = body
                .match_indices(&format!("class=\"{class}\""))
                .map(|(index, _)| {
                    body[index..]
                        .split(" y=\"")
                        .nth(1)
                        .and_then(|value| value.split('\"').next())
                        .and_then(|value| value.parse::<f32>().ok())
                        .expect("annotation y")
                })
                .collect::<Vec<_>>();
            assert_eq!(ys.len(), 2, "{body}");
            assert!((ys[0] - ys[1]).abs() >= 23.0, "{class}: {body}");
        }
    }

    #[test]
    fn shared_semantic_lane_separates_dynamic_and_articulation() {
        let mut measure = Measure::empty(4, 4);
        let mut dynamic = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        dynamic.dynamic = Some(Dynamic::Mf);
        measure.voices[0] = vec![dynamic];
        let mut articulation = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
        articulation.articulations.push(Articulation::Staccato);
        measure.voices[1] = vec![articulation];

        let note_points = FromIterator::from_iter([
            ((0, 0, 0, 0, 0), (100.0, 200.0, true, 0)),
            ((0, 0, 0, 1, 0), (100.0, 132.8, true, 0)),
        ]);
        let mut body = String::new();
        render_measure_semantic_annotations(
            &mut body,
            &measure,
            0,
            0,
            0,
            &note_points,
            24.0,
            MeasureSemanticAnnotationKinds::ALL,
        )
        .expect("shared semantic annotations render");

        let dynamic_y = body
            .split("class=\"acorde-dynamic\"")
            .nth(1)
            .and_then(|value| value.split(" y=\"").nth(1))
            .and_then(|value| value.split('"').next())
            .and_then(|value| value.parse::<f32>().ok())
            .expect("dynamic y");
        let articulation_y = body
            .split("class=\"acorde-articulation")
            .nth(1)
            .and_then(|value| value.split(" cy=\"").nth(1))
            .and_then(|value| value.split('"').next())
            .and_then(|value| value.parse::<f32>().ok())
            .expect("articulation y");
        assert!((dynamic_y - articulation_y).abs() >= 23.0, "{body}");
    }

    #[test]
    fn measure_text_escapes_resolved_annotation_obstacle() {
        let mut measure = Measure::empty(4, 4);
        measure
            .texts
            .push(StyledText::new(TextStyle::Expression, "dolce"));
        let obstacle = {
            let mut value = acorde_layout::GlyphPlacement::default();
            value.resource_key = "resolved-dynamic".into();
            value.metrics = {
                let mut value = acorde_layout::GlyphMetrics::default();
                value.advance_mm = 0.0;
                value.left_mm = 0.0;
                value.top_mm = -18.72;
                value.width_mm = 60.0;
                value.height_mm = 21.6;
                value
            };
            value.x_mm = 10.0;
            value.y_mm = 51.2;
            value.priority = 1;
            value
        };
        let mut body = String::new();
        render_measure_text(
            &mut body,
            &measure,
            0,
            0,
            0,
            4.0,
            10.0,
            0.0,
            200.0,
            100.0,
            24.0,
            false,
            1.0,
            &Default::default(),
            &[obstacle],
            &[],
            None,
            &[],
            false,
        )
        .expect("measure text renders");
        let text_y = body
            .split("class=\"acorde-measure-text")
            .nth(1)
            .and_then(|value| value.split(" y=\"").nth(1))
            .and_then(|value| value.split('"').next())
            .and_then(|value| value.parse::<f32>().ok())
            .expect("measure text y");
        assert!(text_y < 51.2, "{body}");
    }

    #[test]
    fn shared_articulation_lane_separates_overlapping_voice_marks() {
        let mut measure = Measure::empty(4, 4);
        for voice in measure.voices.iter_mut().take(2) {
            let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
            note.articulations.push(Articulation::Staccato);
            *voice = vec![note];
        }
        let mut note_points = super::NotePointMap::default();
        note_points.insert((0, 0, 0, 0, 0), (100.0, 200.0, true, 0));
        note_points.insert((0, 0, 0, 1, 0), (100.0, 200.0, true, 0));
        let mut body = String::new();
        render_measure_semantic_annotations(
            &mut body,
            &measure,
            0,
            0,
            0,
            &note_points,
            24.0,
            MeasureSemanticAnnotationKinds {
                lyrics: false,
                dynamics_and_chords: false,
                articulations: true,
            },
        )
        .expect("shared articulation render");
        let articulation_ys = body
            .match_indices("class=\"acorde-articulation")
            .map(|(index, _)| {
                body[index..]
                    .split(" cy=\"")
                    .nth(1)
                    .and_then(|value| value.split('\"').next())
                    .and_then(|value| value.parse::<f32>().ok())
                    .expect("articulation y")
            })
            .collect::<Vec<_>>();
        assert_eq!(articulation_ys.len(), 2, "{body}");
        assert!((articulation_ys[0] - articulation_ys[1]).abs() >= 23.0);
    }

    #[test]
    fn tab_technique_curves_use_distinct_directions() {
        use acorde_core::GuitarTechnique;

        let hammer = tab_technique_control_y(&GuitarTechnique::HammerOn, 10.0, 12.0, 2.0);
        let pull = tab_technique_control_y(&GuitarTechnique::PullOff, 10.0, 12.0, 2.0);
        assert_eq!(hammer, 8.0);
        assert_eq!(pull, 14.0);
    }

    #[test]
    fn note_anchor_y_applies_authored_vertical_offset_once() {
        let mut note = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
        let baseline = note_anchor_y(&note, 0, true, 100.0, 10.0, None);
        note.offset_y = Some(20.0);
        let shifted = note_anchor_y(&note, 0, true, 100.0, 10.0, None);
        assert_eq!(shifted - baseline, 20.0);
    }

    #[test]
    fn tab_anchor_uses_the_first_authored_multi_string_position() {
        let mut note = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
        note.tab_positions = vec![
            TabPosition { string: 4, fret: 5 },
            TabPosition { string: 2, fret: 7 },
        ];
        let tab = TablatureConfig {
            lines: 6,
            tuning_midi: vec![64, 59, 55, 50, 45, 40],
            capo: 0,
        };
        assert_eq!(tab_note_y(&note, &tab, 100.0, 10.0), 80.0);
    }

    #[test]
    fn adjacent_accidental_columns_expand_left_content_margin() {
        let mut score = Score::default();
        let refs = vec![(0, 0)];
        score.parts[0].short_name.clear();
        let empty = HashMap::new();
        let plain = content_horizontal_margins(&score, &refs, &empty, &empty, None).0;
        let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
        voice.clear();
        let mut note = Note::new(Pitch::with_alter(Step::C, 5, 1), Duration::Quarter);
        note.pitches.push(Pitch::with_alter(Step::D, 5, 1));
        voice.push(note);
        let expanded = content_horizontal_margins(&score, &refs, &empty, &empty, None).0;
        assert!(expanded > plain);
    }

    #[test]
    fn measure_text_width_estimate_is_deterministic_and_bounded() {
        assert_eq!(measure_text_width_u("tempo"), 2.8);
        assert_eq!(measure_text_width_u(&"x".repeat(1_000)), 64.0);
    }

    #[test]
    fn wide_noteheads_receive_a_larger_clearance_footprint() {
        let normal = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
        let mut cross = normal.clone();
        cross.note_head = NoteHead::Cross;
        let mut normal_positions = [0.0, 1.0];
        resolve_adjacent_event_spacing(
            &[normal.clone(), normal],
            &mut normal_positions,
            0.0,
            30.0,
            10.0,
        );
        let mut cross_positions = [0.0, 1.0];
        resolve_adjacent_event_spacing(
            &[cross.clone(), cross],
            &mut cross_positions,
            0.0,
            30.0,
            10.0,
        );
        assert!(cross_positions[1] > normal_positions[1]);
    }

    #[test]
    fn long_note_annotations_receive_a_larger_clearance_footprint() {
        let plain = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
        let mut annotated = plain.clone();
        annotated.lyric = Some(Lyric {
            placement_above: None,
            text: "long-syllable".to_owned(),
            syllabic: "single".to_owned(),
            extend: false,
        });
        let mut plain_positions = [0.0, 1.0];
        resolve_adjacent_event_spacing(
            &[plain.clone(), plain.clone()],
            &mut plain_positions,
            0.0,
            100.0,
            10.0,
        );
        let mut annotated_positions = [0.0, 1.0];
        resolve_adjacent_event_spacing(
            &[annotated, plain],
            &mut annotated_positions,
            0.0,
            100.0,
            10.0,
        );
        assert!(annotated_positions[1] > plain_positions[1]);
    }

    #[test]
    fn multi_string_tab_positions_receive_a_larger_clearance_footprint() {
        use acorde_core::TabPosition;

        let plain = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
        let mut tabbed = plain.clone();
        tabbed.tab_positions = vec![
            TabPosition {
                string: 1,
                fret: 12,
            },
            TabPosition {
                string: 2,
                fret: 10,
            },
        ];
        let mut plain_positions = [0.0, 1.0];
        resolve_adjacent_event_spacing(
            &[plain.clone(), plain.clone()],
            &mut plain_positions,
            0.0,
            100.0,
            10.0,
        );
        let mut tab_positions = [0.0, 1.0];
        resolve_adjacent_event_spacing(&[tabbed, plain], &mut tab_positions, 0.0, 100.0, 10.0);
        assert!(tab_positions[1] > plain_positions[1]);
    }

    #[test]
    fn cross_voice_annotation_spacing_is_atomic() {
        let prior = Note::new(Pitch::new(Step::C, 5), Duration::Quarter);
        let mut current = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
        current.lyric = Some(Lyric {
            placement_above: None,
            text: "a wide lyric".into(),
            syllabic: "single".into(),
            extend: false,
        });
        let prior_events = [(0.0, &prior, 0.0)];

        let mut positions = [1.0];
        resolve_cross_voice_event_spacing(
            &[current.clone()],
            &mut positions,
            &prior_events,
            0.0,
            30.0,
            1.0,
            true,
        );
        assert!(positions[0] > 1.0);

        let mut tight_positions = [1.0];
        resolve_cross_voice_event_spacing(
            &[current],
            &mut tight_positions,
            &prior_events,
            0.0,
            1.1,
            1.0,
            true,
        );
        assert_eq!(tight_positions, [1.0]);
    }

    #[test]
    fn unpitched_display_alter_does_not_reserve_pitched_accidental_width() {
        let mut pitched = Note::new(Pitch::with_alter(Step::C, 5, 1), Duration::Quarter);
        let mut unpitched = pitched.clone();
        unpitched.is_unpitched = true;
        assert!(note_notation_footprint_u(&pitched) > note_notation_footprint_u(&unpitched));
        pitched.is_unpitched = true;
        assert_eq!(
            note_notation_footprint_u(&pitched),
            note_notation_footprint_u(&unpitched)
        );
    }

    #[test]
    fn chord_accidentals_reserve_each_visible_column() {
        let single = Note::new(Pitch::with_alter(Step::C, 5, 1), Duration::Quarter);
        let mut chord = single.clone();
        chord.pitches.push(Pitch::with_alter(Step::D, 5, -1));
        assert!(accidental_footprint_u(&chord) > accidental_footprint_u(&single));

        let mut single_positions = [0.0, 1.0];
        resolve_adjacent_event_spacing(
            &[single.clone(), single.clone()],
            &mut single_positions,
            0.0,
            100.0,
            10.0,
        );
        let mut chord_positions = [0.0, 1.0];
        resolve_adjacent_event_spacing(&[chord, single], &mut chord_positions, 0.0, 100.0, 10.0);
        assert!(chord_positions[1] > single_positions[1]);
    }

    #[test]
    fn interactive_svg_exposes_typed_spanner_stable_identity() {
        let mut score = Score::new("Spanner", 120, 2, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
            Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
        ];
        score.spanners.push({
            let mut value = NotationSpanner::new(
                "svg-slur-2".to_string(),
                NotationSpannerKind::Slur,
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 0,
                },
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 1,
                },
            );
            value.number = Some(2);
            value
        });
        let layout = compute_layout(&score, &LayoutConfig::default());
        let svg = build_svg(&score, &layout, &SvgRenderOptions::default()).expect("renders");
        assert!(svg.contains("data-acorde-span-id=\"svg-slur-2\""));
        assert!(svg.contains("data-acorde-span=\"slur\""));
    }

    #[test]
    fn overlapping_span_segments_receive_stable_separate_collision_lanes() {
        let mut score = Score::new("Span lanes", 120, 2, 4, 0, 1);
        let mut start = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        start.hairpin_start = Some(HairpinKind::Crescendo);
        start.pedal_start = true;
        let mut end = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
        end.hairpin_end = true;
        end.pedal_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![start, end];
        let layout = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(layout.spans.len(), 2);

        let points = FromIterator::from_iter([
            ((0, 0, 0, 0, 0), (30.0, 100.0, true, 0)),
            ((0, 0, 0, 0, 1), (90.0, 100.0, true, 0)),
        ]);
        let offsets = resolve_span_lane_offsets(&layout, &points, 200.0, 1.0, 1.0, 10.0, &[]);
        assert_eq!(offsets.len(), 2);
        assert_ne!(offsets[&(0, 0)], offsets[&(1, 0)]);
    }

    #[test]
    fn span_lane_escapes_resolved_annotation_obstacle() {
        let mut score = Score::new("Span obstacle", 120, 2, 4, 0, 1);
        let mut start = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        start.hairpin_start = Some(HairpinKind::Crescendo);
        let mut end = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
        end.hairpin_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![start, end];
        let layout = compute_layout(&score, &LayoutConfig::default());
        let points = FromIterator::from_iter([
            ((0, 0, 0, 0, 0), (30.0, 100.0, true, 0)),
            ((0, 0, 0, 0, 1), (90.0, 100.0, true, 0)),
        ]);
        let obstacle = {
            let mut value = acorde_layout::GlyphPlacement::default();
            value.resource_key = "resolved-dynamic".into();
            value.metrics = {
                let mut value = acorde_layout::GlyphMetrics::default();
                value.advance_mm = 0.0;
                value.left_mm = 30.0;
                value.top_mm = -4.0;
                value.width_mm = 60.0;
                value.height_mm = 8.0;
                value
            };
            value.x_mm = 0.0;
            value.y_mm = 120.0;
            value.priority = 1;
            value
        };
        let offsets =
            resolve_span_lane_offsets(&layout, &points, 200.0, 1.0, 1.0, 10.0, &[obstacle]);
        assert_ne!(offsets[&(0, 0)], 0.0);
    }

    #[test]
    fn ottava_span_lane_scales_with_staff_size() {
        let addr = NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        };
        let span = SpanMark::Ottava {
            kind: OttavaKind::Va8,
            start: addr.clone(),
            end: addr,
        };

        assert_eq!(span_lane_baseline(&span, 100.0, true, 10.0), (42.0, true));
    }

    #[test]
    fn overlapping_tab_connections_receive_stable_separate_collision_lanes() {
        let segments = vec![
            OwnedTabTechniqueSegment {
                technique: GuitarTechnique::Slide,
                string: 2,
                start_addr: "0:0:0:0:0".to_owned(),
                end_addr: "0:0:0:0:1".to_owned(),
                start: 30.0,
                y1: 100.0,
                end: 90.0,
                y2: 100.0,
            },
            OwnedTabTechniqueSegment {
                technique: GuitarTechnique::HammerOn,
                string: 2,
                start_addr: "0:0:0:1:0".to_owned(),
                end_addr: "0:0:0:1:1".to_owned(),
                start: 30.0,
                y1: 100.0,
                end: 90.0,
                y2: 100.0,
            },
        ];
        let offsets =
            resolve_tab_technique_lane_offsets(&segments, 10.0, &[]).expect("lanes resolve");
        assert_eq!(offsets.len(), 2);
        assert_ne!(offsets[0], offsets[1]);
    }
}

#[cfg(test)]
mod piano_brace_tests {
    #[test]
    fn localized_piano_names_get_the_implicit_brace() {
        for name in ["Piano", "Πιάνο", "Klavier", "ピアノ", "Harpsichord"] {
            let mut score = acorde_core::Score::template(acorde_core::ScoreTemplate::Piano);
            score.parts[0].name = name.to_owned();
            assert!(super::implicit_piano_brace(&score.parts[0]), "{name}");
        }
        let mut score = acorde_core::Score::template(acorde_core::ScoreTemplate::Piano);
        score.parts[0].name = "Organ".to_owned();
        assert!(!super::implicit_piano_brace(&score.parts[0]));
    }

    #[test]
    fn lyrics_over_high_notes_below_widen_the_staff_gap() {
        use acorde_core::{Duration, Lyric, Note, Pitch, Step};
        let mut score = acorde_core::Score::template(acorde_core::ScoreTemplate::Piano);
        let mut sung = Note::new(Pitch::new(Step::G, 4), Duration::Whole);
        sung.lyric = Some(Lyric {
            placement_above: None,
            text: "Lied".to_owned(),
            syllabic: "single".to_owned(),
            extend: false,
        });
        score.parts[0].staves[0].measures[0].voices[0] = vec![sung];
        assert_eq!(super::required_lyric_staff_gaps(&score, 6.0), vec![6.0]);
        let high = Note::new(Pitch::new(Step::C, 5), Duration::Whole);
        score.parts[0].staves[1].measures[0].voices[0] = vec![high];
        let unrelated_staff = score.parts[0].staves[1].clone();
        score.parts[0].staves.push(unrelated_staff);
        let gaps = super::required_lyric_staff_gaps(&score, 6.0);
        assert!(gaps[0] > 8.0);
        assert_eq!(gaps[1], 6.0);
        score.parts[0].staves[1].measures[0].voices[0][0].pitches[0].alter = -1;
        let altered_gaps = super::required_lyric_staff_gaps(&score, 6.0);
        assert!(altered_gaps[0] >= gaps[0] + 0.7);
        assert_eq!(altered_gaps[1], 6.0);
    }
}
