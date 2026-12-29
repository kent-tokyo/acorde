use super::*;

pub(super) fn validate_inputs(
    score: &Score,
    layout: &LayoutResult,
    staff_refs: &[(usize, usize)],
) -> Result<(), RenderError> {
    validate_score_content(score)?;
    validate_measure_text_constraints(score)?;
    validate_layout_references(score, layout, staff_refs)
}

pub(super) fn validate_score_content(score: &Score) -> Result<(), RenderError> {
    validate_score_text(&score.metadata.title)?;
    for styled in &score.texts {
        validate_score_text(&styled.text)?;
        if styled.enclosure.as_deref().is_some_and(|v| v != "none") {
            return Err(RenderError::InvalidOptions {
                reason: "score-level text enclosures are not yet supported".into(),
            });
        }
    }
    for part in &score.parts {
        validate_score_text(&part.name)?;
        validate_score_text(&part.short_name)?;
        for staff in &part.staves {
            for measure in &staff.measures {
                for direction in &measure.timed_dynamics {
                    if !direction.position_beats.is_finite() || direction.position_beats < 0.0 {
                        return Err(RenderError::InvalidNotePlacement {
                            field: "timed_dynamic.position_beats",
                        });
                    }
                    for component in &direction.components {
                        if let acorde_core::DynamicDirectionComponent::Text(text)
                        | acorde_core::DynamicDirectionComponent::Written(text) = component
                        {
                            validate_score_text(text)?;
                        }
                    }
                }
                for styled in measure_text_entries(measure) {
                    validate_score_text(&styled.text)?;
                    if styled
                        .enclosure
                        .as_deref()
                        .is_some_and(|v| v != "rectangle" && v != "square" && v != "none")
                    {
                        return Err(RenderError::InvalidOptions {
                            reason: format!(
                                "unsupported text enclosure: {}",
                                styled.enclosure.as_deref().unwrap_or_default()
                            ),
                        });
                    }
                }
                for value in [
                    measure.tempo_text.as_deref(),
                    measure.rehearsal.as_deref(),
                    measure.navigation.as_deref(),
                    measure.expression_text.as_deref(),
                ]
                .into_iter()
                .flatten()
                {
                    validate_score_text(value)?;
                }
                for voice in &measure.voices {
                    for note in voice {
                        if let Some(lyric) = &note.lyric {
                            validate_score_text(&lyric.text)?;
                        }
                        for entry in &note.additional_lyrics {
                            validate_score_text(&entry.lyric.text)?;
                        }
                        if let Some(technique) = &note.technique_text {
                            validate_score_text(technique)?;
                        }
                        if let Some(chord) = &note.chord_symbol {
                            validate_score_text(&chord.display_text())?;
                        }
                        for (field, value) in [
                            ("offset_x", note.offset_x),
                            ("offset_y", note.offset_y),
                            ("relative_x", note.relative_x),
                            ("relative_y", note.relative_y),
                        ] {
                            if let Some(value) = value
                                && (!value.is_finite() || !(value as f32).is_finite())
                            {
                                return Err(RenderError::InvalidNotePlacement { field });
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn validate_measure_text_constraints(score: &Score) -> Result<(), RenderError> {
    if !score.parts.iter().all(|p| {
        p.staves
            .iter()
            .all(|s| s.measures.iter().all(|m| m.voices.len() >= 4))
    }) {
        return Err(RenderError::InvalidLayout {
            reason: "every staff measure must contain four voices".into(),
        });
    }
    for styled in &score.texts {
        validate_styled_text_constraints(styled)?;
    }
    for part in &score.parts {
        for staff in &part.staves {
            for measure in &staff.measures {
                for styled in measure_text_entries(measure) {
                    validate_styled_text_constraints(&styled)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn validate_styled_text_constraints(styled: &StyledText) -> Result<(), RenderError> {
    if styled.text.len() > crate::MAX_ANNOTATION_TEXT_BYTES {
        return Err(RenderError::MeasureTextTooLarge {
            size: styled.text.len(),
        });
    }
    for (field, value) in [
        ("position_beats", styled.position_beats),
        ("offset_x", styled.offset_x),
        ("offset_y", styled.offset_y),
        ("relative_x", styled.relative_x),
        ("relative_y", styled.relative_y),
    ] {
        if let Some(value) = value
            && (!value.is_finite() || !(value as f32).is_finite())
        {
            return Err(RenderError::InvalidMeasureTextOffset { field });
        }
    }
    Ok(())
}

pub(super) fn validate_layout_references(
    score: &Score,
    layout: &LayoutResult,
    staff_refs: &[(usize, usize)],
) -> Result<(), RenderError> {
    for row in &layout.rows {
        for &measure in &row.measure_indices {
            if staff_refs
                .iter()
                .any(|&(part, staff)| measure >= score.parts[part].staves[staff].measures.len())
            {
                return Err(RenderError::InvalidLayout {
                    reason: format!("measure index {measure} is outside a staff"),
                });
            }
        }
    }
    let valid_note = |part: usize, staff: usize, measure: usize, voice: usize, note: usize| {
        score
            .parts
            .get(part)
            .and_then(|p| p.staves.get(staff))
            .and_then(|s| s.measures.get(measure))
            .and_then(|m| m.voices.get(voice))
            .and_then(|v| v.get(note))
            .is_some()
    };
    for mark in &layout.accidentals {
        if !valid_note(
            mark.part,
            mark.staff,
            mark.measure,
            mark.voice,
            mark.note_index,
        ) {
            return Err(RenderError::InvalidLayout {
                reason: "accidental points to a missing note".into(),
            });
        }
    }
    for mark in &layout.courtesy_accidentals {
        if !valid_note(
            mark.part,
            mark.staff,
            mark.measure,
            mark.voice,
            mark.note_index,
        ) {
            return Err(RenderError::InvalidLayout {
                reason: "accidental points to a missing note".into(),
            });
        }
    }
    for group in &layout.beam_groups {
        if group
            .note_indices
            .iter()
            .any(|&note| !valid_note(group.part, group.staff, group.measure, group.voice, note))
        {
            return Err(RenderError::InvalidLayout {
                reason: "beam group points to a missing note".into(),
            });
        }
    }
    for group in &layout.tuplet_groups {
        if group
            .note_indices
            .iter()
            .any(|&note| !valid_note(group.part, group.staff, group.measure, group.voice, note))
        {
            return Err(RenderError::InvalidLayout {
                reason: "tuplet group points to a missing note".into(),
            });
        }
    }
    for span in &layout.spans {
        let (start, end) = span.endpoints();
        if !valid_note(
            start.part,
            start.staff,
            start.measure,
            start.voice,
            start.note,
        ) || !valid_note(end.part, end.staff, end.measure, end.voice, end.note)
        {
            return Err(RenderError::InvalidLayout {
                reason: "span points to a missing note".into(),
            });
        }
    }
    for span in &layout.typed_spanners {
        if !valid_note(
            span.start.part,
            span.start.staff,
            span.start.measure,
            span.start.voice,
            span.start.note,
        ) || !valid_note(
            span.end.part,
            span.end.staff,
            span.end.measure,
            span.end.voice,
            span.end.note,
        ) {
            return Err(RenderError::InvalidLayout {
                reason: "typed spanner points to a missing note".into(),
            });
        }
    }
    Ok(())
}

pub(super) fn validate_score_text(value: &str) -> Result<(), RenderError> {
    if let Some(character) = value
        .chars()
        .find(|&character| !crate::is_valid_xml_char(character))
    {
        return Err(RenderError::InvalidXmlCharacter {
            codepoint: character as u32,
        });
    }
    Ok(())
}
