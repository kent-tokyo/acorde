use super::*;

/// The voice being checked.
struct VoiceAt<'a> {
    score: &'a Score,
    pi: usize,
    si: usize,
    mi: usize,
    vi: usize,
    staff: &'a crate::Staff,
    voice: &'a [crate::Note],
}

/// Everything one part's staves, bars and notes must satisfy.
pub(super) fn validate_part(
    score: &Score,
    pi: usize,
    part: &crate::Part,
    errors: &mut Vec<ValidationError>,
    warnings: &mut Vec<ValidationWarning>,
    rehearsal_counts: &mut HashMap<String, usize>,
) {
    let range = instrument_range(part.midi_program);
    let is_percussion = part.midi_channel == 9;
    let mut part_has_notes = false;

    if part.staves.is_empty() {
        errors.push(ValidationError::PartWithoutStaves { part: pi });
        return;
    }

    if let Some(definition) = &part.instrument {
        validate_instrument_definition(pi, definition, errors);
    }
    validate_percussion_kit(pi, &part.percussion_instruments, errors);

    let expected_measure_count = part.staves[0].measures.len();

    for (si, staff) in part.staves.iter().enumerate() {
        if staff.measures.is_empty() {
            errors.push(ValidationError::StaffWithoutMeasures {
                part: pi,
                staff: si,
            });
            continue;
        }
        if staff.measures.len() != expected_measure_count {
            errors.push(ValidationError::MeasureCountMismatch {
                part: pi,
                staff: si,
                expected: expected_measure_count,
                found: staff.measures.len(),
            });
        }

        validate_staff_setup(pi, si, staff, errors);

        let mut current_ts = score.settings.time_signature.clone();
        let mut volta_numbers_seen: Vec<u8> = Vec::new();

        for (mi, measure) in staff.measures.iter().enumerate() {
            if let Some(change) = &measure.tablature_change {
                validate_tablature_change(pi, si, mi, staff.tablature.as_ref(), change, errors);
            }
            if let Some(ts) = &measure.time_sig {
                current_ts = ts.clone();
            }
            if !valid_time_signature(&current_ts) {
                errors.push(ValidationError::InvalidTimeSignature {
                    part: pi,
                    staff: si,
                    measure: mi,
                    numerator: current_ts.numerator,
                    denominator: current_ts.denominator,
                });
                continue;
            }
            if measure.multi_rest_count.is_some() {
                continue;
            }

            // Rehearsal mark deduplication
            if let Some(ref mark) = measure.rehearsal {
                let entry = rehearsal_counts.entry(mark.clone()).or_insert(0);
                *entry += 1;
            }

            // Volta overlap detection
            if let Some(ref volta) = measure.volta {
                if volta_numbers_seen.contains(&volta.number) {
                    warnings.push(ValidationWarning::OverlappingVolta {
                        part: pi,
                        staff: si,
                    });
                } else {
                    volta_numbers_seen.push(volta.number);
                }
            }

            validate_measure_repeat(pi, si, mi, staff, measure, errors, warnings);
            if let Some(length) = measure.actual_length
                && length.beats().is_none()
            {
                errors.push(ValidationError::InvalidMeasureLength {
                    part: pi,
                    staff: si,
                    measure: mi,
                    numerator: length.numerator,
                    denominator: length.denominator,
                });
            }
            let expected = measure
                .actual_length
                .and_then(|length| length.beats())
                .unwrap_or_else(|| current_ts.total_beats());
            let mut previous_clef_offset = 0.0;
            for (index, change) in measure.mid_clefs.iter().enumerate() {
                match change.offset.beats() {
                    Some(offset)
                        if offset > previous_clef_offset + 1e-9 && offset < expected - 1e-9 =>
                    {
                        previous_clef_offset = offset;
                    }
                    _ => errors.push(ValidationError::InvalidMidMeasureClef {
                        part: pi,
                        staff: si,
                        measure: mi,
                        index,
                    }),
                }
            }
            for (vi, voice) in measure.voices.iter().enumerate() {
                if voice.is_empty() {
                    continue;
                }
                let non_rest_count: usize = voice.iter().filter(|n| !n.is_rest).count();
                if non_rest_count > 0 {
                    part_has_notes = true;
                }
                let total = crate::voice_duration_beats(voice, expected);
                if total > expected + 0.02 {
                    errors.push(ValidationError::BeatCount {
                        part: pi,
                        staff: si,
                        measure: mi,
                        voice: vi,
                        expected_beats: expected,
                        found_beats: total,
                    });
                } else if total < expected - 0.02 && non_rest_count > 0 {
                    warnings.push(ValidationWarning::IncompleteBar {
                        part: pi,
                        staff: si,
                        measure: mi,
                        expected_beats: expected,
                        actual_beats: total,
                    });
                }

                let at = VoiceAt {
                    score,
                    pi,
                    si,
                    mi,
                    vi,
                    staff,
                    voice,
                };
                validate_notes(&at, errors);
                if !is_percussion {
                    validate_playable_range(&at, range, errors, warnings);
                }
            }
        }
    }

    if !part_has_notes {
        warnings.push(ValidationWarning::EmptyPart { part: pi });
    }
}

/// Staff presentation and tablature settings.
fn validate_staff_setup(
    pi: usize,
    si: usize,
    staff: &crate::Staff,
    errors: &mut Vec<ValidationError>,
) {
    if !(1..=64).contains(&staff.presentation.lines) {
        errors.push(ValidationError::InvalidStaffPresentation {
            part: pi,
            staff: si,
            reason: StaffPresentationValidationReason::InvalidLineCount {
                lines: staff.presentation.lines,
            },
        });
    }
    if !staff.presentation.line_distance.is_finite()
        || !(0.1..=16.0).contains(&staff.presentation.line_distance)
    {
        errors.push(ValidationError::InvalidStaffPresentation {
            part: pi,
            staff: si,
            reason: StaffPresentationValidationReason::InvalidLineDistance {
                line_distance: staff.presentation.line_distance,
            },
        });
    }
    if staff.presentation.kind == StaffKind::Tablature && staff.tablature.is_none() {
        errors.push(ValidationError::InvalidStaffPresentation {
            part: pi,
            staff: si,
            reason: StaffPresentationValidationReason::TablatureWithoutConfig,
        });
    }

    if let Some(tab) = &staff.tablature {
        if !(1..=64).contains(&tab.lines) {
            errors.push(ValidationError::InvalidTablature {
                part: pi,
                staff: si,
                reason: TablatureValidationReason::InvalidLineCount { lines: tab.lines },
            });
        } else if tab.tuning_midi.len() > usize::from(tab.lines) {
            errors.push(ValidationError::InvalidTablature {
                part: pi,
                staff: si,
                reason: TablatureValidationReason::TooManyTunings {
                    tuning_count: tab.tuning_midi.len(),
                    lines: tab.lines,
                },
            });
        }
        for (index, &midi) in tab.tuning_midi.iter().enumerate() {
            if !(0..=127).contains(&midi) {
                errors.push(ValidationError::InvalidTablature {
                    part: pi,
                    staff: si,
                    reason: TablatureValidationReason::TuningOutOfMidiRange { index, midi },
                });
            }
        }
    }
}

fn validate_tablature_change(
    pi: usize,
    si: usize,
    mi: usize,
    base: Option<&crate::TablatureConfig>,
    change: &crate::TablatureConfig,
    errors: &mut Vec<ValidationError>,
) {
    match base {
        None => errors.push(ValidationError::InvalidTablature {
            part: pi,
            staff: si,
            reason: TablatureValidationReason::ChangeWithoutBase { measure: mi },
        }),
        Some(base) if base.lines != change.lines => {
            errors.push(ValidationError::InvalidTablature {
                part: pi,
                staff: si,
                reason: TablatureValidationReason::ChangeLineCountMismatch {
                    measure: mi,
                    base_lines: base.lines,
                    changed_lines: change.lines,
                },
            });
        }
        Some(_) => {}
    }
    if !(1..=64).contains(&change.lines) {
        errors.push(ValidationError::InvalidTablature {
            part: pi,
            staff: si,
            reason: TablatureValidationReason::InvalidLineCount {
                lines: change.lines,
            },
        });
    } else if change.tuning_midi.len() > usize::from(change.lines) {
        errors.push(ValidationError::InvalidTablature {
            part: pi,
            staff: si,
            reason: TablatureValidationReason::TooManyTunings {
                tuning_count: change.tuning_midi.len(),
                lines: change.lines,
            },
        });
    }
    for (index, &midi) in change.tuning_midi.iter().enumerate() {
        if !(0..=127).contains(&midi) {
            errors.push(ValidationError::InvalidTablature {
                part: pi,
                staff: si,
                reason: TablatureValidationReason::TuningOutOfMidiRange { index, midi },
            });
        }
    }
}

fn validate_measure_repeat(
    pi: usize,
    si: usize,
    mi: usize,
    staff: &crate::Staff,
    measure: &crate::Measure,
    errors: &mut Vec<ValidationError>,
    warnings: &mut Vec<ValidationWarning>,
) {
    if let Some(count) = measure.measure_repeat {
        let source = mi.checked_sub(usize::from(count));
        match source.filter(|_| (1..=4).contains(&count)) {
            None => errors.push(ValidationError::InvalidMeasureRepeat {
                part: pi,
                staff: si,
                measure: mi,
                count,
            }),
            Some(source) => {
                if !measure.same_sounding_content(&staff.measures[source]) {
                    warnings.push(ValidationWarning::MeasureRepeatContentDiffers {
                        part: pi,
                        staff: si,
                        measure: mi,
                        source,
                    });
                }
            }
        }
    }
}

fn validate_notes(at: &VoiceAt<'_>, errors: &mut Vec<ValidationError>) {
    let &VoiceAt {
        score,
        pi,
        si,
        mi,
        vi,
        voice,
        ..
    } = at;
    for (ni, note) in voice.iter().enumerate() {
        let mut previous_verse = 1u8;
        for entry in &note.additional_lyrics {
            if entry.verse <= previous_verse || entry.verse > crate::VerseLyric::MAX_VERSE {
                errors.push(ValidationError::InvalidLyricVerse {
                    part: pi,
                    staff: si,
                    measure: mi,
                    voice: vi,
                    note: ni,
                    verse: entry.verse,
                });
            }
            previous_verse = previous_verse.max(entry.verse);
        }
        if note.is_rest || note.is_grace {
            continue;
        }
        if let Some(chord) = &note.chord_symbol
            && let Some(end) = &chord.range_end
            && !note_exists(score, end)
        {
            errors.push(ValidationError::InvalidHarmonyRange {
                part: pi,
                staff: si,
                measure: mi,
                voice: vi,
                note: ni,
                end: end.clone(),
            });
        }
        for (pitch_index, pitch) in note.pitches.iter().enumerate() {
            if !(-99..=99).contains(&pitch.microtone_cents) {
                errors.push(ValidationError::MicrotoneOutOfRange {
                    part: pi,
                    staff: si,
                    measure: mi,
                    voice: vi,
                    note: ni,
                    pitch: pitch_index,
                    microtone_cents: pitch.microtone_cents,
                });
            }
        }
        if !note.guitar_bend_curve.is_empty()
            && let Some(reason) = guitar_bend_curve_problem(note)
        {
            errors.push(ValidationError::InvalidGuitarBendCurve {
                part: pi,
                staff: si,
                measure: mi,
                voice: vi,
                note: ni,
                reason,
            });
        }
    }
}

fn guitar_bend_curve_problem(note: &crate::Note) -> Option<GuitarBendCurveValidationReason> {
    if note.guitar_bend_curve.len() > 32 {
        Some(GuitarBendCurveValidationReason::TooManyPoints {
            count: note.guitar_bend_curve.len(),
        })
    } else if note.guitar_technique != Some(GuitarTechnique::Bend) {
        Some(GuitarBendCurveValidationReason::RequiresBendTechnique)
    } else if note
        .guitar_bend_curve
        .first()
        .map(|point| point.position_per_mille)
        != Some(0)
    {
        Some(GuitarBendCurveValidationReason::RequiresStartAtZero)
    } else if note
        .guitar_bend_curve
        .last()
        .map(|point| point.position_per_mille)
        != Some(1000)
    {
        Some(GuitarBendCurveValidationReason::RequiresEndAtFullDuration)
    } else if note
        .guitar_bend_curve
        .windows(2)
        .any(|points| points[0].position_per_mille >= points[1].position_per_mille)
    {
        Some(GuitarBendCurveValidationReason::PositionsNotStrictlyIncreasing)
    } else {
        None
    }
}

/// Tab strings that exist and pitches the instrument can sound.
fn validate_playable_range(
    at: &VoiceAt<'_>,
    range: (u8, u8),
    errors: &mut Vec<ValidationError>,
    warnings: &mut Vec<ValidationWarning>,
) {
    let &VoiceAt {
        pi,
        si,
        mi,
        vi,
        staff,
        voice,
        ..
    } = at;
    let transpose = staff.transpose_semitones;
    for (ni, note) in voice.iter().enumerate() {
        if note.is_rest || note.is_grace {
            continue;
        }
        if let Some(tab) = &staff.tablature {
            let positions = note.tab_position.iter().chain(note.tab_positions.iter());
            for position in positions {
                if position.string == 0 || position.string > tab.lines {
                    errors.push(ValidationError::TabPositionOutOfRange {
                        part: pi,
                        staff: si,
                        measure: mi,
                        voice: vi,
                        note: ni,
                        string: position.string,
                        lines: tab.lines,
                    });
                }
            }
        }
        for pitch in &note.pitches {
            let midi = (pitch.to_midi() + transpose as i16).clamp(0, 127) as u8;
            if midi < range.0 || midi > range.1 {
                warnings.push(ValidationWarning::OutOfRange {
                    part_index: pi,
                    staff_index: si,
                    measure_index: mi,
                    note_index: ni,
                    pitch_midi: midi,
                    instrument_range: range,
                });
            }
        }
    }
}
