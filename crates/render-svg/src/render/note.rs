use super::*;

/// The y-coordinate of a note's stem-side notehead (for chords: whichever pitch is
/// "outermost" in the stem direction — the same pitch `render_pitched_note` attaches the
/// stem to). Used for beam planning, which needs this before any note is actually drawn.
pub(super) fn note_attach_y(
    note: &Note,
    clef_bottom: i32,
    stem_up: bool,
    staff_bottom_y: f32,
    space: f32,
) -> f32 {
    let positions: Vec<i32> = note
        .pitches
        .iter()
        .map(|p| geometry::staff_position(&p.step, p.octave, clef_bottom))
        .collect();
    let outer = if stem_up {
        positions.iter().copied().min().unwrap_or(0)
    } else {
        positions.iter().copied().max().unwrap_or(0)
    };
    staff_bottom_y + geometry::position_y(outer, space)
}

/// The outer head closest to the beam, as opposed to the visible stem's starting head.
pub(super) fn note_beam_head_y(
    note: &Note,
    clef_bottom: i32,
    stem_up: bool,
    staff_bottom_y: f32,
    space: f32,
) -> f32 {
    note_attach_y(note, clef_bottom, !stem_up, staff_bottom_y, space)
}

/// Return the rendered anchor point for a note, including authored placement offsets.
///
/// All note-connected geometry (hit-test metadata, lyrics, tuplets, stems, and annotations)
/// must use this helper so a MusicXML placement edit cannot leave one connected element behind.
pub(super) fn note_anchor_y(
    note: &Note,
    clef_bottom: i32,
    stem_up: bool,
    staff_bottom_y: f32,
    space: f32,
    tablature: Option<&acorde_core::TablatureConfig>,
) -> f32 {
    let base = if note.is_rest {
        staff_bottom_y - 2.0 * space
    } else if let Some(tab) = tablature {
        tab_note_y(note, tab, staff_bottom_y, space)
    } else {
        note_attach_y(note, clef_bottom, stem_up, staff_bottom_y, space)
    };
    base + note_placement_offsets_u(note).1 * space
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_note(
    body: &mut String,
    note: &Note,
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    note_idx: usize,
    clef: &Clef,
    clef_bottom: i32,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    voice_stem_up: bool,
    beam_tip: Option<f32>,
    interactive: bool,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    opening_accidental_offset: f32,
    tablature: Option<&acorde_core::TablatureConfig>,
    tablature_rhythm_display: TablatureRhythmDisplay,
    tablature_fret_mark_style: acorde_core::TablatureFretMarkStyle,
) -> Result<(), RenderError> {
    let (_, offset_y) = note_placement_offsets_u(note);
    let placed_staff_bottom_y = staff_bottom_y + offset_y * space;
    let addr = format!("{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}");
    let kind = if note.is_rest { "rest" } else { "note" };
    let mut special_class = String::new();
    if note.is_grace {
        special_class.push_str(" acorde-grace");
    }
    if note.is_cue {
        special_class.push_str(" acorde-cue");
    }
    // A hidden note or rest keeps its place (and its hit target when interactive) but draws
    // nothing; a host stylesheet can show `.acorde-hidden` greyed out while editing.
    let hidden = if note.hidden {
        special_class.push_str(" acorde-hidden");
        " visibility=\"hidden\""
    } else {
        ""
    };
    if note.is_unpitched {
        special_class.push_str(" acorde-unpitched");
        special_class.push_str(" acorde-percussion-notehead-");
        special_class.push_str(
            crate::percussion_notehead_resource_id(&note.note_head)
                .trim_start_matches("acorde-percussion-notehead-"),
        );
    }
    let stem_up = note.stem_up.unwrap_or(voice_stem_up);
    let anchor_y = note_anchor_y(note, clef_bottom, stem_up, staff_bottom_y, space, tablature);
    let transform = if note.is_grace || note.is_cue {
        format!(
            " transform=\"translate({} {}) scale({GRACE_SCALE}) translate({} {})\"",
            f(x),
            f(anchor_y),
            f(-x),
            f(-anchor_y)
        )
    } else {
        String::new()
    };
    let mut g = String::new();
    if interactive || measured_print_active() {
        let _ = write!(
            g,
            r#"<g class="acorde-{kind}{special_class}" data-acorde-kind="{kind}" data-part="{part}" data-staff="{staff}" data-measure="{measure_idx}" data-voice="{voice_idx}" data-note="{note_idx}" data-note-addr="{addr}"{unpitched}{instrument_id}{percussion_head}{transform}{hidden}>"#,
            unpitched = if note.is_unpitched {
                " data-acorde-unpitched=\"true\""
            } else {
                ""
            },
            instrument_id = note
                .instrument_id
                .as_deref()
                .map(|id| format!(" data-acorde-instrument-id=\"{}\"", escape_xml(id)))
                .unwrap_or_default(),
            percussion_head = if note.is_unpitched {
                format!(
                    " data-acorde-percussion-notehead=\"{}\"",
                    crate::percussion_notehead_resource_id(&note.note_head)
                )
            } else {
                String::new()
            },
        );
    } else {
        let _ = write!(
            g,
            r#"<g class="acorde-{kind}{special_class}"{transform}{hidden}>"#
        );
    }
    body.push_str(&g);

    render_note_content(
        body,
        note,
        part,
        staff,
        measure_idx,
        voice_idx,
        note_idx,
        clef,
        clef_bottom,
        x,
        placed_staff_bottom_y,
        anchor_y,
        space,
        stem_up,
        beam_tip,
        interactive,
        mandatory,
        courtesy,
        opening_accidental_offset,
        tablature,
        tablature_rhythm_display,
        tablature_fret_mark_style,
    )?;
    if !measured_print_active()
        && tablature.is_none()
        && !note.is_rest
        && !note.is_unpitched
        && let Some(upward) = note.arpeggiate
    {
        write_arpeggio(
            body,
            note,
            clef_bottom,
            x,
            placed_staff_bottom_y,
            space,
            upward,
        );
    }

    body.push_str("</g>");
    Ok(())
}

/// A rolled-chord wavy line left of the chord (and its accidentals), a little beyond its outer
/// noteheads, with an arrowhead at the foot for a downward roll.
pub(super) fn write_arpeggio(
    body: &mut String,
    note: &Note,
    clef_bottom: i32,
    x: f32,
    staff_bottom_y: f32,
    space: f32,
    upward: bool,
) {
    let ys: Vec<f32> = note
        .pitches
        .iter()
        .map(|pitch| {
            staff_bottom_y
                + geometry::position_y(
                    geometry::staff_position(&pitch.step, pitch.octave, clef_bottom),
                    space,
                )
        })
        .collect();
    let (Some(top), Some(bottom)) = (
        ys.iter().copied().reduce(f32::min),
        ys.iter().copied().reduce(f32::max),
    ) else {
        return;
    };
    let (top, bottom) = (top - 0.6 * space, bottom + 0.6 * space);
    let line_x = x - (glyphs::NOTEHEAD_RX_U + 0.45 + accidental_footprint_u(note)) * space;
    write_arpeggio_span(body, line_x, top, bottom, upward, space);
}

pub(super) fn write_arpeggio_span(
    body: &mut String,
    line_x: f32,
    top: f32,
    bottom: f32,
    upward: bool,
    space: f32,
) {
    let half_wave = 0.25 * space;
    let mut d = format!("M {} {}", f(line_x), f(top));
    let mut y = top;
    let mut side = 1.0;
    while y + half_wave < bottom {
        y += half_wave;
        let _ = write!(d, " L {} {}", f(line_x + side * 0.18 * space), f(y));
        side = -side;
    }
    let _ = write!(d, " L {} {}", f(line_x), f(bottom));
    let _ = write!(
        body,
        r#"<path class="acorde-arpeggio" d="{d}" fill="none" stroke="black" stroke-width="{}" stroke-linejoin="round"/>"#,
        f(0.12 * space)
    );
    if !upward {
        let _ = write!(
            body,
            r#"<path class="acorde-arpeggio-arrow" d="M {} {} L {} {} L {} {} Z" fill="black"/>"#,
            f(line_x - 0.3 * space),
            f(bottom - 0.5 * space),
            f(line_x + 0.3 * space),
            f(bottom - 0.5 * space),
            f(line_x),
            f(bottom + 0.1 * space)
        );
    }
}

/// MusicXML numbers join simultaneous rolled chords, including endpoints on
/// different staves. Use final note geometry so clefs and cross-staff placement
/// cannot shorten a group to the first chord member.
pub(super) fn render_grouped_arpeggios(
    body: &mut String,
    score: &Score,
    points: &NotePointMap,
    space: f32,
) {
    struct Member {
        left: f32,
        top: f32,
        bottom: f32,
        group: Option<(u16, bool)>,
    }
    let mut onsets: std::collections::BTreeMap<(usize, usize, i64, i64), Vec<Member>> =
        std::collections::BTreeMap::new();
    for (p, part) in score.parts.iter().enumerate() {
        for (s, staff) in part.staves.iter().enumerate() {
            for (m, measure) in staff.measures.iter().enumerate() {
                if staff_facts::tablature_at(staff, m).is_some() {
                    continue;
                }
                for (v, voice) in measure.voices.iter().enumerate() {
                    let mut beat = 0.0_f64;
                    for (i, note) in voice.iter().enumerate() {
                        let start = beat;
                        beat += note.beats();
                        if note.hidden || note.is_rest || note.is_unpitched {
                            continue;
                        }
                        let Some(&(x, y, stem_up, _)) = points.get(&(p, s, m, v, i)) else {
                            continue;
                        };
                        let positions: Vec<_> = note
                            .pitches
                            .iter()
                            .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
                            .collect();
                        let Some(reference) = (if stem_up {
                            positions.iter().min()
                        } else {
                            positions.iter().max()
                        }) else {
                            continue;
                        };
                        let mut top = f32::INFINITY;
                        let mut bottom = f32::NEG_INFINITY;
                        for position in positions.iter() {
                            let py = y - (*position - *reference) as f32 * 0.5 * space;
                            top = top.min(py);
                            bottom = bottom.max(py);
                        }
                        let key = (
                            p,
                            m,
                            (start * 1_000_000.0).round() as i64,
                            if note.is_grace {
                                (x * 100.0).round() as i64
                            } else {
                                0
                            },
                        );
                        onsets.entry(key).or_default().push(Member {
                            left: x
                                - (glyphs::NOTEHEAD_RX_U + 0.45 + accidental_footprint_u(note))
                                    * space,
                            top,
                            bottom,
                            group: note
                                .arpeggiate
                                .map(|up| (note.arpeggio_number.unwrap_or(1), up)),
                        });
                    }
                }
            }
        }
    }
    for ((part, measure, _, _), members) in onsets {
        let mut groups = std::collections::BTreeMap::<(u16, bool), (f32, f32, f32)>::new();
        for member in &members {
            if let Some(group) = member.group {
                let bounds =
                    groups
                        .entry(group)
                        .or_insert((member.left, member.top, member.bottom));
                bounds.0 = bounds.0.min(member.left);
                bounds.1 = bounds.1.min(member.top);
                bounds.2 = bounds.2.max(member.bottom);
            }
        }
        for ((number, upward), (mut left, top, bottom)) in groups {
            for member in &members {
                if member.top <= bottom && member.bottom >= top {
                    left = left.min(member.left);
                }
            }
            let _ = write!(
                body,
                r#"<g data-arpeggio-number="{number}" data-part="{part}" data-measure="{measure}">"#
            );
            write_arpeggio_span(
                body,
                left,
                top - 0.6 * space,
                bottom + 0.6 * space,
                upward,
                space,
            );
            body.push_str("</g>");
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_note_content(
    body: &mut String,
    note: &Note,
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    note_idx: usize,
    clef: &Clef,
    clef_bottom: i32,
    x: f32,
    placed_staff_bottom_y: f32,
    anchor_y: f32,
    space: f32,
    stem_up: bool,
    beam_tip: Option<f32>,
    interactive: bool,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    opening_accidental_offset: f32,
    tablature: Option<&acorde_core::TablatureConfig>,
    tablature_rhythm_display: TablatureRhythmDisplay,
    tablature_fret_mark_style: acorde_core::TablatureFretMarkStyle,
) -> Result<(), RenderError> {
    if note.is_rest {
        render_rest(
            body,
            &note.duration,
            note.dot_count,
            x,
            placed_staff_bottom_y,
            space,
            tablature.map_or(5, |tab| tab.lines),
        );
    } else if let Some(tab) = tablature {
        validate_tab_note(note, tab, space)?;
        render_tab_note(
            body,
            note,
            tab,
            x,
            placed_staff_bottom_y,
            space,
            interactive,
            tablature_rhythm_display,
            tablature_fret_mark_style,
            stem_up,
        );
        render_note_annotations(body, note, x, anchor_y, stem_up, space);
    } else {
        render_pitched_note(
            body,
            note,
            part,
            staff,
            measure_idx,
            voice_idx,
            note_idx,
            clef,
            clef_bottom,
            x,
            placed_staff_bottom_y,
            space,
            stem_up,
            beam_tip,
            mandatory,
            courtesy,
            opening_accidental_offset,
        )?;
        render_note_annotations(body, note, x, anchor_y, stem_up, space);
        if note.grace_slash {
            let y1 = anchor_y - if stem_up { 1.8 } else { -1.8 } * space;
            let y2 = anchor_y + if stem_up { 0.4 } else { -0.4 } * space;
            let _ = write!(
                body,
                r#"<line class="acorde-grace-slash" x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
                f(x - 0.5 * space),
                f(y1),
                f(x + 0.5 * space),
                f(y2),
                f(0.1 * space)
            );
        }
    }
    Ok(())
}
