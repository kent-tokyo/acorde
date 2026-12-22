use super::*;

pub(super) fn validate_tab_note(
    note: &Note,
    tab: &acorde_core::TablatureConfig,
    space: f32,
) -> Result<(), RenderError> {
    if tab.lines == 0 {
        return Err(RenderError::InvalidTabPosition {
            string: 0,
            lines: tab.lines,
        });
    }
    let positions = if !note.tab_positions.is_empty() {
        note.tab_positions.as_slice()
    } else {
        note.tab_position.as_slice()
    };
    for position in positions {
        if position.string == 0 || position.string > tab.lines {
            return Err(RenderError::InvalidTabPosition {
                string: position.string,
                lines: tab.lines,
            });
        }
    }
    let total_width = positions
        .iter()
        .map(|position| tab_fret_metrics(position.fret).advance_units * space)
        .sum::<f32>()
        + tab_fret_metrics(0).side_gap_units * space * positions.len().saturating_sub(1) as f32;
    if !total_width.is_finite() {
        return Err(RenderError::TabMetricsOverflow);
    }
    Ok(())
}

pub(super) fn tab_note_y(
    note: &Note,
    tab: &acorde_core::TablatureConfig,
    bottom_y: f32,
    space: f32,
) -> f32 {
    let string = note
        .tab_positions
        .first()
        .or(note.tab_position.as_ref())
        .map(|position| position.string)
        .or(note.string_number)
        .unwrap_or(1)
        .clamp(1, tab.lines.max(1));
    bottom_y - f32::from(tab.lines.saturating_sub(string)) * space
}

/// Draw the deliberately simple rhythm layer for a tablature staff.
///
/// Beam grouping remains a logical-layout concern. This layer keeps each fret
/// independently readable and supplies the stem/flag information required by
/// the selected presentation policy without changing the score's durations.
pub(super) fn render_tab_rhythm(
    body: &mut String,
    note: &Note,
    x: f32,
    anchor_y: f32,
    space: f32,
    stem_up: bool,
) {
    if matches!(
        note.duration,
        Duration::Whole | Duration::Breve | Duration::Longa
    ) {
        return;
    }
    let (stem, tip_y) = glyphs::stem(x, anchor_y, space, stem_up);
    body.push_str(&stem.replace("acorde-stem", "acorde-tab-rhythm-stem"));
    let flag_count = match note.duration {
        Duration::Eighth => 1,
        Duration::Sixteenth => 2,
        Duration::ThirtySecond => 3,
        Duration::SixtyFourth => 4,
        Duration::HundredTwentyEighth => 5,
        _ => 0,
    };
    if flag_count > 0 {
        body.push_str(r#"<g class="acorde-tab-rhythm-flag">"#);
        let direction = if stem_up { 1.0 } else { -1.0 };
        let stem_x_offset = if stem_up {
            glyphs::NOTEHEAD_RX_U * space * 0.92
        } else {
            -glyphs::NOTEHEAD_RX_U * space * 0.92
        };
        if let Some(glyph) = smufl::flags(x + stem_x_offset, tip_y, space, stem_up, flag_count) {
            body.push_str(&glyph);
        } else {
            for flag in 0..flag_count {
                body.push_str(&glyphs::flag(
                    x + stem_x_offset,
                    tip_y + direction * flag as f32 * 0.45 * space,
                    space,
                    stem_up,
                ));
            }
        }
        body.push_str("</g>");
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_tab_note(
    body: &mut String,
    note: &Note,
    tab: &acorde_core::TablatureConfig,
    x: f32,
    bottom_y: f32,
    space: f32,
    interactive: bool,
    rhythm_display: TablatureRhythmDisplay,
    fret_mark_style: acorde_core::TablatureFretMarkStyle,
    stem_up: bool,
) {
    let positions = if !note.tab_positions.is_empty() {
        note.tab_positions.as_slice()
    } else {
        note.tab_position.as_slice()
    };
    if positions.is_empty() {
        let y = tab_note_y(note, tab, bottom_y, space) + 0.38 * space;
        write_annotation_text(body, "acorde-tab-missing", "?", x, y, space, false);
    } else {
        // Multiple positions can belong to one chord pitch. Keep their semantic string order,
        // and allocate width from the rendered digit count so two-digit frets cannot overlap.
        // These are conservative font-independent metrics; host typography remains separate.
        let glyph_widths: Vec<f32> = positions
            .iter()
            .map(|position| tab_fret_metrics(position.fret).advance_units * space)
            .collect();
        let gap = tab_fret_metrics(0).side_gap_units * space;
        let total_width =
            glyph_widths.iter().sum::<f32>() + gap * glyph_widths.len().saturating_sub(1) as f32;
        let mut cursor = x - total_width / 2.0;
        for (position, glyph_width) in positions.iter().zip(glyph_widths) {
            let y = bottom_y - f32::from(tab.lines.saturating_sub(position.string)) * space
                + 0.38 * space;
            write_tab_fret_text(
                body,
                position,
                cursor + glyph_width / 2.0,
                y,
                space,
                interactive,
                fret_mark_style,
                note.note_head == acorde_core::NoteHead::X,
            );
            cursor += glyph_width + gap;
        }
    }
    if matches!(rhythm_display, TablatureRhythmDisplay::Stems) && !note.is_rest {
        render_tab_rhythm(
            body,
            note,
            x,
            tab_note_y(note, tab, bottom_y, space),
            space,
            stem_up,
        );
    }
    let y = tab_note_y(note, tab, bottom_y, space) + 0.38 * space;
    let fingerings = if note.fingerings.is_empty() {
        note.fingering.map(|fingering| fingering.to_string())
    } else {
        Some(
            note.fingerings
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join("/"),
        )
    };
    if let Some(fingerings) = fingerings {
        write_annotation_text(
            body,
            "acorde-tab-fingering",
            &fingerings,
            x,
            y - 2.0 * space,
            space,
            false,
        );
    }
    render_tab_bend(body, note, tab, x, bottom_y, space, interactive);
    if let Some(label) = guitar_technique_label(note) {
        write_annotation_text(
            body,
            "acorde-tab-technique",
            &label,
            x,
            y - 1.15 * space,
            space,
            true,
        );
    }
    for (pitch_index, pitch) in note.pitches.iter().enumerate() {
        if pitch.microtone_cents != 0 {
            write_microtone_marker(
                body,
                x + (0.65 + pitch_index as f32 * 0.55) * space,
                y - 3.35 * space,
                space,
                pitch_index,
                pitch.microtone_cents,
            );
        }
    }
}

pub(super) fn render_tab_bend(
    body: &mut String,
    note: &Note,
    tab: &acorde_core::TablatureConfig,
    x: f32,
    bottom_y: f32,
    space: f32,
    interactive: bool,
) {
    if !matches!(
        note.guitar_technique,
        Some(acorde_core::GuitarTechnique::Bend)
    ) {
        return;
    }
    let y = tab_note_y(note, tab, bottom_y, space);
    if !note.guitar_bend_curve.is_empty() {
        let start = x - 0.35 * space;
        let end = x + 0.65 * space;
        let mut path = String::new();
        for (index, point) in note.guitar_bend_curve.iter().enumerate() {
            let progress = f32::from(point.position_per_mille) / 1000.0;
            let px = start + (end - start) * progress;
            let py = y - 0.35 * space - f32::from(point.alter_cents) / 100.0 * 0.6 * space;
            let _ = if index == 0 {
                write!(path, "M {},{}", f(px), f(py))
            } else {
                write!(path, " L {},{}", f(px), f(py))
            };
        }
        let attributes = if interactive {
            r#" data-acorde-kind="tab-bend" data-bend-curve="multi-point""#
        } else {
            ""
        };
        let _ = write!(
            body,
            r#"<path class="acorde-tab-bend acorde-tab-bend-curve" data-technique="bend"{} d="{}" fill="none" stroke="black" stroke-width="{}"/>"#,
            attributes,
            path,
            f(0.08 * space)
        );
        return;
    }
    let cents = note.guitar_bend_alter_cents.unwrap_or(100);
    let rise = (0.9 + f32::from(cents.unsigned_abs()) / 200.0 * 0.6).clamp(0.9, 2.4) * space;
    let start = x - 0.35 * space;
    let end = x + 0.65 * space;
    let attributes = if interactive {
        format!(" data-acorde-kind=\"tab-bend\" data-bend-cents=\"{cents}\"")
    } else {
        String::new()
    };
    let _ = write!(
        body,
        r#"<path class="acorde-tab-bend" data-technique="bend"{} d="M {},{} Q {},{} {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
        attributes,
        f(start),
        f(y - 0.35 * space),
        f(x + 0.1 * space),
        f(y - rise),
        f(end),
        f(y - rise * 0.82),
        f(0.08 * space)
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn write_tab_fret_text(
    body: &mut String,
    position: &acorde_core::TabPosition,
    x: f32,
    y: f32,
    space: f32,
    interactive: bool,
    fret_mark_style: acorde_core::TablatureFretMarkStyle,
    dead_note: bool,
) {
    // A dead (muted) note is written "X" on its string, as in Guitar Pro, alphaTab and MuseScore.
    let fret_label = if dead_note {
        "X".to_string()
    } else {
        tab_fret_label(position.fret, fret_mark_style)
    };
    let attributes = if interactive {
        format!(
            " data-acorde-kind=\"tab-fret\" data-string=\"{}\" data-fret=\"{}\"",
            position.string, position.fret
        )
    } else {
        String::new()
    };
    let _ = write!(
        body,
        // A white halo (stroke painted under the fill) knocks the string line out behind the
        // digits, as tablature engravers and alphaTab/MuseScore do.
        r#"<text class="acorde-tab-fret" x="{}" y="{}" text-anchor="middle" font-family="serif" font-size="{}" stroke="white" stroke-width="{}" paint-order="stroke"{}>{}</text>"#,
        f(x),
        f(y),
        f(0.72 * space),
        f(0.3 * space),
        attributes,
        escape_xml(&fret_label)
    );
}

pub(super) fn tab_fret_label(fret: u8, style: acorde_core::TablatureFretMarkStyle) -> String {
    match style {
        acorde_core::TablatureFretMarkStyle::Arabic => fret.to_string(),
        acorde_core::TablatureFretMarkStyle::RomanUpper => roman_fret(fret, false),
        acorde_core::TablatureFretMarkStyle::RomanLower => roman_fret(fret, true),
        _ => fret.to_string(),
    }
}

pub(super) fn roman_fret(fret: u8, lowercase: bool) -> String {
    if fret == 0 {
        return "0".to_string();
    }
    let mut value = fret;
    let mut label = String::new();
    for &(amount, numeral) in &[
        (100u8, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while value >= amount {
            label.push_str(numeral);
            value -= amount;
        }
    }
    if lowercase {
        label.to_ascii_lowercase()
    } else {
        label
    }
}

pub(super) fn guitar_technique_label(note: &Note) -> Option<String> {
    note.guitar_technique
        .as_ref()
        .map(|technique| match technique {
            acorde_core::GuitarTechnique::Bend => note
                .guitar_bend_alter_cents
                .map_or_else(|| "bend".to_owned(), |cents| format!("bend {cents:+}c")),
            acorde_core::GuitarTechnique::Slide => "slide".to_owned(),
            acorde_core::GuitarTechnique::HammerOn => "h".to_owned(),
            acorde_core::GuitarTechnique::PullOff => "p".to_owned(),
            _ => "technique".to_owned(),
        })
}

/// Connect adjacent tablature events after every voice has produced stable note anchors. This
/// lets simultaneous voice connections share one deterministic collision pass instead of being
/// emitted independently while each voice is traversed.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_measure_tab_technique_connections(
    body: &mut String,
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    space: f32,
    note_points: &NotePointMap,
    annotation_obstacles: &[acorde_layout::GlyphPlacement],
) -> Result<(), RenderError> {
    let mut segments = Vec::new();
    for (voice_idx, notes) in measure.voices.iter().enumerate() {
        for note_index in 1..notes.len() {
            let previous = &notes[note_index - 1];
            let current = &notes[note_index];
            if previous.is_rest
                || current.is_rest
                || !has_tab_position(previous)
                || !has_tab_position(current)
            {
                continue;
            }
            let Some(technique) = current.guitar_technique.as_ref() else {
                continue;
            };
            if !matches!(
                technique,
                acorde_core::GuitarTechnique::Slide
                    | acorde_core::GuitarTechnique::HammerOn
                    | acorde_core::GuitarTechnique::PullOff
            ) {
                continue;
            }
            let Some(&(x1, anchor_y1, _, _)) =
                note_points.get(&(part, staff, measure_idx, voice_idx, note_index - 1))
            else {
                continue;
            };
            let Some(&(x2, anchor_y2, _, _)) =
                note_points.get(&(part, staff, measure_idx, voice_idx, note_index))
            else {
                continue;
            };
            let start = x1 + 0.2 * space;
            let end = x2 - 0.2 * space;
            if !start.is_finite() || !end.is_finite() || end <= start {
                continue;
            }
            let previous_positions = tab_positions(previous);
            let current_positions = tab_positions(current);
            let previous_anchor = tab_anchor_string(previous);
            let current_anchor = tab_anchor_string(current);
            for (index, current_position) in current_positions.iter().enumerate() {
                let Some(previous_position) = previous_positions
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
                let y1 = anchor_y1
                    + (i16::from(previous_position.string) - i16::from(previous_anchor)) as f32
                        * space;
                let y2 = anchor_y2
                    + (i16::from(current_position.string) - i16::from(current_anchor)) as f32
                        * space;
                segments.push(tab_technique::OwnedSegment {
                    technique: technique.clone(),
                    string: current_position.string,
                    start_addr: format!(
                        "{part}:{staff}:{measure_idx}:{voice_idx}:{}",
                        note_index - 1
                    ),
                    end_addr: format!("{part}:{staff}:{measure_idx}:{voice_idx}:{note_index}"),
                    start,
                    y1,
                    end,
                    y2,
                });
            }
        }
    }
    let offsets = tab_technique::resolve_lane_offsets(&segments, space, annotation_obstacles)?;
    for (segment, offset) in segments.into_iter().zip(offsets) {
        render_tab_technique_segment(
            body,
            &segment.technique,
            TabTechniqueSegment {
                string: segment.string,
                start_addr: &segment.start_addr,
                end_addr: &segment.end_addr,
                start: segment.start,
                y1: segment.y1 + offset,
                end: segment.end,
                y2: segment.y2 + offset,
                space,
            },
        );
    }
    Ok(())
}

pub(super) fn tab_positions(note: &Note) -> &[acorde_core::TabPosition] {
    if note.tab_positions.is_empty() {
        note.tab_position.as_slice()
    } else {
        note.tab_positions.as_slice()
    }
}

#[cfg(test)]
#[allow(dead_code)]
pub(super) struct OwnedTabTechniqueSegment {
    pub(super) technique: acorde_core::GuitarTechnique,
    pub(super) string: u8,
    pub(super) start_addr: String,
    pub(super) end_addr: String,
    pub(super) start: f32,
    pub(super) y1: f32,
    pub(super) end: f32,
    pub(super) y2: f32,
}

#[cfg(test)]
pub(super) fn resolve_tab_technique_lane_offsets(
    segments: &[OwnedTabTechniqueSegment],
    space: f32,
    obstacles: &[acorde_layout::GlyphPlacement],
) -> Result<Vec<f32>, RenderError> {
    if segments.len() < 2 && obstacles.is_empty() {
        return Ok(vec![0.0; segments.len()]);
    }
    let original_y: Vec<f32> = segments
        .iter()
        .map(|segment| (segment.y1 + segment.y2) / 2.0)
        .collect();
    let obstacle_count = obstacles.len();
    let (mut placements, mut classes, mut directions) = collision::fixed_obstacles(obstacles);
    placements.extend(
        segments
            .iter()
            .enumerate()
            .map(|(index, segment)| {
                let mut value = acorde_layout::GlyphPlacement::default();
                value.resource_key = format!("tab-technique:{index}");
                value.metrics = {
                    let mut value = acorde_layout::GlyphMetrics::default();
                    value.advance_mm = 0.0;
                    value.left_mm = segment.start;
                    value.top_mm = -0.35 * space;
                    value.width_mm = (segment.end - segment.start).abs().max(0.1 * space);
                    value.height_mm = 0.7 * space;
                    value
                };
                value.x_mm = 0.0;
                value.y_mm = original_y[index];
                value.priority = 1;
                value
            })
            .collect::<Vec<_>>(),
    );
    classes.extend(vec![
        acorde_layout::GlyphCollisionClass::Annotation;
        segments.len()
    ]);
    directions.extend(vec![
        acorde_layout::GlyphCollisionDirection::Up;
        segments.len()
    ]);
    acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .map_err(|_| RenderError::InvalidNotePlacement {
        field: "tablature technique collision",
    })?;
    Ok(placements
        .into_iter()
        .skip(obstacle_count)
        .zip(original_y)
        .map(|(placement, original_y)| placement.y_mm - original_y)
        .collect())
}

/// Render tab techniques between the last note of one measure and the first note of the next.
/// System breaks use the same edge-owned continuation policy as ties and other score spans.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_cross_measure_tab_technique_connections(
    body: &mut String,
    score: &Score,
    note_points: &NotePointMap,
    row_edges: &[(f32, f32)],
    space: f32,
    obstacles: &[acorde_layout::GlyphPlacement],
) {
    let mut segments = Vec::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            if staff.tablature.is_none() {
                continue;
            }
            for measure_index in 1..staff.measures.len() {
                let previous_measure = &staff.measures[measure_index - 1];
                let measure = &staff.measures[measure_index];
                let voice_count = previous_measure.voices.len().min(measure.voices.len());
                for voice_index in 0..voice_count {
                    let Some(previous) = previous_measure.voices[voice_index].last() else {
                        continue;
                    };
                    let Some(current) = measure.voices[voice_index].first() else {
                        continue;
                    };
                    let Some(technique) = current.guitar_technique.as_ref() else {
                        continue;
                    };
                    if !matches!(
                        technique,
                        acorde_core::GuitarTechnique::Slide
                            | acorde_core::GuitarTechnique::HammerOn
                            | acorde_core::GuitarTechnique::PullOff
                    ) || previous.is_rest
                        || current.is_rest
                        || !has_tab_position(previous)
                        || !has_tab_position(current)
                    {
                        continue;
                    }
                    let previous_key = (
                        part_index,
                        staff_index,
                        measure_index - 1,
                        voice_index,
                        previous_measure.voices[voice_index].len() - 1,
                    );
                    let current_key = (part_index, staff_index, measure_index, voice_index, 0);
                    let Some(&(x1, anchor_y1, _, row1)) = note_points.get(&previous_key) else {
                        continue;
                    };
                    let Some(&(x2, anchor_y2, _, row2)) = note_points.get(&current_key) else {
                        continue;
                    };
                    if !x1.is_finite() || !x2.is_finite() {
                        continue;
                    }
                    let previous_positions = if !previous.tab_positions.is_empty() {
                        previous.tab_positions.as_slice()
                    } else {
                        previous.tab_position.as_slice()
                    };
                    let current_positions = if !current.tab_positions.is_empty() {
                        current.tab_positions.as_slice()
                    } else {
                        current.tab_position.as_slice()
                    };
                    let previous_anchor = tab_anchor_string(previous);
                    let current_anchor = tab_anchor_string(current);
                    let start_addr = format!(
                        "{part_index}:{staff_index}:{}:{voice_index}:{}",
                        measure_index - 1,
                        previous_measure.voices[voice_index].len() - 1
                    );
                    let end_addr =
                        format!("{part_index}:{staff_index}:{measure_index}:{voice_index}:0");
                    for current_position in current_positions {
                        let Some(previous_position) = previous_positions
                            .iter()
                            .find(|candidate| candidate.string == current_position.string)
                            .or_else(|| {
                                (previous_positions.len() == current_positions.len())
                                    .then(|| previous_positions.first())
                                    .flatten()
                            })
                        else {
                            continue;
                        };
                        let y1 = anchor_y1
                            + (i16::from(previous_position.string) - i16::from(previous_anchor))
                                as f32
                                * space;
                        let y2 = anchor_y2
                            + (i16::from(current_position.string) - i16::from(current_anchor))
                                as f32
                                * space;
                        if row1 == row2 {
                            segments.push(tab_technique::OwnedSegment {
                                technique: technique.clone(),
                                string: current_position.string,
                                start_addr: start_addr.clone(),
                                end_addr: end_addr.clone(),
                                start: x1 + 0.2 * space,
                                y1,
                                end: x2 - 0.2 * space,
                                y2,
                            });
                        } else {
                            segments.push(tab_technique::OwnedSegment {
                                technique: technique.clone(),
                                string: current_position.string,
                                start_addr: start_addr.clone(),
                                end_addr: end_addr.clone(),
                                start: x1 + 0.2 * space,
                                y1,
                                end: row_edges[row1].1,
                                y2: y1,
                            });
                            segments.push(tab_technique::OwnedSegment {
                                technique: technique.clone(),
                                string: current_position.string,
                                start_addr: start_addr.clone(),
                                end_addr: end_addr.clone(),
                                start: row_edges[row2].0,
                                y1: y2,
                                end: x2 - 0.2 * space,
                                y2,
                            });
                        }
                    }
                }
            }
        }
    }
    let Ok(offsets) = tab_technique::resolve_lane_offsets(&segments, space, obstacles) else {
        return;
    };
    for (segment, offset) in segments.into_iter().zip(offsets) {
        render_tab_technique_segment(
            body,
            &segment.technique,
            TabTechniqueSegment {
                string: segment.string,
                start_addr: &segment.start_addr,
                end_addr: &segment.end_addr,
                start: segment.start,
                y1: segment.y1 + offset,
                end: segment.end,
                y2: segment.y2 + offset,
                space,
            },
        );
    }
}

pub(super) fn tab_anchor_string(note: &Note) -> u8 {
    note.tab_positions
        .first()
        .or(note.tab_position.as_ref())
        .map(|position| position.string)
        .or(note.string_number)
        .unwrap_or(1)
}

pub(super) struct TabTechniqueSegment<'a> {
    pub(super) string: u8,
    pub(super) start_addr: &'a str,
    pub(super) end_addr: &'a str,
    pub(super) start: f32,
    pub(super) y1: f32,
    pub(super) end: f32,
    pub(super) y2: f32,
    pub(super) space: f32,
}

pub(super) fn render_tab_technique_segment(
    body: &mut String,
    technique: &acorde_core::GuitarTechnique,
    segment: TabTechniqueSegment<'_>,
) {
    let TabTechniqueSegment {
        string,
        start_addr,
        end_addr,
        start,
        y1,
        end,
        y2,
        space,
    } = segment;
    let (class, data_technique) = match technique {
        acorde_core::GuitarTechnique::Slide => {
            ("acorde-tab-technique-connection acorde-tab-slide", "slide")
        }
        acorde_core::GuitarTechnique::HammerOn => (
            "acorde-tab-technique-connection acorde-tab-hammer-on",
            "hammer-on",
        ),
        acorde_core::GuitarTechnique::PullOff => (
            "acorde-tab-technique-connection acorde-tab-pull-off",
            "pull-off",
        ),
        acorde_core::GuitarTechnique::Bend => return,
        _ => return,
    };
    if !start.is_finite() || !end.is_finite() || end <= start {
        return;
    }
    if matches!(technique, acorde_core::GuitarTechnique::Slide) {
        let _ = write!(
            body,
            r#"<line class="{class}" data-technique="{data_technique}" data-string="{string}" data-start-note-addr="{start_addr}" data-end-note-addr="{end_addr}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
            f(start),
            f(y1),
            f(end),
            f(y2),
            f(0.08 * space)
        );
    } else {
        let control_y = tab_technique_control_y(technique, y1, y2, space);
        let _ = write!(
            body,
            r#"<path class="{class}" data-technique="{data_technique}" data-string="{string}" data-start-note-addr="{start_addr}" data-end-note-addr="{end_addr}" d="M {},{} Q {},{} {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
            f(start),
            f(y1),
            f((start + end) / 2.0),
            f(control_y),
            f(end),
            f(y2),
            f(0.08 * space)
        );
    }
}

pub(super) fn tab_technique_control_y(
    technique: &acorde_core::GuitarTechnique,
    y1: f32,
    y2: f32,
    space: f32,
) -> f32 {
    if matches!(technique, acorde_core::GuitarTechnique::HammerOn) {
        y1.min(y2) - space
    } else {
        y1.max(y2) + space
    }
}
