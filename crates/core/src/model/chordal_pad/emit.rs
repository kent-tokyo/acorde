//! Writing the chord staff, bar by bar.

use super::plan::{Rejection, Sections};
use super::*;

/// Build the chord staff, recording every sounding note in `generated_notes`.
#[allow(clippy::too_many_arguments)]
pub(super) fn chord_staff(
    score: &Score,
    reference: &Staff,
    options: &ChordalPadOptions,
    sections: &Sections,
    regions: &[Vec<(u32, Vec<u8>)>],
    bar_ticks: &[u32],
    group_starts: &[Vec<u32>],
    phrase_starts: &[Option<u32>],
    generated_notes: &mut Vec<NoteAddr>,
) -> Result<Staff, Rejection> {
    let Sections {
        patterns,
        groups_by_measure,
        ..
    } = sections;
    let count = bar_ticks.len();
    let mut staff = Staff::new(if options.center_midi < 60 {
        Clef::Bass
    } else {
        Clef::Treble
    });
    let mut current = None;
    let added_part = score.parts.len();
    let mut generated_events = 0usize;
    for measure in 0..count {
        let pattern = patterns[measure];
        let Some(source_bar) = reference.measures.get(measure) else {
            return Err(("unsupported-source", Some(measure)));
        };
        let mut local = regions[measure].clone();
        if local.first().is_none_or(|(position, _)| *position != 0) {
            let Some(held) = current.clone() else {
                return Err(("missing-initial-chord", Some(measure)));
            };
            local.insert(0, (0, held));
        }
        let mut voice = Vec::new();
        for (index, (position, pitches)) in local.iter().enumerate() {
            let end = local
                .get(index + 1)
                .map_or(bar_ticks[measure], |(next, _)| *next);
            let mut cursor = *position;
            let mut step = 0usize;
            while cursor < end {
                let phrase = phrase_starts[measure].is_some_and(|start| cursor >= start);
                let effective = if phrase {
                    ChordalPadPattern::Held
                } else {
                    pattern
                };
                let boundary = phrase_starts[measure]
                    .filter(|start| cursor < *start)
                    .map_or(end, |start| end.min(start));
                let remaining = boundary - cursor;
                let (span, meter_sound, meter_accent) =
                    if effective == ChordalPadPattern::MeterPulse {
                        let starts = &group_starts[measure];
                        let group = starts.partition_point(|start| *start <= cursor) - 1;
                        let group_start = starts[group];
                        let group_end = starts[group + 1].min(bar_ticks[measure]);
                        let middle = group_start + (group_end - group_start) / 2;
                        let (sound, limit) = if cursor < middle {
                            (true, middle)
                        } else if cursor == *position || cursor == group_start {
                            (true, group_end)
                        } else {
                            (false, group_end)
                        };
                        let accent = sound
                            && cursor == group_start
                            && (group == 0
                                || groups_by_measure[measure].len()
                                    < usize::from(
                                        reference
                                            .meter_at(measure, &score.settings.time_signature)
                                            .numerator,
                                    ));
                        (remaining.min(limit - cursor), sound, accent)
                    } else {
                        let span = match effective {
                            ChordalPadPattern::Held => remaining,
                            ChordalPadPattern::QuarterPulse => remaining.min(32),
                            ChordalPadPattern::OffbeatPulse | ChordalPadPattern::ArpeggioUpDown => {
                                remaining.min(16)
                            }
                            ChordalPadPattern::MeterPulse => remaining,
                        };
                        (span, false, false)
                    };
                let before = voice.len();
                let emitted = match effective {
                    ChordalPadPattern::Held | ChordalPadPattern::QuarterPulse => {
                        emit_span(pitches, span, &mut voice)
                    }
                    ChordalPadPattern::OffbeatPulse | ChordalPadPattern::ArpeggioUpDown => {
                        if effective == ChordalPadPattern::OffbeatPulse {
                            if step.is_multiple_of(2) && (step > 0 || remaining > 16) {
                                emit_rest(span, &mut voice)
                            } else {
                                emit_span(pitches, span, &mut voice)
                            }
                        } else {
                            let Some(&pitch) = pitches.get(arpeggio_index(step, pitches.len()))
                            else {
                                return Err(("unsupported-chord-or-range", Some(measure)));
                            };
                            emit_span(&[pitch], span, &mut voice)
                        }
                    }
                    ChordalPadPattern::MeterPulse => {
                        if meter_sound {
                            emit_span(pitches, span, &mut voice)
                        } else {
                            emit_rest(span, &mut voice)
                        }
                    }
                };
                if !emitted {
                    return Err(("unsupported-rhythm", Some(measure)));
                }
                if (meter_accent || phrase_starts[measure] == Some(cursor))
                    && let Some(note) = voice.get_mut(before)
                    && !note.is_rest
                {
                    note.articulations.push(Articulation::Accent);
                }
                if generated_events.saturating_add(voice.len()) > MAX_GENERATED_NOTES {
                    return Err(("generated-note-limit", Some(measure)));
                }
                cursor += span;
                step += 1;
            }
            current = Some(pitches.clone());
        }
        for (note, event) in voice.iter().enumerate() {
            if !event.is_rest {
                generated_notes.push(NoteAddr {
                    part: added_part,
                    staff: 0,
                    measure,
                    voice: 0,
                    note,
                });
            }
        }
        generated_events += voice.len();
        let meter = reference.meter_at(measure, &score.settings.time_signature);
        let mut bar = Measure::empty(meter.numerator, meter.denominator);
        bar.number = source_bar.number;
        bar.time_sig = source_bar.time_sig.clone();
        bar.time_sig_hidden = source_bar.time_sig_hidden;
        bar.time_symbol = source_bar.time_symbol;
        bar.key_sig = source_bar.key_sig.clone();
        bar.barline_left = source_bar.barline_left.clone();
        bar.barline_right = source_bar.barline_right.clone();
        bar.volta = source_bar.volta.clone();
        let beats = f64::from(bar_ticks[measure]) / TICKS_PER_BEAT;
        if (beats - meter.total_beats()).abs() > 1e-9 {
            bar.actual_length = MeasureLength::from_beats(beats);
        }
        bar.voices[0] = voice;
        staff.measures.push(bar);
    }
    Ok(staff)
}
