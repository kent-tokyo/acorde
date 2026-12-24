use super::*;

/// Where and how to draw one measure of one staff, and what the drawing records.
pub(super) struct MeasureArgs<'a> {
    pub(super) body: &'a mut String,
    pub(super) score: &'a Score,
    pub(super) layout: &'a LayoutResult,
    pub(super) part: usize,
    pub(super) staff: usize,
    pub(super) measure_idx: usize,
    pub(super) row_idx: usize,
    pub(super) follows_barline: bool,
    pub(super) clef: &'a Clef,
    pub(super) x: f32,
    pub(super) bottom_y: f32,
    pub(super) width: f32,
    pub(super) clef_lead_u: f32,
    pub(super) lyric_room_u: f32,
    pub(super) cross_frames: &'a HashMap<usize, CrossFrame>,
    pub(super) space: f32,
    pub(super) lyric_font_size_u: f32,
    pub(super) lyric_char_width_u: f32,
    pub(super) lyric_baseline_y: Option<f32>,
    pub(super) lyric_above_baseline_y: Option<f32>,
    pub(super) lyric_baselines: &'a HashMap<(usize, usize, usize), f32>,
    pub(super) upper_lyric_baselines: &'a HashMap<(usize, usize, usize), f32>,
    pub(super) chord_size_u: f32,
    pub(super) interactive: bool,
    pub(super) mandatory: &'a HashMap<AccKey, i8>,
    pub(super) courtesy: &'a HashMap<AccKey, i8>,
    pub(super) note_points: &'a mut NotePoints,
    pub(super) beam_tip_points: &'a mut NoteTipMap,
    pub(super) resolved_annotation_obstacles: &'a mut Vec<acorde_layout::GlyphPlacement>,
    pub(super) deferred_texts: &'a mut Vec<DeferredMeasureText>,
    pub(super) allow_shared_alignment: bool,
    pub(super) ottava_shifts: &'a HashMap<NoteKey, i32>,
}

pub(super) fn render_measure(args: MeasureArgs<'_>) -> Result<(), RenderError> {
    let MeasureArgs {
        body,
        score,
        layout,
        part,
        staff,
        measure_idx,
        row_idx,
        follows_barline,
        clef,
        x,
        bottom_y,
        width,
        clef_lead_u,
        lyric_room_u,
        cross_frames,
        space,
        lyric_font_size_u,
        lyric_char_width_u,
        lyric_baseline_y,
        lyric_above_baseline_y,
        lyric_baselines,
        upper_lyric_baselines,
        chord_size_u,
        interactive,
        mandatory,
        courtesy,
        note_points,
        beam_tip_points,
        resolved_annotation_obstacles,
        deferred_texts,
        allow_shared_alignment,
        ottava_shifts,
    } = args;
    let measure = &score.parts[part].staves[staff].measures[measure_idx];
    let tablature = staff_facts::tablature_at(&score.parts[part].staves[staff], measure_idx);
    let tablature_rhythm_display = score.parts[part].staves[staff]
        .presentation
        .tablature_rhythm_display;
    let tablature_fret_mark_style = score.parts[part].staves[staff]
        .presentation
        .tablature_fret_mark_style;
    let total_beats = staff_facts::measure_beats(
        &score.parts[part].staves[staff],
        measure_idx,
        &score.settings.time_signature,
    );
    // Only reserve the second column when the resulting content still fits inside this bar.
    let enough_width =
        width >= (2.0 + glyphs::NOTEHEAD_RX_U + 0.18 + 1.25 + 0.15 + MEASURE_PAD_U + 1.0) * space;
    let grand_staff_lead = if allow_shared_alignment {
        grand_staff_opening_lead(score, measure_idx, width, space, mandatory, courtesy)
    } else {
        None
    };
    // A staff-local lead must not desynchronize a grand staff or another part.
    let single_staff = score
        .parts
        .iter()
        .map(|part| part.staves.len())
        .sum::<usize>()
        == 1;
    let opening_accidental_offsets = if allow_shared_alignment
        && tablature.is_none()
        && enough_width
        && (single_staff || grand_staff_lead.is_some())
    {
        opening_voice_accidental_offsets(measure, part, staff, measure_idx, mandatory, courtesy)
    } else {
        [0.0; 4]
    };
    // Accidentals on the bar's first notes sit left of their heads: start the content far enough
    // in that they clear the barline, clef or time signature before them.
    let lead_u = grand_staff_lead.unwrap_or_else(|| {
        opening_accidental_lead(
            measure,
            part,
            staff,
            measure_idx,
            mandatory,
            courtesy,
            &opening_accidental_offsets,
        )
    });
    // A clef change drawn at the bar's start also pushes its content along, as do the dots of
    // a forward repeat.
    let repeat_lead_u = if matches!(
        measure.barline_left,
        Barline::RepeatStart | Barline::RepeatBoth
    ) {
        0.8
    } else {
        0.0
    };
    // A rolled first chord's wavy line sits left of its accidentals.
    let arpeggio_lead_u = if measure.voices.iter().any(|voice| {
        voice
            .iter()
            .find(|note| !note.is_grace)
            .is_some_and(|note| note.arpeggiate.is_some() && !note.is_rest)
    }) {
        0.8
    } else {
        0.0
    };
    // Reserve room for an incoming partial tie on every staff in this column,
    // so simultaneous voices remain aligned across a grand staff.
    let partial_tie_lead_u = if score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure_idx))
        .flat_map(|bar| &bar.voices)
        .filter_map(|voice| voice.iter().find(|note| !note.is_grace))
        .any(|note| !note.is_rest && note.pitch_incoming_partial_ties.contains(&true))
    {
        1.5
    } else {
        0.0
    };
    // A first syllable is centred on its note: start the column far enough in that its left half
    // clears the barline. Every staff takes the same lead to keep the column aligned.
    let lyric_lead_u = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure_idx))
        .flat_map(|bar| &bar.voices)
        .filter_map(|voice| voice.iter().find(|note| !note.is_grace))
        .flat_map(|note| {
            note.lyric
                .iter()
                .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
        })
        .map(|lyric| lyric.text.chars().count() as f32 * LYRIC_CHAR_WIDTH_U / 2.0 + 0.3)
        .fold(0.0_f32, f32::max);
    let barline_lead_u = if follows_barline || repeat_lead_u > 0.0 {
        glyphs::NOTEHEAD_RX_U + 0.9
    } else {
        MEASURE_PAD_U
    };
    let lead_u = lead_u.max(barline_lead_u).max(lyric_lead_u)
        + clef_lead_u
        + repeat_lead_u
        + arpeggio_lead_u
        + partial_tie_lead_u;
    let columns = measured_print_active()
        .then(|| measured_columns(score, measure_idx, total_beats, mandatory, courtesy));
    let lead_u = columns.as_ref().map_or(lead_u, |plan| {
        plan.lead_with_room(lyric_room_u) + clef_lead_u
    });
    let content_x0 = x + lead_u * space;
    let content_w = (width - (lead_u + MEASURE_PAD_U) * space).max(space);
    let clef_bottom = geometry::clef_bottom_line(clef)?;
    // Mid-bar clef changes, drawn small before the first note they govern. Every staff leaves
    // the same room at each such point so the bar's columns stay aligned across the system.
    let mid_clefs: Vec<(f64, Clef)> = if tablature.is_some() {
        Vec::new()
    } else {
        measure
            .mid_clefs
            .iter()
            .filter_map(|change| Some((change.offset.beats()?, change.clef.clone())))
            .collect()
    };
    for (_, change) in &mid_clefs {
        geometry::clef_bottom_line(change)?;
    }
    let clef_gaps = measure_clef_gap_offsets(score, measure_idx, total_beats);
    let clef_gap_px = (MID_CLEF_GAP_U * space).min(0.4 * content_w / clef_gaps.len().max(1) as f32);
    let lyric_knots = if let Some(plan) = &columns {
        plan.knots(content_w / space, space)?
    } else if clef_gaps.is_empty() {
        lyric_column_knots(score, measure_idx, total_beats, content_w, space)
    } else {
        Vec::new()
    };
    let clef_gap_layout = ClefGaps {
        offsets: &clef_gaps,
        width: clef_gap_px,
        knots: &lyric_knots,
    };
    if measured_print_active() && total_beats > 0.0 {
        let mut onsets = vec![0.0f64];
        for other in &score.parts[part].staves {
            let Some(other_measure) = other.measures.get(measure_idx) else {
                continue;
            };
            for voice in &other_measure.voices {
                let mut beat = 0.0;
                for note in voice {
                    if !note.is_grace && beat < total_beats {
                        onsets.push(beat);
                    }
                    beat += note.beats();
                }
            }
        }
        onsets.sort_by(f64::total_cmp);
        onsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let grid = onsets
            .into_iter()
            .map(|beat| {
                (
                    beat,
                    clef_gap_layout.x(content_x0, content_w, total_beats, beat),
                )
            })
            .collect();
        PART_BEAT_GRIDS.with(|grids| {
            grids.borrow_mut().insert((part, measure_idx), grid);
        });
    }

    let active_voices = measure
        .voices
        .iter()
        .filter(|v| v.iter().any(|n| !n.is_rest))
        .count();
    let voice_slots: Vec<usize> = measure
        .voices
        .iter()
        .enumerate()
        .filter_map(|(index, voice)| (!voice.is_empty()).then_some(index))
        .collect();
    let mut prior_voice_events = Vec::new();

    let mut opened = String::new();
    if interactive || measured_print_active() {
        let print_left = if measured_print_active() {
            format!(r#" data-print-measure-left="{x:.4}""#)
        } else {
            String::new()
        };
        let _ = write!(
            opened,
            r#"<g class="acorde-measure" data-acorde-kind="measure" data-part="{part}" data-staff="{staff}" data-measure="{measure_idx}"{print_left}>"#
        );
    } else {
        opened.push_str(r#"<g class="acorde-measure">"#);
    }
    body.push_str(&opened);

    // Keep a full staff-height rectangle as the first child so interactive hosts can target an
    // empty measure without reconstructing geometry from staff lines and system layout. The
    // transparent fill preserves pointer events while the following notation elements remain on
    // top in SVG paint order.
    if interactive {
        let line_count = tablature
            .as_ref()
            .map(|config| config.lines)
            .unwrap_or(5)
            .max(1);
        let hit_height = (line_count.saturating_sub(1) as f32 * space).max(space);
        let hit_y = bottom_y - hit_height;
        let _ = write!(
            body,
            r#"<rect class="acorde-measure-hit-region" data-acorde-kind="measure-hit-region" data-part="{part}" data-staff="{staff}" data-measure="{measure_idx}" data-system-row="{row_idx}" x="{x:.2}" y="{hit_y:.2}" width="{width:.2}" height="{hit_height:.2}" fill="transparent" pointer-events="all"/>"#
        );
    }

    if let Some(count) = measure.measure_repeat {
        // The stored copy of the repeated notes plays back; the page shows the repeat sign.
        render_measure_repeat_sign(body, count, content_x0 + content_w / 2.0, bottom_y, space);
    } else {
        for (voice_idx, notes) in measure.voices.iter().enumerate() {
            render_measure_voice(
                body,
                measure,
                layout,
                part,
                staff,
                measure_idx,
                row_idx,
                voice_idx,
                notes,
                voice_slots.as_slice(),
                active_voices,
                total_beats,
                content_x0,
                content_w,
                clef,
                clef_bottom,
                &clef_gap_layout,
                ottava_shifts,
                bottom_y,
                cross_frames,
                space,
                interactive,
                mandatory,
                courtesy,
                tablature.as_ref(),
                tablature_rhythm_display,
                tablature_fret_mark_style,
                allow_shared_alignment,
                opening_accidental_offsets[voice_idx],
                &mut prior_voice_events,
                note_points,
                beam_tip_points,
            )?;
        }
        for (offset, change) in &mid_clefs {
            // Right-align the small clef just clear of the first note drawn on this staff at
            // or after the change (and its accidentals), whether its own or one another staff
            // of the part writes across to it; without such a note, at the change's own position.
            let mut host: Option<(f64, f32)> = None;
            for (source, source_staff) in score.parts[part].staves.iter().enumerate() {
                let Some(source_measure) = source_staff.measures.get(measure_idx) else {
                    continue;
                };
                for (voice_idx, voice) in source_measure.voices.iter().enumerate() {
                    let mut beat = 0.0;
                    for (note_idx, note) in voice.iter().enumerate() {
                        let onset = beat;
                        beat += note.beats();
                        let drawn_on = note
                            .cross_staff
                            .as_ref()
                            .map_or(source, |cross| cross.target_staff);
                        if onset < offset - 1e-9 || (source != staff && drawn_on != staff) {
                            continue;
                        }
                        if source == staff && drawn_on != staff {
                            continue;
                        }
                        let Some(point) =
                            note_points.get(&(part, source, measure_idx, voice_idx, note_idx))
                        else {
                            break;
                        };
                        // A rolled chord's wavy line stands left of its accidentals;
                        // the clef clears it too (Holmès, v90, set the clef over it).
                        let arpeggio = if note.arpeggiate.is_some() && !note.is_rest {
                            ARPEGGIO_CLEARANCE_U
                        } else {
                            0.0
                        };
                        let x = point.0
                            - (glyphs::NOTEHEAD_RX_U
                                + 0.25
                                + accidental_footprint_u(note)
                                + arpeggio)
                                * space;
                        if host
                            .is_none_or(|(b, hx)| onset < b - 1e-9 || (onset < b + 1e-9 && x < hx))
                        {
                            host = Some((onset, x));
                        }
                        break;
                    }
                }
            }
            let right_x = host
                .map(|(_, x)| x)
                .unwrap_or_else(|| clef_gap_layout.x(content_x0, content_w, total_beats, *offset));
            let mut glyph = String::new();
            let width = write_clef(&mut glyph, change, 0.0, bottom_y, space)?;
            let clef_x = right_x - width * MID_CLEF_SCALE;
            let _ = write!(
                body,
                r#"<g class="acorde-clef-change acorde-mid-clef" transform="translate({x} {y}) scale({scale}) translate(0 {ny})">{glyph}</g>"#,
                x = f(clef_x),
                y = f(bottom_y),
                scale = MID_CLEF_SCALE,
                ny = f(-bottom_y)
            );
        }
    }

    let cross_bands = cross_frames
        .iter()
        .map(
            |(
                &target,
                &CrossFrame {
                    bottom_y: bottom, ..
                },
            )| {
                (
                    target,
                    annotations::StaffBand {
                        top_y: bottom - staff_height_u(score, part, target) * space,
                        bottom_y: bottom,
                        lyric_baseline_y: measured_print_active()
                            .then(|| lyric_baselines.get(&(part, target, row_idx)).copied())
                            .flatten(),
                        lyric_above_baseline_y: measured_print_active()
                            .then(|| upper_lyric_baselines.get(&(part, target, row_idx)).copied())
                            .flatten(),
                    },
                )
            },
        )
        .collect();
    let semantic_placements = annotations::render_measure_semantic_annotations(
        body,
        measure,
        part,
        staff,
        measure_idx,
        note_points,
        space,
        lyric_font_size_u,
        lyric_char_width_u,
        chord_size_u,
        beam_tip_points,
        annotations::Kinds::ALL,
        annotations::StaffBand {
            top_y: bottom_y
                - f32::from(
                    tablature
                        .as_ref()
                        .map_or(5, |config| config.lines)
                        .max(1)
                        .saturating_sub(1),
                ) * space,
            bottom_y,
            lyric_baseline_y,
            lyric_above_baseline_y,
        },
        &cross_bands,
        (total_beats, x + width - space),
    )?;
    resolved_annotation_obstacles.extend(semantic_placements.iter().cloned());

    if tablature.is_some() {
        render_measure_tab_technique_connections(
            body,
            measure,
            part,
            staff,
            measure_idx,
            space,
            note_points,
            &semantic_placements,
        )?;
    }

    deferred_texts.push(DeferredMeasureText {
        part,
        staff,
        measure: measure_idx,
        row: row_idx,
        total_beats,
        content_x0,
        x,
        bottom_y,
        width,
        semantic_placements,
        measure_body: String::new(),
    });

    body.push_str("</g>");
    Ok(())
}

#[cfg(test)]
#[derive(Clone, Copy)]
pub(super) struct MeasureSemanticAnnotationKinds {
    pub(super) lyrics: bool,
    pub(super) dynamics_and_chords: bool,
    pub(super) articulations: bool,
}

#[cfg(test)]
impl MeasureSemanticAnnotationKinds {
    pub(super) const ALL: Self = Self {
        lyrics: true,
        dynamics_and_chords: true,
        articulations: true,
    };
}

#[cfg(test)]
pub(super) enum MeasureSemanticAnnotation<'a> {
    Text {
        class: &'static str,
        text: String,
        x: f32,
        italic: bool,
    },
    Articulation {
        articulation: &'a Articulation,
        x: f32,
        direction: f32,
    },
}

/// Render lyrics, dynamics, chord symbols, and articulations through one constrained pass.
///
/// Individual annotation classes retain their semantic priority and preferred escape direction,
/// but now share vertical ownership with every other annotation emitted for a measure.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn render_measure_semantic_annotations(
    body: &mut String,
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    note_points: &NotePointMap,
    space: f32,
    kinds: MeasureSemanticAnnotationKinds,
) -> Result<Vec<acorde_layout::GlyphPlacement>, RenderError> {
    let mut annotations = Vec::new();
    let mut placements = Vec::new();
    let mut classes = Vec::new();
    let mut directions = Vec::new();

    for (voice_idx, voice) in measure.voices.iter().enumerate() {
        for (note_idx, note) in voice.iter().enumerate() {
            let Some(&(x, anchor_y, stem_up, _)) =
                note_points.get(&(part, staff, measure_idx, voice_idx, note_idx))
            else {
                continue;
            };
            if kinds.dynamics_and_chords {
                for (class, text, above, priority) in [
                    (
                        "acorde-dynamic",
                        note.dynamic
                            .as_ref()
                            .map(|value| value.to_musicxml_str().to_owned()),
                        stem_up,
                        1,
                    ),
                    (
                        "acorde-chord-symbol",
                        note.chord_symbol.as_ref().map(|value| value.display_text()),
                        true,
                        2,
                    ),
                ] {
                    let Some(text) = text else {
                        continue;
                    };
                    let distance = if class == "acorde-dynamic" { 4.0 } else { 5.6 };
                    let y = if above {
                        anchor_y - distance * space
                    } else {
                        anchor_y + distance * space
                    };
                    let width = annotation_text_width_u(&text) * space + 0.6 * space;
                    annotations.push(MeasureSemanticAnnotation::Text {
                        class,
                        text,
                        x,
                        italic: true,
                    });
                    placements.push({
                        let mut value = acorde_layout::GlyphPlacement::default();
                        value.resource_key =
                            format!("{class}:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}");
                        value.metrics = {
                            let mut value = acorde_layout::GlyphMetrics::default();
                            value.advance_mm = 0.0;
                            value.left_mm = -width / 2.0;
                            value.top_mm = -annotation_font_size_u() * space;
                            value.width_mm = width;
                            value.height_mm = 1.25 * annotation_font_size_u() * space;
                            value
                        };
                        value.x_mm = x;
                        value.y_mm = y;
                        value.priority = priority;
                        value
                    });
                    classes.push(acorde_layout::GlyphCollisionClass::Annotation);
                    directions.push(if above {
                        acorde_layout::GlyphCollisionDirection::Up
                    } else {
                        acorde_layout::GlyphCollisionDirection::Down
                    });
                }
            }
            if kinds.lyrics {
                let lyric_offset = if !stem_up && note.dynamic.is_some() {
                    5.9
                } else {
                    4.8
                };
                // Verse n sits (n - 1) lyric lines below verse 1, so a verse keeps one line
                // across notes even when an earlier verse is absent on a note.
                for entry in &note.additional_lyrics {
                    let text = entry.lyric.text.clone();
                    let width = lyric_width_u(&text) * space;
                    let verse_offset = lyric_verse_spacing_u() * f32::from(entry.verse - 1);
                    annotations.push(MeasureSemanticAnnotation::Text {
                        class: "acorde-lyric-verse",
                        text,
                        x,
                        italic: false,
                    });
                    placements.push({
                        let mut value = acorde_layout::GlyphPlacement::default();
                        value.resource_key = format!(
                            "lyric:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}:verse{}",
                            entry.verse
                        );
                        value.metrics = {
                            let mut value = acorde_layout::GlyphMetrics::default();
                            value.advance_mm = 0.0;
                            value.left_mm = -width / 2.0;
                            value.top_mm = -LYRIC_FONT_SIZE_U * space;
                            value.width_mm = width;
                            value.height_mm = 1.25 * LYRIC_FONT_SIZE_U * space;
                            value
                        };
                        value.x_mm = x;
                        value.y_mm = anchor_y + (lyric_offset + verse_offset) * space;
                        value.priority = 1;
                        value
                    });
                    classes.push(acorde_layout::GlyphCollisionClass::Annotation);
                    directions.push(acorde_layout::GlyphCollisionDirection::Down);
                }
                if let Some(lyric) = &note.lyric {
                    let text = lyric.text.clone();
                    let width = lyric_width_u(&text) * space;
                    annotations.push(MeasureSemanticAnnotation::Text {
                        class: "acorde-lyric",
                        text,
                        x,
                        italic: false,
                    });
                    placements.push({
                        let mut value = acorde_layout::GlyphPlacement::default();
                        value.resource_key =
                            format!("lyric:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}");
                        value.metrics = {
                            let mut value = acorde_layout::GlyphMetrics::default();
                            value.advance_mm = 0.0;
                            value.left_mm = -width / 2.0;
                            value.top_mm = -LYRIC_FONT_SIZE_U * space;
                            value.width_mm = width;
                            value.height_mm = 1.25 * LYRIC_FONT_SIZE_U * space;
                            value
                        };
                        value.x_mm = x;
                        value.y_mm = anchor_y + lyric_offset * space;
                        value.priority = 1;
                        value
                    });
                    classes.push(acorde_layout::GlyphCollisionClass::Annotation);
                    directions.push(acorde_layout::GlyphCollisionDirection::Down);
                }
            }
            if kinds.articulations {
                for (articulation_idx, articulation) in note.visible_articulations().enumerate() {
                    let distance = 1.2 + articulation_idx as f32;
                    let y = if stem_up {
                        anchor_y - distance * space
                    } else {
                        anchor_y + distance * space
                    };
                    annotations.push(MeasureSemanticAnnotation::Articulation {
                        articulation,
                        x,
                        direction: if stem_up { -1.0 } else { 1.0 },
                    });
                    placements.push({
                        let mut value = acorde_layout::GlyphPlacement::default();
                        value.resource_key = format!(
                            "articulation:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}:{articulation_idx}"
                        );
                        value.metrics = {
                            let mut value = acorde_layout::GlyphMetrics::default();
                            value.advance_mm = 0.0;
                            value.left_mm = -0.48 * space;
                            value.top_mm = -0.48 * space;
                            value.width_mm = 0.96 * space;
                            value.height_mm = 0.96 * space;
                            value
                        };
                        value.x_mm = x;
                        value.y_mm = y;
                        value.priority = 1;
                        value
                    });
                    classes.push(acorde_layout::GlyphCollisionClass::Annotation);
                    directions.push(if stem_up {
                        acorde_layout::GlyphCollisionDirection::Up
                    } else {
                        acorde_layout::GlyphCollisionDirection::Down
                    });
                }
            }
        }
    }
    acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        crate::SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .map_err(|_| RenderError::InvalidNotePlacement {
        field: "semantic annotation collision",
    })?;
    for (annotation, placement) in annotations.into_iter().zip(placements.iter()) {
        match annotation {
            MeasureSemanticAnnotation::Text {
                class,
                text,
                x,
                italic,
            } => write_annotation_text(body, class, &text, x, placement.y_mm, space, italic),
            MeasureSemanticAnnotation::Articulation {
                articulation,
                x,
                direction,
            } => render_articulation(body, articulation, x, placement.y_mm, direction, space),
        }
    }
    Ok(placements)
}

/// Rests of two voices that begin together on one staff would be drawn at one height and
/// overprint (a piano's lower staff ending each bar with both voices' eighth rests in
/// Tchaikovsky's op. 62 no. 4, read as one blotted rest). Engravers raise the upper voice's rest
/// and lower the other's, so each stays legible beside its own voice. Returns the voice's notes
/// with those rests moved, or `None` when nothing moves. Authored rest offsets are kept.
pub(super) fn separate_coinciding_voice_rests(
    measure: &Measure,
    voice_idx: usize,
    notes: &[Note],
    up: bool,
) -> Option<Vec<Note>> {
    const VOICE_REST_SHIFT_TENTHS: f64 = 20.0;
    let rest_onsets = |voice: &[Note]| {
        let mut onset = 0.0_f64;
        let mut starts = Vec::new();
        for note in voice {
            if note.is_rest && !note.hidden && !note.is_grace && !note.is_cue {
                starts.push(onset);
            }
            if !note.is_grace && !note.is_cue {
                onset += note.beats();
            }
        }
        starts
    };
    let others: Vec<f64> = measure
        .voices
        .iter()
        .enumerate()
        .filter(|&(index, _)| index != voice_idx)
        .flat_map(|(_, voice)| rest_onsets(voice))
        .collect();
    if others.is_empty() {
        return None;
    }
    let mut shifted = notes.to_vec();
    let mut moved = false;
    let mut onset = 0.0_f64;
    for note in &mut shifted {
        let start = onset;
        if !note.is_grace && !note.is_cue {
            onset += note.beats();
        }
        if note.is_rest
            && !note.hidden
            && !note.is_grace
            && !note.is_cue
            && note.offset_y.is_none()
            && note.relative_y.is_none()
            && others.iter().any(|at| (at - start).abs() < 1e-6)
        {
            note.offset_y = Some(if up {
                -VOICE_REST_SHIFT_TENTHS
            } else {
                VOICE_REST_SHIFT_TENTHS
            });
            moved = true;
        }
    }
    moved.then_some(shifted)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_measure_voice<'a>(
    body: &mut String,
    measure: &Measure,
    layout: &LayoutResult,
    part: usize,
    staff: usize,
    measure_idx: usize,
    row_idx: usize,
    voice_idx: usize,
    notes: &'a [Note],
    voice_slots: &[usize],
    active_voices: usize,
    total_beats: f64,
    content_x0: f32,
    content_w: f32,
    clef: &Clef,
    clef_bottom: i32,
    clef_gaps: &ClefGaps<'_>,
    ottava_shifts: &HashMap<NoteKey, i32>,
    bottom_y: f32,
    cross_frames: &HashMap<usize, CrossFrame>,
    space: f32,
    interactive: bool,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    tablature: Option<&acorde_core::TablatureConfig>,
    tablature_rhythm_display: TablatureRhythmDisplay,
    tablature_fret_mark_style: acorde_core::TablatureFretMarkStyle,
    allow_shared_alignment: bool,
    opening_accidental_offset: f32,
    prior_voice_events: &mut Vec<(f32, &'a Note, f64)>,
    note_points: &mut NotePoints,
    beam_tip_points: &mut NoteTipMap,
) -> Result<(), RenderError> {
    if notes.is_empty() {
        return Ok(());
    }
    let up = active_voices <= 1 || voice_idx.is_multiple_of(2);
    let mut xs = initial_measure_voice_positions(&VoicePositionContext {
        measure,
        notes,
        voice_slots,
        voice_idx,
        total_beats,
        content_x0,
        content_w,
        space,
        clef_gaps,
        allow_shared_alignment,
    });
    // Each note is read in the clef in effect at its beat (mid-bar changes included), and
    // drawn an octave (or two) from its sounding pitch under an 8va/8vb (15ma/15mb) line:
    // shifting the note down by n steps is reading it against a bottom line n steps higher.
    let mut own_bottoms: Vec<i32> = if measure.mid_clefs.is_empty() || tablature.is_some() {
        vec![clef_bottom; notes.len()]
    } else {
        let mut beat = 0.0;
        notes
            .iter()
            .map(|note| {
                let bottom =
                    geometry::clef_bottom_line(&measure.clef_at(clef, beat)).unwrap_or(clef_bottom);
                beat += note.beats();
                bottom
            })
            .collect()
    };
    if tablature.is_none() {
        for (note_idx, bottom) in own_bottoms.iter_mut().enumerate() {
            if let Some(shift) = ottava_shifts.get(&(part, staff, measure_idx, voice_idx, note_idx))
            {
                *bottom -= shift;
            }
        }
    }
    // A lone whole rest in an otherwise empty bar is a measure rest: engravers centre it in the
    // bar whatever the time signature.
    if let [only] = notes
        && only.is_plain_whole_rest()
        && measure
            .voices
            .iter()
            .enumerate()
            .all(|(index, voice)| index == voice_idx || voice.is_empty())
    {
        xs[0] = content_x0 + content_w / 2.0;
    }
    apply_note_horizontal_offsets(notes, &mut xs, space);
    if !measured_print_active() {
        resolve_adjacent_event_spacing(notes, &mut xs, content_x0, content_w, space);
        resolve_cross_voice_event_spacing(
            notes,
            &mut xs,
            prior_voice_events,
            content_x0,
            content_w,
            space,
            allow_shared_alignment,
        );
    }
    let mut onset = 0.0;
    prior_voice_events.extend(notes.iter().zip(xs.iter()).map(|(note, &x)| {
        let event = (x, note, onset);
        if !note.is_grace && !note.is_cue {
            onset += note.beats();
        }
        event
    }));

    // A lone voice's stems follow the engraving rule when the score does not fix them: the
    // note (or beamed group) farthest below the middle line stems up, farthest above (or on
    // it) stems down. Several voices keep up/down by voice.
    let auto_stem_notes: Vec<Note>;
    let notes: &[Note] = if active_voices <= 1 && tablature.is_none() {
        auto_stem_notes = auto_stem_directions(
            layout,
            (part, staff, measure_idx, voice_idx),
            notes,
            &own_bottoms,
        );
        &auto_stem_notes
    } else {
        notes
    };
    let (beam_tips, beam_svg, stem_dirs) = plan_measure_beams(
        layout,
        part,
        staff,
        measure_idx,
        voice_idx,
        notes,
        &xs,
        up,
        &own_bottoms,
        bottom_y,
        cross_frames,
        space,
    );
    for (&index, &tip) in &beam_tips {
        beam_tip_points.insert((part, staff, measure_idx, voice_idx, index), tip);
    }
    let kneed_notes: Vec<Note>;
    let notes: &[Note] = if stem_dirs.is_empty() {
        notes
    } else {
        kneed_notes = notes
            .iter()
            .enumerate()
            .map(|(index, note)| {
                let mut note = note.clone();
                if let Some(&stem_up) = stem_dirs.get(&index) {
                    note.stem_up = Some(stem_up);
                }
                note
            })
            .collect();
        &kneed_notes
    };
    let separated_rests: Vec<Note>;
    // Voices holding only rests do not count as active, yet their rests still meet.
    let notes: &[Note] = if measured_print_active() && tablature.is_none() {
        match separate_coinciding_voice_rests(
            measure,
            voice_idx,
            notes,
            voice_idx.is_multiple_of(2),
        ) {
            Some(shifted) => {
                separated_rests = shifted;
                let earlier_events = prior_voice_events
                    .len()
                    .saturating_sub(separated_rests.len());
                // The later voice's rest stands over (or under) the earlier one's.
                let mut onset = 0.0;
                for (index, note) in separated_rests.iter().enumerate() {
                    let start = onset;
                    if !note.is_grace && !note.is_cue {
                        onset += note.beats();
                    }
                    if note.is_rest
                        && let Some(&(x, ..)) =
                            prior_voice_events[..earlier_events]
                                .iter()
                                .find(|(_, other, at)| {
                                    other.is_rest && !other.hidden && (at - start).abs() < 1e-6
                                })
                    {
                        xs[index] = x;
                    }
                }
                &separated_rests
            }
            None => notes,
        }
    } else {
        notes
    };
    // Slurs need the true ends of ordinary stems as well as beam-attached stems.
    // Grace and cue notes are scaled around their notehead anchor.
    if tablature.is_none() {
        for (index, note) in notes.iter().enumerate() {
            if beam_tips.contains_key(&index)
                || note.is_rest
                || note.hidden
                || note.pitches.is_empty()
                || matches!(
                    note.duration,
                    Duration::Whole | Duration::Breve | Duration::Longa
                )
            {
                continue;
            }
            let stem_up = note.stem_up.unwrap_or(up);
            let (clef_bottom, staff_bottom) =
                note_staff_frame(notes, index, (own_bottoms[index], bottom_y), cross_frames);
            let far_pos = note
                .pitches
                .iter()
                .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, clef_bottom))
                .reduce(|a, b| if stem_up { a.max(b) } else { a.min(b) })
                .unwrap();
            let flag_count = match note.duration {
                Duration::Eighth => 1u8,
                Duration::Sixteenth => 2,
                Duration::ThirtySecond => 3,
                Duration::SixtyFourth => 4,
                Duration::HundredTwentyEighth => 5,
                _ => 0,
            };
            let bottom = staff_bottom + note_placement_offsets_u(note).1 * space;
            let mut tip = unbeamed_stem_tip(far_pos, bottom, space, stem_up, flag_count);
            if note.is_grace || note.is_cue {
                let anchor = note_anchor_y(note, clef_bottom, stem_up, staff_bottom, space, None);
                tip = anchor + GRACE_SCALE * (tip - anchor);
            }
            beam_tip_points.insert((part, staff, measure_idx, voice_idx, index), tip);
        }
    }
    render_measure_voice_notes(
        body,
        &mut VoiceNotesRenderContext {
            part,
            staff,
            measure_idx,
            row_idx,
            voice_idx,
            notes,
            xs: &xs,
            clef,
            own_bottoms: &own_bottoms,
            bottom_y,
            cross_frames,
            space,
            voice_stem_up: up,
            beam_tips: &beam_tips,
            interactive,
            mandatory,
            courtesy,
            opening_accidental_offset,
            tablature,
            tablature_rhythm_display,
            tablature_fret_mark_style,
            note_points,
        },
    )?;
    // Beams follow standard-notation stem tips; a tablature staff shows fret numbers (and, when
    // enabled, its own stems) instead, so pitch-positioned beams would land across the strings.
    if tablature.is_none() {
        body.push_str(&beam_svg);
    }

    render_measure_voice_tuplets(
        body,
        &TupletRenderContext {
            layout,
            part,
            staff,
            measure_idx,
            voice_idx,
            notes,
            xs: &xs,
            voice_stem_up: up,
            own_bottoms: &own_bottoms,
            bottom_y,
            space,
            beam_tips: &beam_tips,
            tablature,
        },
    );
    Ok(())
}

pub(super) struct VoiceNotesRenderContext<'a> {
    pub(super) part: usize,
    pub(super) staff: usize,
    pub(super) measure_idx: usize,
    pub(super) row_idx: usize,
    pub(super) voice_idx: usize,
    pub(super) notes: &'a [Note],
    pub(super) xs: &'a [f32],
    pub(super) clef: &'a Clef,
    pub(super) own_bottoms: &'a [i32],
    pub(super) bottom_y: f32,
    pub(super) cross_frames: &'a HashMap<usize, CrossFrame>,
    pub(super) space: f32,
    pub(super) voice_stem_up: bool,
    pub(super) beam_tips: &'a HashMap<usize, f32>,
    pub(super) interactive: bool,
    pub(super) mandatory: &'a HashMap<AccKey, i8>,
    pub(super) courtesy: &'a HashMap<AccKey, i8>,
    pub(super) opening_accidental_offset: f32,
    pub(super) tablature: Option<&'a acorde_core::TablatureConfig>,
    pub(super) tablature_rhythm_display: TablatureRhythmDisplay,
    pub(super) tablature_fret_mark_style: acorde_core::TablatureFretMarkStyle,
    pub(super) note_points: &'a mut NotePoints,
}

pub(super) fn render_measure_voice_notes(
    body: &mut String,
    context: &mut VoiceNotesRenderContext<'_>,
) -> Result<(), RenderError> {
    let VoiceNotesRenderContext {
        part,
        staff,
        measure_idx,
        row_idx,
        voice_idx,
        notes,
        xs,
        clef,
        own_bottoms,
        bottom_y,
        cross_frames,
        space,
        voice_stem_up,
        beam_tips,
        interactive,
        mandatory,
        courtesy,
        opening_accidental_offset,
        tablature,
        tablature_rhythm_display,
        tablature_fret_mark_style,
        note_points,
    } = context;
    let mut previous_technique: Option<&str> = None;
    for (note_idx, original_note) in notes.iter().enumerate() {
        // A technique text that simply continues from the previous sounding note of this voice
        // (GP "let ring", "P.M." on every beat) is shown once, at its start in the measure.
        let repeats_technique = !original_note.is_rest
            && original_note.technique_text.is_some()
            && original_note.technique_text.as_deref() == previous_technique;
        if !original_note.is_rest {
            previous_technique = original_note.technique_text.as_deref();
        }
        let suppressed;
        let note = if repeats_technique {
            let mut copy = original_note.clone();
            copy.technique_text = None;
            suppressed = copy;
            &suppressed
        } else {
            original_note
        };
        let stem_up = note.stem_up.unwrap_or(*voice_stem_up);
        // A cross-staff note is drawn on the staff it is written across to.
        let (clef_bottom, bottom_y) = note_staff_frame(
            notes,
            note_idx,
            (own_bottoms[note_idx], *bottom_y),
            cross_frames,
        );
        let (clef_bottom, bottom_y) = (&clef_bottom, &bottom_y);
        let point_y = note_anchor_y(note, *clef_bottom, stem_up, *bottom_y, *space, *tablature);
        note_points.insert(
            (*part, *staff, *measure_idx, *voice_idx, note_idx),
            (xs[note_idx], point_y, stem_up, *row_idx),
        );
        render_note(
            body,
            note,
            *part,
            *staff,
            *measure_idx,
            *voice_idx,
            note_idx,
            clef,
            *clef_bottom,
            xs[note_idx],
            *bottom_y,
            *space,
            *voice_stem_up,
            beam_tips.get(&note_idx).copied(),
            *interactive,
            mandatory,
            courtesy,
            if note_idx == 0 {
                *opening_accidental_offset
            } else {
                0.0
            },
            *tablature,
            *tablature_rhythm_display,
            *tablature_fret_mark_style,
        )?;
    }
    Ok(())
}

pub(super) struct VoicePositionContext<'a> {
    pub(super) measure: &'a Measure,
    pub(super) notes: &'a [Note],
    pub(super) voice_slots: &'a [usize],
    pub(super) voice_idx: usize,
    pub(super) total_beats: f64,
    pub(super) content_x0: f32,
    pub(super) content_w: f32,
    pub(super) space: f32,
    pub(super) clef_gaps: &'a ClefGaps<'a>,
    pub(super) allow_shared_alignment: bool,
}

/// Stem up for staff positions (0 = bottom line) whose farthest note from the middle line
/// (position 4) lies below it; a tie or the middle line itself stems down.
pub(super) fn stem_up_for_positions(positions: &[i32]) -> Option<bool> {
    let highest = positions.iter().copied().max()?;
    let lowest = positions.iter().copied().min()?;
    Some(4 - lowest > highest - 4)
}

/// For an isolated chord with equally distant outer notes, compare the next outer pair.
/// This is deliberately separate from a beam's group direction.
pub(super) fn stem_up_for_chord(positions: &[i32]) -> Option<bool> {
    let mut ordered = positions.to_vec();
    ordered.sort_unstable();
    let (mut low, mut high) = (0, ordered.len().checked_sub(1)?);
    while low < high {
        match (4 - ordered[low]).cmp(&(ordered[high] - 4)) {
            std::cmp::Ordering::Greater => return Some(true),
            std::cmp::Ordering::Less => return Some(false),
            std::cmp::Ordering::Equal => {
                low += 1;
                high -= 1;
            }
        }
    }
    Some(ordered[low] < 4)
}

/// `notes` with each stem left open by the score set by [`stem_up_for_positions`], a beamed
/// group taking one direction from all its notes. Rests, grace, unpitched and cross-staff notes, and
/// groups with an authored stem, are left as they are.
pub(super) fn auto_stem_directions(
    layout: &LayoutResult,
    (part, staff, measure_idx, voice_idx): (usize, usize, usize, usize),
    notes: &[Note],
    own_bottoms: &[i32],
) -> Vec<Note> {
    let positions = |index: usize| -> Vec<i32> {
        notes[index]
            .pitches
            .iter()
            .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, own_bottoms[index]))
            .collect()
    };
    let open = |note: &Note| {
        note.stem_up.is_none()
            && !note.is_rest
            && !note.is_grace
            && !note.is_unpitched
            && note.cross_staff.is_none()
            && !note.pitches.is_empty()
    };
    let mut directions: Vec<Option<bool>> = (0..notes.len())
        .map(|index| {
            if open(&notes[index]) {
                stem_up_for_chord(&positions(index))
            } else {
                None
            }
        })
        .collect();
    for group in layout.beam_groups.iter().filter(|group| {
        group.part == part
            && group.staff == staff
            && group.measure == measure_idx
            && group.voice == voice_idx
    }) {
        let members: Vec<usize> = group
            .note_indices
            .iter()
            .copied()
            .filter(|&index| index < notes.len() && !notes[index].is_rest)
            .collect();
        if members.is_empty()
            || members
                .iter()
                .any(|&index| notes[index].stem_up.is_none() && !open(&notes[index]))
        {
            continue;
        }
        let authored = members
            .iter()
            .filter_map(|&index| notes[index].stem_up)
            .collect::<Vec<_>>();
        if authored.iter().any(|&up| up != authored[0]) {
            // Explicit mixed directions may describe a cross-staff or kneed beam.
            continue;
        }
        let direction = authored.first().copied().or_else(|| {
            let all: Vec<i32> = members.iter().flat_map(|&index| positions(index)).collect();
            stem_up_for_positions(&all)
        });
        for index in members {
            if open(&notes[index]) {
                directions[index] = direction;
            }
        }
    }
    notes
        .iter()
        .zip(directions)
        .map(|(note, direction)| {
            let mut note = note.clone();
            if let Some(up) = direction {
                note.stem_up = Some(up);
            }
            note
        })
        .collect()
}

/// Display sounding pitches at their written positions under staff-wide ottava lines.
pub(super) fn ottava_display_shifts(score: &Score) -> HashMap<NoteKey, i32> {
    let mut shifts = HashMap::new();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for ((measure, voice, note), octaves) in
                acorde_core::staff_ottava_octave_shifts(staff, &score.settings.time_signature)
            {
                shifts.insert(
                    (part_index, staff_index, measure, voice, note),
                    -7 * i32::from(octaves),
                );
            }
        }
    }
    shifts
}

/// Mid-bar clef changes anywhere in a bar's column: each opens a gap of `width` px at its
/// offset (beats), taken from the rhythmic spacing of the whole bar.
pub(super) struct ClefGaps<'a> {
    pub(super) offsets: &'a [f64],
    pub(super) width: f32,
    /// Column-wide (beat, offset px) knots that replace proportional spacing in a bar with
    /// lyrics; empty otherwise.
    pub(super) knots: &'a [(f64, f32)],
}

impl ClefGaps<'_> {
    /// x of a beat in a bar whose content spans `x0..x0 + w`.
    pub(super) fn x(&self, x0: f32, w: f32, total_beats: f64, beat: f64) -> f32 {
        if let Some(index) = self.knots.iter().rposition(|knot| knot.0 <= beat + 1e-9) {
            let (left_beat, left_x) = self.knots[index];
            let (right_beat, right_x) = self
                .knots
                .get(index + 1)
                .copied()
                .unwrap_or((total_beats, w));
            let span = right_beat - left_beat;
            let t = if span > 1e-9 {
                ((beat - left_beat) / span) as f32
            } else {
                0.0
            };
            return x0 + left_x + (right_x - left_x) * t.clamp(0.0, 1.0);
        }
        let gaps = self.offsets.len() as f32 * self.width;
        let before = self
            .offsets
            .iter()
            .filter(|&&offset| offset <= beat + 1e-9)
            .count() as f32;
        x0 + (w - gaps) * (beat / total_beats) as f32 + before * self.width
    }
}
