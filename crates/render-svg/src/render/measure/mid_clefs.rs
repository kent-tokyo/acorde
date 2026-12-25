//! Small clefs for mid-bar clef changes.

use super::*;

/// Draw each mid-bar clef change before the first note it governs.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_mid_clefs(
    body: &mut String,
    score: &Score,
    (part, staff, measure_idx): (usize, usize, usize),
    mid_clefs: &[(f64, Clef)],
    note_points: &NotePoints,
    clef_gaps: &ClefGaps<'_>,
    (content_x0, content_w, total_beats): (f32, f32, f64),
    bottom_y: f32,
    space: f32,
) -> Result<(), RenderError> {
    for (offset, change) in mid_clefs {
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
                        - (glyphs::NOTEHEAD_RX_U + 0.25 + accidental_footprint_u(note) + arpeggio)
                            * space;
                    if host.is_none_or(|(b, hx)| onset < b - 1e-9 || (onset < b + 1e-9 && x < hx)) {
                        host = Some((onset, x));
                    }
                    break;
                }
            }
        }
        let right_x = host
            .map(|(_, x)| x)
            .unwrap_or_else(|| clef_gaps.x(content_x0, content_w, total_beats, *offset));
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
    Ok(())
}
