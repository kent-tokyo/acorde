use super::*;

/// The channel each named program of the part plays on.
type ProgramChannels = std::collections::BTreeMap<u8, u8>;

pub(super) fn build_part_track(
    part: &acorde_core::Part,
    seq: &[usize],
    prefix: &[usize],
    starts: &[u64],
    pauses: &[(u64, u64)],
    occupied_channels: &mut BTreeSet<u8>,
) -> Result<Vec<TrackEvent<'static>>, Error> {
    let channel = u4::from(part.midi_channel.min(15));
    let mut events: Vec<TimedEvent> = Vec::new();
    let program_channels =
        assign_program_channels(part, seq, prefix, occupied_channels, &mut events)?;
    push_channel_messages(&mut events, part, seq, starts);
    let notes = collect_notes(part, seq, prefix, starts, &program_channels);
    let note_pairs = push_note_events(&mut events, notes);

    // Resolve ties in written time, then place all note and controller events on the
    // same fermata-adjusted clock before allocating channels for overlapping unisons.
    for event in &mut events {
        event.abs_tick = warp_midi_tick(event.abs_tick, pauses);
    }
    copy_controllers(&mut events, channel, &program_channels);
    let spare_channels = separate_unisons(&mut events, note_pairs, occupied_channels)?;
    finish_track(events, spare_channels)
}

/// The named channel a voice is already on when the played region starts.
fn active_before_region<'a>(
    part: &'a acorde_core::Part,
    prefix: &[usize],
    staff: &acorde_core::Staff,
    voice: usize,
) -> Option<&'a acorde_core::NamedInstrumentChannel> {
    let mut active = None;
    for &index in prefix {
        if let Some(measure) = staff.measures.get(index) {
            let mut switches: Vec<_> = measure
                .channel_switches
                .iter()
                .filter(|switch| switch.voice == voice && switch.position_beats.is_finite())
                .collect();
            switches.sort_by(|a, b| a.position_beats.total_cmp(&b.position_beats));
            for switch in switches {
                if let Some(named) = part
                    .named_channels
                    .iter()
                    .find(|named| named.name == switch.channel_name)
                {
                    active = Some(named);
                }
            }
        }
    }
    active
}

/// Give every program the region switches to its own channel and select it at the start.
fn assign_program_channels(
    part: &acorde_core::Part,
    seq: &[usize],
    prefix: &[usize],
    occupied_channels: &mut BTreeSet<u8>,
    events: &mut Vec<TimedEvent>,
) -> Result<ProgramChannels, Error> {
    let channel = u4::from(part.midi_channel.min(15));
    // Distinct programs need distinct MIDI channels while voices overlap. Allocate only
    // programs actually referenced by switches, reserving all other parts' channels.
    let mut program_channels = std::collections::BTreeMap::new();
    if part.midi_program_changes.is_empty() {
        program_channels.insert(part.midi_program, channel.as_int());
    }
    let initial = part.staves.iter().flat_map(|staff| {
        (0..4).filter_map(|voice| active_before_region(part, prefix, staff, voice))
    });
    let switched = part
        .staves
        .iter()
        .flat_map(|staff| seq.iter().filter_map(|&index| staff.measures.get(index)))
        .flat_map(|measure| &measure.channel_switches)
        .filter_map(|switch| {
            part.named_channels
                .iter()
                .find(|named| named.name == switch.channel_name)
        });
    for named in initial.chain(switched) {
        if program_channels.contains_key(&named.program) {
            continue;
        }
        let preferred = named.midi_channel;
        let assigned = if preferred != 9 && !occupied_channels.contains(&preferred) {
            preferred
        } else {
            (0..16)
                .find(|candidate| *candidate != 9 && !occupied_channels.contains(candidate))
                .ok_or_else(|| {
                    Error::Midi("no free MIDI channel for a named instrument channel".into())
                })?
        };
        occupied_channels.insert(assigned);
        program_channels.insert(named.program, assigned);
        events.push(TimedEvent {
            abs_tick: 0,
            sort_key: 1,
            channel: u4::from(assigned),
            message: MidiMessage::ProgramChange {
                program: u7::from(named.program.min(127)),
            },
        });
    }

    Ok(program_channels)
}

/// Program, bend, controller, aftertouch and pedal messages of the part.
fn push_channel_messages(
    events: &mut Vec<TimedEvent>,
    part: &acorde_core::Part,
    seq: &[usize],
    starts: &[u64],
) {
    let channel = u4::from(part.midi_channel.min(15));
    if part.midi_program_changes.is_empty() {
        // Always emit ProgramChange at tick 0 to initialize the channel's timbre.
        events.push(TimedEvent {
            abs_tick: 0,
            sort_key: 1,
            channel,
            message: MidiMessage::ProgramChange {
                program: u7::from(part.midi_program),
            },
        });
    } else {
        for program in &part.midi_program_changes {
            events.push(TimedEvent {
                abs_tick: program.tick,
                sort_key: 1,
                channel: u4::from(program.channel.min(15)),
                message: MidiMessage::ProgramChange {
                    program: u7::from(program.program.min(127)),
                },
            });
        }
    }

    for bend in &part.midi_pitch_bends {
        events.push(TimedEvent {
            abs_tick: bend.tick,
            sort_key: 1,
            channel: u4::from(bend.channel.min(15)),
            message: MidiMessage::PitchBend {
                bend: midly::PitchBend::from_int(bend.value),
            },
        });
    }

    for control in &part.midi_control_changes {
        events.push(TimedEvent {
            abs_tick: control.tick,
            sort_key: 1,
            channel: u4::from(control.channel.min(15)),
            message: MidiMessage::Controller {
                controller: u7::from(control.controller.min(127)),
                value: u7::from(control.value.min(127)),
            },
        });
    }

    for aftertouch in &part.midi_aftertouch {
        let message = match aftertouch.key {
            Some(key) => MidiMessage::Aftertouch {
                key: u7::from(key.min(127)),
                vel: u7::from(aftertouch.value.min(127)),
            },
            None => MidiMessage::ChannelAftertouch {
                vel: u7::from(aftertouch.value.min(127)),
            },
        };
        events.push(TimedEvent {
            abs_tick: aftertouch.tick,
            sort_key: 1,
            channel: u4::from(aftertouch.channel.min(15)),
            message,
        });
    }
    for staff in &part.staves {
        for (sequence_index, &measure_index) in seq.iter().enumerate() {
            let Some(measure) = staff.measures.get(measure_index) else {
                continue;
            };
            for direction in &measure.timed_pedals {
                if !direction.position_beats.is_finite() || direction.position_beats < 0.0 {
                    continue;
                }
                events.push(TimedEvent {
                    abs_tick: starts[sequence_index]
                        .saturating_add((direction.position_beats * f64::from(PPQ)).round() as u64),
                    sort_key: 1,
                    channel,
                    message: MidiMessage::Controller {
                        controller: u7::from(64),
                        value: u7::from(if direction.down { 127 } else { 0 }),
                    },
                });
            }
        }
    }
}

/// Every sounding note of the region on the part clock.
fn collect_notes(
    part: &acorde_core::Part,
    seq: &[usize],
    prefix: &[usize],
    starts: &[u64],
    program_channels: &ProgramChannels,
) -> Vec<MidiNoteCandidate> {
    let channel = u4::from(part.midi_channel.min(15));
    let mut notes: Vec<MidiNoteCandidate> = Vec::new();
    for (staff_index, staff) in part.staves.iter().enumerate() {
        let dynamics = acorde_core::DynamicTimeline::for_staff(staff, seq);
        for voice_idx in 0..4usize {
            let mut cursor: u64 = 0;
            let mut active_program =
                active_before_region(part, prefix, staff, voice_idx).map(|named| named.program);
            for (seq_position, &idx) in seq.iter().enumerate() {
                let measure = match staff.measures.get(idx) {
                    Some(m) => m,
                    None => continue,
                };
                // Each bar's voice starts at its bar, whatever the previous bar held.
                cursor = starts.get(seq_position).copied().unwrap_or(cursor);
                let transpose = if part.midi_channel == 9 {
                    0i8
                } else {
                    staff.transpose_semitones
                };
                let mut written_beats = 0.0f64;
                let mut switches: Vec<_> = measure
                    .channel_switches
                    .iter()
                    .filter(|switch| switch.voice == voice_idx && switch.position_beats.is_finite())
                    .collect();
                switches.sort_by(|a, b| a.position_beats.total_cmp(&b.position_beats));
                let mut next_switch = 0;
                for (note_index, note) in measure.voices[voice_idx].iter().enumerate() {
                    if note.is_grace || note.is_cue {
                        continue;
                    }
                    let ticks = note_ticks(&note.duration, note.dot_count, note.tuplet.as_ref());
                    let onset_beats = written_beats;
                    while let Some(switch) = switches
                        .get(next_switch)
                        .filter(|switch| switch.position_beats <= onset_beats + 1e-9)
                    {
                        if let Some(named) = part
                            .named_channels
                            .iter()
                            .find(|named| named.name == switch.channel_name)
                        {
                            active_program = Some(named.program);
                        }
                        next_switch += 1;
                    }
                    let note_channel = active_program
                        .and_then(|program| program_channels.get(&program).copied())
                        .unwrap_or(channel.as_int());
                    written_beats += note.beats();
                    if !note.is_rest {
                        let mut vel = dynamics.velocity(seq_position, onset_beats, note.dynamic);
                        let mut sounding_ticks = ticks as f64;
                        for articulation in &note.articulations {
                            match articulation {
                                Articulation::Staccato | Articulation::Staccatissimo => {
                                    sounding_ticks *= 0.5;
                                }
                                Articulation::Accent | Articulation::Marcato => {
                                    vel = vel.saturating_add(20).min(127);
                                }
                                _ => {}
                            }
                        }
                        let sounding_ticks = sounding_ticks.round() as u64;
                        for (pitch_index, pitch) in note.pitches.iter().enumerate() {
                            // An unpitched note sounds its instrument's percussion key.
                            let midi = part.percussion_key(note, pitch_index).map_or_else(
                                || (pitch.to_midi() + transpose as i16).clamp(0, 127) as u8,
                                |key| key.min(127),
                            );
                            notes.push(MidiNoteCandidate {
                                start_tick: cursor,
                                sounding_ticks,
                                notated_ticks: ticks,
                                staccato: note.articulations.iter().any(|a| {
                                    matches!(
                                        a,
                                        Articulation::Staccato | Articulation::Staccatissimo
                                    )
                                }),
                                pitch: midi,
                                velocity: vel,
                                tie_start: note.pitch_tie_start(pitch_index),
                                tie_end: note.pitch_tie_end(pitch_index),
                                partial_end: note.pitch_incoming_partial_ties.get(pitch_index)
                                    == Some(&true),
                                source_location: note
                                    .pitch_tie_sources
                                    .get(pitch_index)
                                    .cloned()
                                    .flatten(),
                                written_onset: onset_beats,
                                staff: staff_index,
                                voice: voice_idx,
                                measure: idx,
                                note: note_index,
                                channel: note_channel,
                            });
                        }
                    }
                    cursor += ticks;
                }
                for switch in switches.iter().skip(next_switch) {
                    if let Some(named) = part
                        .named_channels
                        .iter()
                        .find(|named| named.name == switch.channel_name)
                    {
                        active_program = Some(named.program);
                    }
                }
            }
        }
    }
    notes
}

/// Join tied notes and write each remaining note's on and off events.
fn push_note_events(
    events: &mut Vec<TimedEvent>,
    mut notes: Vec<MidiNoteCandidate>,
) -> Vec<MidiNoteEventPair> {
    // Resolve ties on the shared part clock, since MusicXML may move a continuation to another
    // voice or staff. Independent unison notes retain their own attacks and note-offs.
    notes.sort_by_key(|note| note.start_tick);
    let mut open_ties: std::collections::HashMap<u8, Vec<OpenMidiTie>> =
        std::collections::HashMap::new();
    let mut note_pairs = Vec::new();
    for note in notes {
        if let Some(candidates) = open_ties.get_mut(&note.pitch) {
            candidates.retain(|candidate| candidate.notated_end_tick >= note.start_tick);
            if note.tie_end || note.partial_end {
                let matching = candidates
                    .iter()
                    .enumerate()
                    .filter(|(_, candidate)| {
                        let jumped = note.measure != candidate.measure.saturating_add(1)
                            && (note.measure != candidate.measure || note.note <= candidate.note);
                        let target = acorde_core::NoteAddr {
                            part: 0,
                            staff: note.staff,
                            measure: note.measure,
                            voice: note.voice,
                            note: note.note,
                        };
                        let previous = acorde_core::NoteAddr {
                            part: 0,
                            staff: candidate.staff,
                            measure: candidate.measure,
                            voice: candidate.voice,
                            note: candidate.note,
                        };
                        let source_matches = note.source_location.as_ref().is_none_or(|location| {
                            location.matches(
                                &target,
                                &previous,
                                candidate.written_onset - note.written_onset,
                            )
                        });
                        let partial_matches = note.partial_end
                            && jumped
                            && candidate.staff == note.staff
                            && candidate.voice == note.voice;
                        source_matches
                            && (note.tie_end || partial_matches)
                            && candidate.notated_end_tick == note.start_tick
                    })
                    .max_by_key(|(_, candidate)| {
                        (candidate.staff == note.staff, candidate.voice == note.voice)
                    })
                    .map(|(position, _)| position);
                if let Some(position) = matching {
                    let mut candidate = candidates.remove(position);
                    candidate.notated_end_tick = note.start_tick + note.notated_ticks;
                    candidate.staccato |= note.staccato;
                    events[candidate.off_event].abs_tick = if candidate.staccato {
                        candidate.start_tick
                            + (candidate.notated_end_tick - candidate.start_tick) / 2
                    } else {
                        note.start_tick + note.sounding_ticks
                    };
                    if note.tie_start {
                        candidate.staff = note.staff;
                        candidate.voice = note.voice;
                        candidate.measure = note.measure;
                        candidate.note = note.note;
                        candidate.written_onset = note.written_onset;
                        candidates.push(candidate);
                    }
                    continue;
                }
            }
        }
        let on_event = events.len();
        events.push(TimedEvent {
            abs_tick: note.start_tick,
            sort_key: 2,
            channel: u4::from(note.channel),
            message: MidiMessage::NoteOn {
                key: u7::from(note.pitch),
                vel: u7::from(note.velocity),
            },
        });
        let off_event = events.len();
        events.push(TimedEvent {
            abs_tick: note.start_tick + note.sounding_ticks,
            sort_key: 0,
            channel: u4::from(note.channel),
            message: MidiMessage::NoteOff {
                key: u7::from(note.pitch),
                vel: u7::from(0u8),
            },
        });
        note_pairs.push(MidiNoteEventPair {
            on_event,
            off_event,
            pitch: note.pitch,
        });
        if note.tie_start {
            open_ties.entry(note.pitch).or_default().push(OpenMidiTie {
                off_event: events.len() - 1,
                start_tick: note.start_tick,
                notated_end_tick: note.start_tick + note.notated_ticks,
                staccato: note.staccato,
                written_onset: note.written_onset,
                staff: note.staff,
                voice: note.voice,
                measure: note.measure,
                note: note.note,
            });
        }
    }
    note_pairs
}

/// Repeat the part channel's bends and controllers on its program channels.
fn copy_controllers(events: &mut Vec<TimedEvent>, channel: u4, program_channels: &ProgramChannels) {
    let base_messages: Vec<_> = events
        .iter()
        .filter(|event| {
            event.channel == channel
                && event.sort_key == 1
                && !matches!(event.message, MidiMessage::ProgramChange { .. })
        })
        .cloned()
        .collect();
    for &alternate in program_channels
        .values()
        .filter(|&&value| value != channel.as_int())
    {
        for message in &base_messages {
            let mut copy = message.clone();
            copy.channel = u4::from(alternate);
            events.push(copy);
        }
    }
}

/// Move a repeated pitch that still sounds to a spare channel. Returns the spares
/// as `(owner, spare)`.
fn separate_unisons(
    events: &mut Vec<TimedEvent>,
    note_pairs: Vec<MidiNoteEventPair>,
    occupied_channels: &mut BTreeSet<u8>,
) -> Result<Vec<(u8, u8)>, Error> {
    let channel_messages = events
        .iter()
        .filter(|event| event.sort_key == 1)
        .cloned()
        .collect::<Vec<_>>();
    let mut last_off = std::collections::BTreeMap::<(u8, u8), u64>::new();
    let mut spare_channels = Vec::<(u8, u8)>::new();
    for pair in note_pairs {
        let start = events[pair.on_event].abs_tick;
        let end = events[pair.off_event].abs_tick;
        let preferred = events[pair.on_event].channel.as_int();
        let free_for_pitch = |candidate: u8| {
            last_off
                .get(&(candidate, pair.pitch))
                .is_none_or(|&off| off <= start)
        };
        let assigned = if free_for_pitch(preferred) {
            preferred
        } else if let Some(&(_, spare)) = spare_channels
            .iter()
            .find(|&&(owner, spare)| owner == preferred && free_for_pitch(spare))
        {
            spare
        } else {
            if preferred == 9 {
                return Err(Error::Midi(
                    "overlapping percussion pitch has no independent MIDI voice".into(),
                ));
            }
            let spare = (0..16)
                .find(|candidate| *candidate != 9 && !occupied_channels.contains(candidate))
                .ok_or_else(|| Error::Midi("no free MIDI channel for overlapping pitch".into()))?;
            occupied_channels.insert(spare);
            spare_channels.push((preferred, spare));
            spare
        };
        events[pair.on_event].channel = u4::from(assigned);
        events[pair.off_event].channel = u4::from(assigned);
        last_off.insert((assigned, pair.pitch), end);
    }
    for &(owner, spare) in &spare_channels {
        for message in channel_messages
            .iter()
            .filter(|message| message.channel.as_int() == owner)
        {
            let mut copy = message.clone();
            copy.channel = u4::from(spare);
            events.push(copy);
        }
    }
    Ok(spare_channels)
}

/// Order the messages and write them as delta times.
fn finish_track(
    mut events: Vec<TimedEvent>,
    spare_channels: Vec<(u8, u8)>,
) -> Result<Vec<TrackEvent<'static>>, Error> {
    // Release, update expression, then attack at the same tick.
    events.sort_by_key(|e| (e.abs_tick, e.sort_key));

    let mut track: Vec<TrackEvent<'static>> =
        Vec::with_capacity(events.len() + spare_channels.len() + 1);
    for (owner, spare) in spare_channels {
        track.push(TrackEvent {
            delta: u28::from(0u32),
            kind: TrackEventKind::Meta(MetaMessage::SequencerSpecific(
                &AUX_CHANNEL_MARKERS[owner as usize][spare as usize],
            )),
        });
    }
    let mut prev: u64 = 0;
    for ev in events {
        track.push(TrackEvent {
            delta: checked_delta(ev.abs_tick - prev)?,
            kind: TrackEventKind::Midi {
                channel: ev.channel,
                message: ev.message,
            },
        });
        prev = ev.abs_tick;
    }
    track.push(TrackEvent {
        delta: u28::from(0u32),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });
    Ok(track)
}
