use super::*;

/// One of the three mechanically available positions of a concert-harp pedal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum HarpPedalPosition {
    Flat,
    #[default]
    Natural,
    Sharp,
}

/// A MusicXML-compatible harp-pedal diagram attached to one measure.
///
/// Positions are always ordered D, C, B, E, F, G, A, which is the conventional two-row
/// pedal-diagram order. The optional placement is retained without inventing pixel geometry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarpPedalDiagram {
    #[serde(default)]
    pub positions: [HarpPedalPosition; 7],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<String>,
}

impl Default for HarpPedalDiagram {
    fn default() -> Self {
        Self {
            positions: [HarpPedalPosition::Natural; 7],
            placement: None,
        }
    }
}

/// An accordion register symbol (MusicXML `<accordion-registration>`): a circle in three
/// sections for the 4' (high), 8' (middle) and 16' (low) reeds, with dots for those sounding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AccordionRegistration {
    /// Position in quarter-note beats from the start of the measure.
    #[serde(default)]
    pub position_beats: f64,
    /// A dot in the high (4') section.
    #[serde(default)]
    pub high: bool,
    /// Dots in the middle (8') section, 0 to 3.
    #[serde(default)]
    pub middle: u8,
    /// A dot in the low (16') section.
    #[serde(default)]
    pub low: bool,
    /// Explicit above/below placement; `None` prints above the staff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub above: Option<bool>,
}

/// What the bellows do from a [`BellowsMark`] on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum BellowsDirection {
    /// Pull: the bellows open.
    #[default]
    Open,
    /// Push: the bellows close.
    Close,
    /// The bellows reverse.
    Change,
}

/// A bellows mark at a score-time position within a staff's measure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct BellowsMark {
    /// Position in quarter-note beats from the start of the measure.
    #[serde(default)]
    pub position_beats: f64,
    #[serde(default)]
    pub direction: BellowsDirection,
    /// Explicit above/below placement; `None` prints below the staff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub above: Option<bool>,
}

/// Authored length of a measure that differs from its time signature: a pickup (anacrusis), an
/// incomplete final bar, or any irregular bar, as MuseScore's measure `len="1/4"`. The value is a
/// fraction of a whole note, so `1/4` lasts one quarter-note beat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeasureLength {
    pub numerator: u32,
    pub denominator: u32,
}

impl MeasureLength {
    /// Largest supported measure length, in quarter-note beats.
    pub const MAX_BEATS: f64 = 256.0;

    /// Length in quarter-note beats, or `None` for a zero, non-finite, or oversized fraction.
    pub fn beats(&self) -> Option<f64> {
        if self.numerator == 0 || self.denominator == 0 {
            return None;
        }
        let beats = 4.0 * f64::from(self.numerator) / f64::from(self.denominator);
        (beats.is_finite() && beats <= Self::MAX_BEATS).then_some(beats)
    }

    /// Fraction for a length in quarter-note beats, exact for binary, triplet, quintuplet
    /// and septuplet subdivisions; `None` for a zero, negative, or oversized length.
    pub fn from_beats(beats: f64) -> Option<Self> {
        const DIVISIONS: u32 = 3 * 5 * 7 * 64;
        if !beats.is_finite() || beats <= 0.0 || beats > Self::MAX_BEATS {
            return None;
        }
        let ticks = (beats * f64::from(DIVISIONS)).round();
        (ticks >= 1.0).then(|| Self::from_ticks(ticks as u32, DIVISIONS))?
    }

    /// Exact fraction for `ticks` at `divisions` ticks per quarter note, in lowest terms.
    pub fn from_ticks(ticks: u32, divisions: u32) -> Option<Self> {
        let numerator = u64::from(ticks);
        let denominator = u64::from(divisions).checked_mul(4)?;
        if numerator == 0 || denominator == 0 {
            return None;
        }
        let gcd = {
            let (mut a, mut b) = (numerator, denominator);
            while b != 0 {
                (a, b) = (b, a % b);
            }
            a
        };
        let length = Self {
            numerator: u32::try_from(numerator / gcd).ok()?,
            denominator: u32::try_from(denominator / gcd).ok()?,
        };
        length.beats().map(|_| length)
    }
}

/// A key signature written inside a bar; see [`Measure::mid_keys`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MidMeasureKey {
    /// Quarter-note beats from the start of the bar.
    pub position_beats: f64,
    pub key: KeySignature,
    /// The steps of a non-traditional key written here; see [`Measure::key_steps`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<KeyStep>,
}

impl MidMeasureKey {
    pub fn new(position_beats: f64, key: KeySignature) -> Self {
        Self {
            position_beats,
            key,
            steps: Vec::new(),
        }
    }
}

/// A clef change partway through a staff's measure. `offset` is the time from the start of
/// the bar at which the new clef takes effect, as a fraction of a whole note (`1/4` = one
/// quarter-note beat). A change at the barline itself is [`Measure::clef`] instead.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MidMeasureClef {
    pub offset: MeasureLength,
    pub clef: Clef,
}

/// An exact playback tempo inside a bar. A change at `position_beats == 0` refines the bar's
/// rounded [`Measure::tempo`] to its source value (`46.7`); a later one takes effect from its
/// position (an accelerando written as a metronome mark on each eighth) and holds into the
/// following bars until the next written tempo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TempoChange {
    /// Quarter-note beats from the start of the bar.
    pub position_beats: f64,
    /// Quarter notes per minute.
    pub bpm: f64,
}

impl TempoChange {
    pub fn new(position_beats: f64, bpm: f64) -> Self {
        Self {
            position_beats,
            bpm,
        }
    }
}

/// A printed equivalence between two note values, such as `quarter. = half` (MusicXML
/// `<metronome>` with two beat units). Kept for interchange; it is not drawn and sets no tempo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MetronomeEquation {
    pub left: Duration,
    #[serde(default)]
    pub left_dots: u8,
    pub right: Duration,
    #[serde(default)]
    pub right_dots: u8,
    #[serde(default)]
    pub parentheses: bool,
    /// Quarter-note beats from the start of the bar; `None` at its start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_beats: Option<f64>,
}

impl MetronomeEquation {
    pub fn new(left: Duration, left_dots: u8, right: Duration, right_dots: u8) -> Self {
        Self {
            left,
            left_dots,
            right,
            right_dots,
            parentheses: false,
            position_beats: None,
        }
    }
}

/// One altered step of a non-traditional key signature (MusicXML `<key-step>` and
/// `<key-alter>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct KeyStep {
    /// Step letter, `A` to `G`.
    pub step: String,
    /// Alteration in semitones as written, such as `1`, `-1` or `0.5`.
    pub alter: String,
}

impl KeyStep {
    pub fn new(step: impl Into<String>, alter: impl Into<String>) -> Self {
        Self {
            step: step.into(),
            alter: alter.into(),
        }
    }
}

/// A written MusicXML metronome mark, distinct from the playback tempo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MetronomeMark {
    pub beat_unit: Duration,
    #[serde(default)]
    pub beat_unit_dots: u8,
    /// Exact positive integer when available; zero when `written` contains a textual
    /// or empty value. This is notation, never the playback tempo.
    pub per_minute: u16,
    #[serde(default)]
    pub parentheses: bool,
    /// Source spelling and words surrounding the beat symbol. When present, these
    /// runs replace the corresponding merged `Measure::tempo_text` on the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<MetronomeText>,
    /// Quarter-note beats from the start of the bar where the source wrote the mark;
    /// `None` at the bar's start. Screen and print layout draw it at the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_beats: Option<f64>,
}

impl MetronomeMark {
    /// Creates an unparenthesized mark with no dots or source spelling.
    pub fn new(beat_unit: Duration, per_minute: u16) -> Self {
        Self {
            beat_unit,
            beat_unit_dots: 0,
            per_minute,
            parentheses: false,
            written: None,
            position_beats: None,
        }
    }
}

/// Ordered text runs in a written metronome direction. An empty `per_minute`
/// prints only the beat symbol; a range or qualified value stays textual.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetronomeText {
    pub per_minute: String,
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
}

/// A pedal direction at a score-time position within this staff's measure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct TimedPedalDirection {
    /// Position in quarter-note beats from the start of this measure.
    pub position_beats: f64,
    /// True for pedal down, false for pedal release.
    pub down: bool,
    /// MusicXML pedal line number.
    pub number: u16,
    /// The source explicitly hides the pedal sign.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_sign: bool,
    /// Optional authored placement, such as "above" or "below".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<String>,
}

/// One item in an ordered MusicXML dynamics group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
#[non_exhaustive]
pub enum DynamicDirectionComponent {
    Dynamic(Dynamic),
    Text(String),
    /// A level beyond [`Dynamic`]'s range as the source wrote it (`ppppp`, `rf`); the
    /// direction's `dynamic` holds the nearest supported one.
    Written(String),
}

/// A clef written again although it was already in effect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RepeatedClef {
    /// Quarter-note beats from the start of the measure.
    pub position_beats: f64,
    pub clef: Clef,
}

impl RepeatedClef {
    pub fn new(position_beats: f64, clef: Clef) -> Self {
        Self {
            position_beats,
            clef,
        }
    }
}

/// The `<clef>` sign and line a source wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct ClefDisplay {
    pub sign: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u8>,
}

impl ClefDisplay {
    pub fn new(sign: impl Into<String>, line: Option<u8>) -> Self {
        Self {
            sign: sign.into(),
            line,
        }
    }
}

/// A dynamic at a score-time position within a staff's measure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimedDynamicDirection {
    /// Position in quarter-note beats from the start of the measure.
    pub position_beats: f64,
    pub dynamic: Dynamic,
    /// Explicit above/below placement, when supplied by the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub above: Option<bool>,
    /// Ordered printed components when a source direction combines multiple markings or text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<DynamicDirectionComponent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub struct Measure {
    pub number: u32,
    pub time_sig: Option<TimeSignature>,
    /// Suppress this time signature while retaining its musical duration.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub time_sig_hidden: bool,
    /// The source wrote no key, meter or clef for this first bar, so the value is a
    /// default. A writer may leave it out for as long as it stays the default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub key_unwritten: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub time_unwritten: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clef_unwritten: bool,
    /// Common or cut meter glyph selected by the source; `None` prints numerals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_symbol: Option<TimeSymbol>,
    /// The authored time signature where the fields above lose part of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_display: Option<TimeDisplay>,
    /// The ending that closes here has no downward jog (MusicXML `discontinue`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub volta_discontinue: bool,
    /// The ending at this measure has no number (MusicXML `number=""`);
    /// [`VoltaBracket::number`] then only says which pass plays it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub volta_unnumbered: bool,
    /// Right barline style [`Barline`] has no variant for, such as `heavy`; kept for interchange
    /// and used only while `barline_right` is normal or final.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub barline_right_style: Option<String>,
    pub key_sig: Option<KeySignature>,
    /// The altered steps of a non-traditional key. Used only while [`Measure::key_sig`] has no
    /// fifths; neither drawn nor played.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub key_steps: Vec<KeyStep>,
    /// A printed note-value equivalence at this bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metronome_equation: Option<MetronomeEquation>,
    pub clef: Option<Clef>,
    /// The sign and line written for [`Measure::clef`] where `Clef` loses them (a percussion
    /// clef with a line, a TAB clef).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clef_display: Option<ClefDisplay>,
    /// Clef changes inside the bar, in increasing `offset` order, each strictly after the
    /// bar's start and before its end. Notes from an offset on are read in that clef.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mid_clefs: Vec<MidMeasureClef>,
    /// Every key signature written in this bar, in order, when at least one of them stands
    /// after the barline. [`Self::key_sig`] is the last of them, which is what drawing and
    /// playback use; this list only keeps the written positions for MusicXML export.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mid_keys: Vec<MidMeasureKey>,
    /// The `<rehearsal>` components of [`Self::rehearsal`] when the source wrote several.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rehearsal_parts: Vec<String>,
    /// Clefs the source wrote that repeat the one already in effect, at `offset` beats into the
    /// bar (0 at its start). They are written back but neither drawn nor otherwise used.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repeated_clefs: Vec<RepeatedClef>,
    pub tempo: Option<u16>,
    /// Explicitly printed tempo equation; a bare playback `<sound tempo>` leaves this empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metronome_mark: Option<MetronomeMark>,
    /// Optional target BPM at this measure's end. The playback contract linearly interpolates
    /// BPM across the measure; `None` keeps a constant tempo until the next change.
    #[serde(default)]
    pub tempo_ramp_to: Option<u16>,
    /// Exact playback tempi inside the bar, in increasing `position_beats` order. An entry at
    /// position 0 applies only while it still rounds to [`Measure::tempo`], so an edit of the
    /// bar tempo is never overridden by a stale source decimal.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tempo_changes: Vec<TempoChange>,
    /// Instrument semantics beginning at this staff-local measure boundary.
    #[serde(default)]
    pub instrument_change: Option<InstrumentDefinition>,
    /// Tablature tuning/capo beginning at this staff-local measure boundary.
    #[serde(default)]
    pub tablature_change: Option<TablatureConfig>,
    pub barline_left: Barline,
    pub barline_right: Barline,
    #[serde(default)]
    pub volta: Option<VoltaBracket>,
    /// The ending that begins at this measure is not printed (MusicXML
    /// `print-object="no"`); it still decides which pass plays it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub volta_hidden: bool,
    #[serde(default)]
    pub tempo_text: Option<String>,
    #[serde(default)]
    pub rehearsal: Option<String>,
    /// Navigation mark: "Segno" | "Coda" | "Fine" | "DaCapo" | "DaCapoAlFine" |
    /// "DaCapoAlCoda" | "DalSegno" | "DalSegnoAlFine" | "DalSegnoAlCoda" | "ToCoda"
    #[serde(default)]
    pub navigation: Option<String>,
    /// Quarter-note beats from the start of the bar where the source wrote the
    /// navigation mark (a "Fine" or "D.C." at a bar's end); `None` at its start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation_position_beats: Option<f64>,
    /// The navigation mark as the source printed it ("Da Capo", "D.S. al Fine.") when
    /// that differs from the usual abbreviation; `None` prints the abbreviation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation_text: Option<String>,
    /// Expression / performance text ("dolce", "espressivo", "con fuoco", etc.).
    #[serde(default)]
    pub expression_text: Option<String>,
    #[serde(default)]
    pub texts: Vec<StyledText>,
    /// Structured MusicXML figured-bass figures in source order.
    #[serde(default)]
    pub figured_bass: Vec<FiguredBassFigure>,
    /// Positioned source groups, preserving separate figures within the measure.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub figured_bass_groups: Vec<FiguredBassGroup>,
    /// Concert-harp pedal diagrams declared by MusicXML `<harp-pedals>` directions.
    #[serde(default)]
    pub harp_pedal_diagrams: Vec<HarpPedalDiagram>,
    /// Accordion register symbols.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accordion_registrations: Vec<AccordionRegistration>,
    /// Accordion bellows open, close and change marks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bellows_marks: Vec<BellowsMark>,
    /// Voice-specific named channel changes at written score positions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channel_switches: Vec<VoiceChannelSwitch>,
    /// Pedal signs whose score-time positions need not coincide with notes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timed_pedals: Vec<TimedPedalDirection>,
    /// Dynamics whose printed positions are independent of note onsets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timed_dynamics: Vec<TimedDynamicDirection>,
    /// When ≥ 2, this measure is displayed as a multi-measure rest spanning N measures.
    #[serde(default)]
    pub multi_rest_count: Option<u8>,
    /// Force a new system (row) after this measure.
    #[serde(default)]
    pub system_break: bool,
    /// Force a new page after this measure.
    #[serde(default)]
    pub page_break: bool,
    /// Semantic section boundary beginning at this measure. Unlike system and page breaks,
    /// this is an editor/navigation marker and has no layout implication.
    #[serde(default)]
    pub section_break: bool,
    /// Up to 4 voices; voice 0 is the primary voice.
    pub voices: [Vec<Note>; 4],
    /// Original positive MusicXML voice numbers associated with the four editable slots.
    ///
    /// `None` retains the legacy convention that slot `n` serializes as voice `n + 1`.
    /// This lets import preserve sparse source identifiers such as voices 1 and 5 without
    /// changing the established fixed-slot editing API.
    #[serde(default)]
    pub source_voice_numbers: [Option<u32>; 4],
    /// Authored length when it differs from the time signature (pickup or irregular bar).
    /// `None` means the measure lasts exactly one bar of its time signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_length: Option<MeasureLength>,
    /// Display this measure as a repeat of the previous `n` measures (MuseScore measure repeat,
    /// MusicXML `<measure-repeat>`). Its voices hold a copy of the repeated content, so playback,
    /// validation, and editing see real notes; renderers draw the repeat sign instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measure_repeat: Option<u8>,
}

impl Measure {
    /// The clef in effect `beats` quarter-note beats into this bar, given the clef in effect
    /// at its start (after [`Measure::clef`]): the latest mid-bar change at or before `beats`.
    pub fn clef_at(&self, start_clef: &Clef, beats: f64) -> Clef {
        self.mid_clefs
            .iter()
            .take_while(|change| {
                change
                    .offset
                    .beats()
                    .is_some_and(|offset| offset <= beats + 1e-9)
            })
            .last()
            .map_or_else(|| start_clef.clone(), |change| change.clef.clone())
    }

    pub fn empty(numerator: u8, denominator: u8) -> Self {
        let total_beats = TimeSignature {
            numerator,
            denominator,
        }
        .total_beats();
        let mut voice0: Vec<Note> = Vec::new();
        // A zero denominator makes `total_beats` infinite; filling it with rests would
        // never terminate, so such a measure starts with no rests.
        let mut remaining = if total_beats.is_finite() {
            total_beats
        } else {
            0.0
        };
        while remaining > 1e-9 {
            let dur = Duration::whole_filling_beats(remaining);
            remaining -= dur.beats(0);
            voice0.push(Note::rest(dur));
        }
        Self {
            number: 0,
            time_sig: None,
            time_sig_hidden: false,
            key_unwritten: false,
            time_unwritten: false,
            clef_unwritten: false,
            time_symbol: None,
            time_display: None,
            volta_discontinue: false,
            volta_unnumbered: false,
            barline_right_style: None,
            key_sig: None,
            key_steps: Vec::new(),
            metronome_equation: None,
            clef: None,
            clef_display: None,
            mid_clefs: Vec::new(),
            mid_keys: Vec::new(),
            rehearsal_parts: Vec::new(),
            repeated_clefs: Vec::new(),
            tempo: None,
            metronome_mark: None,
            tempo_ramp_to: None,
            tempo_changes: Vec::new(),
            instrument_change: None,
            tablature_change: None,
            barline_left: Barline::Normal,
            barline_right: Barline::Normal,
            volta: None,
            volta_hidden: false,
            tempo_text: None,
            rehearsal: None,
            navigation: None,
            navigation_position_beats: None,
            navigation_text: None,
            expression_text: None,
            texts: Vec::new(),
            figured_bass: Vec::new(),
            figured_bass_groups: Vec::new(),
            harp_pedal_diagrams: Vec::new(),
            accordion_registrations: Vec::new(),
            bellows_marks: Vec::new(),
            channel_switches: Vec::new(),
            timed_pedals: Vec::new(),
            timed_dynamics: Vec::new(),
            multi_rest_count: None,
            system_break: false,
            page_break: false,
            section_break: false,
            voices: [voice0, vec![], vec![], vec![]],
            source_voice_numbers: [None; 4],
            actual_length: None,
            measure_repeat: None,
        }
    }

    /// Replace this measure's voices with a playable copy of `source`, as a measure repeat
    /// stores its repeated content; see [`Note::repeated_copy`].
    pub fn repeat_content_from(&mut self, source: &Measure) {
        for (target, voice) in self.voices.iter_mut().zip(&source.voices) {
            *target = voice.iter().map(Note::repeated_copy).collect();
        }
        self.source_voice_numbers = source.source_voice_numbers;
    }

    /// Whether this measure's voices sound like `other`'s: the same rests, pitches, durations,
    /// dots, and tuplets in every voice.
    pub fn same_sounding_content(&self, other: &Measure) -> bool {
        self.voices.iter().zip(&other.voices).all(|(left, right)| {
            left.len() == right.len()
                && left.iter().zip(right).all(|(a, b)| {
                    a.is_rest == b.is_rest
                        && a.pitches == b.pitches
                        && a.duration == b.duration
                        && a.dot_count == b.dot_count
                        && a.tuplet == b.tuplet
                        && a.is_grace == b.is_grace
                })
        })
    }

    /// Beats this measure lasts: its [`actual_length`](Self::actual_length) when present and
    /// valid, otherwise its own time signature, otherwise `time_signature` (the one in effect).
    pub fn duration_beats(&self, time_signature: &TimeSignature) -> f64 {
        self.actual_length
            .and_then(|length| length.beats())
            .unwrap_or_else(|| {
                self.time_sig
                    .as_ref()
                    .unwrap_or(time_signature)
                    .total_beats()
            })
    }

    pub fn renumber(&mut self, n: u32) {
        self.number = n;
    }
}

/// Relative MuseScore location of an explicitly referenced tie predecessor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TieSourceLocation {
    pub measures: i32,
    pub staves: i32,
    pub voices: i32,
    /// Signed difference between within-measure onsets, in whole-note units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fractions: Option<String>,
    /// Invalid source offsets are retained for round-tripping and never match a note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid_measures: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid_staves: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid_voices: Option<String>,
}

impl TieSourceLocation {
    /// Check whether `previous` is the source referenced from `target`.
    pub fn matches(&self, target: &NoteAddr, previous: &NoteAddr, beat_difference: f64) -> bool {
        let shifted = |value: usize, delta: i32| value.checked_add_signed(delta as isize);
        let beat = match self.fractions.as_deref() {
            None => Some(0.0),
            Some(value) => value.split_once('/').and_then(|(n, d)| {
                let numerator = n.parse::<i32>().ok()?;
                let denominator = d.parse::<u32>().ok()?;
                (denominator != 0).then_some(f64::from(numerator) * 4.0 / f64::from(denominator))
            }),
        };
        self.invalid_measures.is_none()
            && self.invalid_staves.is_none()
            && self.invalid_voices.is_none()
            && target.part == previous.part
            && shifted(target.measure, self.measures) == Some(previous.measure)
            && shifted(target.staff, self.staves) == Some(previous.staff)
            && shifted(target.voice, self.voices) == Some(previous.voice)
            && beat.is_some_and(|value| (value - beat_difference).abs() < 1e-7)
    }
}
