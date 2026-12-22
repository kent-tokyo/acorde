use super::*;

pub(super) struct TupletRenderContext<'a> {
    pub(super) layout: &'a LayoutResult,
    pub(super) part: usize,
    pub(super) staff: usize,
    pub(super) measure_idx: usize,
    pub(super) voice_idx: usize,
    pub(super) notes: &'a [Note],
    pub(super) xs: &'a [f32],
    pub(super) voice_stem_up: bool,
    pub(super) own_bottoms: &'a [i32],
    pub(super) bottom_y: f32,
    pub(super) space: f32,
    pub(super) beam_tips: &'a HashMap<usize, f32>,
    pub(super) tablature: Option<&'a acorde_core::TablatureConfig>,
}

pub(super) fn render_measure_voice_tuplets(body: &mut String, context: &TupletRenderContext<'_>) {
    let TupletRenderContext {
        layout,
        part,
        staff,
        measure_idx,
        voice_idx,
        notes,
        xs,
        voice_stem_up,
        own_bottoms,
        bottom_y,
        space,
        beam_tips,
        tablature,
    } = context;
    for group in layout.tuplet_groups.iter().filter(|g| {
        g.part == *part && g.staff == *staff && g.measure == *measure_idx && g.voice == *voice_idx
    }) {
        if group.note_indices.len() < 2 {
            continue;
        }
        let display = group
            .note_indices
            .first()
            .and_then(|&i| notes[i].tuplet_display.as_ref());
        let group_stem_up = display.and_then(|d| d.above).unwrap_or_else(|| {
            group
                .note_indices
                .iter()
                .find_map(|&i| {
                    (!notes[i].is_rest).then(|| notes[i].stem_up.unwrap_or(*voice_stem_up))
                })
                .unwrap_or(*voice_stem_up)
        });
        let beamed_fully = group
            .note_indices
            .iter()
            .all(|&i| !notes[i].is_rest && beam_tips.contains_key(&i));
        let dir = if group_stem_up { -1.0 } else { 1.0 };
        let group_xs: Vec<f32> = group.note_indices.iter().map(|&i| xs[i]).collect();
        let ref_ys: Vec<f32> = group
            .note_indices
            .iter()
            .map(|&i| {
                let notehead_y = note_anchor_y(
                    &notes[i],
                    own_bottoms[i],
                    group_stem_up,
                    *bottom_y,
                    *space,
                    *tablature,
                );
                match beam_tips.get(&i) {
                    Some(&tip) => tip,
                    None if notes[i].is_rest => notehead_y,
                    None => notehead_y + dir * glyphs::DEFAULT_STEM_LEN_U * *space,
                }
            })
            .collect();
        let plan = tuplets::plan_tuplet_with_display(
            &group_xs,
            &ref_ys,
            group.actual_notes,
            group.normal_notes,
            group_stem_up,
            beamed_fully,
            *space,
            display,
        );
        if plan.svg.is_empty() {
            continue;
        }
        if measured_print_active() {
            let [left, right, top, bottom] = plan.bounds;
            let cross_staff = group.note_indices.iter().any(|&i| {
                notes[i]
                    .cross_staff
                    .as_ref()
                    .is_some_and(|c| c.target_staff != *staff)
            });
            let physical_staves = group.note_indices.iter().map(|&i| {
                notes[i]
                    .cross_staff
                    .as_ref()
                    .map_or(*staff, |c| c.target_staff)
            });
            let first_staff = physical_staves.clone().min().unwrap_or(*staff);
            let last_staff = physical_staves.max().unwrap_or(*staff);
            let shift = if group_stem_up {
                (bottom_y - 4.4 * space - bottom).min(0.0)
            } else {
                (bottom_y + 0.4 * space - top).max(0.0)
            };
            let top = top + shift;
            let bottom = bottom + shift;
            let _ = write!(
                body,
                "<g data-print-tuplet=\"true\" data-print-cross-staff=\"{cross_staff}\" data-print-above=\"{group_stem_up}\" data-first-staff=\"{first_staff}\" data-last-staff=\"{last_staff}\" data-part=\"{part}\" data-staff=\"{staff}\" data-measure=\"{measure_idx}\" data-print-left=\"{left}\" data-print-right=\"{right}\" data-print-top=\"{top}\" data-print-bottom=\"{bottom}\" transform=\"translate(0 {shift})\">"
            );
        }
        body.push_str(&plan.svg);
        if measured_print_active() {
            body.push_str("</g>");
        }
    }
}

pub(super) struct LyricHyphenContext {
    pub(super) part: usize,
    pub(super) staff: usize,
    pub(super) voice_idx: usize,
    pub(super) start_note_idx: usize,
    pub(super) end_note_idx: usize,
    pub(super) start_measure_idx: usize,
    pub(super) end_measure_idx: usize,
    pub(super) start_x: f32,
    pub(super) end_x: f32,
    pub(super) y: f32,
    pub(super) space: f32,
}

pub(super) fn render_lyric_hyphen(body: &mut String, context: &LyricHyphenContext) {
    let LyricHyphenContext {
        part,
        staff,
        voice_idx,
        start_note_idx,
        end_note_idx,
        start_measure_idx,
        end_measure_idx,
        start_x,
        end_x,
        y,
        space,
    } = *context;
    // A short hyphen centred between the two syllables, as engravers set it.
    let gap_start = start_x + 0.7 * space;
    let gap_end = end_x - 0.7 * space;
    if !gap_start.is_finite() || !gap_end.is_finite() || !y.is_finite() || gap_end <= gap_start {
        return;
    }
    let centre = (gap_start + gap_end) / 2.0;
    let half = (0.4 * space).min((gap_end - gap_start) / 2.0);
    let (x1, x2) = (centre - half, centre + half);
    let _ = write!(
        body,
        r#"<line class="acorde-lyric-hyphen" data-start-note-addr="{part}:{staff}:{start_measure_idx}:{voice_idx}:{start_note_idx}" data-end-note-addr="{part}:{staff}:{end_measure_idx}:{voice_idx}:{end_note_idx}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
        f(x1),
        f(y),
        f(x2),
        f(y),
        f(0.1 * space)
    );
}

pub(super) fn render_cross_measure_lyric_hyphens(
    body: &mut String,
    score: &Score,
    points: &NotePointMap,
    placements: &[acorde_layout::GlyphPlacement],
    space: f32,
) {
    // Hyphens sit on the line where each syllable was finally placed.
    let lyric_ys: HashMap<&str, f32> = placements
        .iter()
        .filter(|placement| placement.resource_key.starts_with("lyric:"))
        .map(|placement| (placement.resource_key.as_str(), placement.y_mm))
        .collect();
    let lyric_y = |key: NoteKey| {
        let (part, staff, measure, voice, note) = key;
        lyric_ys
            .get(format!("lyric:{part}:{staff}:{measure}:{voice}:{note}").as_str())
            .copied()
    };
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        if !matches!(
                            note.lyric.as_ref().map(|lyric| lyric.syllabic.as_str()),
                            Some("begin" | "middle")
                        ) {
                            continue;
                        }
                        let mut next = None;
                        for (next_measure_index, following_measure) in
                            staff.measures.iter().enumerate().skip(measure_index)
                        {
                            let next_voice = &following_measure.voices;
                            let Some(next_notes) = next_voice.get(voice_index) else {
                                continue;
                            };
                            let start = if next_measure_index == measure_index {
                                note_index.saturating_add(1)
                            } else {
                                0
                            };
                            if let Some(next_note_index) =
                                next_notes.iter().enumerate().skip(start).find_map(
                                    |(index, candidate)| (!candidate.is_rest).then_some(index),
                                )
                            {
                                next = Some((next_measure_index, next_note_index));
                                break;
                            }
                        }
                        let Some((next_measure_index, next_note_index)) = next else {
                            continue;
                        };
                        let Some(&(start_x, start_y, _, start_row)) = points.get(&(
                            part_index,
                            staff_index,
                            measure_index,
                            voice_index,
                            note_index,
                        )) else {
                            continue;
                        };
                        let Some(&(end_x, end_y, _, end_row)) = points.get(&(
                            part_index,
                            staff_index,
                            next_measure_index,
                            voice_index,
                            next_note_index,
                        )) else {
                            continue;
                        };
                        if start_row != end_row {
                            continue;
                        }
                        render_lyric_hyphen(
                            body,
                            &LyricHyphenContext {
                                part: part_index,
                                staff: staff_index,
                                voice_idx: voice_index,
                                start_note_idx: note_index,
                                end_note_idx: next_note_index,
                                start_measure_idx: measure_index,
                                end_measure_idx: next_measure_index,
                                start_x,
                                end_x,
                                y: lyric_y((
                                    part_index,
                                    staff_index,
                                    measure_index,
                                    voice_index,
                                    note_index,
                                ))
                                .map(|baseline| baseline - 0.3 * space)
                                .unwrap_or((start_y + end_y) * 0.5 + 4.55 * space),
                                space,
                            },
                        );
                    }
                }
            }
        }
    }
}

/// Draw verse-1 melisma extenders: a baseline rule from just after the syllable to the right
/// edge of the melisma's last notehead, the melisma running on (across bars) until the next
/// note with a lyric or the next rest. A line is drawn only within the syllable's system.
pub(super) fn render_lyric_extenders(
    body: &mut String,
    score: &Score,
    points: &NotePointMap,
    placements: &[acorde_layout::GlyphPlacement],
    space: f32,
    lyric_char_width_u: f32,
) {
    let lyric_ys: HashMap<&str, f32> = placements
        .iter()
        .filter(|placement| placement.resource_key.starts_with("lyric:"))
        .map(|placement| (placement.resource_key.as_str(), placement.y_mm))
        .collect();
    for (part_index, part) in score.parts.iter().enumerate() {
        for (staff_index, staff) in part.staves.iter().enumerate() {
            for (measure_index, measure) in staff.measures.iter().enumerate() {
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    for (note_index, note) in voice.iter().enumerate() {
                        let Some(lyric) = note.lyric.as_ref().filter(|lyric| lyric.extend) else {
                            continue;
                        };
                        let start_key = (
                            part_index,
                            staff_index,
                            measure_index,
                            voice_index,
                            note_index,
                        );
                        let Some(&(start_x, _, _, row)) = points.get(&start_key) else {
                            continue;
                        };
                        let Some(&baseline) = lyric_ys.get(
                            format!(
                                "lyric:{part_index}:{staff_index}:{measure_index}:{voice_index}:{note_index}"
                            )
                            .as_str(),
                        ) else {
                            continue;
                        };
                        // The last note of the melisma that sits on the same system.
                        let mut end = None;
                        'melisma: for (next_measure, following_measure) in
                            staff.measures.iter().enumerate().skip(measure_index)
                        {
                            let Some(next_voice) = following_measure.voices.get(voice_index) else {
                                break;
                            };
                            let skip = if next_measure == measure_index {
                                note_index + 1
                            } else {
                                0
                            };
                            for (next_index, next) in next_voice.iter().enumerate().skip(skip) {
                                if next.is_rest || next.lyric.is_some() {
                                    break 'melisma;
                                }
                                if next.is_grace {
                                    continue;
                                }
                                match points.get(&(
                                    part_index,
                                    staff_index,
                                    next_measure,
                                    voice_index,
                                    next_index,
                                )) {
                                    Some(&(x, _, _, next_row)) if next_row == row => {
                                        end = Some((next_measure, next_index, x));
                                    }
                                    _ => break 'melisma,
                                }
                            }
                        }
                        let end_x =
                            end.map_or(start_x, |(_, _, x)| x) + glyphs::NOTEHEAD_RX_U * space;
                        let x1 = start_x
                            + lyric_width_with_char_width_u(&lyric.text, lyric_char_width_u)
                                * 0.5
                                * space;
                        if !x1.is_finite() || !end_x.is_finite() || end_x - x1 < 0.5 * space {
                            continue;
                        }
                        let (end_measure, end_note) =
                            end.map_or((measure_index, note_index), |(m, n, _)| (m, n));
                        let _ = write!(
                            body,
                            r#"<line class="acorde-lyric-extender" data-start-note-addr="{part_index}:{staff_index}:{measure_index}:{voice_index}:{note_index}" data-end-note-addr="{part_index}:{staff_index}:{end_measure}:{voice_index}:{end_note}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                            f(x1),
                            f(baseline),
                            f(end_x),
                            f(baseline),
                            f(0.1 * space)
                        );
                    }
                }
            }
        }
    }
}

/// Where a part's other staff sits in this system, for notes written across to it.
pub(crate) struct CrossFrame {
    /// Bottom-line position of the staff's clef at the bar's start.
    pub(super) bottom_line: i32,
    /// Its clef changes inside the bar: (beat, bottom-line position), in order.
    pub(super) changes: Vec<(f64, i32)>,
    pub(super) bottom_y: f32,
}

/// The clef position and staff bottom `notes[index]` is drawn against: its own staff's, or
/// the target staff's (in that staff's clef at the note's beat) for a cross-staff note whose
/// target is shown in this system.
pub(super) fn note_staff_frame(
    notes: &[Note],
    index: usize,
    own: (i32, f32),
    cross_frames: &HashMap<usize, CrossFrame>,
) -> (i32, f32) {
    let Some(frame) = notes[index]
        .cross_staff
        .as_ref()
        .and_then(|cross| cross_frames.get(&cross.target_staff))
    else {
        return own;
    };
    let mut bottom_line = frame.bottom_line;
    if !frame.changes.is_empty() {
        let beat: f64 = notes[..index].iter().map(Note::beats).sum();
        for &(offset, line) in &frame.changes {
            if offset <= beat + 1e-9 {
                bottom_line = line;
            }
        }
    }
    (bottom_line, frame.bottom_y)
}

/// The least distance, in spaces, between the up-stem and down-stem heads of a kneed
/// beam on one staff that leaves room for the beam and stems between them.
pub(super) const MIN_ONE_STAFF_KNEE_U: f32 = 3.0;
