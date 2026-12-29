use super::duration::Duration;
use super::notation::{Articulation, ChordSymbol, GuitarTechnique, NoteHead, TabPosition};
use super::pitch::{Pitch, Step};
use super::repeat::measure_sequence;
use super::score::{
    GuitarBendPoint, Measure, NotationSpannerKind, Note, NoteAddr, Score, TempoChange,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

mod offline;
pub use offline::*;
mod routing;
pub use routing::*;
mod offline_manifest;
pub use offline_manifest::*;
mod timing;
pub use timing::*;
mod tab_performance;
pub use tab_performance::*;
mod dynamics;
pub use dynamics::*;
mod free_reeds;
pub use free_reeds::*;
mod swell;
pub use swell::*;
mod events;
pub use events::*;
mod tone;
pub use tone::*;
mod realize;
use realize::*;
mod ties_clock;
pub use ties_clock::*;

fn default_fermata_multiplier() -> f64 {
    1.5
}
fn default_fermata_hold_beats() -> f64 {
    0.0
}
fn default_swing_unit() -> Duration {
    Duration::Eighth
}
fn default_tempo_multiplier() -> f64 {
    1.0
}
fn default_metronome_channel() -> u8 {
    9
}
fn default_accent_pitch() -> u8 {
    76
}
fn default_beat_pitch() -> u8 {
    77
}
fn default_accent_velocity() -> u8 {
    100
}
fn default_beat_velocity() -> u8 {
    70
}

/// Explicit opt-in event realization policy.
///
/// [`Authored`](Self::Authored) is the default: ornaments and arpeggiation remain notation
/// semantics on one event. Measured single-note tremolos are an exception: their written
/// strokes determine repeated attacks in every profile. Other ornament realization remains opt-in.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum PlaybackRealizationProfile {
    /// Preserve authored event semantics without generating auxiliary attacks.
    #[default]
    Authored,
    /// Deterministic chromatic ornament attacks and chord arpeggiation for preview providers.
    ///
    /// Trills and shakes alternate the written pitch with one chromatic semitone above; mordents
    /// and turns use a fixed four-attack figure. Chord tones marked `arpeggiate` are staggered
    /// low-to-high (or high-to-low) by at most 0.18 beats. This is a reproducible preview policy,
    /// not a claim about historical performance practice.
    OrnamentArpeggioV1,
    /// Ornaments follow the key: the auxiliary note is the next scale step above or below in
    /// the staff's key signature, and an accidental already written on that step earlier in the
    /// bar is honoured. Trills and shakes alternate at about [`ORNAMENT_NOTES_PER_SEC`] notes per
    /// second (at least four attacks); mordents play three quick notes and turns four, then the
    /// main note holds the rest of its value. Arpeggiation is the same as in
    /// [`OrnamentArpeggioV1`](Self::OrnamentArpeggioV1).
    ///
    /// Guitar techniques are played too: a dead note (x notehead on a pitched part) is a
    /// [`DEAD_NOTE_SECS`] click at reduced velocity; a palm-muted note ("P.M.") is shortened to
    /// at most [`PALM_MUTE_SECS`] and played softer; a "let ring" note sounds until the next
    /// attack on its string (or its pitch), at most two beats past its written end; a ghost note
    /// (parenthesized) is played softer; the note after a hammer-on or pull-off is not picked
    /// again and is played softer; and a natural harmonic on a tablature fret sounds the
    /// harmonic of its string.
    OrnamentArpeggioV2,
}

/// Length of a realized dead note under [`PlaybackRealizationProfile::OrnamentArpeggioV2`].
pub const DEAD_NOTE_SECS: f64 = 0.04;
/// Longest sounding length of a palm-muted note under
/// [`PlaybackRealizationProfile::OrnamentArpeggioV2`].
pub const PALM_MUTE_SECS: f64 = 0.18;
const DEAD_NOTE_VELOCITY_DROP: u8 = 30;
const PALM_MUTE_VELOCITY_DROP: u8 = 12;
const GHOST_VELOCITY_DROP: u8 = 16;
const LEGATO_VELOCITY_DROP: u8 = 16;
const LET_RING_MAX_EXTRA_BEATS: f64 = 2.0;

/// Target alternation speed of a realized trill under
/// [`PlaybackRealizationProfile::OrnamentArpeggioV2`].
pub const ORNAMENT_NOTES_PER_SEC: f64 = 14.0;
const MAX_TRILL_ATTACKS: usize = 512;

/// Click-track injected into [`to_playback_events`] output.
///
/// Metronome events are tagged with `PlaybackEvent.is_metronome = true` and can be
/// routed separately by checking `channel` (default 9 = GM drums).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct MetronomeConfig {
    /// MIDI channel for the click track. Default 9 (GM drum channel).
    #[serde(default = "default_metronome_channel")]
    pub channel: u8,
    /// MIDI note for the accented first beat. Default 76 (High Wood Block).
    #[serde(default = "default_accent_pitch")]
    pub accent_pitch: u8,
    /// MIDI note for regular beats. Default 77 (Low Wood Block).
    #[serde(default = "default_beat_pitch")]
    pub beat_pitch: u8,
    /// Velocity for the accented first beat. Default 100.
    #[serde(default = "default_accent_velocity")]
    pub accent_velocity: u8,
    /// Velocity for regular beats. Default 70.
    #[serde(default = "default_beat_velocity")]
    pub beat_velocity: u8,
}

impl Default for MetronomeConfig {
    fn default() -> Self {
        Self {
            channel: 9,
            accent_pitch: 76,
            beat_pitch: 77,
            accent_velocity: 100,
            beat_velocity: 70,
        }
    }
}

/// Options for [`to_playback_events`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
#[non_exhaustive]
pub struct PlaybackOptions {
    /// Replaces every written tempo when `Some` and suppresses written tempo ramps.
    ///
    /// Use [`tempo_multiplier`](Self::tempo_multiplier) when a host needs to speed up or slow
    /// down a score while retaining the written tempo map.
    pub bpm_override: Option<u16>,
    /// Multiplies every effective tempo, including written tempo changes and ramps.
    ///
    /// The default `1.0` preserves the score. Non-finite or non-positive values are normalized
    /// to `1.0` so an untrusted host option cannot produce an invalid schedule.
    #[serde(default = "default_tempo_multiplier")]
    pub tempo_multiplier: f64,
    /// Part indices to silence. Events from these parts are omitted entirely.
    pub muted_parts: Vec<usize>,
    /// Written dynamic marks to apply to every staff of their own part. Entries are
    /// physical note addresses; all other dynamics retain staff-local scope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared_dynamics: Vec<NoteAddr>,
    /// Hairpin start addresses to apply to every staff of their own part. Select
    /// a dynamic separately when both marks occur on the same note.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared_hairpins: Vec<NoteAddr>,
    /// Restrict playback to measures in the inclusive range `[start, end]`.
    /// Physical measure indices (0-based). `None` plays the full sequence.
    /// Events within the region start at `time_beats = 0`.
    #[serde(default)]
    pub loop_region: Option<(usize, usize)>,
    /// Fermata duration multiplier. Values above 1 insert a shared score-wide hold
    /// at the end of the marked note or rest; other sounding notes are sustained and
    /// later events wait. The default is 1.5.
    #[serde(default = "default_fermata_multiplier")]
    pub fermata_multiplier: f64,
    /// Additional beat-domain hold requested after a fermata note. Default 0 keeps legacy
    /// multiplier-only behavior; hosts decide how to realize the resulting silence.
    #[serde(default = "default_fermata_hold_beats")]
    pub fermata_hold_beats: f64,
    /// Swing ratio for aligned pairs of plain notes or rests of [`swing_unit`] duration.
    /// `None` = straight.
    /// `0.67` ≈ triplet swing (2:1). Valid range: (0.5, 1.0).
    /// Applied only when both adjacent rhythmic units match `swing_unit`, with no tuplet or dot.
    #[serde(default)]
    pub swing: Option<f64>,
    /// Note duration that swing is applied to. Defaults to `Duration::Eighth`.
    /// Set to `Duration::Sixteenth` for Latin/funk 16th-note swing.
    #[serde(default = "default_swing_unit")]
    pub swing_unit: Duration,
    /// When `Some`, injects metronome click events into the event list.
    /// Clicks are tagged with `PlaybackEvent.is_metronome = true`.
    #[serde(default)]
    pub metronome: Option<MetronomeConfig>,
    /// Optional realization policy. The default retains authored ornament and arpeggio marks
    /// without synthesizing extra events.
    #[serde(default)]
    pub realization_profile: PlaybackRealizationProfile,
    /// Written value of each note of a played-out trill, for example `sixteenth` as
    /// alphaTab plays it. `None` alternates at [`ORNAMENT_NOTES_PER_SEC`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trill_unit: Option<Duration>,
}

impl Default for PlaybackOptions {
    fn default() -> Self {
        Self {
            bpm_override: None,
            tempo_multiplier: 1.0,
            muted_parts: Vec::new(),
            shared_dynamics: Vec::new(),
            shared_hairpins: Vec::new(),
            loop_region: None,
            fermata_multiplier: 1.5,
            fermata_hold_beats: 0.0,
            swing: None,
            swing_unit: Duration::Eighth,
            metronome: None,
            realization_profile: PlaybackRealizationProfile::Authored,
            trill_unit: None,
        }
    }
}

fn normalized_tempo_multiplier(options: &PlaybackOptions) -> f64 {
    let multiplier = options.tempo_multiplier;
    if multiplier.is_finite() && multiplier > 0.0 {
        multiplier
    } else {
        1.0
    }
}

fn swingable_rhythm_slot(note: &Note, unit: &Duration) -> bool {
    !note.is_grace
        && !note.is_cue
        && note.tuplet.is_none()
        && note.dot_count == 0
        && note.duration == *unit
}

fn starts_swing_pair(
    notes: &[Note],
    note_index: usize,
    written_beats: f64,
    grid_offset_beats: f64,
    measure_beats: f64,
    unit: &Duration,
) -> bool {
    let Some(first) = notes.get(note_index) else {
        return false;
    };
    let Some(second) = notes.get(note_index + 1) else {
        return false;
    };
    if !swingable_rhythm_slot(first, unit) || !swingable_rhythm_slot(second, unit) {
        return false;
    }
    let pair_beats = first.beats() * 2.0;
    if written_beats + pair_beats > measure_beats + 1e-9 {
        return false;
    }
    let slot = (written_beats + grid_offset_beats) / pair_beats;
    (slot - slot.round()).abs() < 1e-9
}

fn initial_tempo_bpm(score: &Score, options: &PlaybackOptions) -> f64 {
    f64::from(
        options
            .bpm_override
            .unwrap_or(score.settings.tempo_bpm)
            .max(1),
    ) * normalized_tempo_multiplier(options)
}

#[derive(Clone, Default)]
struct ScoreTempoMark {
    bpm: Option<u16>,
    ramp_to_bpm: Option<u16>,
    /// Exact source tempi of the bar ([`Measure::tempo_changes`]), from the first staff
    /// that writes any.
    changes: Option<Arc<[TempoChange]>>,
}

impl ScoreTempoMark {
    fn of_measure(measure: &Measure) -> Self {
        Self {
            bpm: measure.tempo,
            ramp_to_bpm: measure.tempo_ramp_to,
            changes: (!measure.tempo_changes.is_empty())
                .then(|| Arc::from(measure.tempo_changes.as_slice())),
        }
    }

    /// The bar's playback tempo, given the BPM carried in from the previous bar. A bar
    /// without a written tempo keeps the carried BPM; a host BPM override replaces every
    /// written tempo, ramp and step.
    fn measure_tempo(&self, options: &PlaybackOptions, carried_bpm: f64) -> MeasureTempo {
        if options.bpm_override.is_some() {
            return MeasureTempo::constant(carried_bpm);
        }
        let multiplier = normalized_tempo_multiplier(options);
        let exact = |change: &TempoChange| {
            (change.position_beats.is_finite() && change.bpm.is_finite() && change.bpm > 0.0)
                .then_some(change.bpm)
        };
        let changes = self.changes.as_deref().unwrap_or_default();
        // A source decimal refines the bar's tempo only while it still rounds to it, so an
        // edit of the bar tempo is never overridden by a stale value.
        let exact_start = self.bpm.and_then(|bpm| {
            changes
                .iter()
                .filter(|change| change.position_beats.abs() < 1e-9)
                .filter_map(exact)
                .find(|exact| semantic_tempo_bpm(*exact) == bpm.max(1))
        });
        let start_bpm = exact_start
            .or_else(|| self.bpm.map(|bpm| f64::from(bpm.max(1))))
            .map_or(carried_bpm, |bpm| bpm * multiplier);
        let mut steps: Vec<(f64, f64)> = changes
            .iter()
            .filter(|change| change.position_beats > 1e-9)
            .filter_map(|change| exact(change).map(|bpm| (change.position_beats, bpm * multiplier)))
            .collect();
        steps.sort_by(|a, b| a.0.total_cmp(&b.0));
        MeasureTempo {
            start_bpm,
            ramp_to_bpm: self
                .ramp_to_bpm
                .map(|bpm| f64::from(bpm.max(1)) * multiplier),
            steps: (!steps.is_empty()).then(|| Arc::from(steps)),
        }
    }

    /// Whether the bar writes a playback tempo of its own.
    fn writes_tempo(&self) -> bool {
        self.bpm.is_some() || self.ramp_to_bpm.is_some() || self.changes.is_some()
    }
}

/// One bar's playback tempo: the BPM at its start, exact steps inside it, and an optional
/// linear ramp across its last stretch (the whole bar when it has no steps).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct MeasureTempo {
    start_bpm: f64,
    ramp_to_bpm: Option<f64>,
    /// `(position_beats, bpm)` in increasing position, each strictly after the bar start.
    steps: Option<Arc<[(f64, f64)]>>,
}

impl MeasureTempo {
    fn constant(bpm: f64) -> Self {
        Self {
            start_bpm: bpm,
            ramp_to_bpm: None,
            steps: None,
        }
    }

    /// Steps that fall inside a bar of `measure_beats`.
    fn steps_within(&self, measure_beats: f64) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.steps
            .as_deref()
            .unwrap_or_default()
            .iter()
            .copied()
            .take_while(move |(at, _)| *at < measure_beats - 1e-9)
    }

    /// Seconds from the bar start to `beats` into it.
    fn seconds(&self, measure_beats: f64, beats: f64) -> f64 {
        let beats = beats.max(0.0);
        let (mut secs, mut from, mut bpm) = (0.0, 0.0, self.start_bpm);
        for (at, next) in self.steps_within(measure_beats) {
            if beats <= at {
                return secs + (beats - from) * 60.0 / bpm;
            }
            secs += (at - from) * 60.0 / bpm;
            (from, bpm) = (at, next);
        }
        secs + tempo_ramp_seconds(bpm, self.ramp_to_bpm, measure_beats - from, beats - from)
    }

    /// Inverse of [`MeasureTempo::seconds`].
    fn beats_at_seconds(&self, measure_beats: f64, seconds: f64) -> f64 {
        let mut seconds = seconds.max(0.0);
        let (mut from, mut bpm) = (0.0, self.start_bpm);
        for (at, next) in self.steps_within(measure_beats) {
            let span = (at - from) * 60.0 / bpm;
            if seconds <= span {
                return from + seconds * bpm / 60.0;
            }
            seconds -= span;
            (from, bpm) = (at, next);
        }
        from + tempo_ramp_beats_at_seconds(bpm, self.ramp_to_bpm, measure_beats - from, seconds)
    }

    /// BPM just before `beats` into the bar (a step at `beats` has not yet taken effect).
    fn bpm_at(&self, measure_beats: f64, beats: f64) -> f64 {
        let (mut from, mut bpm) = (0.0, self.start_bpm);
        for (at, next) in self.steps_within(measure_beats) {
            if beats <= at + 1e-9 {
                return bpm;
            }
            (from, bpm) = (at, next);
        }
        self.ramp_to_bpm.map_or(bpm, |end| {
            bpm + (end - bpm)
                * ((beats - from) / (measure_beats - from).max(f64::EPSILON)).clamp(0.0, 1.0)
        })
    }

    /// BPM carried into the next bar.
    fn end_bpm(&self, measure_beats: f64) -> f64 {
        self.ramp_to_bpm.unwrap_or_else(|| {
            self.steps_within(measure_beats)
                .last()
                .map_or(self.start_bpm, |(_, bpm)| bpm)
        })
    }
}

/// Seconds a bar of `beats` lasts from `carried_bpm` on, for duration estimates outside the
/// playback engine. Returns the duration and the BPM carried into the next bar.
pub(super) fn measure_duration_secs(measure: &Measure, carried_bpm: f64, beats: f64) -> (f64, f64) {
    let tempo =
        ScoreTempoMark::of_measure(measure).measure_tempo(&PlaybackOptions::default(), carried_bpm);
    (tempo.seconds(beats, beats), tempo.end_bpm(beats))
}

/// Tempo directions are score-wide even when an interchange format places them on one part.
/// Resolve each field from the first staff that writes it, in score order.
fn score_tempo_marks(score: &Score) -> Vec<ScoreTempoMark> {
    let count = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .map(|staff| staff.measures.len())
        .max()
        .unwrap_or(0);
    let mut marks = vec![ScoreTempoMark::default(); count];
    for (index, mark) in marks.iter_mut().enumerate() {
        for part in &score.parts {
            for staff in &part.staves {
                if let Some(measure) = staff.measures.get(index) {
                    let own = ScoreTempoMark::of_measure(measure);
                    mark.bpm = mark.bpm.or(own.bpm);
                    mark.ramp_to_bpm = mark.ramp_to_bpm.or(own.ramp_to_bpm);
                    mark.changes = mark.changes.take().or(own.changes);
                }
            }
        }
    }
    marks
}

fn semantic_tempo_bpm(bpm: f64) -> u16 {
    bpm.round().clamp(1.0, f64::from(u16::MAX)) as u16
}

/// A single sounding event suitable for audio playback engines (e.g. Web Audio, Tone.js).
///
/// Grace notes and rests are excluded. Chords are expanded to one event per pitch.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[non_exhaustive]
pub struct PlaybackEvent {
    /// Stable source note address (`part:staff:measure:voice:note`), or `None` for metronome events.
    /// Chord pitches share the address of their source note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Typed source address for notation hosts; `None` for metronome events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<NoteAddr>,
    /// Original MusicXML voice number when the source used a non-default identifier.
    /// `source` remains the stable four-slot canonical address used by editing APIs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_voice_number: Option<u32>,
    /// Absolute beat position from the start of the score.
    pub time_beats: f64,
    /// Absolute time in seconds from the start of the score.
    pub time_secs: f64,
    /// MIDI pitch number (0–127).
    pub pitch_midi: u8,
    /// Exact sounding pitch in hundredths of a MIDI semitone.
    ///
    /// `pitch_midi` is retained as a compatibility convenience for integer-MIDI hosts;
    /// microtonal-capable hosts should use this field.
    #[serde(default)]
    pub pitch_midi_cents: i32,
    /// Authored normalized pitch-bend curve for a bend-capable host. Each point is relative to
    /// `pitch_midi_cents` and positioned within this event's sounding duration. Empty means the
    /// event has no authored continuous bend.
    #[serde(default)]
    pub pitch_bend_curve: Vec<GuitarBendPoint>,
    /// Authored pause requested after this note by a breath mark or caesura. The host decides
    /// how to realize the silence while preserving this deterministic beat-domain contract.
    #[serde(default)]
    pub post_note_pause_beats: f64,
    /// Authored articulation and ornament marks for a provider to interpret. The core schedule
    /// deliberately does not invent auxiliary pitches for trill, mordent, or turn.
    #[serde(default)]
    pub articulations: Vec<Articulation>,
    /// Authored chord symbol at this note position. It is a semantic cue for accompaniment or
    /// harmonic playback providers; acorde does not invent accompaniment notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chord_symbol: Option<ChordSymbol>,
    /// Authored guitar playing technique, when present. Providers may map this stable semantic
    /// value to keyswitches or synthesis behavior without score re-parsing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guitar_technique: Option<GuitarTechnique>,
    /// MIDI velocity (1–127). Derived from the staff's [`Dynamic`](crate::Dynamic) in force
    /// (see [`DynamicTimeline`]); 64 before the first marking.
    /// Boosted by +20 for Accent / Marcato articulations (clamped to 127).
    pub velocity: u8,
    /// Sounding duration in beats. Halved for Staccato / Staccatissimo.
    pub duration_beats: f64,
    /// Sounding duration in seconds.
    pub duration_secs: f64,
    /// True when the note has `pedal_start` set (sustain pedal down).
    pub pedal: bool,
    /// Index of the part this event originates from (useful for per-channel MIDI routing).
    pub part_index: usize,
    /// MIDI channel of the originating part (`part.midi_channel`). For Tone.js channel routing.
    pub channel: u8,
    /// Effective General MIDI program after applying any measure-local instrument change.
    #[serde(default)]
    pub program: u8,
    /// Stable effective instrument ID when the part or measure declares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument_id: Option<String>,
    /// `true` for metronome click events injected via [`MetronomeConfig`].
    #[serde(default)]
    pub is_metronome: bool,
}

/// Version of the host-neutral playback timing comparison contract.
pub const PLAYBACK_COMPARISON_CONTRACT_VERSION: u16 = 2;
/// Maximum number of events accepted by one comparison operation.
pub const MAX_PLAYBACK_COMPARISON_EVENTS: usize = 1_000_000;
const MAX_PLAYBACK_MISMATCHES: usize = 256;
/// Maximum number of projected tablature events retained in one report.
pub const MAX_TAB_PERFORMANCE_EVENTS: usize = 1_000_000;
const MAX_TAB_PERFORMANCE_DIAGNOSTICS: usize = 1_024;

/// Version of the host-neutral offline rendering manifest contract.
pub const OFFLINE_RENDER_CONTRACT_VERSION: u16 = 3;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod offline_render_contract_tests;
