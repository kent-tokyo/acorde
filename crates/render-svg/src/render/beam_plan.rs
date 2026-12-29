use super::*;

/// Plan all beam groups for one voice and return both stem tips and SVG fragments.
///
/// Beam membership comes exclusively from `acorde-layout`; keeping this adapter separate from
/// note emission prevents the renderer from accidentally re-inferring rhythmic grouping.
#[allow(clippy::too_many_arguments)]
pub(super) fn plan_measure_beams(
    layout: &LayoutResult,
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    notes: &[Note],
    xs: &[f32],
    up: bool,
    own_bottoms: &[i32],
    bottom_y: f32,
    cross_frames: &HashMap<usize, CrossFrame>,
    space: f32,
) -> BeamLayout {
    let mut beam_tips = HashMap::new();
    let mut stem_dirs = HashMap::new();
    let mut beam_svg = String::new();
    for group in layout.beam_groups.iter().filter(|g| {
        g.part == part && g.staff == staff && g.measure == measure_idx && g.voice == voice_idx
    }) {
        if group.note_indices.len() < 2 {
            continue; // a lone "beamed" note has nothing to connect to
        }
        let valid_indices: Vec<usize> = group
            .note_indices
            .iter()
            .copied()
            .filter(|&i| {
                i < notes.len() && !notes[i].is_grace && !notes[i].is_cue && !notes[i].hidden
            })
            .collect();
        if valid_indices.len() < 2 {
            continue;
        }
        let group_stem_up = notes[valid_indices[0]].stem_up.unwrap_or(up);
        let durations: Vec<Duration> = valid_indices
            .iter()
            .map(|&i| notes[i].duration.clone())
            .collect();
        let group_xs: Vec<f32> = valid_indices.iter().map(|&i| xs[i]).collect();
        let attach_ys: Vec<f32> = valid_indices
            .iter()
            .map(|&i| {
                let (clef_bottom, bottom_y) =
                    note_staff_frame(notes, i, (own_bottoms[i], bottom_y), cross_frames);
                note_beam_head_y(&notes[i], clef_bottom, group_stem_up, bottom_y, space)
                    + note_placement_offsets_u(&notes[i]).1 * space
            })
            .collect();
        // A group written across two staves (or with authored stems both ways) is a kneed
        // beam: upper-staff notes stem down, lower-staff notes up, to a beam between them.
        let frames: Vec<f32> = valid_indices
            .iter()
            .map(|&i| note_staff_frame(notes, i, (own_bottoms[i], bottom_y), cross_frames).1)
            .collect();
        let top_frame = frames.iter().copied().fold(f32::INFINITY, f32::min);
        let spans_staves = frames.iter().any(|&frame| (frame - top_frame).abs() > 0.5);
        let stem_ups: Vec<bool> = valid_indices
            .iter()
            .zip(&frames)
            .map(|(&i, &frame)| {
                notes[i].stem_up.unwrap_or(if spans_staves {
                    (frame - top_frame).abs() > 0.5
                } else {
                    group_stem_up
                })
            })
            .collect();
        let mut stem_ups = stem_ups;
        let mut kneed = stem_ups.iter().any(|&u| u) && stem_ups.iter().any(|&u| !u);
        if kneed && !spans_staves && measured_print_active() {
            // A knee on one staff needs its up-stem heads well below its down-stem heads;
            // otherwise the beam between them runs through the heads with no stems at all.
            // Such authored directions (an octave line over one note of a pair, say) are
            // drawn as one direction, the first note's.
            let heads: Vec<f32> = valid_indices
                .iter()
                .zip(&stem_ups)
                .map(|(&i, &stem_up)| {
                    let (clef_bottom, bottom_y) =
                        note_staff_frame(notes, i, (own_bottoms[i], bottom_y), cross_frames);
                    note_beam_head_y(&notes[i], clef_bottom, stem_up, bottom_y, space)
                        + note_placement_offsets_u(&notes[i]).1 * space
                })
                .collect();
            let highest_up = heads
                .iter()
                .zip(&stem_ups)
                .filter(|(_, u)| **u)
                .map(|(y, _)| *y)
                .fold(f32::INFINITY, f32::min);
            let lowest_down = heads
                .iter()
                .zip(&stem_ups)
                .filter(|(_, u)| !**u)
                .map(|(y, _)| *y)
                .fold(f32::NEG_INFINITY, f32::max);
            if highest_up - lowest_down < MIN_ONE_STAFF_KNEE_U * space {
                stem_ups = vec![group_stem_up; stem_ups.len()];
                kneed = false;
                for &i in &valid_indices {
                    stem_dirs.insert(i, group_stem_up);
                }
            }
        }
        // Which of the two staves each note is drawn on: 0 for the upper, 1 for the lower.
        let sides: Vec<f32> = frames
            .iter()
            .map(|&frame| {
                if (frame - top_frame).abs() > 0.5 {
                    1.0
                } else {
                    0.0
                }
            })
            .collect();
        // The note that bounds the beam on one stem side, by its attach height.
        let binding = |ys: &[f32], ups: &[bool], up: bool| {
            ys.iter()
                .zip(ups)
                .enumerate()
                .filter(|(_, (_, u))| **u == up)
                .map(|(local, (y, _))| (local, *y))
                .reduce(|a, b| {
                    // Up stems end above the highest head, down stems below the lowest.
                    if (b.1 < a.1) == up { b } else { a }
                })
                .map(|(local, _)| sides[local])
        };
        let (plan, anchor) = if kneed {
            let attach_ys: Vec<f32> = valid_indices
                .iter()
                .zip(&stem_ups)
                .map(|(&i, &stem_up)| {
                    let (clef_bottom, bottom_y) =
                        note_staff_frame(notes, i, (own_bottoms[i], bottom_y), cross_frames);
                    note_beam_head_y(&notes[i], clef_bottom, stem_up, bottom_y, space)
                        + note_placement_offsets_u(&notes[i]).1 * space
                })
                .collect();
            for (&i, &stem_up) in valid_indices.iter().zip(&stem_ups) {
                stem_dirs.insert(i, stem_up);
            }
            // A kneed beam sits midway between the clearance its up and down stems need.
            let anchor = match (
                binding(&attach_ys, &stem_ups, false),
                binding(&attach_ys, &stem_ups, true),
            ) {
                (Some(low), Some(high)) => (low + high) / 2.0,
                (Some(side), None) | (None, Some(side)) => side,
                (None, None) => 0.0,
            };
            (
                beams::plan_kneed_beam_group(
                    &durations,
                    &group_xs,
                    &attach_ys,
                    &stem_ups,
                    space,
                    spans_staves,
                ),
                anchor,
            )
        } else {
            (
                beams::plan_beam_group(&durations, &group_xs, &attach_ys, group_stem_up, space),
                binding(&attach_ys, &stem_ups, group_stem_up).unwrap_or(0.0),
            )
        };
        for (local_i, tip) in plan.tips {
            beam_tips.insert(valid_indices[local_i], tip);
        }
        if spans_staves && measured_print_active() {
            // Measured print sizes the gap between the staves from this beam's ink. The
            // beam moves with the gap by this fraction (0 with the upper staff, 1 with
            // the lower), so the gap can grow until it clears marks on either staff.
            let upper = valid_indices
                .iter()
                .map(|&i| {
                    notes[i]
                        .cross_staff
                        .as_ref()
                        .map_or(staff, |c| c.target_staff)
                })
                .min()
                .unwrap_or(staff);
            beam_svg.push_str(&format!(
                "<g data-print-gap-staff=\"{upper}\" data-print-gap-anchor=\"{anchor}\">{}</g>",
                plan.svg
            ));
        } else {
            beam_svg.push_str(&plan.svg);
        }
    }
    plan_grace_beams(
        notes,
        xs,
        up,
        own_bottoms,
        bottom_y,
        cross_frames,
        space,
        (&mut beam_tips, &mut beam_svg),
    );
    (beam_tips, beam_svg, stem_dirs)
}

/// Beam each run of two or more flagged grace notes, at the grace size. Layout beam groups
/// leave grace notes out, which left a run as a pile of single flags.
#[allow(clippy::too_many_arguments)]
fn plan_grace_beams(
    notes: &[Note],
    xs: &[f32],
    up: bool,
    own_bottoms: &[i32],
    bottom_y: f32,
    cross_frames: &HashMap<usize, CrossFrame>,
    space: f32,
    (beam_tips, beam_svg): (&mut HashMap<usize, f32>, &mut String),
) {
    let beamable = |note: &Note| {
        note.is_grace
            && !note.hidden
            && !note.is_rest
            && !note.pitches.is_empty()
            && !matches!(
                note.duration,
                Duration::Longa
                    | Duration::Breve
                    | Duration::Whole
                    | Duration::Half
                    | Duration::Quarter
            )
    };
    let mut start = 0;
    while start < notes.len() {
        let end = start + notes[start..].iter().take_while(|n| beamable(n)).count();
        if end - start >= 2 {
            let stem_up = notes[start].stem_up.unwrap_or(up);
            let frame =
                |i: usize| note_staff_frame(notes, i, (own_bottoms[i], bottom_y), cross_frames);
            let durations: Vec<Duration> = notes[start..end]
                .iter()
                .map(|n| n.duration.clone())
                .collect();
            let heads: Vec<f32> = (start..end)
                .map(|i| {
                    let (clef_bottom, bottom) = frame(i);
                    note_beam_head_y(&notes[i], clef_bottom, stem_up, bottom, space)
                })
                .collect();
            let plan = beams::plan_beam_group(
                &durations,
                &xs[start..end],
                &heads,
                stem_up,
                space * GRACE_SCALE,
            );
            for (local, tip) in plan.tips {
                let i = start + local;
                let (clef_bottom, bottom) = frame(i);
                let anchor = note_anchor_y(&notes[i], clef_bottom, stem_up, bottom, space, None);
                // The note group is scaled about its anchor, so hand it the unscaled tip.
                beam_tips.insert(i, anchor + (tip - anchor) / GRACE_SCALE);
            }
            beam_svg.push_str(&plan.svg);
        }
        start = end.max(start + 1);
    }
}

/// Stem tips by note index, the beams' SVG, and the stem directions a kneed beam imposes.
pub(super) type BeamLayout = (HashMap<usize, f32>, String, HashMap<usize, bool>);
