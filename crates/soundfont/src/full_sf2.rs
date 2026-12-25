//! Full SF2 synthesis on the core's frame schedule, using RustySynth.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
    sync::Arc,
};

use acorde_core::{
    Articulation, OfflineRenderFormat, OfflineRenderManifest, OfflineRenderSemanticEventKind,
};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

use crate::{
    Error, MAX_ASSET_BYTES, MAX_OFFLINE_WAV_BYTES, MAX_POLYPHONY, SoundFontFormat, load,
    offline::pedal_intervals,
};

#[derive(Clone, Copy)]
enum Action {
    NoteOff {
        channel: u8,
        key: u8,
    },
    Pedal {
        channel: u8,
        down: bool,
    },
    Controller {
        channel: u8,
        controller: u8,
        value: u8,
    },
    PitchBend {
        channel: u8,
        value: i16,
    },
    ProgramChange {
        channel: u8,
        program: u8,
    },
    NoteOn {
        channel: u8,
        program: u8,
        key: u8,
        velocity: u8,
        /// Score part the note belongs to; `METRONOME` for click events.
        part: usize,
    },
}

/// The part index playback gives metronome clicks.
const METRONOME: usize = usize::MAX;

impl Action {
    fn priority(self) -> u8 {
        match self {
            // A pedal change at one frame releases the old pedal before
            // pressing it again; the new pedal then catches note-offs here.
            Self::Pedal { down: false, .. } => 0,
            Self::Pedal { down: true, .. } => 1,
            Self::NoteOff { .. } => 2,
            Self::Controller {
                controller: 64,
                value,
                ..
            } if value >= 64 => 1,
            Self::Controller { controller: 64, .. } => 0,
            Self::Controller { .. } | Self::PitchBend { .. } | Self::ProgramChange { .. } => 3,
            Self::NoteOn { .. } => 4,
        }
    }
}

/// Render a score with the complete SF2 generator and filter path provided by RustySynth.
///
/// Acorde owns the exact frame schedule, validation, output bound, and PCM16 encoding. The
/// synthesizer runs in eight-frame blocks (its minimum), so an attack or release at an arbitrary
/// score frame can affect the output up to seven frames later. Reverb and chorus are disabled to
/// make note timing and the release tail deterministic. This path requires 16–192 kHz.
pub fn render_offline_wav_full_sf2(
    manifest: &OfflineRenderManifest,
    soundfont_bytes: &[u8],
) -> Result<Vec<u8>, Error> {
    if manifest.format != OfflineRenderFormat::Wav {
        return Err(Error::UnsupportedOfflineFeature("audio format"));
    }
    if !(1..=2).contains(&manifest.channels) {
        return Err(Error::UnsupportedOfflineFeature("output channel count"));
    }
    let frames = usize::try_from(manifest.duration_frames)
        .map_err(|_| Error::OfflineOutputTooLarge(MAX_OFFLINE_WAV_BYTES))?;
    let channels = usize::from(manifest.channels);
    let pcm_bytes = frames
        .checked_mul(channels)
        .and_then(|samples| samples.checked_mul(2))
        .ok_or(Error::OfflineOutputTooLarge(MAX_OFFLINE_WAV_BYTES))?;
    if pcm_bytes > MAX_OFFLINE_WAV_BYTES - 44 {
        return Err(Error::OfflineOutputTooLarge(MAX_OFFLINE_WAV_BYTES));
    }
    let mut player = ScheduledSynth::new(manifest, soundfont_bytes)?;
    let mut wav = Vec::with_capacity(44 + pcm_bytes);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + pcm_bytes as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&u16::from(manifest.channels).to_le_bytes());
    wav.extend_from_slice(&manifest.sample_rate_hz.to_le_bytes());
    wav.extend_from_slice(
        &(manifest.sample_rate_hz * u32::from(manifest.channels) * 2).to_le_bytes(),
    );
    wav.extend_from_slice(&(u16::from(manifest.channels) * 2).to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm_bytes as u32).to_le_bytes());
    let mut left = [0.0_f32; 4096];
    let mut right = [0.0_f32; 4096];
    let mut block = [0_u8; 4096 * 4];
    loop {
        let count = player.render(&mut left, &mut right);
        if count == 0 {
            break;
        }
        let (left, right) = (&left[..count], &right[..count]);
        // Folded rather than short-circuited, so the check is vectorized.
        let finite = left
            .iter()
            .chain(right)
            .fold(true, |finite, sample| finite & sample.is_finite());
        if !finite {
            return Err(Error::Decode("non-finite SF2 synthesis output".into()));
        }
        // One write per block: converting and appending sample by sample cost as much
        // as a sixth of the whole render.
        let samples = left.iter().zip(right);
        if channels == 1 {
            for (out, (&l, &r)) in block.chunks_exact_mut(2).zip(samples) {
                out.copy_from_slice(&to_pcm((l + r) * 0.5).to_le_bytes());
            }
        } else {
            for (out, (&l, &r)) in block.as_chunks_mut::<4>().0.iter_mut().zip(samples) {
                let ([a, b], [c, d]) = (to_pcm(l).to_le_bytes(), to_pcm(r).to_le_bytes());
                *out = [a, b, c, d];
            }
        }
        wav.extend_from_slice(&block[..count * channels * 2]);
    }
    Ok(wav)
}

/// Scale a finite sample to 16-bit PCM, rounding half away from zero like
/// [`f32::round`] but without its libm call.
fn to_pcm(sample: f32) -> i16 {
    let scaled = (sample * 32767.0).clamp(-32768.0, 32767.0);
    let whole = scaled as i32;
    let rest = scaled - whole as f32;
    (whole + i32::from(rest >= 0.5) - i32::from(rest <= -0.5)) as i16
}

/// A full-SF2 synthesizer driven by an offline render schedule, rendered block by block.
///
/// This is the engine behind [`render_offline_wav_full_sf2`], exposed for hosts that play the
/// schedule live (for example a browser audio callback) and need to seek.
pub struct ScheduledSynth {
    synth: Synthesizer,
    /// Actions by frame, each list already in application order.
    actions: Vec<(usize, Vec<Action>)>,
    next_action: usize,
    /// Position in schedule frames; fractional when the playback rate is not 1.
    position: f64,
    frames: usize,
    sample_rate: u32,
    rate: f64,
    /// Played part of the schedule in frames, end exclusive.
    range: (usize, usize),
    looping: bool,
    /// Velocity gain per part (`METRONOME` for clicks); parts not listed play at 1.
    gains: BTreeMap<usize, f32>,
    /// (channel, key, part) of the notes held down.
    held: Vec<(u8, u8, usize)>,
}

impl ScheduledSynth {
    /// Prepare a synthesizer for `manifest`. The manifest's channel count and format are not
    /// used: output is always stereo `f32`.
    pub fn new(manifest: &OfflineRenderManifest, soundfont_bytes: &[u8]) -> Result<Self, Error> {
        let (synth, actions, frames) = prepare(manifest, soundfont_bytes)?;
        let mut actions: Vec<(usize, Vec<Action>)> = actions.into_iter().collect();
        for (_, list) in &mut actions {
            list.sort_by_key(|action| action.priority());
        }
        Ok(Self {
            synth,
            actions,
            next_action: 0,
            position: 0.0,
            frames,
            sample_rate: manifest.sample_rate_hz,
            rate: 1.0,
            range: (0, frames),
            looping: false,
            gains: BTreeMap::new(),
            held: Vec::new(),
        })
    }

    /// Total frames of the schedule, including the release tail.
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// Output sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The next schedule frame [`Self::render`] produces.
    pub fn position(&self) -> usize {
        self.position as usize
    }

    /// Set the playback speed, 0.25–4 (1.0 is the written tempo). Pitch does not change.
    pub fn set_rate(&mut self, rate: f64) {
        if rate.is_finite() {
            self.rate = rate.clamp(0.25, 4.0);
        }
    }

    /// Play only the schedule frames in `start..end`; `None` restores the whole schedule.
    /// A position outside the range moves to its start.
    pub fn set_range(&mut self, range: Option<(usize, usize)>) {
        let (start, end) = range.unwrap_or((0, self.frames));
        let start = start.min(self.frames);
        self.range = (start, end.clamp(start, self.frames));
        if self.position() < self.range.0 || self.position() >= self.range.1 {
            self.seek(self.range.0);
        }
    }

    /// Start the range again when it ends.
    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    /// Set the velocity gain of one part (0 mutes it). Sounding notes stop when muted;
    /// other changes apply from the next note.
    pub fn set_part_gain(&mut self, part: usize, gain: f32) {
        if !gain.is_finite() {
            return;
        }
        let gain = gain.clamp(0.0, 4.0);
        self.gains.insert(part, gain);
        if gain == 0.0 {
            let synth = &mut self.synth;
            self.held.retain(|&(channel, key, held)| {
                if held == part {
                    synth.note_off(i32::from(channel), i32::from(key));
                }
                held != part
            });
        }
    }

    /// Set the gain of metronome clicks (0 mutes them).
    pub fn set_metronome_gain(&mut self, gain: f32) {
        self.set_part_gain(METRONOME, gain);
    }

    fn perform(&mut self, mut action: Action, sounding: bool) {
        match action {
            Action::NoteOn {
                channel,
                key,
                ref mut velocity,
                part,
                ..
            } => {
                let gain = self.gains.get(&part).copied().unwrap_or(1.0);
                if gain == 0.0 {
                    return;
                }
                if gain != 1.0 {
                    *velocity = (f32::from(*velocity) * gain).round().clamp(1.0, 127.0) as u8;
                }
                if sounding {
                    self.held.push((channel, key, part));
                }
            }
            Action::NoteOff { channel, key } => {
                if let Some(index) = self
                    .held
                    .iter()
                    .position(|&(c, k, _)| c == channel && k == key)
                {
                    self.held.swap_remove(index);
                }
            }
            _ => {}
        }
        apply(&mut self.synth, action, sounding);
    }

    /// Render up to `left.len().min(right.len())` frames and return how many were written;
    /// `0` once the schedule or range has ended. A looping range starts again on the next
    /// call after its end, so one call never crosses the loop point.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) -> usize {
        if self.looping && self.position >= self.range.1 as f64 {
            self.seek(self.range.0);
        }
        let end = self.range.1 as f64;
        let wanted = left.len().min(right.len());
        let mut written = 0;
        while written < wanted && self.position < end {
            while let Some(&(frame, _)) = self.actions.get(self.next_action) {
                if frame as f64 > self.position {
                    break;
                }
                for index in 0..self.actions[self.next_action].1.len() {
                    let action = self.actions[self.next_action].1[index];
                    self.perform(action, true);
                }
                self.next_action += 1;
            }
            let until = self
                .actions
                .get(self.next_action)
                .map_or(end, |(frame, _)| (*frame as f64).min(end));
            let count =
                (((until - self.position) / self.rate).ceil() as usize).clamp(1, wanted - written);
            self.synth.render(
                &mut left[written..written + count],
                &mut right[written..written + count],
            );
            written += count;
            self.position += count as f64 * self.rate;
        }
        written
    }

    /// Move to `frame`. Sounding notes stop; controllers, programs, pedal and bends take the
    /// values they have at that frame, and notes starting there or later play as scheduled.
    pub fn seek(&mut self, frame: usize) {
        let frame = frame.min(self.frames);
        self.synth.reset();
        self.held.clear();
        self.next_action = 0;
        while let Some(&(at, _)) = self.actions.get(self.next_action) {
            if at >= frame {
                break;
            }
            for index in 0..self.actions[self.next_action].1.len() {
                let action = self.actions[self.next_action].1[index];
                self.perform(action, false);
            }
            self.next_action += 1;
        }
        self.position = frame as f64;
    }

    /// Set the synthesizer's master volume (1.0 is the default).
    pub fn set_master_volume(&mut self, volume: f32) {
        self.synth.set_master_volume(volume.clamp(0.0, 4.0));
    }
}

fn apply(synth: &mut Synthesizer, action: Action, sounding: bool) {
    match action {
        Action::NoteOff { channel, key } => {
            if sounding {
                synth.note_off(i32::from(channel), i32::from(key))
            }
        }
        Action::Pedal { channel, down } => {
            synth.process_midi_message(i32::from(channel), 0xB0, 64, if down { 127 } else { 0 })
        }
        Action::Controller {
            channel,
            controller,
            value,
        } => synth.process_midi_message(
            i32::from(channel),
            0xB0,
            i32::from(controller),
            i32::from(value),
        ),
        Action::PitchBend { channel, value } => {
            let unsigned = i32::from(value) + 8192;
            synth.process_midi_message(i32::from(channel), 0xE0, unsigned & 0x7f, unsigned >> 7);
        }
        Action::ProgramChange { channel, program } => {
            synth.process_midi_message(i32::from(channel), 0xC0, i32::from(program), 0);
        }
        Action::NoteOn {
            channel,
            program,
            key,
            velocity,
            ..
        } => {
            synth.process_midi_message(i32::from(channel), 0xC0, i32::from(program), 0);
            if sounding {
                synth.note_on(i32::from(channel), i32::from(key), i32::from(velocity));
            }
        }
    }
}

type Prepared = (Synthesizer, BTreeMap<usize, Vec<Action>>, usize);

fn prepare(manifest: &OfflineRenderManifest, soundfont_bytes: &[u8]) -> Result<Prepared, Error> {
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
    if load(soundfont_bytes, "acorde-full-sf2-v1")?.format != SoundFontFormat::Sf2 {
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

    let frames = usize::try_from(manifest.duration_frames).map_err(|_| Error::InvalidEvent)?;

    let sound_font = Arc::new(
        SoundFont::new(&mut Cursor::new(soundfont_bytes))
            .map_err(|error| Error::Decode(error.to_string()))?,
    );
    let mut settings = SynthesizerSettings::new(manifest.sample_rate_hz as i32);
    settings.block_size = 8;
    settings.maximum_polyphony = MAX_POLYPHONY;
    settings.enable_reverb_and_chorus = false;
    let synth = Synthesizer::new(&sound_font, &settings)
        .map_err(|error| Error::Decode(error.to_string()))?;
    let pedal_spans = pedal_intervals(manifest)?;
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
    let reserved = lanes.iter().map(|lane| lane.3).collect::<BTreeSet<_>>();
    let mut used = BTreeSet::new();
    let mut lane_channels = BTreeMap::new();
    let mut part_channels = BTreeMap::<usize, BTreeSet<u8>>::new();
    let mut midi_channels = BTreeMap::<(usize, u8), BTreeSet<u8>>::new();
    for lane in lanes {
        let requested = lane.3;
        let channel = if used.insert(requested) {
            requested
        } else {
            if requested == 9 {
                return Err(Error::UnsupportedOfflineFeature(
                    "multiple percussion voices",
                ));
            }
            let spare = (0..16)
                .find(|channel| {
                    *channel != 9 && !reserved.contains(channel) && !used.contains(channel)
                })
                .ok_or(Error::UnsupportedOfflineFeature(
                    "too many MIDI voice lanes",
                ))?;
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

    // Imported MIDI program changes are a separate semantic timeline. Resolve
    // them before note actions: each note-on below normally selects its score
    // program, which would otherwise immediately undo an authored change.
    let mut program_changes = BTreeMap::<(usize, u8), Vec<(u64, u8)>>::new();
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

    let mut actions = BTreeMap::<usize, Vec<Action>>::new();
    // Every melodic channel bends over two octaves, the range realized expressions use.
    for channel in (0..16u8).filter(|channel| *channel != 9) {
        for (controller, value) in [(101, 0), (100, 0), (6, BEND_RANGE_SEMITONES), (38, 0)] {
            actions.entry(0).or_default().push(Action::Controller {
                channel,
                controller,
                value,
            });
        }
    }
    let expressions: BTreeMap<usize, &acorde_core::PitchExpression> = manifest
        .pitch_expressions
        .iter()
        .map(|entry| (entry.event_index, &entry.expression))
        .collect();
    // Channels lent to one moving note at a time, with the frame each becomes free.
    let mut expression_channels = BTreeMap::<u8, usize>::new();
    let bend_step = (manifest.sample_rate_hz as usize / 200).max(8);
    let mut active_keys = BTreeMap::<(u8, u8), usize>::new();
    let mut collision_channels = BTreeMap::<(usize, u8), BTreeSet<u8>>::new();
    let mut frame_events = manifest.frame_events.iter().enumerate().collect::<Vec<_>>();
    frame_events.sort_by_key(|(_, event)| (event.start_frame, event.end_frame));
    for (event_index, frame_event) in frame_events {
        if frame_event.duration_frames == 0 {
            continue;
        }
        let event = &frame_event.event;
        let lane = (
            event.part_index,
            event.source.as_ref().map_or(0, |source| source.staff),
            event.source.as_ref().map_or(0, |source| source.voice),
            event.channel,
        );
        let &base_channel = lane_channels.get(&lane).ok_or(Error::InvalidEvent)?;
        let expression = expressions.get(&event_index).copied();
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
        if end > frames || start >= end {
            return Err(Error::InvalidEvent);
        }
        if event.pedal
            && !pedal_spans
                .get(&event.part_index)
                .is_some_and(|spans| spans.iter().any(|(down, up)| *down <= start && start < *up))
        {
            return Err(Error::UnsupportedOfflineFeature(
                "pedal without routed span",
            ));
        }
        let collides = |channel: u8| {
            active_keys
                .get(&(channel, event.pitch_midi))
                .is_some_and(|previous_end| start < *previous_end)
        };
        let channel = if collides(base_channel) {
            if base_channel == 9 {
                return Err(Error::UnsupportedOfflineFeature(
                    "overlapping percussion pitch",
                ));
            }
            if let Some(&spare) = collision_channels
                .get(&(event.part_index, event.channel))
                .and_then(|channels| channels.iter().find(|&&channel| !collides(channel)))
            {
                spare
            } else {
                let spare = (0..16)
                    .find(|channel| *channel != 9 && !used.contains(channel))
                    .ok_or(Error::UnsupportedOfflineFeature(
                        "too many overlapping score voices",
                    ))?;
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
        };
        // A moving note bends a channel of its own, so other notes keep their pitch.
        let mut lent = false;
        let channel = match expression {
            Some(_) if channel != 9 => {
                let free = expression_channels
                    .iter()
                    .find(|(_, free_at)| **free_at <= start)
                    .map(|(channel, _)| *channel)
                    .or_else(|| (0..16).find(|channel| *channel != 9 && !used.contains(channel)));
                match free {
                    Some(spare) => {
                        used.insert(spare);
                        expression_channels.insert(spare, end);
                        part_channels
                            .entry(event.part_index)
                            .or_default()
                            .insert(spare);
                        lent = true;
                        spare
                    }
                    None => channel,
                }
            }
            _ => channel,
        };
        if let Some(expression) = expression.filter(|_| channel != 9) {
            let rate = f64::from(manifest.sample_rate_hz);
            let mut offsets: Vec<usize> = (0..end - start).step_by(bend_step).collect();
            offsets.extend(
                expression
                    .breakpoints(event.duration_secs)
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
        active_keys.insert((channel, event.pitch_midi), end);
        let program = program_changes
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
        let bank = if channel == 9 { 128 } else { 0 };
        if !sound_font.get_presets().iter().any(|preset| {
            preset.get_bank_number() == bank && preset.get_patch_number() == i32::from(program)
        }) {
            return Err(Error::PresetNotFound {
                bank: bank as u16,
                program: u16::from(program),
            });
        }
        actions.entry(start).or_default().push(Action::NoteOn {
            channel,
            program,
            key: event.pitch_midi,
            velocity: event.velocity,
            part: event.part_index,
        });
        actions.entry(end).or_default().push(Action::NoteOff {
            channel,
            key: event.pitch_midi,
        });
    }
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
                        channel,
                        controller,
                        value,
                    },
                )
            }
            OfflineRenderSemanticEventKind::PitchBend { channel, value } => {
                if !(-8192..=8191).contains(&value) {
                    return Err(Error::InvalidEvent);
                }
                (channel, Action::PitchBend { channel, value })
            }
            OfflineRenderSemanticEventKind::ProgramChange { channel, program } => {
                let bank = if channel == 9 { 128 } else { 0 };
                if !sound_font.get_presets().iter().any(|preset| {
                    preset.get_bank_number() == bank
                        && preset.get_patch_number() == i32::from(program)
                }) {
                    return Err(Error::PresetNotFound {
                        bank: bank as u16,
                        program: u16::from(program),
                    });
                }
                (channel, Action::ProgramChange { channel, program })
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
    for (part, spans) in pedal_spans {
        let Some(channels) = part_channels.get(&part) else {
            return Err(Error::UnsupportedOfflineFeature("pedal part without notes"));
        };
        for (down, up) in spans {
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

    Ok((synth, actions, frames))
}

/// Pitch-bend range, in semitones, set on every melodic channel before rendering.
const BEND_RANGE_SEMITONES: u8 = 24;

fn bend_value(cents: f64) -> i16 {
    (cents / (f64::from(BEND_RANGE_SEMITONES) * 100.0) * 8192.0)
        .round()
        .clamp(-8192.0, 8191.0) as i16
}

#[cfg(test)]
mod tests {
    use acorde_core::{
        Duration, MidiControlChange, MidiPitchBend, MidiProgramChange, Note, OfflineRenderRequest,
        Pitch, PlaybackOptions, Score, Step, build_offline_render_manifest,
    };

    use super::*;

    const PIANO: &[u8] =
        include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2");

    fn manifest(score: &Score) -> OfflineRenderManifest {
        build_offline_render_manifest(score, &PlaybackOptions::default(), &{
            let mut value = OfflineRenderRequest::default();
            value.sample_rate_hz = 16_000;
            value.channels = 1;
            value
        })
        .expect("frame schedule")
    }

    fn live(notes: usize) -> ScheduledSynth {
        let mut score = Score::new("Live", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = (0..notes)
            .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Quarter))
            .collect();
        ScheduledSynth::new(&manifest(&score), PIANO).expect("synth")
    }

    fn peak(synth: &mut ScheduledSynth) -> (usize, f32) {
        let (mut left, mut right) = (vec![0.0; 1 << 20], vec![0.0; 1 << 20]);
        let frames = synth.render(&mut left, &mut right);
        let peak = left[..frames].iter().fold(0.0_f32, |p, s| p.max(s.abs()));
        (frames, peak)
    }

    #[test]
    fn live_rate_scales_the_rendered_length_and_muting_silences_the_part() {
        let mut synth = live(4);
        let total = synth.frames();
        synth.set_rate(2.0);
        let (frames, loud) = peak(&mut synth);
        assert!(frames.abs_diff(total / 2) <= 16, "{frames} of {total}");
        assert_eq!(synth.position(), total);
        assert!(loud > 1e-3);
        synth.seek(0);
        synth.set_rate(1.0);
        synth.set_part_gain(0, 0.0);
        assert_eq!(peak(&mut synth), (total, 0.0));
        synth.seek(0);
        synth.set_part_gain(0, 0.25);
        assert!(peak(&mut synth).1 < loud);
    }

    #[test]
    fn live_range_stops_at_its_end_and_loops_from_its_start() {
        let mut synth = live(4);
        synth.set_range(Some((8_000, 16_000)));
        assert_eq!(synth.position(), 8_000);
        assert_eq!(peak(&mut synth).0, 8_000);
        assert_eq!(peak(&mut synth).0, 0);
        synth.set_looping(true);
        let (frames, loud) = peak(&mut synth);
        assert_eq!((frames, synth.position()), (8_000, 16_000));
        assert!(loud > 1e-3);
        synth.set_range(None);
        synth.set_looping(false);
        synth.seek(0);
        assert_eq!(peak(&mut synth).0, synth.frames());
    }

    #[test]
    fn full_sf2_renders_silence_before_the_first_attack() {
        let mut score = Score::new("Full SF2", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::rest(Duration::Quarter),
            Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        ];
        let schedule = manifest(&score);
        assert_eq!(schedule.frame_events[0].start_frame, 8_000);
        let wav = render_offline_wav_full_sf2(&schedule, PIANO).expect("SF2 WAV");
        assert_eq!(wav.len(), 44 + schedule.duration_frames as usize * 2);
        assert!(wav[44..44 + 8_000 * 2].iter().all(|byte| *byte == 0));
        assert!(wav[44 + 8_000 * 2..].iter().any(|byte| *byte != 0));
    }

    #[test]
    fn full_sf2_isolates_overlapping_same_pitch_in_two_voices() {
        let mut score = Score::new("Overlapping unison", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::A, 4), Duration::Half)];
        score.parts[0].staves[0].measures[0].voices[1] = vec![
            Note::rest(Duration::Quarter),
            Note::new(Pitch::new(Step::A, 4), Duration::Quarter),
        ];
        let schedule = manifest(&score);
        assert!(schedule.frame_events[0].end_frame > schedule.frame_events[1].start_frame);
        let wav = render_offline_wav_full_sf2(&schedule, PIANO).expect("overlapping WAV");
        assert_eq!(wav.len(), 44 + schedule.duration_frames as usize * 2);
        assert!(wav[44..].iter().any(|byte| *byte != 0));
    }

    #[test]
    fn full_sf2_tenuto_uses_the_full_scheduled_note_duration() {
        let mut score = Score::new("Tenuto", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
        let plain = manifest(&score);
        let plain_wav = render_offline_wav_full_sf2(&plain, PIANO).unwrap();

        score.parts[0].staves[0].measures[0].voices[0][0]
            .articulations
            .push(Articulation::Tenuto);
        let tenuto = manifest(&score);
        assert_eq!(
            tenuto.frame_events[0].duration_frames,
            plain.frame_events[0].duration_frames
        );
        assert_eq!(
            render_offline_wav_full_sf2(&tenuto, PIANO).unwrap(),
            plain_wav
        );
    }

    #[test]
    fn scheduled_synth_streams_the_same_audio_and_seeks() {
        let mut score = Score::new("Stream", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
            Note::new(Pitch::new(Step::E, 4), Duration::Quarter),
            Note::new(Pitch::new(Step::G, 4), Duration::Half),
        ];
        let schedule =
            build_offline_render_manifest(&score, &acorde_core::PlaybackOptions::default(), &{
                let mut value = OfflineRenderRequest::default();
                value.sample_rate_hz = 16_000;
                value.channels = 2;
                value
            })
            .unwrap();
        let wav = render_offline_wav_full_sf2(&schedule, PIANO).unwrap();
        let mut player = ScheduledSynth::new(&schedule, PIANO).unwrap();
        assert_eq!(player.frames(), schedule.duration_frames as usize);
        let mut left = vec![0.0_f32; 333];
        let mut right = vec![0.0_f32; 333];
        let mut streamed = Vec::new();
        loop {
            let count = player.render(&mut left, &mut right);
            if count == 0 {
                break;
            }
            for index in 0..count {
                let pcm = |sample: f32| (sample * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                streamed.extend_from_slice(&pcm(left[index]).to_le_bytes());
                streamed.extend_from_slice(&pcm(right[index]).to_le_bytes());
            }
        }
        assert_eq!(&wav[44..], streamed.as_slice());

        // Seeking to the third note plays it from its attack.
        player.seek(16_000);
        assert_eq!(player.position(), 16_000);
        let mut left = vec![0.0_f32; 4_000];
        let mut right = vec![0.0_f32; 4_000];
        assert_eq!(player.render(&mut left, &mut right), 4_000);
        assert!(left.iter().any(|sample| sample.abs() > 1e-3));
        // Seeking into silence before the first attack is quiet.
        player.seek(0);
        let mut left = vec![0.0_f32; 8];
        let mut right = vec![0.0_f32; 8];
        player.render(&mut left, &mut right);
        assert!(left.iter().all(|sample| sample.abs() < 0.5));
    }

    fn zero_crossings(wav: &[u8], from: usize, to: usize) -> usize {
        let samples: Vec<i16> = wav[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect();
        samples[from..to]
            .windows(2)
            .filter(|pair| (pair[0] < 0) != (pair[1] < 0))
            .count()
    }

    #[test]
    fn full_sf2_glides_a_glissando_and_keeps_the_other_voice_steady() {
        let mut score = Score::new("Glissando", 60, 4, 4, 0, 1);
        let mut start = Note::new(Pitch::new(Step::A, 3), Duration::Half);
        start.glissando_start = true;
        let mut end = Note::new(Pitch::new(Step::A, 4), Duration::Half);
        end.glissando_end = true;
        score.parts[0].staves[0].measures[0].voices[0] = vec![start, end];
        let schedule =
            build_offline_render_manifest(&score, &acorde_core::PlaybackOptions::default(), &{
                let mut value = OfflineRenderRequest::default();
                value.sample_rate_hz = 16_000;
                value.channels = 1;
                value
            })
            .unwrap();
        assert_eq!(schedule.pitch_expressions.len(), 1);
        let wav = render_offline_wav_full_sf2(&schedule, PIANO).expect("glissando renders");
        // The first half note (two seconds) rises an octave: its last quarter second
        // crosses zero far more often than its first.
        let early = zero_crossings(&wav, 1_600, 5_600);
        let late = zero_crossings(&wav, 26_000, 30_000);
        assert!(late as f64 > early as f64 * 1.6, "{early} -> {late}");
    }

    #[test]
    fn full_sf2_renders_vibrato_microtone_and_bend() {
        let mut score = Score::new("Expression", 120, 4, 4, 0, 1);
        let mut vibrato = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        vibrato.articulations.push(Articulation::Vibrato);
        let mut quarter_tone = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
        quarter_tone.pitches[0].microtone_cents = 50;
        let mut bend = Note::new(Pitch::new(Step::E, 4), Duration::Half);
        bend.guitar_technique = Some(acorde_core::GuitarTechnique::Bend);
        bend.guitar_bend_curve = vec![
            acorde_core::GuitarBendPoint {
                position_per_mille: 0,
                alter_cents: 0,
            },
            acorde_core::GuitarBendPoint {
                position_per_mille: 500,
                alter_cents: 200,
            },
        ];
        score.parts[0].staves[0].measures[0].voices[0] = vec![vibrato, quarter_tone, bend];
        let schedule =
            build_offline_render_manifest(&score, &acorde_core::PlaybackOptions::default(), &{
                let mut value = OfflineRenderRequest::default();
                value.sample_rate_hz = 16_000;
                value.channels = 1;
                value
            })
            .unwrap();
        assert_eq!(schedule.pitch_expressions.len(), 3);
        let wav = render_offline_wav_full_sf2(&schedule, PIANO).expect("expression renders");
        assert!(wav[44..].iter().any(|byte| *byte != 0));
    }

    #[test]
    fn full_sf2_renders_opt_in_turn_realization() {
        let mut score = Score::new("Turn", 120, 4, 4, 0, 1);
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.articulations.push(Articulation::Turn);
        score.parts[0].staves[0].measures[0].voices[0] = vec![note];
        let schedule = build_offline_render_manifest(
            &score,
            &{
                let mut value = acorde_core::PlaybackOptions::default();
                value.realization_profile =
                    acorde_core::PlaybackRealizationProfile::OrnamentArpeggioV1;
                value
            },
            &{
                let mut value = OfflineRenderRequest::default();
                value.sample_rate_hz = 16_000;
                value.channels = 1;
                value
            },
        )
        .unwrap();
        assert_eq!(schedule.events.len(), 4);
        let wav = render_offline_wav_full_sf2(&schedule, PIANO).expect("realized turn renders");
        assert!(wav[44..].iter().any(|byte| *byte != 0));

        score.parts[0].staves[0].measures[0].voices[0][0]
            .articulations
            .push(Articulation::Trill);
        let ambiguous = build_offline_render_manifest(
            &score,
            &{
                let mut value = acorde_core::PlaybackOptions::default();
                value.realization_profile =
                    acorde_core::PlaybackRealizationProfile::OrnamentArpeggioV1;
                value
            },
            &{
                let mut value = OfflineRenderRequest::default();
                value.sample_rate_hz = 16_000;
                value.channels = 1;
                value
            },
        )
        .unwrap();
        assert_eq!(
            render_offline_wav_full_sf2(&ambiguous, PIANO),
            Err(Error::UnsupportedOfflineFeature(
                "unrealized note expression"
            ))
        );
        let diatonic = build_offline_render_manifest(
            &score,
            &{
                let mut value = acorde_core::PlaybackOptions::default();
                value.realization_profile =
                    acorde_core::PlaybackRealizationProfile::OrnamentArpeggioV2;
                value
            },
            &{
                let mut value = OfflineRenderRequest::default();
                value.sample_rate_hz = 16_000;
                value.channels = 1;
                value
            },
        )
        .unwrap();
        // Two ornaments on one note stay ambiguous in the key-aware profile too.
        assert!(render_offline_wav_full_sf2(&diatonic, PIANO).is_err());
    }

    #[test]
    fn full_sf2_rejects_out_of_range_sample_rate() {
        let mut score = Score::new("Rate", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
        let mut schedule = manifest(&score);
        schedule.sample_rate_hz = 8_000;
        assert_eq!(
            render_offline_wav_full_sf2(&schedule, PIANO),
            Err(Error::UnsupportedOfflineFeature("full SF2 sample rate"))
        );
    }

    #[test]
    fn full_sf2_pedal_holds_sound_across_a_rest() {
        let mut score = Score::new("Pedal", 120, 4, 4, 0, 1);
        let mut note = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        note.pedal_start = true;
        let mut release_note = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
        release_note.pedal_end = true;
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![note, Note::rest(Duration::Quarter), release_note];
        let held_manifest = manifest(&score);
        let held = render_offline_wav_full_sf2(&held_manifest, PIANO).unwrap();
        let mut missing_pedal = held_manifest.clone();
        missing_pedal
            .semantic_events
            .retain(|event| !matches!(event.kind, OfflineRenderSemanticEventKind::Pedal { .. }));
        assert_eq!(
            render_offline_wav_full_sf2(&missing_pedal, PIANO),
            Err(Error::UnsupportedOfflineFeature(
                "pedal without routed span"
            ))
        );
        score.parts[0].midi_control_changes.push(MidiControlChange {
            tick: 0,
            channel: 0,
            controller: 64,
            value: 127,
        });
        assert_eq!(
            render_offline_wav_full_sf2(&manifest(&score), PIANO),
            Err(Error::UnsupportedOfflineFeature(
                "duplicate sustain controller"
            ))
        );
        score.parts[0].midi_control_changes.clear();
        score.parts[0].staves[0].measures[0].voices[0][0].pedal_start = false;
        score.parts[0].staves[0].measures[0].voices[0][2].pedal_end = false;
        let dry = render_offline_wav_full_sf2(&manifest(&score), PIANO).unwrap();
        let gap_energy = |wav: &[u8]| -> i64 {
            wav[44 + 12_000 * 2..44 + 14_000 * 2]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|bytes| i64::from(i16::from_le_bytes(*bytes)).abs())
                .sum()
        };
        assert!(gap_energy(&held) > gap_energy(&dry) * 2);
    }

    #[test]
    fn full_sf2_repedal_at_one_frame_holds_the_new_note() {
        let mut score = Score::new("Repedal", 120, 4, 4, 0, 1);
        let mut first = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        first.pedal_start = true;
        let mut second = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
        second.pedal_end = true;
        second.pedal_start = true;
        let mut last = Note::new(Pitch::new(Step::E, 4), Duration::Quarter);
        last.pedal_end = true;
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![first, second, Note::rest(Duration::Quarter), last];
        let repedaled_schedule = manifest(&score);
        assert!(repedaled_schedule.semantic_events.iter().any(|event| {
            event.frame == 8_000
                && matches!(
                    event.kind,
                    OfflineRenderSemanticEventKind::Pedal { down: true }
                )
        }));
        assert!(repedaled_schedule.semantic_events.iter().any(|event| {
            event.frame == 8_000
                && matches!(
                    event.kind,
                    OfflineRenderSemanticEventKind::Pedal { down: false }
                )
        }));
        let repedaled = render_offline_wav_full_sf2(&repedaled_schedule, PIANO).unwrap();

        score.parts[0].staves[0].measures[0].voices[0][1].pedal_start = false;
        let released = render_offline_wav_full_sf2(&manifest(&score), PIANO).unwrap();
        let gap_energy = |wav: &[u8]| -> i64 {
            wav[44 + 20_000 * 2..44 + 22_000 * 2]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|bytes| i64::from(i16::from_le_bytes(*bytes)).abs())
                .sum()
        };
        assert!(gap_energy(&repedaled) > gap_energy(&released) * 2);
    }

    #[test]
    fn full_sf2_applies_authored_pitch_bend_at_the_scheduled_frame() {
        let mut score = Score::new("Bend", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::C, 4), Duration::Half)];
        let dry = render_offline_wav_full_sf2(&manifest(&score), PIANO).unwrap();
        score.parts[0].midi_pitch_bends.push(MidiPitchBend {
            tick: 240,
            channel: 0,
            value: 4096,
        });
        let schedule = manifest(&score);
        assert!(schedule.semantic_events.iter().any(|event| matches!(
            event.kind,
            OfflineRenderSemanticEventKind::PitchBend { value: 4096, .. }
        ) && event.frame == 4_000));
        let bent = render_offline_wav_full_sf2(&schedule, PIANO).unwrap();
        assert_eq!(dry[..44 + 4_000 * 2], bent[..44 + 4_000 * 2]);
        assert_ne!(
            dry[44 + 5_000 * 2..44 + 6_000 * 2],
            bent[44 + 5_000 * 2..44 + 6_000 * 2]
        );
    }

    #[test]
    fn full_sf2_applies_authored_volume_control_after_its_frame() {
        let mut score = Score::new("Volume", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::C, 4), Duration::Half)];
        score.parts[0].staves[0].measures[0].voices[1] =
            vec![Note::new(Pitch::new(Step::E, 4), Duration::Half)];
        let dry = render_offline_wav_full_sf2(&manifest(&score), PIANO).unwrap();
        score.parts[0].midi_control_changes.push(MidiControlChange {
            tick: 240,
            channel: 0,
            controller: 7,
            value: 0,
        });
        let controlled = render_offline_wav_full_sf2(&manifest(&score), PIANO).unwrap();
        assert_eq!(dry[..44 + 4_000 * 2], controlled[..44 + 4_000 * 2]);
        let energy = |wav: &[u8]| -> i64 {
            wav[44 + 8_000 * 2..44 + 12_000 * 2]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|bytes| i64::from(i16::from_le_bytes(*bytes)).abs())
                .sum()
        };
        assert!(energy(&controlled) < energy(&dry) / 10);
    }

    #[test]
    fn full_sf2_rejects_unrouted_and_unsupported_midi_automation() {
        let mut score = Score::new("Automation", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::C, 4), Duration::Half)];
        score.parts[0].midi_pitch_bends.push(MidiPitchBend {
            tick: 240,
            channel: 2,
            value: 4096,
        });
        assert_eq!(
            render_offline_wav_full_sf2(&manifest(&score), PIANO),
            Err(Error::UnsupportedOfflineFeature("unrouted MIDI automation"))
        );
        score.parts[0].midi_pitch_bends.clear();
        score.parts[0].midi_control_changes.push(MidiControlChange {
            tick: 240,
            channel: 0,
            controller: 2,
            value: 64,
        });
        assert_eq!(
            render_offline_wav_full_sf2(&manifest(&score), PIANO),
            Err(Error::UnsupportedOfflineFeature("MIDI controller"))
        );
        score.parts[0].midi_control_changes.clear();
        score.parts[0].midi_program_changes.push(MidiProgramChange {
            tick: 240,
            channel: 0,
            program: 40,
        });
        assert_eq!(
            render_offline_wav_full_sf2(&manifest(&score), PIANO),
            Err(Error::PresetNotFound {
                bank: 0,
                program: 40
            })
        );
    }

    #[test]
    fn full_sf2_program_change_overrides_the_next_notes_static_program() {
        let mut score = Score::new("Program", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
            Note::new(Pitch::new(Step::E, 4), Duration::Quarter),
        ];
        let expected = render_offline_wav_full_sf2(&manifest(&score), PIANO).unwrap();
        score.parts[0].midi_program_changes.push(MidiProgramChange {
            tick: 480,
            channel: 0,
            program: 0,
        });
        let mut schedule = manifest(&score);
        assert!(schedule.semantic_events.iter().any(|event| matches!(
            event.kind,
            OfflineRenderSemanticEventKind::ProgramChange {
                channel: 0,
                program: 0
            }
        ) && event.frame == 8_000));
        // Imported MIDI notes can carry only an initial/static program. A
        // later authored change must win even if the note projection differs.
        schedule.events[1].program = 1;
        schedule.frame_events[1].event.program = 1;
        let actual = render_offline_wav_full_sf2(&schedule, PIANO).unwrap();
        assert_eq!(actual, expected);
    }

    #[test]
    fn full_sf2_routes_authored_cc64_to_the_note_channel() {
        let mut score = Score::new("CC64", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
            Note::rest(Duration::Quarter),
            Note::new(Pitch::new(Step::D, 4), Duration::Quarter),
        ];
        let dry = render_offline_wav_full_sf2(&manifest(&score), PIANO).unwrap();
        score.parts[0].midi_control_changes = vec![
            MidiControlChange {
                tick: 0,
                channel: 0,
                controller: 64,
                value: 127,
            },
            MidiControlChange {
                tick: 960,
                channel: 0,
                controller: 64,
                value: 0,
            },
        ];
        let held = render_offline_wav_full_sf2(&manifest(&score), PIANO).unwrap();
        let gap_energy = |wav: &[u8]| -> i64 {
            wav[44 + 12_000 * 2..44 + 14_000 * 2]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|bytes| i64::from(i16::from_le_bytes(*bytes)).abs())
                .sum()
        };
        assert!(gap_energy(&held) > gap_energy(&dry) * 2);
    }

    #[test]
    fn full_sf2_does_not_reuse_collision_channel_across_authored_channels() {
        let mut score = Score::new("Channel change", 120, 4, 4, 0, 2);
        for measure in &mut score.parts[0].staves[0].measures {
            let mut first = Note::new(Pitch::new(Step::A, 4), Duration::Quarter);
            first.articulations.push(Articulation::Fermata);
            measure.voices[0] = vec![first, Note::new(Pitch::new(Step::A, 4), Duration::Quarter)];
        }
        let mut dry_schedule = manifest(&score);
        assert_eq!(dry_schedule.frame_events.len(), 4);
        for index in 2..4 {
            dry_schedule.events[index].channel = 1;
            dry_schedule.frame_events[index].event.channel = 1;
        }
        let dry = render_offline_wav_full_sf2(&dry_schedule, PIANO).unwrap();

        score.parts[0].midi_control_changes.push(MidiControlChange {
            tick: 1_920,
            channel: 0,
            controller: 7,
            value: 0,
        });
        let mut controlled_schedule = manifest(&score);
        for index in 2..4 {
            controlled_schedule.events[index].channel = 1;
            controlled_schedule.frame_events[index].event.channel = 1;
        }
        let controlled = render_offline_wav_full_sf2(&controlled_schedule, PIANO).unwrap();
        // The first channel's volume change must not silence the second channel's
        // overlapping unison, even when both need a spare channel.
        let energy = |wav: &[u8]| -> i64 {
            wav[44 + 44_000 * 2..44 + 48_000 * 2]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|bytes| i64::from(i16::from_le_bytes(*bytes)).abs())
                .sum()
        };
        assert!(energy(&controlled) > energy(&dry) * 9 / 10);
    }
}
