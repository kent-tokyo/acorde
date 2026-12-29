use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_same_row_span(
    body: &mut String,
    span: &SpanMark,
    x1: f32,
    y1: f32,
    up1: bool,
    x2: f32,
    y2: f32,
    up2: bool,
    space: f32,
    slur_above: Option<bool>,
    slur_geometry: Option<SlurCurve>,
) {
    let (left, right) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
    match span {
        SpanMark::Hairpin { kind, start, end } => {
            let y = y1;
            let crescendo = matches!(kind, acorde_core::HairpinKind::Crescendo);
            let left_half = if crescendo { 0.0 } else { 0.45 * space };
            let right_half = if crescendo { 0.45 * space } else { 0.0 };
            write_hairpin_wedge(
                body,
                left,
                right,
                y,
                (left_half, right_half),
                space,
                false,
                (start, end),
            );
        }
        SpanMark::Slur { .. } => {
            if (x2 - x1).abs() < 0.6 * space {
                return;
            }
            let above = slur_above.unwrap_or(!up1);
            let direction = if x2 >= x1 { 1.0 } else { -1.0 };
            let side = if above { -1.0 } else { 1.0 };
            let ((start_x, start_y), (control_x, control_y), (end_x, end_y), _) = slur_geometry
                .unwrap_or_else(|| {
                    let anchors = (y1 + side * 0.65 * space, y2 + side * 0.65 * space);
                    (
                        (x1 + direction * 0.3 * space, anchors.0),
                        (
                            (x1 + x2) / 2.0,
                            slur_control_y(
                                above,
                                (y1, y2),
                                anchors,
                                None,
                                None,
                                8.0 * space,
                                space,
                            ),
                        ),
                        (x2 - direction * 0.3 * space, anchors.1),
                        above,
                    )
                });
            render_slur_ribbon(
                body, start_x, start_y, control_x, control_y, end_x, end_y, above, space,
            );
        }
        SpanMark::TrillLine { .. } => {
            body.push_str(&smufl::trill_line(left, right, y1, space).unwrap_or_default());
        }
        SpanMark::Glissando { .. } => {
            let y = if up1 || up2 {
                y1.min(y2) - 1.0 * space
            } else {
                y1.max(y2) + 1.0 * space
            };
            let bend = if up1 || up2 {
                -0.8 * space
            } else {
                0.8 * space
            };
            let _ = write!(
                body,
                r#"<path class="acorde-glissando" d="M {},{} Q {},{} {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(x1),
                f(y1),
                f((x1 + x2) / 2.0),
                f(y + bend),
                f(x2),
                f(y2),
                f(0.08 * space)
            );
        }
        SpanMark::Pedal { .. } if PEDAL_LINE_UNSIGNED.with(std::cell::Cell::get) => {
            let y = y1 + 2.0 * space + 0.12 * space;
            let _ = write!(
                body,
                r#"<g class="acorde-pedal" data-sign="false" data-above="false"><path d="M {},{} L {},{} L {},{}" fill="none" stroke="black" stroke-width="{}"/></g>"#,
                f(left),
                f(y - space),
                f(left),
                f(y),
                f(right),
                f(y),
                f(0.06 * space)
            );
        }
        SpanMark::Pedal { .. } => {
            let y = y1 + 2.0 * space;
            let _ = write!(
                body,
                r#"<g class="acorde-pedal" data-above="false"><text x="{}" y="{}" font-family="serif" font-size="{}">Ped.</text><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/></g>"#,
                f(left),
                f(y),
                f(SPAN_LABEL_FONT_U * space),
                f(left + span_label_advance_u("Ped.") * space),
                f(y + 0.12 * space),
                f(right),
                f(y + 0.12 * space),
                f(0.06 * space)
            );
        }
        SpanMark::Ottava { kind, .. } => {
            let label = match kind {
                acorde_core::OttavaKind::Vb8 => "8vb",
                acorde_core::OttavaKind::Ma15 => "15ma",
                acorde_core::OttavaKind::Mb15 => "15mb",
                _ => "8va",
            };
            let y = y1
                + (if matches!(
                    kind,
                    acorde_core::OttavaKind::Va8 | acorde_core::OttavaKind::Ma15
                ) {
                    -5.8
                } else {
                    1.5
                }) * space;
            let _ = write!(
                body,
                r#"<g class="acorde-ottava" data-above="{}"><text x="{}" y="{}" font-family="serif" font-style="italic" font-size="{}">{}</text>"#,
                y < y1,
                f(left),
                f(y),
                f(SPAN_LABEL_FONT_U * space),
                label,
            );
            // An octave line over a single note ends inside its own label: the label
            // alone marks it, rather than a dash drawn back through the text.
            let line_start = left + span_label_advance_u(label) * space;
            if right > line_start {
                let _ = write!(
                    body,
                    r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}" stroke-dasharray="{},{}"/>"#,
                    f(line_start),
                    f(y - SPAN_LABEL_LINE_RAISE_U * space),
                    f(right),
                    f(y - SPAN_LABEL_LINE_RAISE_U * space),
                    f(0.06 * space),
                    f(0.3 * space),
                    f(0.2 * space)
                );
            }
            body.push_str("</g>");
        }
        SpanMark::Harmony { .. } => {
            let y = y1.min(y2) - 6.8 * space;
            let _ = write!(
                body,
                r#"<line class="acorde-harmony-extender" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(left),
                f(y),
                f(right),
                f(y),
                f(0.07 * space)
            );
        }
        _ => {}
    }
}

/// Font size of the "Ped." and "8va"/"15ma" span labels, in staff spaces. It
/// matches the 3.24 mm expression-text floor at a 1.8 mm staff space.
pub(super) const SPAN_LABEL_FONT_U: f32 = 1.8;

/// A continued ottava line starts this far into its system.
pub(super) const OTTAVA_CONTINUATION_INDENT_U: f32 = 4.0;

/// A span label's line sits this far above the label baseline, near its x-height.
pub(super) const SPAN_LABEL_LINE_RAISE_U: f32 = 0.45;

/// Where a span label's line starts after the label, in staff spaces.
pub(crate) fn span_label_advance_u(label: &str) -> f32 {
    // Serif italic digits and lowercase letters average about 0.5 em.
    label.chars().count() as f32 * 0.5 * SPAN_LABEL_FONT_U + 0.4
}

/// Thickness of a tie or slur at its two ends, in staff spaces.
const CURVE_TIP_U: f32 = 0.05;

/// A tie arc from `(x1, y1)` to `(x2, y2)`: a filled crescent, thicker in the middle, whose
/// height grows a little with its length.
pub(super) fn write_tie_curve(
    body: &mut String,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    above: bool,
    space: f32,
) {
    if !x1.is_finite() || !x2.is_finite() || x2 <= x1 {
        return;
    }
    let length_u = (x2 - x1) / space;
    let height = (0.35 + 0.03 * length_u).min(0.8) * space;
    let dir = if above { -1.0 } else { 1.0 };
    let thickness = 0.2 * space;
    let (c1x, c2x) = (x1 + (x2 - x1) * 0.25, x1 + (x2 - x1) * 0.75);
    let (c1y, c2y) = (y1 + dir * height * 1.33, y2 + dir * height * 1.33);
    let _ = write!(
        body,
        r#"<path class="acorde-tie" d="M {},{} C {},{} {},{} {},{} C {},{} {},{} {},{} Z" fill="black" stroke="black" stroke-width="{}"/>"#,
        f(x1),
        f(y1),
        f(c1x),
        f(c1y),
        f(c2x),
        f(c2y),
        f(x2),
        f(y2),
        f(c2x),
        f(c2y - dir * thickness),
        f(c1x),
        f(c1y - dir * thickness),
        f(x1),
        f(y1),
        f(CURVE_TIP_U * space)
    );
}

/// Vertical offset of each pitch of `note` from its rendered anchor (the outer notehead on the
/// stem side, or the first tab string), so each tied pitch gets its own tie.
pub(super) fn pitch_offsets_from_anchor(
    note: &Note,
    tablature: Option<&acorde_core::TablatureConfig>,
    stem_up: bool,
    space: f32,
) -> Vec<f32> {
    if tablature.is_some() {
        let strings: Vec<u8> = (0..note.pitches.len())
            .map(|index| {
                note.tab_positions
                    .get(index)
                    .or(if index == 0 {
                        note.tab_position.as_ref()
                    } else {
                        None
                    })
                    .map_or(0, |position| position.string)
            })
            .collect();
        let first = note
            .tab_positions
            .first()
            .or(note.tab_position.as_ref())
            .map_or(0, |position| position.string);
        return strings
            .iter()
            .map(|string| {
                if *string == 0 {
                    0.0
                } else {
                    (f32::from(*string) - f32::from(first)) * space
                }
            })
            .collect();
    }
    // Staff positions differ by diatonic steps whatever the clef.
    let positions: Vec<i32> = note
        .pitches
        .iter()
        .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
        .collect();
    let outer = if stem_up {
        positions.iter().copied().min().unwrap_or(0)
    } else {
        positions.iter().copied().max().unwrap_or(0)
    };
    positions
        .iter()
        .map(|position| geometry::position_y(*position - outer, space))
        .collect()
}

/// The tied pitch pairs between two consecutive notes: every pitch of `current` that starts a
/// tie, matched to the same pitch (on tablature, the same string first) of `next`.
pub(super) fn tied_pitch_pairs(current: &Note, next: &Note) -> Vec<(usize, usize)> {
    (0..current.pitches.len())
        .filter(|index| current.pitch_tie_start(*index))
        .filter_map(|index| {
            let string = current.tab_positions.get(index).map(|tab| tab.string);
            let midi = current.pitches[index].to_midi();
            let same_string = string.and_then(|string| {
                next.tab_positions
                    .iter()
                    .position(|tab| tab.string == string)
                    .filter(|other| {
                        next.pitches.get(*other).map(acorde_core::Pitch::to_midi) == Some(midi)
                    })
            });
            same_string
                .or_else(|| {
                    next.pitches
                        .iter()
                        .position(|pitch| pitch.to_midi() == midi)
                })
                .map(|other| (index, other))
        })
        .collect()
}

/// Preserve an authored outgoing tie whose matching destination is absent.
/// The short open crescent is confined to the remaining horizontal lane; it
/// never asserts a connection to an unrelated pitch or a rest.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_outgoing_partial_ties(
    body: &mut String,
    note: &Note,
    point: NotePoint,
    offsets: &[f32],
    pitch_indices: &[usize],
    right_limit: f32,
    space: f32,
    shared: bool,
) {
    let (x, y, stem_up, _) = point;
    let head = glyphs::NOTEHEAD_RX_U * space;
    let start_x = x + head;
    let end_x = (x + 1.8 * space).min(right_limit);
    if end_x <= start_x + 0.2 * space {
        return;
    }
    let count = note.pitches.len();
    for &pitch_index in pitch_indices {
        let Some(pitch) = note.pitches.get(pitch_index) else {
            continue;
        };
        let rank = note
            .pitches
            .iter()
            .filter(|other| other.to_midi() < pitch.to_midi())
            .count();
        let doubled = 2 * rank + 1;
        let above = if shared {
            stem_up
        } else if count > 1 && doubled != count {
            doubled > count
        } else {
            !stem_up
        };
        let baseline = y
            + offsets.get(pitch_index).copied().unwrap_or(0.0)
            + if above { -0.45 } else { 0.45 } * space;
        write_tie_curve(body, start_x, baseline, end_x, baseline, above, space);
    }
}

/// Whether several voices sound in the bar. Ties then curve to the stem side of their own
/// voice, away from the other one, for every note of a chord.
fn shares_staff(measure: &Measure) -> bool {
    measure
        .voices
        .iter()
        .filter(|voice| voice.iter().any(|note| !note.is_rest && !note.hidden))
        .count()
        > 1
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_ties(
    body: &mut String,
    score: &Score,
    points: &NotePointMap,
    measure_lefts: &HashMap<(usize, usize), f32>,
    row_edges: &[(f32, f32)],
    space: f32,
) {
    // A tie leaves the notehead on the side away from the stem (or the side given for a chord
    // member), from just past one head to just before the next, with a shallow arch.
    let draw = |body: &mut String, from: NotePoint, to: NotePoint, above: Option<bool>| {
        let (x1, y1, up1, row1) = from;
        let (x2, y2, up2, row2) = to;
        let above = above.unwrap_or(!(up1 && up2));
        let lift = if above { -0.45 } else { 0.45 } * space;
        let head = glyphs::NOTEHEAD_RX_U * space;
        if row1 == row2 {
            write_tie_curve(
                body,
                x1 + head,
                y1 + lift,
                x2 - head,
                y2 + lift,
                above,
                space,
            );
        } else {
            write_tie_curve(
                body,
                x1 + head,
                y1 + lift,
                row_edges[row1].1,
                y1 + lift,
                above,
                space,
            );
            // Resume after the new system's clef and key signature, as a carried
            // slur does, rather than across them.
            let resume = measure_lefts
                .iter()
                .filter(|((row, _), _)| *row == row2)
                .map(|(_, &x)| x)
                .fold(f32::INFINITY, f32::min);
            let resume = if resume.is_finite() {
                resume.max(row_edges[row2].0).min(x2 - head - space)
            } else {
                row_edges[row2].0
            };
            write_tie_curve(body, resume, y2 + lift, x2 - head, y2 + lift, above, space);
        }
    };
    for (part, p) in score.parts.iter().enumerate() {
        for (staff, s) in p.staves.iter().enumerate() {
            let tablature = s.tablature.as_ref();
            for voice in 0..4 {
                for measure in 0..s.measures.len() {
                    let notes = &s.measures[measure].voices[voice];
                    let shared = shares_staff(&s.measures[measure]);
                    for (note, current) in notes.iter().enumerate() {
                        // A hidden note sounds through its tie; nothing is drawn for it.
                        if !current.tie_start || current.is_rest || current.hidden {
                            continue;
                        }
                        let Some(&a) = points.get(&(part, staff, measure, voice, note)) else {
                            continue;
                        };
                        let from_offsets =
                            pitch_offsets_from_anchor(current, tablature, a.2, space);
                        let started: Vec<usize> = (0..current.pitches.len())
                            .filter(|&index| current.pitch_tie_start(index))
                            .collect();
                        // If the voice ends, another voice can take the tie at the
                        // same beat. A later bar is eligible only at the bar boundary.
                        // A cue note's timeline is padded by hidden rests; its tie goes to
                        // the next cue note in its voice, in this bar or the next.
                        let cue_successor = || {
                            let visible = |notes: &'_ [Note], from: usize| {
                                (from..notes.len())
                                    .find(|&i| !(notes[i].is_rest && notes[i].hidden))
                            };
                            visible(notes, note + 1)
                                .map(|i| (&notes[i], (part, staff, measure, voice, i)))
                                .or_else(|| {
                                    let next = &s.measures.get(measure + 1)?.voices[voice];
                                    visible(next, 0)
                                        .map(|i| (&next[i], (part, staff, measure + 1, voice, i)))
                                })
                        };
                        let successor = if current.is_cue {
                            cue_successor()
                        } else if let Some(next) = notes.get(note + 1) {
                            Some((next, (part, staff, measure, voice, note + 1)))
                        } else if measured_print_active() {
                            let end_beat: f64 = notes[..=note].iter().map(Note::beats).sum();
                            let bar_beats = staff_facts::measure_beats(
                                s,
                                measure,
                                &score.settings.time_signature,
                            );
                            let destination = if end_beat < bar_beats - 1e-9 {
                                Some((measure, end_beat))
                            } else if (end_beat - bar_beats).abs() < 1e-9 {
                                Some((measure + 1, 0.0))
                            } else {
                                None
                            };
                            destination.and_then(|(m, beat)| {
                                let bar = s.measures.get(m)?;
                                let own_next = (m != measure)
                                    .then(|| bar.voices[voice].first())
                                    .flatten()
                                    .map(|next| (next, (part, staff, m, voice, 0)));
                                own_next.or_else(|| {
                                    bar.voices
                                        .iter()
                                        .enumerate()
                                        .filter(|(v, _)| *v != voice)
                                        .find_map(|(v, notes)| {
                                            let mut onset = 0.0;
                                            for (index, target) in notes.iter().enumerate() {
                                                let matches = !target.is_rest
                                                    && !target.is_grace
                                                    && !target.is_cue
                                                    && (onset - beat).abs() < 1e-9
                                                    && target.pitches.iter().enumerate().any(
                                                        |(pitch, p)| {
                                                            target.pitch_tie_end(pitch)
                                                                && started.iter().any(|from| {
                                                                    current.pitches[*from].to_midi()
                                                                        == p.to_midi()
                                                                })
                                                        },
                                                    );
                                                if matches {
                                                    return Some((
                                                        target,
                                                        (part, staff, m, v, index),
                                                    ));
                                                }
                                                onset += target.beats();
                                            }
                                            None
                                        })
                                })
                            })
                        } else {
                            s.measures
                                .get(measure + 1)
                                .and_then(|next_measure| next_measure.voices[voice].first())
                                .map(|next| (next, (part, staff, measure + 1, voice, 0)))
                        };
                        let Some((next, next_key, b)) = successor
                            .and_then(|(next, key)| {
                                points.get(&key).map(|&point| (next, key, point))
                            })
                            .filter(|(next, _, _)| !next.is_rest || measured_print_active())
                            .filter(|(next, _, _)| !next.hidden)
                        else {
                            if measured_print_active() {
                                render_outgoing_partial_ties(
                                    body,
                                    current,
                                    a,
                                    &from_offsets,
                                    &started,
                                    row_edges[a.3].1,
                                    space,
                                    shared,
                                );
                            }
                            continue;
                        };
                        let to_offsets = pitch_offsets_from_anchor(next, tablature, b.2, space);
                        // Coordinates on another system are in a different horizontal lane.
                        let partial_right_limit = if a.3 == b.3 {
                            (b.0 - glyphs::NOTEHEAD_RX_U * space).min(row_edges[a.3].1)
                        } else {
                            row_edges[a.3].1
                        };
                        let pairs = if next.is_rest {
                            Vec::new()
                        } else {
                            let pairs = tied_pitch_pairs(current, next);
                            if measured_print_active() && next_key.3 != voice {
                                pairs
                                    .into_iter()
                                    .filter(|(_, to)| next.pitch_tie_end(*to))
                                    .collect()
                            } else {
                                pairs
                            }
                        };
                        if pairs.is_empty() && !measured_print_active() {
                            // Preserve the legacy respelled-chord fallback.
                            draw(body, a, b, shared.then_some(a.2));
                            continue;
                        }
                        // In a chord, ties on the upper notes bow up and on the lower notes down.
                        let count = current.pitches.len();
                        let rank = |index: usize| {
                            let midi = current.pitches[index].to_midi();
                            current
                                .pitches
                                .iter()
                                .filter(|pitch| pitch.to_midi() < midi)
                                .count()
                        };
                        for &(from, to) in &pairs {
                            let dy1 = from_offsets.get(from).copied().unwrap_or(0.0);
                            let dy2 = to_offsets.get(to).copied().unwrap_or(0.0);
                            let doubled = 2 * rank(from) + 1;
                            let above = if shared {
                                Some(a.2)
                            } else {
                                (count > 1 && doubled != count).then_some(doubled > count)
                            };
                            draw(
                                body,
                                (a.0, a.1 + dy1, a.2, a.3),
                                (b.0, b.1 + dy2, b.2, b.3),
                                above,
                            );
                        }
                        // A chord member may tie into another voice's chord at the same onset.
                        for from in (0..count).filter(|index| {
                            current.pitch_tie_start(*index)
                                && !pairs.iter().any(|(paired, _)| paired == index)
                        }) {
                            let midi = current.pitches[from].to_midi();
                            let (_, _, next_measure, next_voice, next_index) = next_key;
                            let next_onset: f64 = s.measures[next_measure].voices[next_voice]
                                [..next_index]
                                .iter()
                                .map(Note::beats)
                                .sum();
                            let target = s.measures[next_measure]
                                .voices
                                .iter()
                                .enumerate()
                                .filter(|(other, _)| *other != voice)
                                .flat_map(|(other, notes)| {
                                    notes.iter().enumerate().map(move |(index, note)| {
                                        ((part, staff, next_measure, other, index), note)
                                    })
                                })
                                .find_map(|(key, note)| {
                                    let point = points.get(&key)?;
                                    let to = note.pitches.iter().enumerate().position(
                                        |(index, pitch)| {
                                            !note.is_rest
                                                && pitch.to_midi() == midi
                                                && (!measured_print_active()
                                                    || note.pitch_tie_end(index))
                                        },
                                    )?;
                                    let same_onset = if measured_print_active() {
                                        let onset: f64 = s.measures[next_measure].voices[key.3]
                                            [..key.4]
                                            .iter()
                                            .map(Note::beats)
                                            .sum();
                                        !note.is_grace
                                            && !note.is_cue
                                            && (onset - next_onset).abs() < 1e-9
                                    } else {
                                        (point.0 - b.0).abs() < 0.5 && point.3 == b.3
                                    };
                                    same_onset.then_some((*point, note, to))
                                });
                            let Some((point, note, to)) = target else {
                                if measured_print_active() {
                                    render_outgoing_partial_ties(
                                        body,
                                        current,
                                        a,
                                        &from_offsets,
                                        &[from],
                                        partial_right_limit,
                                        space,
                                        shared,
                                    );
                                }
                                continue;
                            };
                            let dy1 = from_offsets.get(from).copied().unwrap_or(0.0);
                            let dy2 = pitch_offsets_from_anchor(note, tablature, point.2, space)
                                .get(to)
                                .copied()
                                .unwrap_or(0.0);
                            let doubled = 2 * rank(from) + 1;
                            let above = if shared {
                                Some(a.2)
                            } else {
                                (count > 1 && doubled != count).then_some(doubled > count)
                            };
                            draw(
                                body,
                                (a.0, a.1 + dy1, a.2, a.3),
                                (point.0, point.1 + dy2, point.2, point.3),
                                above,
                            );
                        }
                    }
                }
            }
        }
    }
    for (part, p) in score.parts.iter().enumerate() {
        for (staff, s) in p.staves.iter().enumerate() {
            for (measure, bar) in s.measures.iter().enumerate() {
                let shared = shares_staff(bar);
                for (voice, notes) in bar.voices.iter().enumerate() {
                    for (index, note) in notes.iter().enumerate() {
                        if note.is_rest || !note.pitch_incoming_partial_ties.contains(&true) {
                            continue;
                        }
                        let Some(&(x, y, stem_up, row)) =
                            points.get(&(part, staff, measure, voice, index))
                        else {
                            continue;
                        };
                        let offsets =
                            pitch_offsets_from_anchor(note, s.tablature.as_ref(), stem_up, space);
                        for (pitch_index, incoming) in note
                            .pitch_incoming_partial_ties
                            .iter()
                            .copied()
                            .enumerate()
                            .take(note.pitches.len())
                        {
                            if !incoming {
                                continue;
                            }
                            let rank = note
                                .pitches
                                .iter()
                                .filter(|pitch| {
                                    pitch.to_midi() < note.pitches[pitch_index].to_midi()
                                })
                                .count();
                            let doubled = 2 * rank + 1;
                            let above = if shared {
                                stem_up
                            } else if note.pitches.len() > 1 && doubled != note.pitches.len() {
                                doubled > note.pitches.len()
                            } else {
                                !stem_up
                            };
                            let y = y
                                + offsets.get(pitch_index).copied().unwrap_or(0.0)
                                + if above { -0.45 * space } else { 0.45 * space };
                            let end = x - glyphs::NOTEHEAD_RX_U * space;
                            let left = measure_lefts
                                .get(&(row, measure))
                                .copied()
                                .unwrap_or(end - 1.5 * space);
                            let start = (end - 1.5 * space).max(left + 0.12 * space);
                            write_tie_curve(body, start, y, end, y, above, space);
                        }
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_span_segment(
    body: &mut String,
    span: &SpanMark,
    x1: f32,
    y1: f32,
    up: bool,
    slur_above: Option<bool>,
    x2: f32,
    space: f32,
    start: bool,
    progress: (f32, f32),
) {
    // The first segment of a pedal or ottava that continues on a later system
    // carries its "Ped." or "8va" label, like a span within one system.
    if start && matches!(span, SpanMark::Pedal { .. } | SpanMark::Ottava { .. }) {
        render_same_row_span(body, span, x1, y1, up, x2, y1, up, space, None, None);
        return;
    }
    match span {
        SpanMark::Hairpin {
            kind,
            start: start_addr,
            end,
        } => {
            let y = y1;
            let crescendo = matches!(kind, acorde_core::HairpinKind::Crescendo);
            let half_width = |t: f32| 0.45 * space * if crescendo { t } else { 1.0 - t };
            write_hairpin_wedge(
                body,
                x1,
                x2,
                y,
                (half_width(progress.0), half_width(progress.1)),
                space,
                true,
                (start_addr, end),
            );
        }
        SpanMark::Slur { .. } => {
            let above = slur_above.unwrap_or(!up);
            let side = if above { -1.0 } else { 1.0 };
            let anchor_y = y1 + side * 0.65 * space;
            let (start_x, end_x) = if start {
                (x1 + 0.3 * space, x2)
            } else {
                (x1, x2 - 0.3 * space)
            };
            let control_y = anchor_y + side * 1.8 * space;
            render_slur_ribbon(
                body,
                start_x,
                anchor_y,
                (start_x + end_x) / 2.0,
                control_y,
                end_x,
                anchor_y,
                above,
                space,
            );
        }
        SpanMark::TrillLine { .. } => {
            body.push_str(&smufl::trill_line(x1, x2, y1, space).unwrap_or_default());
        }
        SpanMark::Glissando { .. } => {
            render_curve(body, "acorde-glissando", x1, y1, x2, y1, up, space)
        }
        SpanMark::Pedal { .. } => {
            let y = y1 + 2.0 * space;
            let _ = write!(
                body,
                r#"<g class="acorde-pedal" data-continuation="true" data-above="false"><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/></g>"#,
                f(x1),
                f(y),
                f(x2),
                f(y),
                f(0.06 * space)
            );
        }
        SpanMark::Ottava { kind, .. } => {
            let y = y1
                + (if matches!(
                    kind,
                    acorde_core::OttavaKind::Va8 | acorde_core::OttavaKind::Ma15
                ) {
                    -5.8
                } else {
                    1.5
                }) * space;
            let _ = write!(
                body,
                r#"<line class="acorde-ottava" data-continuation="true" data-above="{}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}" stroke-dasharray="{},{}"/>"#,
                y < y1,
                // Start after the clef, clear of the system's measure number.
                f((x1 + OTTAVA_CONTINUATION_INDENT_U * space).min(x2)),
                f(y - SPAN_LABEL_LINE_RAISE_U * space),
                f(x2),
                f(y - SPAN_LABEL_LINE_RAISE_U * space),
                f(0.06 * space),
                f(0.3 * space),
                f(0.2 * space)
            );
        }
        SpanMark::Harmony { .. } => {
            let y = y1 - 6.8 * space;
            let _ = write!(
                body,
                r#"<line class="acorde-harmony-extender" data-continuation="true" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(x1),
                f(y),
                f(x2),
                f(y),
                f(0.07 * space)
            );
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_curve(
    body: &mut String,
    class: &str,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    above: bool,
    space: f32,
) {
    let y = if above {
        y1.min(y2) - space
    } else {
        y1.max(y2) + space
    };
    let bend = if above { -0.8 * space } else { 0.8 * space };
    let _ = write!(
        body,
        r#"<path class="{}" d="M {},{} Q {},{} {},{}" fill="none" stroke="black" stroke-width="{}"/>"#,
        class,
        f(x1),
        f(y1),
        f((x1 + x2) / 2.0),
        f(y + bend),
        f(x2),
        f(y2),
        f(0.08 * space)
    );
}

/// A closed, tapered bow remains visible at print scale without square stroke
/// ends. The two coincident endpoints taper to zero; the inner control stays
/// toward the noteheads, leaving the thickest part near the middle.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_slur_ribbon(
    body: &mut String,
    x1: f32,
    y1: f32,
    control_x: f32,
    control_y: f32,
    x2: f32,
    y2: f32,
    above: bool,
    space: f32,
) {
    // The inner edge sits 0.36 spaces inside the outer one, across the slur's chord
    // rather than straight down: a steep slur, as from a bass note up to the next
    // note of its voice on the treble staff (Brahms, "Mein wundes Herz", bars
    // 20-22, v102 print holdout), otherwise thinned to a hairline.
    let (dx, dy) = (x2 - x1, y2 - y1);
    let length = dx.hypot(dy);
    let (mut nx, mut ny) = if length > f32::EPSILON {
        (-dy / length, dx / length)
    } else {
        (0.0, 1.0)
    };
    // Point the offset from the control point towards the chord.
    let (mx, my) = ((x1 + x2) / 2.0 - control_x, (y1 + y2) / 2.0 - control_y);
    let inward = if mx * nx + my * ny == 0.0 {
        if above { ny > 0.0 } else { ny < 0.0 }
    } else {
        mx * nx + my * ny > 0.0
    };
    if !inward {
        nx = -nx;
        ny = -ny;
    }
    let inner_x = control_x + 0.36 * space * nx;
    let inner_y = control_y + 0.36 * space * ny;
    let _ = write!(
        body,
        r#"<path class="acorde-slur" d="M {},{} Q {},{} {},{} Q {},{} {},{} Z" fill="black" stroke="black" stroke-width="{}" stroke-linejoin="round"/>"#,
        f(x1),
        f(y1),
        f(control_x),
        f(control_y),
        f(x2),
        f(y2),
        f(inner_x),
        f(inner_y),
        f(x1),
        f(y1),
        f(CURVE_TIP_U * space),
    );
}
