use super::*;

// Expand measured tremolo before score-wide fermata holds, using the same tempo clock as
// the rest of playback. A tremolo mark adds strokes to any flags already on the note.
pub(super) fn realize_single_tremolos(
    score: &Score,
    options: &PlaybackOptions,
    events: Vec<PlaybackEvent>,
) -> Vec<PlaybackEvent> {
    let mut realized = Vec::with_capacity(events.len());
    let mut clock = None;
    for event in events {
        let strokes = event.articulations.iter().find_map(|mark| match mark {
            Articulation::Tremolo(n @ 1..=8) => Some(*n),
            _ => None,
        });
        let note = event.source.as_ref().and_then(|source| {
            score
                .parts
                .get(source.part)
                .and_then(|part| part.staves.get(source.staff))
                .and_then(|staff| staff.measures.get(source.measure))
                .and_then(|measure| measure.voices.get(source.voice))
                .and_then(|voice| voice.get(source.note))
        });
        let (Some(strokes), Some(note)) = (strokes, note) else {
            realized.push(event);
            continue;
        };
        if note.tremolo_pair.is_some() {
            realized.push(event);
            continue;
        }
        let tuplet_scale = note.tuplet.as_ref().map_or(1.0, |tuplet| {
            f64::from(tuplet.normal_notes) / f64::from(tuplet.actual_notes.max(1))
        });
        let attack_beats =
            note.duration.beats(0).min(1.0) * tuplet_scale / f64::from(1_u32 << strokes);
        if !attack_beats.is_finite() || attack_beats <= 0.0 {
            realized.push(event);
            continue;
        }
        if !event.duration_beats.is_finite() || event.duration_beats <= 0.0 {
            realized.push(event);
            continue;
        }
        let count = (event.duration_beats / attack_beats - 1e-9).ceil() as usize;
        // Bound expansion of malformed or exceptionally long tied values.
        if count <= 1 || count > 65_536 {
            realized.push(event);
            continue;
        }
        let timeline = clock.get_or_insert_with(|| playback_measure_clock(score, options));
        for ordinal in 0..count {
            let start = event.time_beats + ordinal as f64 * attack_beats;
            let end = (start + attack_beats).min(event.time_beats + event.duration_beats);
            let mut attack = event.clone();
            attack.time_beats = start;
            attack.duration_beats = end - start;
            let start_secs = playback_secs_at_beat(timeline, start);
            let end_secs = playback_secs_at_beat(timeline, end);
            if let (Some(start_secs), Some(end_secs)) = (start_secs, end_secs) {
                attack.time_secs = start_secs;
                attack.duration_secs = end_secs - start_secs;
            } else {
                attack.time_secs +=
                    event.duration_secs * (start - event.time_beats) / event.duration_beats;
                attack.duration_secs =
                    event.duration_secs * attack.duration_beats / event.duration_beats;
            }
            attack
                .articulations
                .retain(|mark| !matches!(mark, Articulation::Tremolo(_)));
            if ordinal > 0 {
                attack.pedal = false;
                attack.chord_symbol = None;
            }
            if ordinal + 1 < count {
                attack.post_note_pause_beats = 0.0;
            }
            realized.push(attack);
        }
    }
    realized
}

pub(super) const ORNAMENT_ATTACK_COUNT: usize = 4;
pub(super) const ARPEGGIO_MAX_SPREAD_BEATS: f64 = 0.18;

pub(super) fn apply_realization_profile(
    score: &Score,
    mut events: Vec<PlaybackEvent>,
    options: &PlaybackOptions,
) -> Vec<PlaybackEvent> {
    let profile = options.realization_profile;
    if profile == PlaybackRealizationProfile::Authored {
        return events;
    }

    let mut chord_groups: BTreeMap<(String, u64), Vec<usize>> = BTreeMap::new();
    for (index, event) in events.iter().enumerate() {
        if !event.is_metronome
            && let Some(address) = &event.address
        {
            chord_groups
                .entry((address.clone(), event.time_beats.to_bits()))
                .or_default()
                .push(index);
        }
    }
    for indices in chord_groups.into_values() {
        let Some(source) = events[indices[0]].source.as_ref() else {
            continue;
        };
        let Some(direction) = score
            .parts
            .get(source.part)
            .and_then(|part| part.staves.get(source.staff))
            .and_then(|staff| staff.measures.get(source.measure))
            .and_then(|measure| measure.voices.get(source.voice))
            .and_then(|voice| voice.get(source.note))
            .and_then(|note| note.arpeggiate)
        else {
            continue;
        };
        if indices.len() < 2 {
            continue;
        }
        let mut ordered = indices;
        ordered.sort_by_key(|&index| events[index].pitch_midi_cents);
        if !direction {
            ordered.reverse();
        }
        let max_spread = events[ordered[0]]
            .duration_beats
            .max(0.0)
            .mul_add(0.5, 0.0)
            .min(ARPEGGIO_MAX_SPREAD_BEATS);
        let step = max_spread / (ordered.len() - 1) as f64;
        for (ordinal, index) in ordered.into_iter().enumerate() {
            shift_event_time(&mut events[index], step * ordinal as f64);
        }
    }

    if profile == PlaybackRealizationProfile::OrnamentArpeggioV2 {
        let events = realize_guitar_techniques(score, events);
        return realize_diatonic_ornaments(score, events, options.trill_unit.as_ref());
    }
    let mut realized = Vec::with_capacity(events.len());
    for event in events {
        let offsets = ornament_offsets(&event.articulations);
        if offsets.is_empty()
            || event.is_metronome
            || event.duration_beats <= 0.0
            || event
                .articulations
                .iter()
                .filter(|mark| is_playback_ornament(mark))
                .count()
                != 1
        {
            realized.push(event);
            continue;
        }
        let attack_beats = event.duration_beats / ORNAMENT_ATTACK_COUNT as f64;
        let attack_secs = event.duration_secs / ORNAMENT_ATTACK_COUNT as f64;
        for (ordinal, semitones) in offsets.into_iter().enumerate() {
            let mut attack = event.clone();
            let displacement = i32::from(semitones) * 100;
            attack.pitch_midi_cents = (attack.pitch_midi_cents + displacement).clamp(0, 12_700);
            attack.pitch_midi =
                ((i32::from(attack.pitch_midi) + i32::from(semitones)).clamp(0, 127)) as u8;
            attack.time_beats += attack_beats * ordinal as f64;
            attack.time_secs += attack_secs * ordinal as f64;
            attack.duration_beats = attack_beats;
            attack.duration_secs = attack_secs;
            // The selected ornament is already represented by these attacks.
            // Keep unrelated articulations, so a renderer can still apply them.
            attack
                .articulations
                .retain(|mark| !is_playback_ornament(mark));
            if ordinal > 0 {
                attack.chord_symbol = None;
            }
            realized.push(attack);
        }
    }
    realized
}

pub(super) fn source_note<'a>(score: &'a Score, source: &NoteAddr) -> Option<&'a Note> {
    score
        .parts
        .get(source.part)?
        .staves
        .get(source.staff)?
        .measures
        .get(source.measure)?
        .voices
        .get(source.voice)?
        .get(source.note)
}

/// Index of the chord member an event sounds, by its rank among the events of one attack.
pub(super) fn chord_member(note: &Note, rank: usize) -> usize {
    let mut order: Vec<usize> = (0..note.pitches.len()).collect();
    order.sort_by_key(|&index| note.pitches[index].to_midi_cents());
    order.get(rank).copied().unwrap_or(0)
}

/// Semitones a natural harmonic at `fret` sounds above the open string.
pub(super) fn natural_harmonic_semitones(fret: u8) -> Option<i32> {
    match fret {
        12 => Some(12),
        7 | 19 => Some(19),
        5 | 24 => Some(24),
        4 | 9 | 16 => Some(28),
        3 => Some(31),
        _ => None,
    }
}

pub(super) fn realize_guitar_techniques(
    score: &Score,
    mut events: Vec<PlaybackEvent>,
) -> Vec<PlaybackEvent> {
    // Events of each attack, ranked by pitch, so a chord member finds its tab position.
    let mut attacks: BTreeMap<(String, u64), Vec<usize>> = BTreeMap::new();
    for (index, event) in events.iter().enumerate() {
        if let Some(address) = event.address.as_ref().filter(|_| !event.is_metronome) {
            attacks
                .entry((address.clone(), event.time_beats.to_bits()))
                .or_default()
                .push(index);
        }
    }
    let mut member = vec![0usize; events.len()];
    for indices in attacks.values_mut() {
        indices.sort_by_key(|&index| events[index].pitch_midi_cents);
        for (rank, &index) in indices.iter().enumerate() {
            member[index] = rank;
        }
    }
    // Attacks of each voice in time order, for let ring and legato targets.
    let mut voices: BTreeMap<(usize, usize, usize), Vec<usize>> = BTreeMap::new();
    for (index, event) in events.iter().enumerate() {
        if let Some(source) = event.source.as_ref().filter(|_| !event.is_metronome) {
            voices
                .entry((source.part, source.staff, source.voice))
                .or_default()
                .push(index);
        }
    }
    for indices in voices.values_mut() {
        indices.sort_by(|&a, &b| events[a].time_secs.total_cmp(&events[b].time_secs));
    }
    let string_of = |events: &[PlaybackEvent], index: usize| -> Option<u8> {
        let note = source_note(score, events[index].source.as_ref()?)?;
        let position = chord_member(note, member[index]);
        note.tab_positions
            .get(position)
            .or(note.tab_position.as_ref().filter(|_| position == 0))
            .map(|tab| tab.string)
    };

    let mut legato_targets: BTreeSet<usize> = BTreeSet::new();
    let mut let_ring: Vec<(usize, f64)> = Vec::new();
    for indices in voices.values() {
        for (position, &index) in indices.iter().enumerate() {
            let Some(note) = events[index]
                .source
                .as_ref()
                .and_then(|source| source_note(score, source))
            else {
                continue;
            };
            let start = events[index].time_secs;
            if matches!(
                note.guitar_technique,
                Some(GuitarTechnique::HammerOn | GuitarTechnique::PullOff)
            ) && let Some(&next_start) = indices[position + 1..]
                .iter()
                .map(|&next| events[next].time_secs)
                .find(|time| *time > start + 1e-9)
                .as_ref()
            {
                legato_targets.extend(
                    indices[position + 1..]
                        .iter()
                        .copied()
                        .filter(|&next| (events[next].time_secs - next_start).abs() < 1e-9),
                );
            }
            if note
                .technique_text
                .as_deref()
                .is_some_and(|text| text.eq_ignore_ascii_case("let ring"))
            {
                let string = string_of(&events, index);
                let pitch = events[index].pitch_midi;
                let next = indices[position + 1..]
                    .iter()
                    .copied()
                    .filter(|&next| events[next].time_secs > start + 1e-9)
                    .find(|&next| match string {
                        Some(string) => string_of(&events, next) == Some(string),
                        None => events[next].pitch_midi == pitch,
                    })
                    .map(|next| events[next].time_secs);
                let event = &events[index];
                let secs_per_beat = if event.duration_beats > 0.0 {
                    event.duration_secs / event.duration_beats
                } else {
                    0.0
                };
                let written_end = start + event.duration_secs;
                let limit = written_end + LET_RING_MAX_EXTRA_BEATS * secs_per_beat;
                let end = next.map_or(limit, |next| next.min(limit)).max(written_end);
                let_ring.push((index, end));
            }
        }
    }
    for (index, end) in let_ring {
        let event = &mut events[index];
        let ratio = if event.duration_secs > 0.0 {
            event.duration_beats / event.duration_secs
        } else {
            0.0
        };
        event.duration_secs = end - event.time_secs;
        event.duration_beats = event.duration_secs * ratio;
    }
    for index in 0..events.len() {
        let rank = member[index];
        let event = &mut events[index];
        if event.is_metronome || event.channel == 9 {
            continue;
        }
        let Some(note) = event
            .source
            .as_ref()
            .and_then(|source| source_note(score, source))
        else {
            continue;
        };
        let position = chord_member(note, rank);
        let shorten = |event: &mut PlaybackEvent, secs: f64| {
            if event.duration_secs > secs && event.duration_secs > 0.0 {
                let ratio = event.duration_beats / event.duration_secs;
                event.duration_secs = secs;
                event.duration_beats = secs * ratio;
            }
        };
        if note.note_head == NoteHead::X {
            shorten(event, DEAD_NOTE_SECS);
            event.velocity = event
                .velocity
                .saturating_sub(DEAD_NOTE_VELOCITY_DROP)
                .max(1);
        } else if note
            .technique_text
            .as_deref()
            .is_some_and(|text| text.trim_end_matches('.').eq_ignore_ascii_case("p.m"))
        {
            shorten(event, PALM_MUTE_SECS);
            event.velocity = event
                .velocity
                .saturating_sub(PALM_MUTE_VELOCITY_DROP)
                .max(1);
        }
        if note.is_parenthesized(position) {
            event.velocity = event.velocity.saturating_sub(GHOST_VELOCITY_DROP).max(1);
        }
        if legato_targets.contains(&index) {
            event.velocity = event.velocity.saturating_sub(LEGATO_VELOCITY_DROP).max(1);
        }
        // Only a pitch written at its fretted position moves: some sources already write the
        // harmonic's sounding pitch.
        let tuning = event.source.as_ref().and_then(|source| {
            score
                .parts
                .get(source.part)?
                .staves
                .get(source.staff)?
                .tablature
                .as_ref()
        });
        if note.articulations.contains(&Articulation::Harmonic)
            && let Some(tab) = note
                .tab_positions
                .get(position)
                .or(note.tab_position.as_ref().filter(|_| position == 0))
            && let Some(above_open) = natural_harmonic_semitones(tab.fret)
            && let Some(tuning) = tuning
            && let Some(open) = tuning
                .tuning_midi
                .get(usize::from(tab.string).wrapping_sub(1))
            && note.pitches.get(position).is_some_and(|pitch| {
                pitch.to_midi() == open + i16::from(tuning.capo) + i16::from(tab.fret)
            })
        {
            let shift = above_open - i32::from(tab.fret);
            event.pitch_midi = (i32::from(event.pitch_midi) + shift).clamp(0, 127) as u8;
            event.pitch_midi_cents = (event.pitch_midi_cents + shift * 100).clamp(0, 12_700);
        }
    }
    events
}

/// Semitones from the written pitch of `event` to the next scale step above (`up`) or below,
/// read from the staff's key signature and accidentals earlier in the bar.
pub(super) fn diatonic_neighbor_semitones(score: &Score, event: &PlaybackEvent, up: bool) -> i32 {
    let fallback = if up { 2 } else { -2 };
    let Some(source) = event.source.as_ref() else {
        return fallback;
    };
    let Some(staff) = score
        .parts
        .get(source.part)
        .and_then(|part| part.staves.get(source.staff))
    else {
        return fallback;
    };
    let Some(measure) = staff.measures.get(source.measure) else {
        return fallback;
    };
    let Some(note) = measure
        .voices
        .get(source.voice)
        .and_then(|voice| voice.get(source.note))
    else {
        return fallback;
    };
    // The written pitch this event sounds, by its position among the chord's pitches.
    let offset = event.pitch_midi_cents
        - note
            .pitches
            .first()
            .map_or(event.pitch_midi_cents, |pitch| pitch.to_midi_cents());
    let Some(pitch) = note
        .pitches
        .iter()
        .find(|pitch| pitch.to_midi_cents() + offset == event.pitch_midi_cents)
        .or_else(|| note.pitches.first())
    else {
        return fallback;
    };
    const STEPS: [Step; 7] = [
        Step::C,
        Step::D,
        Step::E,
        Step::F,
        Step::G,
        Step::A,
        Step::B,
    ];
    let index = STEPS
        .iter()
        .position(|step| *step == pitch.step)
        .unwrap_or(0);
    let (neighbor_index, octave) = if up {
        ((index + 1) % 7, pitch.octave + i8::from(index == 6))
    } else {
        ((index + 6) % 7, pitch.octave - i8::from(index == 0))
    };
    let neighbor_step = STEPS[neighbor_index].clone();
    let fifths = staff.measures[..=source.measure]
        .iter()
        .rev()
        .find_map(|bar| bar.key_sig.as_ref())
        .unwrap_or(&score.settings.key_signature)
        .fifths;
    // Order of sharps; flats run the same list backwards.
    const SHARPS: [Step; 7] = [
        Step::F,
        Step::C,
        Step::G,
        Step::D,
        Step::A,
        Step::E,
        Step::B,
    ];
    let mut alter = if fifths > 0 {
        i8::from(SHARPS[..usize::from(fifths.unsigned_abs().min(7))].contains(&neighbor_step))
    } else if fifths < 0 {
        -i8::from(SHARPS[7 - usize::from(fifths.unsigned_abs().min(7))..].contains(&neighbor_step))
    } else {
        0
    };
    // An accidental written on the same step and octave earlier in the bar stays in force.
    let onset: f64 = measure.voices[source.voice]
        .iter()
        .take(source.note)
        .map(Note::beats)
        .sum();
    let mut latest = f64::NEG_INFINITY;
    for voice in &measure.voices {
        let mut at = 0.0;
        for other in voice {
            if at < onset - 1e-9
                && at >= latest
                && !other.is_rest
                && let Some(written) = other
                    .pitches
                    .iter()
                    .find(|p| p.step == neighbor_step && p.octave == octave)
            {
                alter = written.alter;
                latest = at;
            }
            at += other.beats();
        }
    }
    let neighbor = Pitch {
        step: neighbor_step,
        octave,
        alter,
        microtone_cents: 0,
    };
    (neighbor.to_midi_cents() - (pitch.to_midi_cents() - i32::from(pitch.microtone_cents))) / 100
}

pub(super) fn realize_diatonic_ornaments(
    score: &Score,
    events: Vec<PlaybackEvent>,
    trill_unit: Option<&Duration>,
) -> Vec<PlaybackEvent> {
    let mut realized = Vec::with_capacity(events.len());
    for event in events {
        let ornaments: Vec<&Articulation> = event
            .articulations
            .iter()
            .filter(|mark| is_playback_ornament(mark))
            .collect();
        if ornaments.len() != 1
            || event.is_metronome
            || event.duration_beats <= 0.0
            || event.duration_secs <= 0.0
        {
            realized.push(event);
            continue;
        }
        let upper = || diatonic_neighbor_semitones(score, &event, true);
        let lower = || diatonic_neighbor_semitones(score, &event, false);
        let quick = (1.0 / ORNAMENT_NOTES_PER_SEC).min(event.duration_secs / 4.0);
        // (semitone offset, seconds) per attack; the last one takes what remains.
        let figure: Vec<(i32, f64)> = match ornaments[0] {
            Articulation::Trill | Articulation::Shake => {
                let up = event
                    .source
                    .as_ref()
                    .and_then(|source| source_note(score, source))
                    .and_then(|note| note.trill_interval_semitones)
                    .filter(|interval| *interval != 0)
                    .map_or_else(upper, i32::from);
                let mut count = match trill_unit {
                    Some(unit) => (event.duration_beats / unit.beats(0)).round() as usize,
                    None => (event.duration_secs * ORNAMENT_NOTES_PER_SEC).round() as usize,
                };
                count = count.clamp(4, MAX_TRILL_ATTACKS);
                count += count % 2;
                let each = event.duration_secs / count as f64;
                (0..count)
                    .map(|ordinal| (if ordinal % 2 == 1 { up } else { 0 }, each))
                    .collect()
            }
            Articulation::Mordent => vec![(0, quick), (upper(), quick), (0, 0.0)],
            Articulation::InvertedMordent => vec![(0, quick), (lower(), quick), (0, 0.0)],
            Articulation::Turn => vec![(upper(), quick), (0, quick), (lower(), quick), (0, 0.0)],
            Articulation::InvertedTurn => {
                vec![(lower(), quick), (0, quick), (upper(), quick), (0, 0.0)]
            }
            _ => {
                realized.push(event);
                continue;
            }
        };
        let beats_per_sec = event.duration_beats / event.duration_secs;
        let mut elapsed = 0.0;
        let last = figure.len() - 1;
        for (ordinal, (semitones, secs)) in figure.into_iter().enumerate() {
            let length = if ordinal == last {
                event.duration_secs - elapsed
            } else {
                secs
            };
            let mut attack = event.clone();
            attack.pitch_midi_cents = (attack.pitch_midi_cents + semitones * 100).clamp(0, 12_700);
            attack.pitch_midi = (i32::from(attack.pitch_midi) + semitones).clamp(0, 127) as u8;
            attack.time_secs += elapsed;
            attack.time_beats += elapsed * beats_per_sec;
            attack.duration_secs = length;
            attack.duration_beats = length * beats_per_sec;
            attack
                .articulations
                .retain(|mark| !is_playback_ornament(mark));
            if ordinal > 0 {
                attack.chord_symbol = None;
                attack.pedal = false;
            }
            if ordinal < last {
                attack.post_note_pause_beats = 0.0;
            }
            elapsed += length;
            realized.push(attack);
        }
    }
    realized
}

pub(super) fn shift_event_time(event: &mut PlaybackEvent, offset_beats: f64) {
    if offset_beats <= 0.0 || event.duration_beats <= 0.0 {
        return;
    }
    event.time_beats += offset_beats;
    event.time_secs += event.duration_secs * (offset_beats / event.duration_beats);
}

pub(super) fn is_playback_ornament(mark: &Articulation) -> bool {
    matches!(
        mark,
        Articulation::Trill
            | Articulation::Shake
            | Articulation::Mordent
            | Articulation::InvertedMordent
            | Articulation::Turn
            | Articulation::InvertedTurn
    )
}

pub(super) fn ornament_offsets(articulations: &[Articulation]) -> Vec<i8> {
    if articulations
        .iter()
        .any(|articulation| matches!(articulation, Articulation::Trill | Articulation::Shake))
    {
        return vec![0, 1, 0, 1];
    }
    if articulations
        .iter()
        .any(|articulation| matches!(articulation, Articulation::Mordent))
    {
        return vec![0, 1, 0, 0];
    }
    if articulations
        .iter()
        .any(|articulation| matches!(articulation, Articulation::InvertedMordent))
    {
        return vec![0, -1, 0, 0];
    }
    if articulations
        .iter()
        .any(|articulation| matches!(articulation, Articulation::Turn))
    {
        return vec![1, 0, -1, 0];
    }
    if articulations
        .iter()
        .any(|articulation| matches!(articulation, Articulation::InvertedTurn))
    {
        return vec![-1, 0, 1, 0];
    }
    Vec::new()
}

/// Integrate seconds over `beats` while BPM changes linearly across a measure.
pub(super) fn tempo_ramp_seconds(
    start_bpm: f64,
    end_bpm: Option<f64>,
    measure_beats: f64,
    beats: f64,
) -> f64 {
    let beats = beats.max(0.0);
    let Some(end_bpm) = end_bpm else {
        return beats / start_bpm * 60.0;
    };
    if measure_beats <= 0.0 || (end_bpm - start_bpm).abs() < f64::EPSILON {
        return beats / start_bpm * 60.0;
    }
    let delta = end_bpm - start_bpm;
    let bpm_at_beats = start_bpm + delta * beats / measure_beats;
    if bpm_at_beats <= 0.0 {
        return beats / start_bpm * 60.0;
    }
    60.0 * measure_beats / delta * (bpm_at_beats / start_bpm).ln()
}

/// Inverse of [`tempo_ramp_seconds`] within one measure.
///
/// This keeps visual/browser cursors on the same clock as emitted playback events when a written
/// tempo ramp is active. Invalid or degenerate ramps fall back to constant-tempo conversion.
pub(super) fn tempo_ramp_beats_at_seconds(
    start_bpm: f64,
    end_bpm: Option<f64>,
    measure_beats: f64,
    seconds: f64,
) -> f64 {
    let seconds = seconds.max(0.0);
    let Some(end_bpm) = end_bpm else {
        return seconds * start_bpm / 60.0;
    };
    if measure_beats <= 0.0 || (end_bpm - start_bpm).abs() < f64::EPSILON {
        return seconds * start_bpm / 60.0;
    }
    let delta = end_bpm - start_bpm;
    let exponent = seconds * delta / (60.0 * measure_beats);
    let ratio = exponent.exp();
    if !ratio.is_finite() {
        return measure_beats;
    }
    let beats = measure_beats * start_bpm * (ratio - 1.0) / delta;
    if beats.is_finite() {
        beats
    } else {
        measure_beats
    }
}
