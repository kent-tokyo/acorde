use super::*;

// ── staff lines / barlines ───────────────────────────────────────────────────────

pub(super) fn write_staff_lines(
    body: &mut String,
    x1: f32,
    x2: f32,
    bottom_y: f32,
    space: f32,
    line_count: u8,
    line_distance: f32,
) {
    body.push_str(r#"<g class="acorde-staff">"#);
    for line in 0..usize::from(line_count) {
        let y = bottom_y - line as f32 * line_distance * space;
        let _ = write!(
            body,
            r#"<line class="acorde-staff-line" x1="{x1}" y1="{y}" x2="{x2}" y2="{y}" stroke="black" stroke-width="{sw}"/>"#,
            x1 = f(x1),
            x2 = f(x2),
            y = f(y),
            sw = f(0.06 * space)
        );
    }
    body.push_str("</g>");
}

/// Whether the source groups connect two consecutive visible staves. A containing
/// part group can connect several parts; a staff group connects within one part.
pub(super) fn barline_staves_connected(
    score: &Score,
    a: (usize, usize),
    b: (usize, usize),
) -> bool {
    if score
        .part_groups
        .iter()
        .any(|group| group.barlines_connect && group.first_part <= a.0 && b.0 <= group.last_part)
    {
        return true;
    }
    if a.0 != b.0 {
        return false;
    }
    let part = &score.parts[a.0];
    part.staff_groups
        .iter()
        .any(|group| group.barlines_connect && group.first_staff <= a.1 && b.1 <= group.last_staff)
        || (part.staff_groups.is_empty() && implicit_piano_brace(part))
}

pub(super) struct StaffBarlineRun {
    pub(super) kind: Barline,
    pub(super) last_staff: (usize, usize),
    pub(super) ranges: Vec<(f32, f32)>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn write_grouped_barlines(
    body: &mut String,
    score: &Score,
    staff_refs: &[(usize, usize)],
    visible: &[bool],
    ranges: &[(f32, f32)],
    measure_index: usize,
    left: bool,
    x: f32,
    space: f32,
) -> Result<(), RenderError> {
    let mut pending: Option<StaffBarlineRun> = None;
    let flush = |body: &mut String, run: StaffBarlineRun| {
        if let (Some(first), Some(last)) = (run.ranges.first(), run.ranges.last()) {
            write_barline(body, &run.kind, x, first.0, last.1, &run.ranges, space);
        }
    };
    for (index, &(part_index, staff_index)) in staff_refs.iter().enumerate() {
        if !visible[index] {
            continue;
        }
        let measure = score
            .parts
            .get(part_index)
            .and_then(|p| p.staves.get(staff_index))
            .and_then(|s| s.measures.get(measure_index))
            .ok_or_else(|| RenderError::InvalidLayout {
                reason: "barline refers to a missing measure".into(),
            })?;
        let kind = if left {
            &measure.barline_left
        } else {
            &measure.barline_right
        };
        if *kind == Barline::Invisible || (left && *kind == Barline::Normal) {
            if let Some(run) = pending.take() {
                flush(body, run);
            }
            continue;
        }
        let staff = (part_index, staff_index);
        if let Some(run) = pending.as_mut()
            && run.kind == *kind
            && barline_staves_connected(score, run.last_staff, staff)
        {
            run.last_staff = staff;
            run.ranges.push(ranges[index]);
        } else {
            if let Some(run) = pending.take() {
                flush(body, run);
            }
            pending = Some(StaffBarlineRun {
                kind: kind.clone(),
                last_staff: staff,
                ranges: vec![ranges[index]],
            });
        }
    }
    if let Some(run) = pending {
        flush(body, run);
    }
    Ok(())
}

pub(super) fn write_barline(
    body: &mut String,
    kind: &Barline,
    x: f32,
    top_y: f32,
    bottom_y: f32,
    repeat_dot_ranges: &[(f32, f32)],
    space: f32,
) {
    match kind {
        Barline::Invisible => {}
        Barline::Normal => body.push_str(&glyphs::barline(x, top_y, bottom_y, space, false)),
        Barline::Double => {
            body.push_str(&glyphs::barline(
                x - 0.15 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            body.push_str(&glyphs::barline(
                x + 0.1 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
        }
        Barline::Final => {
            body.push_str(&glyphs::barline(
                x - 0.2 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            body.push_str(&glyphs::barline(
                x + 0.05 * space,
                top_y,
                bottom_y,
                space,
                true,
            ));
        }
        Barline::Dashed | Barline::Dotted => {
            let dash = if matches!(kind, Barline::Dashed) {
                "6,4"
            } else {
                "1.5,3"
            };
            let _ = write!(
                body,
                r#"<line class="acorde-barline" x1="{x}" y1="{y1}" x2="{x}" y2="{y2}" stroke="black" stroke-width="{sw}" stroke-dasharray="{dash}"/>"#,
                x = f(x),
                y1 = f(top_y),
                y2 = f(bottom_y),
                sw = f(0.09 * space)
            );
        }
        Barline::RepeatStart => {
            body.push_str(&glyphs::barline(x, top_y, bottom_y, space, true));
            body.push_str(&glyphs::barline(
                x + 0.4 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            write_repeat_dots(body, x + 0.8 * space, repeat_dot_ranges, space);
        }
        Barline::RepeatEnd => {
            write_repeat_dots(body, x - 0.8 * space, repeat_dot_ranges, space);
            body.push_str(&glyphs::barline(
                x - 0.4 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            body.push_str(&glyphs::barline(x, top_y, bottom_y, space, true));
        }
        Barline::RepeatBoth => {
            write_repeat_dots(body, x - 0.8 * space, repeat_dot_ranges, space);
            body.push_str(&glyphs::barline(
                x - 0.4 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            body.push_str(&glyphs::barline(x, top_y, bottom_y, space, true));
            body.push_str(&glyphs::barline(
                x + 0.4 * space,
                top_y,
                bottom_y,
                space,
                false,
            ));
            write_repeat_dots(body, x + 0.8 * space, repeat_dot_ranges, space);
        }
        _ => {}
    }
}

pub(super) fn write_repeat_dots(
    body: &mut String,
    x: f32,
    staff_ranges: &[(f32, f32)],
    space: f32,
) {
    for &(top_y, bottom_y) in staff_ranges {
        let mid = (top_y + bottom_y) / 2.0;
        body.push_str(r#"<g class="acorde-repeat-dots">"#);
        // A repeat dot must remain distinct from the neighbouring thin line at
        // print size. Its diameter is larger than a duration augmentation dot.
        body.push_str(&glyphs::augmentation_dot(x, mid - 0.5 * space, 1.5 * space));
        body.push_str(&glyphs::augmentation_dot(x, mid + 0.5 * space, 1.5 * space));
        body.push_str("</g>");
    }
}

// ── measure content ──────────────────────────────────────────────────────────────

// Two simultaneous single-note voices need separate accidental columns even when their
// noteheads share a rhythmic column. Keep this narrow until chord, grace and cross-staff
// accidental geometry can be solved together.
pub(super) fn opening_voice_accidental_offsets(
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> [f32; 4] {
    let mut offsets = [0.0; 4];
    let voices: Vec<_> = measure
        .voices
        .iter()
        .enumerate()
        .filter(|(_, v)| !v.is_empty())
        .collect();
    if voices.len() != 2 {
        return offsets;
    }
    let ((first_voice, first_notes), (second_voice, second_notes)) = (voices[0], voices[1]);
    let (a, b) = (&first_notes[0], &second_notes[0]);
    let simple = |n: &Note| {
        !n.is_rest
            && !n.is_unpitched
            && !n.is_grace
            && !n.is_cue
            && !n.hidden
            && n.pitches.len() == 1
            && n.cross_staff.is_none()
            && n.arpeggiate.is_none()
            && n.offset_x.unwrap_or(0.0) == 0.0
            && n.relative_x.unwrap_or(0.0) == 0.0
            && n.offset_y.unwrap_or(0.0) == 0.0
            && n.relative_y.unwrap_or(0.0) == 0.0
            && !n.is_parenthesized(0)
            && note_annotation_width_u(n) == 0.0
    };
    if !simple(a) || !simple(b) || !noncolliding_voice_noteheads(a, b) {
        return offsets;
    }
    let a_key = (part, staff, measure_idx, first_voice, 0, 0);
    let b_key = (part, staff, measure_idx, second_voice, 0, 0);
    if !(mandatory.contains_key(&a_key) || courtesy.contains_key(&a_key))
        || !(mandatory.contains_key(&b_key) || courtesy.contains_key(&b_key))
    {
        return offsets;
    }
    let distance = (geometry::diatonic_index(&a.pitches[0].step, a.pitches[0].octave)
        - geometry::diatonic_index(&b.pitches[0].step, b.pitches[0].octave))
    .abs();
    if distance <= 7 {
        offsets[first_voice] = 2.0;
    }
    offsets
}

/// Opening accidental lead for one staff, in staff spaces.
pub(super) fn opening_accidental_lead(
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    offsets: &[f32; 4],
) -> f32 {
    measure
        .voices
        .iter()
        .enumerate()
        .filter_map(|(voice_idx, voice)| {
            let note_idx = voice.iter().position(|note| !note.is_grace)?;
            let note = &voice[note_idx];
            (!note.is_rest).then(|| {
                (0..note.pitches.len())
                    .filter_map(|pitch_idx| {
                        let key = (part, staff, measure_idx, voice_idx, note_idx, pitch_idx);
                        mandatory.get(&key).or_else(|| courtesy.get(&key)).copied()
                    })
                    .map(|alter| {
                        glyphs::NOTEHEAD_RX_U
                            + 0.18
                            + glyphs::accidental_width_u(alter)
                            + 0.15
                            + offsets[voice_idx]
                    })
                    .fold(0.0_f32, f32::max)
            })
        })
        .fold(MEASURE_PAD_U, f32::max)
}

/// Coordinate a simple grand-staff bar when opening accidentals require different leads.
/// Other arrangements keep their existing staff-local spacing until the general
/// inter-staff spacing solver accounts for headers, annotations and cross-staff notation.
pub(super) fn grand_staff_opening_lead(
    score: &Score,
    measure_idx: usize,
    width: f32,
    space: f32,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
) -> Option<f32> {
    if width < (2.0 + glyphs::NOTEHEAD_RX_U + 0.18 + 1.25 + 0.15 + MEASURE_PAD_U + 1.0) * space
        || score.parts.len() != 1
        || score.parts[0].staves.len() != 2
        || !score.spanners.is_empty()
        || !score.views.is_empty()
    {
        return None;
    }
    let staves = &score.parts[0].staves;
    // Most bars have no opening accidental. Avoid scanning prior measures for meter and
    // tablature in those bars; neither a second column nor differing accidental leads can exist.
    let has_opening_mark = staves.iter().enumerate().any(|(staff_idx, staff)| {
        staff.measures.get(measure_idx).is_some_and(|measure| {
            measure.voices.iter().enumerate().any(|(voice_idx, voice)| {
                voice
                    .iter()
                    .position(|note| !note.is_grace)
                    .is_some_and(|note_idx| {
                        let note = &voice[note_idx];
                        !note.is_rest
                            && (0..note.pitches.len()).any(|pitch_idx| {
                                let key =
                                    (0, staff_idx, measure_idx, voice_idx, note_idx, pitch_idx);
                                mandatory.contains_key(&key) || courtesy.contains_key(&key)
                            })
                    })
            })
        })
    });
    if !has_opening_mark {
        return None;
    }
    if staves.iter().any(|staff| {
        staff.measures.get(measure_idx).is_none()
            || staff_facts::tablature_at(staff, measure_idx).is_some()
            || !staff.presentation.visible
            || staff.presentation.cutaway
            || staff.presentation.kind != acorde_core::StaffKind::Standard
    }) {
        return None;
    }
    if staves[0].measures.len() != staves[1].measures.len() {
        return None;
    }
    let beats = staff_facts::measure_beats(&staves[0], measure_idx, &score.settings.time_signature);
    let other_beats =
        staff_facts::measure_beats(&staves[1], measure_idx, &score.settings.time_signature);
    if !beats.is_finite()
        || beats <= 0.0
        || !other_beats.is_finite()
        || (beats - other_beats).abs() > 1e-9
    {
        return None;
    }
    let mut lead = MEASURE_PAD_U;
    let mut needs_column = false;
    let mut local_leads = [MEASURE_PAD_U; 2];
    for (staff_idx, staff) in staves.iter().enumerate() {
        let m = &staff.measures[measure_idx];
        if (measure_idx > 0
            && (m.clef.is_some()
                || m.key_sig.is_some()
                || m.time_sig.is_some()
                || m.time_symbol.is_some()
                || m.time_sig_hidden))
            || m.barline_left != Barline::Normal
            || m.tablature_change.is_some()
            || !m.mid_clefs.is_empty()
            || m.measure_repeat.is_some()
            || !measure_text_entries(m).is_empty()
            || m.volta.is_some()
            || m.voices.iter().filter(|voice| !voice.is_empty()).count() == 0
            || m.voices
                .iter()
                .filter_map(|voice| voice.first())
                .any(|n| n.is_rest || n.is_grace || n.is_cue || n.hidden)
            || m.voices.iter().any(|voice| voice.len() > 4)
            || m.voices.iter().flatten().any(|n| {
                n.is_rest
                    || n.is_unpitched
                    || n.is_grace
                    || n.is_cue
                    || n.hidden
                    || n.pitches.len() != 1
                    || n.is_parenthesized(0)
                    || n.tuplet.is_some()
                    || n.tuplet_boundary.is_some()
                    || n.cross_staff.is_some()
                    || n.arpeggiate.is_some()
                    || n.offset_x.unwrap_or(0.0) != 0.0
                    || n.relative_x.unwrap_or(0.0) != 0.0
                    || n.offset_y.unwrap_or(0.0) != 0.0
                    || n.relative_y.unwrap_or(0.0) != 0.0
                    || note_annotation_width_u(n) != 0.0
            })
        {
            return None;
        }
        let offsets =
            opening_voice_accidental_offsets(m, 0, staff_idx, measure_idx, mandatory, courtesy);
        needs_column |= offsets.iter().any(|&offset| offset > 0.0);
        local_leads[staff_idx] =
            opening_accidental_lead(m, 0, staff_idx, measure_idx, mandatory, courtesy, &offsets);
        lead = lead.max(local_leads[staff_idx]);
    }
    needs_column |= (local_leads[0] - local_leads[1]).abs() > 1e-5;
    if !needs_column || width < (lead + MEASURE_PAD_U + 1.0) * space {
        return None;
    }
    // Do not reduce the rhythmic span when doing so would require later noteheads or
    // accidentals to be shifted independently by the per-voice spacing pass.
    let content_u = width / space - lead - MEASURE_PAD_U;
    for staff in staves {
        let mut events = Vec::new();
        for (voice_idx, voice) in staff.measures[measure_idx].voices.iter().enumerate() {
            let mut beat = 0.0;
            for note in voice {
                let duration = note.beats();
                if !duration.is_finite() || duration <= 0.0 || beat + duration > beats + 1e-9 {
                    return None;
                }
                events.push((beat, voice_idx, note));
                beat += duration;
            }
        }
        for (i, &(a_beat, a_voice, a)) in events.iter().enumerate() {
            for &(b_beat, b_voice, b) in &events[i + 1..] {
                if (a_beat - b_beat).abs() < 1e-9 {
                    if a_voice != b_voice && !noncolliding_voice_noteheads(a, b) {
                        return None;
                    }
                } else {
                    let (earlier, later) = if a_beat < b_beat { (a, b) } else { (b, a) };
                    let available = ((a_beat - b_beat).abs() / beats) as f32 * content_u;
                    if available < event_pair_clearance_u(earlier, later) {
                        return None;
                    }
                }
            }
        }
    }
    Some(lead)
}
