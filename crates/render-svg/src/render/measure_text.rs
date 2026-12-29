use super::*;

mod draw;
mod place;

/// What placing and drawing one bar's texts read.
struct TextContext<'a> {
    entries: Vec<StyledText>,
    tempo_owner: Option<usize>,
    timed_pedal_start: usize,
    measure: &'a Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    measure_beats: f64,
    content_x0: f32,
    x: f32,
    bottom_y: f32,
    width: f32,
    space: f32,
    text_scale: f32,
    note_points: &'a NotePointMap,
    resolved_annotations: &'a [acorde_layout::GlyphPlacement],
    neighbor_heads: &'a [(f32, f32)],
    above_escape: Option<(f32, f32)>,
    slurs: &'a [SlurCurve],
    expression_below: bool,
    interactive: bool,
}

// Pick the nearest horizontal gap in the measure, without walking through another
// obstacle after a shift. Return None when this lane has no room.
pub(crate) fn nearest_text_gap(
    x: f32,
    min: f32,
    max: f32,
    mut blocked: Vec<(f32, f32)>,
) -> Option<f32> {
    if min > max {
        return None;
    }
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (left, right) in blocked {
        if let Some(last) = merged.last_mut()
            && left <= last.1
        {
            last.1 = last.1.max(right);
        } else {
            merged.push((left, right));
        }
    }
    let initial = x.clamp(min, max);
    if let Some(&(left, right)) = merged
        .iter()
        .find(|&&(left, right)| initial > left && initial < right)
    {
        let before = (left >= min).then_some(left);
        let after = (right <= max).then_some(right);
        match (before, after) {
            (Some(a), Some(b)) => Some(if initial - a <= b - initial { a } else { b }),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    } else {
        Some(initial)
    }
}

/// Restrict vertical recovery to a score whose complete visible obstacles are known here.
/// More complex notation and print layouts keep the established conservative fallback.
pub(super) fn simple_above_text_escape(score: &Score, measure: &Measure) -> bool {
    if !score.spanners.is_empty()
        || !score.texts.is_empty()
        || !measure.harp_pedal_diagrams.is_empty()
        || !measure.accordion_registrations.is_empty()
        || !measure.bellows_marks.is_empty()
        || !measure.timed_pedals.is_empty()
        || !measure.mid_clefs.is_empty()
        || measure.measure_repeat.is_some()
        || measure.tempo_ramp_to.is_some()
        || measure.metronome_mark.is_some()
        || measure.texts.iter().any(|text| text.metronome.is_some())
        || measure.volta.is_some()
    {
        return false;
    }
    let entries = measure_text_entries(measure);
    if entries.len() != 1
        || !entries[0]
            .text
            .bytes()
            .all(|b| b == b' ' || b.is_ascii_graphic())
        || entries[0].style != TextStyle::Expression
        || entries[0]
            .placement
            .as_deref()
            .is_some_and(|v| !v.eq_ignore_ascii_case("above"))
    {
        return false;
    }
    measure.voices.iter().flatten().all(|n| {
        !n.is_rest
            && !n.is_unpitched
            && !n.hidden
            && !n.is_grace
            && !n.is_cue
            && !n.grace_slash
            && n.duration == Duration::Quarter
            && n.dot_count == 0
            && n.pitches.len() == 1
            && n.pitches[0].alter == 0
            && n.pitches[0].microtone_cents == 0
            && n.pitch_accidentals.is_empty()
            && n.pitch_parentheses.is_empty()
            && n.beam == acorde_core::BeamState::None
            && n.cross_staff.is_none()
            && n.offset_x.unwrap_or(0.0) == 0.0
            && n.relative_x.unwrap_or(0.0) == 0.0
            && n.offset_y.unwrap_or(0.0) == 0.0
            && n.relative_y.unwrap_or(0.0) == 0.0
            && n.articulations.is_empty()
            && n.dynamic.is_none()
            && n.chord_symbol.is_none()
            && n.lyric.is_none()
            && n.additional_lyrics.is_empty()
            && n.tuplet.is_none()
            && n.tuplet_boundary.is_none()
            && !n.tie_start
            && !n.tie_end
            && n.pitch_tie_starts.is_empty()
            && n.pitch_tie_ends.is_empty()
            && !n.slur_start
            && !n.slur_end
            && n.hairpin_start.is_none()
            && !n.hairpin_end
            && !n.pedal_start
            && !n.pedal_end
            && n.ottava_start.is_none()
            && !n.ottava_end
            && !n.glissando_start
            && !n.glissando_end
            && !n.trill_line_start
            && !n.trill_line_end
            && n.arpeggiate.is_none()
            && n.tremolo_pair.is_none()
            && n.technique_text.is_none()
            && n.fingering.is_none()
            && n.fingerings.is_empty()
            && n.pitch_fingerings.is_empty()
            && n.string_number.is_none()
            && n.guitar_technique.is_none()
            && n.guitar_bend_alter_cents.is_none()
            && n.guitar_bend_curve.is_empty()
    })
}

/// Size of the tempo words on screen, as a multiple of other measure text.
const TEMPO_SCREEN_SCALE: f32 = 1.8;

/// Render measure-level publication and navigation text after note content has been placed.
///
/// Text stacking is separate from note and beam rendering so collision policies can evolve
/// without changing the event-coordinate pipeline.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_measure_text(
    body: &mut String,
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    measure_beats: f64,
    content_x0: f32,
    x: f32,
    bottom_y: f32,
    width: f32,
    space: f32,
    interactive: bool,
    text_scale: f32,
    note_points: &NotePointMap,
    resolved_annotations: &[acorde_layout::GlyphPlacement],
    neighbor_heads: &[(f32, f32)],
    above_escape: Option<(f32, f32)>,
    slurs: &[SlurCurve],
    expression_below: bool,
) -> Result<bool, RenderError> {
    let entries = measure_text_entries(measure);
    let tempo_owner = tempo_owner_index(measure, &entries);
    let timed_pedal_start = entries
        .len()
        .saturating_sub(pedal_sign_entries(measure).len());
    let mut context = TextContext {
        entries,
        tempo_owner,
        timed_pedal_start,
        measure,
        part,
        staff,
        measure_idx,
        measure_beats,
        content_x0,
        x,
        bottom_y,
        width,
        space,
        text_scale,
        note_points,
        resolved_annotations,
        neighbor_heads,
        above_escape,
        slurs,
        expression_below,
        interactive,
    };
    let entry_count = context.entries.len();
    let mut lanes = place::TextLanes::default();
    let mut placements = resolved_annotations.to_vec();
    // Words from earlier bars of this row that run on over this one.
    placements.extend(
        measured_print_active()
            .then(|| {
                ROW_RUN_ON_TEXTS.with(|cell| {
                    cell.borrow()
                        .iter()
                        .filter(|(other, _)| *other != measure_idx)
                        .map(|(_, placement)| placement.clone())
                        .collect::<Vec<_>>()
                })
            })
            .into_iter()
            .flatten(),
    );
    let annotation_count = placements.len();
    let mut classes = vec![acorde_layout::GlyphCollisionClass::Critical; annotation_count];
    let mut directions = vec![acorde_layout::GlyphCollisionDirection::Fixed; annotation_count];
    for placement in &mut placements {
        placement.priority = u8::MAX;
    }
    placements.reserve(entry_count);
    classes.reserve(entry_count);
    directions.reserve(entry_count);
    // On screen the tempo words are set at about MuseScore's size; other words keep the size
    // their collision lanes are planned for, and print sizes all of them itself.
    let scale_of = |index: usize| {
        if tempo_owner == Some(index) && !measured_print_active() && text_scale <= 1.0 {
            TEMPO_SCREEN_SCALE
        } else {
            text_scale
        }
    };
    for text_index in 0..entry_count {
        context.text_scale = scale_of(text_index);
        let (placement, class, direction) =
            context.place(&mut lanes, text_index, &placements[annotation_count..]);
        placements.push(placement);
        classes.push(class);
        directions.push(direction);
    }
    acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        crate::SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .map_err(|_| RenderError::InvalidMeasureTextOffset { field: "collision" })?;

    let text_clear = context.recheck(&mut placements, annotation_count);

    if measured_print_active() {
        ROW_RUN_ON_TEXTS.with(|cell| {
            cell.borrow_mut().extend(
                placements[annotation_count..]
                    .iter()
                    .filter(|placement| placement.x_mm + placement.metrics.width_mm > x + width)
                    .map(|placement| (measure_idx, placement.clone())),
            );
        });
    }
    let mut used_figured_groups: Vec<Vec<usize>> =
        vec![Vec::new(); measure.figured_bass_groups.len()];
    for (text_index, placement) in placements.iter().skip(annotation_count).enumerate() {
        context.text_scale = scale_of(text_index);
        context.draw(body, text_index, placement, &mut used_figured_groups);
    }
    context.text_scale = scale_of(tempo_owner.unwrap_or(0));
    context.draw_bar_metronome(body);
    Ok(text_clear)
}

/// The metronome mark printed with a measure text: its own, or the bar's first mark when
/// the text is the bar's tempo words.
pub(super) fn text_metronome_mark<'a>(
    measure: &'a Measure,
    styled: &'a StyledText,
    tempo_owner: bool,
) -> Option<&'a acorde_core::MetronomeMark> {
    styled.metronome.as_ref().or_else(|| {
        (tempo_owner
            && styled.style == TextStyle::Generic
            && measure.tempo_text.as_deref() == Some(styled.text.as_str()))
        .then_some(measure.metronome_mark.as_ref())
        .flatten()
    })
}

/// The entry that prints the bar's first metronome mark with its tempo words: the first
/// one. A source that repeats its tempo words (PDMX Debussy, v104) prints the mark once.
pub(super) fn tempo_owner_index(measure: &Measure, entries: &[StyledText]) -> Option<usize> {
    entries.iter().position(|text| {
        text.style == TextStyle::Generic
            && text.metronome.is_none()
            && measure.tempo_text.as_deref() == Some(text.text.as_str())
    })
}

pub(super) fn print_text_advance(text: &str, size: f32) -> f32 {
    if measured_print_active() {
        (measure_text_width_u(text) - 0.7) * size / 0.78
    } else {
        text.chars().count() as f32 * (0.46 / 0.78) * size
    }
}

/// The bar's last metronome mark when its first is followed by others of the same beat unit.
/// A gradual change written as successive marks prints as one range, first to last.
pub(crate) fn metronome_range_end<'a>(
    measure: &'a Measure,
    mark: &acorde_core::MetronomeMark,
) -> Option<&'a acorde_core::MetronomeMark> {
    if !measure
        .metronome_mark
        .as_ref()
        .is_some_and(|first| std::ptr::eq(first, mark))
    {
        return None;
    }
    let last = measure
        .texts
        .iter()
        .filter_map(|text| text.metronome.as_ref())
        .next_back()?;
    (last.beat_unit == mark.beat_unit && last.beat_unit_dots == mark.beat_unit_dots).then_some(last)
}

/// The printed tempo number and the words written after it. A decimal written as words
/// after a whole number (".7") completes that number.
pub(super) fn metronome_value(mark: &acorde_core::MetronomeMark) -> (String, &str) {
    let mut value = mark
        .written
        .as_ref()
        .map_or_else(|| mark.per_minute.to_string(), |w| w.per_minute.clone());
    let mut after = mark.written.as_ref().map_or("", |w| w.after.as_str());
    let mut chars = after.chars();
    if !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit())
        && chars.next() == Some('.')
        && chars.next().is_some_and(|c| c.is_ascii_digit())
    {
        let end = after.find(char::is_whitespace).unwrap_or(after.len());
        value.push_str(&after[..end]);
        after = after[end..].trim_start();
    }
    (value, after)
}

pub(crate) fn metronome_equation(
    mark: &acorde_core::MetronomeMark,
    range_end: Option<&acorde_core::MetronomeMark>,
) -> String {
    let (value, after) = metronome_value(mark);
    let mut equation = if value.is_empty() {
        String::new()
    } else {
        format!("={value}")
    };
    if let Some(end) = range_end {
        let (end_value, _) = metronome_value(end);
        if !value.is_empty() && !end_value.is_empty() && end_value != value {
            equation.push('\u{2013}');
            equation.push_str(&end_value);
        }
    }
    if mark.parentheses {
        equation.push(')');
    }
    if !after.is_empty() {
        if !equation.is_empty() {
            equation.push(' ');
        }
        equation.push_str(after);
    }
    equation
}

pub(super) fn metronome_mark_width(
    mark: &acorde_core::MetronomeMark,
    range_end: Option<&acorde_core::MetronomeMark>,
    size: f32,
) -> f32 {
    (1.12 + 0.25 * f32::from(mark.beat_unit_dots) + if mark.parentheses { 0.3 } else { 0.0 }) * size
        + print_text_advance(&metronome_equation(mark, range_end), size)
}

/// Draws a metronome mark; a bar's first mark spans to its last (see [`metronome_range_end`]).
pub(super) fn render_metronome_mark(
    body: &mut String,
    measure: &Measure,
    mark: &acorde_core::MetronomeMark,
    x: f32,
    y: f32,
    size: f32,
) {
    let range_end = metronome_range_end(measure, mark);
    let _ = write!(
        body,
        r#"<g class="acorde-metronome" data-beat-unit="{}" data-bpm="{}" data-print-left="{}" data-print-right="{}" data-print-top="{}" data-print-bottom="{}">"#,
        mark.beat_unit.to_musicxml_type(),
        mark.per_minute,
        f(x),
        f(x + metronome_mark_width(mark, range_end, size)),
        f(y - 1.12 * size),
        f(y + 0.3 * size)
    );
    render_metronome_mark_ink(body, mark, range_end, x, y, size);
    body.push_str("</g>");
}

pub(super) fn render_metronome_mark_ink(
    body: &mut String,
    mark: &acorde_core::MetronomeMark,
    range_end: Option<&acorde_core::MetronomeMark>,
    x: f32,
    y: f32,
    size: f32,
) {
    let parenthesis_width = if mark.parentheses { 0.3 * size } else { 0.0 };
    if mark.parentheses {
        let _ = write!(
            body,
            r#"<text x="{}" y="{}" font-family="serif" font-size="{}">(</text>"#,
            f(x),
            f(y),
            f(size),
        );
    }
    let head_x = x + parenthesis_width + 0.38 * size;
    let head_y = y - 0.2 * size;
    let open_head = matches!(
        mark.beat_unit,
        acorde_core::Duration::Half | acorde_core::Duration::Whole
    );
    let fill = if open_head { "white" } else { "black" };
    let _ = write!(
        body,
        r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" transform="rotate(-20 {} {})" fill="{}" stroke="black" stroke-width="{}"/>"#,
        f(head_x),
        f(head_y),
        f(0.24 * size),
        f(0.15 * size),
        f(head_x),
        f(head_y),
        fill,
        f(0.07 * size),
    );
    if !matches!(mark.beat_unit, acorde_core::Duration::Whole) {
        let stem_x = head_x + 0.22 * size;
        let stem_top = y - 1.05 * size;
        let _ = write!(
            body,
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="black" stroke-width="{}"/>"#,
            f(stem_x),
            f(head_y),
            f(stem_x),
            f(stem_top),
            f(0.08 * size),
        );
        if matches!(
            mark.beat_unit,
            acorde_core::Duration::Eighth | acorde_core::Duration::Sixteenth
        ) {
            let _ = write!(
                body,
                r#"<path d="M {} {} Q {} {} {} {}" fill="none" stroke="black" stroke-width="{}"/>"#,
                f(stem_x),
                f(stem_top),
                f(stem_x + 0.52 * size),
                f(stem_top + 0.2 * size),
                f(stem_x + 0.34 * size),
                f(stem_top + 0.48 * size),
                f(0.1 * size),
            );
            if matches!(mark.beat_unit, acorde_core::Duration::Sixteenth) {
                let _ = write!(
                    body,
                    r#"<path d="M {} {} Q {} {} {} {}" fill="none" stroke="black" stroke-width="{}"/>"#,
                    f(stem_x),
                    f(stem_top + 0.2 * size),
                    f(stem_x + 0.52 * size),
                    f(stem_top + 0.4 * size),
                    f(stem_x + 0.34 * size),
                    f(stem_top + 0.68 * size),
                    f(0.1 * size),
                );
            }
        }
    }
    for dot in 0..mark.beat_unit_dots {
        let dot_x = x + parenthesis_width + (0.76 + 0.25 * f32::from(dot)) * size;
        let _ = write!(
            body,
            r#"<circle cx="{}" cy="{}" r="{}" fill="black"/>"#,
            f(dot_x),
            f(head_y),
            f(0.055 * size),
        );
    }
    let equation_x = x + parenthesis_width + (1.12 + 0.25 * f32::from(mark.beat_unit_dots)) * size;
    let _ = write!(
        body,
        r#"<text x="{}" y="{}" font-family="serif" font-size="{}">{}</text>"#,
        f(equation_x),
        f(y),
        f(size),
        escape_xml(&metronome_equation(mark, range_end)),
    );
}

/// Anchor a MusicXML direction to the note spacing actually chosen for this row. Interpolating
/// between note onsets keeps the source beat meaningful after print reflow.
pub(crate) fn measure_text_beat_x(
    measure: &Measure,
    part: usize,
    staff: usize,
    measure_idx: usize,
    beat: f64,
    note_points: &NotePointMap,
    end_anchor: Option<(f64, f32)>,
) -> Option<f32> {
    let mut anchors = Vec::new();
    for (voice_index, voice) in measure.voices.iter().enumerate() {
        let mut cursor = 0.0;
        for (note_index, note) in voice.iter().enumerate() {
            if let Some(&(note_x, _, _, _)) =
                note_points.get(&(part, staff, measure_idx, voice_index, note_index))
            {
                anchors.push((cursor, note_x));
            }
            cursor += note.beats();
        }
    }
    if anchors.is_empty() && measured_print_active() {
        // No note of this staff is drawn in the bar: read the beat on the bar's shared grid.
        anchors = part_beat_grid(part, measure_idx);
    }
    if let Some(anchor) = end_anchor {
        anchors.push(anchor);
    }
    anchors.sort_by(|left, right| left.0.total_cmp(&right.0).then(left.1.total_cmp(&right.1)));
    let first = *anchors.first()?;
    if beat <= first.0 {
        return Some(first.1);
    }
    for pair in anchors.windows(2) {
        let (start_beat, start_x) = pair[0];
        let (end_beat, end_x) = pair[1];
        if beat <= end_beat && end_beat > start_beat {
            let fraction = ((beat - start_beat) / (end_beat - start_beat)) as f32;
            return Some(start_x + fraction * (end_x - start_x));
        }
    }
    anchors.last().map(|anchor| anchor.1)
}

pub(super) struct MeasureTextCollisionContext<'a> {
    pub(super) measure: &'a Measure,
    pub(super) part: usize,
    pub(super) staff: usize,
    pub(super) measure_idx: usize,
    pub(super) note_points: &'a NotePointMap,
    pub(super) default_y: f32,
    pub(super) space: f32,
    pub(super) below: bool,
}

/// Move measure-level text outside note-attached annotation lanes when its default baseline
/// would overlap them. This is deliberately font-independent; a host with exact font metrics
/// may add more clearance during final publication export.
pub(super) fn measure_text_collision_y(context: &MeasureTextCollisionContext<'_>) -> f32 {
    let MeasureTextCollisionContext {
        measure,
        part,
        staff,
        measure_idx,
        note_points,
        default_y,
        space,
        below,
    } = context;
    let mut boundary = if *below {
        f32::NEG_INFINITY
    } else {
        f32::INFINITY
    };
    for (voice_idx, voice) in measure.voices.iter().enumerate() {
        for (note_idx, note) in voice.iter().enumerate() {
            if measured_print_active() && note.cross_staff.is_some() {
                continue;
            }
            let Some(&(_, anchor_y, stem_up, _)) =
                note_points.get(&(*part, *staff, *measure_idx, voice_idx, note_idx))
            else {
                continue;
            };
            let (above_extent, below_extent) = note_annotation_lane_extents(note, stem_up);
            if *below {
                if below_extent > 0.0 {
                    boundary = boundary.max(anchor_y + (below_extent + 0.8) * *space);
                }
            } else if above_extent > 0.0 {
                boundary = boundary.min(anchor_y - (above_extent + 0.8) * *space);
            }
        }
    }
    if *below {
        (*default_y).max(boundary)
    } else {
        (*default_y).min(boundary)
    }
}
