//! Checking the request and laying out bars, accent groups and chord voicings.

use super::*;

/// A rejection code and the measure it applies to.
pub(super) type Rejection = (&'static str, Option<usize>);

/// The accompaniment pattern, accent groups and phrase endings of every measure.
pub(super) struct Sections {
    pub(super) patterns: Vec<ChordalPadPattern>,
    pub(super) groups_by_measure: Vec<Vec<u8>>,
    pub(super) phrase_ends: Vec<bool>,
}

/// Expand the sparse section overrides, rejecting overlapping or ill-formed ones.
pub(super) fn sections(
    score: &Score,
    reference: &Staff,
    options: &ChordalPadOptions,
    count: usize,
) -> Result<Sections, Rejection> {
    let mut patterns = vec![options.pattern; count];
    let mut previous_end = 0;
    for section in &options.pattern_sections {
        let start = section.start_measure;
        let end = section.end_measure_exclusive;
        if start >= end || end > count || start < previous_end {
            return Err(("pattern-section", Some(start)));
        }
        patterns[start..end].fill(section.pattern);
        previous_end = end;
    }
    let mut groups_by_measure = (0..count)
        .map(|measure| {
            let meter = reference.meter_at(measure, &score.settings.time_signature);
            default_meter_groups(meter.numerator, meter.denominator)
        })
        .collect::<Vec<_>>();
    previous_end = 0;
    for section in &options.meter_group_sections {
        let start = section.start_measure;
        let end = section.end_measure_exclusive;
        if start >= end || end > count || start < previous_end || section.groups.is_empty() {
            return Err(("meter-group-section", Some(start)));
        }
        for (measure, destination) in groups_by_measure
            .iter_mut()
            .enumerate()
            .take(end)
            .skip(start)
        {
            let meter = reference.meter_at(measure, &score.settings.time_signature);
            if section.groups.contains(&0)
                || section
                    .groups
                    .iter()
                    .map(|group| u16::from(*group))
                    .sum::<u16>()
                    != u16::from(meter.numerator)
            {
                return Err(("meter-group-section", Some(measure)));
            }
            *destination = section.groups.clone();
        }
        previous_end = end;
    }
    let mut phrase_ends = vec![false; count];
    let mut last_phrase = None;
    for &measure in &options.phrase_end_measures {
        if measure >= count || last_phrase == Some(measure) {
            return Err(("phrase-ending", Some(measure)));
        }
        phrase_ends[measure] = true;
        last_phrase = Some(measure);
    }
    Ok(Sections {
        patterns,
        groups_by_measure,
        phrase_ends,
    })
}

/// Playback length of every bar and the tick each bar starts at.
pub(super) fn bar_layout(score: &Score, count: usize) -> Result<(Vec<u32>, Vec<u32>), Rejection> {
    let mut bar_ticks = Vec::with_capacity(count);
    let mut bar_starts = Vec::with_capacity(count + 1);
    bar_starts.push(0u32);
    let mut total_beats = 0.0;
    for measure in 0..count {
        let beats = score.playback_measure_beats(measure);
        total_beats += beats;
        let Some(ticks) = tick(beats) else {
            return Err(("unsupported-rhythm", Some(measure)));
        };
        if ticks == 0 || total_beats > 8192.0 {
            return Err(("input-limit", Some(measure)));
        }
        let Some(end) = bar_starts.last().and_then(|start| start.checked_add(ticks)) else {
            return Err(("input-limit", Some(measure)));
        };
        bar_starts.push(end);
        bar_ticks.push(ticks);
    }
    Ok((bar_ticks, bar_starts))
}

/// Accent group boundaries of every bar, and where a marked phrase ending starts.
#[allow(clippy::type_complexity)]
pub(super) fn accent_groups(
    score: &Score,
    reference: &Staff,
    sections: &Sections,
    bar_ticks: &[u32],
) -> Result<(Vec<Vec<u32>>, Vec<Option<u32>>), Rejection> {
    let Sections {
        patterns,
        groups_by_measure,
        phrase_ends,
    } = sections;
    let count = bar_ticks.len();
    let mut group_starts = Vec::with_capacity(count);
    let mut phrase_starts = Vec::with_capacity(count);
    for measure in 0..count {
        let meter = reference.meter_at(measure, &score.settings.time_signature);
        let Some(unit) = tick(4.0 / f64::from(meter.denominator)) else {
            if patterns[measure] == ChordalPadPattern::MeterPulse || phrase_ends[measure] {
                return Err(("unsupported-meter-group", Some(measure)));
            }
            group_starts.push(vec![0, bar_ticks[measure]]);
            phrase_starts.push(None);
            continue;
        };
        let mut starts = vec![0u32];
        for &group in &groups_by_measure[measure] {
            let Some(end) = starts
                .last()
                .and_then(|start| start.checked_add(u32::from(group) * unit))
            else {
                return Err(("unsupported-meter-group", Some(measure)));
            };
            starts.push(end);
        }
        if starts.last().is_none_or(|end| *end < bar_ticks[measure]) {
            starts.push(bar_ticks[measure]);
        }
        let active = starts
            .iter()
            .copied()
            .filter(|start| *start < bar_ticks[measure])
            .collect::<Vec<_>>();
        phrase_starts.push(phrase_ends[measure].then(|| active[active.len().saturating_sub(2)]));
        group_starts.push(starts);
    }
    Ok((group_starts, phrase_starts))
}

/// The chord voicings by measure, in request order.
pub(super) struct Voicings {
    /// `(tick in the measure, pitches)` of the chords starting in each measure.
    pub(super) regions: Vec<Vec<(u32, Vec<u8>)>>,
    pub(super) resolved: Vec<ChordalPadResolvedVoicing>,
    /// `(measure, index in that measure)` of every resolved voicing.
    pub(super) slots: Vec<(usize, usize)>,
}

/// Place every chord on the bar layout and choose its pitches.
pub(super) fn voice_chords(
    options: &ChordalPadOptions,
    melody: Option<&[(f64, f64, i16)]>,
    bar_ticks: &[u32],
    bar_starts: &[u32],
) -> Result<Voicings, Rejection> {
    let count = bar_ticks.len();
    let mut regions = vec![Vec::<(u32, Vec<u8>)>::new(); count];
    let mut positions = Vec::with_capacity(options.chords.len());
    for placed in &options.chords {
        let measure = placed.measure_index;
        let Some(&bar_length) = bar_ticks.get(measure) else {
            return Err(("chord-position", Some(measure)));
        };
        let Some(position) = tick(placed.offset_beats) else {
            return Err(("chord-position", Some(measure)));
        };
        if position >= bar_length
            || positions
                .last()
                .is_some_and(|prior| *prior == bar_starts[measure] + position)
        {
            return Err(("chord-position", Some(measure)));
        }
        positions.push(bar_starts[measure] + position);
    }
    let mut previous_voicing: Option<Vec<u8>> = None;
    let mut resolved_voicings = Vec::with_capacity(options.chords.len());
    let mut region_slots = Vec::with_capacity(options.chords.len());
    for (index, placed) in options.chords.iter().enumerate() {
        let measure = placed.measure_index;
        let position = positions[index] - bar_starts[measure];
        let start = f64::from(positions[index]) / TICKS_PER_BEAT;
        let end = f64::from(
            positions
                .get(index + 1)
                .copied()
                .unwrap_or(bar_starts[count]),
        ) / TICKS_PER_BEAT;
        let ceiling = melody.and_then(|spans| {
            spans
                .iter()
                .filter(|(from, to, _)| *from < end - 1e-9 && *to > start + 1e-9)
                .map(|(_, _, pitch)| {
                    *pitch - i16::from(options.min_melody_gap_semitones.unwrap_or(0))
                })
                .min()
        });
        let Some(pitches) =
            pitches_for(&placed.chord, options, previous_voicing.as_deref(), ceiling)
        else {
            return Err(("unsupported-chord-or-range", Some(measure)));
        };
        previous_voicing = Some(pitches.clone());
        resolved_voicings.push(ChordalPadResolvedVoicing {
            measure_index: measure,
            offset_beats: placed.offset_beats,
            chord_midi: pitches.clone(),
            melody_ceiling_midi: ceiling,
        });
        region_slots.push((measure, regions[measure].len()));
        regions[measure].push((position, pitches));
    }
    if regions[0]
        .first()
        .is_none_or(|(position, _)| *position != 0)
    {
        return Err(("missing-initial-chord", Some(0)));
    }
    Ok(Voicings {
        regions,
        resolved: resolved_voicings,
        slots: region_slots,
    })
}
