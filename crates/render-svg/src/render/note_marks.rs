use super::*;

pub(super) fn has_tab_position(note: &Note) -> bool {
    !note.tab_positions.is_empty() || note.tab_position.is_some()
}

/// Draw note-attached performance annotations. The semantic values are already part of the
/// score model; this layer only places stable SVG text/primitive hooks around the note.
pub(super) fn render_note_annotations(
    body: &mut String,
    note: &Note,
    x: f32,
    anchor_y: f32,
    stem_up: bool,
    space: f32,
) {
    let mut lanes = AnnotationLanes::default();
    if let Some(technique) = &note.technique_text {
        write_annotation_text(
            body,
            "acorde-technique-text",
            technique,
            x,
            annotation_y(anchor_y, stem_up, 6.8, &mut lanes, space),
            space,
            true,
        );
    }
    if note.fingering.is_some() || !note.fingerings.is_empty() {
        let fingering = if note.fingerings.is_empty() {
            note.fingering
                .map(|value| value.to_string())
                .unwrap_or_default()
        } else {
            note.fingerings
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join("/")
        };
        write_annotation_text(
            body,
            "acorde-fingering",
            &fingering,
            x,
            annotation_y(anchor_y, !stem_up, 5.0, &mut lanes, space),
            space,
            false,
        );
    }
}

/// MuseScore-style measure repeat sign: a slanted bar between two dots, centered in the measure
/// on the middle staff line, with the repeated measure count above it when more than one.
pub(super) fn render_measure_repeat_sign(
    body: &mut String,
    count: u8,
    cx: f32,
    bottom_y: f32,
    space: f32,
) {
    let cy = bottom_y - 2.0 * space;
    let _ = write!(
        body,
        r#"<g class="acorde-measure-repeat" data-acorde-kind="measure-repeat" data-count="{count}"><path d="M {},{} L {},{}" stroke="black" stroke-width="{}" stroke-linecap="butt"/><circle cx="{}" cy="{}" r="{}" fill="black"/><circle cx="{}" cy="{}" r="{}" fill="black"/>"#,
        f(cx - 0.75 * space),
        f(cy + 0.9 * space),
        f(cx + 0.75 * space),
        f(cy - 0.9 * space),
        f(0.4 * space),
        f(cx - 0.65 * space),
        f(cy - 0.45 * space),
        f(0.22 * space),
        f(cx + 0.65 * space),
        f(cy + 0.45 * space),
        f(0.22 * space)
    );
    if count > 1 {
        let _ = write!(
            body,
            r#"<text x="{}" y="{}" font-size="{}" text-anchor="middle">{count}</text>"#,
            f(cx),
            f(bottom_y - 5.2 * space),
            f(1.4 * space)
        );
    }
    body.push_str("</g>");
}

pub(crate) fn render_articulation(
    body: &mut String,
    articulation: &acorde_core::Articulation,
    x: f32,
    y: f32,
    dir: f32,
    space: f32,
) {
    if let Some(glyph) = smufl::articulation(articulation, x, y, dir, space) {
        body.push_str(&glyph);
        return;
    }
    match articulation {
        // Slides into and out of the note are drawn at the notehead (`render_chord_lines`).
        acorde_core::Articulation::Scoop
        | acorde_core::Articulation::Plop
        | acorde_core::Articulation::Doit
        | acorde_core::Articulation::Falloff => {}
        // Tapping: a "T" (left-hand tapping in a circle, as Guitar Pro draws it).
        acorde_core::Articulation::Tap | acorde_core::Articulation::LeftHandTap => {
            let left = matches!(articulation, acorde_core::Articulation::LeftHandTap);
            let class = if left {
                "acorde-left-hand-tap"
            } else {
                "acorde-tap"
            };
            let _ = write!(
                body,
                r#"<g class="acorde-articulation {class}"><text x="{}" y="{}" font-family="sans-serif" font-weight="bold" font-size="{}" text-anchor="middle">T</text>"#,
                f(x),
                f(y + 0.4 * space),
                f(1.1 * space)
            );
            if left {
                let _ = write!(
                    body,
                    r#"<circle cx="{}" cy="{}" r="{}" fill="none" stroke="black" stroke-width="{}"/>"#,
                    f(x),
                    f(y),
                    f(0.6 * space),
                    f(0.07 * space)
                );
            }
            body.push_str("</g>");
        }
        // Vibrato: a short wavy line centred over the note.
        acorde_core::Articulation::Vibrato => {
            let mut d = format!("M {},{}", f(x - 0.9 * space), f(y));
            for index in 0..6 {
                let x0 = x - 0.9 * space + index as f32 * 0.3 * space;
                let bump = if index % 2 == 0 { -0.22 } else { 0.22 };
                let _ = write!(
                    d,
                    " Q {},{} {},{}",
                    f(x0 + 0.15 * space),
                    f(y + bump * space),
                    f(x0 + 0.3 * space),
                    f(y)
                );
            }
            let _ = write!(
                body,
                r#"<path class="acorde-articulation acorde-vibrato" d="{d}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(0.1 * space)
            );
        }
        acorde_core::Articulation::Staccato => {
            let _ = write!(
                body,
                r#"<circle class="acorde-articulation acorde-staccato" cx="{}" cy="{}" r="{}" fill="black"/>"#,
                f(x),
                f(y),
                f(0.155 * space)
            );
        }
        acorde_core::Articulation::Tremolo(level) => write_annotation_text(
            body,
            "acorde-articulation acorde-ornament acorde-tremolo",
            &format!("tremolo {level}"),
            x,
            y + dir * 0.8 * space,
            space,
            true,
        ),
        _ => {}
    }
}

/// Collision box of an articulation around its anchor: a trill reaches away from the staff.
pub(crate) fn articulation_metrics(
    articulation: &acorde_core::Articulation,
    above: bool,
    space: f32,
) -> acorde_layout::GlyphMetrics {
    let trill = matches!(articulation, acorde_core::Articulation::Trill);
    let reach = if trill { 0.84 } else { 0.48 };
    let mut value = acorde_layout::GlyphMetrics::default();
    value.advance_mm = 0.0;
    value.left_mm = -0.48 * space;
    value.top_mm = -(if above { reach } else { 0.48 }) * space;
    value.width_mm = 0.96 * space;
    value.height_mm = (0.48 + reach) * space;
    value
}

/// Tremolo strokes across the stem (above or below the head of a stemless note).
pub(crate) fn write_stem_tremolo(
    body: &mut String,
    note: &Note,
    x: f32,
    anchor_y: f32,
    stem_up: bool,
    space: f32,
) {
    let Some(acorde_core::Articulation::Tremolo(strokes)) = note
        .visible_articulations()
        .find(|articulation| matches!(articulation, acorde_core::Articulation::Tremolo(_)))
    else {
        return;
    };
    let strokes = (*strokes).clamp(1, 4);
    let dir = if stem_up { -1.0 } else { 1.0 };
    let has_stem = !matches!(
        note.duration,
        Duration::Whole | Duration::Breve | Duration::Longa
    );
    let stem_x = if has_stem {
        x - dir * glyphs::NOTEHEAD_RX_U * space * 0.92
    } else {
        x
    };
    // Centre the strokes on the stem between notehead and tip (past the head when stemless).
    let centre = anchor_y + dir * if has_stem { 2.0 } else { 1.6 } * space;
    let gap = 0.45 * space;
    let first = centre - (f32::from(strokes) - 1.0) * gap / 2.0;
    let mut d = String::new();
    for index in 0..strokes {
        let y = first + f32::from(index) * gap;
        let _ = write!(
            d,
            "M {},{} L {},{} L {},{} L {},{} Z ",
            f(stem_x - 0.5 * space),
            f(y + 0.2 * space),
            f(stem_x + 0.5 * space),
            f(y - 0.2 * space),
            f(stem_x + 0.5 * space),
            f(y - 0.02 * space),
            f(stem_x - 0.5 * space),
            f(y + 0.38 * space)
        );
    }
    let _ = write!(
        body,
        r#"<path class="acorde-articulation acorde-tremolo" data-strokes="{strokes}" d="{}" fill="black"/>"#,
        d.trim_end()
    );
}

pub(super) fn note_annotation_lane_extents(note: &Note, voice_stem_up: bool) -> (f32, f32) {
    let stem_up = note.stem_up.unwrap_or(voice_stem_up);
    let mut lanes = AnnotationLanes::default();
    let mut reserve = |above: bool, preferred: f32| {
        lanes.reserve(above, preferred);
    };
    if note.dynamic.is_some() {
        reserve(note.dynamic_above.unwrap_or(stem_up), 4.0);
    }
    if note.chord_symbol.is_some() {
        reserve(true, 5.6);
    }
    if note.technique_text.is_some() {
        reserve(stem_up, 6.8);
    }
    if note.fingering.is_some() || !note.fingerings.is_empty() {
        reserve(!stem_up, 5.0);
    }
    if note.lyric.is_some() {
        reserve(
            false,
            if !stem_up && note.dynamic.is_some() {
                5.9
            } else {
                4.8
            },
        );
    }
    for (index, _) in note.visible_articulations().enumerate() {
        reserve(stem_up, 1.2 + index as f32);
    }
    (
        if lanes.above_distance > 0.0 {
            lanes.above_distance + 0.5
        } else {
            0.0
        },
        if lanes.below_distance > 0.0 {
            lanes.below_distance + 0.5
        } else {
            0.0
        },
    )
}

#[derive(Default)]
pub(super) struct AnnotationLanes {
    pub(super) above_distance: f32,
    pub(super) below_distance: f32,
}

impl AnnotationLanes {
    pub(super) fn reserve(&mut self, above: bool, preferred_distance: f32) -> f32 {
        if above {
            annotation_lane_distance(preferred_distance, &mut self.above_distance)
        } else {
            annotation_lane_distance(preferred_distance, &mut self.below_distance)
        }
    }
}

pub(super) fn annotation_y(
    anchor_y: f32,
    above: bool,
    preferred_distance: f32,
    lanes: &mut AnnotationLanes,
    space: f32,
) -> f32 {
    let distance = lanes.reserve(above, preferred_distance);
    if above {
        anchor_y - distance * space
    } else {
        anchor_y + distance * space
    }
}

pub(super) fn annotation_lane_distance(
    preferred_distance: f32,
    previous_distance: &mut f32,
) -> f32 {
    let distance = preferred_distance.max(if *previous_distance > 0.0 {
        *previous_distance + 1.0
    } else {
        0.0
    });
    *previous_distance = distance;
    distance
}

pub(crate) fn write_annotation_text(
    body: &mut String,
    class: &str,
    value: &str,
    x: f32,
    y: f32,
    space: f32,
    italic: bool,
) {
    write_annotation_text_sized(
        body,
        class,
        value,
        x,
        y,
        space,
        italic,
        if class.starts_with("acorde-lyric") {
            LYRIC_FONT_SIZE_U
        } else {
            annotation_font_size_u()
        },
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_annotation_text_sized(
    body: &mut String,
    class: &str,
    value: &str,
    x: f32,
    y: f32,
    space: f32,
    italic: bool,
    font_size: f32,
) {
    let style = if italic { " font-style=\"italic\"" } else { "" };
    let _ = write!(
        body,
        r#"<text class="{}" x="{}" y="{}" text-anchor="middle" font-family="serif" font-size="{}"{}>{}</text>"#,
        class,
        f(x),
        f(y),
        f(font_size * space),
        style,
        escape_xml(value)
    );
}

/// Widest single lyric line of a measure in staff spaces: per voice, the spacing width of each
/// note's widest syllable, summed, plus the lead before the first note.
pub(super) fn print_lyric_demand_u(score: &Score, measure: usize) -> f32 {
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure))
        .flat_map(|bar| &bar.voices)
        .map(|voice| {
            voice
                .iter()
                .filter_map(|note| {
                    note.lyric
                        .iter()
                        .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
                        .map(|lyric| {
                            lyric_width_with_char_width_u(&lyric.text, PRINT_LYRIC_CHAR_WIDTH_U)
                        })
                        .reduce(f32::max)
                })
                .sum::<f32>()
        })
        .fold(0.0, f32::max)
        * 1.1
}

pub(crate) fn lyric_width_u(text: &str) -> f32 {
    lyric_width_with_char_width_u(text, LYRIC_CHAR_WIDTH_U)
}

pub(crate) fn lyric_width_with_char_width_u(text: &str, char_width_u: f32) -> f32 {
    #[cfg(feature = "font-metrics")]
    if let Some(width) = crate::font_metrics::print_text_width(text, print_lyric_font_size_u()) {
        return width + LYRIC_WIDTH_PADDING_U;
    }
    estimated_chars(text) * char_width_u + LYRIC_WIDTH_PADDING_U
}

/// Characters of `text` as the width estimate counts them: a CJK or other full-width
/// character takes about 1.8 Latin ones.
fn estimated_chars(text: &str) -> f32 {
    text.chars()
        .map(|c| {
            if matches!(c, '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}'
                | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}' | '\u{ff00}'..='\u{ff60}' | '\u{20000}'..='\u{3fffd}')
            {
                1.8
            } else {
                1.0
            }
        })
        .sum()
}

/// A lyric collision box: the glyphs plus a small gap. It is narrower than the
/// spacing width so syllables spaced apart by the width estimate stay on one line.
pub(crate) fn lyric_collision_width_with_char_width_u(text: &str, char_width_u: f32) -> f32 {
    #[cfg(feature = "font-metrics")]
    if let Some(width) = crate::font_metrics::print_text_width(text, print_lyric_font_size_u()) {
        return width + 0.4;
    }
    estimated_chars(text) * char_width_u + 0.4
}

/// Emit an exact, browser-addressable microtone marker while retaining the readable fallback
/// label. The pitch index distinguishes markers on multi-pitch chords without requiring hosts to
/// infer ownership from SVG geometry.
pub(super) fn write_microtone_marker(
    body: &mut String,
    x: f32,
    y: f32,
    space: f32,
    pitch_index: usize,
    cents: i16,
) {
    let label = format!("{cents:+}c");
    let _ = write!(
        body,
        r#"<text class="acorde-microtone" data-acorde-microtone-cents="{}" data-acorde-pitch-index="{}" aria-label="microtone {} cents" x="{}" y="{}" text-anchor="middle" font-family="serif" font-size="{}">{}</text>"#,
        cents,
        pitch_index,
        cents,
        f(x),
        f(y),
        f(0.72 * space),
        escape_xml(&label)
    );
}

pub(crate) fn escape_xml(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&apos;".to_string(),
            other => other.to_string(),
        })
        .collect()
}
