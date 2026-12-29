//! Semantic-annotation collision ownership for SVG rendering.

use std::collections::HashMap;
use std::fmt::Write as _;

use acorde_core::{Articulation, Measure};
use acorde_layout::{GlyphCollisionClass, GlyphCollisionDirection, GlyphMetrics, GlyphPlacement};

use crate::RenderError;
use crate::SVG_ANNOTATION_COLLISION_GAP_PX;
use crate::collision::CollisionOwner;
use crate::render::{NotePointMap, NoteTipMap, render_articulation, write_annotation_text_sized};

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
    Fingering {
        label: FingerLabel,
        x: f32,
        size_u: f32,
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

/// Collision priority of a mark at the notehead above the note: above the
/// chord symbols' 2, so the text moves rather than the mark.
const NOTEHEAD_ARTICULATION_PRIORITY: u8 = 4;

/// Fingerings stand between the marks at the notehead and the chord symbols.
const FINGERING_PRIORITY: u8 = 3;
/// Font size of a fingering, in staff spaces: MuseScore's 8 pt on a 5 pt space.
const FINGERING_FONT_SIZE_U: f32 = 1.6;

/// Radius of the circle round a string number, and its height over the baseline, in ems.
const STRING_RING_EM: f32 = 0.56;
const STRING_RING_CENTRE_EM: f32 = 0.36;

/// One fingering figure of a note; a string number is drawn in a circle.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct FingerLabel {
    pub(crate) number: u8,
    pub(crate) circled: bool,
    /// Index into the note's `fingerings`; none for a string number.
    pub(crate) source: Option<usize>,
}

/// The figures a note carries, from its lowest pitch to its highest.
pub(crate) fn finger_labels(note: &acorde_core::Note) -> Vec<FingerLabel> {
    let plain = |number: u8| FingerLabel {
        number,
        circled: false,
        source: None,
    };
    let mut labels: Vec<_> = if note.fingerings.is_empty() {
        note.fingering.into_iter().map(plain).collect()
    } else {
        note.fingerings.iter().copied().map(plain).collect()
    };
    for (index, label) in labels.iter_mut().enumerate() {
        label.source = Some(index);
    }
    // On a tablature staff the string is already shown by the line of the fret.
    if let Some(number) = note.string_number
        && note.tab_position.is_none()
        && note.tab_positions.is_empty()
    {
        // The string belongs to the chord member that has no finger of its own.
        let at = note
            .pitch_fingerings
            .iter()
            .position(Option::is_none)
            .unwrap_or(0)
            .min(labels.len());
        labels.insert(
            at,
            FingerLabel {
                number,
                circled: true,
                source: None,
            },
        );
    }
    labels
}

/// A chord symbol as engraved, with real accidentals: `Bb7` reads B♭7 and `F#m7b5`
/// F♯m7♭5. A Roman numeral's leading accidental is written the same way.
pub(crate) fn engraved_chord_text(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    // Whether an accidental may stand here: after a root or bass letter, or another one.
    let mut open = true;
    for (index, &c) in chars.iter().enumerate() {
        let before_degree = chars[index..]
            .iter()
            .find(|next| **next != c)
            .is_some_and(|next| next.is_ascii_digit() || matches!(next, 'I' | 'V' | 'i' | 'v'));
        let root =
            matches!(c, 'A'..='G') && (index == 0 || matches!(chars[index - 1], '/' | ' ' | '('));
        match c {
            '#' => out.push('♯'),
            'b' if (open && index > 0) || before_degree => out.push('♭'),
            _ => out.push(c),
        }
        open = root || (open && index > 0 && matches!(c, 'b' | '#'));
    }
    out
}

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
    note_points: &NotePointMap,
    stem_tips: &NoteTipMap,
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

mod draw;
mod lyrics;
mod notes;

/// What one bar's annotations are placed against.
struct BarAnnotations<'a> {
    measure: &'a Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    note_points: &'a NotePointMap,
    space: f32,
    lyric_font_size_u: f32,
    lyric_char_width_u: f32,
    lyric_ascent_u: f32,
    chord_size_u: f32,
    stem_tips: &'a NoteTipMap,
    has_lyrics: bool,
    end_anchor: (f64, f32),
    /// Where the bar's first beat stands.
    start_x: f32,
    /// The lowest staff of an instrument with several carries its fingerings below.
    fingering_below: bool,
}

/// One note with its drawn position and vertical extent.
#[derive(Clone, Copy)]
struct PlacedNote<'a> {
    note: &'a acorde_core::Note,
    voice: &'a [acorde_core::Note],
    voice_idx: usize,
    note_idx: usize,
    x: f32,
    anchor_y: f32,
    stem_up: bool,
    band: StaffBand,
    lower_voice: bool,
    top: f32,
    bottom: f32,
}

/// The annotations collected so far, in the same order as their collision boxes.
struct Collected<'a> {
    annotations: Vec<SemanticAnnotation<'a>>,
    owner: CollisionOwner,
}

impl BarAnnotations<'_> {
    /// In print a lyric line keeps one baseline: a dynamic authored below a sung staff
    /// yields to the syllables.
    fn dynamic_yields_to_lyrics(&self, class: &str, above: bool) -> bool {
        class == "acorde-dynamic"
            && !above
            && self.has_lyrics
            && crate::render::measured_print_active()
    }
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
    note_points: &NotePointMap,
    space: f32,
    lyric_font_size_u: f32,
    lyric_char_width_u: f32,
    chord_size_u: f32,
    stem_tips: &NoteTipMap,
    kinds: Kinds,
    band: StaffBand,
    cross_bands: &HashMap<usize, StaffBand>,
    end_anchor: (f64, f32),
    start_x: f32,
    fingering_below: bool,
) -> Result<Vec<GlyphPlacement>, RenderError> {
    // In measured print a syllable's box starts at its tallest letters, not a whole
    // font size above the baseline (see `print_lyric_ascent_u`).
    let lyric_ascent_u = if crate::render::measured_print_active() {
        0.75 * lyric_font_size_u
    } else {
        lyric_font_size_u
    };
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
    let bar = BarAnnotations {
        measure,
        part,
        staff,
        measure_idx,
        note_points,
        space,
        lyric_font_size_u,
        lyric_char_width_u,
        lyric_ascent_u,
        chord_size_u,
        stem_tips,
        has_lyrics,
        end_anchor,
        start_x,
        fingering_below,
    };
    let mut collected = Collected {
        annotations: Vec::new(),
        owner: CollisionOwner::with_fixed_obstacles(&[]),
    };
    // Stem tips reach about 3.5 spaces from the notehead.
    let stem_reach = 3.5 * space;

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
            let placed = PlacedNote {
                note,
                voice,
                voice_idx,
                note_idx,
                x,
                anchor_y,
                stem_up,
                band,
                lower_voice,
                top: note_top,
                bottom: note_bottom,
            };
            if kinds.articulations {
                bar.push_fingerings(&mut collected, &placed, active_voices > 1);
            }
            if kinds.dynamics_and_chords {
                bar.push_dynamic_and_chord(&mut collected, &placed);
            }
            if kinds.lyrics {
                bar.push_lyrics(&mut collected, &placed);
            }
            if kinds.articulations {
                bar.push_articulations(body, &mut collected, &placed);
            }
        }
    }
    if kinds.dynamics_and_chords {
        bar.push_timed_dynamics(&mut collected, band);
    }
    let Collected { annotations, owner } = collected;
    let mut owner = owner;
    owner
        .resolve(SVG_ANNOTATION_COLLISION_GAP_PX)
        .map_err(|_| RenderError::InvalidNotePlacement {
            field: "semantic annotation collision",
        })?;
    let placements = owner.into_placements();
    for (annotation, placement) in annotations.into_iter().zip(&placements) {
        bar.draw(body, annotation, placement);
    }
    Ok(placements)
}
