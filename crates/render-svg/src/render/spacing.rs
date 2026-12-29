use super::*;

/// Return the horizontal offset, in staff spaces, for one grace note in a consecutive run.
/// Grace notes are zero-duration events, so their temporal anchor is shared. Reserve the
/// scaled grace head's footprint before the following full-size head, then separate earlier
/// grace heads by their own scaled footprints.
pub(super) fn grace_note_offset(notes: &[Note], index: usize) -> f32 {
    if !notes.get(index).is_some_and(|note| note.is_grace) {
        return 0.0;
    }
    let run_end = notes[index..]
        .iter()
        .position(|note| !note.is_grace)
        .map_or(notes.len(), |position| index + position);
    // Each later grace of the run stands one grace notehead plus its own written
    // accidental further right.
    let later: f32 = notes[index + 1..run_end]
        .iter()
        .map(|note| CONSECUTIVE_GRACE_CLEARANCE_U + grace_accidental_u(note))
        .sum();
    -(GRACE_NOTEHEAD_CLEARANCE_U + later)
}

/// Width of the accidentals written on a grace note, which stand left of its small
/// notehead between it and the previous grace.
pub(super) fn grace_accidental_u(note: &Note) -> f32 {
    if note.is_unpitched {
        return 0.0;
    }
    note.pitches
        .iter()
        .enumerate()
        // An altered pitch usually draws its accidental even without an authored one.
        .filter(|(index, pitch)| {
            note.accidental_display(*index) != acorde_core::AccidentalDisplay::Auto
                || (!measured_print_active() && pitch.alter != 0)
        })
        .map(|(_, pitch)| glyphs::accidental_width_u(pitch.alter) * GRACE_SCALE + 0.1)
        .fold(0.0, f32::max)
}

/// Return the minimum center-to-center separation for simultaneous voice events. The base
/// separation preserves the established multi-voice geometry; wider accidentals or annotations
/// expand it only when their conservative footprints would otherwise overlap.
/// The sounding (not grace or cue) note or rest of a voice that starts at `beat`.
pub(super) fn sounding_note_at(measure: &Measure, voice: usize, beat: f64) -> Option<&Note> {
    let mut position = 0.0;
    for note in measure.voices.get(voice)? {
        if !note.is_grace && !note.is_cue && (position - beat).abs() < 1e-6 {
            return Some(note);
        }
        position += note.beats();
        if position > beat + 1e-6 {
            return None;
        }
    }
    None
}

pub(super) fn noncolliding_voice_noteheads(left: &Note, right: &Note) -> bool {
    !left.is_rest
        && !right.is_rest
        && !left.pitches.is_empty()
        && !right.pitches.is_empty()
        && left.pitches.iter().all(|pitch| {
            right.pitches.iter().all(|other| {
                (geometry::diatonic_index(&pitch.step, pitch.octave)
                    - geometry::diatonic_index(&other.step, other.octave))
                .abs()
                    >= 2
            })
        })
}

pub(super) fn shared_print_noteheads(left: &Note, right: &Note) -> bool {
    let filled = |n: &Note| {
        !matches!(
            n.duration,
            Duration::Longa | Duration::Breve | Duration::Whole | Duration::Half
        )
    };
    !left.hidden
        && !right.hidden
        && !left.is_rest
        && !right.is_rest
        && left.pitches == right.pitches
        && !left.pitches.is_empty()
        && filled(left)
        && filled(right)
        && left.stem_up.zip(right.stem_up).is_some_and(|(a, b)| a != b)
        && left.cross_staff == right.cross_staff
        && left.note_head == right.note_head
        && left.pitch_parentheses == right.pitch_parentheses
}

pub(super) fn voice_separation_u(
    measure: &Measure,
    voice_slots: &[usize],
    target_beat: f64,
    allow_shared_alignment: bool,
) -> f32 {
    let mut notes = Vec::new();
    for &voice_index in voice_slots {
        let Some(voice) = measure.voices.get(voice_index) else {
            continue;
        };
        let mut beat = 0.0;
        for note in voice {
            // Grace and cue notes have zero duration and precede the sounding
            // event at this onset; they must not stand in for its notehead.
            if !note.is_grace && !note.is_cue && (beat - target_beat).abs() < 1e-6 {
                notes.push(note);
                break;
            }
            beat += note.beats();
        }
    }
    // An invisible rest (a voice's placeholder before its cue notes, as in
    // Greger's "Min Schatz is en Jäger", v70) has no ink for a sung note to clear.
    if notes
        .iter()
        .any(|note| note.lyric.is_some() || !note.additional_lyrics.is_empty())
    {
        notes.retain(|note| !(note.hidden && note.is_rest));
    }
    // A unison two voices share takes one notehead even when one of them carries
    // words: the sung voice's syllables keep their column. Songs write
    // a second voice in unison under the melody (Lang's "Rausche, rausche, froher
    // Bach!", v91); set side by side, the pair widened its bar and drew the
    // unison twice.
    // A slur ending on the shared head would take the other voice's stem side and
    // bow through the words below (Virginia Gabriel's "Only", v65).
    let slurred = |note: &Note| note.slur_start || note.slur_end || note.tie_start || note.tie_end;
    let annotated = notes
        .iter()
        .filter(|note| column_annotation_width_u(note) > 0.0)
        .count();
    if allow_shared_alignment
        && notes.len() >= 2
        && annotated <= 1
        && notes.iter().enumerate().all(|(index, note)| {
            notes.iter().skip(index + 1).all(|other| {
                (shared_print_noteheads(note, other)
                    && (annotated == 0 || !(slurred(note) || slurred(other))))
                    || (annotated == 0 && noncolliding_voice_noteheads(note, other))
            })
        })
    {
        return 0.0;
    }
    // Keep the established geometry for ordinary noteheads. Only events with wider visible
    // content need cross-voice expansion; otherwise the conservative footprint would make every
    // normal two-voice passage wider.
    if !notes.iter().any(|note| {
        note_annotation_width_u(note) > 0.0 || note.pitches.iter().any(|pitch| pitch.alter != 0)
    }) {
        return VOICE_SEPARATION_U;
    }
    notes
        .iter()
        .enumerate()
        .flat_map(|(index, &left)| {
            notes
                .iter()
                .skip(index + 1)
                .map(move |&right| event_pair_clearance_u(left, right))
        })
        .fold(VOICE_SEPARATION_U, f32::max)
}

/// Width of the annotations that need room in the note column. A dynamic does not: it
/// stands under or over its note.
pub(super) fn column_annotation_width_u(note: &Note) -> f32 {
    if note.dynamic.is_none() {
        return note_annotation_width_u(note);
    }
    let mut bare = note.clone();
    bare.dynamic = None;
    note_annotation_width_u(&bare)
}

/// Resolve collisions between an event in the current voice and already-positioned events in
/// earlier voices. Ordinary noteheads retain the historical voice geometry; only an accidental
/// or note-attached annotation activates the wider footprint policy. Shifts are committed as one
/// candidate so a dense measure either keeps its original coordinates or receives the full safe
/// adjustment without a partially shifted voice.
pub(super) fn resolve_cross_voice_event_spacing(
    notes: &[Note],
    xs: &mut [f32],
    prior_events: &[(f32, &Note, f64)],
    content_x0: f32,
    content_w: f32,
    space: f32,
    allow_shared_alignment: bool,
) {
    if notes.is_empty() || xs.len() != notes.len() || prior_events.is_empty() {
        return;
    }
    let mut candidate = xs.to_vec();
    let mut onset = 0.0;
    for (index, note) in notes.iter().enumerate() {
        let note_onset = onset;
        if !note.is_grace && !note.is_cue {
            onset += note.beats();
        }
        let mut x = candidate[index];
        let wide_current = note_annotation_width_u(note) > 0.0
            || note.pitches.iter().any(|pitch| pitch.alter != 0);
        for &(prior_x, prior_note, prior_onset) in prior_events {
            let simultaneous = (note_onset - prior_onset).abs() < 1e-9;
            let heads_separate = noncolliding_voice_noteheads(note, prior_note);
            // Simultaneous notes with no head collision share a rhythmic column. Their written
            // pitch alterations are not evidence that either needs an extra accidental glyph.
            if allow_shared_alignment
                && simultaneous
                && heads_separate
                && column_annotation_width_u(note) == 0.0
                && column_annotation_width_u(prior_note) == 0.0
            {
                continue;
            }
            let wide_prior = note_annotation_width_u(prior_note) > 0.0
                || prior_note.pitches.iter().any(|pitch| pitch.alter != 0);
            if !wide_current && !wide_prior || prior_x > x {
                continue;
            }
            let minimum_gap = event_pair_clearance_u(prior_note, note);
            x = x.max(prior_x + minimum_gap * space);
        }
        candidate[index] = x;
        for later in candidate.iter_mut().skip(index + 1) {
            *later = (*later).max(x);
        }
    }
    let right_edge = content_x0 + content_w;
    if candidate
        .last()
        .is_some_and(|&last| last <= right_edge - 0.25 * space && last.is_finite())
    {
        xs.copy_from_slice(&candidate);
    }
}

/// Resolve horizontal clearance between adjacent events in one voice. The rhythm-derived
/// positions remain the first choice; only a collision that can be accommodated inside the
/// measure is expanded. This keeps the operation deterministic and avoids partial shifts or
/// viewBox overflow when a measure is intrinsically too dense for the requested width.
pub(super) fn resolve_adjacent_event_spacing(
    notes: &[Note],
    xs: &mut [f32],
    content_x0: f32,
    content_w: f32,
    space: f32,
) {
    if notes.len() < 2 || xs.len() != notes.len() || !content_w.is_finite() || content_w <= 0.0 {
        return;
    }
    let mut candidate = xs.to_vec();
    for index in 1..notes.len() {
        if notes[index - 1].is_grace || notes[index].is_grace {
            continue;
        }
        let minimum_gap = event_pair_clearance_u(&notes[index - 1], &notes[index]);
        let required_x = candidate[index - 1] + minimum_gap * space;
        if candidate[index] < required_x {
            candidate[index] = required_x;
        }
    }
    // The last event's syllable is centred on it and must stay inside the bar too.
    let last_lyric_half_u = notes.last().map_or(0.0, |note| {
        note.lyric
            .iter()
            .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
            .map(|lyric| lyric.text.chars().count() as f32 * LYRIC_CHAR_WIDTH_U / 2.0)
            .fold(0.0_f32, f32::max)
    });
    let limit = content_x0 + content_w - last_lyric_half_u.max(0.25) * space;
    let (Some(&last), Some(&original_last)) = (candidate.last(), xs.last()) else {
        return;
    };
    if !last.is_finite() {
        return;
    }
    if last <= limit {
        xs.copy_from_slice(&candidate);
        return;
    }
    // Too dense at rhythmic spacing: keep every gap's clearance and shrink only the room some
    // gaps have beyond it (a long note before short ones) so the last event fits.
    let gaps: Vec<(f32, f32)> = (1..notes.len())
        .map(|index| {
            let rhythmic = (xs[index] - xs[index - 1]).max(0.0);
            let needed = if notes[index - 1].is_grace || notes[index].is_grace {
                rhythmic
            } else {
                event_pair_clearance_u(&notes[index - 1], &notes[index]) * space
            };
            (needed, rhythmic.max(needed))
        })
        .collect();
    let needed: f32 = gaps.iter().map(|gap| gap.0).sum();
    let surplus: f32 = gaps.iter().map(|gap| gap.1 - gap.0).sum();
    let available = limit - xs[0];
    if needed <= available && surplus > 0.0 {
        let keep = (available - needed) / surplus;
        let mut x = xs[0];
        for (slot, (needed, wanted)) in xs.iter_mut().skip(1).zip(&gaps) {
            x += needed + (wanted - needed) * keep;
            *slot = x;
        }
        return;
    }
    // Clearance alone overflows: scale every push by the same share, which keeps the events
    // in order and the last one inside the bar.
    if last > original_last && limit > original_last {
        let share = (limit - original_last) / (last - original_last);
        for (x, wanted) in xs.iter_mut().zip(&candidate) {
            *x += (wanted - *x) * share;
        }
    }
}

/// Return the clearance required for two adjacent events after separating annotation lanes.
/// Noteheads and accidentals always participate; text only participates when both annotations
/// occupy the same semantic side of the staff.
pub(super) fn event_pair_clearance_u(left: &Note, right: &Note) -> f32 {
    // Accidentals sit wholly left of their notehead, so they widen only the gap before
    // their own event; halving the sum of both footprints let a wide accidental (a double
    // flat) run into the previous stem.
    // A rolled chord's wavy line takes room before its own event, like an accidental.
    let right_accidental =
        accidental_footprint_u(right) + if right.arpeggiate.is_some() { 0.8 } else { 0.0 };
    let notation = (note_notation_footprint_u(left) + note_notation_footprint_u(right)) / 2.0
        + 0.18
        + (right_accidental - accidental_footprint_u(left)).max(0.0) / 2.0
        + if right_accidental > 0.0 { 0.2 } else { 0.0 };
    let annotations = [true, false]
        .into_iter()
        .map(|above| {
            (note_annotation_lane_width_u(left, above) + note_annotation_lane_width_u(right, above))
                / 2.0
                + 0.18
        })
        .fold(0.0_f32, f32::max);
    notation.max(annotations)
}

/// Width of noteheads, accidentals, and authored tablature positions, excluding annotations.
pub(super) fn note_notation_footprint_u(note: &Note) -> f32 {
    let notehead = if note.is_grace {
        0.42
    } else {
        match note.note_head {
            acorde_core::NoteHead::Normal => 2.0 * glyphs::NOTEHEAD_RX_U,
            acorde_core::NoteHead::Diamond => 1.2,
            acorde_core::NoteHead::Triangle
            | acorde_core::NoteHead::Cross
            | acorde_core::NoteHead::Slash => 1.25,
            acorde_core::NoteHead::X => 1.0,
            _ => 1.0,
        }
    };
    let accidental = accidental_footprint_u(note);
    // A second in the chord adds a displaced head column.
    let mut steps: Vec<i32> = note
        .pitches
        .iter()
        .map(|pitch| geometry::staff_position(&pitch.step, pitch.octave, 0))
        .collect();
    steps.sort_unstable();
    let second = steps.windows(2).any(|pair| pair[1] - pair[0] <= 1);
    let notation_width = notehead + accidental + if second { CHORD_SECOND_SHIFT_U } else { 0.0 };
    let tab_width = if !note.tab_positions.is_empty() {
        note.tab_positions
            .iter()
            .map(|position| tab_fret_metrics(position.fret).advance_units)
            .sum::<f32>()
            + tab_fret_metrics(0).side_gap_units * note.tab_positions.len().saturating_sub(1) as f32
    } else {
        note.tab_position
            .as_ref()
            .map(|position| tab_fret_metrics(position.fret).advance_units)
            .unwrap_or(0.0)
    };
    notation_width.max(tab_width)
}

/// Reserve the horizontal footprint of all visible accidentals in an event.
///
/// Chord accidentals may occupy separate leftward columns when their staff positions
/// collide. Summing their widths with a deterministic inter-column gap is conservative,
/// but prevents a later chord member from being placed over an earlier accidental.
pub(super) fn accidental_footprint_u(note: &Note) -> f32 {
    if note.is_unpitched {
        return 0.0;
    }
    let widths: Vec<f32> = note
        .pitches
        .iter()
        .enumerate()
        .filter(|(index, pitch)| {
            pitch.alter != 0
                || note.accidental_display(*index) != acorde_core::AccidentalDisplay::Auto
        })
        .map(|(_, pitch)| glyphs::accidental_width_u(pitch.alter) + 0.15)
        .collect();
    widths.iter().sum::<f32>() + 0.25 * widths.len().saturating_sub(1) as f32
}

/// Conservative width for one annotation collision lane. When stem direction is implicit,
/// direction-sensitive annotations are reserved on both sides to avoid a false negative.
/// Gap between neighbouring syllables of one lyric lane in measured print, beyond their
/// half widths: a hyphen needs its own length plus clearance, a word break a word space.
pub(super) const LYRIC_HYPHEN_GAP_U: f32 = 1.1;
pub(super) const LYRIC_WORD_GAP_U: f32 = 0.65;

/// Measured-print distance (u) between the anchors of two successive lane events. Syllables
/// are set apart by their glyph widths and a hyphen or word gap; other note-attached text, or
/// text facing a syllable, keeps the padded estimate.
pub(super) fn measured_lane_gap_u(left: &Note, right: &Note, above: bool) -> f32 {
    fn lyrics(note: &Note, above: bool) -> Vec<&acorde_core::Lyric> {
        note.lyric
            .iter()
            .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
            .filter(|lyric| (lyric.placement_above == Some(true)) == above)
            .collect()
    }
    let text_width = |note: &Note| {
        lyrics(note, above)
            .iter()
            .map(|lyric| lyric_width_u(&lyric.text) - LYRIC_WIDTH_PADDING_U)
            .fold(None, |widest: Option<f32>, width| {
                Some(widest.map_or(width, |w| w.max(width)))
            })
    };
    let (left_other, right_other) = (
        note_annotation_lane_width_inner_u(left, above, false),
        note_annotation_lane_width_inner_u(right, above, false),
    );
    let (left_text, right_text) = (text_width(left), text_width(right));
    let padded = |text: Option<f32>| text.map_or(0.0, |w| w + LYRIC_WIDTH_PADDING_U);
    let mut needed = 0.0_f32;
    if left_other > 0.0 || right_other > 0.0 {
        needed = needed.max((left_other + right_other) / 2.0 + 0.18);
    }
    if left_other > 0.0 && right_text.is_some() {
        needed = needed.max((left_other + padded(right_text)) / 2.0 + 0.18);
    }
    if left_text.is_some() && right_other > 0.0 {
        needed = needed.max((padded(left_text) + right_other) / 2.0 + 0.18);
    }
    // Syllables below the staff are spaced verse by verse in `measured_columns`.
    if above && (left_text.is_some() || right_text.is_some()) {
        let continues = lyrics(left, above)
            .iter()
            .any(|lyric| matches!(lyric.syllabic.as_str(), "begin" | "middle"));
        let gap = if continues {
            LYRIC_HYPHEN_GAP_U
        } else {
            LYRIC_WORD_GAP_U
        };
        needed = needed.max((left_text.unwrap_or(0.0) + right_text.unwrap_or(0.0)) / 2.0 + gap);
    }
    needed
}

pub(super) fn note_annotation_lane_width_u(note: &Note, above: bool) -> f32 {
    note_annotation_lane_width_inner_u(note, above, true)
}

pub(super) fn note_annotation_lane_width_inner_u(
    note: &Note,
    above: bool,
    include_lyrics: bool,
) -> f32 {
    let mut width = 0.0_f32;
    let direction = note.stem_up;
    if note.chord_symbol.is_some()
        && above
        && let Some(chord) = &note.chord_symbol
    {
        width = width.max(chord_text_width_u(
            &crate::annotations::engraved_chord_text(&chord.display_text()),
        ));
    }
    if let Some(dynamic) = &note.dynamic {
        reserve_annotation_lane(
            &mut width,
            direction,
            above,
            annotation_text_width_u(dynamic.to_musicxml_str()),
            true,
        );
    }
    if let Some(text) = &note.technique_text {
        reserve_annotation_lane(
            &mut width,
            direction,
            above,
            annotation_text_width_u(text),
            true,
        );
    }
    if let Some(label) = guitar_technique_label(note) {
        // Tab technique labels are rendered above the string staff.
        if note.tab_positions.is_empty() && note.tab_position.is_none() {
            reserve_annotation_lane(
                &mut width,
                direction,
                above,
                annotation_text_width_u(&label),
                true,
            );
        } else if above {
            width = width.max(annotation_text_width_u(&label));
        }
    }
    // Fingerings stack over the staff whichever way the stem points.
    if above && !crate::annotations::finger_labels(note).is_empty() {
        width = width.max(0.42 * 3.0);
    }
    for lyric in note
        .lyric
        .iter()
        .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
        .filter(|_| include_lyrics)
    {
        if (measured_print_active() && lyric.placement_above == Some(true)) == above {
            width = width.max(lyric_width_u(&lyric.text));
        }
    }
    if note.pitches.iter().any(|pitch| pitch.microtone_cents != 0) && above {
        width = width.max(
            note.pitches
                .iter()
                .filter(|pitch| pitch.microtone_cents != 0)
                .map(|pitch| format!("{:+}c", pitch.microtone_cents).len() as f32 * 0.42)
                .fold(0.0_f32, f32::max),
        );
    }
    if note.visible_articulations().next().is_some() {
        let articulation_width = note_annotation_width_u(note);
        reserve_annotation_lane(&mut width, direction, above, articulation_width, true);
    }
    width
}

pub(super) fn reserve_annotation_lane(
    width: &mut f32,
    direction: Option<bool>,
    above: bool,
    value: f32,
    naturally_above: bool,
) {
    if direction.is_none() || naturally_above == above {
        *width = (*width).max(value);
    }
}

/// Conservative centered width for note-attached text. This is deliberately font-independent;
/// host typography may still choose a wider font or apply a different shaping policy.
pub(super) fn note_annotation_width_u(note: &Note) -> f32 {
    note_annotation_width_inner_u(note, true)
}

/// The syllables a note sets below the staff, with their verse numbers.
pub(super) fn below_lyrics(note: &Note) -> Vec<(u8, &acorde_core::Lyric)> {
    note.lyric
        .iter()
        .map(|lyric| (1, lyric))
        .chain(
            note.additional_lyrics
                .iter()
                .map(|entry| (entry.verse, &entry.lyric)),
        )
        .filter(|(_, lyric)| lyric.placement_above != Some(true))
        .collect()
}

/// Glyph width (u, without padding) of a note's widest syllable set below the staff, and
/// whether that lyric continues to the next syllable with a hyphen.
pub(super) fn note_below_lyric_text_u(note: &Note) -> Option<(f32, bool)> {
    note.lyric
        .iter()
        .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
        .filter(|lyric| lyric.placement_above != Some(true))
        .map(|lyric| {
            (
                lyric_width_u(&lyric.text) - LYRIC_WIDTH_PADDING_U,
                matches!(lyric.syllabic.as_str(), "begin" | "middle"),
            )
        })
        .reduce(|(w, h), (x, k)| (w.max(x), h || k))
}

pub(super) fn note_annotation_width_inner_u(note: &Note, include_lyrics: bool) -> f32 {
    let mut width = 0.0_f32;
    if include_lyrics {
        if let Some(lyric) = &note.lyric {
            width = width.max(lyric_width_u(&lyric.text));
        }
        for entry in &note.additional_lyrics {
            width = width.max(lyric_width_u(&entry.lyric.text));
        }
    } else {
        // Lyrics set above the staff keep the padded estimate.
        for lyric in note
            .lyric
            .iter()
            .chain(note.additional_lyrics.iter().map(|entry| &entry.lyric))
            .filter(|lyric| lyric.placement_above == Some(true))
        {
            width = width.max(lyric_width_u(&lyric.text));
        }
    }
    if let Some(chord) = &note.chord_symbol {
        width = width.max(chord_text_width_u(
            &crate::annotations::engraved_chord_text(&chord.display_text()),
        ));
    }
    if let Some(dynamic) = &note.dynamic {
        width = width.max(annotation_text_width_u(dynamic.to_musicxml_str()));
    }
    if let Some(text) = &note.technique_text {
        width = width.max(annotation_text_width_u(text));
    }
    if let Some(label) = guitar_technique_label(note) {
        width = width.max(annotation_text_width_u(&label));
    }
    if note.fingering.is_some() || !note.fingerings.is_empty() {
        width = width.max(0.42 * 3.0);
    }
    for pitch in &note.pitches {
        if pitch.microtone_cents != 0 {
            width = width.max(format!("{:+}c", pitch.microtone_cents).len() as f32 * 0.42);
        }
    }
    for articulation in note.visible_articulations() {
        let text_width = match articulation {
            acorde_core::Articulation::Fermata => Some(7.0),
            acorde_core::Articulation::Trill => Some(2.0),
            acorde_core::Articulation::Mordent => Some(7.0),
            acorde_core::Articulation::InvertedMordent => Some(11.0),
            acorde_core::Articulation::Turn => Some(4.0),
            acorde_core::Articulation::InvertedTurn => Some(8.0),
            acorde_core::Articulation::Shake => Some(5.0),
            acorde_core::Articulation::Tremolo(level) => Some(8.0 + (*level).min(8) as f32 * 0.35),
            _ => None,
        };
        if let Some(text_width) = text_width {
            width = width.max(0.42 * text_width);
        }
    }
    width
}

pub(super) fn measure_text_class(style: acorde_core::TextStyle) -> &'static str {
    match style {
        acorde_core::TextStyle::Expression => "acorde-measure-text acorde-measure-text-expression",
        acorde_core::TextStyle::Technique => "acorde-measure-text acorde-measure-text-technique",
        acorde_core::TextStyle::Lyrics => "acorde-measure-text acorde-measure-text-lyrics",
        acorde_core::TextStyle::ChordSymbol => {
            "acorde-measure-text acorde-measure-text-chord-symbol"
        }
        acorde_core::TextStyle::FiguredBass => {
            "acorde-measure-text acorde-measure-text-figured-bass"
        }
        acorde_core::TextStyle::RehearsalMark => {
            "acorde-measure-text acorde-measure-text-rehearsal-mark"
        }
        acorde_core::TextStyle::Generic => "acorde-measure-text acorde-measure-text-generic",
        _ => "acorde-measure-text acorde-measure-text-generic",
    }
}

/// The beat at which a note begins within its measure's voice; grace notes take no time.
pub(super) fn voice_onset(
    score: &Score,
    (part, staff, measure, voice, note): NoteKey,
) -> Option<f64> {
    let notes = score
        .parts
        .get(part)?
        .staves
        .get(staff)?
        .measures
        .get(measure)?
        .voices
        .get(voice)?;
    Some(
        notes
            .get(..note)?
            .iter()
            .filter(|n| !n.is_grace && !n.is_cue)
            .map(Note::beats)
            .sum(),
    )
}

/// A hairpin lasts to the end of its end note. When it starts and ends at one onset (a wedge
/// under a single held note, or into a note another voice holds), draw it to the next onset on
/// that staff row or to the end of the end note's measure instead of as a zero-length tick.
pub(crate) fn hairpin_note_end_x(
    score: &Score,
    points: &NotePoints,
    measure_lefts: &HashMap<(usize, usize), f32>,
    end: &acorde_core::NoteAddr,
    (x1, x2, row): (f32, f32, usize),
    system_right: f32,
    space: f32,
) -> f32 {
    if x2 - x1 >= 1.5 * space {
        return x2;
    }
    let measure_right = measure_lefts
        .get(&(row, end.measure + 1))
        .copied()
        .unwrap_or(system_right);
    // Only a note of the end note's part on this system can stop the wedge.
    points
        .in_row(end.part, row)
        .filter(
            |&(&(part, staff, measure, voice, note), &(x, _, _, point_row))| {
                part == end.part
                && staff == end.staff
                && point_row == row
                && x > x2 + 0.5 * space
                // Another voice's chord set beside the end note's for its seconds shares
                // the end note's onset; the hairpin runs past it (Faisst, "Viel tausend
                // Blümlein", bar 25, drew a tick to the displaced chord).
                && (measure > end.measure
                    || measure == end.measure
                        && match (
                            voice_onset(score, (part, staff, measure, voice, note)),
                            voice_onset(
                                score,
                                (end.part, end.staff, end.measure, end.voice, end.note),
                            ),
                        ) {
                            (Some(at), Some(end_at)) => at > end_at + 1e-6,
                            _ => true,
                        })
            },
        )
        .map(|(_, (x, ..))| *x)
        .fold(measure_right, f32::min)
}
