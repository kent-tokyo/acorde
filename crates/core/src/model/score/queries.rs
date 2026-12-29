use super::*;

/// Sounding octave displacement for notes covered by staff-wide ottava lines.
///
/// Start and end flags are paired in their originating voice, but the resulting
/// interval applies to every voice on the staff. End notes are included.
pub fn staff_ottava_octave_shifts(
    staff: &Staff,
    default_time: &TimeSignature,
) -> std::collections::HashMap<(usize, usize, usize), i8> {
    // Most staves have no ottava; avoid allocating and sorting every note in those scores.
    if !staff
        .measures
        .iter()
        .flat_map(|m| &m.voices)
        .flatten()
        .any(|n| n.ottava_start.is_some())
    {
        return std::collections::HashMap::new();
    }
    // Events sort by time, then end, start, and note, respectively.
    type OttavaEvent = (f64, u8, i8, (usize, usize, usize));
    let mut events: Vec<OttavaEvent> = Vec::new();
    for voice in 0..4 {
        let mut measure_start = 0.0;
        let mut active = None;
        for (measure_index, measure) in staff.measures.iter().enumerate() {
            let mut position = measure_start;
            for (note_index, note) in measure.voices[voice].iter().enumerate() {
                let key = (measure_index, voice, note_index);
                if let Some(kind) = note.ottava_start {
                    if let Some(previous) = active.take() {
                        events.push((position, 0, previous, key));
                    }
                    let shift = match kind {
                        OttavaKind::Va8 => 1,
                        OttavaKind::Vb8 => -1,
                        OttavaKind::Ma15 => 2,
                        OttavaKind::Mb15 => -2,
                    };
                    events.push((position, 1, shift, key));
                    active = Some(shift);
                }
                events.push((position, 2, 0, key));
                let duration = note.beats();
                if note.ottava_end
                    && let Some(shift) = active.take()
                {
                    events.push((position + duration.max(1e-9), 0, shift, key));
                }
                position += duration;
            }
            measure_start += staff.measure_beats(measure_index, default_time);
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    // MuseScore keeps one staff pitch-offset state. A later start replaces the
    // previous value, and an end resets it instead of reviving an older line.
    // Equal-time starts retain the original voice order (the last wins).
    let mut current = 0_i8;
    let mut result = std::collections::HashMap::new();
    for (_, kind, shift, key) in events {
        match kind {
            0 => current = 0,
            1 => current = shift,
            _ if current != 0 => {
                result.insert(key, current);
            }
            _ => {}
        }
    }
    result
}

/// Beats a voice occupies in a measure lasting `measure_beats`. A voice holding only one plain
/// whole rest is a measure rest and lasts exactly the measure in any time signature (as in
/// MusicXML and MuseScore); otherwise the voice lasts the sum of its notes.
pub fn voice_duration_beats(voice: &[Note], measure_beats: f64) -> f64 {
    match voice {
        [only] if only.is_plain_whole_rest() => measure_beats,
        _ => voice.iter().map(Note::beats).sum(),
    }
}

/// Respell all pitches in the score to prefer flats or sharps.
///
/// Applies [`Pitch::respell`] to every note in every part, staff, measure, and voice.
pub fn respell_score(score: &mut Score, prefer_flat: bool) {
    for part in &mut score.parts {
        for staff in &mut part.staves {
            for measure in &mut staff.measures {
                for voice in &mut measure.voices {
                    for note in voice.iter_mut() {
                        for pitch in &mut note.pitches {
                            *pitch = pitch.respell(prefer_flat);
                        }
                    }
                }
            }
        }
    }
}

/// Spelling policy for [`respell_staff_region`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RespellPolicy {
    /// Spell black-key pitches with flats.
    Flat,
    /// Spell black-key pitches with sharps.
    Sharp,
    /// Follow the key signature in effect at each measure: flat keys use flats, others sharps.
    Key,
}

/// Respell the pitched notes of one staff in the measure range `start_measure..end_measure`
/// (end exclusive), the selection form of [`respell_score`].
///
/// With [`RespellPolicy::Key`], each measure uses its own key change, then the part's first-staff
/// key change, then the score key. Rests and unpitched notes are left unchanged, because an
/// unpitched note's pitch is its staff position. Sounding pitch and microtones never change.
///
/// A tie never joins two spellings: a tied chain takes the spelling of its first note inside the
/// range, including chain members before or after the range. Returns the inclusive measure span
/// that changed, which is wider than the range when a tie crosses its boundary.
pub fn respell_staff_region(
    score: &mut Score,
    part_index: usize,
    staff_index: usize,
    start_measure: usize,
    end_measure: usize,
    policy: RespellPolicy,
) -> Result<(usize, usize), Error> {
    let score_key_flat = score.settings.key_signature.fifths < 0;
    let part = score
        .parts
        .get_mut(part_index)
        .ok_or(Error::PartNotFound(part_index))?;
    let staff_count = part.staves.len();
    if staff_index >= staff_count {
        return Err(Error::StaffNotFound(staff_index));
    }
    let measure_count = part.staves[staff_index].measures.len();
    if start_measure >= end_measure || end_measure > measure_count {
        return Err(Error::InvalidCommand(format!(
            "invalid measure range {start_measure}..{end_measure}"
        )));
    }
    let mut prefer_flat = Vec::with_capacity(end_measure);
    let mut running_flat = score_key_flat;
    for index in 0..end_measure {
        let key = part.staves[staff_index].measures[index]
            .key_sig
            .as_ref()
            .or_else(|| {
                part.staves[0]
                    .measures
                    .get(index)
                    .and_then(|measure| measure.key_sig.as_ref())
            });
        if let Some(key) = key {
            running_flat = key.fifths < 0;
        }
        prefer_flat.push(match policy {
            RespellPolicy::Flat => true,
            RespellPolicy::Sharp => false,
            RespellPolicy::Key => running_flat,
        });
    }

    let measures = &mut part.staves[staff_index].measures;
    for (index, measure) in measures
        .iter_mut()
        .enumerate()
        .take(end_measure)
        .skip(start_measure)
    {
        for voice in &mut measure.voices {
            for note in voice
                .iter_mut()
                .filter(|note| !note.is_rest && !note.is_unpitched)
            {
                for pitch in &mut note.pitches {
                    *pitch = pitch.respell(prefer_flat[index]);
                }
            }
        }
    }

    let mut changed = (start_measure, end_measure - 1);
    for voice in 0..4 {
        for measure in start_measure..end_measure {
            for note in 0..measures[measure].voices[voice].len() {
                if measures[measure].voices[voice][note].tie_start {
                    let last = propagate_tied_spelling(measures, voice, (measure, note), true);
                    changed.1 = changed.1.max(last);
                }
            }
        }
        if !measures[start_measure].voices[voice].is_empty() {
            let first = propagate_tied_spelling(measures, voice, (start_measure, 0), false);
            changed.0 = changed.0.min(first);
        }
    }
    Ok(changed)
}

/// Copy one note's spelling along its tie chain (forward through `tie_start`, or backward through
/// `tie_end`), matching chord members by sounding pitch. Returns the last measure reached.
pub(super) fn propagate_tied_spelling(
    measures: &mut [Measure],
    voice: usize,
    from: (usize, usize),
    forward: bool,
) -> usize {
    let mut current = from;
    loop {
        let note = &measures[current.0].voices[voice][current.1];
        if !(if forward {
            note.tie_start
        } else {
            note.tie_end
        }) {
            return current.0;
        }
        let neighbor = if forward {
            if current.1 + 1 < measures[current.0].voices[voice].len() {
                Some((current.0, current.1 + 1))
            } else {
                measures
                    .get(current.0 + 1)
                    .filter(|measure| !measure.voices[voice].is_empty())
                    .map(|_| (current.0 + 1, 0))
            }
        } else if current.1 > 0 {
            Some((current.0, current.1 - 1))
        } else {
            current.0.checked_sub(1).and_then(|previous| {
                measures[previous].voices[voice]
                    .len()
                    .checked_sub(1)
                    .map(|last| (previous, last))
            })
        };
        let Some(next) = neighbor else {
            return current.0;
        };
        let next_note = &measures[next.0].voices[voice][next.1];
        if !(if forward {
            next_note.tie_end
        } else {
            next_note.tie_start
        }) {
            return current.0;
        }
        let source = measures[current.0].voices[voice][current.1].pitches.clone();
        for pitch in &mut measures[next.0].voices[voice][next.1].pitches {
            if let Some(spelled) = source.iter().find(|candidate| {
                candidate.to_midi() == pitch.to_midi()
                    && candidate.microtone_cents == pitch.microtone_cents
            }) {
                *pitch = spelled.clone();
            }
        }
        current = next;
    }
}

/// Respell all pitches to match the score's key signature spelling convention.
///
/// Flat-key signatures (fifths < 0) use flat spellings; sharp-key and C major use sharps.
pub fn respell_score_to_key(score: &mut Score) {
    let prefer_flat = score.settings.key_signature.fifths < 0;
    respell_score(score, prefer_flat);
}

/// Compute total playback duration in seconds.
///
/// Uses `measure_sequence` for correct repeat handling. Lighter than generating
/// full playback events — suitable for progress bars and UI display. Includes
/// the default score-wide fermata holds.
pub fn score_duration_secs(score: &Score) -> f64 {
    if score.settings.tempo_bpm == 0 {
        return 0.0;
    }
    let seq = measure_sequence(score);
    let mut total_secs = 0.0f64;
    let mut current_bpm = score.settings.tempo_bpm as f64;
    if let Some(staff) = score.parts.first().and_then(|p| p.staves.first()) {
        for &idx in &seq {
            if let Some(m) = staff.measures.get(idx) {
                if let Some(b) = m.tempo {
                    current_bpm = b as f64;
                }
                if current_bpm == 0.0 {
                    continue;
                }
                let beats = voice_duration_beats(
                    &m.voices[0],
                    staff.measure_beats(idx, &score.settings.time_signature),
                );
                let (secs, next_bpm) =
                    super::super::playback::measure_duration_secs(m, current_bpm, beats);
                total_secs += secs;
                current_bpm = next_bpm;
            }
        }
    }
    total_secs + super::super::playback::fermata_total_secs(score, None)
}

/// Compute playback duration in seconds for a specific measure range (inclusive).
///
/// `region` is `(start_measure, end_measure)`, both 0-based. Measures outside the range
/// are excluded. Uses `measure_sequence` for correct repeat handling and includes
/// the default score-wide fermata holds.
pub fn score_duration_secs_region(score: &Score, region: (usize, usize)) -> f64 {
    if score.settings.tempo_bpm == 0 {
        return 0.0;
    }
    let seq: Vec<usize> = measure_sequence(score)
        .into_iter()
        .filter(|&idx| idx >= region.0 && idx <= region.1)
        .collect();
    let mut total_secs = 0.0f64;
    let mut current_bpm = score.settings.tempo_bpm as f64;
    if let Some(staff) = score.parts.first().and_then(|p| p.staves.first()) {
        for &idx in &seq {
            if let Some(m) = staff.measures.get(idx) {
                if let Some(b) = m.tempo {
                    current_bpm = b as f64;
                }
                if current_bpm == 0.0 {
                    continue;
                }
                let beats = voice_duration_beats(
                    &m.voices[0],
                    staff.measure_beats(idx, &score.settings.time_signature),
                );
                let (secs, next_bpm) =
                    super::super::playback::measure_duration_secs(m, current_bpm, beats);
                total_secs += secs;
                current_bpm = next_bpm;
            }
        }
    }
    total_secs + super::super::playback::fermata_total_secs(score, Some(region))
}

/// Return the number of beats available in a voice before it is full.
///
/// Uses [`Note::beats`] which correctly handles tuplet scaling.
/// Returns `Ok(0.0)` when the voice is already full or over-full.
pub fn measure_beats_remaining(
    score: &Score,
    part_index: usize,
    staff_index: usize,
    measure_index: usize,
    voice_index: usize,
) -> Result<f64, Error> {
    let part = score
        .parts
        .get(part_index)
        .ok_or(Error::PartNotFound(part_index))?;
    let staff = part
        .staves
        .get(staff_index)
        .ok_or(Error::StaffNotFound(staff_index))?;
    let measure = staff
        .measures
        .get(measure_index)
        .ok_or(Error::MeasureNotFound(measure_index))?;
    let voice = measure
        .voices
        .get(voice_index)
        .ok_or(Error::VoiceOutOfRange(voice_index))?;
    let capacity = staff.measure_beats(measure_index, &score.settings.time_signature);
    Ok((capacity - voice_duration_beats(voice, capacity)).max(0.0))
}

/// Suggest whether the stem should point up for the given pitches and clef.
///
/// Conventional rule: if the average MIDI pitch of the chord is below the staff
/// middle line, the stem points up; at or above, it points down.
/// For empty pitch lists (rests), returns `true` by convention.
pub fn suggested_stem_up(pitches: &[Pitch], clef: &Clef) -> bool {
    if pitches.is_empty() {
        return true;
    }
    let avg = pitches.iter().map(|p| p.to_midi() as f64).sum::<f64>() / pitches.len() as f64;
    avg < clef.middle_line_midi() as f64
}

pub(super) fn beam_beat_size(ts: &TimeSignature) -> f64 {
    if ts.numerator.is_multiple_of(3) && ts.numerator >= 6 && ts.denominator >= 8 {
        3.0 * 4.0 / ts.denominator as f64
    } else {
        4.0 / ts.denominator as f64
    }
}

/// Compute recommended [`BeamState`] values for a voice's notes.
///
/// Groups beamable notes (eighth or shorter, non-rest) within beat boundaries.
/// Returns a `Vec` the same length as `notes`.
pub fn compute_beams(notes: &[Note], time_sig: &TimeSignature) -> Vec<BeamState> {
    let beat_size = beam_beat_size(time_sig);
    let n = notes.len();
    let mut result = vec![BeamState::None; n];

    let is_beamable = |note: &Note| -> bool {
        !note.is_rest
            && matches!(
                note.duration,
                Duration::Eighth
                    | Duration::Sixteenth
                    | Duration::ThirtySecond
                    | Duration::SixtyFourth
                    | Duration::HundredTwentyEighth
            )
    };

    // Compute beat start positions
    let mut starts = Vec::with_capacity(n);
    let mut pos = 0.0f64;
    for note in notes {
        starts.push(pos);
        pos += note.beats();
    }

    // A tuplet can end exactly on a beat while the accumulated f64 start is a
    // few ulps below it (15 copies of 1/15, for example). Snap only starts
    // within a much smaller interval than any supported note value.
    let group_id = |i: usize| -> i64 {
        let beat = starts[i] / beat_size;
        let nearest = beat.round();
        if (beat - nearest).abs() <= 1e-9 {
            nearest as i64
        } else {
            beat.floor() as i64
        }
    };

    let mut i = 0;
    while i < n {
        if !is_beamable(&notes[i]) {
            i += 1;
            continue;
        }
        let g = group_id(i);
        // Find the run of beamable notes in the same beat group
        let mut j = i;
        while j < n && is_beamable(&notes[j]) && group_id(j) == g {
            j += 1;
        }
        let run = j - i;
        if run == 1 {
            result[i] = BeamState::None;
        } else {
            result[i] = BeamState::Begin;
            result[i + 1..j - 1].fill(BeamState::Continue);
            result[j - 1] = BeamState::End;
        }
        i = j;
    }
    result
}

/// Meter-aware beam groups for the unmarked notes of one voice.
///
/// This is the grouping the layout engine and the SVG renderer use for
/// `auto_beam_unmarked`: [`compute_beams`] picks beat-based runs, and each run is then
/// split at notes that carry an authored beam state, notes marked
/// [`Note::explicit_unbeamed`], grace, cue and hidden notes, and tuplet boundaries.
/// Rests and notes longer than an eighth end a group. Only groups of two or more notes
/// are returned; each group lists note indices in ascending order.
pub fn auto_beam_groups(notes: &[Note], time_sig: &TimeSignature) -> Vec<Vec<usize>> {
    let recommended = compute_beams(notes, time_sig);
    let mut groups = Vec::new();
    let mut candidate: Vec<usize> = Vec::new();
    let flush = |candidate: &mut Vec<usize>, groups: &mut Vec<Vec<usize>>| {
        if candidate.len() >= 2 {
            groups.push(std::mem::take(candidate));
        } else {
            candidate.clear();
        }
    };
    for (index, (note, suggested)) in notes.iter().zip(&recommended).enumerate() {
        if matches!(suggested, BeamState::Begin | BeamState::None)
            || matches!(
                note.tuplet_boundary,
                Some(TupletBoundary::Start | TupletBoundary::StartStop)
            )
        {
            flush(&mut candidate, &mut groups);
        }
        if *suggested != BeamState::None
            && note.beam == BeamState::None
            && !note.explicit_unbeamed
            && !note.is_grace
            && !note.is_cue
            && !note.hidden
        {
            candidate.push(index);
        } else {
            flush(&mut candidate, &mut groups);
        }
        if *suggested == BeamState::End
            || matches!(
                note.tuplet_boundary,
                Some(TupletBoundary::Stop | TupletBoundary::StartStop)
            )
        {
            flush(&mut candidate, &mut groups);
        }
    }
    flush(&mut candidate, &mut groups);
    groups
}

impl Score {
    /// Write meter-aware beam states into every voice that has no authored beams.
    ///
    /// Intended for newly composed notes in an editor: after this call the beams are part
    /// of the score, so SVG rendering (with or without `auto_beam_unmarked`) and plain
    /// MusicXML export show the same groups. A voice is left untouched when any of its
    /// notes already has a beam state other than [`BeamState::None`], so partially authored
    /// or imported groupings are never overwritten. Within an unmarked voice the groups
    /// are those of [`auto_beam_groups`]; notes marked [`Note::explicit_unbeamed`] stay
    /// flagged. The meter is the measure's time signature change, if any, carried forward
    /// per staff from [`ScoreSettings::time_signature`].
    ///
    /// Returns the number of beam groups written.
    pub fn apply_auto_beams(&mut self) -> usize {
        self.write_auto_beams(false)
    }

    /// [`Score::apply_auto_beams`] for scores that author only some of their beams, as an
    /// imported file that records only exceptions to automatic beaming does.
    ///
    /// Every unmarked note is grouped, also in a voice that already has beam states. Authored
    /// states and notes marked [`Note::explicit_unbeamed`] are kept, and a new group never
    /// joins across them.
    ///
    /// Returns the number of beam groups written.
    pub fn apply_auto_beams_to_unmarked(&mut self) -> usize {
        self.write_auto_beams(true)
    }

    fn write_auto_beams(&mut self, fill_marked_voices: bool) -> usize {
        let mut written = 0;
        let default_meter = self.settings.time_signature.clone();
        for part in &mut self.parts {
            for staff in &mut part.staves {
                let mut meter = default_meter.clone();
                for measure in &mut staff.measures {
                    if let Some(change) = &measure.time_sig {
                        meter = change.clone();
                    }
                    for voice in &mut measure.voices {
                        if !fill_marked_voices
                            && voice.iter().any(|note| note.beam != BeamState::None)
                        {
                            continue;
                        }
                        for group in auto_beam_groups(voice, &meter) {
                            let last = group.len() - 1;
                            for (position, index) in group.into_iter().enumerate() {
                                voice[index].secondary_beams.clear();
                                voice[index].beam = match position {
                                    0 => BeamState::Begin,
                                    p if p == last => BeamState::End,
                                    _ => BeamState::Continue,
                                };
                            }
                            written += 1;
                        }
                    }
                }
            }
        }
        written
    }
}

pub(super) fn note_content_eq(a: &Note, b: &Note) -> bool {
    a.is_rest == b.is_rest
        && a.is_unpitched == b.is_unpitched
        && a.instrument_id == b.instrument_id
        && a.offset_x == b.offset_x
        && a.offset_y == b.offset_y
        && a.relative_x == b.relative_x
        && a.relative_y == b.relative_y
        && a.pitches == b.pitches
        && a.duration == b.duration
        && a.dot_count == b.dot_count
        && a.tie_start == b.tie_start
        && a.tie_end == b.tie_end
        && a.pitch_incoming_partial_ties == b.pitch_incoming_partial_ties
        && a.pitch_tie_sources == b.pitch_tie_sources
        && a.beam == b.beam
        && a.secondary_beams == b.secondary_beams
        && a.explicit_unbeamed == b.explicit_unbeamed
        && a.articulations == b.articulations
        && a.hidden_articulations == b.hidden_articulations
        && a.dynamic == b.dynamic
        && a.dynamic_above == b.dynamic_above
        && a.stem_up == b.stem_up
        && a.hairpin_start == b.hairpin_start
        && a.hairpin_above == b.hairpin_above
        && a.hairpin_end == b.hairpin_end
        && a.tuplet == b.tuplet
        && a.tuplet_display == b.tuplet_display
        && a.chord_symbol == b.chord_symbol
        && a.additional_chord_symbols == b.additional_chord_symbols
        && a.pitch_note_heads == b.pitch_note_heads
        && a.extra_notations == b.extra_notations
        && a.is_grace == b.is_grace
        && a.grace_slash == b.grace_slash
        && a.ottava_start == b.ottava_start
        && a.ottava_end == b.ottava_end
        && a.lyric == b.lyric
        && a.additional_lyrics == b.additional_lyrics
        && a.pedal_start == b.pedal_start
        && a.pedal_end == b.pedal_end
        && a.slur_start == b.slur_start
        && a.slur_end == b.slur_end
        && a.arpeggiate == b.arpeggiate
        && a.arpeggio_number == b.arpeggio_number
        && a.arpeggio_undirected == b.arpeggio_undirected
        && a.pitch_arpeggios == b.pitch_arpeggios
        && a.tab_position == b.tab_position
        && a.tab_positions == b.tab_positions
        && a.guitar_technique == b.guitar_technique
        && a.guitar_bend_alter_cents == b.guitar_bend_alter_cents
        && a.guitar_bend_curve == b.guitar_bend_curve
}

pub(super) fn per_pitch_flag(
    flags: &[bool],
    pitch_count: usize,
    index: usize,
    chord: bool,
) -> bool {
    if flags.len() == pitch_count {
        flags.get(index).copied().unwrap_or(chord)
    } else {
        chord
    }
}
