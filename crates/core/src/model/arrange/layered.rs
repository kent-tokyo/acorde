//! Layered accordion arrangement: melody, harmony voices and bass.
use super::*;

pub(super) fn layered_error(
    options: LayeredAccordionOptions,
    code: &str,
    message: impl Into<String>,
    measure_index: Option<usize>,
) -> LayeredAccordionResult {
    LayeredAccordionResult {
        score: None,
        resolved_options: options,
        resolved_chords: Vec::new(),
        diagnostics: vec![GuidedArrangeDiagnostic {
            code: code.to_string(),
            message: message.into(),
            measure_index,
        }],
        source_notes: Vec::new(),
        generated_notes: Vec::new(),
        notated_swing: false,
        contract_version: 1,
    }
}

pub(super) fn chord_pitch_name(midi: u8) -> &'static str {
    [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ][(midi % 12) as usize]
}

pub(super) fn resolve_layered_chords(
    chords: &mut [PositionedAccordionChord],
    inversion: Option<AccordionInversion>,
) -> Result<(), (usize, String)> {
    let mut previous_bass: Option<u8> = None;
    chords.sort_by(|a, b| {
        (a.measure_index, a.offset_beats)
            .partial_cmp(&(b.measure_index, b.offset_beats))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for placed in chords {
        let Some(realized) = realize_accordion_chord(&placed.chord) else {
            return Err((
                placed.measure_index,
                format!("cannot realize chord {}", placed.chord.display_text()),
            ));
        };
        if let Some(policy) = inversion {
            let index = match policy {
                AccordionInversion::Root => 0,
                AccordionInversion::First => 1,
                AccordionInversion::Second => 2,
                AccordionInversion::Third => 3,
                AccordionInversion::Nearby => realized
                    .chord_midi
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, midi)| {
                        previous_bass.map_or(0, |previous| {
                            (i16::from(**midi % 12 + 36) - i16::from(previous)).abs()
                        })
                    })
                    .map_or(0, |(index, _)| index),
            };
            let Some(&tone) = realized.chord_midi.get(index) else {
                return Err((
                    placed.measure_index,
                    "requested inversion has no chord tone".to_string(),
                ));
            };
            placed.chord.bass = Some(chord_pitch_name(tone).to_string());
            previous_bass = Some(36 + tone % 12);
        } else {
            previous_bass = Some(realized.bass_midi);
        }
    }
    Ok(())
}

pub(in crate::model) fn chord_at_note(
    chords: &[PositionedAccordionChord],
    measure_index: usize,
    offset_beats: f64,
) -> Option<&ChordSymbol> {
    chords
        .iter()
        .rfind(|placed| {
            placed.measure_index < measure_index
                || (placed.measure_index == measure_index
                    && placed.offset_beats <= offset_beats + 1e-9)
        })
        .map(|placed| &placed.chord)
}

pub(super) fn harmony_voice_pitch(
    source_midi: i16,
    chord: &ChordSymbol,
    voice: AccordionMelodicVoice,
) -> Option<i16> {
    if voice == AccordionMelodicVoice::OctaveBelow {
        return Some(source_midi - 12);
    }
    let realized = realize_accordion_chord(chord)?;
    let allowed: &[i16] = match voice {
        AccordionMelodicVoice::ThirdBelow => &[3, 4],
        AccordionMelodicVoice::SixthBelow => &[8, 9],
        _ => return None,
    };
    (GUIDED_RIGHT_HAND_RANGE.0..=GUIDED_RIGHT_HAND_RANGE.1)
        .rev()
        .filter(|candidate| {
            allowed.contains(&(source_midi - candidate))
                && realized
                    .chord_midi
                    .iter()
                    .any(|tone| i16::from(*tone % 12) == candidate.rem_euclid(12))
        })
        .max()
}

/// Add one right-hand harmony voice according to the written-measure schedule.
/// A rest fills measures without harmony so the second voice stays aligned.
pub(in crate::model) fn add_scheduled_melodic_voice(
    output: &mut Score,
    chords: &[PositionedAccordionChord],
    voices: &[AccordionMelodicVoice],
    generated_notes: &mut Vec<NoteAddr>,
) -> Result<(), (usize, &'static str, &'static str)> {
    if voices
        .iter()
        .all(|voice| *voice == AccordionMelodicVoice::Unchanged)
    {
        return Ok(());
    }
    for (measure_index, measure) in output.parts[0].staves[0].measures.iter_mut().enumerate() {
        let selected = voices[measure_index];
        let mut offset = 0.0;
        let mut voice = Vec::new();
        for source_note in &measure.voices[0] {
            let mut added = if source_note.is_rest || selected == AccordionMelodicVoice::Unchanged {
                Note::rest(source_note.duration.clone())
            } else {
                Note::new(source_note.pitches[0].clone(), source_note.duration.clone())
            };
            added.dot_count = source_note.dot_count;
            added.tuplet = source_note.tuplet.clone();
            added.tuplet_boundary = source_note.tuplet_boundary;
            added.beam = source_note.beam;
            added.articulations = source_note.articulations.clone();
            added.dynamic = source_note.dynamic;
            added.is_grace = source_note.is_grace;
            added.grace_slash = source_note.grace_slash;
            added.is_cue = source_note.is_cue;
            if selected == AccordionMelodicVoice::OctaveBelow && !source_note.is_rest {
                added.tie_start = source_note.tie_start;
                added.tie_end = source_note.tie_end;
            }
            if !added.is_rest {
                let Some(chord) = chord_at_note(chords, measure_index, offset) else {
                    return Err((
                        measure_index,
                        "missing-chords",
                        "no chord covers a melody note",
                    ));
                };
                let Some(target) =
                    harmony_voice_pitch(source_note.pitches[0].to_midi(), chord, selected)
                else {
                    return Err((
                        measure_index,
                        "incompatible-harmony",
                        "no chord tone fits the requested melodic interval",
                    ));
                };
                if !(GUIDED_RIGHT_HAND_RANGE.0..=GUIDED_RIGHT_HAND_RANGE.1).contains(&target) {
                    return Err((
                        measure_index,
                        "out-of-range",
                        "added melodic voice exceeds the right-hand range",
                    ));
                }
                added.pitches[0] = Pitch::from_midi(target as u8, false);
                generated_notes.push(NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: measure_index,
                    voice: 1,
                    note: voice.len(),
                });
            }
            offset += source_note.beats();
            voice.push(added);
        }
        measure.voices[1] = voice;
    }
    Ok(())
}

/// Compose explicit harmony, accompaniment and an optional added melodic voice.
/// Each layer is opt-in; the original melody staff is copied unchanged. A fixed 2:1 swing
/// policy is encoded as quarter-plus-eighth triplets in the accompaniment only.
pub fn arrange_with_layers(
    score: &Score,
    options: LayeredAccordionOptions,
) -> LayeredAccordionResult {
    arrange_with_layer_sequence(score, options, None)
}

/// Internal per-written-measure choices. The score is never sliced or renumbered.
#[derive(Clone, Copy)]
pub(in crate::model) struct AccordionMeasureLayers {
    pub accompaniment: Option<AccordionPattern>,
    pub melodic_voice: AccordionMelodicVoice,
}

pub(in crate::model) fn arrange_with_layer_sequence(
    score: &Score,
    options: LayeredAccordionOptions,
    sequence: Option<&[AccordionMeasureLayers]>,
) -> LayeredAccordionResult {
    let measure_count = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map_or(0, |staff| staff.measures.len());
    if sequence.is_some_and(|sequence| sequence.len() != measure_count) {
        return layered_error(
            options,
            "invalid-plan",
            "layer count must match the score",
            None,
        );
    }
    let layers_at = |index: usize| {
        sequence.map_or(
            AccordionMeasureLayers {
                accompaniment: options.accompaniment,
                melodic_voice: options.melodic_voice,
            },
            |sequence| sequence[index],
        )
    };
    let mut resolved_chords = options
        .alternative_chords
        .clone()
        .unwrap_or_else(|| options.chords.clone());
    if resolved_chords.is_empty() {
        return layered_error(
            options,
            "missing-chords",
            "supply an explicit chord progression",
            None,
        );
    }
    if let Err((measure, message)) = resolve_layered_chords(&mut resolved_chords, options.inversion)
    {
        return layered_error(options, "unsupported-chord", message, Some(measure));
    }
    let notated_swing = options.swing == AccordionSwingPolicy::NotatedAccompanimentTwoToOne;
    if notated_swing && options.accompaniment.is_none() {
        return layered_error(
            options,
            "unsupported-swing",
            "notated swing needs an accompaniment layer",
            None,
        );
    }
    if notated_swing
        && matches!(
            options.accompaniment,
            Some(
                AccordionPattern::FineBassChord
                    | AccordionPattern::Habanera
                    | AccordionPattern::DrivingBassChord
                    | AccordionPattern::DrivingBassChordLight
            )
        )
    {
        return layered_error(
            options,
            "unsupported-swing",
            "selected accompaniment requires straight notation",
            None,
        );
    }
    let pattern = if notated_swing {
        AccordionPattern::SwingAccompaniment
    } else {
        options
            .accompaniment
            .unwrap_or(AccordionPattern::HeldBassChord)
    };
    let patterns: Vec<_> = (0..measure_count)
        .map(|index| {
            if sequence.is_some() {
                layers_at(index)
                    .accompaniment
                    .unwrap_or(AccordionPattern::HeldBassChord)
            } else {
                pattern
            }
        })
        .collect();
    if options.bass_mode == AccordionBassMode::StandardBass {
        let unsupported = resolved_chords
            .iter()
            .find(|placed| !preset_chord_supported(&placed.chord, AccordionBassMode::StandardBass))
            .map(|placed| placed.measure_index)
            .or_else(|| {
                patterns.iter().position(|pattern| {
                    matches!(
                        pattern,
                        AccordionPattern::Arpeggio
                            | AccordionPattern::RisingArpeggio
                            | AccordionPattern::AlbertiBass
                            | AccordionPattern::WalkingBass
                    )
                })
            });
        if let Some(index) = unsupported {
            return layered_error(
                options,
                "unsupported-standard-bass",
                "the default standard-bass model does not provide this chord or melodic bass pattern; use an explicit instrument profile or a different arrangement",
                Some(index),
            );
        }
    }
    if options.bass_mode == AccordionBassMode::StandardBass {
        let mut tempo = score.settings.tempo_bpm;
        for (index, measure) in score
            .parts
            .first()
            .and_then(|p| p.staves.first())
            .into_iter()
            .flat_map(|s| &s.measures)
            .enumerate()
        {
            tempo = measure.tempo.unwrap_or(tempo);
            if matches!(
                patterns[index],
                AccordionPattern::DrivingBassChord | AccordionPattern::DrivingBassChordLight
            ) && (tempo > 200 || measure.tempo_ramp_to.is_some_and(|target| target > 200))
            {
                return layered_error(
                    options,
                    "unsupported-standard-bass-rate",
                    "standard bass requires at least 150 ms between pattern attacks at the score tempo",
                    Some(index),
                );
            }
            tempo = measure.tempo_ramp_to.unwrap_or(tempo);
        }
    }
    let base = arrange_with_explicit_chords_sequence(
        score,
        GuidedAccordionOptions {
            pattern,
            chords: resolved_chords.clone(),
        },
        Some(&patterns),
    );
    let Some(mut output) = base.score else {
        return LayeredAccordionResult {
            score: None,
            resolved_options: options,
            resolved_chords,
            diagnostics: base.diagnostics,
            source_notes: Vec::new(),
            generated_notes: Vec::new(),
            notated_swing,
            contract_version: 1,
        };
    };
    let voicing = if options.bass_mode == AccordionBassMode::StandardBass {
        voice_standard_bass(&mut output.parts[0].staves[1], &resolved_chords)
    } else {
        Vec::new()
    };
    let mut generated_notes = base.generated_notes;
    for (index, measure) in output.parts[0].staves[1].measures.iter_mut().enumerate() {
        if layers_at(index).accompaniment.is_none() {
            measure.voices[0].clear();
        }
    }
    generated_notes.retain(|address| layers_at(address.measure).accompaniment.is_some());
    for (measure_index, measure) in output.parts[0].staves[0].measures.iter_mut().enumerate() {
        let melodic_voice = layers_at(measure_index).melodic_voice;
        if melodic_voice == AccordionMelodicVoice::Unchanged {
            continue;
        }
        let mut offset = 0.0;
        let mut voice = Vec::new();
        for source_note in &measure.voices[0] {
            let mut added = if source_note.is_rest {
                Note::rest(source_note.duration.clone())
            } else {
                Note::new(source_note.pitches[0].clone(), source_note.duration.clone())
            };
            added.dot_count = source_note.dot_count;
            added.tuplet = source_note.tuplet.clone();
            added.tuplet_boundary = source_note.tuplet_boundary;
            added.tuplet_display = source_note.tuplet_display.clone();
            added.beam = source_note.beam;
            added.articulations = source_note.articulations.clone();
            added.hidden_articulations = source_note.hidden_articulations.clone();
            added.dynamic = source_note.dynamic;
            added.dynamic_above = source_note.dynamic_above;
            added.is_grace = source_note.is_grace;
            added.grace_slash = source_note.grace_slash;
            added.is_cue = source_note.is_cue;
            if melodic_voice == AccordionMelodicVoice::OctaveBelow {
                added.tie_start = source_note.pitch_tie_start(0);
                added.tie_end = source_note.pitch_tie_end(0);
            }
            if !source_note.is_rest {
                let Some(chord) = chord_at_note(&resolved_chords, measure_index, offset) else {
                    return layered_error(
                        options,
                        "missing-chords",
                        "no chord covers a melody note",
                        Some(measure_index),
                    );
                };
                let source_midi = source_note.pitches[0].to_midi();
                let Some(target) = harmony_voice_pitch(source_midi, chord, melodic_voice) else {
                    return layered_error(
                        options,
                        "incompatible-harmony",
                        "no chord tone fits the requested melodic interval",
                        Some(measure_index),
                    );
                };
                if !(GUIDED_RIGHT_HAND_RANGE.0..=GUIDED_RIGHT_HAND_RANGE.1).contains(&target) {
                    return layered_error(
                        options,
                        "out-of-range",
                        "added melodic voice exceeds the right-hand range",
                        Some(measure_index),
                    );
                }
                added.pitches[0] = Pitch::from_midi(target as u8, false);
                generated_notes.push(NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: measure_index,
                    voice: 1,
                    note: voice.len(),
                });
            }
            offset += source_note.beats();
            voice.push(added);
        }
        measure.voices[1] = voice;
    }
    let validation = crate::model::validate::validate(&output);
    if !validation.is_valid() {
        return layered_error(
            options,
            "invalid-output",
            format!(
                "layered score validation failed: {:?}",
                validation.errors[0]
            ),
            None,
        );
    }
    LayeredAccordionResult {
        score: Some(output),
        resolved_options: options,
        resolved_chords,
        diagnostics: voicing,
        source_notes: base.source_notes,
        generated_notes,
        notated_swing,
        contract_version: 1,
    }
}
