use super::*;

impl SlurEnds<'_> {
    /// The outermost note under the slur, the control height that clears every note
    /// between its ends, and each `(position along the curve, height)` to clear.
    pub(super) fn clearance(
        &self,
        slur_anchors: (f32, f32),
        control_ys: (f32, f32),
    ) -> (Option<f32>, Option<f32>, Vec<(f32, f32)>) {
        let &SlurEnds {
            score,
            points,
            beam_tip_points,
            start,
            end,
            x1,
            x2,
            row1,
            above,
            offset,
            space,
            ..
        } = self;
        let mut clearance_requirements: Vec<(f32, f32)> = Vec::new();
        let side = if above { -1.0 } else { 1.0 };
        let direction = if x2 >= x1 { 1.0 } else { -1.0 };
        let left = x1 + direction * 0.3 * space;
        let right = x2 - direction * 0.3 * space;
        let (start_y, end_y) = slur_anchors;
        let mut extreme: Option<f32> = None;
        let mut control: Option<f32> = None;
        // Notes drawn on another staff (cross-staff notes of a keyboard voice)
        // are not under or over this slur.
        let physical_range =
            measured_print_active().then(|| slur_physical_staves(score, points, start, end, row1));
        let cross_staves = physical_range.is_some_and(|(first, last)| first != last);
        for other_voice in [false, true] {
            let own_control = slur_control_y(
                above,
                control_ys,
                slur_anchors,
                extreme,
                control,
                8.0 * space,
                space,
            );
            for (key @ (part, staff, measure, voice, index), (x, y, stem_up, row)) in
                points.in_row(start.part, row1)
            {
                if *part != start.part
                    || *staff < start.staff.min(end.staff)
                    || *staff > start.staff.max(end.staff)
                    || *row != row1
                {
                    continue;
                }
                // Voice indices are per staff: a slur joining two staves owns
                // only its start staff's voice and its end staff's voice.
                let own_voice = if measured_print_active() && start.staff != end.staff {
                    (*staff == start.staff && *voice == start.voice)
                        || (*staff == end.staff && *voice == end.voice)
                } else {
                    *voice == start.voice || *voice == end.voice
                };
                if own_voice == other_voice {
                    continue;
                }
                let Some(note) = score
                    .parts
                    .get(*part)
                    .and_then(|p| p.staves.get(*staff))
                    .and_then(|s| s.measures.get(*measure))
                    .and_then(|m| m.voices.get(*voice))
                    .and_then(|v| v.get(*index))
                else {
                    continue;
                };
                if note.is_rest || note.hidden {
                    continue;
                }
                if let Some((first, last)) = physical_range {
                    let physical = note.cross_staff.as_ref().map_or(*staff, |c| c.target_staff);
                    if physical < first || physical > last {
                        continue;
                    }
                }
                if other_voice && measured_print_active() {
                    // A lower voice's authored upward slur may sit between voices.
                    // A distant upper note must not force it over the entire staff.
                    // Only an actual encounter with the provisional curve is an obstacle.
                    let at = |px: f32| {
                        let t = (px - left) / (right - left);
                        (t > 0.0 && t < 1.0).then(|| {
                            (1.0 - t).powi(2) * start_y
                                + 2.0 * t * (1.0 - t) * own_control
                                + t * t * end_y
                        })
                    };
                    let offsets = pitch_offsets_from_anchor(
                        note,
                        score.parts[*part].staves[*staff].tablature.as_ref(),
                        *stem_up,
                        space,
                    );
                    let low = offsets.iter().copied().fold(*y, |a, dy| a.min(y + dy));
                    let high = offsets.iter().copied().fold(*y, |a, dy| a.max(y + dy));
                    let head_hit = at(*x).is_some_and(|curve_y| {
                        curve_y >= low - 0.7 * space && curve_y <= high + 0.7 * space
                    });
                    let stem_x = x + if *stem_up { 1.0 } else { -1.0 }
                        * glyphs::NOTEHEAD_RX_U
                        * 0.92
                        * space;
                    let stem_hit = beam_tip_points.get(key).is_some_and(|tip| {
                        at(stem_x).is_some_and(|curve_y| {
                            curve_y >= low.min(*tip) - 0.2 * space
                                && curve_y <= high.max(*tip) + 0.2 * space
                        })
                    });
                    if !head_hit && !stem_hit {
                        continue;
                    }
                }
                let select = |a: f32, b: f32| if above { a.min(b) } else { a.max(b) };
                if *x >= x1.min(x2) && *x <= x1.max(x2) {
                    let note_y = *y + offset;
                    let value = if *stem_up == above && !(measured_print_active() && note.is_grace)
                    {
                        beam_tip_points
                            .get(key)
                            .map_or(note_y, |tip| select(note_y, tip + offset))
                    } else {
                        note_y
                    };
                    extreme = Some(extreme.map_or(value, |a| select(a, value)));
                }
                if (right - left).abs() < f32::EPSILON {
                    continue;
                }
                // Beam tips sit at the stem, not at the notehead center.
                let clearance_x = if *stem_up == above
                    && !(measured_print_active() && note.is_grace)
                    && beam_tip_points.contains_key(key)
                {
                    x + (if *stem_up { 1.0 } else { -1.0 })
                        * glyphs::NOTEHEAD_RX_U
                        * 0.92
                        * if note.is_grace || note.is_cue {
                            GRACE_SCALE
                        } else {
                            1.0
                        }
                        * space
                } else {
                    *x
                };
                // A long slur climbing across staves is steep: keep it clear
                // of both edges of the head, not only of its center.
                // The slur's own end notes are left to its anchors.
                let half = (glyphs::NOTEHEAD_RX_U + 0.3) * space;
                let edges = if cross_staves
                    && (x2 - x1).abs() > 12.0 * space
                    && clearance_x == *x
                    && (x - x1).abs() > 2.0 * half
                    && (x - x2).abs() > 2.0 * half
                {
                    vec![*x - half, *x, *x + half]
                } else {
                    vec![clearance_x]
                };
                for clearance_x in edges {
                    let t = (clearance_x - left) / (right - left);
                    // Grace and cue heads are drawn smaller; a full-size head's
                    // clearance near a slur endpoint can force a disproportionate bow.
                    let head_scale = if measured_print_active() && (note.is_grace || note.is_cue) {
                        GRACE_SCALE
                    } else {
                        1.0
                    };
                    let desired_note = y + offset + side * 0.8 * head_scale * space;
                    let desired =
                        if *stem_up == above && !(measured_print_active() && note.is_grace) {
                            beam_tip_points.get(key).map_or(desired_note, |tip| {
                                select(desired_note, tip + offset + side * 0.6 * space)
                            })
                        } else {
                            desired_note
                        };
                    if !(t > 0.0 && t < 1.0) {
                        // A stem or beam standing at an end (another voice's
                        // beamed note above a bass note) only constrains where
                        // a climbing slur may leave that end.
                        let margin = space / (right - left).abs().max(space);
                        if t > -margin && t <= 0.0 {
                            clearance_requirements.push((0.0, desired));
                        } else if t >= 1.0 && t < 1.0 + margin {
                            clearance_requirements.push((1.0, desired));
                        }
                        continue;
                    }
                    let remaining = 1.0 - t;
                    let value = (desired - remaining * remaining * start_y - t * t * end_y)
                        / (2.0 * t * remaining);
                    clearance_requirements.push((t, desired));
                    control = Some(control.map_or(value, |a| select(a, value)));
                }
            }
        }
        (extreme, control, clearance_requirements)
    }

    /// Let the inner end of a slur climbing between staves rise with the climb.
    /// Returns the end heights and the control height.
    pub(super) fn rise_across_staves(
        &self,
        slur_anchors: (f32, f32),
        control: f32,
        clearance_requirements: &[(f32, f32)],
    ) -> ((f32, f32), f32) {
        let &SlurEnds {
            score,
            start,
            end,
            x1,
            x2,
            above,
            space,
            ..
        } = self;
        // A slur climbing from a note on a lower staff to one on a higher staff
        // (a bass note joined to the top of a rising arpeggio) cannot bow far
        // enough to clear the climb from the bass note itself. Its inner end then
        // leaves the note to rise with the climb, as engravers draw it.
        let mut anchors = slur_anchors;
        let mut control = control;
        let physical = |address: &acorde_layout::NoteAddr| {
            score
                .parts
                .get(address.part)
                .and_then(|p| p.staves.get(address.staff))
                .and_then(|s| s.measures.get(address.measure))
                .and_then(|m| m.voices.get(address.voice))
                .and_then(|v| v.get(address.note))
                .and_then(|n| n.cross_staff.as_ref())
                .map_or(address.staff, |c| c.target_staff)
        };
        if measured_print_active() && start.part == end.part && physical(start) != physical(end) {
            let side = if above { -1.0 } else { 1.0 };
            // The end lying further inside the curve is the one to move.
            let start_inner = (anchors.0 - anchors.1) * side < 0.0;
            // A short climb past an obstacle beside its inner end would need a
            // spike-like bow from the end note itself. Keep the bow gentle and let
            // the inner end rise with the climb instead.
            let outer_anchor = if start_inner { anchors.1 } else { anchors.0 };
            let gentle = outer_anchor + side * (0.4 * (x2 - x1).abs()).max(1.5 * space);
            // Only a short arch climbing from the lower staff to the upper one: a
            // long one lifted at its inner end would float free of its note.
            let spiked = above
                && physical(start) > physical(end)
                && (x2 - x1).abs() <= 8.0 * space
                && (control - outer_anchor) * side > (1.2 * (x2 - x1).abs()).max(6.0 * space);
            let spike = control;
            if spiked {
                control = gentle;
            }
            for &(t, desired) in clearance_requirements {
                let (t, inner, outer) = if start_inner {
                    (t, anchors.0, anchors.1)
                } else {
                    (1.0 - t, anchors.1, anchors.0)
                };
                let remaining = 1.0 - t;
                if remaining <= f32::EPSILON {
                    continue;
                }
                let needed = (desired - 2.0 * t * remaining * control - t * t * outer)
                    / (remaining * remaining);
                // Never past the other end.
                let lifted = if above {
                    needed.max(outer)
                } else {
                    needed.min(outer)
                };
                if (lifted - inner) * side > 0.0 {
                    if start_inner {
                        anchors.0 = lifted;
                    } else {
                        anchors.1 = lifted;
                    }
                }
            }
            if spiked {
                // Whatever the lifted end cannot clear still bends the curve.
                for &(t, desired) in clearance_requirements {
                    if t > 0.0 && t < 1.0 {
                        let remaining = 1.0 - t;
                        let value =
                            (desired - remaining * remaining * anchors.0 - t * t * anchors.1)
                                / (2.0 * t * remaining);
                        if (value - control) * side > 0.0 {
                            control = value;
                        }
                    }
                }
                // Never bow further than before the end was lifted.
                if (control - spike) * side > 0.0 {
                    control = spike;
                }
            }
        }
        (anchors, control)
    }
}
