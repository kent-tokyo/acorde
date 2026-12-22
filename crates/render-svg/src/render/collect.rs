use super::*;

pub(super) fn collect_harp_pedal_diagrams(score: &Score) -> Vec<crate::HarpPedalDiagramMetadata> {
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

pub(super) fn collect_score_texts(score: &Score) -> Vec<ScoreTextMetadata> {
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

pub(super) fn collect_tablature_staves(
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

pub(super) fn collect_tablature_changes(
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

pub(super) fn collect_tablature_technique_connections(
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

pub(super) fn append_tab_technique_connections(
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

pub(super) fn note_addr((part, staff, measure, voice, note): NoteKey) -> acorde_core::NoteAddr {
    acorde_core::NoteAddr {
        part,
        staff,
        measure,
        voice,
        note,
    }
}

pub(super) fn collect_note_semantics(score: &Score) -> Vec<NoteSemanticMetadata> {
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

pub(super) fn articulation_metadata_name(articulation: &acorde_core::Articulation) -> String {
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

pub(super) fn collect_harmony_ranges(score: &Score) -> Vec<HarmonyRangeMetadata> {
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

pub(super) fn collect_tablature_positions(score: &Score) -> Vec<crate::TablaturePositionMetadata> {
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

pub(super) fn collect_text_annotations(score: &Score) -> Vec<TextAnnotation> {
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
