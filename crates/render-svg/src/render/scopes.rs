use super::*;

/// While alive, the bars' shared beat grids are recorded; dropping it clears them.
pub(super) struct PartBeatGridScope;

impl PartBeatGridScope {
    pub(super) fn new() -> Self {
        PART_BEAT_GRIDS.with(|grids| grids.borrow_mut().clear());
        Self
    }
}

impl Drop for PartBeatGridScope {
    fn drop(&mut self) {
        PART_BEAT_GRIDS.with(|grids| grids.borrow_mut().clear());
    }
}

pub(super) fn part_beat_grid(part: usize, measure_idx: usize) -> Vec<(f64, f32)> {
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
#[cfg_attr(not(feature = "font-metrics"), allow(dead_code))]
pub(crate) struct MeasuredMeasureLimitScope(pub(super) Option<f32>);

#[cfg_attr(not(feature = "font-metrics"), allow(dead_code))]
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
#[cfg_attr(not(feature = "font-metrics"), allow(dead_code))]
pub(crate) struct MeasuredLineFactorScope(pub(super) f32);

#[cfg_attr(not(feature = "font-metrics"), allow(dead_code))]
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
pub(super) struct RowTextEndScope(pub(super) f32, Vec<(usize, acorde_layout::GlyphPlacement)>);

impl RowTextEndScope {
    pub(super) fn new(end_x: f32) -> Self {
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

#[cfg_attr(not(feature = "font-metrics"), allow(dead_code))]
pub(crate) struct CondenseEmptyStavesScope(pub(super) bool, bool);

#[cfg_attr(not(feature = "font-metrics"), allow(dead_code))]
impl CondenseEmptyStavesScope {
    pub(crate) fn new() -> Self {
        Self::with_opening(false)
    }

    /// Condense every system but the score's first, which names every staff
    /// in full, as large vocal and orchestral scores are printed.
    pub(crate) fn keeping_opening() -> Self {
        Self::with_opening(true)
    }

    pub(super) fn with_opening(keep: bool) -> Self {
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
pub(super) fn condensed_opening_kept(measure_indices: &[usize]) -> bool {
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

pub(super) fn measured_measure_limit_u() -> Option<f32> {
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

/// Font size of chord symbols, in staff spaces, on the page and on screen.
pub(crate) const CHORD_FONT_SIZE_U: f32 = 1.8;

pub(crate) fn chord_text_width_u(text: &str) -> f32 {
    annotation_text_width_u(text) * CHORD_FONT_SIZE_U / annotation_font_size_u()
}

pub(crate) fn annotation_text_width_u(text: &str) -> f32 {
    #[cfg(feature = "font-metrics")]
    if let Some(width) = crate::font_metrics::print_text_width(text, annotation_font_size_u()) {
        return width;
    }
    text.chars().count() as f32 * ANNOTATION_CHAR_WIDTH_U * annotation_font_size_u()
        / ANNOTATION_FONT_SIZE_U
}
pub(super) const LYRIC_CHAR_WIDTH_U: f32 = 0.91;
pub(crate) const PRINT_LYRIC_CHAR_WIDTH_U: f32 = 1.08;
pub(super) const LYRIC_WIDTH_PADDING_U: f32 = 1.0;
pub(super) const LEFT_MARGIN_U: f32 = 1.0;
pub(super) const RIGHT_MARGIN_U: f32 = 1.0;
// Minimum breathing room; content_margins() expands these values for extreme pitches and
// annotation stacks instead of clipping them into a fixed page box.
pub(super) const TOP_MARGIN_U: f32 = 8.0;
pub(super) const BOTTOM_MARGIN_U: f32 = 7.0;
pub(super) const SYSTEM_GAP_U: f32 = 9.0; // extra gap between the last staff of a system and the next
pub(super) const STAFF_HEIGHT_U: f32 = 4.0; // top line to bottom line
pub(super) const HEADER_GAP_U: f32 = 0.4;
/// Room between a key signature and the meter, beyond the usual gap.
pub(super) const KEY_TIME_GAP_U: f32 = 0.2;
/// Room between the start of the staff and its clef.
pub(super) const CLEF_INSET_U: f32 = 0.25;
pub(super) const MEASURE_PAD_U: f32 = 0.85; // padding at each end of a measure's content area (clears a notehead)
/// How much farther right than its notehead an unbeamed up-stem flag reaches at a rest's
/// height, beyond the white the column plan already keeps between neighbouring ink.
pub(super) const FLAG_REACH_U: f32 = 0.75;
pub(super) const VOICE_SEPARATION_U: f32 = 0.65; // minimum center-to-center separation for simultaneous voices
// A second in a chord puts one head on the other side of the stem: one head width, less the
// shared stem line.
pub(super) const CHORD_SECOND_SHIFT_U: f32 = 2.0 * glyphs::NOTEHEAD_RX_U * 0.92;
pub(crate) const GRACE_SCALE: f32 = 0.68;
// Grace notes are drawn at `GRACE_SCALE`, but still need their own horizontal
// footprint.  Keeping only a visual nudge from their zero-duration anchor made
// a grace head overlap the following full-size head.
pub(super) const GRACE_NOTEHEAD_CLEARANCE_U: f32 =
    glyphs::NOTEHEAD_RX_U + glyphs::NOTEHEAD_RX_U * GRACE_SCALE + 0.18;
pub(super) const CONSECUTIVE_GRACE_CLEARANCE_U: f32 =
    glyphs::NOTEHEAD_RX_U * GRACE_SCALE * 2.0 + 0.18;

/// Accidental lookup key: (part, staff, measure, voice, note_index, pitch_index).
pub(super) type AccKey = (usize, usize, usize, usize, usize, usize);
pub(crate) type NoteKey = (usize, usize, usize, usize, usize);
pub(crate) type NotePoint = (f32, f32, bool, usize);

/// Hashes the small integer tuples that address notes. Their maps are internal to one
/// rendering, so they need no protection against chosen keys, and the default SipHash
/// cost a tenth of a long score's engraving time.
#[derive(Default, Clone, Copy)]
pub(crate) struct NoteKeyHasher(pub(super) u64);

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
    pub(super) map: NotePointMap,
    pub(super) by_measure: HashMap<(usize, usize), Vec<NoteKey>, NoteKeyBuildHasher>,
    pub(super) by_row: HashMap<(usize, usize), Vec<NoteKey>, NoteKeyBuildHasher>,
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

pub(super) struct DeferredMeasureText {
    pub(super) part: usize,
    pub(super) staff: usize,
    pub(super) measure: usize,
    pub(super) row: usize,
    pub(super) total_beats: f64,
    pub(super) content_x0: f32,
    pub(super) x: f32,
    pub(super) bottom_y: f32,
    pub(super) width: f32,
    pub(super) semantic_placements: Vec<acorde_layout::GlyphPlacement>,
    pub(super) measure_body: String,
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
    #[cfg_attr(not(feature = "font-metrics"), allow(dead_code))]
    pub minimum_gaps_u: Vec<f32>,
    pub lyric_baselines_u: Vec<f32>,
    /// Staves a condensed system leaves out (see `CondenseEmptyStavesScope`).
    pub hidden: Vec<bool>,
}

/// Measures system rows of one score. Each row is measured on a copy of the score
/// holding only that row's measures; the copy's other fields come from one skeleton
/// built for the score, rather than from cloning every measure of the score per row.
pub(crate) struct RowGeometrySource<'a> {
    pub(super) score: &'a Score,
    pub(super) flagged: std::borrow::Cow<'a, Score>,
    pub(super) skeleton: std::cell::OnceCell<Score>,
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
