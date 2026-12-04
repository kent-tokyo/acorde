use crate::{
    AccidentalMark, BeamGroup, ConcertKeyOverride, CourtesyAccidental, LayoutConfig, LayoutResult,
    RowLayout, SourceVoiceAddress, SpanMark, TupletGroup,
};
use acorde_core::{
    AccidentalDisplay, BeamState, HairpinKind, NotationSpanner, NotationSpannerKind, NoteAddr,
    OttavaKind, Score, Step, TupletBoundary, compute_beams,
};
use std::collections::{HashMap, HashSet};

/// Shift `fifths` (circle-of-fifths key index) by `semitones` semitones.
///
/// Uses the modular relationship: 7 semitones = +1 fifth (sharp).
/// Maps result to [-7, 7].
fn transpose_key_fifths(fifths: i8, semitones: i8) -> i8 {
    let raw = (semitones as i16 * 7).rem_euclid(12) as i8;
    let delta = if raw > 6 { raw - 12 } else { raw };
    (fifths + delta).clamp(-7, 7)
}

/// Compute a `LayoutResult` for the given score and configuration.
///
/// The result is independent of pixel dimensions so any renderer can consume it.
pub fn compute_layout(score: &Score, config: &LayoutConfig) -> LayoutResult {
    let per_row = config.measures_per_row.max(1);
    let first_row = config.first_row_measures.map(|n| n.max(1));
    let vis_slots = build_vis_slots(score);
    let rows = build_rows(score, &vis_slots, per_row, first_row);
    // Typed slurs retain their exact pairs; a boolean note flag cannot represent
    // overlapping or numbered slurs at the same endpoint.
    let spans = resolve_spans(&score.with_legacy_spanner_flags(), &score.spanners);

    let mut concert_key_overrides = Vec::new();
    if config.concert_pitch {
        let base_fifths = score.settings.key_signature.fifths;
        for (pi, part) in score.parts.iter().enumerate() {
            for (si, staff) in part.staves.iter().enumerate() {
                if staff.transpose_semitones != 0 {
                    concert_key_overrides.push(ConcertKeyOverride {
                        part_index: pi,
                        staff_index: si,
                        fifths: transpose_key_fifths(base_fifths, staff.transpose_semitones),
                    });
                }
            }
        }
    }

    let beam_groups = collect_beam_groups(score, false);
    let tuplet_groups = collect_tuplet_groups(score);
    let courtesy_accidentals = collect_courtesy_accidentals(score);
    let accidentals = collect_accidental_marks(score);
    let source_voice_addresses = collect_source_voice_addresses(score);

    LayoutResult {
        vis_slots,
        rows,
        spans,
        typed_spanners: score.spanners.clone(),
        concert_key_overrides,
        beam_groups,
        tuplet_groups,
        courtesy_accidentals,
        accidentals,
        source_voice_addresses,
    }
}

/// Compute ordinary layout plus opt-in display beams without modifying the score.
pub fn compute_layout_with_display_beams(score: &Score, config: &LayoutConfig) -> LayoutResult {
    let mut layout = compute_layout(score, config);
    add_display_beams(score, &mut layout);
    layout
}

/// Replace only the beam groups in an existing layout with display beam suggestions.
/// The score, authored beam states, and all other layout decisions are unchanged.
pub fn add_display_beams(score: &Score, layout: &mut LayoutResult) {
    layout.beam_groups = collect_beam_groups(score, true);
}

fn collect_source_voice_addresses(score: &Score) -> Vec<SourceVoiceAddress> {
    let mut addresses = Vec::new();
    for (part, part_value) in score.parts.iter().enumerate() {
        for (staff, staff_value) in part_value.staves.iter().enumerate() {
            for (measure, measure_value) in staff_value.measures.iter().enumerate() {
                for (voice, source_voice_number) in
                    measure_value.source_voice_numbers.iter().enumerate()
                {
                    if let Some(source_voice_number) = source_voice_number {
                        addresses.push(SourceVoiceAddress {
                            part,
                            staff,
                            measure,
                            voice,
                            source_voice_number: *source_voice_number,
                        });
                    }
                }
            }
        }
    }
    addresses
}

// ── vis_slots ─────────────────────────────────────────────────────────────────

fn build_vis_slots(score: &Score) -> Vec<usize> {
    let measure_count = score
        .parts
        .first()
        .and_then(|p| p.staves.first())
        .map(|s| s.measures.len())
        .unwrap_or(0);

    let mut slots = Vec::new();
    for phys in 0..measure_count {
        let count = multi_rest_count(score, phys).max(1);
        for _ in 0..count {
            slots.push(phys);
        }
    }
    slots
}

fn multi_rest_count(score: &Score, measure_index: usize) -> usize {
    score
        .parts
        .iter()
        .flat_map(|p| p.staves.iter())
        .filter_map(|s| s.measures.get(measure_index))
        .filter_map(|m| m.multi_rest_count)
        .map(|c| c as usize)
        .max()
        .unwrap_or(1)
}

// ── rows ──────────────────────────────────────────────────────────────────────

fn force_break_after(score: &Score, phys: usize) -> bool {
    score
        .parts
        .iter()
        .flat_map(|p| p.staves.iter())
        .filter_map(|s| s.measures.get(phys))
        .any(|m| m.system_break || m.page_break)
}

pub(crate) fn build_rows(
    score: &Score,
    vis_slots: &[usize],
    per_row: usize,
    first_row_limit: Option<usize>,
) -> Vec<RowLayout> {
    if vis_slots.is_empty() {
        return vec![RowLayout {
            measure_indices: Vec::new(),
        }];
    }

    let mut rows: Vec<RowLayout> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut current_width = 0usize;
    let mut last_phys = usize::MAX;

    for &phys in vis_slots {
        if phys != last_phys {
            let limit = if rows.is_empty() {
                first_row_limit.unwrap_or(per_row)
            } else {
                per_row
            };
            let span_width = multi_rest_count(score, phys).max(1);
            if !current.is_empty() && current_width.saturating_add(span_width) > limit {
                rows.push(RowLayout {
                    measure_indices: std::mem::take(&mut current),
                });
                current_width = 0;
            }
            current.push(phys);
            current_width = current_width.saturating_add(span_width);
            if force_break_after(score, phys) {
                rows.push(RowLayout {
                    measure_indices: std::mem::take(&mut current),
                });
                current_width = 0;
            }
        }
        last_phys = phys;
    }

    if !current.is_empty() {
        rows.push(RowLayout {
            measure_indices: current,
        });
    }
    rows
}

/// Approximate the horizontal demand of one measure in notation units.
///
/// This is a deterministic lower bound shared by SVG and print row selection. The
/// renderer still resolves actual glyph placement and collisions after breaks are chosen.
pub fn notation_density_units(score: &Score, measure: usize) -> usize {
    let mut widest_staff = 3usize;
    for staff in score.parts.iter().flat_map(|part| &part.staves) {
        let Some(measure) = staff.measures.get(measure) else {
            continue;
        };
        let voice_width = measure
            .voices
            .iter()
            .map(|voice| {
                voice
                    .iter()
                    .filter(|note| !note.hidden)
                    .map(|note| {
                        let notehead_width = if note.is_rest { 1 } else { 2 };
                        let chord_width = note.pitches.len().saturating_sub(1);
                        let accidental_width =
                            note.pitches.iter().filter(|pitch| pitch.alter != 0).count();
                        let lyric_width = note
                            .lyric
                            .as_ref()
                            .map_or(0, |lyric| lyric.text.chars().count().div_ceil(3));
                        notehead_width
                            + chord_width
                            + accidental_width
                            + usize::from(note.dot_count)
                            + lyric_width
                            + usize::from(note.chord_symbol.is_some()) * 2
                            + note.articulations.len().div_ceil(2)
                    })
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0);
        let text_width = measure
            .texts
            .iter()
            .map(|text| text.text.chars().count().div_ceil(4))
            .sum::<usize>();
        widest_staff = widest_staff.max(voice_width + text_width + 3);
    }
    widest_staff
}

// ── span resolution ───────────────────────────────────────────────────────────

/// Pair hairpin starts and ends on one staff in time order, across voices: a wedge may begin
/// on a note of one voice and end where another voice moves (MusicXML places wedges by time).
fn resolve_staff_hairpins(
    spans: &mut Vec<SpanMark>,
    part: usize,
    staff_index: usize,
    staff: &acorde_core::Staff,
    typed_endpoints: &HashSet<(usize, usize, usize, usize, usize)>,
) {
    let mut events = Vec::new();
    for (mi, measure) in staff.measures.iter().enumerate() {
        for (voice, notes) in measure.voices.iter().enumerate().take(4) {
            let mut onset = 0.0f64;
            for (ni, note) in notes.iter().enumerate() {
                if (note.hairpin_start.is_some() || note.hairpin_end)
                    && !typed_endpoints.contains(&(part, staff_index, mi, voice, ni))
                {
                    events.push((mi, onset, voice, ni, note.hairpin_start, note.hairpin_end));
                }
                onset += note.beats();
            }
        }
    }
    events.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.cmp(&b.2))
            .then(a.3.cmp(&b.3))
    });
    let mut open_hairpin: Option<(NoteAddr, HairpinKind)> = None;
    for (measure, _, voice, note, start_kind, end) in events {
        let addr = NoteAddr {
            part,
            staff: staff_index,
            measure,
            voice,
            note,
        };
        // A note can end one hairpin and start the next (cresc. into dim.): close the
        // earlier one first.
        let ends_earlier = end && open_hairpin.is_some();
        if ends_earlier && let Some((start, kind)) = open_hairpin.take() {
            spans.push(SpanMark::Hairpin {
                kind,
                start,
                end: addr.clone(),
            });
        }
        if let Some(kind) = start_kind {
            open_hairpin = Some((addr.clone(), kind));
        }
        if end
            && !ends_earlier
            && let Some((start, kind)) = open_hairpin.take()
        {
            spans.push(SpanMark::Hairpin {
                kind,
                start,
                end: addr,
            });
        }
    }
}

fn resolve_spans(score: &Score, typed_spanners: &[NotationSpanner]) -> Vec<SpanMark> {
    let mut spans = Vec::new();
    let typed_hairpin_endpoints = typed_spanners
        .iter()
        .filter(|span| {
            matches!(
                span.kind,
                NotationSpannerKind::HairpinCrescendo | NotationSpannerKind::HairpinDecrescendo
            )
        })
        .flat_map(|span| [&span.start, &span.end])
        .map(|addr| (addr.part, addr.staff, addr.measure, addr.voice, addr.note))
        .collect::<HashSet<_>>();
    let typed_slur_endpoints = typed_spanners
        .iter()
        .filter(|span| span.kind == NotationSpannerKind::Slur)
        .flat_map(|span| [&span.start, &span.end])
        .map(|addr| (addr.part, addr.staff, addr.measure, addr.voice, addr.note))
        .collect::<HashSet<_>>();

    for (pi, part) in score.parts.iter().enumerate() {
        for (si, staff) in part.staves.iter().enumerate() {
            resolve_staff_hairpins(&mut spans, pi, si, staff, &typed_hairpin_endpoints);
            for voice in 0..4usize {
                let mut open_ottava: Option<(NoteAddr, OttavaKind)> = None;
                let mut open_pedal: Option<NoteAddr> = None;
                let mut open_slurs: Vec<NoteAddr> = Vec::new();
                let mut open_trill_line: Option<NoteAddr> = None;
                let mut open_glissando: Option<NoteAddr> = None;

                for (mi, measure) in staff.measures.iter().enumerate() {
                    for (ni, note) in measure.voices[voice].iter().enumerate() {
                        let addr = NoteAddr {
                            part: pi,
                            staff: si,
                            measure: mi,
                            voice,
                            note: ni,
                        };

                        if let Some(kind) = note.ottava_start {
                            open_ottava = Some((addr.clone(), kind));
                        }
                        if note.ottava_end
                            && let Some((start, kind)) = open_ottava.take()
                        {
                            spans.push(SpanMark::Ottava {
                                kind,
                                start,
                                end: addr.clone(),
                            });
                        }

                        let onset: f64 = measure.voices[voice]
                            .iter()
                            .take(ni)
                            .map(|note| note.beats())
                            .sum();
                        // A drawn timed pedal sign at this note replaces the line. A
                        // hidden one (a pedal line's playback timing) does not: the
                        // line is still drawn from its notes (Grieg, "Vals", op. 12
                        // no. 2, lost its closing pedal line).
                        let timed_here = |down| {
                            measure.timed_pedals.iter().any(|pedal| {
                                !pedal.hide_sign
                                    && pedal.down == down
                                    && (pedal.position_beats - onset).abs() < 1e-9
                            })
                        };
                        if note.pedal_start && !timed_here(true) {
                            open_pedal = Some(addr.clone());
                        }
                        if note.pedal_end
                            && !timed_here(false)
                            && let Some(start) = open_pedal.take()
                        {
                            spans.push(SpanMark::Pedal {
                                start,
                                end: addr.clone(),
                            });
                        }

                        // Close before opening: one note may end a phrase and
                        // start the next. A stack preserves nested legacy slurs.
                        // Typed endpoints are handled below with exact identities.
                        if !typed_slur_endpoints.contains(&(pi, si, mi, voice, ni)) {
                            if note.slur_end
                                && let Some(start) = open_slurs.pop()
                            {
                                spans.push(SpanMark::Slur {
                                    start,
                                    end: addr.clone(),
                                });
                            }
                            if note.slur_start {
                                open_slurs.push(addr.clone());
                            }
                        }

                        if note.trill_line_start {
                            open_trill_line = Some(addr.clone());
                        }
                        if note.trill_line_end
                            && let Some(start) = open_trill_line.take()
                        {
                            spans.push(SpanMark::TrillLine {
                                start,
                                end: addr.clone(),
                            });
                        }

                        if note.glissando_start {
                            open_glissando = Some(addr.clone());
                        }
                        if note.glissando_end
                            && let Some(start) = open_glissando.take()
                        {
                            spans.push(SpanMark::Glissando {
                                start,
                                end: addr.clone(),
                            });
                        }

                        if let Some(chord) = &note.chord_symbol
                            && let Some(end) = &chord.range_end
                        {
                            spans.push(SpanMark::Harmony {
                                label: chord.display_text(),
                                start: addr.clone(),
                                end: end.clone(),
                            });
                        }
                    }
                }
            }
        }
    }

    spans.extend(
        typed_spanners
            .iter()
            .filter(|span| span.kind == NotationSpannerKind::Slur)
            .map(|span| SpanMark::Slur {
                start: span.start.clone(),
                end: span.end.clone(),
            }),
    );
    spans.extend(typed_spanners.iter().filter_map(|span| {
        let kind = match span.kind {
            NotationSpannerKind::HairpinCrescendo => HairpinKind::Crescendo,
            NotationSpannerKind::HairpinDecrescendo => HairpinKind::Decrescendo,
            _ => return None,
        };
        Some(SpanMark::Hairpin {
            kind,
            start: span.start.clone(),
            end: span.end.clone(),
        })
    }));
    spans
}

// ── beam groups ───────────────────────────────────────────────────────────────

fn collect_beam_groups(score: &Score, infer_unmarked: bool) -> Vec<BeamGroup> {
    let mut groups = Vec::new();
    for (pi, part) in score.parts.iter().enumerate() {
        for (si, staff) in part.staves.iter().enumerate() {
            let mut meter = score.settings.time_signature.clone();
            for (mi, measure) in staff.measures.iter().enumerate() {
                if let Some(change) = &measure.time_sig {
                    meter = change.clone();
                }
                for (vi, voice) in measure.voices.iter().enumerate() {
                    let mut current: Option<Vec<usize>> = None;

                    for (ni, note) in voice.iter().enumerate() {
                        match note.beam {
                            BeamState::Begin => {
                                current = Some(vec![ni]);
                            }
                            BeamState::BeginEnd => {
                                groups.push(BeamGroup {
                                    part: pi,
                                    staff: si,
                                    measure: mi,
                                    voice: vi,
                                    note_indices: vec![ni],
                                });
                            }
                            BeamState::Continue
                            | BeamState::ForwardHook
                            | BeamState::BackwardHook => {
                                if let Some(ref mut g) = current {
                                    g.push(ni);
                                }
                            }
                            BeamState::End => {
                                if let Some(mut g) = current.take() {
                                    g.push(ni);
                                    groups.push(BeamGroup {
                                        part: pi,
                                        staff: si,
                                        measure: mi,
                                        voice: vi,
                                        note_indices: g,
                                    });
                                }
                            }
                            // A rest under an authored beam carries no beam mark of its own;
                            // the beam passes over it to the notes that continue it.
                            BeamState::None if note.is_rest && current.is_some() => {}
                            BeamState::None => {
                                current = None;
                            }
                            _ => current = None,
                        }
                    }
                    if infer_unmarked {
                        let recommended = compute_beams(voice, &meter);
                        let mut candidate = Vec::new();
                        let mut flush = |candidate: &mut Vec<usize>| {
                            if candidate.len() >= 2 {
                                groups.push(BeamGroup {
                                    part: pi,
                                    staff: si,
                                    measure: mi,
                                    voice: vi,
                                    note_indices: std::mem::take(candidate),
                                });
                            } else {
                                candidate.clear();
                            }
                        };
                        for (ni, (note, suggested)) in voice.iter().zip(&recommended).enumerate() {
                            if matches!(suggested, BeamState::Begin | BeamState::None)
                                || matches!(
                                    note.tuplet_boundary,
                                    Some(TupletBoundary::Start | TupletBoundary::StartStop)
                                )
                            {
                                flush(&mut candidate);
                            }
                            if *suggested != BeamState::None
                                && note.beam == BeamState::None
                                && !note.explicit_unbeamed
                                && !note.is_grace
                                && !note.is_cue
                                && !note.hidden
                            {
                                candidate.push(ni);
                            } else {
                                flush(&mut candidate);
                            }
                            if *suggested == BeamState::End
                                || matches!(
                                    note.tuplet_boundary,
                                    Some(TupletBoundary::Stop | TupletBoundary::StartStop)
                                )
                            {
                                flush(&mut candidate);
                            }
                        }
                        flush(&mut candidate);
                    }
                }
            }
        }
    }
    groups
}

// ── tuplet groups ─────────────────────────────────────────────────────────────

fn collect_tuplet_groups(score: &Score) -> Vec<TupletGroup> {
    let mut groups = Vec::new();
    for (pi, part) in score.parts.iter().enumerate() {
        for (si, staff) in part.staves.iter().enumerate() {
            for (mi, measure) in staff.measures.iter().enumerate() {
                for (vi, voice) in measure.voices.iter().enumerate() {
                    for (first, last) in acorde_core::tuplet_group_ranges(voice) {
                        let note_indices: Vec<_> = (first..=last)
                            .filter(|&index| {
                                !voice[index].is_grace && voice[index].tuplet.is_some()
                            })
                            .collect();
                        if note_indices.len() >= 2
                            && let Some(ti) = voice[first].tuplet.as_ref()
                        {
                            groups.push(TupletGroup {
                                part: pi,
                                staff: si,
                                measure: mi,
                                voice: vi,
                                note_indices,
                                actual_notes: ti.actual_notes,
                                normal_notes: ti.normal_notes,
                            });
                        }
                    }
                }
            }
        }
    }
    groups
}

fn step_idx(step: &Step) -> u8 {
    match step {
        Step::C => 0,
        Step::D => 1,
        Step::E => 2,
        Step::F => 3,
        Step::G => 4,
        Step::A => 5,
        Step::B => 6,
    }
}

/// Accidental implied by a key signature for a given step: 0, 1, or -1.
fn key_alter(fifths: i8, step: &Step) -> i8 {
    const SHARPS: [Step; 7] = [
        Step::F,
        Step::C,
        Step::G,
        Step::D,
        Step::A,
        Step::E,
        Step::B,
    ];
    const FLATS: [Step; 7] = [
        Step::B,
        Step::E,
        Step::A,
        Step::D,
        Step::G,
        Step::C,
        Step::F,
    ];
    if fifths > 0 && SHARPS[..fifths as usize].contains(step) {
        1
    } else if fifths < 0 && FLATS[..(-fifths) as usize].contains(step) {
        -1
    } else {
        0
    }
}

fn collect_courtesy_accidentals(score: &Score) -> Vec<CourtesyAccidental> {
    let mut result = Vec::new();
    let base_fifths = score.settings.key_signature.fifths;

    for (pi, part) in score.parts.iter().enumerate() {
        for (si, staff) in part.staves.iter().enumerate() {
            // Maps (step_index, octave) -> alter from the previous measure.
            let mut prev_alters: HashMap<(u8, i8), i8> = HashMap::new();
            let mut current_fifths = base_fifths;

            for (mi, measure) in staff.measures.iter().enumerate() {
                if let Some(key_sig) = measure.key_sig.as_ref() {
                    current_fifths = key_sig.fifths;
                    prev_alters.clear();
                }

                // Phase 1: check this measure's notes against prev_alters.
                for (vi, voice) in measure.voices.iter().enumerate() {
                    for (ni, note) in voice.iter().enumerate() {
                        for (pitch_idx, pitch) in note.pitches.iter().enumerate() {
                            let key = (step_idx(&pitch.step), pitch.octave);
                            // A parenthesized accidental the source asked for is always drawn.
                            let requested = note.accidental_display(pitch_idx)
                                == AccidentalDisplay::Parenthesized;
                            // Consume the previous-bar state on the first occurrence. A
                            // mandatory accidental already covers a chromatic pitch; do not
                            // repeat it, or add a reminder for a key-signature sharp/flat.
                            let previous = prev_alters.remove(&key);
                            let natural_reminder = !note.tie_end
                                && note.accidental_display(pitch_idx) == AccidentalDisplay::Auto
                                && pitch.alter == 0
                                && key_alter(current_fifths, &pitch.step) == 0
                                && previous.is_some_and(|alter| alter != 0);
                            if requested || natural_reminder {
                                result.push(CourtesyAccidental {
                                    part: pi,
                                    staff: si,
                                    measure: mi,
                                    voice: vi,
                                    note_index: ni,
                                    pitch_index: pitch_idx,
                                    alter: pitch.alter,
                                });
                            }
                        }
                    }
                }

                // Phase 2: rebuild prev_alters from this measure's chromatically altered pitches.
                prev_alters.clear();
                for voice in &measure.voices {
                    for note in voice {
                        for pitch in note.pitches.iter() {
                            if pitch.alter != key_alter(current_fifths, &pitch.step) {
                                prev_alters
                                    .insert((step_idx(&pitch.step), pitch.octave), pitch.alter);
                            }
                        }
                    }
                }
            }
        }
    }
    result
}

// ── mandatory accidentals ────────────────────────────────────────────────────

/// Collect mandatory (non-courtesy) accidental marks.
///
/// State is scoped per `(part, staff)` and reset every measure to the key signature's
/// implied alteration — accidentals never carry across a barline. Within a measure, all
/// voices on the staff share one accidental context (mirrors [`collect_courtesy_accidentals`]'s
/// voice-major scan order). Tied continuations (`tie_end`) never need a fresh accidental.
fn collect_accidental_marks(score: &Score) -> Vec<AccidentalMark> {
    let mut result = Vec::new();
    let base_fifths = score.settings.key_signature.fifths;

    for (pi, part) in score.parts.iter().enumerate() {
        for (si, staff) in part.staves.iter().enumerate() {
            let mut current_fifths = base_fifths;

            for (mi, measure) in staff.measures.iter().enumerate() {
                if let Some(key_sig) = measure.key_sig.as_ref() {
                    current_fifths = key_sig.fifths;
                }

                // Active alteration per (step, octave), established within this measure only.
                let mut active: HashMap<(u8, i8), i8> = HashMap::new();

                for (vi, voice) in measure.voices.iter().enumerate() {
                    for (ni, note) in voice.iter().enumerate() {
                        for (pitch_idx, pitch) in note.pitches.iter().enumerate() {
                            let key = (step_idx(&pitch.step), pitch.octave);
                            let baseline = active
                                .get(&key)
                                .copied()
                                .unwrap_or_else(|| key_alter(current_fifths, &pitch.step));
                            let display = note.accidental_display(pitch_idx);
                            let parenthesized = display == AccidentalDisplay::Parenthesized;
                            if pitch.alter != baseline {
                                // A parenthesized one is drawn with the courtesy marks.
                                if (!note.tie_end || display == AccidentalDisplay::Explicit)
                                    && !parenthesized
                                {
                                    result.push(AccidentalMark {
                                        part: pi,
                                        staff: si,
                                        measure: mi,
                                        voice: vi,
                                        note_index: ni,
                                        pitch_index: pitch_idx,
                                        alter: pitch.alter,
                                    });
                                }
                                active.insert(key, pitch.alter);
                            } else if matches!(
                                display,
                                AccidentalDisplay::Explicit
                                    | AccidentalDisplay::Cautionary
                                    | AccidentalDisplay::Editorial
                            ) {
                                // Cautionary and editorial accidentals are drawn even when the
                                // key and the bar already imply them.
                                result.push(AccidentalMark {
                                    part: pi,
                                    staff: si,
                                    measure: mi,
                                    voice: vi,
                                    note_index: ni,
                                    pitch_index: pitch_idx,
                                    alter: pitch.alter,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Clef, Measure, Part, Score, Staff};

    fn score_with_measures(n: usize) -> Score {
        let mut score = Score::default();
        score.parts.clear();
        let mut staff = Staff::new(Clef::Treble);
        for i in 0..n {
            let mut m = Measure::empty(4, 4);
            m.number = i as u32 + 1;
            staff.measures.push(m);
        }
        let mut part = Part::new("P1", "P1");
        part.staves.push(staff);
        score.parts.push(part);
        score
    }

    #[test]
    fn default_score_has_one_row_of_four() {
        // Score::default() ships with 4 measures; default measures_per_row=4
        let score = Score::default();
        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.rows.len(), 1);
        assert_eq!(result.rows[0].measure_indices, vec![0, 1, 2, 3]);
        assert_eq!(result.vis_slots.len(), 4);
        assert!(result.spans.is_empty());
    }

    #[test]
    fn vis_slots_expand_multi_rest() {
        let mut score = score_with_measures(1);
        score.parts[0].staves[0].measures[0].multi_rest_count = Some(4);

        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 8,
                concert_pitch: false,
                first_row_measures: None,
            },
        );
        assert_eq!(result.vis_slots.len(), 4);
        assert!(result.vis_slots.iter().all(|&v| v == 0));
    }

    #[test]
    fn measures_split_into_rows() {
        let score = score_with_measures(6);
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: false,
                first_row_measures: None,
            },
        );
        assert_eq!(result.rows.len(), 2);
        assert_eq!(result.rows[0].measure_indices, vec![0, 1, 2, 3]);
        assert_eq!(result.rows[1].measure_indices, vec![4, 5]);
    }

    #[test]
    fn single_measure_single_row() {
        let score = score_with_measures(1);
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: false,
                first_row_measures: None,
            },
        );
        assert_eq!(result.rows.len(), 1);
        assert_eq!(result.rows[0].measure_indices, vec![0]);
    }

    #[test]
    fn exactly_full_rows() {
        let score = score_with_measures(8);
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: false,
                first_row_measures: None,
            },
        );
        assert_eq!(result.rows.len(), 2);
        assert_eq!(result.rows[0].measure_indices.len(), 4);
        assert_eq!(result.rows[1].measure_indices.len(), 4);
    }

    #[test]
    fn concert_pitch_bb_clarinet_transposes_key() {
        // Bb clarinet: transpose_semitones=-2, written key C major (fifths=0)
        // Concert key = Bb major (fifths=-2)
        let mut score = score_with_measures(1);
        score.parts[0].staves[0].transpose_semitones = -2;
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: true,
                first_row_measures: None,
            },
        );
        assert_eq!(result.concert_key_overrides.len(), 1);
        assert_eq!(result.concert_key_overrides[0].part_index, 0);
        assert_eq!(result.concert_key_overrides[0].staff_index, 0);
        assert_eq!(result.concert_key_overrides[0].fifths, -2);
    }

    #[test]
    fn concert_pitch_false_no_override() {
        let mut score = score_with_measures(1);
        score.parts[0].staves[0].transpose_semitones = -2;
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: false,
                first_row_measures: None,
            },
        );
        assert!(result.concert_key_overrides.is_empty());
    }

    #[test]
    fn concert_pitch_zero_transpose_no_override() {
        // transpose_semitones=0 means concert pitch equals written pitch; no override needed.
        let score = score_with_measures(1);
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: true,
                first_row_measures: None,
            },
        );
        assert!(result.concert_key_overrides.is_empty());
    }

    #[test]
    fn transpose_key_formula_eb_alto_sax() {
        // Eb alto sax: transpose_semitones=-9, written key C major (fifths=0)
        // Concert key = Eb major (fifths=-3): delta = (-9*7) rem_euclid 12 = 9 → 9-12=-3
        assert_eq!(transpose_key_fifths(0, -9), -3);
    }

    #[test]
    fn transpose_key_formula_perfect_fifth_up() {
        // +7 semitones = P5 up → +1 sharp (G major = fifths=1)
        assert_eq!(transpose_key_fifths(0, 7), 1);
    }

    #[test]
    fn system_break_splits_row() {
        // 3 measures; measure[1] has system_break → rows: [0,1] and [2]
        let mut score = score_with_measures(3);
        score.parts[0].staves[0].measures[1].system_break = true;
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: false,
                first_row_measures: None,
            },
        );
        assert_eq!(result.rows.len(), 2);
        assert_eq!(result.rows[0].measure_indices, vec![0, 1]);
        assert_eq!(result.rows[1].measure_indices, vec![2]);
    }

    #[test]
    fn page_break_splits_row() {
        let mut score = score_with_measures(3);
        score.parts[0].staves[0].measures[0].page_break = true;
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: false,
                first_row_measures: None,
            },
        );
        assert_eq!(result.rows.len(), 2);
        assert_eq!(result.rows[0].measure_indices, vec![0]);
        assert_eq!(result.rows[1].measure_indices, vec![1, 2]);
    }

    #[test]
    fn system_break_overrides_per_row() {
        // per_row=4 but system_break after measure[1] → row ends early
        let mut score = score_with_measures(5);
        score.parts[0].staves[0].measures[1].system_break = true;
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: false,
                first_row_measures: None,
            },
        );
        assert_eq!(result.rows.len(), 2);
        assert_eq!(result.rows[0].measure_indices, vec![0, 1]);
        assert_eq!(result.rows[1].measure_indices, vec![2, 3, 4]);
    }

    #[test]
    fn no_break_unchanged() {
        let score = score_with_measures(3);
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: false,
                first_row_measures: None,
            },
        );
        assert_eq!(result.rows.len(), 1);
        assert_eq!(result.rows[0].measure_indices, vec![0, 1, 2]);
    }

    // ── first_row_measures ────────────────────────────────────────────────────

    #[test]
    fn first_row_measures_limits_first_row() {
        // 5 measures, per_row=4, first_row_measures=2 → row[0]=2, row[1]=3
        let score = score_with_measures(5);
        let result = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: false,
                first_row_measures: Some(2),
            },
        );
        assert_eq!(result.rows.len(), 2);
        assert_eq!(result.rows[0].measure_indices, vec![0, 1]);
        assert_eq!(result.rows[1].measure_indices, vec![2, 3, 4]);
    }

    #[test]
    fn first_row_measures_none_unchanged() {
        // first_row_measures=None → same as using per_row for all rows
        let score = score_with_measures(5);
        let without = compute_layout(
            &score,
            &LayoutConfig {
                measures_per_row: 4,
                concert_pitch: false,
                first_row_measures: None,
            },
        );
        let with_none = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(without.rows.len(), with_none.rows.len());
        for (a, b) in without.rows.iter().zip(with_none.rows.iter()) {
            assert_eq!(a.measure_indices, b.measure_indices);
        }
    }

    #[test]
    fn beam_groups_empty_for_default_score() {
        let score = Score::default();
        let result = compute_layout(&score, &LayoutConfig::default());
        assert!(result.beam_groups.is_empty());
    }

    #[test]
    fn display_beams_follow_simple_and_compound_meter_without_changing_score() {
        use acorde_core::{Duration, Note, Pitch, Step, TimeSignature};
        let note = || Note::new(Pitch::new(Step::C, 4), Duration::Eighth);
        let mut score = score_with_measures(2);
        score.parts[0].staves[0].measures[0].voices[0] = vec![note(); 4];
        score.parts[0].staves[0].measures[1].time_sig = Some(TimeSignature {
            numerator: 6,
            denominator: 8,
        });
        score.parts[0].staves[0].measures[1].voices[0] = vec![note(); 6];
        let original = score.clone();

        assert!(
            compute_layout(&score, &LayoutConfig::default())
                .beam_groups
                .is_empty()
        );
        let layout = compute_layout_with_display_beams(&score, &LayoutConfig::default());
        let groups: Vec<_> = layout
            .beam_groups
            .iter()
            .map(|g| (g.measure, g.note_indices.clone()))
            .collect();
        assert_eq!(
            groups,
            vec![
                (0, vec![0, 1]),
                (0, vec![2, 3]),
                (1, vec![0, 1, 2]),
                (1, vec![3, 4, 5])
            ]
        );
        assert_eq!(
            serde_json::to_value(&score).unwrap(),
            serde_json::to_value(&original).unwrap()
        );
    }

    #[test]
    fn display_beams_respect_authored_unbeamed_rest_grace_and_barlines() {
        use acorde_core::{BeamState, Duration, Note, Pitch, Step};
        let note = || Note::new(Pitch::new(Step::C, 4), Duration::Eighth);
        let mut score = score_with_measures(2);
        let mut authored = note();
        authored.beam = BeamState::Begin;
        let mut authored_end = note();
        authored_end.beam = BeamState::End;
        let mut no = note();
        no.explicit_unbeamed = true;
        let mut grace = note();
        grace.is_grace = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            authored,
            authored_end,
            no,
            note(),
            Note::rest(Duration::Eighth),
            note(),
            grace,
            note(),
        ];
        score.parts[0].staves[0].measures[1].voices[0] = vec![note(), note()];

        let layout = compute_layout_with_display_beams(&score, &LayoutConfig::default());
        let groups: Vec<_> = layout
            .beam_groups
            .iter()
            .map(|g| (g.measure, g.note_indices.clone()))
            .collect();
        assert_eq!(groups, vec![(0, vec![0, 1]), (1, vec![0, 1])]);
    }

    #[test]
    fn an_authored_beam_passes_over_a_rest_inside_it() {
        // Synthetic reduction of the v58 holdout finding (Rachmaninoff, Corelli
        // Variations, Var. 19): a beam over an eighth, a sixteenth rest, two
        // thirty-seconds and an eighth printed as five unbeamed flags, because
        // the rest, which carries no beam mark, ended the group.
        use acorde_core::{BeamState, Duration, Note, Pitch, Step};
        let note = |duration, beam| {
            let mut note = Note::new(Pitch::new(Step::C, 4), duration);
            note.beam = beam;
            note
        };
        let mut score = score_with_measures(1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            note(Duration::Eighth, BeamState::Begin),
            Note::rest(Duration::Sixteenth),
            note(Duration::ThirtySecond, BeamState::Continue),
            note(Duration::ThirtySecond, BeamState::Continue),
            note(Duration::Eighth, BeamState::End),
            Note::rest(Duration::Eighth),
            note(Duration::Eighth, BeamState::None),
        ];
        let layout = compute_layout(&score, &LayoutConfig::default());
        let groups: Vec<_> = layout
            .beam_groups
            .iter()
            .map(|g| g.note_indices.clone())
            .collect();
        assert_eq!(groups, vec![vec![0, 2, 3, 4]]);
    }

    #[test]
    fn display_beams_keep_pickup_and_tuplet_boundaries_separate() {
        use acorde_core::{Duration, Note, Pitch, Step, TupletBoundary, TupletInfo};
        let mut score = score_with_measures(2);
        let mut notes: Vec<_> = (0..6)
            .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Eighth))
            .collect();
        for note in &mut notes[..3] {
            note.tuplet = Some(TupletInfo {
                actual_notes: 3,
                normal_notes: 2,
            });
        }
        notes[0].tuplet_boundary = Some(TupletBoundary::Start);
        notes[2].tuplet_boundary = Some(TupletBoundary::Stop);
        // A short first measure is a pickup; its beam groups remain measure-local.
        score.parts[0].staves[0].measures[0].voices[0] = notes;
        score.parts[0].staves[0].measures[1].voices[0] = (0..2)
            .map(|_| Note::new(Pitch::new(Step::D, 4), Duration::Eighth))
            .collect();

        let layout = compute_layout_with_display_beams(&score, &LayoutConfig::default());
        assert_eq!(layout.beam_groups[0].note_indices, vec![0, 1, 2]);
        assert!(
            layout
                .beam_groups
                .iter()
                .any(|group| group.measure == 1 && group.note_indices == vec![0, 1])
        );
        assert!(
            layout
                .beam_groups
                .iter()
                .all(|g| !g.note_indices.contains(&2) || !g.note_indices.contains(&3))
        );
    }

    #[test]
    fn layout_exposes_source_voice_number_for_canonical_slot() {
        let mut score = score_with_measures(1);
        score.parts[0].staves[0].measures[0].source_voice_numbers[1] = Some(5);

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(
            result.source_voice_addresses,
            vec![SourceVoiceAddress {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 1,
                source_voice_number: 5,
            }]
        );
    }

    #[test]
    fn beam_groups_begin_end_collected() {
        use acorde_core::{BeamState, Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut n1 = Note::new(Pitch::new(Step::C, 4), Duration::Eighth);
        n1.beam = BeamState::Begin;
        let mut n2 = Note::new(Pitch::new(Step::D, 4), Duration::Eighth);
        n2.beam = BeamState::Continue;
        let mut n3 = Note::new(Pitch::new(Step::E, 4), Duration::Eighth);
        n3.beam = BeamState::End;
        score.parts[0].staves[0].measures[0].voices[0] = vec![n1, n2, n3];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.beam_groups.len(), 1);
        assert_eq!(result.beam_groups[0].note_indices, vec![0, 1, 2]);
        assert_eq!(result.beam_groups[0].part, 0);
        assert_eq!(result.beam_groups[0].measure, 0);
        assert_eq!(result.beam_groups[0].voice, 0);
    }

    #[test]
    fn beam_groups_beginend_is_standalone_group() {
        use acorde_core::{BeamState, Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut n = Note::new(Pitch::new(Step::C, 4), Duration::Eighth);
        n.beam = BeamState::BeginEnd;
        score.parts[0].staves[0].measures[0].voices[0] = vec![n];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.beam_groups.len(), 1);
        assert_eq!(result.beam_groups[0].note_indices, vec![0]);
    }

    #[test]
    fn tuplet_groups_empty_for_default_score() {
        let score = Score::default();
        let result = compute_layout(&score, &LayoutConfig::default());
        assert!(result.tuplet_groups.is_empty());
    }

    #[test]
    fn tuplet_groups_triplet_collected() {
        use acorde_core::{Duration, Note, Pitch, Step, TupletInfo};
        let ti = TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        };
        let mut score = score_with_measures(1);
        let notes: Vec<Note> = (0..3)
            .map(|i| {
                let step = [Step::C, Step::D, Step::E][i].clone();
                let mut n = Note::new(Pitch::new(step, 4), Duration::Quarter);
                n.tuplet = Some(ti.clone());
                n
            })
            .collect();
        score.parts[0].staves[0].measures[0].voices[0] = notes;

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.tuplet_groups.len(), 1);
        assert_eq!(result.tuplet_groups[0].note_indices, vec![0, 1, 2]);
        assert_eq!(result.tuplet_groups[0].actual_notes, 3);
        assert_eq!(result.tuplet_groups[0].normal_notes, 2);
        assert_eq!(result.tuplet_groups[0].part, 0);
        assert_eq!(result.tuplet_groups[0].measure, 0);
    }

    #[test]
    fn tuplet_groups_no_group_for_single_tuplet_note() {
        use acorde_core::{Duration, Note, Pitch, Step, TupletInfo};
        let mut score = score_with_measures(1);
        let mut n = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        n.tuplet = Some(TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        });
        score.parts[0].staves[0].measures[0].voices[0] = vec![n];

        let result = compute_layout(&score, &LayoutConfig::default());
        // Single-note tuplet: not enough to form a group (need >= 2)
        assert!(result.tuplet_groups.is_empty());
    }

    #[test]
    fn hairpin_span_resolved() {
        use acorde_core::{Duration, HairpinKind, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut n1 = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        n1.hairpin_start = Some(HairpinKind::Crescendo);
        let mut n2 = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
        n2.hairpin_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![n1, n2];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.spans.len(), 1);
        if let SpanMark::Hairpin { kind, start, end } = &result.spans[0] {
            assert_eq!(*kind, HairpinKind::Crescendo);
            assert_eq!(start.note, 0);
            assert_eq!(end.note, 1);
        } else {
            panic!("expected Hairpin span");
        }
    }

    #[test]
    fn slur_span_resolved() {
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut n1 = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        n1.slur_start = true;
        let mut n2 = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
        n2.slur_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![n1, n2];

        let result = compute_layout(&score, &LayoutConfig::default());
        let slur = result
            .spans
            .iter()
            .find(|s| matches!(s, SpanMark::Slur { .. }));
        assert!(slur.is_some(), "expected a Slur span");
        if let Some(SpanMark::Slur { start, end }) = slur {
            assert_eq!(start.note, 0);
            assert_eq!(end.note, 1);
        }
    }

    #[test]
    fn adjacent_legacy_slurs_share_an_endpoint_without_zero_length() {
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut notes = [Step::C, Step::D, Step::E, Step::F]
            .map(|step| Note::new(Pitch::new(step, 4), Duration::Quarter));
        notes[0].slur_start = true;
        notes[1].slur_end = true;
        notes[1].slur_start = true;
        notes[2].slur_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = notes.to_vec();
        let slurs = compute_layout(&score, &LayoutConfig::default())
            .spans
            .into_iter()
            .filter_map(|span| match span {
                SpanMark::Slur { start, end } => Some((start.note, end.note)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(slurs, vec![(0, 1), (1, 2)]);
    }

    #[test]
    fn nested_legacy_slurs_close_in_last_in_first_out_order() {
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut notes = [Step::C, Step::D, Step::E, Step::F]
            .map(|step| Note::new(Pitch::new(step, 4), Duration::Quarter));
        notes[0].slur_start = true;
        notes[1].slur_start = true;
        notes[2].slur_end = true;
        notes[3].slur_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = notes.to_vec();
        let slurs = compute_layout(&score, &LayoutConfig::default())
            .spans
            .into_iter()
            .filter_map(|span| match span {
                SpanMark::Slur { start, end } => Some((start.note, end.note)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(slurs, vec![(1, 2), (0, 3)]);
    }

    #[test]
    fn typed_slurs_keep_overlapping_pairs_without_legacy_duplicates() {
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut notes = [Step::C, Step::D, Step::E, Step::F]
            .map(|step| Note::new(Pitch::new(step, 4), Duration::Quarter));
        notes[0].slur_start = true;
        notes[1].slur_start = true;
        notes[2].slur_end = true;
        notes[3].slur_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = notes.to_vec();
        for (id, start, end) in [("outer", 0, 2), ("overlap", 1, 3)] {
            score.spanners.push(NotationSpanner::new(
                id,
                NotationSpannerKind::Slur,
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: start,
                },
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: end,
                },
            ));
        }
        let slurs = compute_layout(&score, &LayoutConfig::default())
            .spans
            .into_iter()
            .filter_map(|span| match span {
                SpanMark::Slur { start, end } => Some((start.note, end.note)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(slurs, vec![(0, 2), (1, 3)]);
    }

    #[test]
    fn typed_spanners_keep_stable_identity_in_layout_result() {
        use acorde_core::{Duration, NotationSpanner, NotationSpannerKind, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
            Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
        ];
        score.spanners.push({
            let mut value = NotationSpanner::new(
                "typed-slur-7".to_string(),
                NotationSpannerKind::Slur,
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 0,
                },
                NoteAddr {
                    part: 0,
                    staff: 0,
                    measure: 0,
                    voice: 0,
                    note: 1,
                },
            );
            value.number = Some(7);
            value.line_type = Some("dashed".to_string());
            value.placement = Some("above".to_string());
            value
        });

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.typed_spanners.len(), 1);
        assert_eq!(result.typed_spanners[0].id, "typed-slur-7");
        assert_eq!(result.typed_spanners[0].number, Some(7));
    }

    #[test]
    fn harmony_range_span_resolved_from_typed_end_address() {
        use acorde_core::{ChordSymbol, Duration, Note, NoteAddr, Pitch, Step};
        let mut score = score_with_measures(2);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
        score.parts[0].staves[0].measures[1].voices[0] =
            vec![Note::new(Pitch::new(Step::G, 4), Duration::Whole)];
        score.parts[0].staves[0].measures[0].voices[0][0].chord_symbol = Some({
            let mut value = ChordSymbol::default();
            value.root = "C".to_owned();
            value.kind = "major".to_owned();
            value.extender = true;
            value.range_end = Some(NoteAddr {
                part: 0,
                staff: 0,
                measure: 1,
                voice: 0,
                note: 0,
            });
            value
        });

        let result = compute_layout(&score, &LayoutConfig::default());
        assert!(matches!(
            result.spans.as_slice(),
            [SpanMark::Harmony { label, start, end }]
                if label == "C" && start.measure == 0 && end.measure == 1
        ));
    }

    // ── CourtesyAccidental ────────────────────────────────────────────────────

    #[test]
    fn courtesy_none_for_clean_score() {
        // Default score has no chromatic alterations — no courtesy accidentals.
        let score = Score::default();
        let result = compute_layout(&score, &LayoutConfig::default());
        assert!(result.courtesy_accidentals.is_empty());
    }

    #[test]
    fn courtesy_after_chromatic_alteration() {
        // Measure 0: F# (alter=1). Measure 1: F natural (alter=0).
        // The F in measure 1 should get a courtesy accidental.
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(2);

        let mut fsharp = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        fsharp.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[0].voices[0] = vec![fsharp];

        let fnat = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        // alter=0 is default; key signature is C major (fifths=0) so F natural has key_alter=0
        score.parts[0].staves[0].measures[1].voices[0] = vec![fnat];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.courtesy_accidentals.len(), 1);
        let ca = &result.courtesy_accidentals[0];
        assert_eq!(ca.measure, 1);
        assert_eq!(ca.alter, 0); // natural sign
    }

    #[test]
    fn courtesy_same_alteration_no_courtesy() {
        // Measure 0: F#. Measure 1: F# again.
        // The first F# needs a mandatory accidental, not an extra courtesy.
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(2);

        let mut fsharp1 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        fsharp1.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[0].voices[0] = vec![fsharp1];

        let mut fsharp2 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        fsharp2.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[1].voices[0] = vec![fsharp2];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert!(result.courtesy_accidentals.is_empty());
    }

    #[test]
    fn courtesy_tied_note_excluded() {
        // A note with tie_end=true should never get a courtesy accidental.
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(2);

        let mut fsharp = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        fsharp.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[0].voices[0] = vec![fsharp];

        let mut tied = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        tied.pitches[0].alter = 1;
        tied.tie_end = true;
        score.parts[0].staves[0].measures[1].voices[0] = vec![tied];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert!(result.courtesy_accidentals.is_empty());
    }

    #[test]
    fn courtesy_key_change_resets() {
        // Measure 0: F# (alter=1). Measure 1: key changes to G major (fifths=1, F# implied).
        // The key change clears prev_alters, so F in measure 1 won't get a courtesy.
        use acorde_core::{Duration, KeySignature, Note, Pitch, Step};
        let mut score = score_with_measures(2);

        let mut fsharp = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        fsharp.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[0].voices[0] = vec![fsharp];

        // Set key signature on measure 1 to G major (1 sharp = F#)
        score.parts[0].staves[0].measures[1].key_sig = Some(KeySignature {
            fifths: 1,
            mode: "major".to_string(),
        });
        // F# is now implied by the key — alter=1 == key_alter(1, F) → not in prev_alters
        let mut fsharp2 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        fsharp2.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[1].voices[0] = vec![fsharp2];

        let result = compute_layout(&score, &LayoutConfig::default());
        // key change clears prev_alters before phase 1 → no courtesy for measure 1
        assert!(result.courtesy_accidentals.is_empty());
    }

    // ── AccidentalMark ────────────────────────────────────────────────────────

    #[test]
    fn requested_accidentals_are_drawn_where_the_rules_imply_them() {
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut cautionary = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        cautionary.set_accidental_display(0, AccidentalDisplay::Cautionary);
        let mut sharp = Note::new(Pitch::with_alter(Step::F, 4, 1), Duration::Quarter);
        sharp.set_accidental_display(0, AccidentalDisplay::Parenthesized);
        let mut bracketed = Note::new(Pitch::new(Step::G, 4), Duration::Quarter);
        bracketed.set_accidental_display(0, AccidentalDisplay::Parenthesized);
        let plain = Note::new(Pitch::new(Step::A, 4), Duration::Quarter);
        score.parts[0].staves[0].measures[0].voices[0] = vec![cautionary, sharp, bracketed, plain];

        let result = compute_layout(&score, &LayoutConfig::default());
        let mandatory: Vec<usize> = result.accidentals.iter().map(|a| a.note_index).collect();
        let courtesy: Vec<usize> = result
            .courtesy_accidentals
            .iter()
            .map(|a| a.note_index)
            .collect();
        // The cautionary natural is drawn plain; the sharp and the natural asked for in
        // parentheses are drawn as courtesy marks, and the sharp is not drawn twice.
        assert_eq!(mandatory, vec![0]);
        assert_eq!(courtesy, vec![1, 2]);
    }

    #[test]
    fn accidental_none_for_clean_score() {
        let score = Score::default();
        let result = compute_layout(&score, &LayoutConfig::default());
        assert!(result.accidentals.is_empty());
    }

    #[test]
    fn accidental_first_chromatic_note_in_measure() {
        // C major, single F# in measure 0 → one mandatory accidental (sharp).
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut fsharp = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        fsharp.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[0].voices[0] = vec![fsharp];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.accidentals.len(), 1);
        assert_eq!(result.accidentals[0].alter, 1);
        assert_eq!(result.accidentals[0].measure, 0);
    }

    #[test]
    fn accidental_repeat_same_alter_in_measure_not_marked_again() {
        // Two F#s in the same measure: only the first needs an accidental.
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut f1 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        f1.pitches[0].alter = 1;
        let mut f2 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        f2.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[0].voices[0] = vec![f1, f2];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.accidentals.len(), 1);
    }

    #[test]
    fn accidental_reverts_to_natural_within_same_measure() {
        // F# then F natural, same measure: the natural needs its own mark too.
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut f1 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        f1.pitches[0].alter = 1;
        let f2 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter); // alter=0
        score.parts[0].staves[0].measures[0].voices[0] = vec![f1, f2];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.accidentals.len(), 2);
        assert_eq!(result.accidentals[0].alter, 1);
        assert_eq!(result.accidentals[1].alter, 0);
    }

    #[test]
    fn accidental_does_not_carry_across_barline() {
        // F# in measure 0; measure 1's F# needs its own mark (accidentals reset per measure).
        // This is the case that would otherwise double up with a CourtesyAccidental —
        // callers must prefer `accidentals` over `courtesy_accidentals` when both exist.
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(2);
        let mut f1 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        f1.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[0].voices[0] = vec![f1];
        let mut f2 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        f2.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[1].voices[0] = vec![f2];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.accidentals.len(), 2);
        assert!(result.accidentals.iter().any(|a| a.measure == 1));
        assert!(result.courtesy_accidentals.is_empty());
    }

    #[test]
    fn accidental_tied_note_excluded() {
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut tied = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        tied.pitches[0].alter = 1;
        tied.tie_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![tied];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert!(result.accidentals.is_empty());
    }

    #[test]
    fn accidental_shared_across_voices_on_same_staff() {
        // Voice 0 introduces F#; voice 1's F# later in the same measure shares the context.
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut f_v0 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        f_v0.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[0].voices[0] = vec![f_v0];
        let mut f_v1 = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        f_v1.pitches[0].alter = 1;
        score.parts[0].staves[0].measures[0].voices[1] = vec![f_v1];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.accidentals.len(), 1);
    }

    #[test]
    fn accidental_double_sharp_marked() {
        use acorde_core::{Duration, Note, Pitch, Step};
        let mut score = score_with_measures(1);
        let mut n = Note::new(Pitch::new(Step::F, 4), Duration::Quarter);
        n.pitches[0].alter = 2;
        score.parts[0].staves[0].measures[0].voices[0] = vec![n];

        let result = compute_layout(&score, &LayoutConfig::default());
        assert_eq!(result.accidentals.len(), 1);
        assert_eq!(result.accidentals[0].alter, 2);
    }
}
