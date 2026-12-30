//! Turns a render manifest into timed synthesizer actions.
use super::*;

/// Rejects a schedule this synthesizer cannot play.
fn validate(
    manifest: &OfflineRenderManifest,
    soundfont_bytes: &[u8],
    options: &SynthOptions,
) -> Result<(), Error> {
    manifest.validate().map_err(|_| Error::InvalidEvent)?;
    if !(16_000..=192_000).contains(&manifest.sample_rate_hz) {
        return Err(Error::UnsupportedOfflineFeature("full SF2 sample rate"));
    }
    if manifest.frame_events.len() != manifest.events.len() {
        return Err(Error::UnsupportedOfflineFeature(
            "legacy schedule without frame events",
        ));
    }
    if soundfont_bytes.len() > MAX_ASSET_BYTES {
        return Err(Error::TooLarge(soundfont_bytes.len()));
    }
    read_presets(soundfont_bytes, MAX_ASSET_BYTES)?;
    if !options.sf3 && sample_format(soundfont_bytes) != SoundFontFormat::Sf2 {
        return Err(Error::UnsupportedOfflineFeature("SF3 sample decoding"));
    }
    for action in &manifest.semantic_events {
        if matches!(
            action.kind,
            OfflineRenderSemanticEventKind::Aftertouch { .. }
        ) {
            return Err(Error::UnsupportedOfflineFeature("MIDI automation"));
        }
    }
    Ok(())
}

/// The MIDI channel of each voice lane, and the channels spoken for so far.
#[derive(Default)]
struct Channels {
    used: BTreeSet<u16>,
    lane: BTreeMap<(usize, usize, usize, u8), u16>,
    part: BTreeMap<usize, BTreeSet<u16>>,
    midi: BTreeMap<(usize, u8), BTreeSet<u16>>,
}

fn assign_lanes(manifest: &OfflineRenderManifest, limit: u16) -> Result<Channels, Error> {
    // Isolate voices so an overlapping unison's note-off cannot release another voice.
    // Reserve every authored channel before assigning spare channels to duplicate lanes.
    let mut lanes = BTreeSet::<(usize, usize, usize, u8)>::new();
    for frame_event in &manifest.frame_events {
        let event = &frame_event.event;
        if frame_event.duration_frames == 0 {
            continue;
        }
        if event.channel >= 16 {
            return Err(Error::UnsupportedOfflineFeature("MIDI channel"));
        }
        let lane = (
            event.part_index,
            event.source.as_ref().map_or(0, |source| source.staff),
            event.source.as_ref().map_or(0, |source| source.voice),
            event.channel,
        );
        lanes.insert(lane);
    }
    let reserved = lanes
        .iter()
        .map(|lane| u16::from(lane.3))
        .collect::<BTreeSet<_>>();
    let mut used = BTreeSet::new();
    let mut lane_channels = BTreeMap::new();
    let mut part_channels = BTreeMap::<usize, BTreeSet<u16>>::new();
    let mut midi_channels = BTreeMap::<(usize, u8), BTreeSet<u16>>::new();
    for lane in lanes {
        let requested = lane.3;
        let channel = if used.insert(u16::from(requested)) {
            u16::from(requested)
        } else {
            let percussion = requested == 9;
            let spare = spare_channel(
                |channel| reserved.contains(&channel) || used.contains(&channel),
                percussion,
                limit,
            )
            .ok_or(Error::UnsupportedOfflineFeature(if percussion {
                "multiple percussion voices"
            } else {
                "too many MIDI voice lanes"
            }))?;
            used.insert(spare);
            spare
        };
        lane_channels.insert(lane, channel);
        part_channels.entry(lane.0).or_default().insert(channel);
        midi_channels
            .entry((lane.0, requested))
            .or_default()
            .insert(channel);
    }
    Ok(Channels {
        used,
        lane: lane_channels,
        part: part_channels,
        midi: midi_channels,
    })
}

/// Each part and channel's program changes, ordered by frame.
type ProgramChanges = BTreeMap<(usize, u8), Vec<(u64, u8)>>;

fn program_timeline(manifest: &OfflineRenderManifest) -> Result<ProgramChanges, Error> {
    // them before note actions: each note-on below normally selects its score
    // program, which would otherwise immediately undo an authored change.
    let mut program_changes = ProgramChanges::new();
    for semantic in &manifest.semantic_events {
        let OfflineRenderSemanticEventKind::ProgramChange { channel, program } = semantic.kind
        else {
            continue;
        };
        if channel >= 16 || program >= 128 {
            return Err(Error::InvalidEvent);
        }
        let part = semantic
            .source
            .as_ref()
            .map(|source| source.part)
            .or_else(|| semantic.measure.as_ref().map(|measure| measure.part))
            .ok_or(Error::UnsupportedOfflineFeature("unrouted MIDI automation"))?;
        program_changes
            .entry((part, channel))
            .or_default()
            .push((semantic.frame, program));
    }
    for changes in program_changes.values_mut() {
        changes.sort_by_key(|(frame, _)| *frame);
    }
    Ok(program_changes)
}

/// Turns the schedule's notes and controllers into synthesizer actions.
struct Scheduler<'a> {
    manifest: &'a OfflineRenderManifest,
    frames: usize,
    limit: u16,
    bend_step: usize,
    pedal_spans: BTreeMap<usize, Vec<(usize, usize)>>,
    program_changes: ProgramChanges,
    expressions: BTreeMap<usize, &'a acorde_core::PitchExpression>,
    swells: BTreeMap<usize, NoteSwell>,
    /// Authored expression control wins over hairpins.
    authored_expression: bool,
    reed_voices: BTreeMap<usize, Patch>,
    channels: Channels,
    presets: Presets,
    actions: BTreeMap<usize, Vec<Action>>,
    // Channels lent to one moving note at a time, with the frame each becomes free.
    expression_channels: BTreeMap<u16, usize>,
    // Swelling notes by (part, start, end, program, from, to), so a chord shares a channel.
    swell_channels: BTreeMap<(usize, usize, usize, u8, u8, u8), u16>,
    active_keys: BTreeMap<(u16, u8), usize>,
    collision_channels: BTreeMap<(usize, u8), BTreeSet<u16>>,
}

impl<'a> Scheduler<'a> {
    fn new(
        manifest: &'a OfflineRenderManifest,
        options: &SynthOptions,
        frames: usize,
        limit: u16,
        presets: Presets,
    ) -> Result<Self, Error> {
        let pedal_spans = pedal_intervals(manifest)?;
        let channels = assign_lanes(manifest, limit)?;
        let program_changes = program_timeline(manifest)?;
        let expressions: BTreeMap<usize, &acorde_core::PitchExpression> = manifest
            .pitch_expressions
            .iter()
            .map(|entry| (entry.event_index, &entry.expression))
            .collect();
        let swells: BTreeMap<usize, NoteSwell> = options
            .swells
            .iter()
            .map(|swell| (swell.event_index, *swell))
            .collect();
        let authored_expression = manifest.semantic_events.iter().any(|semantic| {
            matches!(
                semantic.kind,
                OfflineRenderSemanticEventKind::Controller { controller: 11, .. }
            )
        });
        let reed_voices: BTreeMap<usize, Patch> = options
            .free_reeds
            .iter()
            .map(|voice| {
                (
                    voice.event_index,
                    Patch {
                        kind: voice.kind,
                        low: voice.low,
                        middle: voice.middle.min(3),
                        high: voice.high,
                    },
                )
            })
            .collect();
        Ok(Self {
            manifest,
            frames,
            limit,
            bend_step: (manifest.sample_rate_hz as usize / 200).max(8),
            pedal_spans,
            program_changes,
            expressions,
            swells,
            authored_expression,
            reed_voices,
            channels,
            presets,
            actions: BTreeMap::new(),
            expression_channels: BTreeMap::new(),
            swell_channels: BTreeMap::new(),
            active_keys: BTreeMap::new(),
            collision_channels: BTreeMap::new(),
        })
    }

    fn notes(&mut self) -> Result<(), Error> {
        let manifest = self.manifest;
        let mut frame_events = manifest.frame_events.iter().enumerate().collect::<Vec<_>>();
        frame_events.sort_by_key(|(_, event)| (event.start_frame, event.end_frame));
        for (event_index, frame_event) in frame_events {
            if frame_event.duration_frames != 0 {
                self.note(event_index, frame_event)?;
            }
        }
        Ok(())
    }

    /// The voice lane's channel, or a spare one while its key is still sounding there.
    fn free_channel(
        &mut self,
        event: &acorde_core::PlaybackEvent,
        base_channel: u16,
        start: usize,
    ) -> Result<u16, Error> {
        let Self {
            active_keys,
            collision_channels,
            channels:
                Channels {
                    used,
                    part: part_channels,
                    midi: midi_channels,
                    ..
                },
            limit,
            ..
        } = self;
        let limit = *limit;
        let collides = |channel: u16| {
            active_keys
                .get(&(channel, event.pitch_midi))
                .is_some_and(|previous_end| start < *previous_end)
        };
        Ok(if collides(base_channel) {
            let percussion = base_channel % 16 == 9;
            if let Some(&spare) = collision_channels
                .get(&(event.part_index, event.channel))
                .and_then(|channels| channels.iter().find(|&&channel| !collides(channel)))
            {
                spare
            } else {
                let spare = spare_channel(|channel| used.contains(&channel), percussion, limit)
                    .ok_or(Error::UnsupportedOfflineFeature(if percussion {
                        "overlapping percussion pitch"
                    } else {
                        "too many overlapping score voices"
                    }))?;
                used.insert(spare);
                collision_channels
                    .entry((event.part_index, event.channel))
                    .or_default()
                    .insert(spare);
                part_channels
                    .entry(event.part_index)
                    .or_default()
                    .insert(spare);
                midi_channels
                    .entry((event.part_index, event.channel))
                    .or_default()
                    .insert(spare);
                spare
            }
        } else {
            base_channel
        })
    }

    /// A moving note bends a channel of its own, so other notes keep their pitch.
    /// Returns the channel and whether one was lent.
    fn lend_channel(
        &mut self,
        part: usize,
        channel: u16,
        start: usize,
        end: usize,
        moving: bool,
    ) -> (u16, bool) {
        let Self {
            expression_channels,
            channels:
                Channels {
                    used,
                    part: part_channels,
                    ..
                },
            limit,
            ..
        } = self;
        let limit = *limit;
        let mut lent = false;
        let channel = match moving {
            true if channel % 16 != 9 => {
                let free = expression_channels
                    .iter()
                    .find(|(_, free_at)| **free_at <= start)
                    .map(|(channel, _)| *channel)
                    .or_else(|| spare_channel(|channel| used.contains(&channel), false, limit));
                match free {
                    Some(spare) => {
                        used.insert(spare);
                        expression_channels.insert(spare, end);
                        part_channels.entry(part).or_default().insert(spare);
                        lent = true;
                        spare
                    }
                    None => channel,
                }
            }
            _ => channel,
        };
        (channel, lent)
    }

    fn bend(
        &mut self,
        expression: &acorde_core::PitchExpression,
        duration_secs: f64,
        channel: u16,
        lent: bool,
        (start, end): (usize, usize),
    ) {
        let (manifest, bend_step) = (self.manifest, self.bend_step);
        let actions = &mut self.actions;
        let rate = f64::from(manifest.sample_rate_hz);
        let mut offsets: Vec<usize> = (0..end - start).step_by(bend_step).collect();
        offsets.extend(
            expression
                .breakpoints(duration_secs)
                .map(|secs| (secs * rate).round() as usize)
                .filter(|offset| *offset < end - start),
        );
        offsets.sort_unstable();
        offsets.dedup();
        let mut last = None;
        for offset in offsets {
            let value = bend_value(expression.cents_at(offset as f64 / rate));
            if last != Some(value) {
                last = Some(value);
                actions
                    .entry(start + offset)
                    .or_default()
                    .push(Action::PitchBend { channel, value });
            }
        }
        if !lent {
            actions
                .entry(end)
                .or_default()
                .push(Action::PitchBend { channel, value: 0 });
        }
    }

    /// Gives a swelling note a channel whose expression follows the hairpin, when one
    /// can be spared; the note is then struck at the loudest point.
    fn swell(
        &mut self,
        event: &acorde_core::PlaybackEvent,
        swell: NoteSwell,
        (start, end): (usize, usize),
        program: u8,
        mut channel: u16,
    ) -> (u16, u8) {
        let Self {
            manifest,
            bend_step,
            expression_channels,
            swell_channels,
            active_keys,
            actions,
            channels:
                Channels {
                    used,
                    part: part_channels,
                    ..
                },
            limit,
            ..
        } = self;
        let (limit, bend_step) = (*limit, *bend_step);
        let mut velocity = event.velocity;
        let key = (
            event.part_index,
            start,
            end,
            program,
            swell.from_velocity,
            swell.to_velocity,
        );
        let shared = swell_channels
            .get(&key)
            .copied()
            .filter(|&shared| !active_keys.contains_key(&(shared, event.pitch_midi)));
        let free = shared.or_else(|| {
            expression_channels
                .iter()
                .find(|(_, free_at)| **free_at <= start)
                .map(|(channel, _)| *channel)
                .or_else(|| spare_channel(|channel| used.contains(&channel), false, limit))
        });
        // Without a channel to spare the note simply keeps its attack level.
        if let Some(free) = free {
            used.insert(free);
            // Held back a second so the next note does not change a ringing release.
            expression_channels.insert(free, end + manifest.sample_rate_hz as usize);
            part_channels
                .entry(event.part_index)
                .or_default()
                .insert(free);
            swell_channels.insert(key, free);
            channel = free;
            // The key is struck at the loudest point and expression scales it down.
            let peak = swell.from_velocity.max(swell.to_velocity);
            velocity = scaled(event.velocity, peak, swell.from_velocity);
            if shared.is_none() {
                let ratio =
                    |level: f64| (level / f64::from(peak) * 127.0).round().clamp(1.0, 127.0) as u8;
                let span = (end - start) as f64;
                let (from, to) = (f64::from(swell.from_velocity), f64::from(swell.to_velocity));
                let mut last = None;
                for offset in (0..end - start).step_by(bend_step) {
                    let value = ratio(from + (to - from) * offset as f64 / span);
                    if last != Some(value) {
                        last = Some(value);
                        actions
                            .entry(start + offset)
                            .or_default()
                            .push(Action::Controller {
                                channel,
                                controller: 11,
                                value,
                            });
                    }
                }
                // The release keeps the final level; the next note restores it.
            }
        }
        (channel, velocity)
    }

    fn note(
        &mut self,
        event_index: usize,
        frame_event: &acorde_core::OfflineRenderFrameEvent,
    ) -> Result<(), Error> {
        let event = &frame_event.event;
        let lane = (
            event.part_index,
            event.source.as_ref().map_or(0, |source| source.staff),
            event.source.as_ref().map_or(0, |source| source.voice),
            event.channel,
        );
        let &base_channel = self.channels.lane.get(&lane).ok_or(Error::InvalidEvent)?;
        let expression = self.expressions.get(&event_index).copied();
        // Pitch motion is realized below. Ornaments must already be played out by the
        // schedule's realization profile; a plain note would misrepresent them.
        if (expression.is_none() && event.pitch_midi_cents != i32::from(event.pitch_midi) * 100)
            || event.articulations.iter().any(|mark| {
                matches!(
                    mark,
                    Articulation::Trill
                        | Articulation::Shake
                        | Articulation::Mordent
                        | Articulation::InvertedMordent
                        | Articulation::Turn
                        | Articulation::InvertedTurn
                        | Articulation::Tremolo(_)
                )
            })
        {
            return Err(Error::UnsupportedOfflineFeature(
                "unrealized note expression",
            ));
        }
        let start = usize::try_from(frame_event.start_frame).map_err(|_| Error::InvalidEvent)?;
        let end = usize::try_from(frame_event.end_frame).map_err(|_| Error::InvalidEvent)?;
        if end > self.frames || start >= end {
            return Err(Error::InvalidEvent);
        }
        if event.pedal
            && !self
                .pedal_spans
                .get(&event.part_index)
                .is_some_and(|spans| spans.iter().any(|(down, up)| *down <= start && start < *up))
        {
            return Err(Error::UnsupportedOfflineFeature(
                "pedal without routed span",
            ));
        }
        let channel = self.free_channel(event, base_channel, start)?;
        let (channel, lent) =
            self.lend_channel(event.part_index, channel, start, end, expression.is_some());
        if let Some(expression) = expression.filter(|_| channel % 16 != 9) {
            self.bend(expression, event.duration_secs, channel, lent, (start, end));
        }
        let program = self
            .program_changes
            .get(&(event.part_index, event.channel))
            .and_then(|changes| {
                changes
                    .get(
                        changes
                            .partition_point(|(frame, _)| *frame <= frame_event.start_frame)
                            .checked_sub(1)?,
                    )
                    .map(|(_, program)| *program)
            })
            .unwrap_or(event.program);
        let bank = if channel % 16 == 9 { 128 } else { 0 };
        let reed = self
            .reed_voices
            .get(&event_index)
            .copied()
            .filter(|_| bank == 0);
        // A reed note needs no preset from the SoundFont.
        let program = match reed {
            Some(_) => program,
            None => self.presets.resolve(bank, program)?,
        };
        let mut velocity = event.velocity;
        let mut channel = channel;
        let swell = self.swells.get(&event_index).copied().filter(|_| {
            !lent && bank == 0 && !self.authored_expression && (reed.is_some() || sustains(program))
        });
        if let Some(swell) = swell {
            (channel, velocity) = self.swell(event, swell, (start, end), program, channel);
        }
        if !self.swells.is_empty()
            && !self.authored_expression
            && channel % 16 != 9
            && swell.is_none()
        {
            self.actions
                .entry(start)
                .or_default()
                .push(Action::Controller {
                    channel,
                    controller: 11,
                    value: 127,
                });
        }
        self.active_keys.insert((channel, event.pitch_midi), end);
        self.actions.entry(start).or_default().push(Action::NoteOn {
            channel,
            program,
            key: event.pitch_midi,
            velocity,
            part: event.part_index,
            reed,
        });
        self.actions.entry(end).or_default().push(Action::NoteOff {
            channel,
            key: event.pitch_midi,
        });
        Ok(())
    }

    /// Routes the imported controllers, bends and program changes to their channels.
    fn automation(&mut self) -> Result<(), Error> {
        let Self {
            manifest,
            presets,
            pedal_spans,
            actions,
            channels:
                Channels {
                    midi: midi_channels,
                    ..
                },
            frames,
            ..
        } = self;
        let frames = *frames;
        for semantic in &manifest.semantic_events {
            let (authored_channel, action) = match semantic.kind {
                OfflineRenderSemanticEventKind::Controller {
                    channel,
                    controller,
                    value,
                } => {
                    if !matches!(controller, 1 | 7 | 10 | 11 | 64) || value > 127 {
                        return Err(Error::UnsupportedOfflineFeature("MIDI controller"));
                    }
                    (
                        channel,
                        Action::Controller {
                            channel: 0,
                            controller,
                            value,
                        },
                    )
                }
                OfflineRenderSemanticEventKind::PitchBend { channel, value } => {
                    if !(-8192..=8191).contains(&value) {
                        return Err(Error::InvalidEvent);
                    }
                    (channel, Action::PitchBend { channel: 0, value })
                }
                OfflineRenderSemanticEventKind::ProgramChange { channel, program } => {
                    let bank = if channel == 9 { 128 } else { 0 };
                    let program = presets.resolve(bank, program)?;
                    (
                        channel,
                        Action::ProgramChange {
                            channel: 0,
                            program,
                        },
                    )
                }
                _ => continue,
            };
            let part = semantic
                .source
                .as_ref()
                .map(|source| source.part)
                .or_else(|| semantic.measure.as_ref().map(|measure| measure.part))
                .ok_or(Error::UnsupportedOfflineFeature("unrouted MIDI automation"))?;
            if matches!(action, Action::Controller { controller: 64, .. })
                && pedal_spans
                    .get(&part)
                    .is_some_and(|spans| !spans.is_empty())
            {
                return Err(Error::UnsupportedOfflineFeature(
                    "duplicate sustain controller",
                ));
            }
            let routed = midi_channels
                .get(&(part, authored_channel))
                .ok_or(Error::UnsupportedOfflineFeature("unrouted MIDI automation"))?;
            let frame = usize::try_from(semantic.frame).map_err(|_| Error::InvalidEvent)?;
            if frame < frames {
                for &channel in routed {
                    let routed_action = match action {
                        Action::Controller {
                            controller, value, ..
                        } => Action::Controller {
                            channel,
                            controller,
                            value,
                        },
                        Action::PitchBend { value, .. } => Action::PitchBend { channel, value },
                        Action::ProgramChange { program, .. } => {
                            Action::ProgramChange { channel, program }
                        }
                        _ => unreachable!("only MIDI automation actions are routed"),
                    };
                    actions.entry(frame).or_default().push(routed_action);
                }
            }
        }
        Ok(())
    }

    fn pedals(&mut self) -> Result<(), Error> {
        let Self {
            pedal_spans,
            actions,
            channels:
                Channels {
                    part: part_channels,
                    ..
                },
            frames,
            ..
        } = self;
        let frames = *frames;
        for (&part, spans) in pedal_spans.iter() {
            let Some(channels) = part_channels.get(&part) else {
                return Err(Error::UnsupportedOfflineFeature("pedal part without notes"));
            };
            for &(down, up) in spans {
                for (frame, pressed) in [(down, true), (up, false)] {
                    if frame < frames {
                        for &channel in channels {
                            actions.entry(frame).or_default().push(Action::Pedal {
                                channel,
                                down: pressed,
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// The synthesizer count the channels need, with each melodic channel's bend range set.
fn set_up_synths(used: &BTreeSet<u16>, actions: &mut BTreeMap<usize, Vec<Action>>) -> u16 {
    let synth_count = used.iter().max().map_or(1, |&channel| channel / 16 + 1);
    // Every melodic channel bends over two octaves, the range realized expressions use.
    let mut setup = Vec::new();
    for channel in (0..16 * synth_count).filter(|channel| channel % 16 != 9) {
        for (controller, value) in [(101, 0), (100, 0), (6, BEND_RANGE_SEMITONES), (38, 0)] {
            setup.push(Action::Controller {
                channel,
                controller,
                value,
            });
        }
    }
    actions.entry(0).or_default().splice(0..0, setup);
    synth_count
}

/// The synthesizers, loading a rebuilt SoundFont when the sound needs one.
fn build_synths(
    manifest: &OfflineRenderManifest,
    soundfont_bytes: &[u8],
    options: &SynthOptions,
    actions: &BTreeMap<usize, Vec<Action>>,
    patches: &Patches,
    synth_count: u16,
) -> Result<Vec<Synthesizer>, Error> {
    let rebuilt = if options.high_quality || options.sf3 || !patches.is_empty() {
        let mut wanted = Wanted::new();
        for action in actions.values().flatten() {
            if let Action::NoteOn {
                channel,
                program,
                key,
                velocity,
                reed: None,
                ..
            } = *action
            {
                let bank = if channel % 16 == 9 { 128 } else { 0 };
                wanted
                    .entry((bank, u16::from(program)))
                    .or_default()
                    .entry(key)
                    .or_default()
                    .insert(velocity);
            }
        }
        Some(
            match prepare_soundfont(soundfont_bytes, &wanted, options.high_quality, patches) {
                // A full orchestra may only fit without oversampling.
                Err(Error::SampleTooLarge(_)) if options.high_quality => {
                    prepare_soundfont(soundfont_bytes, &wanted, false, patches)?
                }
                prepared => prepared?,
            },
        )
    } else {
        None
    };
    let sound_font = Arc::new(
        SoundFont::new(&mut Cursor::new(
            rebuilt.as_deref().unwrap_or(soundfont_bytes),
        ))
        .map_err(|error| Error::Decode(error.to_string()))?,
    );
    let mut settings = SynthesizerSettings::new(manifest.sample_rate_hz as i32);
    settings.block_size = 8;
    settings.maximum_polyphony = MAX_POLYPHONY;
    settings.enable_reverb_and_chorus = false;
    (0..synth_count)
        .map(|_| {
            Synthesizer::new(&sound_font, &settings)
                .map_err(|error| Error::Decode(error.to_string()))
        })
        .collect()
}

pub(super) fn prepare(
    manifest: &OfflineRenderManifest,
    soundfont_bytes: &[u8],
    options: &SynthOptions,
) -> Result<Prepared, Error> {
    validate(manifest, soundfont_bytes, options)?;
    let frames = usize::try_from(manifest.duration_frames).map_err(|_| Error::InvalidEvent)?;
    let presets = Presets {
        available: available_presets(soundfont_bytes)?,
        substitute: options.substitute_missing_presets,
        substitutions: Vec::new(),
    };
    let limit = if options.unlimited_voices {
        16 * MAX_SYNTHS
    } else {
        16
    };
    let mut scheduler = Scheduler::new(manifest, options, frames, limit, presets)?;
    scheduler.notes()?;
    scheduler.automation()?;
    scheduler.pedals()?;
    let mut actions = scheduler.actions;
    let synth_count = set_up_synths(&scheduler.channels.used, &mut actions);
    let patches = assign_reed_programs(&mut actions);
    let synths = build_synths(
        manifest,
        soundfont_bytes,
        options,
        &actions,
        &patches,
        synth_count,
    )?;
    Ok(Prepared {
        synths,
        actions,
        frames,
        substitutions: scheduler.presets.substitutions,
    })
}
