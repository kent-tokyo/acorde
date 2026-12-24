use super::*;

// ── staff / state collection ─────────────────────────────────────────────────────

/// Compute page breathing room from the actual score content. The historical constants remain
/// minimums for ordinary scores, while extreme ledger lines and stems expand the page instead
/// of being clipped by a fixed margin.
pub(super) fn content_margins(
    score: &Score,
    layout: &LayoutResult,
    staff_refs: &[(usize, usize)],
) -> (f32, f32) {
    let mut top = if measured_print_active() {
        2.5
    } else {
        TOP_MARGIN_U
    };
    let mut bottom = if measured_print_active() {
        2.0
    } else {
        BOTTOM_MARGIN_U
    };
    for &(part, staff) in staff_refs {
        let Ok(clef_bottom) = geometry::clef_bottom_line(&score.parts[part].staves[staff].clef)
        else {
            continue;
        };
        for measure in &score.parts[part].staves[staff].measures {
            if !measure.timed_dynamics.is_empty() {
                top = top.max(4.8);
                bottom = bottom.max(4.8);
            }
            let active_voices = measure
                .voices
                .iter()
                .filter(|voice| voice.iter().any(|note| !note.is_rest))
                .count();
            for (voice_index, voice) in measure.voices.iter().enumerate() {
                let voice_stem_up = active_voices <= 1 || voice_index.is_multiple_of(2);
                for note in voice {
                    let (note_top, note_bottom) =
                        note_vertical_margins(note, clef_bottom, voice_stem_up);
                    top = top.max(note_top);
                    bottom = bottom.max(note_bottom);
                }
            }
            let has_above_note_annotations = measure
                .voices
                .iter()
                .flat_map(|voice| voice.iter())
                .any(|note| note_annotation_lane_extents(note, true).0 > 0.0);
            let has_below_note_annotations = measure
                .voices
                .iter()
                .flat_map(|voice| voice.iter())
                .any(|note| note_annotation_lane_extents(note, false).1 > 0.0);
            let mut above_texts = 0usize;
            let mut below_texts = 0usize;
            for styled in measure_text_entries(measure) {
                let offset_y = measure_text_offset_y_tenths(&styled) as f32 / 10.0;
                let below = measure_text_below(
                    &styled,
                    default_expression_below(score, part, staff, measure),
                );
                if below {
                    bottom = bottom.max(
                        3.2 + below_texts as f32 * 0.95
                            + offset_y
                            + if has_below_note_annotations { 1.0 } else { 0.0 },
                    );
                    below_texts += 1;
                } else {
                    top = top.max(
                        3.2 + above_texts as f32 * 0.95 - offset_y
                            + if has_above_note_annotations { 1.0 } else { 0.0 },
                    );
                    above_texts += 1;
                }
            }
        }
    }
    for group in &layout.beam_groups {
        if measured_print_active() && !staff_refs.contains(&(group.part, group.staff)) {
            continue;
        }
        let Some(part) = score.parts.get(group.part) else {
            continue;
        };
        let Some(staff) = part.staves.get(group.staff) else {
            continue;
        };
        let Some(measure) = staff.measures.get(group.measure) else {
            continue;
        };
        let Some(notes) = measure.voices.get(group.voice) else {
            continue;
        };
        let Ok(clef_bottom) = geometry::clef_bottom_line(&staff.clef) else {
            continue;
        };
        let valid_indices: Vec<usize> = group
            .note_indices
            .iter()
            .copied()
            .filter(|&index| index < notes.len() && !notes[index].is_grace && !notes[index].is_cue)
            .collect();
        if valid_indices.len() < 2 {
            continue;
        }
        let total_beats =
            staff_facts::measure_beats(staff, group.measure, &score.settings.time_signature);
        if !total_beats.is_finite() || total_beats <= 0.0 {
            continue;
        }
        let mut beat_pos = 0.0f64;
        let mut normalized_positions = vec![0.0f32; notes.len()];
        for (index, note) in notes.iter().enumerate() {
            normalized_positions[index] = (beat_pos / total_beats) as f32;
            beat_pos += note.beats();
        }
        let xs: Vec<f32> = valid_indices
            .iter()
            .map(|&index| normalized_positions[index])
            .collect();
        let durations: Vec<Duration> = valid_indices
            .iter()
            .map(|&index| notes[index].duration.clone())
            .collect();
        let active_voices = measure
            .voices
            .iter()
            .filter(|voice| voice.iter().any(|note| !note.is_rest))
            .count();
        let voice_stem_up = active_voices <= 1 || group.voice.is_multiple_of(2);
        let stem_up = valid_indices
            .iter()
            .find_map(|&index| notes[index].stem_up)
            .unwrap_or(voice_stem_up);
        let attach_ys: Vec<f32> = valid_indices
            .iter()
            .map(|&index| {
                let note = &notes[index];
                let positions = note
                    .pitches
                    .iter()
                    .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, clef_bottom));
                // The beam must clear the chord head nearest the beam, while the
                // visible stem starts at the opposite outer head.
                let outer = if stem_up {
                    positions.max().unwrap_or(0)
                } else {
                    positions.min().unwrap_or(0)
                };
                geometry::position_y(outer, 1.0) + note_placement_offsets_u(note).1
            })
            .collect();
        let (beam_min, beam_max) = beams::vertical_extents(&durations, &xs, &attach_ys, stem_up);
        // Beam coordinates are relative to the bottom staff line. The measured
        // reservation starts at the top line, four spaces above that origin.
        let above_staff = -beam_min
            - if measured_print_active() {
                staff_height_u(score, group.part, group.staff)
            } else {
                0.0
            };
        top = top.max(above_staff);
        bottom = bottom.max(beam_max);
    }
    (top, bottom)
}

/// Compute the base annotation lanes required by one note before span-specific margins.
pub(super) fn note_annotation_margins(note: &Note, voice_stem_up: bool) -> (f32, f32) {
    // Note-attached annotations are emitted at fixed staff-space offsets; font ascent and line
    // wrapping remain a host responsibility.
    let mut top = if measured_print_active() {
        0.0_f32
    } else {
        5.5
    };
    let mut bottom = if measured_print_active() {
        0.0_f32
    } else {
        4.5
    };
    if note.chord_symbol.is_some() {
        top = top.max(6.4);
    }
    if note.dynamic.is_some() {
        top = top.max(4.8);
        bottom = bottom.max(4.8);
    }
    for (verse, lyric) in note.lyric.iter().map(|lyric| (1, lyric)).chain(
        note.additional_lyrics
            .iter()
            .map(|entry| (entry.verse, &entry.lyric)),
    ) {
        let extent = 6.7 + lyric_verse_spacing_u() * f32::from(verse - 1);
        if measured_print_active() && lyric.placement_above == Some(true) {
            top = top.max(extent);
        } else {
            bottom = bottom.max(extent);
        }
    }
    if note.technique_text.is_some()
        || note.guitar_technique.is_some()
        || note.fingering.is_some()
        || !note.fingerings.is_empty()
    {
        if note.technique_text.is_some() {
            if note.stem_up.unwrap_or(voice_stem_up) {
                top = top.max(7.2);
            } else {
                bottom = bottom.max(7.2);
            }
        } else if note.fingering.is_some() || !note.fingerings.is_empty() {
            if note.stem_up.unwrap_or(voice_stem_up) {
                bottom = bottom.max(5.2);
            } else {
                top = top.max(7.6);
            }
        } else {
            top = top.max(2.6);
        }
    }
    if note.pitches.iter().any(|pitch| pitch.microtone_cents != 0) {
        top = top.max(3.9);
    }
    if note.visible_articulations().next().is_some() {
        let extent = 2.0 + note.visible_articulations().count().saturating_sub(1) as f32;
        if note.stem_up.unwrap_or(voice_stem_up) {
            top = top.max(extent);
        } else {
            bottom = bottom.max(extent);
        }
    }
    (top, bottom)
}

/// Compute the top and bottom breathing room required by one note and its attached notation.
/// Keeping this policy in one helper makes the page-margin traversal independent of the many
/// annotation kinds emitted by `render_note` while preserving the renderer's fixed-space bounds.
pub(super) fn note_vertical_margins(
    note: &Note,
    clef_bottom: i32,
    voice_stem_up: bool,
) -> (f32, f32) {
    let positions: Vec<i32> = note
        .pitches
        .iter()
        .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, clef_bottom))
        .collect();
    let max_position = positions.iter().copied().max().unwrap_or(0);
    let min_position = positions.iter().copied().min().unwrap_or(0);
    // Page breathing room is reserved once by content_margins. A measured
    // note contributes its ink reach, rather than another full page margin
    // on top of each ledger-line excursion.
    let head_top = if measured_print_active() { 0.65 } else { 5.5 };
    let head_bottom = if measured_print_active() { 0.65 } else { 4.5 };
    let mut top = positions
        .iter()
        .copied()
        .map(|position| head_top + ((position - 8).max(0) as f32 / 2.0))
        .fold(head_top, f32::max);
    let mut bottom = positions
        .iter()
        .copied()
        .map(|position| head_bottom + ((-position).max(0) as f32 / 2.0))
        .fold(head_bottom, f32::max);

    let (mut annotation_top, mut annotation_bottom) = note_annotation_margins(note, voice_stem_up);
    if note.hairpin_start.is_some() || note.hairpin_end {
        annotation_top = annotation_top.max(4.8);
        annotation_bottom = annotation_bottom.max(4.8);
    }
    if note.ottava_start.is_some() || note.ottava_end {
        annotation_top = annotation_top.max(6.5);
        annotation_bottom = annotation_bottom.max(2.4);
    }
    if note.pedal_start || note.pedal_end {
        annotation_bottom = annotation_bottom.max(3.6);
    }
    if note.slur_start
        || note.slur_end
        || note.glissando_start
        || note.glissando_end
        || note.trill_line_start
        || note.trill_line_end
    {
        annotation_top = annotation_top.max(1.8);
        annotation_bottom = annotation_bottom.max(1.8);
    }
    let (lane_top, lane_bottom) = note_annotation_lane_extents(note, voice_stem_up);
    annotation_top = annotation_top.max(lane_top);
    annotation_bottom = annotation_bottom.max(lane_bottom);

    if !note.is_rest
        && !matches!(
            note.duration,
            acorde_core::Duration::Whole
                | acorde_core::Duration::Breve
                | acorde_core::Duration::Longa
        )
    {
        let stem_up = note.stem_up.unwrap_or(voice_stem_up);
        let flag_count = match note.duration {
            acorde_core::Duration::Eighth => 1,
            acorde_core::Duration::Sixteenth => 2,
            acorde_core::Duration::ThirtySecond => 3,
            acorde_core::Duration::SixtyFourth => 4,
            acorde_core::Duration::HundredTwentyEighth => 5,
            _ => 0,
        };
        // Matches the unbeamed stem: 3.5 spaces, plus 0.75 per flag beyond two.
        let flag_extent = 3.5 + (flag_count as usize).saturating_sub(2) as f32 * 0.75 + 0.25;
        let beam_levels: u8 = match note.duration {
            acorde_core::Duration::Eighth => 1,
            acorde_core::Duration::Sixteenth => 2,
            acorde_core::Duration::ThirtySecond => 3,
            acorde_core::Duration::SixtyFourth => 4,
            acorde_core::Duration::HundredTwentyEighth => 5,
            _ => 0,
        };
        let beam_extent =
            glyphs::DEFAULT_STEM_LEN_U + beam_levels.saturating_sub(1) as f32 * 0.9 + 0.25;
        let stem_extent = flag_extent.max(beam_extent);
        if stem_up {
            top = top.max(stem_extent + ((min_position - 8).max(0) as f32 / 2.0));
        } else {
            bottom = bottom.max(stem_extent + ((-max_position).max(0) as f32 / 2.0));
        }
    }
    top = top.max(annotation_top + ((max_position - 8).max(0) as f32 / 2.0));
    bottom = bottom.max(annotation_bottom + ((-min_position).max(0) as f32 / 2.0));
    let (_, offset_y) = note_placement_offsets_u(note);
    if offset_y < 0.0 {
        top += -offset_y;
    } else {
        bottom += offset_y;
    }
    (top, bottom)
}

/// Return the authored MusicXML note offsets in staff-space units. Validation guarantees that
/// the f64 values are finite and representable as f32 before this geometry path is reached.
pub(super) fn note_placement_offsets_u(note: &Note) -> (f32, f32) {
    (
        ((note.offset_x.unwrap_or(0.0) + note.relative_x.unwrap_or(0.0)) as f32) / 10.0,
        ((note.offset_y.unwrap_or(0.0)
            + if note.is_rest {
                -note.relative_y.unwrap_or(0.0)
            } else {
                note.relative_y.unwrap_or(0.0)
            }) as f32)
            / 10.0,
    )
}

/// Apply authored horizontal offsets before spacing and connector coordinates are resolved.
pub(super) fn apply_note_horizontal_offsets(notes: &[Note], xs: &mut [f32], space: f32) {
    for (note, x) in notes.iter().zip(xs.iter_mut()) {
        *x += note_placement_offsets_u(note).0 * space;
    }
}

/// Return the vertical extent of one staff in staff-space units. Tablature can use more than
/// the canonical five notation lines; reserving that extra line height prevents tab systems
/// from overlapping the following staff or their system barline.
pub(super) fn staff_height_u(score: &Score, part: usize, staff: usize) -> f32 {
    let staff_ref = &score.parts[part].staves[staff];
    let line_height = f32::from(staff_line_count(staff_ref).saturating_sub(1))
        * staff_ref.presentation.line_distance;
    line_height.max(STAFF_HEIGHT_U) + tablature_top_clearance_u(staff_ref)
}

/// Resolve the visible line count without making a renderer infer tablature
/// semantics. Tablature's string configuration is the source of truth for its
/// physical line count; every other staff uses its presentation setting.
pub(super) fn staff_line_count(staff: &acorde_core::Staff) -> u8 {
    staff
        .tablature
        .as_ref()
        .map_or(staff.presentation.lines, |tab| tab.lines)
        .clamp(1, 64)
}

/// Reserve space above a tablature staff for annotations that are intentionally drawn above
/// the highest string. The line geometry itself is still determined by the configured string
/// count; this extra clearance prevents fret labels, techniques, bends, and microtone markers
/// from colliding with the preceding staff or system boundary.
pub(super) fn tablature_top_clearance_u(staff: &acorde_core::Staff) -> f32 {
    let Some(_tab) = staff.tablature.as_ref() else {
        return 0.0;
    };
    let mut clearance = 0.0_f32;
    for measure in &staff.measures {
        let active_voices = measure
            .voices
            .iter()
            .filter(|voice| voice.iter().any(|note| !note.is_rest))
            .count();
        for (voice_index, voice) in measure.voices.iter().enumerate() {
            let voice_stem_up = active_voices <= 1 || voice_index.is_multiple_of(2);
            for note in voice {
                let (annotation_top, _) = note_annotation_lane_extents(note, voice_stem_up);
                clearance = clearance.max(annotation_top);
                if note.fingering.is_some() || !note.fingerings.is_empty() {
                    clearance = clearance.max(2.7);
                }
                if note.technique_text.is_some() || note.guitar_technique.is_some() {
                    clearance = clearance.max(1.8);
                }
                if note.pitches.iter().any(|pitch| pitch.microtone_cents != 0) {
                    clearance = clearance.max(3.8);
                }
                if matches!(
                    note.guitar_technique,
                    Some(acorde_core::GuitarTechnique::Bend)
                ) {
                    clearance = clearance.max(2.8);
                }
            }
        }
    }
    clearance
}

/// Expand breathing room for measure-level annotations and first-system part labels. Font-width
/// aware line breaking remains host work, but explicit offsets must not move text outside the
/// renderer's own SVG viewBox.
/// Measures that open (`first`) and close (`last`) a system row. Only content in those measures can
/// reach past the system's left or right edge, so only they widen the page margins.
pub(super) struct RowEdges {
    pub(super) first: std::collections::HashSet<usize>,
    pub(super) last: std::collections::HashSet<usize>,
}

impl RowEdges {
    pub(super) fn from_layout(layout: &acorde_layout::LayoutResult) -> Self {
        let mut edges = Self {
            first: Default::default(),
            last: Default::default(),
        };
        for row in &layout.rows {
            if let (Some(first), Some(last)) =
                (row.measure_indices.first(), row.measure_indices.last())
            {
                edges.first.insert(*first);
                edges.last.insert(*last);
            }
        }
        edges
    }
}

pub(super) fn content_horizontal_margins(
    score: &Score,
    staff_refs: &[(usize, usize)],
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    edges: Option<&RowEdges>,
) -> (f32, f32) {
    let profile = horizontal_margin_profile(score, staff_refs, mandatory, courtesy);
    let fold = |base: f32, values: &[f32], selected: Option<&std::collections::HashSet<usize>>| {
        values
            .iter()
            .enumerate()
            .filter(|(index, _)| selected.is_none_or(|set| set.contains(index)))
            .map(|(_, value)| *value)
            .fold(base, f32::max)
    };
    (
        fold(
            profile.left_u,
            &profile.row_start_left_u,
            edges.map(|e| &e.first),
        ),
        fold(
            profile.right_u,
            &profile.row_end_right_u,
            edges.map(|e| &e.last),
        ),
    )
}

/// Horizontal content margins split into the part shared by every system and the
/// extra room a measure needs when it starts or ends a system.
pub(super) struct HorizontalMarginProfile {
    /// Left margin every system needs (labels, braces).
    pub(super) left_u: f32,
    /// Right margin every system needs.
    pub(super) right_u: f32,
    /// Left margin required when a system starts at each measure.
    pub(super) row_start_left_u: Vec<f32>,
    /// Right margin required when a system ends at each measure.
    pub(super) row_end_right_u: Vec<f32>,
}

/// Measured-print margins: shared left/right plus each measure's extra left room
/// when it starts a system.
pub(crate) struct MeasuredRowMargins {
    pub(crate) left_u: f32,
    pub(crate) right_u: f32,
    pub(super) row_start_left_u: Vec<f32>,
}

impl MeasuredRowMargins {
    /// Extra left room beyond the shared margin when a system starts at `measure`.
    pub(crate) fn row_start_extra_u(&self, measure: usize) -> f32 {
        self.row_start_left_u
            .get(measure)
            .map_or(0.0, |left| (left - self.left_u).max(0.0))
    }
}

pub(super) fn measured_row_start_margins_u(
    score: &Score,
    staff_refs: &[(usize, usize)],
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> MeasuredRowMargins {
    let profile = horizontal_margin_profile(score, staff_refs, mandatory, courtesy);
    MeasuredRowMargins {
        left_u: profile.left_u,
        // A row's last measure is only known after breaking, so keep the widest
        // right overhang on every system.
        right_u: profile
            .row_end_right_u
            .iter()
            .copied()
            .fold(profile.right_u, f32::max),
        row_start_left_u: profile.row_start_left_u,
    }
}

pub(super) fn horizontal_margin_profile(
    score: &Score,
    staff_refs: &[(usize, usize)],
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> HorizontalMarginProfile {
    let measure_count = staff_refs
        .iter()
        .map(|&(part, staff)| score.parts[part].staves[staff].measures.len())
        .max()
        .unwrap_or(0);
    let mut lefts = vec![0.0_f32; measure_count];
    let mut rights = vec![0.0_f32; measure_count];
    let mut left = LEFT_MARGIN_U;
    let right = RIGHT_MARGIN_U;
    let has_brace = score
        .part_groups
        .iter()
        .any(|group| group.symbol == acorde_core::PartGroupSymbol::Brace)
        || score.parts.iter().any(|part| {
            implicit_piano_brace(part)
                || part
                    .staff_groups
                    .iter()
                    .any(|group| group.symbol == acorde_core::PartGroupSymbol::Brace)
        });
    if has_brace {
        // The wider brace must remain inside the SVG even without a part label.
        left = left.max(2.3);
    }
    for &(part, staff) in staff_refs {
        let tablature = score.parts[part].staves[staff].tablature.as_ref();
        let short_name = score.parts[part].short_name.trim();
        if !short_name.is_empty()
            && !score.parts[part].short_name_hidden
            && (!measured_print_active() || score.part_groups.iter().any(|g| g.first_part == part))
        {
            // The renderer intentionally does not resolve a host font here. Reserve a
            // conservative, deterministic estimate for the first-system part label so the
            // label and connector cannot be placed outside the SVG viewBox.
            let label_width_u = short_name.chars().count() as f32 * 0.42;
            left = left.max(LEFT_MARGIN_U + 0.35 + label_width_u + 0.25);
        }
        for (measure_index, measure) in score.parts[part].staves[staff].measures.iter().enumerate()
        {
            let (row_first, row_last) = (true, true);
            let Ok(clef_bottom) = geometry::clef_bottom_line(&score.parts[part].staves[staff].clef)
            else {
                continue;
            };
            for (voice_index, voice) in measure.voices.iter().enumerate() {
                for (note_index, note) in voice.iter().enumerate() {
                    // Only a bar's opening event can overhang a row's left edge, and only its
                    // closing event the right edge.
                    let at_left = row_first && note_index == 0;
                    let at_right = row_last && note_index + 1 == voice.len();
                    let annotation_half_width = if measured_print_active() {
                        0.0
                    } else {
                        note_annotation_width_u(note) / 2.0
                    };
                    let (offset_x, _) = note_placement_offsets_u(note);
                    let note_half_width = annotation_half_width.max(0.7);
                    if offset_x < 0.0 {
                        if at_left {
                            lefts[measure_index] =
                                lefts[measure_index].max(-offset_x + note_half_width);
                        }
                    } else if at_right {
                        rights[measure_index] =
                            rights[measure_index].max(offset_x + note_half_width);
                    }
                    if annotation_half_width > 0.0 {
                        let annotation_extent = annotation_half_width + MEASURE_PAD_U;
                        if at_left {
                            lefts[measure_index] = lefts[measure_index].max(annotation_extent);
                        }
                        if at_right {
                            rights[measure_index] = rights[measure_index].max(annotation_extent);
                        }
                    }
                    if tablature.is_some() {
                        let positions = if !note.tab_positions.is_empty() {
                            note.tab_positions.as_slice()
                        } else {
                            note.tab_position.as_slice()
                        };
                        if !positions.is_empty() {
                            let width = positions
                                .iter()
                                .map(|position| tab_fret_metrics(position.fret).advance_units)
                                .sum::<f32>()
                                + tab_fret_metrics(0).side_gap_units
                                    * positions.len().saturating_sub(1) as f32;
                            let half_width = width / 2.0 + 0.25;
                            if at_left {
                                lefts[measure_index] = lefts[measure_index].max(half_width);
                            }
                            if at_right {
                                rights[measure_index] = rights[measure_index].max(half_width);
                            }
                        }
                    }
                    if measured_print_active() && offset_x >= 0.0 {
                        continue;
                    }
                    let has_accidentals: Vec<bool> = note
                        .pitches
                        .iter()
                        .enumerate()
                        .map(|(pitch_index, pitch)| {
                            pitch.alter != 0
                                || mandatory.contains_key(&(
                                    part,
                                    staff,
                                    measure_index,
                                    voice_index,
                                    note_index,
                                    pitch_index,
                                ))
                                || courtesy.contains_key(&(
                                    part,
                                    staff,
                                    measure_index,
                                    voice_index,
                                    note_index,
                                    pitch_index,
                                ))
                        })
                        .collect();
                    if !at_left
                        || note.pitches.is_empty()
                        || !has_accidentals.iter().any(|&present| present)
                    {
                        continue;
                    }
                    let positions: Vec<i32> = note
                        .pitches
                        .iter()
                        .map(|pitch| {
                            geometry::staff_position(&pitch.step, pitch.octave, clef_bottom)
                        })
                        .collect();
                    let accidental_widths: Vec<f32> = note
                        .pitches
                        .iter()
                        .enumerate()
                        .map(|(pitch_index, pitch)| {
                            let key = (
                                part,
                                staff,
                                measure_index,
                                voice_index,
                                note_index,
                                pitch_index,
                            );
                            mandatory
                                .get(&key)
                                .or_else(|| courtesy.get(&key))
                                .copied()
                                .or((pitch.alter != 0).then_some(pitch.alter))
                                .map_or(0.0, glyphs::accidental_width_u)
                        })
                        .collect();
                    let accidental_offsets =
                        chord_accidental_offsets(&positions, &has_accidentals, &accidental_widths);
                    for (pitch_index, &has_accidental) in has_accidentals.iter().enumerate() {
                        if !has_accidental {
                            continue;
                        }
                        let width = glyphs::accidental_width_u(note.pitches[pitch_index].alter);
                        lefts[measure_index] = lefts[measure_index].max(
                            glyphs::NOTEHEAD_RX_U
                                + 0.18
                                + accidental_offsets[pitch_index]
                                + width
                                + 0.35,
                        );
                    }
                }
            }
            for styled in measure_text_entries(measure) {
                let offset_x = (styled.offset_x.unwrap_or(0.0) + styled.relative_x.unwrap_or(0.0))
                    as f32
                    / 10.0;
                let text_width = measure_text_width_u(&styled.text);
                // Measured print clamps a beat-anchored word into its measure, so an
                // authored leftward offset must not indent the whole system to make room.
                if row_first && !measured_print_active() {
                    lefts[measure_index] = lefts[measure_index].max(MEASURE_PAD_U - offset_x);
                    if offset_x < 0.0 {
                        lefts[measure_index] = lefts[measure_index].max(LEFT_MARGIN_U - offset_x);
                    }
                }
                if row_last && !measured_print_active() {
                    rights[measure_index] =
                        rights[measure_index].max(MEASURE_PAD_U + text_width + offset_x);
                    if offset_x >= 0.0 {
                        rights[measure_index] =
                            rights[measure_index].max(RIGHT_MARGIN_U + offset_x);
                    }
                }
            }
        }
    }
    HorizontalMarginProfile {
        left_u: left,
        right_u: right,
        row_start_left_u: lefts,
        row_end_right_u: rights,
    }
}
