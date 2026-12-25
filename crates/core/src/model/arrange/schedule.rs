//! Checks and per-measure steps of the pattern-schedule accompaniment.

use super::*;
use crate::TimeSignature;

/// Why the arrangement was refused.
pub(super) struct Failure {
    pub(super) code: &'static str,
    pub(super) message: String,
    pub(super) measure_index: Option<usize>,
}

impl Failure {
    pub(super) fn into_result(self, options: GuidedAccordionOptions) -> GuidedAccordionResult {
        guided_error(options, self.code, self.message, self.measure_index)
    }

    fn new(code: &'static str, message: impl Into<String>, measure_index: Option<usize>) -> Self {
        Self {
            code,
            message: message.into(),
            measure_index,
        }
    }
}

/// The source must be one valid monophonic staff with a matching pattern schedule.
pub(super) fn check_source(
    score: &Score,
    options: &GuidedAccordionOptions,
    patterns: Option<&[Option<AccordionPattern>]>,
    reset_phase_at_change: bool,
) -> Result<(), Failure> {
    if score.parts.len() != 1 || score.parts[0].staves.len() != 1 {
        return Err(Failure::new(
            "unsupported-source",
            "expected one melody part and one staff",
            None,
        ));
    }
    let source_staff = &score.parts[0].staves[0];
    if patterns.is_some_and(|patterns| patterns.len() != source_staff.measures.len()) {
        return Err(Failure::new(
            if reset_phase_at_change {
                "invalid-pattern-schedule"
            } else {
                "invalid-plan"
            },
            if reset_phase_at_change {
                "expected one pattern per measure"
            } else {
                "pattern count must match the score"
            },
            None,
        ));
    }
    if source_staff.measures.is_empty() || source_staff.measures.len() > 2048 {
        return Err(Failure::new(
            "unsupported-source",
            "measure count is empty or exceeds 2048",
            None,
        ));
    }
    if options.chords.is_empty() || options.chords.len() > 8192 {
        return Err(Failure::new(
            "missing-chords",
            "provide 1 to 8192 positioned chords",
            None,
        ));
    }
    for (index, measure) in source_staff.measures.iter().enumerate() {
        if measure.voices.iter().skip(1).any(|voice| !voice.is_empty())
            || measure.voices[0]
                .iter()
                .any(|note| !note.is_rest && note.pitches.len() != 1)
            || measure.multi_rest_count.is_some()
        {
            return Err(Failure::new(
                "unsupported-source",
                "expected a monophonic melody without measure repeats",
                Some(index),
            ));
        }
    }
    let validation = crate::model::validate::validate(score);
    if !validation.is_valid() {
        return Err(Failure::new(
            "invalid-source",
            format!("source validation failed: {:?}", validation.errors[0]),
            None,
        ));
    }
    Ok(())
}

/// Chords of each measure as `(offset tick, chord)`, and each measure's length in ticks.
#[allow(clippy::type_complexity)]
pub(super) fn chord_regions(
    score: &Score,
    options: &GuidedAccordionOptions,
) -> Result<(Vec<Vec<(u32, RealizedAccordionChord)>>, Vec<u32>), Failure> {
    let source_staff = &score.parts[0].staves[0];
    let mut regions: Vec<Vec<(u32, RealizedAccordionChord)>> =
        vec![Vec::new(); source_staff.measures.len()];
    let mut length_ticks = Vec::with_capacity(source_staff.measures.len());
    for index in 0..source_staff.measures.len() {
        let beats = score.playback_measure_beats(index);
        let ticks = (beats * GRID).round();
        if !ticks.is_finite() || ticks <= 0.0 || (ticks / GRID - beats).abs() > 1e-9 {
            return Err(Failure::new(
                "unsupported-rhythm",
                "measure length must be on a 1/64-beat grid",
                Some(index),
            ));
        }
        length_ticks.push(ticks as u32);
    }
    for placed in &options.chords {
        let index = placed.measure_index;
        let Some(&length) = length_ticks.get(index) else {
            return Err(Failure::new(
                "chord-position",
                "chord measure is outside the score",
                Some(index),
            ));
        };
        let offset = (placed.offset_beats * GRID).round();
        if !offset.is_finite()
            || offset < 0.0
            || offset >= f64::from(length)
            || (offset / GRID - placed.offset_beats).abs() > 1e-9
        {
            return Err(Failure::new(
                "chord-position",
                "chord offset must be inside the measure on a 1/64-beat grid",
                Some(index),
            ));
        }
        let Some(chord) = realize_accordion_chord(&placed.chord) else {
            return Err(Failure::new(
                "unsupported-chord",
                format!("cannot realize chord {}", placed.chord.display_text()),
                Some(index),
            ));
        };
        regions[index].push((offset as u32, chord));
    }
    Ok((regions, length_ticks))
}

/// The meter and measure length must suit the accompaniment pattern.
pub(super) fn check_meter(
    pattern: AccordionPattern,
    running_meter: &TimeSignature,
    length_ticks: &[u32],
    index: usize,
) -> Result<(), Failure> {
    let is_waltz = is_waltz_pattern(pattern);
    let is_two_four_pattern = is_two_four(pattern);
    let is_driving = is_driving_pattern(pattern);
    if is_driving && (running_meter.numerator != 4 || running_meter.denominator != 4) {
        return Err(Failure::new(
            "unsupported-meter",
            "driving accompaniment requires 4/4",
            Some(index),
        ));
    }
    if is_driving
        && (length_ticks[index] > 256
            || !length_ticks[index].is_multiple_of(32)
            || (index > 0 && index + 1 < length_ticks.len() && length_ticks[index] < 256))
    {
        return Err(Failure::new(
            "unsupported-rhythm",
            "driving accompaniment requires eighth-note-aligned first pickups, final bars and chord changes",
            Some(index),
        ));
    }
    if is_two_four_pattern && (running_meter.numerator != 2 || running_meter.denominator != 4) {
        return Err(Failure::new(
            "unsupported-meter",
            "fine bass and habanera accompaniment require 2/4",
            Some(index),
        ));
    }
    if is_two_four_pattern
        && (length_ticks[index] > 128
            || !length_ticks[index].is_multiple_of(16)
            || (index > 0 && index + 1 < length_ticks.len() && length_ticks[index] < 128))
    {
        return Err(Failure::new(
            "unsupported-rhythm",
            "2/4 accompaniment supports a short first pickup and short final bar on sixteenth-note boundaries",
            Some(index),
        ));
    }
    if is_waltz && (running_meter.numerator != 3 || running_meter.denominator != 4) {
        return Err(Failure::new(
            "unsupported-meter",
            "waltz accompaniment requires 3/4",
            Some(index),
        ));
    }
    if is_waltz
        && (length_ticks[index] > 3 * 64
            || !length_ticks[index].is_multiple_of(32)
            || (index > 0 && index + 1 < length_ticks.len() && length_ticks[index] < 3 * 64))
    {
        return Err(Failure::new(
            "unsupported-rhythm",
            "waltz accompaniment supports a short first pickup and short final bar on half-beat boundaries",
            Some(index),
        ));
    }
    Ok(())
}

/// Where in the pattern a short first measure starts.
pub(super) fn pickup_phase_tick(
    score: &Score,
    source_measure: &Measure,
    running_meter: &TimeSignature,
    pattern: AccordionPattern,
    length_ticks: &[u32],
    index: usize,
    has_waltz_pickup: bool,
) -> u32 {
    let is_waltz = is_waltz_pattern(pattern);
    let is_two_four_pattern = is_two_four(pattern);
    let is_driving = is_driving_pattern(pattern);
    let nine_eight = running_meter.numerator == 9 && running_meter.denominator == 8;
    // A fractional first pickup occupies the end of its nominal meter. Whole-beat
    // pickups retain the established measure-start phase for preset compatibility.
    if is_driving && index == 0 && length_ticks[index] < 256 {
        256 - length_ticks[index]
    } else if is_two_four_pattern && index == 0 && length_ticks[index] < 128 {
        128 - length_ticks[index]
    } else if nine_eight && index == 0 && length_ticks[index] < 9 * 32 {
        9 * 32 - length_ticks[index]
    } else if is_waltz && index == 0 && has_waltz_pickup {
        3 * 64 - length_ticks[index]
    } else if index == 0 && !length_ticks[index].is_multiple_of(64) {
        let meter = source_measure
            .time_sig
            .as_ref()
            .unwrap_or(&score.settings.time_signature);
        let meter_ticks =
            (f64::from(meter.numerator) * 4.0 / f64::from(meter.denominator) * GRID).round() as u32;
        meter_ticks.saturating_sub(length_ticks[index])
    } else {
        0
    }
}

/// The source measure's meter, key, tempo, barlines and breaks, holding `voice`.
pub(super) fn accompaniment_measure(
    score: &Score,
    source_measure: &Measure,
    voice: Vec<Note>,
) -> Measure {
    let mut measure = Measure::empty(
        source_measure
            .time_sig
            .as_ref()
            .map_or(score.settings.time_signature.numerator, |ts| ts.numerator),
        source_measure
            .time_sig
            .as_ref()
            .map_or(score.settings.time_signature.denominator, |ts| {
                ts.denominator
            }),
    );
    measure.number = source_measure.number;
    measure.time_sig = source_measure.time_sig.clone();
    measure.key_sig = source_measure.key_sig.clone();
    measure.tempo = source_measure.tempo;
    measure.tempo_ramp_to = source_measure.tempo_ramp_to;
    measure.barline_left = source_measure.barline_left.clone();
    measure.barline_right = source_measure.barline_right.clone();
    measure.volta = source_measure.volta.clone();
    measure.system_break = source_measure.system_break;
    measure.page_break = source_measure.page_break;
    measure.section_break = source_measure.section_break;
    measure.actual_length = source_measure.actual_length;
    measure.voices[0] = voice;
    measure
}

/// Both hands of the arrangement must stay inside their ranges.
pub(super) fn check_hand_ranges(part: &Part) -> Result<(), Failure> {
    for (staff_index, staff) in part.staves.iter().enumerate() {
        let (min_midi, max_midi) = if staff_index == 0 {
            GUIDED_RIGHT_HAND_RANGE
        } else {
            GUIDED_LEFT_HAND_RANGE
        };
        for (measure_index, measure) in staff.measures.iter().enumerate() {
            for note in &measure.voices[0] {
                if note
                    .pitches
                    .iter()
                    .any(|pitch| pitch.to_midi() < min_midi || pitch.to_midi() > max_midi)
                {
                    return Err(Failure::new(
                        "out-of-range",
                        format!("hand {staff_index} requires MIDI range {min_midi}..={max_midi}"),
                        Some(measure_index),
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn is_waltz_pattern(pattern: AccordionPattern) -> bool {
    matches!(
        pattern,
        AccordionPattern::WaltzBassChord | AccordionPattern::WaltzAlternatingBassChord
    )
}

fn is_two_four(pattern: AccordionPattern) -> bool {
    matches!(
        pattern,
        AccordionPattern::FineBassChord | AccordionPattern::Habanera
    )
}

fn is_driving_pattern(pattern: AccordionPattern) -> bool {
    matches!(
        pattern,
        AccordionPattern::DrivingBassChord | AccordionPattern::DrivingBassChordLight
    )
}
