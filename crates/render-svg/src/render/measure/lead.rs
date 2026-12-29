//! Room to leave before a bar's first notes, and the bar's beat positions.

use super::*;

/// The space in staff spaces before the first beat, the measured column plan when
/// printing, and each voice's opening accidental offset.
#[allow(clippy::too_many_arguments)]
pub(super) fn content_lead(
    score: &Score,
    measure: &Measure,
    (part, staff, measure_idx): (usize, usize, usize),
    tablature: bool,
    total_beats: f64,
    width: f32,
    space: f32,
    (clef_lead_u, lyric_room_u): (f32, f32),
    follows_barline: bool,
    mandatory: &HashMap<AccKey, i8>,
    courtesy: &HashMap<AccKey, i8>,
    allow_shared_alignment: bool,
) -> (f32, Option<std::rc::Rc<MeasuredColumns>>, [f32; 4]) {
    // Only reserve the second column when the resulting content still fits inside this bar.
    let enough_width =
        width >= (2.0 + glyphs::NOTEHEAD_RX_U + 0.18 + 1.25 + 0.15 + MEASURE_PAD_U + 1.0) * space;
    let grand_staff_lead = if allow_shared_alignment {
        grand_staff_opening_lead(score, measure_idx, width, space, mandatory, courtesy)
    } else {
        None
    };
    // A staff-local lead must not desynchronize a grand staff or another part.
    let single_staff = score
        .parts
        .iter()
        .map(|part| part.staves.len())
        .sum::<usize>()
        == 1;
    let opening_accidental_offsets = if allow_shared_alignment
        && !tablature
        && enough_width
        && (single_staff || grand_staff_lead.is_some())
    {
        opening_voice_accidental_offsets(measure, part, staff, measure_idx, mandatory, courtesy)
    } else {
        [0.0; 4]
    };
    // Accidentals on the bar's first notes sit left of their heads: start the content far enough
    // in that they clear the barline, clef or time signature before them.
    let lead_u = grand_staff_lead.unwrap_or_else(|| {
        opening_accidental_lead(
            measure,
            part,
            staff,
            measure_idx,
            mandatory,
            courtesy,
            &opening_accidental_offsets,
        )
    });
    // A clef change drawn at the bar's start also pushes its content along, as do the dots of
    // a forward repeat.
    let repeat_lead_u = if matches!(
        measure.barline_left,
        Barline::RepeatStart | Barline::RepeatBoth
    ) {
        0.8
    } else {
        0.0
    };
    // A rolled first chord's wavy line sits left of its accidentals.
    let arpeggio_lead_u = if measure.voices.iter().any(|voice| {
        voice
            .iter()
            .find(|note| !note.is_grace)
            .is_some_and(|note| note.arpeggiate.is_some() && !note.is_rest)
    }) {
        0.8
    } else {
        0.0
    };
    // Reserve room for an incoming partial tie on every staff in this column,
    // so simultaneous voices remain aligned across a grand staff.
    let partial_tie_lead_u = if score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure_idx))
        .flat_map(|bar| &bar.voices)
        .filter_map(|voice| voice.iter().find(|note| !note.is_grace))
        .any(|note| !note.is_rest && note.pitch_incoming_partial_ties.contains(&true))
    {
        1.5
    } else {
        0.0
    };
    // A first syllable is centred on its note: start the column far enough in that its left half
    // clears the barline. Every staff takes the same lead to keep the column aligned.
    let lyric_lead_u = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure_idx))
        .flat_map(|bar| &bar.voices)
        .filter_map(|voice| voice.iter().find(|note| !note.is_grace))
        .flat_map(|note| {
            note.lyric
                .iter()
                .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
        })
        .map(|lyric| lyric.text.chars().count() as f32 * LYRIC_CHAR_WIDTH_U / 2.0 + 0.3)
        .fold(0.0_f32, f32::max);
    let barline_lead_u = if follows_barline || repeat_lead_u > 0.0 {
        glyphs::NOTEHEAD_RX_U + 0.9
    } else {
        MEASURE_PAD_U
    };
    let lead_u = lead_u.max(barline_lead_u).max(lyric_lead_u)
        + clef_lead_u
        + repeat_lead_u
        + arpeggio_lead_u
        + partial_tie_lead_u;
    // Grace notes before the first beat stand left of it: keep them off the clef and meter.
    let grace_lead_u = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .filter_map(|staff| staff.measures.get(measure_idx))
        .flat_map(|bar| &bar.voices)
        .filter(|voice| voice.first().is_some_and(|note| note.is_grace))
        .map(|voice| {
            voice
                .iter()
                .take_while(|note| note.is_grace)
                .map(|note| CONSECUTIVE_GRACE_CLEARANCE_U + grace_accidental_u(note))
                .sum::<f32>()
        })
        .fold(0.0_f32, f32::max);
    let lead_u = lead_u + grace_lead_u;
    let columns = measured_print_active()
        .then(|| measured_columns(score, measure_idx, total_beats, mandatory, courtesy));
    let lead_u = columns.as_ref().map_or(lead_u, |plan| {
        plan.lead_with_room(lyric_room_u) + clef_lead_u
    });
    (lead_u, columns, opening_accidental_offsets)
}

/// Remember where each onset of this part's bar falls, for the other staves.
pub(super) fn record_beat_grid(
    score: &Score,
    (part, measure_idx): (usize, usize),
    total_beats: f64,
    clef_gaps: &ClefGaps<'_>,
    content_x0: f32,
    content_w: f32,
) {
    let mut onsets = vec![0.0f64];
    for other in &score.parts[part].staves {
        let Some(other_measure) = other.measures.get(measure_idx) else {
            continue;
        };
        for voice in &other_measure.voices {
            let mut beat = 0.0;
            for note in voice {
                if !note.is_grace && beat < total_beats {
                    onsets.push(beat);
                }
                beat += note.beats();
            }
        }
    }
    onsets.sort_by(f64::total_cmp);
    onsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let grid = onsets
        .into_iter()
        .map(|beat| (beat, clef_gaps.x(content_x0, content_w, total_beats, beat)))
        .collect();
    PART_BEAT_GRIDS.with(|grids| {
        grids.borrow_mut().insert((part, measure_idx), grid);
    });
}
