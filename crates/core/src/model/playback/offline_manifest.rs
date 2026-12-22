use super::*;

/// Build a bounded sample-accurate schedule for a host-side offline render.
pub fn build_offline_render_manifest(
    score: &Score,
    playback_options: &PlaybackOptions,
    request: &OfflineRenderRequest,
) -> Result<OfflineRenderManifest, crate::Error> {
    if !(8_000..=384_000).contains(&request.sample_rate_hz) || !(1..=8).contains(&request.channels)
    {
        return Err(crate::Error::InvalidOfflineRenderRequest);
    }
    let resolved_score = match request.view_id.as_deref() {
        Some(view_id) => score.resolve_view(view_id)?,
        None => score.clone(),
    };
    let mut effective_options = request
        .playback_options
        .clone()
        .unwrap_or_else(|| playback_options.clone());
    if let OfflineRenderScope::MeasureRange { start, end } = request.scope {
        if start > end {
            return Err(crate::Error::InvalidOfflineRenderRequest);
        }
        effective_options.loop_region = Some((start, end));
    }
    let mut events = to_playback_events_bounded(&resolved_score, &effective_options)?;
    let mut diagnostics = Vec::new();
    let mut selection_origin_secs = 0.0;
    if let OfflineRenderScope::Selection { ref addresses } = request.scope {
        if addresses.is_empty() {
            return Err(crate::Error::InvalidOfflineRenderRequest);
        }
        for address in addresses {
            if !events
                .iter()
                .any(|event| event.source.as_ref() == Some(address))
            {
                diagnostics.push(OfflineRenderDiagnostic {
                    kind: OfflineRenderDiagnosticKind::UnresolvedSelectionAddress,
                    source: Some(address.clone()),
                });
            }
        }
        events.retain(|event| {
            event
                .source
                .as_ref()
                .is_some_and(|source| addresses.contains(source))
        });
        let origin_secs = events
            .iter()
            .map(|event| event.time_secs)
            .fold(f64::INFINITY, f64::min);
        if origin_secs.is_finite() {
            selection_origin_secs = origin_secs;
            for event in &mut events {
                event.time_secs -= origin_secs;
            }
        }
        if events.is_empty() {
            diagnostics.push(OfflineRenderDiagnostic {
                kind: OfflineRenderDiagnosticKind::EmptySelection,
                source: None,
            });
        }
    }
    let duration_secs = events
        .iter()
        .map(|event| event.time_secs + event.duration_secs)
        .fold(0.0_f64, f64::max);
    if !duration_secs.is_finite() || duration_secs < 0.0 {
        return Err(crate::Error::InvalidOfflineRenderRequest);
    }
    let release_tail_frames =
        (f64::from(request.release_tail_millis) * f64::from(request.sample_rate_hz) / 1_000.0)
            .ceil();
    let duration_frames = (duration_secs * f64::from(request.sample_rate_hz)).ceil();
    if !duration_frames.is_finite() || duration_frames > u64::MAX as f64 {
        return Err(crate::Error::InvalidOfflineRenderRequest);
    }
    if !release_tail_frames.is_finite()
        || release_tail_frames > u64::MAX as f64
        || duration_frames > (u64::MAX as f64 - release_tail_frames)
    {
        return Err(crate::Error::InvalidOfflineRenderRequest);
    }
    let frame_events = events
        .iter()
        .cloned()
        .map(|event| {
            let start_frame = (event.time_secs * f64::from(request.sample_rate_hz)).round() as u64;
            let end_frame = ((event.time_secs + event.duration_secs)
                * f64::from(request.sample_rate_hz))
            .ceil() as u64;
            OfflineRenderFrameEvent {
                duration_frames: end_frame.saturating_sub(start_frame),
                event,
                start_frame,
                end_frame,
            }
        })
        .collect::<Vec<_>>();
    let timed_pedal_anchors = timed_pedal_spanner_endpoints(&resolved_score);
    let mut semantic_events = Vec::new();
    for event in &frame_events {
        let source = event.event.source.clone();
        let timed_pedal_at_note = source
            .as_ref()
            .and_then(|address| {
                let measure = resolved_score
                    .parts
                    .get(address.part)?
                    .staves
                    .get(address.staff)?
                    .measures
                    .get(address.measure)?;
                let voice = measure.voices.get(address.voice)?;
                let onset: f64 = voice.iter().take(address.note).map(Note::beats).sum();
                Some(
                    measure
                        .timed_pedals
                        .iter()
                        .any(|pedal| pedal.down && (pedal.position_beats - onset).abs() < 1e-9),
                )
            })
            .unwrap_or(false);
        if event.event.pedal && !timed_pedal_at_note {
            semantic_events.push(OfflineRenderSemanticFrameEvent {
                kind: OfflineRenderSemanticEventKind::Pedal { down: true },
                frame: event.start_frame,
                source: source.clone(),
                measure: None,
            });
        }
        if source.as_ref().is_some_and(|address| {
            resolved_score
                .parts
                .get(address.part)
                .and_then(|part| part.staves.get(address.staff))
                .and_then(|staff| staff.measures.get(address.measure))
                .and_then(|measure| {
                    measure
                        .voices
                        .get(address.voice)
                        .map(|voice| (measure, voice))
                })
                .is_some_and(|(measure, voice)| {
                    let onset: f64 = voice.iter().take(address.note).map(Note::beats).sum();
                    voice.get(address.note).is_some_and(|note| note.pedal_end)
                        && !timed_pedal_anchors.contains(&pedal_endpoint_key(address, false))
                        && !measure
                            .timed_pedals
                            .iter()
                            .any(|pedal| !pedal.down && (pedal.position_beats - onset).abs() < 1e-9)
                })
        }) {
            semantic_events.push(OfflineRenderSemanticFrameEvent {
                kind: OfflineRenderSemanticEventKind::Pedal { down: false },
                frame: event.start_frame,
                source: source.clone(),
                measure: None,
            });
        }
        for articulation in &event.event.articulations {
            semantic_events.push(OfflineRenderSemanticFrameEvent {
                kind: OfflineRenderSemanticEventKind::Articulation {
                    articulation: articulation.clone(),
                },
                frame: event.start_frame,
                source: source.clone(),
                measure: None,
            });
        }
        if !event.event.pitch_bend_curve.is_empty() {
            semantic_events.push(OfflineRenderSemanticFrameEvent {
                kind: OfflineRenderSemanticEventKind::GuitarBend {
                    points: event.event.pitch_bend_curve.clone(),
                },
                frame: event.start_frame,
                source,
                measure: None,
            });
        }
    }
    append_rest_pedal_events(
        &resolved_score,
        &effective_options,
        request.sample_rate_hz,
        &request.scope,
        selection_origin_secs,
        &mut semantic_events,
    );
    append_measure_semantic_events(
        &resolved_score,
        &effective_options,
        request.sample_rate_hz,
        &request.scope,
        selection_origin_secs,
        &mut semantic_events,
    );
    // Automation can outlive the final sounding note (for example an imported
    // program change on an otherwise silent measure). The manifest duration
    // must retain those actions before adding any host release tail.
    let semantic_end_frame = semantic_events
        .iter()
        .map(|event| event.frame)
        .max()
        .unwrap_or(0);
    let content_duration_frames = (duration_frames as u64).max(semantic_end_frame);
    if release_tail_frames > 0.0 {
        semantic_events.push(OfflineRenderSemanticFrameEvent {
            kind: OfflineRenderSemanticEventKind::ReleaseTail,
            frame: content_duration_frames,
            source: None,
            measure: None,
        });
    }
    let pitch_expressions = crate::realize_pitch_expressions(&resolved_score, &events)
        .into_iter()
        .enumerate()
        .filter(|(_, expression)| !expression.is_flat())
        .map(|(event_index, expression)| OfflineRenderPitchExpression {
            event_index,
            expression,
        })
        .collect();
    let manifest = OfflineRenderManifest {
        contract_version: OFFLINE_RENDER_CONTRACT_VERSION,
        playback_contract_version: PLAYBACK_COMPARISON_CONTRACT_VERSION,
        format: request.format,
        sample_rate_hz: request.sample_rate_hz,
        channels: request.channels,
        provider_identity: request.provider_identity.clone(),
        asset_identity: request.asset_identity.clone(),
        view_id: request.view_id.clone(),
        scope: request.scope.clone(),
        navigation_policy: request.navigation_policy,
        release_tail_frames: release_tail_frames as u64,
        playback_options: effective_options,
        duration_frames: content_duration_frames + release_tail_frames as u64,
        events,
        frame_events,
        semantic_events,
        pitch_expressions,
        diagnostics,
    };
    manifest.validate()?;
    Ok(manifest)
}

#[derive(Clone)]
pub(super) struct OfflineMeasureTime {
    pub(super) measure: usize,
    pub(super) start_secs: f64,
    pub(super) tempo: MeasureTempo,
    pub(super) beats: f64,
}

/// Notes become frame events, but rests do not. Preserve pedal controls written
/// on rests as independent semantic events on the same repeat/tempo timeline.
pub(super) fn append_rest_pedal_events(
    score: &Score,
    options: &PlaybackOptions,
    sample_rate_hz: u32,
    scope: &OfflineRenderScope,
    origin_secs: f64,
    events: &mut Vec<OfflineRenderSemanticFrameEvent>,
) {
    let timed_pedal_anchors = timed_pedal_spanner_endpoints(score);
    let marks = score_tempo_marks(score);
    let holds = score_fermata_holds(score, options);
    let swing = options
        .swing
        .filter(|ratio| ratio.is_finite() && *ratio > 0.5 && *ratio < 1.0);
    for (part_index, part) in score.parts.iter().enumerate() {
        if options.muted_parts.contains(&part_index) {
            continue;
        }
        for (staff_index, staff) in part.staves.iter().enumerate() {
            let timeline = offline_measure_times(score, options, part_index, staff_index, &marks);
            for time in timeline {
                let measure = &staff.measures[time.measure];
                let meter = staff
                    .meter_at(time.measure, &score.settings.time_signature)
                    .total_beats();
                let grid_offset = if time.measure == 0 && time.beats < meter {
                    (meter - time.beats).max(0.0)
                } else {
                    0.0
                };
                for (voice_index, voice) in measure.voices.iter().enumerate() {
                    let mut local = 0.0;
                    let mut written = 0.0;
                    let mut swing_second = false;
                    for (note_index, note) in voice.iter().enumerate() {
                        if note.is_grace || note.is_cue {
                            continue;
                        }
                        let address = NoteAddr {
                            part: part_index,
                            staff: staff_index,
                            measure: time.measure,
                            voice: voice_index,
                            note: note_index,
                        };
                        let selected = match scope {
                            OfflineRenderScope::Selection { addresses } => {
                                addresses.contains(&address)
                            }
                            _ => true,
                        };
                        if note.is_rest && selected && (note.pedal_start || note.pedal_end) {
                            let secs = time.start_secs + time.tempo.seconds(time.beats, local);
                            let frame = ((fermata_warp_secs(secs, &holds) - origin_secs).max(0.0)
                                * f64::from(sample_rate_hz))
                            .round() as u64;
                            // At a pedal retake, release before pressing again.
                            for (present, down) in
                                [(note.pedal_end, false), (note.pedal_start, true)]
                            {
                                if present
                                    && !timed_pedal_anchors
                                        .contains(&pedal_endpoint_key(&address, down))
                                    && !measure.timed_pedals.iter().any(|pedal| {
                                        pedal.down == down
                                            && (pedal.position_beats - written).abs() < 1e-9
                                    })
                                {
                                    events.push(OfflineRenderSemanticFrameEvent {
                                        kind: OfflineRenderSemanticEventKind::Pedal { down },
                                        frame,
                                        source: Some(address.clone()),
                                        measure: None,
                                    });
                                }
                            }
                        }
                        let dur = if let Some(ratio) = swing {
                            if swing_second {
                                swing_second = false;
                                (1.0 - ratio) * note.beats() * 2.0
                            } else if starts_swing_pair(
                                voice,
                                note_index,
                                written,
                                grid_offset,
                                time.beats,
                                &options.swing_unit,
                            ) {
                                swing_second = true;
                                ratio * note.beats() * 2.0
                            } else {
                                note.beats()
                            }
                        } else {
                            note.beats()
                        };
                        written += note.beats();
                        local += dur;
                    }
                }
            }
        }
    }
}

pub(super) fn offline_measure_times(
    score: &Score,
    options: &PlaybackOptions,
    part: usize,
    staff: usize,
    tempo_marks: &[ScoreTempoMark],
) -> Vec<OfflineMeasureTime> {
    let Some(staff_ref) = score
        .parts
        .get(part)
        .and_then(|part| part.staves.get(staff))
    else {
        return Vec::new();
    };
    let sequence = measure_sequence(score).into_iter().filter(|measure| {
        options
            .loop_region
            .is_none_or(|(start, end)| *measure >= start && *measure <= end)
    });
    let mut bpm = initial_tempo_bpm(score, options);
    let mut secs = 0.0;
    let mut result = Vec::new();
    for measure_index in sequence {
        if staff_ref.measures.get(measure_index).is_none() {
            continue;
        }
        let tempo = tempo_marks
            .get(measure_index)
            .cloned()
            .unwrap_or_default()
            .measure_tempo(options, bpm);
        let beats = score.playback_measure_beats(measure_index);
        let start_secs = secs;
        secs += tempo.seconds(beats, beats);
        bpm = tempo.end_bpm(beats);
        result.push(OfflineMeasureTime {
            measure: measure_index,
            start_secs,
            tempo,
            beats,
        });
    }
    result
}

pub(super) fn append_measure_semantic_events(
    score: &Score,
    options: &PlaybackOptions,
    sample_rate_hz: u32,
    scope: &OfflineRenderScope,
    origin_secs: f64,
    events: &mut Vec<OfflineRenderSemanticFrameEvent>,
) {
    let tempo_marks = score_tempo_marks(score);
    let holds = score_fermata_holds(score, options);
    for (part_index, part) in score.parts.iter().enumerate() {
        let timeline = offline_measure_times(score, options, part_index, 0, &tempo_marks);
        let Some(staff) = part.staves.first() else {
            continue;
        };
        let mut tick_starts = Vec::with_capacity(staff.measures.len());
        let mut tick = 0u64;
        for measure_index in 0..staff.measures.len() {
            tick_starts.push(tick);
            let beats = score.playback_measure_beats(measure_index);
            tick = tick.saturating_add((beats * 480.0).round() as u64);
        }
        for time in timeline {
            if let OfflineRenderScope::Selection { addresses } = scope
                && !addresses
                    .iter()
                    .any(|address| address.part == part_index && address.measure == time.measure)
            {
                continue;
            }
            let address = OfflineRenderMeasureAddress {
                part: part_index,
                staff: 0,
                measure: time.measure,
            };
            let frame = ((fermata_warp_secs(time.start_secs, &holds) - origin_secs).max(0.0)
                * f64::from(sample_rate_hz))
            .round() as u64;
            let measure = &staff.measures[time.measure];
            let mark = tempo_marks.get(time.measure).cloned().unwrap_or_default();
            if part_index == 0 && options.bpm_override.is_none() && mark.writes_tempo() {
                let steps: Vec<_> = time.tempo.steps_within(time.beats).collect();
                events.push(OfflineRenderSemanticFrameEvent {
                    kind: OfflineRenderSemanticEventKind::Tempo {
                        bpm: semantic_tempo_bpm(time.tempo.start_bpm),
                        ramp_to_bpm: time
                            .tempo
                            .ramp_to_bpm
                            .filter(|_| steps.is_empty())
                            .map(semantic_tempo_bpm),
                    },
                    frame,
                    source: None,
                    measure: Some(address.clone()),
                });
                for (index, &(at, bpm)) in steps.iter().enumerate() {
                    let secs = time.start_secs + time.tempo.seconds(time.beats, at);
                    let ramp_to_bpm = (index + 1 == steps.len())
                        .then_some(time.tempo.ramp_to_bpm)
                        .flatten();
                    events.push(OfflineRenderSemanticFrameEvent {
                        kind: OfflineRenderSemanticEventKind::Tempo {
                            bpm: semantic_tempo_bpm(bpm),
                            ramp_to_bpm: ramp_to_bpm.map(semantic_tempo_bpm),
                        },
                        frame: ((fermata_warp_secs(secs, &holds) - origin_secs).max(0.0)
                            * f64::from(sample_rate_hz))
                        .round() as u64,
                        source: None,
                        measure: Some(address.clone()),
                    });
                }
            }
            if part_index == 0
                && let Some(marker) = &measure.navigation
            {
                events.push(OfflineRenderSemanticFrameEvent {
                    kind: OfflineRenderSemanticEventKind::Navigation {
                        marker: marker.clone(),
                    },
                    frame,
                    source: None,
                    measure: Some(address.clone()),
                });
            }
            if let Some(instrument) = &measure.instrument_change {
                events.push(OfflineRenderSemanticFrameEvent {
                    kind: OfflineRenderSemanticEventKind::InstrumentChange {
                        instrument_id: instrument.id.clone(),
                        channel: instrument.midi_channel,
                        program: instrument.midi_program,
                        transpose_semitones: instrument.transpose_semitones,
                    },
                    frame,
                    source: None,
                    measure: Some(address.clone()),
                });
            }
            for (staff_index, event) in part
                .staves
                .iter()
                .enumerate()
                .filter_map(|(staff_index, staff)| {
                    staff
                        .measures
                        .get(time.measure)
                        .map(|measure| (staff_index, measure))
                })
                .flat_map(|(staff_index, measure)| {
                    measure
                        .timed_pedals
                        .iter()
                        .map(move |event| (staff_index, event))
                })
            {
                if !event.position_beats.is_finite()
                    || event.position_beats < 0.0
                    || event.position_beats > time.beats
                {
                    continue;
                }
                let secs = time.start_secs + time.tempo.seconds(time.beats, event.position_beats);
                events.push(OfflineRenderSemanticFrameEvent {
                    kind: OfflineRenderSemanticEventKind::Pedal { down: event.down },
                    frame: ((fermata_warp_secs(secs, &holds) - origin_secs).max(0.0)
                        * f64::from(sample_rate_hz))
                    .round() as u64,
                    source: None,
                    measure: Some(OfflineRenderMeasureAddress {
                        part: part_index,
                        staff: staff_index,
                        measure: time.measure,
                    }),
                });
            }
            let start_tick = tick_starts[time.measure];
            let end_tick = start_tick.saturating_add((time.beats * 480.0).round() as u64);
            for control in &part.midi_control_changes {
                if control.tick < start_tick || control.tick >= end_tick {
                    continue;
                }
                let local_beats = (control.tick - start_tick) as f64 / 480.0;
                let secs = time.start_secs + time.tempo.seconds(time.beats, local_beats);
                events.push(OfflineRenderSemanticFrameEvent {
                    kind: OfflineRenderSemanticEventKind::Controller {
                        channel: control.channel,
                        controller: control.controller,
                        value: control.value,
                    },
                    frame: ((fermata_warp_secs(secs, &holds) - origin_secs).max(0.0)
                        * f64::from(sample_rate_hz))
                    .round() as u64,
                    source: None,
                    measure: Some(address.clone()),
                });
            }
            for bend in &part.midi_pitch_bends {
                if bend.tick < start_tick || bend.tick >= end_tick {
                    continue;
                }
                let local_beats = (bend.tick - start_tick) as f64 / 480.0;
                let secs = time.start_secs + time.tempo.seconds(time.beats, local_beats);
                events.push(OfflineRenderSemanticFrameEvent {
                    kind: OfflineRenderSemanticEventKind::PitchBend {
                        channel: bend.channel,
                        value: bend.value,
                    },
                    frame: ((fermata_warp_secs(secs, &holds) - origin_secs).max(0.0)
                        * f64::from(sample_rate_hz))
                    .round() as u64,
                    source: None,
                    measure: Some(address.clone()),
                });
            }
            for program in &part.midi_program_changes {
                if program.tick < start_tick || program.tick >= end_tick {
                    continue;
                }
                let local_beats = (program.tick - start_tick) as f64 / 480.0;
                let secs = time.start_secs + time.tempo.seconds(time.beats, local_beats);
                events.push(OfflineRenderSemanticFrameEvent {
                    kind: OfflineRenderSemanticEventKind::ProgramChange {
                        channel: program.channel,
                        program: program.program,
                    },
                    frame: ((fermata_warp_secs(secs, &holds) - origin_secs).max(0.0)
                        * f64::from(sample_rate_hz))
                    .round() as u64,
                    source: None,
                    measure: Some(address.clone()),
                });
            }
            for aftertouch in &part.midi_aftertouch {
                if aftertouch.tick < start_tick || aftertouch.tick >= end_tick {
                    continue;
                }
                let local_beats = (aftertouch.tick - start_tick) as f64 / 480.0;
                let secs = time.start_secs + time.tempo.seconds(time.beats, local_beats);
                events.push(OfflineRenderSemanticFrameEvent {
                    kind: OfflineRenderSemanticEventKind::Aftertouch {
                        channel: aftertouch.channel,
                        key: aftertouch.key,
                        value: aftertouch.value,
                    },
                    frame: ((fermata_warp_secs(secs, &holds) - origin_secs).max(0.0)
                        * f64::from(sample_rate_hz))
                    .round() as u64,
                    source: None,
                    measure: Some(address.clone()),
                });
            }
        }
    }
    events.sort_by_key(|event| event.frame);
}
