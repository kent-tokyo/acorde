//! Semantic-annotation collision ownership for SVG rendering.

use std::collections::HashMap;
use std::fmt::Write as _;

use acorde_core::{Articulation, Measure};
use acorde_layout::{GlyphCollisionClass, GlyphCollisionDirection, GlyphMetrics, GlyphPlacement};

use crate::RenderError;
use crate::SVG_ANNOTATION_COLLISION_GAP_PX;
use crate::collision::CollisionOwner;
use crate::render::{NoteKey, NotePoint, render_articulation, write_annotation_text_sized};

#[derive(Clone, Copy)]
pub(crate) struct Kinds {
    pub(crate) lyrics: bool,
    pub(crate) dynamics_and_chords: bool,
    pub(crate) articulations: bool,
}

impl Kinds {
    pub(crate) const ALL: Self = Self {
        lyrics: true,
        dynamics_and_chords: true,
        articulations: true,
    };
}

enum SemanticAnnotation<'a> {
    Text {
        class: &'static str,
        text: String,
        x: f32,
        italic: bool,
    },
    Articulation {
        articulation: &'a Articulation,
        x: f32,
        direction: f32,
    },
}

/// Vertical extent of the staff an annotation pass works on, in SVG pixels.
#[derive(Clone, Copy)]
pub(crate) struct StaffBand {
    pub(crate) top_y: f32,
    pub(crate) bottom_y: f32,
    pub(crate) lyric_baseline_y: Option<f32>,
    pub(crate) lyric_above_baseline_y: Option<f32>,
}

/// Collision priority of a mark at the notehead above the note in print: above the
/// chord symbols' 2, so the text moves rather than the mark.
const NOTEHEAD_ARTICULATION_PRIORITY: u8 = 3;

/// Where an articulation belongs, following engraving practice: staccato, staccatissimo,
/// tenuto and accent go at the notehead, away from the stem; fermatas, ornaments, marcato and
/// string marks go outside the staff above (below for a lower voice).
fn articulation_at_notehead(articulation: &Articulation) -> bool {
    matches!(
        articulation,
        Articulation::Staccato
            | Articulation::Staccatissimo
            | Articulation::Tenuto
            | Articulation::Accent
    )
}

/// The top of the tuplet number drawn above the note's group, when the note sits
/// under it. Mirrors the beamed-group number placement in `tuplets.rs` (clear of the
/// highest stem tip, and in measured print no lower than just over the staff).
#[allow(clippy::too_many_arguments)]
fn tuplet_number_top_over(
    voice: &[acorde_core::Note],
    part: usize,
    staff: usize,
    measure_idx: usize,
    voice_idx: usize,
    note_idx: usize,
    x: f32,
    note_points: &HashMap<NoteKey, NotePoint>,
    stem_tips: &HashMap<NoteKey, f32>,
    staff_top_y: f32,
    space: f32,
) -> Option<f32> {
    use acorde_core::TupletBoundary;
    voice[note_idx].tuplet.as_ref()?;
    let starts = |n: &acorde_core::Note| {
        matches!(
            n.tuplet_boundary,
            Some(TupletBoundary::Start | TupletBoundary::StartStop)
        )
    };
    let stops = |n: &acorde_core::Note| {
        matches!(
            n.tuplet_boundary,
            Some(TupletBoundary::Stop | TupletBoundary::StartStop)
        )
    };
    let mut first = note_idx;
    while first > 0
        && !starts(&voice[first])
        && voice[first - 1].tuplet.is_some()
        && !stops(&voice[first - 1])
    {
        first -= 1;
    }
    let mut last = note_idx;
    while last + 1 < voice.len()
        && !stops(&voice[last])
        && voice[last + 1].tuplet.is_some()
        && !starts(&voice[last + 1])
    {
        last += 1;
    }
    if first == last {
        return None;
    }
    let display = voice[first].tuplet_display.as_ref();
    if display.is_some_and(|d| d.number == acorde_core::TupletNumberDisplay::None) {
        return None;
    }
    let points: Vec<_> = (first..=last)
        .filter_map(|i| {
            note_points
                .get(&(part, staff, measure_idx, voice_idx, i))
                .map(|&(px, py, up, _)| (i, px, py, up))
        })
        .collect();
    let (&(_, x_first, ..), &(_, x_last, ..)) = (points.first()?, points.last()?);
    let above = display.and_then(|d| d.above).unwrap_or_else(|| {
        points
            .iter()
            .find(|&&(i, ..)| !voice[i].is_rest)
            .is_some_and(|&(.., up)| up)
    });
    if !above || (x - (x_first + x_last) / 2.0).abs() > 1.2 * space {
        return None;
    }
    let highest = points
        .iter()
        .map(|&(i, _, py, up)| {
            stem_tips
                .get(&(part, staff, measure_idx, voice_idx, i))
                .copied()
                .unwrap_or(if up && !voice[i].is_rest {
                    py - 3.5 * space
                } else {
                    py - space
                })
        })
        .fold(f32::INFINITY, f32::min);
    let bottom = (highest - 0.8 * space).min(staff_top_y - 0.4 * space);
    Some(bottom - 1.1 * space)
}

/// Render note-attached semantics through one constrained collision pass.
///
/// Lyrics, dynamics and chord symbols sit on lines measured from the staff, not from each
/// note, so a line of syllables or dynamics reads level across the bar as it does in
/// MuseScore and Verovio; the collision pass still moves one away from another.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_measure_semantic_annotations(
    body: &mut String,
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    note_points: &HashMap<NoteKey, NotePoint>,
    space: f32,
    lyric_font_size_u: f32,
    lyric_char_width_u: f32,
    chord_size_u: f32,
    stem_tips: &HashMap<NoteKey, f32>,
    kinds: Kinds,
    band: StaffBand,
    cross_bands: &HashMap<usize, StaffBand>,
    end_anchor: (f64, f32),
) -> Result<Vec<GlyphPlacement>, RenderError> {
    let mut annotations = Vec::new();
    // In measured print a syllable's box starts at its tallest letters, not a whole
    // font size above the baseline (see `print_lyric_ascent_u`).
    let lyric_ascent_u = if crate::render::measured_print_active() {
        0.75 * lyric_font_size_u
    } else {
        lyric_font_size_u
    };
    let mut owner = CollisionOwner::with_fixed_obstacles(&[]);
    let active_voices = measure
        .voices
        .iter()
        .filter(|voice| voice.iter().any(|note| !note.is_rest))
        .count();
    // A vocal staff carries its dynamics above, clear of the lyrics.
    let has_lyrics = measure
        .voices
        .iter()
        .flatten()
        .any(|note| note.lyric.is_some() || !note.additional_lyrics.is_empty());
    // Stem tips reach about 3.5 spaces from the notehead.
    let stem_reach = 3.5 * space;
    let dynamic_yields_to_lyrics = |class: &str, above: bool| {
        class == "acorde-dynamic" && !above && has_lyrics && crate::render::measured_print_active()
    };

    for (voice_idx, voice) in measure.voices.iter().enumerate() {
        for (note_idx, note) in voice.iter().enumerate() {
            let Some(&(x, anchor_y, stem_up, _)) =
                note_points.get(&(part, staff, measure_idx, voice_idx, note_idx))
            else {
                continue;
            };
            let band = note
                .cross_staff
                .as_ref()
                .and_then(|cross| cross_bands.get(&cross.target_staff))
                .copied()
                .unwrap_or(band);
            let lower_voice = active_voices > 1 && voice_idx % 2 == 1;
            // The note's highest and lowest drawn point (notehead or stem tip).
            let (note_top, note_bottom) = if note.is_rest {
                (anchor_y - space, anchor_y + space)
            } else if stem_up {
                (anchor_y - stem_reach, anchor_y + 0.5 * space)
            } else {
                (anchor_y - 0.5 * space, anchor_y + stem_reach)
            };
            // The actual stem tip includes the far chord member and any beam slope.
            // The anchor is the lowest head for an up-stem and highest for a down-stem.
            let mut top = note_top;
            let mut bottom = note_bottom;
            if let Some(tip) = stem_tips.get(&(part, staff, measure_idx, voice_idx, note_idx)) {
                top = top.min(*tip);
                bottom = bottom.max(*tip);
            } else if note.pitches.len() > 1 && note.tab_positions.is_empty() {
                let mut positions = note
                    .pitches
                    .iter()
                    .map(|p| crate::geometry::staff_position(&p.step, p.octave, 0));
                if let Some(first) = positions.next() {
                    let (low, high) =
                        positions.fold((first, first), |(l, h), p| (l.min(p), h.max(p)));
                    let extent = (high - low) as f32 * 0.5 * space;
                    if stem_up {
                        top = top.min(anchor_y - extent - 0.5 * space);
                    } else {
                        bottom = bottom.max(anchor_y + extent + 0.5 * space);
                    }
                }
            }
            let (note_top, note_bottom) = (top, bottom);
            if kinds.dynamics_and_chords {
                for (class, text, above, priority) in [
                    (
                        "acorde-dynamic",
                        note.dynamic
                            .as_ref()
                            .map(|value| value.to_musicxml_str().to_owned()),
                        note.dynamic_above.unwrap_or(has_lyrics && !lower_voice),
                        1,
                    ),
                    (
                        "acorde-chord-symbol",
                        note.chord_symbol.as_ref().map(|value| value.display_text()),
                        true,
                        2,
                    ),
                ] {
                    let Some(text) = text else {
                        continue;
                    };
                    let y = match (class, above) {
                        ("acorde-dynamic", true) => {
                            (band.top_y - 2.0 * space).min(note_top - space)
                        }
                        ("acorde-dynamic", false) => {
                            (band.bottom_y + 2.6 * space).max(note_bottom + 1.5 * space)
                        }
                        _ => (band.top_y - 2.8 * space).min(note_top - 1.5 * space),
                    };
                    annotations.push(SemanticAnnotation::Text {
                        class,
                        text: text.clone(),
                        x,
                        italic: true,
                    });
                    let size = if class == "acorde-chord-symbol" {
                        chord_size_u
                    } else {
                        crate::render::annotation_font_size_u()
                    };
                    let width = crate::render::annotation_text_width_u(&text) * space + 0.6 * space;
                    let (left, top, width, height) = (class == "acorde-dynamic")
                        .then(|| crate::glyphs::dynamic_extents(&text))
                        .flatten()
                        .map(|(l, t, w, h)| (l * space, t * space, w * space, h * space))
                        .unwrap_or((-width / 2.0, -size * space, width, 1.25 * size * space));
                    owner.push(
                        {
                            let mut value = GlyphPlacement::default();
                            value.resource_key = format!(
                                "{class}:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}"
                            );
                            value.metrics = {
                                let mut value = GlyphMetrics::default();
                                value.advance_mm = 0.0;
                                value.left_mm = left;
                                value.top_mm = top;
                                value.width_mm = width;
                                value.height_mm = height;
                                value
                            };
                            value.x_mm = x;
                            value.y_mm = y;
                            // In print a lyric line keeps one baseline: a dynamic
                            // authored below a sung staff yields to the syllables.
                            value.priority = if dynamic_yields_to_lyrics(class, above) {
                                0
                            } else {
                                priority
                            };
                            value
                        },
                        GlyphCollisionClass::Annotation,
                        if above {
                            GlyphCollisionDirection::Up
                        } else {
                            GlyphCollisionDirection::Down
                        },
                    );
                }
            }
            // Verse 1 of the lyrics sits on one line below the staff (lower only when a note
            // reaches below it), with dynamics under a lyric line moved above the staff.
            // The baseline leaves 1.8 spaces under the staff and 0.6 under the lowest note above
            // the lyric's cap height.
            let lyric_baseline = band.lyric_baseline_y.unwrap_or_else(|| {
                (band.bottom_y + (1.8 + lyric_ascent_u) * space)
                    .max(note_bottom + (0.6 + lyric_ascent_u) * space)
            });
            if kinds.lyrics
                && let Some(lyric) = &note.lyric
            {
                let text = lyric.text.clone();
                annotations.push(SemanticAnnotation::Text {
                    class: "acorde-lyric",
                    text: text.clone(),
                    x,
                    italic: false,
                });
                let width = crate::render::lyric_collision_width_with_char_width_u(
                    &text,
                    lyric_char_width_u,
                ) * space;
                owner.push(
                    {
                        let mut value = GlyphPlacement::default();
                        value.resource_key =
                            format!("lyric:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}");
                        value.metrics = {
                            let mut value = GlyphMetrics::default();
                            value.advance_mm = 0.0;
                            value.left_mm = -width / 2.0;
                            value.top_mm = -lyric_ascent_u * space;
                            value.width_mm = width;
                            value.height_mm = (lyric_ascent_u + 0.25 * lyric_font_size_u) * space;
                            value
                        };
                        value.x_mm = x;
                        value.y_mm = if lyric.placement_above == Some(true)
                            && crate::render::measured_print_active()
                        {
                            band.lyric_above_baseline_y
                                .unwrap_or(band.top_y - 8.0 * space)
                        } else {
                            lyric_baseline
                        };
                        value.priority = 1;
                        value
                    },
                    GlyphCollisionClass::Annotation,
                    if lyric.placement_above == Some(true) && crate::render::measured_print_active()
                    {
                        GlyphCollisionDirection::Up
                    } else {
                        GlyphCollisionDirection::Down
                    },
                );
            }
            if kinds.lyrics {
                // Verse n sits (n - 1) lyric lines below verse 1, so each verse keeps one line
                // across notes even when an earlier verse is absent on a note.
                for entry in &note.additional_lyrics {
                    let text = entry.lyric.text.clone();
                    annotations.push(SemanticAnnotation::Text {
                        class: "acorde-lyric-verse",
                        text: text.clone(),
                        x,
                        italic: false,
                    });
                    let width = crate::render::lyric_collision_width_with_char_width_u(
                        &text,
                        lyric_char_width_u,
                    ) * space;
                    let verse_offset =
                        crate::render::lyric_verse_spacing_u() * f32::from(entry.verse - 1);
                    owner.push(
                        {
                            let mut value = GlyphPlacement::default();
                            value.resource_key = format!(
                                "lyric:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}:verse{}",
                                entry.verse
                            );
                            value.metrics = {
                                let mut value = GlyphMetrics::default();
                                value.advance_mm = 0.0;
                                value.left_mm = -width / 2.0;
                                value.top_mm = -lyric_ascent_u * space;
                                value.width_mm = width;
                                value.height_mm =
                                    (lyric_ascent_u + 0.25 * lyric_font_size_u) * space;
                                value
                            };
                            value.x_mm = x;
                            value.y_mm = if entry.lyric.placement_above == Some(true)
                                && crate::render::measured_print_active()
                            {
                                band.lyric_above_baseline_y
                                    .unwrap_or(band.top_y - 8.0 * space)
                                    - verse_offset * space
                            } else {
                                lyric_baseline + verse_offset * space
                            };
                            value.priority = 1;
                            value
                        },
                        GlyphCollisionClass::Annotation,
                        if entry.lyric.placement_above == Some(true)
                            && crate::render::measured_print_active()
                        {
                            GlyphCollisionDirection::Up
                        } else {
                            GlyphCollisionDirection::Down
                        },
                    );
                }
            }
            if kinds.articulations {
                for (articulation_idx, articulation) in note.visible_articulations().enumerate() {
                    if matches!(articulation, Articulation::Tremolo(_)) {
                        // Tremolo strokes cross the stem; they are not stacked with the rest.
                        crate::render::write_stem_tremolo(body, note, x, anchor_y, stem_up, space);
                        continue;
                    }
                    let stack = articulation_idx as f32 * 0.9 * space;
                    // A breath mark is a comma over the staff after the note, where the
                    // breath is taken, not a mark over the notehead.
                    let breath = matches!(articulation, Articulation::BreathMark);
                    let note_x = x;
                    let x = if breath { x + 1.3 * space } else { x };
                    let (above, y) = if breath {
                        (true, (band.top_y - 1.0 * space).min(note_top - space))
                    } else if articulation_at_notehead(articulation) {
                        // Opposite the stem, just past the notehead.
                        if stem_up {
                            (false, anchor_y + 1.1 * space + stack)
                        } else {
                            (true, anchor_y - 1.1 * space - stack)
                        }
                    } else if lower_voice {
                        (
                            false,
                            (band.bottom_y + 1.4 * space).max(note_bottom + space) + stack,
                        )
                    } else {
                        (
                            true,
                            (band.top_y - 1.4 * space).min(note_top - space) - stack,
                        )
                    };
                    // A mark over a tuplet goes over its number too: a fermata on the
                    // middle note of a beamed triplet was drawn through the "3".
                    let y = if above
                        && !articulation_at_notehead(articulation)
                        && crate::render::measured_print_active()
                    {
                        tuplet_number_top_over(
                            voice,
                            part,
                            staff,
                            measure_idx,
                            voice_idx,
                            note_idx,
                            note_x,
                            note_points,
                            stem_tips,
                            band.top_y,
                            space,
                        )
                        .map_or(y, |top| y.min(top - 0.8 * space - stack))
                    } else {
                        y
                    };
                    let stem_up = !above;
                    annotations.push(SemanticAnnotation::Articulation {
                        articulation,
                        x,
                        direction: if above { -1.0 } else { 1.0 },
                    });
                    owner.push(
                        {
                            let mut value = GlyphPlacement::default();
                            value.resource_key = format!(
                                "articulation:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}:{articulation_idx}"
                            );
                            value.metrics = {
                                let mut value = GlyphMetrics::default();
                                value.advance_mm = 0.0;
                                value.left_mm = -0.48 * space;
                                value.top_mm = -0.48 * space;
                                value.width_mm = 0.96 * space;
                                value.height_mm = 0.96 * space;
                                value
                            };
                            value.x_mm = x;
                            value.y_mm = y;
                            // In print a mark at the notehead keeps its place over the
                            // note: a chord symbol or dynamic above moves clear of it, so
                            // text never comes between a staccato and its note.
                            value.priority = if articulation_at_notehead(articulation)
                                && crate::render::measured_print_active()
                            {
                                NOTEHEAD_ARTICULATION_PRIORITY
                            } else {
                                1
                            };
                            value
                        },
                        GlyphCollisionClass::Annotation,
                        if !stem_up {
                            GlyphCollisionDirection::Up
                        } else {
                            GlyphCollisionDirection::Down
                        },
                    );
                }
            }
        }
    }
    if kinds.dynamics_and_chords {
        for (index, direction) in measure.timed_dynamics.iter().enumerate() {
            let Some(x) = crate::render::measure_text_beat_x(
                measure,
                part,
                staff,
                measure_idx,
                direction.position_beats,
                note_points,
                Some(end_anchor),
            ) else {
                continue;
            };
            let above = direction.above.unwrap_or(has_lyrics);
            let text = if direction.components.is_empty() {
                direction.dynamic.to_musicxml_str().to_owned()
            } else {
                direction
                    .components
                    .iter()
                    .map(|component| match component {
                        acorde_core::DynamicDirectionComponent::Dynamic(dynamic) => {
                            dynamic.to_musicxml_str().to_owned()
                        }
                        acorde_core::DynamicDirectionComponent::Text(text) => text.clone(),
                        _ => String::new(),
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
                    // A dynamic direction is one line: authored line breaks and
                    // indentation inside its words read as spaces.
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let y = if above {
                band.top_y - 2.0 * space
            } else {
                band.bottom_y + 2.6 * space
            };
            let width = crate::render::annotation_text_width_u(&text) * space + 0.6 * space;
            // A combined direction reads from its first mark at the written beat.
            // Simple dynamic glyphs remain centered on that beat.
            let x = if direction.components.is_empty() {
                x
            } else {
                x + width / 2.0
            };
            annotations.push(SemanticAnnotation::Text {
                class: "acorde-dynamic",
                text,
                x,
                italic: true,
            });
            owner.push(
                {
                    let mut value = GlyphPlacement::default();
                    value.resource_key =
                        format!("timed-dynamic:{part}:{staff}:{measure_idx}:{index}");
                    value.metrics = {
                        let mut value = GlyphMetrics::default();
                        value.advance_mm = 0.0;
                        value.left_mm = -width / 2.0;
                        value.top_mm = -crate::render::annotation_font_size_u() * space;
                        value.width_mm = width;
                        value.height_mm = 1.25 * crate::render::annotation_font_size_u() * space;
                        value
                    };
                    value.x_mm = x;
                    value.y_mm = y;
                    value.priority = if dynamic_yields_to_lyrics("acorde-dynamic", above) {
                        0
                    } else {
                        1
                    };
                    value
                },
                GlyphCollisionClass::Annotation,
                if above {
                    GlyphCollisionDirection::Up
                } else {
                    GlyphCollisionDirection::Down
                },
            );
        }
    }
    owner
        .resolve(SVG_ANNOTATION_COLLISION_GAP_PX)
        .map_err(|_| RenderError::InvalidNotePlacement {
            field: "semantic annotation collision",
        })?;
    let placements = owner.into_placements();
    for (annotation, placement) in annotations.into_iter().zip(&placements) {
        match annotation {
            SemanticAnnotation::Text {
                class,
                text,
                x,
                italic,
            } => {
                if crate::render::measured_print_active() {
                    let address = placement
                        .resource_key
                        .split_once(':')
                        .map_or("", |(_, address)| address);
                    let _ = write!(body, "<g data-print-note-addr=\"{address}\">");
                }
                // Dynamics are drawn as engraved letter shapes when every letter has one.
                let drawn = (class == "acorde-dynamic")
                    .then(|| crate::glyphs::dynamic_mark(class, &text, x, placement.y_mm, space))
                    .flatten();
                match drawn {
                    Some(svg) => body.push_str(&svg),
                    None => write_annotation_text_sized(
                        body,
                        class,
                        &text,
                        x,
                        placement.y_mm,
                        space,
                        italic,
                        if class.starts_with("acorde-lyric") {
                            lyric_font_size_u
                        } else if class == "acorde-chord-symbol" {
                            chord_size_u
                        } else {
                            crate::render::annotation_font_size_u()
                        },
                    ),
                }
                if crate::render::measured_print_active() {
                    body.push_str("</g>");
                }
            }
            SemanticAnnotation::Articulation {
                articulation,
                x,
                direction,
            } => {
                if crate::render::measured_print_active() {
                    let radius = if articulation_at_notehead(articulation) {
                        0.5
                    } else {
                        1.2
                    } * space;
                    let address = placement
                        .resource_key
                        .split(':')
                        .skip(1)
                        .take(5)
                        .collect::<Vec<_>>()
                        .join(":");
                    let _ = write!(
                        body,
                        "<g data-print-articulation=\"true\" data-print-note-addr=\"{address}\" data-part=\"{part}\" data-staff=\"{staff}\" data-measure=\"{measure_idx}\" data-print-left=\"{}\" data-print-right=\"{}\" data-print-top=\"{}\" data-print-bottom=\"{}\">",
                        x - radius,
                        x + radius,
                        placement.y_mm - radius,
                        placement.y_mm + radius
                    );
                }
                render_articulation(body, articulation, x, placement.y_mm, direction, space);
                if crate::render::measured_print_active() {
                    body.push_str("</g>");
                }
            }
        }
    }
    Ok(placements)
}
