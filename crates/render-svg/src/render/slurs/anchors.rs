use super::*;

impl SlurEnds<'_> {
    /// A grace note's connector to the note beside it, which attaches to the heads.
    pub(super) fn grace_connector(&self) -> Option<SlurCurve> {
        let &SlurEnds {
            score,
            points,
            start,
            end,
            x1,
            y1,
            up1,
            x2,
            y2,
            up2,
            above,
            offset,
            space,
            ..
        } = self;
        if measured_print_active()
            && x2 > x1
            && start.part == end.part
            && start.staff == end.staff
            && start.measure == end.measure
            && start.voice == end.voice
            && start.note < end.note
            && let Some(notes) = score
                .parts
                .get(start.part)
                .and_then(|p| p.staves.get(start.staff))
                .and_then(|s| s.measures.get(start.measure))
                .and_then(|m| m.voices.get(start.voice))
                .and_then(|v| v.get(start.note..=end.note))
            && let (Some(first), Some(last)) = (notes.first(), notes.last())
            && (first.is_grace || last.is_grace)
            && notes[1..notes.len() - 1].iter().all(|note| note.is_grace)
            && notes.iter().all(|note| note.cross_staff.is_none())
            && notes.iter().enumerate().all(|(index, note)| {
                !note.is_grace
                    || points
                        .get(&(
                            start.part,
                            start.staff,
                            start.measure,
                            start.voice,
                            start.note + index,
                        ))
                        .is_some_and(|(_, _, stem_up, _)| *stem_up != above)
            })
        {
            let scale = |note: &Note| if note.is_grace { GRACE_SCALE } else { 1.0 };
            let first_scale = scale(first);
            let last_scale = scale(last);
            let left = x1
                + if above && up1 {
                    (glyphs::NOTEHEAD_RX_U * 0.92 * first_scale + 0.2) * space
                } else {
                    0.3 * first_scale * space
                };
            let right = x2
                - if !above && !up2 {
                    (glyphs::NOTEHEAD_RX_U * 0.92 * last_scale + 0.2) * space
                } else {
                    0.3 * last_scale * space
                };
            if right > left {
                // Grace connectors attach beside heads. A main note with its stem
                // toward the slur must not pull the endpoint to the far stem tip.
                let side = if above { -1.0 } else { 1.0 };
                let start_y = y1 + offset + side * 0.65 * first_scale * space;
                let end_y = y2 + offset + side * 0.65 * last_scale * space;
                let outer = if above {
                    start_y.min(end_y)
                } else {
                    start_y.max(end_y)
                };
                let mut control_y = outer + side * (0.8 * space).min(0.6 * (right - left));
                for (index, note) in notes.iter().enumerate().skip(1).take(notes.len() - 2) {
                    if let Some(&(x, y, _, _)) = points.get(&(
                        start.part,
                        start.staff,
                        start.measure,
                        start.voice,
                        start.note + index,
                    )) {
                        let t = (x - left) / (right - left);
                        if t > 0.0 && t < 1.0 {
                            let remaining = 1.0 - t;
                            let desired = y + offset + side * 0.9 * scale(note) * space;
                            let required = (desired - remaining.powi(2) * start_y - t * t * end_y)
                                / (2.0 * t * remaining);
                            control_y = if above {
                                control_y.min(required)
                            } else {
                                control_y.max(required)
                            };
                        }
                    }
                }
                return Some((
                    (left, start_y),
                    ((left + right) / 2.0, control_y),
                    (right, end_y),
                    above,
                ));
            }
        }
        None
    }

    /// The heights the curve starts and ends at, and whether one end was lifted
    /// over another voice's stem.
    pub(super) fn anchors(&self) -> ((f32, f32), bool) {
        let &SlurEnds {
            score,
            beam_tip_points,
            start,
            end,
            x1,
            y1,
            up1,
            x2,
            y2,
            up2,
            above,
            offset,
            space,
            lift_single_end,
            ..
        } = self;
        let mut single_end_lift = false;
        let side = if above { -1.0 } else { 1.0 };
        let anchor = |addr: &acorde_layout::NoteAddr, y: f32, stem_up: bool| {
            let normal = y + offset + side * 0.65 * space;
            let key = (addr.part, addr.staff, addr.measure, addr.voice, addr.note);
            let grace = measured_print_active()
                && score
                    .parts
                    .get(addr.part)
                    .and_then(|p| p.staves.get(addr.staff))
                    .and_then(|s| s.measures.get(addr.measure))
                    .and_then(|m| m.voices.get(addr.voice))
                    .and_then(|v| v.get(addr.note))
                    .is_some_and(|note| note.is_grace);
            if stem_up == above
                && !grace
                && let Some(tip) = beam_tip_points.get(&key)
            {
                let clearance = tip + offset + side * 0.5 * space;
                return if above {
                    normal.min(clearance)
                } else {
                    normal.max(clearance)
                };
            }
            normal
        };
        let (mut a1, mut a2) = (anchor(start, y1, up1), anchor(end, y2, up2));
        // An unprinted rest has no ink to attach to: measured print draws the slur's end
        // there level with its printed end instead of from the rest's nominal height.
        if measured_print_active() {
            self.match_unprinted_rest_end(&mut a1, &mut a2);
            self.clear_grace_principals(&mut a1, &mut a2);
            // A slur of a lower voice set on the same side as another voice's
            // stems at its ends (an inner voice slurred above while the upper
            // voice's stems also point up) would rise from beside its noteheads
            // over those stems in a spike. When both ends stand under such
            // stems, start and end it over the stem tips, as the upper voice's
            // own slur does.
            let other_voice_tip = |addr: &acorde_layout::NoteAddr, x: f32, y: f32, strict: bool| {
                self.other_voice_tip(addr, x, y, strict)
            };
            let side = if above { -1.0 } else { 1.0 };
            let strict = (
                other_voice_tip(start, x1, y1, true),
                other_voice_tip(end, x2, y2, true),
            );
            if let (Some(c1), Some(c2)) = strict {
                if above {
                    a1 = a1.min(c1);
                    a2 = a2.min(c2);
                } else {
                    a1 = a1.max(c1);
                    a2 = a2.max(c2);
                }
            } else if lift_single_end {
                // A single end inside another voice's chord, whose heads on
                // both sides of it and stem leave no way out beside the note,
                // starts over that stem tip as well: a curve left to clear the
                // chord from beside the notehead rises in a narrow arch. The
                // other end follows only as far as keeps the tilt within half
                // the slur's width. An end merely under another voice's note
                // keeps to its own note, the curve passing beneath that note.
                let (c1, c2) = (
                    other_voice_tip(start, x1, y1, false).filter(|_| strict.0.is_none()),
                    other_voice_tip(end, x2, y2, false).filter(|_| strict.1.is_none()),
                );
                let toward = |anchor: f32, target: f32| {
                    if above {
                        anchor.min(target)
                    } else {
                        anchor.max(target)
                    }
                };
                let before = (a1 - a2).abs();
                let allowed = before.max(0.5 * (x2 - x1).abs());
                // A stem tip far beyond the note belongs to music on another
                // staff (a cross-staff run), not to a chord sharing this one.
                let near =
                    |anchor: f32, c: f32| (c - anchor).abs() <= MAX_SINGLE_END_LIFT_U * space;
                let (c1, c2) = (c1.filter(|&c| near(a1, c)), c2.filter(|&c| near(a2, c)));
                match (c1, c2) {
                    (Some(c), None) => {
                        a1 = toward(a1, c);
                        if (a1 - a2).abs() > allowed {
                            a2 = toward(a2, a1 - side * allowed);
                        }
                        single_end_lift = true;
                    }
                    (None, Some(c)) => {
                        a2 = toward(a2, c);
                        if (a1 - a2).abs() > allowed {
                            a1 = toward(a1, a2 - side * allowed);
                        }
                        single_end_lift = true;
                    }
                    _ => {}
                }
            }
        }
        ((a1, a2), single_end_lift)
    }

    fn match_unprinted_rest_end(&self, a1: &mut f32, a2: &mut f32) {
        let &SlurEnds {
            score, start, end, ..
        } = self;
        let unprinted = |addr: &acorde_layout::NoteAddr| {
            score
                .parts
                .get(addr.part)
                .and_then(|p| p.staves.get(addr.staff))
                .and_then(|s| s.measures.get(addr.measure))
                .and_then(|m| m.voices.get(addr.voice))
                .and_then(|v| v.get(addr.note))
                .is_some_and(|note| note.is_rest && note.hidden)
        };
        match (unprinted(start), unprinted(end)) {
            (false, true) => *a2 = *a1,
            (true, false) => *a1 = *a2,
            _ => {}
        }
    }

    fn clear_grace_principals(&self, a1: &mut f32, a2: &mut f32) {
        let &SlurEnds {
            score,
            points,
            beam_tip_points,
            start,
            end,
            x1,
            x2,
            above,
            offset,
            space,
            ..
        } = self;
        // A slur running on from a grace note past its principal note
        // starts beside the principal's stem. When that stem points
        // toward the slur, the curve cannot clear its tip from the grace
        // head without a spike: the end leaves below the stem tip instead.
        let side = if above { -1.0 } else { 1.0 };
        let grace_at = |addr: &acorde_layout::NoteAddr| {
            score
                .parts
                .get(addr.part)
                .and_then(|p| p.staves.get(addr.staff))
                .and_then(|s| s.measures.get(addr.measure))
                .and_then(|m| m.voices.get(addr.voice))
                .and_then(|v| v.get(addr.note))
                .is_some_and(|note| note.is_grace)
        };
        let clear_principal = |anchor: &mut f32, x: f32, key: NoteKey| {
            if let Some(&(px, _, stem_up, _)) = points.get(&key)
                && stem_up == above
                && (px - x).abs() <= 2.0 * space
                && let Some(tip) = beam_tip_points.get(&key)
            {
                let clearance = tip + offset + side * 0.5 * space;
                *anchor = if above {
                    anchor.min(clearance)
                } else {
                    anchor.max(clearance)
                };
            }
        };
        let same_voice = start.part == end.part
            && start.staff == end.staff
            && start.measure == end.measure
            && start.voice == end.voice;
        if same_voice && grace_at(start) && end.note > start.note + 1 {
            clear_principal(
                a1,
                x1,
                (
                    start.part,
                    start.staff,
                    start.measure,
                    start.voice,
                    start.note + 1,
                ),
            );
        }
        if same_voice && grace_at(end) && end.note > start.note + 1 {
            clear_principal(
                a2,
                x2,
                (end.part, end.staff, end.measure, end.voice, end.note - 1),
            );
        }
    }

    /// The clearance another voice's stem at this end asks for, if it stands in the way.
    fn other_voice_tip(
        &self,
        addr: &acorde_layout::NoteAddr,
        x: f32,
        y: f32,
        strict: bool,
    ) -> Option<f32> {
        let &SlurEnds {
            points,
            beam_tip_points,
            above,
            offset,
            space,
            ..
        } = self;
        let side = if above { -1.0 } else { 1.0 };
        let mut found: Option<f32> = None;
        for (key, &(px, py, stem_up, _)) in points.in_measure(addr.part, addr.measure) {
            let &(p, s, m, v, _) = key;
            if (p, s, m) != (addr.part, addr.staff, addr.measure)
                || v == addr.voice
                || stem_up != above
                || (px - x).abs() > 0.75 * space
                || (strict && if above { py >= y } else { py <= y })
            {
                continue;
            }
            let Some(&tip) = beam_tip_points.get(key) else {
                continue;
            };
            // Otherwise the other voice's stem need only reach past this
            // note on the slur's side: a chord is placed by its far head.
            if if above { tip >= y } else { tip <= y } {
                continue;
            }
            let clearance = tip + offset + side * 0.5 * space;
            found = Some(found.map_or(clearance, |f| {
                if above {
                    f.min(clearance)
                } else {
                    f.max(clearance)
                }
            }));
        }
        found
    }
}
