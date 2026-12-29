//! Deterministic, pitch-based arrangement of a multi-part score onto a
//! 2-staff accordion part (treble = right hand / melody, bass = left hand /
//! everything else).
//!
//! v1 heuristic: parts are ranked by mean MIDI pitch to pick the melody;
//! everything else is merged onto the bass staff by onset-time bucketing,
//! keeping only the shortest contributing duration at each onset. Dropped
//! independent countermelodies under a dense chord are the known ceiling —
//! a proper voice-leading reduction is real music-engraving work, not a v1
//! target. A single-part score (already a 2-staff piano-style reduction, or
//! a lone melodic line) skips the multi-part ranking entirely.

mod schedule;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::duration::Duration;
use super::gm::instrument_range;
use super::notation::{Articulation, Barline, ChordSymbol, Clef, TupletBoundary, TupletInfo};
use super::pitch::Pitch;
use super::score::{Measure, Note, NoteAddr, Part, Score, Staff};
use crate::Error;
mod reduction;
pub use reduction::{
    AccordionLossPolicy, AccordionReductionDiagnostic, AccordionReductionOptions,
    AccordionReductionResult, AccordionSourceMapping, arrange_for_accordion_with_options,
};
mod drone;
pub use drone::{AccordionDroneOptions, AccordionDroneResult, arrange_with_drone};
mod layered;
pub use layered::arrange_with_layers;
use layered::*;
pub(in crate::model) use layered::{
    AccordionMeasureLayers, add_scheduled_melodic_voice, arrange_with_layer_sequence, chord_at_note,
};

const ACCORDION_PROGRAM: u8 = 21;
// Conservative default for the first guided chromatic-accordion preset. A later
// instrument-specific contract can narrow or widen either hand explicitly.
pub(super) const GUIDED_RIGHT_HAND_RANGE: (i16, i16) = (48, 96);
const GUIDED_LEFT_HAND_RANGE: (i16, i16) = (36, 84);
/// Onset/duration quantization grid — 64th-note resolution, the finest
/// [`Duration`] unit the model supports.
const GRID: f64 = 64.0;
/// Middle-C split point used only when a single part must be divided
/// between the two staves (no second candidate part to use as the bass).
const SPLIT_MIDI: u8 = 60;

#[derive(Debug, Clone, Serialize)]
pub struct PartCandidate {
    pub part_index: usize,
    pub name: String,
    pub mean_pitch: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccordionAnalysis {
    pub candidates: Vec<PartCandidate>,
    /// True when the top two candidates' mean pitch is within 3 semitones —
    /// the automatic ranking is a coin flip, caller should offer a picker.
    pub ambiguous: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArrangeResult {
    pub score: Score,
    pub notes: Vec<String>,
}

/// First-stage, explicitly harmonized accompaniment. No chord is inferred from the melody.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccordionPattern {
    HeldBassChord,
    BassChordPulse,
    AlternatingBassChord,
    Arpeggio,
    RisingArpeggio,
    AlbertiBass,
    OffbeatChords,
    SwingAccompaniment,
    WalkingBass,
    WaltzBassChord,
    WaltzAlternatingBassChord,
    /// Four eighth-note slots in 2/4: root, chord, fifth, chord.
    FineBassChord,
    /// Dotted eighth, sixteenth, eighth, eighth in 2/4.
    Habanera,
    /// 4/4 eighth-note bass/chord movement with a downbeat accent and short chords.
    DrivingBassChord,
    /// Less dense, unaccented quarter-note comparison pattern in 4/4.
    DrivingBassChordLight,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PositionedAccordionChord {
    pub measure_index: usize,
    /// Quarter-note beats from the beginning of the authored measure, on a 1/64-beat grid.
    pub offset_beats: f64,
    pub chord: ChordSymbol,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuidedAccordionOptions {
    pub pattern: AccordionPattern,
    pub chords: Vec<PositionedAccordionChord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuidedArrangeDiagnostic {
    pub code: String,
    pub message: String,
    pub measure_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuidedAccordionResult {
    /// None on any error. A caller never receives a partially generated score.
    pub score: Option<Score>,
    pub resolved_options: GuidedAccordionOptions,
    pub diagnostics: Vec<GuidedArrangeDiagnostic>,
    pub source_notes: Vec<NoteAddr>,
    pub generated_notes: Vec<NoteAddr>,
    pub contract_version: u16,
}

fn guided_error(
    options: GuidedAccordionOptions,
    code: &str,
    message: impl Into<String>,
    measure_index: Option<usize>,
) -> GuidedAccordionResult {
    GuidedAccordionResult {
        score: None,
        resolved_options: options,
        diagnostics: vec![GuidedArrangeDiagnostic {
            code: code.to_string(),
            message: message.into(),
            measure_index,
        }],
        source_notes: Vec::new(),
        generated_notes: Vec::new(),
        contract_version: 1,
    }
}

pub(super) fn accordion_pitch_class(name: &str) -> Option<u8> {
    let mut characters = name.chars();
    let base: i16 = match characters.next()? {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    // Up to a double sharp or flat, as key-aware transposition can spell them.
    let alter = match characters.as_str() {
        "" => 0,
        "#" => 1,
        "##" => 2,
        "b" => -1,
        "bb" => -2,
        _ => return None,
    };
    Some((base + alter).rem_euclid(12) as u8)
}

#[derive(Clone)]
struct RealizedAccordionChord {
    symbol: ChordSymbol,
    bass_midi: u8,
    chord_midi: Vec<u8>,
}

pub(super) const ACCORDION_CHORD_BASE_MIDI: u8 = 60;

fn realize_accordion_chord(symbol: &ChordSymbol) -> Option<RealizedAccordionChord> {
    if !symbol.degrees.is_empty() {
        return None;
    }
    let root = accordion_pitch_class(&symbol.root)?;
    let bass = symbol
        .bass
        .as_deref()
        .map(accordion_pitch_class)
        .unwrap_or(Some(root))?;
    let intervals: &[u8] = match symbol.kind.as_str() {
        "major" => &[0, 4, 7],
        "minor" => &[0, 3, 7],
        "diminished" => &[0, 3, 6],
        "augmented" => &[0, 4, 8],
        "major-seventh" => &[0, 4, 7, 11],
        "minor-seventh" => &[0, 3, 7, 10],
        "dominant" => &[0, 4, 7, 10],
        "suspended-second" => &[0, 2, 7],
        "suspended-fourth" => &[0, 5, 7],
        "major-add9" => &[0, 4, 7, 14],
        "minor-add9" => &[0, 3, 7, 14],
        "half-diminished" => &[0, 3, 6, 10],
        "diminished-seventh" => &[0, 3, 6, 9],
        _ => return None,
    };
    Some(RealizedAccordionChord {
        symbol: symbol.clone(),
        bass_midi: 36 + bass,
        chord_midi: intervals
            .iter()
            .map(|interval| ACCORDION_CHORD_BASE_MIDI + root + interval)
            .collect(),
    })
}

pub(super) fn preset_chord_pitch_classes(symbol: &ChordSymbol) -> Option<Vec<u8>> {
    Some(
        realize_accordion_chord(symbol)?
            .chord_midi
            .iter()
            .map(|midi| midi % 12)
            .collect(),
    )
}

/// Chords that standard bass plays through a button of another name; see
/// [`voice_standard_bass`].
const COMBINED_KINDS: &[&str] = &[
    "diminished",
    "diminished-seventh",
    "minor-seventh",
    "major-seventh",
];

/// Whether a preset can arrange this chord as written.
pub(crate) fn preset_chord_supported(symbol: &ChordSymbol, bass_mode: AccordionBassMode) -> bool {
    proposal_chord_supported(symbol, bass_mode)
        || realize_accordion_chord(symbol).is_some()
            && COMBINED_KINDS.contains(&symbol.kind.as_str())
}

/// Play the chords of `COMBINED_KINDS` with the buttons a standard-bass player has, and
/// say which button stands for each. `chords` must be in score order.
pub(super) fn voice_standard_bass(
    left: &mut Staff,
    chords: &[PositionedAccordionChord],
) -> Vec<GuidedArrangeDiagnostic> {
    let mut diagnostics: Vec<GuidedArrangeDiagnostic> = Vec::new();
    for (measure_index, measure) in left.measures.iter_mut().enumerate() {
        let mut offset = 0.0;
        for note in &mut measure.voices[0] {
            let at = offset;
            offset += note.beats();
            let Some(symbol) = chord_at_note(chords, measure_index, at) else {
                continue;
            };
            if note.is_rest || !COMBINED_KINDS.contains(&symbol.kind.as_str()) {
                continue;
            }
            let (Some(root), Some(realized)) = (
                accordion_pitch_class(&symbol.root),
                realize_accordion_chord(symbol),
            ) else {
                continue;
            };
            // The button: its root above the chord's root, its tones, and what to call it.
            let (intervals, button, shift): (&[u8], &str, u8) = match symbol.kind.as_str() {
                "minor-seventh" => (&[3, 7, 10], "major", 3),
                "major-seventh" => (&[4, 7, 11], "minor", 4),
                _ => (&[0, 3, 9], "diminished", 0),
            };
            let flat_fifth = button == "diminished";
            if let [pitch] = note.pitches.as_mut_slice() {
                // An alternating bass takes the diminished fifth, not the perfect one.
                if flat_fifth && pitch.to_midi() == i16::from(realized.bass_midi) + 7 {
                    *pitch = Pitch::from_midi(realized.bass_midi + 6, true);
                }
                continue;
            }
            note.pitches
                .retain(|pitch| pitch.to_midi() < i16::from(ACCORDION_CHORD_BASE_MIDI));
            note.pitches.extend(intervals.iter().map(|interval| {
                Pitch::from_midi(ACCORDION_CHORD_BASE_MIDI + root + interval, false)
            }));
            let message = format!(
                "{} is played with the {} {button} button{}",
                symbol.display_text(),
                chord_pitch_name((root + shift) % 12),
                if symbol.kind == "diminished" {
                    ", which adds the diminished seventh"
                } else {
                    ""
                },
            );
            if !diagnostics.iter().any(|d| d.message == message) {
                diagnostics.push(GuidedArrangeDiagnostic {
                    code: "standard-bass-voicing".into(),
                    message,
                    measure_index: Some(measure_index),
                });
            }
        }
    }
    diagnostics
}

/// The chords that generated progressions may use.
pub(super) fn proposal_chord_supported(symbol: &ChordSymbol, bass_mode: AccordionBassMode) -> bool {
    realize_accordion_chord(symbol).is_some()
        && (bass_mode == AccordionBassMode::FreeBass
            || matches!(symbol.kind.as_str(), "major" | "minor" | "dominant"))
}

fn guided_note(pitches: &[u8], duration: Duration) -> Note {
    let mut note = Note::new(Pitch::from_midi(pitches[0], false), duration);
    note.pitches = pitches
        .iter()
        .map(|midi| Pitch::from_midi(*midi, false))
        .collect();
    note
}

/// Three dotted-quarter pulses per 9/8 bar. Chord regions may split a pulse on
/// an eighth-note boundary; the meter phase stays anchored to the authored bar.
fn nine_eight_region(
    pattern: AccordionPattern,
    chord: &RealizedAccordionChord,
    phase_start: u32,
    ticks: u32,
) -> Option<Vec<Note>> {
    if !phase_start.is_multiple_of(32) || !ticks.is_multiple_of(32) {
        return None;
    }
    let end = phase_start.checked_add(ticks)?;
    let mut phase = phase_start;
    let mut notes = Vec::new();
    while phase < end {
        let within_pulse = phase % 96;
        let pulse = (phase / 96) % 3;
        let (run, pitches): (u32, Option<Vec<u8>>) = if pattern == AccordionPattern::OffbeatChords {
            if within_pulse == 0 {
                ((end - phase).min(32), None)
            } else {
                (
                    (end - phase).min(96 - within_pulse),
                    Some(chord.chord_midi.clone()),
                )
            }
        } else {
            let pitches = match pulse {
                0 => vec![chord.bass_midi],
                1 => chord.chord_midi.clone(),
                _ if pattern == AccordionPattern::AlternatingBassChord => {
                    vec![chord.bass_midi + 7]
                }
                _ => vec![chord.bass_midi],
            };
            ((end - phase).min(96 - within_pulse), Some(pitches))
        };
        let (duration, dotted) = match run {
            32 => (Duration::Eighth, false),
            64 => (Duration::Quarter, false),
            96 => (Duration::Quarter, true),
            _ => return None,
        };
        let mut note = match pitches {
            Some(pitches) => guided_note(&pitches, duration),
            None => Note::rest(duration),
        };
        note.dot_count = u8::from(dotted);
        notes.push(note);
        phase += run;
    }
    Some(notes)
}

struct GuidedRegionPhase {
    pickup_tick: u32,
    waltz_fifth_bass: bool,
    nine_eight: bool,
}

fn guided_region(
    pattern: AccordionPattern,
    chord: &RealizedAccordionChord,
    start_tick: u32,
    ticks: u32,
    next_bass_midi: Option<u8>,
    region_phase: GuidedRegionPhase,
) -> Option<Vec<Note>> {
    if region_phase.nine_eight
        && matches!(
            pattern,
            AccordionPattern::BassChordPulse
                | AccordionPattern::AlternatingBassChord
                | AccordionPattern::OffbeatChords
        )
    {
        let phase_start = region_phase.pickup_tick.checked_add(start_tick)?;
        let mut notes = nine_eight_region(pattern, chord, phase_start, ticks)?;
        if let Some(first) = notes.iter_mut().find(|note| !note.is_rest) {
            first.chord_symbol = Some(chord.symbol.clone());
        }
        return Some(notes);
    }
    let mut notes = Vec::new();
    match pattern {
        AccordionPattern::HeldBassChord => {
            let mut pitches = vec![chord.bass_midi];
            pitches.extend(&chord.chord_midi);
            let mut remaining = ticks;
            while remaining > 0 {
                let duration = Duration::whole_filling_beats(f64::from(remaining) / GRID);
                let filled = (duration.beats(0) * GRID).round() as u32;
                if filled == 0 || filled > remaining {
                    return None;
                }
                let mut note = guided_note(&pitches, duration);
                note.tie_end = !notes.is_empty();
                note.tie_start = remaining > filled;
                notes.push(note);
                remaining -= filled;
            }
        }
        AccordionPattern::BassChordPulse | AccordionPattern::AlternatingBassChord => {
            if region_phase.pickup_tick > 0 {
                let phase_start = region_phase.pickup_tick.checked_add(start_tick)?;
                if !phase_start.is_multiple_of(32) || !ticks.is_multiple_of(32) {
                    return None;
                }
                let mut phase = phase_start;
                let phase_end = phase.checked_add(ticks)?;
                while phase < phase_end {
                    let run = (phase_end - phase).min(64 - phase % 64);
                    let duration = match run {
                        32 => Duration::Eighth,
                        64 => Duration::Quarter,
                        _ => return None,
                    };
                    let pitches: Vec<u8> = match (phase / 64) % 4 {
                        0 => vec![chord.bass_midi],
                        2 if pattern == AccordionPattern::AlternatingBassChord => {
                            vec![chord.bass_midi + 7]
                        }
                        2 => vec![chord.bass_midi],
                        _ => chord.chord_midi.to_vec(),
                    };
                    notes.push(guided_note(&pitches, duration));
                    phase += run;
                }
            } else {
                if !ticks.is_multiple_of(64) {
                    return None;
                }
                for pulse in 0..ticks / 64 {
                    let pitches: Vec<u8> = match (start_tick / 64 + pulse) % 4 {
                        0 => vec![chord.bass_midi],
                        2 if pattern == AccordionPattern::AlternatingBassChord => {
                            vec![chord.bass_midi + 7]
                        }
                        2 => vec![chord.bass_midi],
                        _ => chord.chord_midi.to_vec(),
                    };
                    notes.push(guided_note(&pitches, Duration::Quarter));
                }
            }
        }
        AccordionPattern::FineBassChord | AccordionPattern::Habanera => {
            let start = region_phase.pickup_tick.checked_add(start_tick)?;
            let end = start.checked_add(ticks)?;
            if !start.is_multiple_of(16) || !ticks.is_multiple_of(16) || end > 128 {
                return None;
            }
            let boundaries: [u32; 5] = if pattern == AccordionPattern::Habanera {
                [0, 48, 64, 96, 128]
            } else {
                [0, 32, 64, 96, 128]
            };
            let mut phase = start;
            while phase < end {
                let slot = boundaries
                    .windows(2)
                    .position(|w| phase >= w[0] && phase < w[1])?;
                let run = end.min(boundaries[slot + 1]) - phase;
                let (duration, dotted) = match run {
                    16 => (Duration::Sixteenth, false),
                    32 => (Duration::Eighth, false),
                    48 => (Duration::Eighth, true),
                    _ => return None,
                };
                let pitches = match slot {
                    0 => vec![chord.bass_midi],
                    2 => vec![chord.bass_midi + 7],
                    _ => chord.chord_midi.clone(),
                };
                let mut note = guided_note(&pitches, duration);
                note.dot_count = u8::from(dotted);
                notes.push(note);
                phase += run;
            }
        }
        AccordionPattern::DrivingBassChord | AccordionPattern::DrivingBassChordLight => {
            let start = region_phase.pickup_tick.checked_add(start_tick)?;
            let end = start.checked_add(ticks)?;
            if !start.is_multiple_of(32) || !ticks.is_multiple_of(32) || end > 256 {
                return None;
            }
            let driving = pattern == AccordionPattern::DrivingBassChord;
            let slot_ticks = if driving { 32 } else { 64 };
            let mut phase = start;
            while phase < end {
                let slot = phase / slot_ticks;
                let run = (end - phase).min(slot_ticks - phase % slot_ticks);
                let duration = match run {
                    32 => Duration::Eighth,
                    64 => Duration::Quarter,
                    _ => return None,
                };
                let bass = slot.is_multiple_of(2);
                let pitches = if bass {
                    vec![chord.bass_midi + if driving && (slot / 2) % 2 == 1 { 7 } else { 0 }]
                } else {
                    chord.chord_midi.clone()
                };
                let mut note = guided_note(&pitches, duration);
                if driving && phase == 0 {
                    note.articulations.push(Articulation::Accent);
                }
                if driving && !bass {
                    note.articulations.push(Articulation::Staccato);
                }
                notes.push(note);
                phase += run;
            }
        }
        AccordionPattern::WaltzBassChord | AccordionPattern::WaltzAlternatingBassChord => {
            let phase_start = region_phase.pickup_tick.checked_add(start_tick)?;
            if !phase_start.is_multiple_of(32) || !ticks.is_multiple_of(32) {
                return None;
            }
            let mut phase = phase_start;
            let phase_end = phase.checked_add(ticks)?;
            while phase < phase_end {
                let run = (phase_end - phase).min(64 - phase % 64);
                let duration = match run {
                    32 => Duration::Eighth,
                    64 => Duration::Quarter,
                    _ => return None,
                };
                let pitches = if (phase / 64).is_multiple_of(3) {
                    let fifth = pattern == AccordionPattern::WaltzAlternatingBassChord
                        && region_phase.waltz_fifth_bass;
                    vec![chord.bass_midi + u8::from(fifth) * 7]
                } else {
                    chord.chord_midi.to_vec()
                };
                notes.push(guided_note(&pitches, duration));
                phase += run;
            }
        }
        AccordionPattern::Arpeggio => {
            if !ticks.is_multiple_of(32) {
                return None;
            }
            for pulse in 0..ticks / 32 {
                let midi = match (start_tick / 32 + pulse) % 4 {
                    0 => chord.bass_midi + 12,
                    1 | 3 => chord.chord_midi[1],
                    _ => chord.chord_midi[2],
                };
                notes.push(guided_note(&[midi], Duration::Eighth));
            }
        }
        AccordionPattern::RisingArpeggio | AccordionPattern::AlbertiBass => {
            if !ticks.is_multiple_of(32) {
                return None;
            }
            for pulse in 0..ticks / 32 {
                let phase = (start_tick / 32 + pulse) % 4;
                let midi = if pattern == AccordionPattern::RisingArpeggio {
                    match phase {
                        0 => chord.bass_midi + 12,
                        1 => chord.chord_midi[1],
                        2 => chord.chord_midi[2],
                        _ => chord
                            .chord_midi
                            .get(3)
                            .copied()
                            .unwrap_or(chord.chord_midi[0] + 12),
                    }
                } else {
                    match phase {
                        0 => chord.bass_midi + 12,
                        1 | 3 => chord.chord_midi[2],
                        _ => chord.chord_midi[1],
                    }
                };
                notes.push(guided_note(&[midi], Duration::Eighth));
            }
        }
        AccordionPattern::OffbeatChords => {
            if region_phase.pickup_tick > 0 {
                let phase_start = region_phase.pickup_tick.checked_add(start_tick)?;
                if !phase_start.is_multiple_of(32) || !ticks.is_multiple_of(32) {
                    return None;
                }
                for step in 0..ticks / 32 {
                    if (phase_start / 32 + step).is_multiple_of(2) {
                        notes.push(Note::rest(Duration::Eighth));
                    } else {
                        notes.push(guided_note(&chord.chord_midi, Duration::Eighth));
                    }
                }
            } else {
                if !ticks.is_multiple_of(64) {
                    return None;
                }
                for _ in 0..ticks / 64 {
                    notes.push(Note::rest(Duration::Eighth));
                    notes.push(guided_note(&chord.chord_midi, Duration::Eighth));
                }
            }
        }
        AccordionPattern::SwingAccompaniment => {
            if !ticks.is_multiple_of(64) {
                return None;
            }
            let triplet = Some(TupletInfo {
                actual_notes: 3,
                normal_notes: 2,
            });
            for _ in 0..ticks / 64 {
                let mut bass = guided_note(&[chord.bass_midi], Duration::Quarter);
                bass.tuplet = triplet.clone();
                bass.tuplet_boundary = Some(TupletBoundary::Start);
                let mut chord_note = guided_note(&chord.chord_midi, Duration::Eighth);
                chord_note.tuplet = triplet.clone();
                chord_note.tuplet_boundary = Some(TupletBoundary::Stop);
                notes.push(bass);
                notes.push(chord_note);
            }
        }
        AccordionPattern::WalkingBass => {
            if !ticks.is_multiple_of(64) {
                return None;
            }
            let pulses = ticks / 64;
            for pulse in 0..pulses {
                let midi = if pulse + 1 == pulses {
                    next_bass_midi.map_or(chord.bass_midi, |next| {
                        if chord.bass_midi <= next {
                            next.saturating_sub(1)
                        } else {
                            next.saturating_add(1)
                        }
                    })
                } else {
                    match (start_tick / 64 + pulse) % 3 {
                        0 => chord.bass_midi,
                        1 => chord.bass_midi + (chord.chord_midi[1] - chord.chord_midi[0]),
                        _ => chord.bass_midi + 7,
                    }
                };
                notes.push(guided_note(&[midi], Duration::Quarter));
            }
        }
    }
    if let Some(first) = notes.iter_mut().find(|note| !note.is_rest) {
        first.chord_symbol = Some(chord.symbol.clone());
    }
    Some(notes)
}

/// Generate a two-staff accordion score from a monophonic melody and positioned, explicit chords.
/// Source melody notes, bar lengths, ties, repeats and endings remain authored; invalid requests
/// return only structured diagnostics. Generation is deterministic in musical content and timing.
pub fn arrange_with_explicit_chords(
    score: &Score,
    options: GuidedAccordionOptions,
) -> GuidedAccordionResult {
    arrange_with_pattern_schedule(score, options, None)
}

/// Internal schedule contains one effective pattern per physical measure.
/// `None` means rests; callers validate the complete schedule before generation.
pub(super) fn arrange_with_pattern_schedule(
    score: &Score,
    options: GuidedAccordionOptions,
    patterns: Option<&[Option<AccordionPattern>]>,
) -> GuidedAccordionResult {
    arrange_with_pattern_schedule_impl(score, options, patterns, true)
}

// Written-measure plans retain the original global pattern phase (#433).
fn arrange_with_explicit_chords_sequence(
    score: &Score,
    options: GuidedAccordionOptions,
    patterns: Option<&[AccordionPattern]>,
) -> GuidedAccordionResult {
    let patterns = patterns.map(|items| items.iter().copied().map(Some).collect::<Vec<_>>());
    arrange_with_pattern_schedule_impl(score, options, patterns.as_deref(), false)
}

fn arrange_with_pattern_schedule_impl(
    score: &Score,
    options: GuidedAccordionOptions,
    patterns: Option<&[Option<AccordionPattern>]>,
    reset_phase_at_change: bool,
) -> GuidedAccordionResult {
    if let Err(failure) = schedule::check_source(score, &options, patterns, reset_phase_at_change) {
        return failure.into_result(options);
    }
    let source_staff = &score.parts[0].staves[0];
    let (mut regions, length_ticks) = match schedule::chord_regions(score, &options) {
        Ok(value) => value,
        Err(failure) => {
            return failure.into_result(options);
        }
    };
    let mut left = Staff::new(Clef::Bass);
    let mut generated_notes = Vec::new();
    let mut current_chord: Option<RealizedAccordionChord> = None;
    let mut running_meter = score.settings.time_signature.clone();
    let mut pattern_start = 0;
    for (index, source_measure) in source_staff.measures.iter().enumerate() {
        let active_pattern = patterns.map_or(Some(options.pattern), |patterns| patterns[index]);
        if let Some(patterns) = patterns
            && reset_phase_at_change
            && index > 0
            && patterns[index - 1] != active_pattern
        {
            pattern_start = index;
        }
        let pattern = active_pattern.unwrap_or(AccordionPattern::HeldBassChord);
        let is_waltz = schedule::is_waltz_pattern(pattern);
        let has_waltz_pickup = is_waltz
            && pattern_start == 0
            && length_ticks.first().is_some_and(|length| *length < 3 * 64);
        if let Some(meter) = source_measure.time_sig.as_ref() {
            running_meter = meter.clone();
        }
        if let Err(failure) = schedule::check_meter(pattern, &running_meter, &length_ticks, index) {
            return failure.into_result(options);
        }
        let nine_eight = running_meter.numerator == 9 && running_meter.denominator == 8;
        let pickup_phase_tick = schedule::pickup_phase_tick(
            score,
            source_measure,
            &running_meter,
            pattern,
            &length_ticks,
            index,
            has_waltz_pickup,
        );
        // The pickup fills the end of an implied bar but does not advance the
        // root/fifth alternation. The first complete bar always starts on root bass.
        let waltz_fifth_bass =
            (index - pattern_start).saturating_sub(usize::from(has_waltz_pickup)) % 2 == 1;
        regions[index].sort_by_key(|(offset, _)| *offset);
        if regions[index]
            .windows(2)
            .any(|window| window[0].0 == window[1].0)
        {
            return guided_error(
                options,
                "chord-position",
                "two chords occupy the same position",
                Some(index),
            );
        }
        if regions[index]
            .first()
            .is_none_or(|(offset, _)| *offset != 0)
        {
            let Some(chord) = current_chord.clone() else {
                return guided_error(
                    options,
                    "missing-chords",
                    "no explicit chord covers the start of this measure",
                    Some(index),
                );
            };
            regions[index].insert(0, (0, chord));
        }
        // A repeated spelling of the same harmony is an annotation, not a
        // request to restart the accompaniment or its walking-bass approach.
        regions[index].dedup_by(|later, earlier| later.1.symbol == earlier.1.symbol);
        let mut generated = Vec::new();
        for position in 0..regions[index].len() {
            let (start, chord) = &regions[index][position];
            let end = regions[index]
                .get(position + 1)
                .map_or(length_ticks[index], |(offset, _)| *offset);
            let next_bass = regions[index]
                .get(position + 1)
                .map(|(_, next)| next.bass_midi)
                .or_else(|| {
                    regions.iter().skip(index + 1).find_map(|bar| {
                        bar.iter()
                            .min_by_key(|(offset, _)| *offset)
                            .map(|(_, next)| next.bass_midi)
                    })
                });
            let region_notes = if active_pattern.is_some() {
                guided_region(
                    pattern,
                    chord,
                    *start,
                    end - start,
                    next_bass,
                    GuidedRegionPhase {
                        pickup_tick: pickup_phase_tick,
                        waltz_fifth_bass,
                        nine_eight,
                    },
                )
            } else {
                guided_rest_region(end - start)
            };
            let Some(mut notes) = region_notes else {
                let message = if nine_eight
                    && matches!(
                        pattern,
                        AccordionPattern::BassChordPulse
                            | AccordionPattern::AlternatingBassChord
                            | AccordionPattern::OffbeatChords
                    ) {
                    "9/8 accompaniment requires eighth-note-aligned chord changes and short bars"
                } else {
                    "pattern cannot fill the chord region exactly"
                };
                return guided_error(options, "unsupported-rhythm", message, Some(index));
            };
            for (offset, note) in notes.iter().enumerate() {
                if !note.is_rest {
                    generated_notes.push(NoteAddr {
                        part: 0,
                        staff: 1,
                        measure: index,
                        voice: 0,
                        note: generated.len() + offset,
                    });
                }
            }
            generated.append(&mut notes);
            current_chord = Some(chord.clone());
        }
        left.measures.push(schedule::accompaniment_measure(
            score,
            source_measure,
            generated,
        ));
    }
    let mut output = score.clone();
    output.id = uuid::Uuid::new_v4().to_string();
    let mut part = Part::new("Accordion", "Acc.");
    part.midi_program = ACCORDION_PROGRAM;
    part.staves = vec![source_staff.clone(), left];
    output.parts = vec![part];
    output.part_groups.clear();
    output.views.clear();
    if let Err(failure) = schedule::check_hand_ranges(&output.parts[0]) {
        return failure.into_result(options);
    }
    let output_validation = super::validate::validate(&output);
    if !output_validation.is_valid() {
        return guided_error(
            options,
            "invalid-output",
            format!(
                "generated score validation failed: {:?}",
                output_validation.errors[0]
            ),
            None,
        );
    }
    let source_notes = source_staff
        .measures
        .iter()
        .enumerate()
        .flat_map(|(measure, bar)| {
            bar.voices[0]
                .iter()
                .enumerate()
                .filter(|(_, note)| !note.is_rest)
                .map(move |(note, _)| NoteAddr {
                    part: 0,
                    staff: 0,
                    measure,
                    voice: 0,
                    note,
                })
        })
        .collect();
    GuidedAccordionResult {
        score: Some(output),
        resolved_options: options,
        diagnostics: Vec::new(),
        source_notes,
        generated_notes,
        contract_version: 1,
    }
}

fn guided_rest_region(mut ticks: u32) -> Option<Vec<Note>> {
    let mut rests = Vec::new();
    while ticks > 0 {
        let duration = Duration::whole_filling_beats(f64::from(ticks) / GRID);
        let filled = (duration.beats(0) * GRID).round() as u32;
        if filled == 0 || filled > ticks {
            return None;
        }
        rests.push(Note::rest(duration));
        ticks -= filled;
    }
    Some(rests)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccordionInversion {
    Root,
    First,
    Second,
    Third,
    Nearby,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccordionMelodicVoice {
    Unchanged,
    ThirdBelow,
    SixthBelow,
    OctaveBelow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccordionSwingPolicy {
    Straight,
    NotatedAccompanimentTwoToOne,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccordionBassMode {
    StandardBass,
    FreeBass,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayeredAccordionOptions {
    pub chords: Vec<PositionedAccordionChord>,
    /// An explicitly supplied alternative progression. No melody harmonization is inferred.
    pub alternative_chords: Option<Vec<PositionedAccordionChord>>,
    pub inversion: Option<AccordionInversion>,
    pub accompaniment: Option<AccordionPattern>,
    pub melodic_voice: AccordionMelodicVoice,
    pub swing: AccordionSwingPolicy,
    pub bass_mode: AccordionBassMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayeredAccordionResult {
    pub score: Option<Score>,
    pub resolved_options: LayeredAccordionOptions,
    pub resolved_chords: Vec<PositionedAccordionChord>,
    pub diagnostics: Vec<GuidedArrangeDiagnostic>,
    pub source_notes: Vec<NoteAddr>,
    pub generated_notes: Vec<NoteAddr>,
    /// A host should leave PlaybackOptions.swing unset for the notated 2:1 policy.
    pub notated_swing: bool,
    pub contract_version: u16,
}

fn is_percussion_part(part: &Part) -> bool {
    part.midi_channel == 9 || part.staves.iter().any(|s| s.clef == Clef::Percussion)
}

fn mean_pitch(part: &Part) -> Option<f64> {
    let (sum, count) = part
        .staves
        .iter()
        .flat_map(|s| s.measures.iter())
        .flat_map(|m| m.voices.iter())
        .flat_map(|v| v.iter())
        .filter(|n| !n.is_rest && !n.is_grace)
        .flat_map(|n| n.pitches.iter())
        .fold((0i64, 0i64), |(sum, count), p| {
            (sum + p.to_midi() as i64, count + 1)
        });
    if count == 0 {
        None
    } else {
        Some(sum as f64 / count as f64)
    }
}

/// Rank non-percussion, non-silent parts by mean pitch (descending). The top
/// part is the default melody/right-hand candidate.
pub fn analyze_for_accordion(score: &Score) -> AccordionAnalysis {
    let mut candidates: Vec<PartCandidate> = score
        .parts
        .iter()
        .enumerate()
        .filter(|(_, p)| !is_percussion_part(p))
        .filter_map(|(i, p)| {
            mean_pitch(p).map(|mp| PartCandidate {
                part_index: i,
                name: p.name.clone(),
                mean_pitch: mp,
            })
        })
        .collect();
    candidates.sort_by(|a, b| {
        b.mean_pitch
            .partial_cmp(&a.mean_pitch)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let ambiguous =
        candidates.len() >= 2 && (candidates[0].mean_pitch - candidates[1].mean_pitch).abs() < 3.0;
    AccordionAnalysis {
        candidates,
        ambiguous,
    }
}

struct SourceEvent {
    onset_ticks: i64,
    beats: f64,
    pitches: Vec<Pitch>,
}

fn events_from_parts(
    score: &Score,
    part_indices: &[usize],
    measure_idx: usize,
) -> Vec<SourceEvent> {
    let mut events = Vec::new();
    for &pi in part_indices {
        let part = &score.parts[pi];
        for staff in &part.staves {
            let Some(measure) = staff.measures.get(measure_idx) else {
                continue;
            };
            if measure.multi_rest_count.is_some() {
                continue;
            }
            for voice in &measure.voices {
                let mut onset = 0.0f64;
                for note in voice {
                    let b = note.beats();
                    if !note.is_rest && !note.is_grace && !note.pitches.is_empty() {
                        let pitches = note
                            .pitches
                            .iter()
                            .map(|p| {
                                let midi = (p.to_midi() + staff.transpose_semitones as i16)
                                    .clamp(0, 127) as u8;
                                Pitch::from_midi(midi, false)
                            })
                            .collect();
                        events.push(SourceEvent {
                            onset_ticks: (onset * GRID).round() as i64,
                            beats: b,
                            pitches,
                        });
                    }
                    onset += b;
                }
            }
        }
    }
    events
}

/// Same walk as [`events_from_parts`] but for a single part, splitting each
/// note's pitches at [`SPLIT_MIDI`] instead of by which part they came from.
/// Used only when there is no second candidate part to merge in as the bass.
fn events_from_pitch_split(
    score: &Score,
    part_index: usize,
    measure_idx: usize,
    high: bool,
) -> Vec<SourceEvent> {
    let part = &score.parts[part_index];
    let mut events = Vec::new();
    for staff in &part.staves {
        let Some(measure) = staff.measures.get(measure_idx) else {
            continue;
        };
        if measure.multi_rest_count.is_some() {
            continue;
        }
        for voice in &measure.voices {
            let mut onset = 0.0f64;
            for note in voice {
                let b = note.beats();
                if !note.is_rest && !note.is_grace {
                    let pitches: Vec<Pitch> = note
                        .pitches
                        .iter()
                        .filter_map(|p| {
                            let midi = (p.to_midi() + staff.transpose_semitones as i16)
                                .clamp(0, 127) as u8;
                            let keep = if high {
                                midi >= SPLIT_MIDI
                            } else {
                                midi < SPLIT_MIDI
                            };
                            if keep {
                                Some(Pitch::from_midi(midi, false))
                            } else {
                                None
                            }
                        })
                        .collect();
                    if !pitches.is_empty() {
                        events.push(SourceEvent {
                            onset_ticks: (onset * GRID).round() as i64,
                            beats: b,
                            pitches,
                        });
                    }
                }
                onset += b;
            }
        }
    }
    events
}

fn fill_rests(notes: &mut Vec<Note>, mut remaining: f64) {
    while remaining > 1.0 / GRID {
        let dur = Duration::whole_filling_beats(remaining);
        let filled = dur.beats(0);
        notes.push(Note::rest(dur));
        remaining -= filled;
    }
}

/// Bucket-merge precomputed `events_per_measure` onto a single staff, one
/// measure at a time, gap-filling with rests via [`Duration::whole_filling_beats`]
/// (the same greedy decomposition [`Measure::empty`] uses).
fn assemble_staff(
    clef: Clef,
    template_per_measure: Vec<Option<Measure>>,
    events_per_measure: Vec<Vec<SourceEvent>>,
    default_ts: super::notation::TimeSignature,
) -> Staff {
    let mut current_ts = default_ts;
    let mut measures = Vec::with_capacity(template_per_measure.len());

    for (mi, (template, events)) in template_per_measure
        .into_iter()
        .zip(events_per_measure)
        .enumerate()
    {
        if let Some(ts) = template.as_ref().and_then(|m| m.time_sig.as_ref()) {
            current_ts = ts.clone();
        }
        let total_beats = current_ts.total_beats();

        let mut buckets: BTreeMap<i64, Vec<SourceEvent>> = BTreeMap::new();
        for ev in events {
            buckets.entry(ev.onset_ticks).or_default().push(ev);
        }
        let keys: Vec<i64> = buckets.keys().copied().collect();

        let mut voice0: Vec<Note> = Vec::new();
        let mut cursor = 0.0f64;
        for (idx, &key) in keys.iter().enumerate() {
            let onset = key as f64 / GRID;
            if onset < cursor - 1.0 / GRID {
                continue;
            } // swallowed by a longer preceding event
            if onset > cursor {
                fill_rests(&mut voice0, onset - cursor);
                cursor = onset;
            }

            let next_onset = keys
                .get(idx + 1)
                .map(|&k| k as f64 / GRID)
                .unwrap_or(total_beats);
            let group = &buckets[&key];
            let shortest = group.iter().map(|e| e.beats).fold(f64::MAX, f64::min);
            let cap = (next_onset - onset).max(1.0 / GRID);
            let sounding = shortest.min(cap).min((total_beats - onset).max(1.0 / GRID));

            let mut pitches: Vec<Pitch> = Vec::new();
            let mut seen_midi: Vec<u8> = Vec::new();
            for ev in group {
                for p in &ev.pitches {
                    let midi = p.to_midi().clamp(0, 127) as u8;
                    if !seen_midi.contains(&midi) {
                        seen_midi.push(midi);
                        pitches.push(p.clone());
                    }
                }
            }
            if pitches.is_empty() {
                continue;
            }

            let dur = Duration::whole_filling_beats(sounding);
            let emitted = dur.beats(0);
            let mut note = Note::new(pitches[0].clone(), dur);
            note.pitches = pitches;
            voice0.push(note);
            cursor += emitted;
        }
        if total_beats - cursor > 1.0 / GRID {
            fill_rests(&mut voice0, total_beats - cursor);
        }
        if voice0.is_empty() {
            fill_rests(&mut voice0, total_beats);
        }

        let mut measure = Measure::empty(current_ts.numerator, current_ts.denominator);
        measure.number = mi as u32 + 1;
        measure.time_sig = template.as_ref().and_then(|m| m.time_sig.clone());
        measure.key_sig = template.as_ref().and_then(|m| m.key_sig.clone());
        measure.tempo = template.as_ref().and_then(|m| m.tempo);
        measure.barline_left = template
            .as_ref()
            .map(|m| m.barline_left.clone())
            .unwrap_or(Barline::Normal);
        measure.barline_right = template
            .as_ref()
            .map(|m| m.barline_right.clone())
            .unwrap_or(Barline::Normal);
        measure.voices[0] = voice0;
        measures.push(measure);
    }

    Staff {
        clef,
        measures,
        transpose_semitones: 0,
        tablature: None,
        presentation: Default::default(),
    }
}

fn template_measure_for_parts(score: &Score, part_indices: &[usize], mi: usize) -> Option<Measure> {
    part_indices
        .iter()
        .filter_map(|&pi| score.parts[pi].staves.first())
        .find_map(|s| s.measures.get(mi).cloned())
}

/// Octave-shift `score` (expected to be the freshly-merged, single-part
/// accordion score) so its mean pitch sits within the practical range for
/// the accordion GM program. Only multiples of 12 are considered — an
/// arbitrary semitone shift would break the key signature.
fn octave_fit(score: &Score) -> (Score, i8) {
    let (lo, hi) = instrument_range(ACCORDION_PROGRAM);
    let target_mid = (lo as f64 + hi as f64) / 2.0;
    let Some(mp) = score.parts.first().and_then(mean_pitch) else {
        return (score.clone(), 0);
    };

    let shift = [-24i8, -12, 0, 12, 24]
        .into_iter()
        .min_by(|&a, &b| {
            let da = (mp + a as f64 - target_mid).abs();
            let db = (mp + b as f64 - target_mid).abs();
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(0);

    if shift == 0 {
        (score.clone(), 0)
    } else {
        (super::score::transpose(score, shift), shift)
    }
}

/// Arrange `score` for accordion: merge onto two staves (treble = right
/// hand / melody, bass = left hand / everything else), reassign to the
/// Accordion GM program, and octave-fit to its practical range.
///
/// `right_hand_part_index` overrides the automatic mean-pitch ranking from
/// [`analyze_for_accordion`] — pass `None` to use the default (highest mean
/// pitch). Percussion parts are always excluded from both staves.
pub fn arrange_for_accordion(
    score: &Score,
    right_hand_part_index: Option<usize>,
) -> Result<ArrangeResult, Error> {
    let analysis = analyze_for_accordion(score);
    if analysis.candidates.is_empty() {
        return Err(Error::InvalidCommand(
            "no pitched, non-percussion part to arrange".to_string(),
        ));
    }

    let treble_index = match right_hand_part_index {
        Some(i) => {
            if i >= score.parts.len() || is_percussion_part(&score.parts[i]) {
                return Err(Error::PartNotFound(i));
            }
            i
        }
        None => analysis.candidates[0].part_index,
    };
    let bass_indices: Vec<usize> = analysis
        .candidates
        .iter()
        .map(|c| c.part_index)
        .filter(|&i| i != treble_index)
        .collect();

    let mut notes = Vec::new();
    let measure_count = analysis
        .candidates
        .iter()
        .map(|c| {
            score.parts[c.part_index]
                .staves
                .iter()
                .map(|s| s.measures.len())
                .max()
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(0);
    let default_ts = score.settings.time_signature.clone();

    let (treble_staff, bass_staff) = if !bass_indices.is_empty() {
        let treble_template: Vec<Option<Measure>> = (0..measure_count)
            .map(|mi| template_measure_for_parts(score, &[treble_index], mi))
            .collect();
        let treble_events: Vec<Vec<SourceEvent>> = (0..measure_count)
            .map(|mi| events_from_parts(score, &[treble_index], mi))
            .collect();
        let bass_template: Vec<Option<Measure>> = (0..measure_count)
            .map(|mi| template_measure_for_parts(score, &bass_indices, mi))
            .collect();
        let bass_events: Vec<Vec<SourceEvent>> = (0..measure_count)
            .map(|mi| events_from_parts(score, &bass_indices, mi))
            .collect();
        notes.push(format!(
            "右手(高音部): {} / 左手(低音部): {}パートを統合",
            analysis
                .candidates
                .iter()
                .find(|c| c.part_index == treble_index)
                .map(|c| c.name.as_str())
                .unwrap_or(""),
            bass_indices.len()
        ));
        (
            assemble_staff(
                Clef::Treble,
                treble_template,
                treble_events,
                default_ts.clone(),
            ),
            assemble_staff(Clef::Bass, bass_template, bass_events, default_ts),
        )
    } else {
        let template: Vec<Option<Measure>> = (0..measure_count)
            .map(|mi| template_measure_for_parts(score, &[treble_index], mi))
            .collect();
        let treble_events: Vec<Vec<SourceEvent>> = (0..measure_count)
            .map(|mi| events_from_pitch_split(score, treble_index, mi, true))
            .collect();
        let bass_events: Vec<Vec<SourceEvent>> = (0..measure_count)
            .map(|mi| events_from_pitch_split(score, treble_index, mi, false))
            .collect();
        notes.push("単一パートのため中央ハ(MIDI 60)を基準に上下2段へ分割".to_string());
        (
            assemble_staff(
                Clef::Treble,
                template.clone(),
                treble_events,
                default_ts.clone(),
            ),
            assemble_staff(Clef::Bass, template, bass_events, default_ts),
        )
    };

    let mut accordion_part = Part::new("Accordion", "Acc.");
    accordion_part.midi_program = ACCORDION_PROGRAM;
    accordion_part.staves = vec![treble_staff, bass_staff];

    let mut merged = Score {
        id: uuid::Uuid::new_v4().to_string(),
        schema_version: 1,
        metadata: score.metadata.clone(),
        settings: score.settings.clone(),
        parts: vec![accordion_part],
        part_groups: Vec::new(),
        texts: score.texts.clone(),
        style_overrides: score.style_overrides.clone(),
        object_style_overrides: score.object_style_overrides.clone(),
        chord_definitions: score.chord_definitions.clone(),
        spanners: score.spanners.clone(),
        views: Vec::new(),
    };

    let (fitted, shift) = octave_fit(&merged);
    merged = fitted;
    if shift != 0 {
        notes.push(format!(
            "アコーディオンの実用音域に合わせて{}オクターブ移調",
            shift / 12
        ));
    }

    super::score::respell_score_to_key(&mut merged);

    if analysis.ambiguous && right_hand_part_index.is_none() {
        notes.push("上位2パートの平均音高が僅差のため、右手パートの選択が曖昧です".to_string());
    }

    Ok(ArrangeResult {
        score: merged,
        notes,
    })
}

#[cfg(test)]
mod tests;
