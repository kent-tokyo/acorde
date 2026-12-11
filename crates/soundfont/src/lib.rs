//! A bounded, provider-neutral boundary between `acorde` playback events and a
//! SoundFont renderer.
//!
//! This crate validates SF2/SF3 metadata and produces lifecycle actions. It
//! includes bounded decoding helpers and an opt-in full-SF2 synthesizer;
//! applications still choose their own licensed SoundFont assets.

use acorde_core::PlaybackEvent;
use serde::Serialize;

mod mix;
mod offline;
#[cfg(feature = "full-sf2")]
pub use mix::render_offline_mix_wav_full_sf2;
pub use mix::{
    DetuneConfig, MixRenderConfig, MixRenderReport, MixRenderResult, ReverbConfig, SidechainConfig,
    kick_frames, render_offline_mix_wav,
};
pub use offline::{MAX_OFFLINE_WAV_BYTES, render_offline_wav};
mod pcm;
pub use pcm::{PcmPeakReport, normalize_pcm16_wav_peak};
#[cfg(feature = "full-sf2")]
mod full_sf2;
#[cfg(feature = "full-sf2")]
pub use full_sf2::{ScheduledSynth, render_offline_wav_full_sf2};

pub const PLAYBACK_CONTRACT_VERSION: u16 = 1;
/// Version of the provider capability/decoder/renderer adapter contract.
pub const PROVIDER_CONTRACT_VERSION: u16 = 1;
/// Default byte limit used by [`load`] and [`load_materialized`].
pub const MAX_ASSET_BYTES: usize = 64 * 1024 * 1024;
/// Hard upper bound for a host-supplied limit passed to [`load_with_limit`]
/// or [`load_materialized_with_limit`]. Larger limits are clamped to this value.
pub const MAX_ASSET_BYTES_HARD_CAP: usize = 1024 * 1024 * 1024;
pub const MAX_PRESETS: usize = 16_384;
/// Maximum number of provider-materialized zones retained in one snapshot.
pub const MAX_MATERIALIZED_ZONES: usize = 65_536;
/// Maximum number of non-fatal provider diagnostics retained in one snapshot.
pub const MAX_ZONE_DIAGNOSTICS: usize = 4_096;
pub const MAX_POLYPHONY: usize = 256;
pub const MAX_DECODED_FRAMES: usize = 16_000_000;

/// Generator names understood by the provider-neutral zone contract.
pub const SUPPORTED_GENERATORS: &[&str] = &[
    "keyRange",
    "velRange",
    "overridingRootKey",
    "fineTune",
    "initialAttenuation",
    "sampleModes",
    "startAddrsOffset",
    "endAddrsOffset",
    "startloopAddrsOffset",
    "endloopAddrsOffset",
    "instrument",
    "sampleID",
    "releaseVolEnv",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub enum SoundFontFormat {
    Sf2,
    Sf3,
}

/// Compression handled by a provider. Decoding remains outside this crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub enum SampleCompression {
    Pcm16,
    Vorbis,
}

/// Capabilities advertised by a separately licensed SoundFont provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderCapabilities {
    pub sf2_pcm16: bool,
    pub sf3_vorbis: bool,
    pub synthesis: bool,
}

impl ProviderCapabilities {
    pub const fn metadata_only() -> Self {
        Self {
            sf2_pcm16: false,
            sf3_vorbis: false,
            synthesis: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SampleLoop {
    pub start_frame: u32,
    pub end_frame: u32,
}

/// The channel represented by one member of a linked stereo sample pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum StereoChannel {
    Left,
    Right,
}

/// PCM layout needed to decode one materialized SoundFont sample region.
///
/// SF2 stores linked stereo samples as two independent mono ranges.  SF3 may
/// instead store one interleaved Ogg/Vorbis stream.  A host can therefore use
/// [`ResolvedPresetZoneMetadata::decode_channels`] without reparsing RIFF
/// tables, while `LinkedStereo` identifies the other mono region to combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
#[non_exhaustive]
pub enum SampleChannelLayout {
    Mono,
    LinkedStereo {
        channel: StereoChannel,
        linked_sample_id: u64,
    },
    InterleavedStereo,
}

impl SampleChannelLayout {
    /// Number of PCM channels carried by this region's own source payload.
    pub const fn decode_channels(self) -> u8 {
        match self {
            Self::InterleavedStereo => 2,
            Self::Mono | Self::LinkedStereo { .. } => 1,
        }
    }
}

/// A provider-neutral SF2/SF3 sample region selected by key and velocity.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct SampleRegion {
    pub sample_id: u64,
    /// Half-open source-frame range in the provider-owned sample payload.
    pub start_frame: u32,
    pub end_frame: u32,
    pub key_min: u8,
    pub key_max: u8,
    pub velocity_min: u8,
    pub velocity_max: u8,
    pub root_key: u8,
    pub fine_tune_cents: i16,
    pub attenuation_db: f32,
    pub sample_rate: u32,
    pub compression: SampleCompression,
    /// Asset-relative loop points. [`DecodedSampleRegion`] normalizes these for cropped PCM.
    pub loop_points: Option<SampleLoop>,
    pub attack_secs: f32,
    pub decay_secs: f32,
    pub sustain_level: f32,
    pub release_secs: f32,
}

impl SampleRegion {
    pub fn contains(&self, key: u8, velocity: u8) -> bool {
        key >= self.key_min
            && key <= self.key_max
            && velocity >= self.velocity_min
            && velocity <= self.velocity_max
    }
}

/// Validate the bounded generator values needed to turn one zone into a playable voice.
pub fn validate_sample_region(region: &SampleRegion) -> Result<(), Error> {
    if region.key_min > region.key_max {
        return Err(Error::InvalidZone("key range"));
    }
    if region.velocity_min == 0 || region.velocity_min > region.velocity_max {
        return Err(Error::InvalidZone("velocity range"));
    }
    if region.start_frame >= region.end_frame
        || u64::from(region.end_frame) > MAX_DECODED_FRAMES as u64
    {
        return Err(Error::InvalidZone("sample frame range"));
    }
    if region.sample_rate == 0
        || !region.attenuation_db.is_finite()
        || !region.attack_secs.is_finite()
        || !region.decay_secs.is_finite()
        || !region.sustain_level.is_finite()
        || !region.release_secs.is_finite()
        || region.attack_secs < 0.0
        || region.decay_secs < 0.0
        || region.release_secs < 0.0
        || !(0.0..=1.0).contains(&region.sustain_level)
    {
        return Err(Error::InvalidZone("sample/envelope parameters"));
    }
    if let Some(loop_points) = region.loop_points
        && (loop_points.start_frame >= loop_points.end_frame
            || loop_points.start_frame < region.start_frame
            || loop_points.end_frame > region.end_frame)
    {
        return Err(Error::InvalidZone("loop points"));
    }
    Ok(())
}

/// Reject a parsed SoundFont generator that this boundary cannot represent safely.
pub fn validate_generator_name(name: &str) -> Result<(), Error> {
    if SUPPORTED_GENERATORS.contains(&name) {
        Ok(())
    } else {
        Err(Error::UnsupportedGenerator(name.to_string()))
    }
}

/// Selects a region deterministically: narrower key/velocity zones win, then sample ID.
pub fn select_sample_region(
    regions: &[SampleRegion],
    key: u8,
    velocity: u8,
) -> Option<&SampleRegion> {
    regions
        .iter()
        .filter(|region| region.contains(key, velocity))
        .min_by_key(|region| {
            (
                u16::from(region.key_max.saturating_sub(region.key_min)),
                u16::from(region.velocity_max.saturating_sub(region.velocity_min)),
                region.sample_id,
            )
        })
}

/// A provider-neutral mapping from one bank/program preset to a playable sample zone.
///
/// SF2 generators or SF3 metadata are interpreted by the provider and materialized here;
/// consumers can then select zones without reimplementing SoundFont parsing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SoundFontPresetZone {
    pub bank: u16,
    pub program: u16,
    pub region: SampleRegion,
    channel_layout: SampleChannelLayout,
}

impl SoundFontPresetZone {
    pub fn new(bank: u16, program: u16, region: SampleRegion) -> Result<Self, Error> {
        validate_sample_region(&region)?;
        Ok(Self {
            bank,
            program,
            region,
            channel_layout: SampleChannelLayout::Mono,
        })
    }

    /// Construct a zone with the source PCM layout resolved by a SoundFont provider.
    pub fn with_channel_layout(
        bank: u16,
        program: u16,
        region: SampleRegion,
        channel_layout: SampleChannelLayout,
    ) -> Result<Self, Error> {
        validate_sample_region(&region)?;
        Ok(Self {
            bank,
            program,
            region,
            channel_layout,
        })
    }

    /// Source PCM layout for this region. `new` remains mono for compatibility.
    pub const fn channel_layout(&self) -> SampleChannelLayout {
        self.channel_layout
    }

    pub fn contains(&self, bank: u16, program: u16, key: u8, velocity: u8) -> bool {
        self.bank == bank && self.program == program && self.region.contains(key, velocity)
    }

    /// Return an owned snapshot of the resolved zone for downstream hosts.
    pub fn resolved_metadata(&self) -> ResolvedPresetZoneMetadata {
        ResolvedPresetZoneMetadata::from_zone(self)
    }
}

/// Fully resolved, provider-neutral metadata for one playable preset zone.
///
/// Providers interpret SF2 generators or SF3 metadata before constructing a
/// [`SoundFontPresetZone`]. Downstream hosts can retain this owned snapshot for
/// UI, diagnostics, cache keys, or audio setup without repeating that parsing.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct ResolvedPresetZoneMetadata {
    pub bank: u16,
    pub program: u16,
    pub sample_id: u64,
    pub start_frame: u32,
    pub end_frame: u32,
    pub key_min: u8,
    pub key_max: u8,
    pub velocity_min: u8,
    pub velocity_max: u8,
    pub root_key: u8,
    pub fine_tune_cents: i16,
    pub attenuation_db: f32,
    pub sample_rate: u32,
    pub compression: SampleCompression,
    /// Layout of the source payload; this determines [`Self::decode_channels`].
    pub channel_layout: SampleChannelLayout,
    /// Number of PCM channels to pass to [`decode_sample_region`].
    pub decode_channels: u8,
    pub loop_points: Option<SampleLoop>,
    pub attack_secs: f32,
    pub decay_secs: f32,
    pub sustain_level: f32,
    pub release_secs: f32,
}

impl ResolvedPresetZoneMetadata {
    fn from_zone(zone: &SoundFontPresetZone) -> Self {
        let region = &zone.region;
        Self {
            bank: zone.bank,
            program: zone.program,
            sample_id: region.sample_id,
            start_frame: region.start_frame,
            end_frame: region.end_frame,
            key_min: region.key_min,
            key_max: region.key_max,
            velocity_min: region.velocity_min,
            velocity_max: region.velocity_max,
            root_key: region.root_key,
            fine_tune_cents: region.fine_tune_cents,
            attenuation_db: region.attenuation_db,
            sample_rate: region.sample_rate,
            compression: region.compression,
            channel_layout: zone.channel_layout,
            decode_channels: zone.channel_layout.decode_channels(),
            loop_points: region.loop_points,
            attack_secs: region.attack_secs,
            decay_secs: region.decay_secs,
            sustain_level: region.sustain_level,
            release_secs: region.release_secs,
        }
    }

    /// Reconstruct the validated provider-neutral region represented by this snapshot.
    pub fn sample_region(&self) -> Result<SampleRegion, Error> {
        let region = SampleRegion {
            sample_id: self.sample_id,
            start_frame: self.start_frame,
            end_frame: self.end_frame,
            key_min: self.key_min,
            key_max: self.key_max,
            velocity_min: self.velocity_min,
            velocity_max: self.velocity_max,
            root_key: self.root_key,
            fine_tune_cents: self.fine_tune_cents,
            attenuation_db: self.attenuation_db,
            sample_rate: self.sample_rate,
            compression: self.compression,
            loop_points: self.loop_points,
            attack_secs: self.attack_secs,
            decay_secs: self.decay_secs,
            sustain_level: self.sustain_level,
            release_secs: self.release_secs,
        };
        validate_sample_region(&region).map(|()| region)
    }

    /// Decode this snapshot using its materialized channel count.
    pub fn decode_sample_region(&self, data: &[u8]) -> Result<DecodedSampleRegion, Error> {
        if self.decode_channels != self.channel_layout.decode_channels() {
            return Err(Error::InvalidSample);
        }
        decode_materialized_sample_region(data, self.sample_region()?, self.decode_channels)
    }
}

/// Select a preset zone deterministically for a bank/program/key/velocity tuple.
pub fn select_preset_zone(
    zones: &[SoundFontPresetZone],
    bank: u16,
    program: u16,
    key: u8,
    velocity: u8,
) -> Option<&SoundFontPresetZone> {
    zones
        .iter()
        .filter(|zone| zone.contains(bank, program, key, velocity))
        .min_by_key(|zone| {
            (
                u16::from(zone.region.key_max.saturating_sub(zone.region.key_min)),
                u16::from(
                    zone.region
                        .velocity_max
                        .saturating_sub(zone.region.velocity_min),
                ),
                zone.region.sample_id,
            )
        })
}

/// Return every playable preset zone in deterministic order for a note request.
///
/// SoundFonts may intentionally layer overlapping key/velocity zones. The historical
/// [`select_preset_zone`] helper remains the single-zone convenience path and returns the first
/// entry from this ordering.
pub fn select_preset_zones(
    zones: &[SoundFontPresetZone],
    bank: u16,
    program: u16,
    key: u8,
    velocity: u8,
) -> Vec<&SoundFontPresetZone> {
    let mut matches: Vec<_> = zones
        .iter()
        .filter(|zone| zone.contains(bank, program, key, velocity))
        .collect();
    matches.sort_by_key(|zone| {
        (
            u16::from(zone.region.key_max.saturating_sub(zone.region.key_min)),
            u16::from(
                zone.region
                    .velocity_max
                    .saturating_sub(zone.region.velocity_min),
            ),
            zone.region.sample_id,
        )
    });
    matches
}

/// Resolve and return owned metadata for a bank/program/key/velocity request.
pub fn resolve_preset_zone_metadata(
    zones: &[SoundFontPresetZone],
    bank: u16,
    program: u16,
    key: u8,
    velocity: u8,
) -> Result<ResolvedPresetZoneMetadata, Error> {
    select_preset_zone(zones, bank, program, key, velocity)
        .map(SoundFontPresetZone::resolved_metadata)
        .ok_or(Error::InvalidSample)
}

/// Select a bank/program/key/velocity zone and build its provider-neutral voice plan.
///
/// This is the single mapping entry point intended for Composer and other hosts:
/// SF2/SF3 providers materialize [`SoundFontPresetZone`] values once, then callers
/// do not need to duplicate preset or generator selection logic.
pub fn schedule_preset_note_on(
    voice_id: u64,
    event: PlaybackEvent,
    zones: &[SoundFontPresetZone],
    bank: u16,
    program: u16,
    velocity_exponent: f32,
) -> Result<SampleAction, Error> {
    let zone = select_preset_zone(zones, bank, program, event.pitch_midi, event.velocity)
        .ok_or(Error::InvalidSample)?;
    schedule_sample_note_on(voice_id, event, &zone.region, velocity_exponent)
}

/// Build one provider-neutral note-on action for every matching layered preset zone.
pub fn schedule_preset_note_ons(
    voice_id: u64,
    event: PlaybackEvent,
    zones: &[SoundFontPresetZone],
    bank: u16,
    program: u16,
    velocity_exponent: f32,
) -> Result<Vec<SampleAction>, Error> {
    let matches = select_preset_zones(zones, bank, program, event.pitch_midi, event.velocity);
    if matches.is_empty() {
        return Err(Error::InvalidSample);
    }
    matches
        .into_iter()
        .enumerate()
        .map(|(layer, zone)| {
            let layer_voice_id = voice_id
                .checked_add(u64::try_from(layer).map_err(|_| Error::InvalidSample)?)
                .ok_or(Error::InvalidSample)?;
            schedule_sample_note_on(
                layer_voice_id,
                event.clone(),
                &zone.region,
                velocity_exponent,
            )
        })
        .collect()
}

/// Converts MIDI velocity to a deterministic linear gain with a configurable exponent.
pub fn velocity_gain(velocity: u8, exponent: f32) -> Result<f32, Error> {
    if velocity == 0 || !exponent.is_finite() || exponent <= 0.0 {
        return Err(Error::InvalidConfig);
    }
    Ok((f32::from(velocity) / 127.0).powf(exponent))
}

/// Validated PCM returned by a separately licensed decoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedSample {
    pub sample_rate: u32,
    pub channels: u8,
    pub pcm_i16: Vec<i16>,
}

/// PCM decoded for one [`SampleRegion`].
///
/// `sample` is indexed from zero through `region.end_frame - region.start_frame`; therefore
/// `loop_points` are buffer-relative as well. The original asset-relative coordinates remain in
/// `region.loop_points`. This prevents a cropped non-zero source range from being rendered with
/// loop coordinates from the full SoundFont payload.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedSampleRegion {
    pub region: SampleRegion,
    pub sample: DecodedSample,
    pub loop_points: Option<SampleLoop>,
}

impl DecodedSampleRegion {
    /// Construct a playable region from PCM already cropped to the region's half-open frame range.
    pub fn new(region: SampleRegion, sample: DecodedSample) -> Result<Self, Error> {
        validate_sample_region(&region)?;
        if sample.sample_rate != region.sample_rate
            || sample.frame_count()
                != usize::try_from(region.end_frame - region.start_frame)
                    .map_err(|_| Error::InvalidSample)?
        {
            return Err(Error::InvalidSample);
        }
        let loop_points = region.loop_points.map(|loop_points| SampleLoop {
            start_frame: loop_points.start_frame - region.start_frame,
            end_frame: loop_points.end_frame - region.start_frame,
        });
        Ok(Self {
            region,
            sample,
            loop_points,
        })
    }

    /// Crop full asset-relative decoded PCM into this region's buffer-relative contract.
    pub fn from_full_sample(
        region: SampleRegion,
        full_sample: &DecodedSample,
    ) -> Result<Self, Error> {
        validate_sample_region(&region)?;
        if full_sample.sample_rate != region.sample_rate {
            return Err(Error::InvalidSample);
        }
        let start = usize::try_from(region.start_frame).map_err(|_| Error::InvalidSample)?;
        let end = usize::try_from(region.end_frame).map_err(|_| Error::InvalidSample)?;
        if end > full_sample.frame_count() {
            return Err(Error::Truncated);
        }
        let channels = usize::from(full_sample.channels);
        let samples = full_sample.pcm_i16[start * channels..end * channels].to_vec();
        Self::new(
            region,
            DecodedSample::new(full_sample.sample_rate, full_sample.channels, samples)?,
        )
    }

    /// Apply this region's buffer-relative loop coordinates to one scheduled action.
    pub fn normalize_action(&self, action: &SampleAction) -> Result<SampleAction, Error> {
        let mut normalized = action.clone();
        match &mut normalized {
            SampleAction::Start {
                sample_id,
                parameters,
                ..
            } if *sample_id == self.region.sample_id => {
                parameters.loop_points = self.loop_points;
                Ok(normalized)
            }
            SampleAction::Start { .. } => Err(Error::InvalidSample),
            SampleAction::Stop { .. } => Ok(normalized),
        }
    }
}

/// A separately licensed provider that decodes a selected region into PCM.
///
/// Implementations own codec dependencies, asset access, and licensing. This
/// crate only receives the bounded, validated PCM result.
pub trait SampleDecoder {
    type Error: std::error::Error + Send + Sync + 'static;

    fn decode(&self, region: &SampleRegion) -> Result<DecodedSample, Self::Error>;
}

/// A host/provider-owned renderer for validated PCM and scheduled voice actions.
///
/// Audio output, device access, and backend-specific state remain outside the
/// reusable score library while hosts retain a stable integration point.
pub trait SampleRenderer {
    type Error: std::error::Error + Send + Sync + 'static;

    fn render(&mut self, sample: &DecodedSample, action: &SampleAction) -> Result<(), Self::Error>;
}

/// Complete adapter contract for an optional, separately licensed provider.
///
/// The provider owns SF2/SF3 parsing, codec dependencies, licensed assets, and audio output.
/// A host can inspect [`Self::capabilities`] before selecting a region and receives the
/// provider's explicit error for unsupported codec, generator, or license conditions.
pub trait SoundFontProvider {
    type Error: std::error::Error + Send + Sync + 'static;

    fn capabilities(&self) -> ProviderCapabilities;
    fn decode(&self, region: &SampleRegion) -> Result<DecodedSample, Self::Error>;
    fn render(&mut self, sample: &DecodedSample, action: &SampleAction) -> Result<(), Self::Error>;
}

/// Validate that a region can be handed to the advertised provider capabilities.
pub fn validate_provider_capabilities(
    region: &SampleRegion,
    capabilities: ProviderCapabilities,
) -> Result<(), Error> {
    let supported = match region.compression {
        SampleCompression::Pcm16 => capabilities.sf2_pcm16,
        SampleCompression::Vorbis => capabilities.sf3_vorbis,
    };
    if !supported {
        return Err(Error::UnsupportedCompression(region.compression));
    }
    if !capabilities.synthesis {
        return Err(Error::UnsupportedProviderCapability("synthesis"));
    }
    Ok(())
}

impl DecodedSample {
    pub fn new(sample_rate: u32, channels: u8, pcm_i16: Vec<i16>) -> Result<Self, Error> {
        if sample_rate == 0 || channels == 0 || channels > 2 || pcm_i16.is_empty() {
            return Err(Error::InvalidSample);
        }
        let frames = pcm_i16.len() / usize::from(channels);
        if frames == 0
            || frames > MAX_DECODED_FRAMES
            || !pcm_i16.len().is_multiple_of(usize::from(channels))
        {
            return Err(Error::SampleTooLarge(frames));
        }
        Ok(Self {
            sample_rate,
            channels,
            pcm_i16,
        })
    }

    /// Number of interleaved PCM frames after validation.
    pub fn frame_count(&self) -> usize {
        self.pcm_i16.len() / usize::from(self.channels)
    }
}

/// Decode one validated SoundFont region into PCM with buffer-relative loop coordinates.
///
/// SF2 reads exactly the region's source-frame interval. Feature-enabled SF3 first decodes the
/// Ogg payload and then applies the same bounded crop. `channels` is supplied by the host or
/// materialized sample metadata because the provider-neutral region does not own channel count.
pub fn decode_sample_region(
    data: &[u8],
    region: SampleRegion,
    channels: u8,
) -> Result<DecodedSampleRegion, Error> {
    validate_sample_region(&region)?;
    match region.compression {
        SampleCompression::Pcm16 => DecodedSampleRegion::new(
            region.clone(),
            decode_sf2_pcm16(
                data,
                usize::try_from(region.start_frame).map_err(|_| Error::InvalidSample)?,
                usize::try_from(region.end_frame).map_err(|_| Error::InvalidSample)?,
                region.sample_rate,
                channels,
            )?,
        ),
        SampleCompression::Vorbis => {
            let full_sample = decode_sf3_vorbis(data, region.sample_rate, channels)?;
            DecodedSampleRegion::from_full_sample(region, &full_sample)
        }
    }
}

/// Decode a region from a [`MaterializedSoundFontAsset`] snapshot.
///
/// Unlike the backward-compatible [`decode_sample_region`] convenience helper,
/// this resolves an SF3 Ogg logical stream by the region's materialized
/// `sample_id`. Use [`ResolvedPresetZoneMetadata::decode_sample_region`] when
/// a serialized snapshot is the only provider data available.
pub fn decode_materialized_sample_region(
    data: &[u8],
    region: SampleRegion,
    channels: u8,
) -> Result<DecodedSampleRegion, Error> {
    validate_sample_region(&region)?;
    match region.compression {
        SampleCompression::Pcm16 => decode_sample_region(data, region, channels),
        SampleCompression::Vorbis => {
            let full_sample =
                decode_sf3_vorbis_sample(data, region.sample_id, region.sample_rate, channels)?;
            DecodedSampleRegion::from_full_sample(region, &full_sample)
        }
    }
}

/// Decode an interleaved little-endian PCM16 sample from an SF2 `smpl` chunk.
///
/// `start_frame..end_frame` is half-open. The SF2 container and sample data are supplied by
/// the host, so this dependency-free path does not read files or bundle assets.
pub fn decode_sf2_pcm16(
    data: &[u8],
    start_frame: usize,
    end_frame: usize,
    sample_rate: u32,
    channels: u8,
) -> Result<DecodedSample, Error> {
    if sample_rate == 0 || !(1..=2).contains(&channels) || start_frame >= end_frame {
        return Err(Error::InvalidSample);
    }
    let bytes = find_riff_chunk(data, b"smpl").ok_or(Error::InvalidHeader)?;
    let frame_bytes = usize::from(channels) * 2;
    let start = start_frame
        .checked_mul(frame_bytes)
        .ok_or(Error::SampleTooLarge(start_frame))?;
    let end = end_frame
        .checked_mul(frame_bytes)
        .ok_or(Error::SampleTooLarge(end_frame))?;
    if end > bytes.len() || start >= end {
        return Err(Error::Truncated);
    }
    let pcm = bytes[start..end]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    DecodedSample::new(sample_rate, channels, pcm)
}

/// Decode an SF3 Vorbis payload when the separately licensed `sf3-vorbis` feature is enabled.
#[cfg(feature = "sf3-vorbis")]
pub fn decode_sf3_vorbis(
    data: &[u8],
    sample_rate: u32,
    channels: u8,
) -> Result<DecodedSample, Error> {
    decode_sf3_vorbis_sample(data, 0, sample_rate, channels)
}

/// Decode the Ogg/Vorbis stream identified by a materialized SF3 sample ID.
///
/// SF3 stores one Ogg logical stream per sample header.  This keeps callers from
/// accidentally decoding sample zero for every materialized region.
#[cfg(feature = "sf3-vorbis")]
pub fn decode_sf3_vorbis_sample(
    data: &[u8],
    sample_id: u64,
    sample_rate: u32,
    channels: u8,
) -> Result<DecodedSample, Error> {
    use std::io::Cursor;
    if sample_rate == 0 || !(1..=2).contains(&channels) {
        return Err(Error::InvalidSample);
    }
    let payload = find_ogg_payload_at(data, sample_id).ok_or(Error::InvalidHeader)?;
    let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(payload))
        .map_err(|_| Error::Decode("invalid SF3 Vorbis stream".to_string()))?;
    if reader.ident_hdr.audio_channels != channels
        || reader.ident_hdr.audio_sample_rate != sample_rate
    {
        return Err(Error::InvalidSample);
    }
    let mut pcm = Vec::new();
    while let Some(packet) = reader
        .read_dec_packet_itl()
        .map_err(|_| Error::Decode("SF3 Vorbis decode failed".to_string()))?
    {
        pcm.extend(packet);
        if pcm.len() / usize::from(channels) > MAX_DECODED_FRAMES {
            return Err(Error::SampleTooLarge(MAX_DECODED_FRAMES + 1));
        }
    }
    DecodedSample::new(sample_rate, channels, pcm)
}

/// SF3 decoding is intentionally unavailable unless a licensed Vorbis provider is selected.
#[cfg(not(feature = "sf3-vorbis"))]
pub fn decode_sf3_vorbis(
    _data: &[u8],
    _sample_rate: u32,
    _channels: u8,
) -> Result<DecodedSample, Error> {
    Err(Error::UnsupportedCompression(SampleCompression::Vorbis))
}

/// See [`decode_sf3_vorbis_sample`]. This explicit fallback preserves the
/// feature-gated compression boundary for callers that retain sample IDs.
#[cfg(not(feature = "sf3-vorbis"))]
pub fn decode_sf3_vorbis_sample(
    _data: &[u8],
    _sample_id: u64,
    _sample_rate: u32,
    _channels: u8,
) -> Result<DecodedSample, Error> {
    Err(Error::UnsupportedCompression(SampleCompression::Vorbis))
}

fn find_riff_chunk<'a>(data: &'a [u8], wanted: &[u8; 4]) -> Option<&'a [u8]> {
    if data.len() < 12 || &data[..4] != b"RIFF" {
        return None;
    }
    find_chunk_in_range(&data[12..], wanted)
}

fn find_chunk_in_range<'a>(mut data: &'a [u8], wanted: &[u8; 4]) -> Option<&'a [u8]> {
    while data.len() >= 8 {
        let id = &data[..4];
        let len = u32::from_le_bytes(data[4..8].try_into().ok()?) as usize;
        let end = 8usize.checked_add(len)?;
        if end > data.len() {
            return None;
        }
        let payload = &data[8..end];
        if id == wanted {
            return Some(payload);
        }
        if id == b"LIST"
            && payload.len() >= 4
            && let Some(found) = find_chunk_in_range(&payload[4..], wanted)
        {
            return Some(found);
        }
        data = &data[end + (len & 1).min(data.len().saturating_sub(end))..];
    }
    None
}

fn ogg_payload_end(data: &[u8], start: usize) -> Option<usize> {
    let mut offset = start;
    let mut serial = None;
    loop {
        let header_end = offset.checked_add(27)?;
        if header_end > data.len() || &data[offset..offset + 4] != b"OggS" {
            return None;
        }
        if data[offset + 4] != 0 {
            return None;
        }
        let page_serial = u32::from_le_bytes(data[offset + 14..offset + 18].try_into().ok()?);
        let segment_count = usize::from(data[offset + 26]);
        let lacing_end = header_end.checked_add(segment_count)?;
        if lacing_end > data.len() {
            return None;
        }
        let payload_len = data[header_end..lacing_end]
            .iter()
            .try_fold(0usize, |sum, segment| {
                sum.checked_add(usize::from(*segment))
            })?;
        let page_end = lacing_end.checked_add(payload_len)?;
        if page_end > data.len() {
            return None;
        }
        if serial.is_none() {
            serial = Some(page_serial);
        }
        if Some(page_serial) != serial {
            return None;
        }
        if data[offset + 5] & 0x04 != 0 {
            return Some(page_end);
        }
        offset = page_end;
        if &data[offset..].get(..4)? != b"OggS" {
            return None;
        }
    }
}

fn find_ogg_payload_at(data: &[u8], sample_id: u64) -> Option<&[u8]> {
    let sample_id = usize::try_from(sample_id).ok()?;
    let mut search_from = 0;
    for current_id in 0..=sample_id {
        let relative_start = data[search_from..]
            .windows(4)
            .position(|window| window == b"OggS")?;
        let start = search_from.checked_add(relative_start)?;
        let end = ogg_payload_end(data, start)?;
        if current_id == sample_id {
            return Some(&data[start..end]);
        }
        search_from = end;
    }
    None
}

/// Read the channel count from an SF3 Ogg/Vorbis identification packet without
/// invoking a codec. It is used only to describe materialized metadata; actual
/// decoding remains behind the `sf3-vorbis` feature.
fn sf3_ogg_channels(data: &[u8], sample_id: u64) -> Option<u8> {
    let payload = find_ogg_payload_at(data, sample_id)?;
    let header = payload
        .windows(7)
        .position(|window| window == b"\x01vorbis")?;
    payload
        .get(header + 11)
        .copied()
        .filter(|channels| (1..=2).contains(channels))
}

/// Render one scheduled sample action into deterministic interleaved PCM16 frames.
pub fn render_sample_action(
    sample: &DecodedSample,
    action: &SampleAction,
    output_rate: u32,
) -> Result<Vec<i16>, Error> {
    if output_rate == 0 {
        return Err(Error::InvalidConfig);
    }
    let SampleAction::Start {
        sample_id,
        parameters,
        event,
        ..
    } = action
    else {
        return Ok(Vec::new());
    };
    if *sample_id == 0 || event.duration_secs < 0.0 || !event.duration_secs.is_finite() {
        return Err(Error::InvalidEvent);
    }
    let channels = usize::from(sample.channels);
    if !(1..=2).contains(&channels) || !sample.pcm_i16.len().is_multiple_of(channels) {
        return Err(Error::InvalidSample);
    }
    let frames = (event.duration_secs * f64::from(output_rate)).ceil() as usize;
    let frames = frames.min(MAX_DECODED_FRAMES);
    let source_frames = sample.pcm_i16.len() / channels;
    let ratio = f64::from(sample.sample_rate) * f64::from(parameters.playback_rate_ratio)
        / f64::from(output_rate);
    if source_frames == 0 || !ratio.is_finite() || ratio <= 0.0 || !parameters.gain.is_finite() {
        return Err(Error::InvalidSample);
    }
    let mut output = Vec::with_capacity(frames * channels);
    let loop_range = parameters.loop_points.and_then(|points| {
        let start = usize::try_from(points.start_frame).ok()?;
        let end = usize::try_from(points.end_frame).ok()?;
        (start < end && end <= source_frames).then_some((start, end))
    });
    for frame in 0..frames {
        let mut source = frame as f64 * ratio;
        if let Some((loop_start, loop_end)) = loop_range
            && source >= loop_end as f64
        {
            source = loop_start as f64
                + (source - loop_start as f64).rem_euclid((loop_end - loop_start) as f64);
        }
        if source >= source_frames as f64 {
            output.extend(std::iter::repeat_n(0, channels));
            continue;
        }
        let source_frame = source as usize;
        let fraction = (source - source_frame as f64) as f32;
        let next_frame = match loop_range {
            Some((loop_start, loop_end)) if source_frame + 1 == loop_end => Some(loop_start),
            _ if source_frame + 1 < source_frames => Some(source_frame + 1),
            _ => None,
        };
        let t = frame as f32 / output_rate as f32;
        let envelope = if parameters.attack_secs > 0.0 && t < parameters.attack_secs {
            t / parameters.attack_secs
        } else if parameters.decay_secs > 0.0 && t < parameters.attack_secs + parameters.decay_secs
        {
            1.0 - (1.0 - parameters.sustain_level)
                * ((t - parameters.attack_secs) / parameters.decay_secs)
        } else {
            parameters.sustain_level
        };
        for channel in 0..channels {
            let current = f32::from(sample.pcm_i16[source_frame * channels + channel]);
            let next = next_frame
                .map(|index| f32::from(sample.pcm_i16[index * channels + channel]))
                .unwrap_or(0.0);
            let value = (current + (next - current) * fraction) * parameters.gain * envelope;
            output.push(value.clamp(-32768.0, 32767.0).round() as i16);
        }
    }
    Ok(output)
}

/// Render an action against a [`DecodedSampleRegion`] using its normalized loop coordinates.
pub fn render_sample_region_action(
    sample_region: &DecodedSampleRegion,
    action: &SampleAction,
    output_rate: u32,
) -> Result<Vec<i16>, Error> {
    let normalized = sample_region.normalize_action(action)?;
    render_sample_action(&sample_region.sample, &normalized, output_rate)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SoundFontPreset {
    pub bank: u16,
    pub program: u16,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SoundFontAsset {
    pub format: SoundFontFormat,
    /// FNV-1a 64-bit checksum of the bytes; independent of the source path.
    pub checksum: u64,
    pub provider_version: String,
    pub presets: Vec<SoundFontPreset>,
}

impl SoundFontAsset {
    pub fn preset(&self, bank: u16, program: u16) -> Result<&SoundFontPreset, Error> {
        self.presets
            .iter()
            .find(|p| p.bank == bank && p.program == program)
            .ok_or(Error::PresetNotFound { bank, program })
    }

    /// Attach provider-materialized zones to this loaded asset.
    ///
    /// The provider remains responsible for interpreting SF2/SF3 generators and
    /// sample tables. This method only validates the bounded, path-independent
    /// hand-off and makes the resulting snapshot available to downstream hosts.
    pub fn materialize_zones(
        self,
        zones: impl IntoIterator<Item = SoundFontPresetZone>,
        diagnostics: impl IntoIterator<Item = SoundFontZoneDiagnostic>,
    ) -> Result<MaterializedSoundFontAsset, Error> {
        MaterializedSoundFontAsset::new(self, zones, diagnostics)
    }
}

/// Typed, non-fatal information reported while a provider materializes zones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub enum SoundFontZoneDiagnostic {
    MissingSample {
        bank: u16,
        program: u16,
        sample_id: u64,
    },
    UnsupportedGenerator {
        bank: u16,
        program: u16,
        generator: String,
    },
    InvalidZone {
        bank: u16,
        program: u16,
        reason: String,
    },
    MissingSampleAt {
        location: SoundFontZoneLocation,
        sample_id: u64,
    },
    UnsupportedGeneratorAt {
        location: SoundFontZoneLocation,
        generator: String,
    },
    InvalidZoneAt {
        location: SoundFontZoneLocation,
        reason: String,
    },
    UnsupportedSampleTypeAt {
        location: SoundFontZoneLocation,
        sample_id: u64,
        sample_type: u16,
    },
    InvalidSampleLinkAt {
        location: SoundFontZoneLocation,
        sample_id: u64,
        linked_sample_id: u64,
        reason: String,
    },
}

/// Source coordinates inside an SF2/SF3 preset/instrument table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[non_exhaustive]
pub struct SoundFontZoneLocation {
    pub bank: u16,
    pub program: u16,
    pub preset_index: usize,
    pub preset_bag_index: Option<usize>,
    pub instrument_index: Option<usize>,
    pub instrument_bag_index: Option<usize>,
    pub generator_index: Option<usize>,
}

/// A loaded SoundFont plus its provider-owned, bounded zone materialization.
///
/// Keeping this as a wrapper preserves `SoundFontAsset` equality and the
/// metadata-only `load` API while still giving hosts one reusable snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterializedSoundFontAsset {
    pub asset: SoundFontAsset,
    zones: Vec<SoundFontPresetZone>,
    diagnostics: Vec<SoundFontZoneDiagnostic>,
}

impl MaterializedSoundFontAsset {
    fn new(
        asset: SoundFontAsset,
        zones: impl IntoIterator<Item = SoundFontPresetZone>,
        diagnostics: impl IntoIterator<Item = SoundFontZoneDiagnostic>,
    ) -> Result<Self, Error> {
        let mut zones: Vec<_> = zones.into_iter().collect();
        if zones.len() > MAX_MATERIALIZED_ZONES {
            return Err(Error::TooManyZones(zones.len()));
        }
        zones.sort_by_key(|zone| {
            (
                zone.bank,
                zone.program,
                u16::from(zone.region.key_max.saturating_sub(zone.region.key_min)),
                u16::from(
                    zone.region
                        .velocity_max
                        .saturating_sub(zone.region.velocity_min),
                ),
                zone.region.sample_id,
            )
        });

        let mut diagnostics: Vec<_> = diagnostics.into_iter().collect();
        if diagnostics.len() > MAX_ZONE_DIAGNOSTICS {
            return Err(Error::TooManyZoneDiagnostics(diagnostics.len()));
        }
        diagnostics.sort_by_key(|diagnostic| diagnostic.sort_key());
        Ok(Self {
            asset,
            zones,
            diagnostics,
        })
    }

    pub fn zones(&self) -> &[SoundFontPresetZone] {
        &self.zones
    }

    pub fn diagnostics(&self) -> &[SoundFontZoneDiagnostic] {
        &self.diagnostics
    }

    /// Return an owned snapshot for one bank/program without exposing provider data.
    pub fn snapshot_for_preset(
        &self,
        bank: u16,
        program: u16,
    ) -> Result<SoundFontZoneSnapshot, Error> {
        let preset = self.asset.preset(bank, program)?.clone();
        Ok(SoundFontZoneSnapshot {
            format: self.asset.format,
            checksum: self.asset.checksum,
            provider_version: self.asset.provider_version.clone(),
            preset,
            zones: self
                .zones
                .iter()
                .filter(|zone| zone.bank == bank && zone.program == program)
                .map(SoundFontPresetZone::resolved_metadata)
                .collect(),
            diagnostics: self
                .diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.matches_preset(bank, program))
                .cloned()
                .collect(),
        })
    }
}

/// Owned, deterministic zone metadata suitable for a browser/worker snapshot.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct SoundFontZoneSnapshot {
    pub format: SoundFontFormat,
    pub checksum: u64,
    pub provider_version: String,
    pub preset: SoundFontPreset,
    pub zones: Vec<ResolvedPresetZoneMetadata>,
    pub diagnostics: Vec<SoundFontZoneDiagnostic>,
}

impl SoundFontZoneDiagnostic {
    fn sort_key(&self) -> (u16, u16, u8, String) {
        match self {
            Self::MissingSample {
                bank,
                program,
                sample_id,
            } => (*bank, *program, 0, sample_id.to_string()),
            Self::UnsupportedGenerator {
                bank,
                program,
                generator,
            } => (*bank, *program, 1, generator.clone()),
            Self::InvalidZone {
                bank,
                program,
                reason,
            } => (*bank, *program, 2, reason.clone()),
            Self::MissingSampleAt {
                location,
                sample_id,
            } => (
                location.bank,
                location.program,
                3,
                format!("{location:?}:{sample_id}"),
            ),
            Self::UnsupportedGeneratorAt {
                location,
                generator,
            } => (
                location.bank,
                location.program,
                4,
                format!("{location:?}:{generator}"),
            ),
            Self::InvalidZoneAt { location, reason } => (
                location.bank,
                location.program,
                5,
                format!("{location:?}:{reason}"),
            ),
            Self::UnsupportedSampleTypeAt {
                location,
                sample_id,
                sample_type,
            } => (
                location.bank,
                location.program,
                6,
                format!("{location:?}:{sample_id}:{sample_type}"),
            ),
            Self::InvalidSampleLinkAt {
                location,
                sample_id,
                linked_sample_id,
                reason,
            } => (
                location.bank,
                location.program,
                7,
                format!("{location:?}:{sample_id}:{linked_sample_id}:{reason}"),
            ),
        }
    }

    fn matches_preset(&self, bank: u16, program: u16) -> bool {
        match self {
            Self::MissingSample {
                bank: diagnostic_bank,
                program: diagnostic_program,
                ..
            }
            | Self::UnsupportedGenerator {
                bank: diagnostic_bank,
                program: diagnostic_program,
                ..
            }
            | Self::InvalidZone {
                bank: diagnostic_bank,
                program: diagnostic_program,
                ..
            } => *diagnostic_bank == bank && *diagnostic_program == program,
            Self::MissingSampleAt { location, .. }
            | Self::UnsupportedGeneratorAt { location, .. }
            | Self::InvalidZoneAt { location, .. }
            | Self::UnsupportedSampleTypeAt { location, .. }
            | Self::InvalidSampleLinkAt { location, .. } => {
                location.bank == bank && location.program == program
            }
        }
    }
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    #[error("SoundFont is too large ({0} bytes)")]
    TooLarge(usize),
    #[error("invalid SoundFont RIFF header")]
    InvalidHeader,
    #[error("truncated SoundFont chunk")]
    Truncated,
    #[error("SoundFont preset table is missing or empty")]
    NoPresets,
    #[error("SoundFont contains too many presets ({0})")]
    TooManyPresets(usize),
    #[error("SoundFont contains too many materialized zones ({0})")]
    TooManyZones(usize),
    #[error("SoundFont contains too many zone diagnostics ({0})")]
    TooManyZoneDiagnostics(usize),
    #[error("SoundFont preset ({bank}, {program}) was not found")]
    PresetNotFound { bank: u16, program: u16 },
    #[error("invalid playback configuration")]
    InvalidConfig,
    #[error("playback event has invalid timing or velocity")]
    InvalidEvent,
    #[error("sample parameters are invalid")]
    InvalidSample,
    #[error("SoundFont zone is invalid: {0}")]
    InvalidZone(&'static str),
    #[error("SoundFont generator is unsupported: {0}")]
    UnsupportedGenerator(String),
    #[error("decoded sample is too large ({0} frames)")]
    SampleTooLarge(usize),
    #[error("provider does not support sample compression {0:?}")]
    UnsupportedCompression(SampleCompression),
    #[error("provider does not support capability: {0}")]
    UnsupportedProviderCapability(&'static str),
    #[error("SoundFont decode failed: {0}")]
    Decode(String),
    #[error("offline WAV output exceeds its {0}-byte limit")]
    OfflineOutputTooLarge(usize),
    #[error("offline WAV cannot render unsupported score feature: {0}")]
    UnsupportedOfflineFeature(&'static str),
}

/// Load only the bounded, path-independent metadata needed by a renderer.
///
/// Assets above [`MAX_ASSET_BYTES`] are rejected with [`Error::TooLarge`]. Hosts
/// that accept larger banks can use [`load_with_limit`].
pub fn load(data: &[u8], provider_version: impl Into<String>) -> Result<SoundFontAsset, Error> {
    load_with_limit(data, provider_version, MAX_ASSET_BYTES)
}

fn effective_asset_limit(max_bytes: usize) -> usize {
    max_bytes.min(MAX_ASSET_BYTES_HARD_CAP)
}

/// Like [`load`], with a host-chosen byte limit.
///
/// `max_bytes` is clamped to [`MAX_ASSET_BYTES_HARD_CAP`]. Assets above the
/// effective limit are rejected with [`Error::TooLarge`].
pub fn load_with_limit(
    data: &[u8],
    provider_version: impl Into<String>,
    max_bytes: usize,
) -> Result<SoundFontAsset, Error> {
    if data.len() > effective_asset_limit(max_bytes) {
        return Err(Error::TooLarge(data.len()));
    }
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"sfbk" {
        return Err(Error::InvalidHeader);
    }
    let format = if data.windows(4).any(|w| w == b"OggS") {
        SoundFontFormat::Sf3
    } else {
        SoundFontFormat::Sf2
    };
    let mut presets = Vec::new();
    let mut pos = 12;
    while pos < data.len() {
        if data.len() - pos < 8 {
            return Err(Error::Truncated);
        }
        let id = &data[pos..pos + 4];
        let len = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        let start = pos + 8;
        let end = start.checked_add(len).ok_or(Error::Truncated)?;
        if end > data.len() {
            return Err(Error::Truncated);
        }
        if id == b"phdr" {
            parse_presets(&data[start..end], &mut presets)?;
        }
        if id == b"LIST" && len >= 4 && &data[start..start + 4] == b"pdta" {
            parse_pdta(&data[start + 4..end], &mut presets)?;
        }
        pos = end + (len & 1);
        if pos > data.len() {
            return Err(Error::Truncated);
        }
    }
    presets.sort_by_key(|p| (p.bank, p.program));
    presets.dedup_by_key(|p| (p.bank, p.program));
    if presets.is_empty() {
        return Err(Error::NoPresets);
    }
    Ok(SoundFontAsset {
        format,
        checksum: fnv1a(data),
        provider_version: provider_version.into(),
        presets,
    })
}

/// Load a SoundFont and materialize the supported preset/instrument generator subset.
///
/// This remains a metadata operation: sample bytes are not decoded and unsupported
/// generators are reported as diagnostics. Providers that need a larger generator
/// projection can still construct [`SoundFontPresetZone`] values themselves.
pub fn load_materialized(
    data: &[u8],
    provider_version: impl Into<String>,
) -> Result<MaterializedSoundFontAsset, Error> {
    load_materialized_with_limit(data, provider_version, MAX_ASSET_BYTES)
}

/// Like [`load_materialized`], with a host-chosen byte limit.
///
/// `max_bytes` is clamped to [`MAX_ASSET_BYTES_HARD_CAP`].
pub fn load_materialized_with_limit(
    data: &[u8],
    provider_version: impl Into<String>,
    max_bytes: usize,
) -> Result<MaterializedSoundFontAsset, Error> {
    let asset = load_with_limit(data, provider_version, max_bytes)?;
    let (zones, diagnostics) = parse_materialized_zones(data, asset.format)?;
    asset.materialize_zones(zones, diagnostics)
}

#[derive(Debug, Clone, Copy)]
struct SfPresetHeader {
    bank: u16,
    program: u16,
    bag_index: usize,
}

#[derive(Debug, Clone, Copy)]
struct SfInstrumentHeader {
    bag_index: usize,
}

#[derive(Debug, Clone, Copy)]
struct SfBag {
    generator_index: usize,
}

#[derive(Debug, Clone, Copy)]
struct SfGenerator {
    operator: u16,
    amount: i16,
}

#[derive(Debug, Clone, Copy)]
struct SfSampleHeader {
    start: u32,
    end: u32,
    start_loop: u32,
    end_loop: u32,
    sample_rate: u32,
    root_key: u8,
    sample_link: u16,
    sample_type: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SampleLayoutError {
    UnsupportedType {
        sample_type: u16,
    },
    InvalidLink {
        linked_sample_id: u64,
        reason: &'static str,
    },
}

fn sample_channel_layout(
    samples: &[SfSampleHeader],
    sample_index: usize,
    format: SoundFontFormat,
) -> Result<SampleChannelLayout, SampleLayoutError> {
    let sample = samples
        .get(sample_index)
        .ok_or(SampleLayoutError::InvalidLink {
            linked_sample_id: sample_index as u64,
            reason: "sample index",
        })?;
    let sample_type = match (format, sample.sample_type) {
        // SF3 marks compressed variants with bit 0x10 while retaining the
        // SF2 mono/right/left low bits.
        (SoundFontFormat::Sf3, 0x11) => 1,
        (SoundFontFormat::Sf3, 0x12) => 2,
        (SoundFontFormat::Sf3, 0x14) => 4,
        _ => sample.sample_type,
    };
    match sample_type {
        1 => Ok(SampleChannelLayout::Mono),
        2 | 4 => {
            // FluidR3Mono and similar SF3 assets retain the compressed
            // left/right marker while storing a standalone mono Ogg stream
            // with a zero link.  It is not a stereo pair; expose its actual
            // one-channel decode contract instead of inventing a partner.
            if format == SoundFontFormat::Sf3 && sample.sample_link == 0 {
                return Ok(SampleChannelLayout::Mono);
            }
            let linked_index = usize::from(sample.sample_link);
            let Some(linked) = samples.get(linked_index) else {
                return Err(SampleLayoutError::InvalidLink {
                    linked_sample_id: u64::from(sample.sample_link),
                    reason: "linked sample index",
                });
            };
            let expected_type = if sample_type == 2 { 4 } else { 2 };
            let linked_type = match (format, linked.sample_type) {
                (SoundFontFormat::Sf3, 0x11) => 1,
                (SoundFontFormat::Sf3, 0x12) => 2,
                (SoundFontFormat::Sf3, 0x14) => 4,
                _ => linked.sample_type,
            };
            if linked_type != expected_type {
                return Err(SampleLayoutError::InvalidLink {
                    linked_sample_id: u64::from(sample.sample_link),
                    reason: "linked sample type",
                });
            }
            if usize::from(linked.sample_link) != sample_index {
                return Err(SampleLayoutError::InvalidLink {
                    linked_sample_id: u64::from(sample.sample_link),
                    reason: "linked sample back-reference",
                });
            }
            if sample.sample_rate != linked.sample_rate
                || sample.end.saturating_sub(sample.start)
                    != linked.end.saturating_sub(linked.start)
                || sample.start_loop.saturating_sub(sample.start)
                    != linked.start_loop.saturating_sub(linked.start)
                || sample.end_loop.saturating_sub(sample.start)
                    != linked.end_loop.saturating_sub(linked.start)
            {
                return Err(SampleLayoutError::InvalidLink {
                    linked_sample_id: u64::from(sample.sample_link),
                    reason: "linked sample frame layout",
                });
            }
            Ok(SampleChannelLayout::LinkedStereo {
                channel: if sample_type == 4 {
                    StereoChannel::Left
                } else {
                    StereoChannel::Right
                },
                linked_sample_id: u64::from(sample.sample_link),
            })
        }
        _ => Err(SampleLayoutError::UnsupportedType {
            sample_type: sample.sample_type,
        }),
    }
}

#[derive(Debug, Default)]
struct SfTables {
    presets: Vec<SfPresetHeader>,
    preset_bags: Vec<SfBag>,
    preset_generators: Vec<SfGenerator>,
    instruments: Vec<SfInstrumentHeader>,
    instrument_bags: Vec<SfBag>,
    instrument_generators: Vec<SfGenerator>,
    samples: Vec<SfSampleHeader>,
}

#[derive(Debug, Default)]
struct BoundedZoneDiagnostics(Vec<SoundFontZoneDiagnostic>);

impl BoundedZoneDiagnostics {
    fn push(&mut self, diagnostic: SoundFontZoneDiagnostic) {
        if self.0.len() < MAX_ZONE_DIAGNOSTICS {
            self.0.push(diagnostic);
        }
    }

    fn into_inner(self) -> Vec<SoundFontZoneDiagnostic> {
        self.0
    }
}

fn bag_generators<'a>(
    bags: &[SfBag],
    generators: &'a [SfGenerator],
    bag_index: usize,
) -> Option<&'a [SfGenerator]> {
    let bag = bags.get(bag_index)?;
    let end = bags
        .get(bag_index + 1)
        .map_or(generators.len(), |next| next.generator_index);
    if bag.generator_index <= end && end <= generators.len() {
        Some(&generators[bag.generator_index..end])
    } else {
        None
    }
}

fn parse_materialized_zones(
    data: &[u8],
    format: SoundFontFormat,
) -> Result<(Vec<SoundFontPresetZone>, Vec<SoundFontZoneDiagnostic>), Error> {
    let tables = parse_sf_tables(data)?;
    let (mut zones, diagnostics) = materialize_tables(&tables, format)?;
    if format == SoundFontFormat::Sf3 {
        for zone in &mut zones {
            if sf3_ogg_channels(data, zone.region.sample_id) == Some(2) {
                zone.channel_layout = SampleChannelLayout::InterleavedStereo;
            }
        }
    }
    Ok((zones, diagnostics))
}

fn materialize_tables(
    tables: &SfTables,
    format: SoundFontFormat,
) -> Result<(Vec<SoundFontPresetZone>, Vec<SoundFontZoneDiagnostic>), Error> {
    if tables.presets.is_empty() || tables.instruments.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut zones = Vec::new();
    let mut diagnostics = BoundedZoneDiagnostics::default();
    for (preset_index, preset) in tables.presets.iter().enumerate() {
        let preset_end = tables
            .presets
            .get(preset_index + 1)
            .map_or(tables.preset_bags.len(), |next| next.bag_index);
        if preset.bag_index >= preset_end || preset_end > tables.preset_bags.len() {
            diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                location: zone_location(preset, preset_index, None, None, None),
                reason: "preset bag range".into(),
            });
            continue;
        }
        let preset_global_generators = bag_generators(
            &tables.preset_bags,
            &tables.preset_generators,
            preset.bag_index,
        )
        .filter(|generators| !generators.iter().any(|generator| generator.operator == 41));
        for bag_index in preset.bag_index..preset_end {
            let bag_next = tables
                .preset_bags
                .get(bag_index + 1)
                .map_or(tables.preset_generators.len(), |bag| bag.generator_index);
            let bag = tables.preset_bags[bag_index];
            if bag.generator_index > bag_next || bag_next > tables.preset_generators.len() {
                diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                    location: zone_location(preset, preset_index, Some(bag_index), None, None),
                    reason: "preset generator range".into(),
                });
                continue;
            }
            let preset_generators = &tables.preset_generators[bag.generator_index..bag_next];
            let instrument_index = preset_generators
                .iter()
                .find(|generator| generator.operator == 41)
                .map(|generator| generator.amount as usize);
            let Some(instrument_index) = instrument_index else {
                continue;
            };
            let Some(instrument) = tables.instruments.get(instrument_index) else {
                diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                    location: zone_location(
                        preset,
                        preset_index,
                        Some(bag_index),
                        Some(instrument_index),
                        None,
                    ),
                    reason: "instrument index".into(),
                });
                continue;
            };
            let instrument_end = tables
                .instruments
                .get(instrument_index + 1)
                .map_or(tables.instrument_bags.len(), |next| next.bag_index);
            if instrument.bag_index >= instrument_end
                || instrument_end > tables.instrument_bags.len()
            {
                diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                    location: zone_location(
                        preset,
                        preset_index,
                        Some(bag_index),
                        Some(instrument_index),
                        None,
                    ),
                    reason: "instrument bag range".into(),
                });
                continue;
            }
            let instrument_global_generators = bag_generators(
                &tables.instrument_bags,
                &tables.instrument_generators,
                instrument.bag_index,
            )
            .filter(|generators| !generators.iter().any(|generator| generator.operator == 53));
            for instrument_bag_index in instrument.bag_index..instrument_end {
                let instrument_bag = tables.instrument_bags[instrument_bag_index];
                let instrument_next = tables
                    .instrument_bags
                    .get(instrument_bag_index + 1)
                    .map_or(tables.instrument_generators.len(), |next| {
                        next.generator_index
                    });
                if instrument_bag.generator_index > instrument_next
                    || instrument_next > tables.instrument_generators.len()
                {
                    diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                        location: zone_location(
                            preset,
                            preset_index,
                            Some(bag_index),
                            Some(instrument_index),
                            Some(instrument_bag_index),
                        ),
                        reason: "instrument generator range".into(),
                    });
                    continue;
                }
                let instrument_generators =
                    &tables.instrument_generators[instrument_bag.generator_index..instrument_next];
                let sample_index = instrument_generators
                    .iter()
                    .find(|generator| generator.operator == 53)
                    .map(|generator| generator.amount as usize);
                let Some(sample_index) = sample_index else {
                    continue;
                };
                let Some(sample) = tables.samples.get(sample_index).copied() else {
                    diagnostics.push(SoundFontZoneDiagnostic::MissingSampleAt {
                        location: zone_location(
                            preset,
                            preset_index,
                            Some(bag_index),
                            Some(instrument_index),
                            Some(instrument_bag_index),
                        ),
                        sample_id: sample_index as u64,
                    });
                    continue;
                };
                let mut projection = ZoneProjection::default();
                let mut supported = true;
                for (generator_offset, generator) in preset_global_generators
                    .iter()
                    .flat_map(|generators| generators.iter())
                    .chain(preset_generators)
                    .chain(
                        instrument_global_generators
                            .iter()
                            .flat_map(|generators| generators.iter()),
                    )
                    .chain(instrument_generators)
                    .enumerate()
                {
                    if !projection.apply(*generator) {
                        diagnostics.push(SoundFontZoneDiagnostic::UnsupportedGeneratorAt {
                            location: SoundFontZoneLocation {
                                generator_index: Some(
                                    if generator_offset < preset_generators.len() {
                                        bag.generator_index + generator_offset
                                    } else {
                                        instrument_bag.generator_index + generator_offset
                                            - preset_generators.len()
                                    },
                                ),
                                ..zone_location(
                                    preset,
                                    preset_index,
                                    Some(bag_index),
                                    Some(instrument_index),
                                    Some(instrument_bag_index),
                                )
                            },
                            // Every generator acorde reads is applied, so a refused one is unknown here.
                            generator: "unknown".into(),
                        });
                        supported = false;
                    }
                }
                if !supported {
                    continue;
                }
                let location = zone_location(
                    preset,
                    preset_index,
                    Some(bag_index),
                    Some(instrument_index),
                    Some(instrument_bag_index),
                );
                let channel_layout =
                    match sample_channel_layout(&tables.samples, sample_index, format) {
                        Ok(layout) => layout,
                        Err(SampleLayoutError::UnsupportedType { sample_type }) => {
                            diagnostics.push(SoundFontZoneDiagnostic::UnsupportedSampleTypeAt {
                                location,
                                sample_id: sample_index as u64,
                                sample_type,
                            });
                            continue;
                        }
                        Err(SampleLayoutError::InvalidLink {
                            linked_sample_id,
                            reason,
                        }) => {
                            diagnostics.push(SoundFontZoneDiagnostic::InvalidSampleLinkAt {
                                location,
                                sample_id: sample_index as u64,
                                linked_sample_id,
                                reason: reason.into(),
                            });
                            continue;
                        }
                    };
                match projection.into_region(sample, sample_index as u64, format) {
                    Ok(region) => {
                        match SoundFontPresetZone::with_channel_layout(
                            preset.bank,
                            preset.program,
                            region,
                            channel_layout,
                        ) {
                            Ok(zone) => zones.push(zone),
                            Err(error) => {
                                diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                                    location: zone_location(
                                        preset,
                                        preset_index,
                                        Some(bag_index),
                                        Some(instrument_index),
                                        Some(instrument_bag.generator_index),
                                    ),
                                    reason: error.to_string(),
                                })
                            }
                        }
                    }
                    Err(reason) => diagnostics.push(SoundFontZoneDiagnostic::InvalidZoneAt {
                        location: zone_location(
                            preset,
                            preset_index,
                            Some(bag_index),
                            Some(instrument_index),
                            Some(instrument_bag.generator_index),
                        ),
                        reason,
                    }),
                }
            }
        }
    }
    Ok((zones, diagnostics.into_inner()))
}

fn zone_location(
    preset: &SfPresetHeader,
    preset_index: usize,
    preset_bag_index: Option<usize>,
    instrument_index: Option<usize>,
    instrument_bag_index: Option<usize>,
) -> SoundFontZoneLocation {
    SoundFontZoneLocation {
        bank: preset.bank,
        program: preset.program,
        preset_index,
        preset_bag_index,
        instrument_index,
        instrument_bag_index,
        generator_index: None,
    }
}

#[derive(Debug)]
struct ZoneProjection {
    key_min: u8,
    key_max: u8,
    velocity_min: u8,
    velocity_max: u8,
    root_key: Option<u8>,
    fine_tune_cents: i16,
    attenuation_db: f32,
    start_offset: i32,
    end_offset: i32,
    start_loop_offset: i32,
    end_loop_offset: i32,
    sample_modes: u16,
    release_timecents: Option<i16>,
}

impl Default for ZoneProjection {
    fn default() -> Self {
        Self {
            key_min: 0,
            key_max: 127,
            velocity_min: 1,
            velocity_max: 127,
            root_key: None,
            fine_tune_cents: 0,
            attenuation_db: 0.0,
            start_offset: 0,
            end_offset: 0,
            start_loop_offset: 0,
            end_loop_offset: 0,
            sample_modes: 0,
            release_timecents: None,
        }
    }
}

impl ZoneProjection {
    /// Apply generators in SoundFont inheritance order: preset global, preset local,
    /// instrument global, then instrument local. Range/root/mode values use the last supported
    /// value, while additive offsets, attenuation, and fine tune accumulate.
    fn apply(&mut self, generator: SfGenerator) -> bool {
        match generator.operator {
            0 => {
                self.start_offset = self
                    .start_offset
                    .saturating_add(i32::from(generator.amount))
            }
            1 => self.end_offset = self.end_offset.saturating_add(i32::from(generator.amount)),
            2 => {
                self.start_loop_offset = self
                    .start_loop_offset
                    .saturating_add(i32::from(generator.amount))
            }
            3 => {
                self.end_loop_offset = self
                    .end_loop_offset
                    .saturating_add(i32::from(generator.amount))
            }
            38 => self.release_timecents = Some(generator.amount),
            41 | 53 => {}
            43 => {
                self.key_min = generator.amount as u16 as u8;
                self.key_max = (generator.amount as u16 >> 8) as u8;
            }
            44 => {
                self.velocity_min = generator.amount as u16 as u8;
                self.velocity_max = (generator.amount as u16 >> 8) as u8;
            }
            48 => self.attenuation_db += f32::from(generator.amount) / 10.0,
            52 => self.fine_tune_cents = self.fine_tune_cents.saturating_add(generator.amount),
            54 => self.sample_modes = generator.amount as u16,
            58 => self.root_key = Some(generator.amount as u16 as u8),
            _ => return false,
        }
        true
    }

    fn into_region(
        self,
        sample: SfSampleHeader,
        sample_id: u64,
        format: SoundFontFormat,
    ) -> Result<SampleRegion, String> {
        let start = offset_frame(sample.start, self.start_offset)?;
        let end = offset_frame(sample.end, self.end_offset)?;
        if start >= end {
            return Err("sample frame range".into());
        }
        let loop_points = if self.sample_modes & 3 != 0 {
            let loop_start = offset_frame(sample.start_loop, self.start_loop_offset)?;
            let loop_end = offset_frame(sample.end_loop, self.end_loop_offset)?;
            Some(SampleLoop {
                start_frame: loop_start,
                end_frame: loop_end,
            })
        } else {
            None
        };
        // SF2 `smpl` is one shared PCM array, while SF3 maps every sample
        // header to a distinct Ogg logical stream.  SF3 regions must be
        // stream-relative before the decoder crops the selected payload.
        let (start, end, loop_points) = if format == SoundFontFormat::Sf3 {
            let normalize = |frame: u32| {
                frame
                    .checked_sub(sample.start)
                    .ok_or_else(|| "SF3 sample frame range".to_string())
            };
            let normalized_loop = loop_points
                .map(|points| {
                    Ok::<SampleLoop, String>(SampleLoop {
                        start_frame: normalize(points.start_frame)?,
                        end_frame: normalize(points.end_frame)?,
                    })
                })
                .transpose()?;
            (normalize(start)?, normalize(end)?, normalized_loop)
        } else {
            (start, end, loop_points)
        };
        Ok(SampleRegion {
            sample_id,
            start_frame: start,
            end_frame: end,
            key_min: self.key_min,
            key_max: self.key_max,
            velocity_min: self.velocity_min.max(1),
            velocity_max: self.velocity_max,
            root_key: self.root_key.unwrap_or(sample.root_key),
            fine_tune_cents: self.fine_tune_cents,
            attenuation_db: self.attenuation_db,
            sample_rate: sample.sample_rate,
            compression: match format {
                SoundFontFormat::Sf2 => SampleCompression::Pcm16,
                SoundFontFormat::Sf3 => SampleCompression::Vorbis,
            },
            loop_points,
            attack_secs: 0.0,
            decay_secs: 0.0,
            sustain_level: 1.0,
            release_secs: self
                .release_timecents
                .map_or(0.0, |value| 2.0_f32.powf(f32::from(value) / 1200.0)),
        })
    }
}

fn offset_frame(base: u32, offset: i32) -> Result<u32, String> {
    let value = i64::from(base) + i64::from(offset);
    if value < 0 || value > i64::from(u32::MAX) {
        return Err("sample offset overflow".into());
    }
    Ok(value as u32)
}

fn parse_sf_tables(data: &[u8]) -> Result<SfTables, Error> {
    let mut tables = SfTables::default();
    let mut pos = 12;
    while pos < data.len() {
        let (id, payload, next) = next_chunk(data, pos)?;
        if &id == b"LIST" && payload.len() >= 4 && &payload[..4] == b"pdta" {
            parse_pdta_tables(&payload[4..], &mut tables)?;
        }
        pos = next;
    }
    Ok(tables)
}

fn parse_pdta_tables(data: &[u8], tables: &mut SfTables) -> Result<(), Error> {
    let mut pos = 0;
    while pos < data.len() {
        let (id, payload, next) = next_chunk(data, pos)?;
        match &id {
            b"phdr" => tables.presets = parse_preset_headers(payload)?,
            b"pbag" => tables.preset_bags = parse_bags(payload)?,
            b"pgen" => tables.preset_generators = parse_generators(payload)?,
            b"inst" => tables.instruments = parse_instrument_headers(payload)?,
            b"ibag" => tables.instrument_bags = parse_bags(payload)?,
            b"igen" => tables.instrument_generators = parse_generators(payload)?,
            b"shdr" => tables.samples = parse_sample_headers(payload)?,
            _ => {}
        }
        pos = next;
    }
    Ok(())
}

fn next_chunk(data: &[u8], pos: usize) -> Result<([u8; 4], &[u8], usize), Error> {
    if data.len().saturating_sub(pos) < 8 {
        return Err(Error::Truncated);
    }
    let id = [data[pos], data[pos + 1], data[pos + 2], data[pos + 3]];
    let len =
        u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
    let start = pos + 8;
    let end = start.checked_add(len).ok_or(Error::Truncated)?;
    let next = end.checked_add(len & 1).ok_or(Error::Truncated)?;
    if end > data.len() || next > data.len() {
        return Err(Error::Truncated);
    }
    Ok((id, &data[start..end], next))
}

fn parse_preset_headers(data: &[u8]) -> Result<Vec<SfPresetHeader>, Error> {
    const RECORD: usize = 38;
    if data.len() < RECORD || !data.len().is_multiple_of(RECORD) {
        return Err(Error::Truncated);
    }
    Ok(data
        .as_chunks::<RECORD>()
        .0
        .iter()
        .take(data.len() / RECORD - 1)
        .map(|record| SfPresetHeader {
            program: u16::from_le_bytes([record[20], record[21]]),
            bank: u16::from_le_bytes([record[22], record[23]]),
            bag_index: usize::from(u16::from_le_bytes([record[24], record[25]])),
        })
        .collect())
}

fn parse_instrument_headers(data: &[u8]) -> Result<Vec<SfInstrumentHeader>, Error> {
    const RECORD: usize = 22;
    if data.len() < RECORD || !data.len().is_multiple_of(RECORD) {
        return Err(Error::Truncated);
    }
    Ok(data
        .as_chunks::<RECORD>()
        .0
        .iter()
        .take(data.len() / RECORD - 1)
        .map(|record| SfInstrumentHeader {
            bag_index: usize::from(u16::from_le_bytes([record[20], record[21]])),
        })
        .collect())
}

fn parse_bags(data: &[u8]) -> Result<Vec<SfBag>, Error> {
    if data.len() < 4 || !data.len().is_multiple_of(4) {
        return Err(Error::Truncated);
    }
    Ok(data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|record| SfBag {
            generator_index: usize::from(u16::from_le_bytes([record[0], record[1]])),
        })
        .collect())
}

fn parse_generators(data: &[u8]) -> Result<Vec<SfGenerator>, Error> {
    if data.len() < 4 || !data.len().is_multiple_of(4) {
        return Err(Error::Truncated);
    }
    Ok(data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|record| SfGenerator {
            operator: u16::from_le_bytes([record[0], record[1]]),
            amount: i16::from_le_bytes([record[2], record[3]]),
        })
        .collect())
}

fn parse_sample_headers(data: &[u8]) -> Result<Vec<SfSampleHeader>, Error> {
    const RECORD: usize = 46;
    if data.len() < RECORD || !data.len().is_multiple_of(RECORD) {
        return Err(Error::Truncated);
    }
    Ok(data
        .as_chunks::<RECORD>()
        .0
        .iter()
        .take(data.len() / RECORD - 1)
        .map(|record| SfSampleHeader {
            start: u32::from_le_bytes([record[20], record[21], record[22], record[23]]),
            end: u32::from_le_bytes([record[24], record[25], record[26], record[27]]),
            start_loop: u32::from_le_bytes([record[28], record[29], record[30], record[31]]),
            end_loop: u32::from_le_bytes([record[32], record[33], record[34], record[35]]),
            sample_rate: u32::from_le_bytes([record[36], record[37], record[38], record[39]]),
            root_key: record[40],
            sample_link: u16::from_le_bytes([record[42], record[43]]),
            sample_type: u16::from_le_bytes([record[44], record[45]]),
        })
        .collect())
}

fn parse_pdta(data: &[u8], presets: &mut Vec<SoundFontPreset>) -> Result<(), Error> {
    let mut pos = 0;
    while pos < data.len() {
        if data.len() - pos < 8 {
            return Err(Error::Truncated);
        }
        let len = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        let start = pos + 8;
        let end = start.checked_add(len).ok_or(Error::Truncated)?;
        if end > data.len() {
            return Err(Error::Truncated);
        }
        if &data[pos..pos + 4] == b"phdr" {
            parse_presets(&data[start..end], presets)?;
        }
        pos = end + (len & 1);
    }
    Ok(())
}

fn parse_presets(data: &[u8], presets: &mut Vec<SoundFontPreset>) -> Result<(), Error> {
    const RECORD: usize = 38;
    if data.len() < RECORD || !data.len().is_multiple_of(RECORD) {
        return Err(Error::Truncated);
    }
    let count = data.len() / RECORD;
    if count > MAX_PRESETS + 1 {
        return Err(Error::TooManyPresets(count));
    }
    for record in data
        .as_chunks::<RECORD>()
        .0
        .iter()
        .take(count.saturating_sub(1))
    {
        let name_end = record[..20].iter().position(|b| *b == 0).unwrap_or(20);
        let name = String::from_utf8_lossy(&record[..name_end])
            .trim()
            .to_owned();
        let program = u16::from_le_bytes([record[20], record[21]]);
        let bank = u16::from_le_bytes([record[22], record[23]]);
        presets.push(SoundFontPreset {
            bank,
            program,
            name,
        });
        if presets.len() > MAX_PRESETS {
            return Err(Error::TooManyPresets(presets.len()));
        }
    }
    Ok(())
}

fn fnv1a(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VoiceStealing {
    Oldest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackConfig {
    pub max_polyphony: usize,
    pub voice_stealing: VoiceStealing,
    pub max_cached_samples: usize,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SampleVoiceParameters {
    pub playback_rate_ratio: f32,
    pub gain: f32,
    pub loop_points: Option<SampleLoop>,
    pub attack_secs: f32,
    pub decay_secs: f32,
    pub sustain_level: f32,
    pub release_secs: f32,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum SampleAction {
    Start {
        voice_id: u64,
        sample_id: u64,
        event: Box<PlaybackEvent>,
        parameters: SampleVoiceParameters,
    },
    Stop {
        voice_id: u64,
        release_secs: f32,
    },
}

/// Build a deterministic provider action for one `PlaybackEvent` and selected region.
pub fn schedule_sample_note_on(
    voice_id: u64,
    event: PlaybackEvent,
    region: &SampleRegion,
    velocity_exponent: f32,
) -> Result<SampleAction, Error> {
    validate_sample_region(region)?;
    if !region.contains(event.pitch_midi, event.velocity) {
        return Err(Error::InvalidSample);
    }
    let gain = velocity_gain(event.velocity, velocity_exponent)?
        * 10.0_f32.powf(-region.attenuation_db / 20.0);
    let semitones = f32::from(event.pitch_midi) - f32::from(region.root_key)
        + f32::from(region.fine_tune_cents) / 100.0;
    let playback_rate_ratio = 2.0_f32.powf(semitones / 12.0);
    Ok(SampleAction::Start {
        voice_id,
        sample_id: region.sample_id,
        event: Box::new(event),
        parameters: SampleVoiceParameters {
            playback_rate_ratio,
            gain,
            loop_points: region.loop_points,
            attack_secs: region.attack_secs,
            decay_secs: region.decay_secs,
            sustain_level: region.sustain_level,
            release_secs: region.release_secs,
        },
    })
}

/// Small deterministic FIFO sample cache. The provider owns decoded sample memory.
#[derive(Debug, Clone)]
pub struct SampleCache {
    capacity: usize,
    ids: Vec<u64>,
}

impl SampleCache {
    pub fn new(capacity: usize) -> Result<Self, Error> {
        if capacity == 0 {
            return Err(Error::InvalidConfig);
        }
        Ok(Self {
            capacity,
            ids: Vec::new(),
        })
    }

    pub fn touch(&mut self, sample_id: u64) {
        self.ids.retain(|id| *id != sample_id);
        if self.ids.len() >= self.capacity {
            self.ids.remove(0);
        }
        self.ids.push(sample_id);
    }

    pub fn contains(&self, sample_id: u64) -> bool {
        self.ids.contains(&sample_id)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn clear(&mut self) {
        self.ids.clear();
    }
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            max_polyphony: 64,
            voice_stealing: VoiceStealing::Oldest,
            max_cached_samples: 128,
        }
    }
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Action {
    NoteOn {
        voice_id: u64,
        event: Box<PlaybackEvent>,
    },
    NoteOff {
        voice_id: u64,
        release_secs: f64,
    },
    VoiceStolen {
        voice_id: u64,
    },
}

#[derive(Debug, Clone)]
struct Voice {
    id: u64,
    address: Option<String>,
    released: bool,
}

/// State machine for a renderer. The renderer consumes [`Action`] values.
/// `PlaybackEvent` remains unchanged and is forwarded intact on note-on.
#[derive(Debug, Clone)]
pub struct PlaybackBoundary {
    config: PlaybackConfig,
    voices: Vec<Voice>,
    next_id: u64,
    sustain: bool,
    cached_samples: Vec<u64>,
}

impl PlaybackBoundary {
    pub fn new(config: PlaybackConfig) -> Result<Self, Error> {
        if config.max_polyphony == 0
            || config.max_polyphony > MAX_POLYPHONY
            || config.max_cached_samples == 0
        {
            return Err(Error::InvalidConfig);
        }
        Ok(Self {
            config,
            voices: Vec::new(),
            next_id: 1,
            sustain: false,
            cached_samples: Vec::new(),
        })
    }

    pub fn note_on(&mut self, event: PlaybackEvent) -> Result<Vec<Action>, Error> {
        if !event.time_secs.is_finite()
            || !event.duration_secs.is_finite()
            || event.duration_secs < 0.0
            || event.velocity == 0
            || event.velocity > 127
        {
            return Err(Error::InvalidEvent);
        }
        let mut actions = Vec::new();
        if self.voices.len() >= self.config.max_polyphony {
            let stolen = self.voices.remove(0);
            actions.push(Action::VoiceStolen {
                voice_id: stolen.id,
            });
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.voices.push(Voice {
            id,
            address: event.address.clone(),
            released: false,
        });
        actions.push(Action::NoteOn {
            voice_id: id,
            event: Box::new(event),
        });
        Ok(actions)
    }

    pub fn note_off(
        &mut self,
        address: Option<&str>,
        release_secs: f64,
    ) -> Result<Vec<Action>, Error> {
        if !release_secs.is_finite() || release_secs < 0.0 {
            return Err(Error::InvalidEvent);
        }
        let index = self
            .voices
            .iter()
            .position(|v| !v.released && v.address.as_deref() == address);
        if let Some(index) = index {
            if self.sustain {
                self.voices[index].released = true;
                return Ok(Vec::new());
            }
            let voice = self.voices.remove(index);
            return Ok(vec![Action::NoteOff {
                voice_id: voice.id,
                release_secs,
            }]);
        }
        Ok(Vec::new())
    }

    pub fn set_sustain(&mut self, down: bool, release_secs: f64) -> Result<Vec<Action>, Error> {
        if !release_secs.is_finite() || release_secs < 0.0 {
            return Err(Error::InvalidEvent);
        }
        let was_down = self.sustain;
        self.sustain = down;
        if was_down && !down {
            let released = self
                .voices
                .iter()
                .filter(|v| v.released)
                .map(|v| v.id)
                .collect::<Vec<_>>();
            self.voices.retain(|v| !v.released);
            return Ok(released
                .into_iter()
                .map(|voice_id| Action::NoteOff {
                    voice_id,
                    release_secs,
                })
                .collect());
        }
        Ok(Vec::new())
    }

    pub fn cleanup(&mut self) {
        self.voices.clear();
        self.cached_samples.clear();
    }
    pub fn cache_sample(&mut self, sample_id: u64) {
        if !self.cached_samples.contains(&sample_id) {
            if self.cached_samples.len() >= self.config.max_cached_samples {
                self.cached_samples.remove(0);
            }
            self.cached_samples.push(sample_id);
        }
    }
    pub fn cached_sample_count(&self) -> usize {
        self.cached_samples.len()
    }
    pub fn active_voice_count(&self) -> usize {
        self.voices.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(address: &str, velocity: u8) -> PlaybackEvent {
        {
            let mut value = PlaybackEvent::default();
            value.address = Some(address.into());
            value.time_beats = 0.0;
            value.time_secs = 0.0;
            value.pitch_midi = 60;
            value.pitch_midi_cents = 6000;
            value.post_note_pause_beats = 0.0;
            value.velocity = velocity;
            value.duration_beats = 1.0;
            value.duration_secs = 1.0;
            value.part_index = 0;
            value.channel = 0;
            value.program = 0;
            value
        }
    }

    fn region(sample_id: u64, key_min: u8, key_max: u8) -> SampleRegion {
        SampleRegion {
            sample_id,
            start_frame: 0,
            end_frame: 1_000,
            key_min,
            key_max,
            velocity_min: 1,
            velocity_max: 127,
            root_key: 60,
            fine_tune_cents: 0,
            attenuation_db: 0.0,
            sample_rate: 44_100,
            compression: SampleCompression::Pcm16,
            loop_points: Some(SampleLoop {
                start_frame: 10,
                end_frame: 100,
            }),
            attack_secs: 0.01,
            decay_secs: 0.2,
            sustain_level: 0.8,
            release_secs: 0.3,
        }
    }

    #[test]
    fn region_selection_prefers_narrowest_matching_zone() {
        let regions = [region(20, 0, 127), region(10, 60, 60)];
        assert_eq!(
            select_sample_region(&regions, 60, 100).map(|r| r.sample_id),
            Some(10)
        );
        assert_eq!(
            select_sample_region(&regions, 61, 100).map(|r| r.sample_id),
            Some(20)
        );
    }

    #[test]
    fn preset_zone_selection_preserves_bank_program_and_bounds() {
        let zones = vec![
            SoundFontPresetZone::new(0, 0, region(20, 0, 127)).expect("wide zone"),
            SoundFontPresetZone::new(0, 0, region(10, 60, 60)).expect("narrow zone"),
            SoundFontPresetZone::new(1, 0, region(30, 60, 60)).expect("other bank"),
        ];
        let selected = select_preset_zone(&zones, 0, 0, 60, 100).expect("matching zone");
        assert_eq!(selected.region.sample_id, 10);
        assert_eq!(selected.region.start_frame, 0);
        assert!(select_preset_zone(&zones, 1, 0, 60, 100).is_some());
        assert!(select_preset_zone(&zones, 2, 0, 60, 100).is_none());
    }

    #[test]
    fn sample_schedule_contains_tuning_gain_and_envelope() {
        let action = schedule_sample_note_on(7, event("n", 127), &region(3, 0, 127), 1.0)
            .expect("sample action");
        assert!(matches!(action, SampleAction::Start {
            voice_id: 7,
            sample_id: 3,
            parameters: SampleVoiceParameters { gain, playback_rate_ratio, .. },
            ..
        } if (gain - 1.0).abs() < f32::EPSILON && (playback_rate_ratio - 1.0).abs() < f32::EPSILON));
    }

    #[test]
    fn preset_note_plan_selects_bank_program_and_key_velocity_zone() {
        let zones = vec![
            SoundFontPresetZone::new(2, 10, region(1, 0, 127)).expect("zone"),
            SoundFontPresetZone::new(2, 10, region(2, 60, 60)).expect("narrow zone"),
        ];
        let action = schedule_preset_note_on(9, event("preset", 100), &zones, 2, 10, 1.0)
            .expect("preset plan");
        assert!(matches!(action, SampleAction::Start { sample_id: 2, .. }));
    }

    #[test]
    fn layered_preset_selection_and_schedule_are_stable() {
        let zones = vec![
            SoundFontPresetZone::new(2, 10, region(20, 0, 127)).expect("wide layer"),
            SoundFontPresetZone::new(2, 10, region(10, 60, 60)).expect("narrow layer"),
        ];
        let selected = select_preset_zones(&zones, 2, 10, 60, 100);
        assert_eq!(
            selected
                .iter()
                .map(|zone| zone.region.sample_id)
                .collect::<Vec<_>>(),
            vec![10, 20]
        );
        let actions = schedule_preset_note_ons(9, event("layered", 100), &zones, 2, 10, 1.0)
            .expect("layered plan");
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            actions[0],
            SampleAction::Start {
                voice_id: 9,
                sample_id: 10,
                ..
            }
        ));
        assert!(matches!(
            actions[1],
            SampleAction::Start {
                voice_id: 10,
                sample_id: 20,
                ..
            }
        ));
    }

    #[test]
    fn materialization_inherits_preset_and_instrument_global_generators() {
        let key_range = i16::from_le_bytes([50, 70]);
        let mut tables = SfTables {
            presets: vec![SfPresetHeader {
                bank: 0,
                program: 0,
                bag_index: 0,
            }],
            preset_bags: vec![SfBag { generator_index: 0 }, SfBag { generator_index: 1 }],
            preset_generators: vec![
                SfGenerator {
                    operator: 43,
                    amount: key_range,
                },
                SfGenerator {
                    operator: 41,
                    amount: 0,
                },
            ],
            instruments: vec![SfInstrumentHeader { bag_index: 0 }],
            instrument_bags: vec![SfBag { generator_index: 0 }, SfBag { generator_index: 1 }],
            instrument_generators: vec![
                SfGenerator {
                    operator: 52,
                    amount: 12,
                },
                SfGenerator {
                    operator: 53,
                    amount: 0,
                },
            ],
            samples: vec![SfSampleHeader {
                start: 0,
                end: 1_000,
                start_loop: 10,
                end_loop: 100,
                sample_rate: 44_100,
                root_key: 60,
                sample_link: 0,
                sample_type: 1,
            }],
        };
        let (zones, diagnostics) =
            materialize_tables(&tables, SoundFontFormat::Sf2).expect("tables materialize");
        assert!(diagnostics.is_empty());
        assert_eq!(zones.len(), 1);
        assert_eq!(zones[0].region.key_min, 50);
        assert_eq!(zones[0].region.key_max, 70);
        assert_eq!(zones[0].region.fine_tune_cents, 12);
        tables.samples[0].sample_type = 8;
        let (zones, diagnostics) =
            materialize_tables(&tables, SoundFontFormat::Sf2).expect("tables materialize");
        assert!(zones.is_empty());
        assert!(matches!(
            diagnostics.as_slice(),
            [SoundFontZoneDiagnostic::UnsupportedSampleTypeAt {
                sample_id: 0,
                sample_type: 8,
                ..
            }]
        ));
    }

    #[test]
    fn malformed_generator_tables_report_precise_nonfatal_diagnostics() {
        fn tables() -> SfTables {
            SfTables {
                presets: vec![SfPresetHeader {
                    bank: 0,
                    program: 3,
                    bag_index: 0,
                }],
                preset_bags: vec![SfBag { generator_index: 0 }],
                preset_generators: vec![SfGenerator {
                    operator: 41,
                    amount: 0,
                }],
                instruments: vec![SfInstrumentHeader { bag_index: 0 }],
                instrument_bags: vec![SfBag { generator_index: 0 }],
                instrument_generators: vec![SfGenerator {
                    operator: 53,
                    amount: 0,
                }],
                samples: vec![SfSampleHeader {
                    start: 0,
                    end: 1_000,
                    start_loop: 10,
                    end_loop: 100,
                    sample_rate: 44_100,
                    root_key: 60,
                    sample_link: 0,
                    sample_type: 1,
                }],
            }
        }

        fn diagnosed(mut change: impl FnMut(&mut SfTables)) -> SoundFontZoneDiagnostic {
            let mut source = tables();
            change(&mut source);
            let (zones, diagnostics) =
                materialize_tables(&source, SoundFontFormat::Sf2).expect("malformed tables");
            assert!(zones.is_empty());
            let [diagnostic] = diagnostics.as_slice() else {
                panic!("expected exactly one diagnostic, got {diagnostics:?}");
            };
            diagnostic.clone()
        }

        assert!(matches!(
            diagnosed(|t| t.presets[0].bag_index = 1),
            SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "preset bag range"
        ));
        assert!(matches!(
            diagnosed(|t| t.preset_bags[0].generator_index = 2),
            SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "preset generator range"
        ));
        assert!(matches!(
            diagnosed(|t| t.preset_generators[0].amount = 9),
            SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "instrument index"
        ));
        assert!(matches!(
            diagnosed(|t| t.instruments[0].bag_index = 1),
            SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "instrument bag range"
        ));
        assert!(matches!(
            diagnosed(|t| t.instrument_bags[0].generator_index = 2),
            SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "instrument generator range"
        ));
        assert!(matches!(
            diagnosed(|t| t.instrument_generators[0].amount = 9),
            SoundFontZoneDiagnostic::MissingSampleAt { sample_id: 9, .. }
        ));
        assert!(matches!(
            diagnosed(|t| t.instrument_generators.push(SfGenerator {
                operator: 60,
                amount: 0
            })),
            SoundFontZoneDiagnostic::UnsupportedGeneratorAt { .. }
        ));
        assert!(matches!(
            diagnosed(|t| t.samples[0].end = 0),
            SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "sample frame range"
        ));
    }

    #[test]
    fn provider_diagnostics_have_stable_snapshot_order_across_legacy_and_located_forms() {
        let location = SoundFontZoneLocation {
            bank: 0,
            program: 3,
            preset_index: 0,
            preset_bag_index: Some(1),
            instrument_index: Some(0),
            instrument_bag_index: Some(1),
            generator_index: None,
        };
        let diagnostics = vec![
            SoundFontZoneDiagnostic::InvalidSampleLinkAt {
                location,
                sample_id: 1,
                linked_sample_id: 2,
                reason: "broken link".into(),
            },
            SoundFontZoneDiagnostic::UnsupportedSampleTypeAt {
                location,
                sample_id: 1,
                sample_type: 8,
            },
            SoundFontZoneDiagnostic::InvalidZoneAt {
                location,
                reason: "bad range".into(),
            },
            SoundFontZoneDiagnostic::UnsupportedGeneratorAt {
                location,
                generator: "unknown".into(),
            },
            SoundFontZoneDiagnostic::MissingSampleAt {
                location,
                sample_id: 1,
            },
            SoundFontZoneDiagnostic::InvalidZone {
                bank: 0,
                program: 3,
                reason: "legacy zone".into(),
            },
            SoundFontZoneDiagnostic::UnsupportedGenerator {
                bank: 0,
                program: 3,
                generator: "legacy generator".into(),
            },
            SoundFontZoneDiagnostic::MissingSample {
                bank: 0,
                program: 3,
                sample_id: 1,
            },
        ];
        let asset = SoundFontAsset {
            format: SoundFontFormat::Sf2,
            checksum: 42,
            provider_version: "test".into(),
            presets: vec![SoundFontPreset {
                bank: 0,
                program: 3,
                name: "Piano".into(),
            }],
        };
        let loaded = asset
            .materialize_zones([], diagnostics)
            .expect("diagnostics accepted");
        let snapshot = loaded.snapshot_for_preset(0, 3).expect("preset snapshot");
        assert!(matches!(
            snapshot.diagnostics[0],
            SoundFontZoneDiagnostic::MissingSample { .. }
        ));
        assert!(matches!(
            snapshot.diagnostics[1],
            SoundFontZoneDiagnostic::UnsupportedGenerator { .. }
        ));
        assert!(matches!(
            snapshot.diagnostics[2],
            SoundFontZoneDiagnostic::InvalidZone { .. }
        ));
        assert!(matches!(
            snapshot.diagnostics[3],
            SoundFontZoneDiagnostic::MissingSampleAt { .. }
        ));
        assert!(matches!(
            snapshot.diagnostics[4],
            SoundFontZoneDiagnostic::UnsupportedGeneratorAt { .. }
        ));
        assert!(matches!(
            snapshot.diagnostics[5],
            SoundFontZoneDiagnostic::InvalidZoneAt { .. }
        ));
        assert!(matches!(
            snapshot.diagnostics[6],
            SoundFontZoneDiagnostic::UnsupportedSampleTypeAt { .. }
        ));
        assert!(matches!(
            snapshot.diagnostics[7],
            SoundFontZoneDiagnostic::InvalidSampleLinkAt { .. }
        ));
    }

    #[test]
    fn sample_channel_layout_resolves_mono_linked_stereo_and_sf3_single_payloads() {
        let header = |sample_type, sample_link, start| SfSampleHeader {
            start,
            end: start + 1_000,
            start_loop: start + 10,
            end_loop: start + 100,
            sample_rate: 44_100,
            root_key: 60,
            sample_link,
            sample_type,
        };
        let samples = [header(4, 1, 100), header(2, 0, 8_000)];
        assert_eq!(
            sample_channel_layout(&samples, 0, SoundFontFormat::Sf2),
            Ok(SampleChannelLayout::LinkedStereo {
                channel: StereoChannel::Left,
                linked_sample_id: 1,
            })
        );
        assert_eq!(
            sample_channel_layout(&samples, 1, SoundFontFormat::Sf2),
            Ok(SampleChannelLayout::LinkedStereo {
                channel: StereoChannel::Right,
                linked_sample_id: 0,
            })
        );
        assert_eq!(
            sample_channel_layout(&[header(0x14, 0, 100)], 0, SoundFontFormat::Sf3),
            Ok(SampleChannelLayout::Mono)
        );
    }

    #[test]
    fn malformed_sample_layouts_return_typed_errors() {
        let header = |sample_type, sample_link| SfSampleHeader {
            start: 100,
            end: 1_100,
            start_loop: 110,
            end_loop: 200,
            sample_rate: 44_100,
            root_key: 60,
            sample_link,
            sample_type,
        };
        assert_eq!(
            sample_channel_layout(&[header(2, 9)], 0, SoundFontFormat::Sf2),
            Err(SampleLayoutError::InvalidLink {
                linked_sample_id: 9,
                reason: "linked sample index",
            })
        );
        assert_eq!(
            sample_channel_layout(&[header(8, 0)], 0, SoundFontFormat::Sf2),
            Err(SampleLayoutError::UnsupportedType { sample_type: 8 })
        );
    }

    #[test]
    fn resolved_zone_metadata_is_owned_and_round_trips_to_region() {
        let zone = SoundFontPresetZone::with_channel_layout(
            2,
            10,
            region(7, 48, 72),
            SampleChannelLayout::LinkedStereo {
                channel: StereoChannel::Left,
                linked_sample_id: 8,
            },
        )
        .expect("zone");
        let metadata = zone.resolved_metadata();
        assert_eq!(metadata.bank, 2);
        assert_eq!(metadata.program, 10);
        assert_eq!(metadata.sample_id, 7);
        assert_eq!(metadata.key_min, 48);
        assert_eq!(metadata.key_max, 72);
        assert_eq!(metadata.decode_channels, 1);
        assert_eq!(
            metadata.channel_layout,
            SampleChannelLayout::LinkedStereo {
                channel: StereoChannel::Left,
                linked_sample_id: 8,
            }
        );
        assert_eq!(
            metadata.loop_points,
            Some(SampleLoop {
                start_frame: 10,
                end_frame: 100
            })
        );
        assert_eq!(
            metadata.sample_region().expect("validated region"),
            zone.region
        );
    }

    #[test]
    fn resolved_zone_metadata_uses_the_same_deterministic_selection() {
        let zones = vec![
            SoundFontPresetZone::new(2, 10, region(20, 0, 127)).expect("wide zone"),
            SoundFontPresetZone::new(2, 10, region(10, 60, 60)).expect("narrow zone"),
        ];
        let metadata =
            resolve_preset_zone_metadata(&zones, 2, 10, 60, 100).expect("resolved metadata");
        assert_eq!(metadata.sample_id, 10);
        assert_eq!(
            metadata
                .sample_region()
                .expect("validated region")
                .sample_id,
            10
        );
        assert_eq!(
            resolve_preset_zone_metadata(&zones, 3, 10, 60, 100),
            Err(Error::InvalidSample)
        );
    }

    #[test]
    fn decoded_sample_and_cache_are_bounded() {
        assert_eq!(
            DecodedSample::new(44_100, 2, vec![]),
            Err(Error::InvalidSample)
        );
        let mut cache = SampleCache::new(2).expect("cache");
        cache.touch(1);
        cache.touch(2);
        cache.touch(3);
        assert!(!cache.contains(1));
        assert!(cache.contains(2));
        assert_eq!(cache.len(), 2);
        // Touching a cached id moves it to the back instead of evicting another.
        cache.touch(2);
        cache.touch(4);
        assert!(cache.contains(2) && cache.contains(4) && !cache.contains(3));
        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(SampleCache::new(0).unwrap_err(), Error::InvalidConfig);
    }

    #[test]
    fn provider_capabilities_reject_unsupported_paths_explicitly() {
        let pcm = region(1, 0, 127);
        assert_eq!(
            validate_provider_capabilities(&pcm, ProviderCapabilities::metadata_only()),
            Err(Error::UnsupportedCompression(SampleCompression::Pcm16))
        );

        let capabilities = ProviderCapabilities {
            sf2_pcm16: true,
            sf3_vorbis: false,
            synthesis: false,
        };
        assert_eq!(
            validate_provider_capabilities(&pcm, capabilities),
            Err(Error::UnsupportedProviderCapability("synthesis"))
        );

        let mut vorbis = pcm;
        vorbis.compression = SampleCompression::Vorbis;
        assert_eq!(
            validate_provider_capabilities(
                &vorbis,
                ProviderCapabilities {
                    sf2_pcm16: true,
                    sf3_vorbis: false,
                    synthesis: true,
                }
            ),
            Err(Error::UnsupportedCompression(SampleCompression::Vorbis))
        );
    }

    #[test]
    fn malformed_zone_data_is_rejected_with_a_typed_diagnostic() {
        let mut invalid = region(1, 60, 59);
        assert_eq!(
            validate_sample_region(&invalid),
            Err(Error::InvalidZone("key range"))
        );
        invalid = region(1, 0, 127);
        invalid.loop_points = Some(SampleLoop {
            start_frame: 20,
            end_frame: 10,
        });
        assert_eq!(
            validate_sample_region(&invalid),
            Err(Error::InvalidZone("loop points"))
        );
        assert!(validate_generator_name("keyRange").is_ok());
        assert_eq!(
            validate_generator_name("unsupportedFilterCutoff"),
            Err(Error::UnsupportedGenerator(
                "unsupportedFilterCutoff".to_string()
            ))
        );
    }

    #[test]
    fn decodes_sf2_pcm_and_renders_a_deterministic_note() {
        let mut sf2 = b"RIFFxxxxsfbk".to_vec();
        sf2.extend(b"LIST".as_slice());
        sf2.extend(20u32.to_le_bytes());
        sf2.extend(b"sdta".as_slice());
        sf2.extend(b"smpl".as_slice());
        sf2.extend(8u32.to_le_bytes());
        for value in [1000i16, -1000, 2000, -2000] {
            sf2.extend(value.to_le_bytes());
        }
        let sample = decode_sf2_pcm16(&sf2, 1, 3, 2, 1).expect("PCM16 sample");
        assert_eq!(sample.pcm_i16, vec![-1000, 2000]);
        let mut playback_region = region(1, 0, 127);
        playback_region.attack_secs = 0.0;
        playback_region.sustain_level = 1.0;
        let action = schedule_sample_note_on(1, event("render", 127), &playback_region, 1.0)
            .expect("sample action");
        let rendered = render_sample_action(&sample, &action, 2).expect("rendered sample");
        assert_eq!(rendered, vec![-1000, 2000]);
    }

    #[test]
    fn sample_resampling_interpolates_and_unlooped_tail_falls_silent() {
        let sample = DecodedSample {
            sample_rate: 1,
            channels: 1,
            pcm_i16: vec![1000, 3000],
        };
        let mut note = event("resample", 127);
        note.duration_secs = 3.0;
        let action = SampleAction::Start {
            voice_id: 1,
            sample_id: 1,
            event: Box::new(note),
            parameters: SampleVoiceParameters {
                playback_rate_ratio: 1.0,
                gain: 1.0,
                loop_points: None,
                attack_secs: 0.0,
                decay_secs: 0.0,
                sustain_level: 1.0,
                release_secs: 0.0,
            },
        };
        assert_eq!(
            render_sample_action(&sample, &action, 2).unwrap(),
            vec![1000, 2000, 3000, 1500, 0, 0]
        );
    }

    #[test]
    fn sample_resampling_interpolates_across_loop_boundary() {
        let sample = DecodedSample {
            sample_rate: 1,
            channels: 1,
            pcm_i16: vec![1000, 3000],
        };
        let mut note = event("loop", 127);
        note.duration_secs = 1.5;
        let action = SampleAction::Start {
            voice_id: 1,
            sample_id: 1,
            event: Box::new(note),
            parameters: SampleVoiceParameters {
                playback_rate_ratio: 1.0,
                gain: 1.0,
                loop_points: Some(SampleLoop {
                    start_frame: 0,
                    end_frame: 2,
                }),
                attack_secs: 0.0,
                decay_secs: 0.0,
                sustain_level: 1.0,
                release_secs: 0.0,
            },
        };
        assert_eq!(
            render_sample_action(&sample, &action, 4).unwrap(),
            vec![1000, 1500, 2000, 2500, 3000, 2500]
        );
    }

    #[test]
    fn region_decode_normalizes_nonzero_source_loops_before_rendering() {
        let mut sf2 = b"RIFFxxxxsfbk".to_vec();
        sf2.extend(b"LIST".as_slice());
        sf2.extend(24u32.to_le_bytes());
        sf2.extend(b"sdta");
        sf2.extend(b"smpl");
        sf2.extend(12u32.to_le_bytes());
        for value in [10i16, 20, 30, 40, 50, 60] {
            sf2.extend(value.to_le_bytes());
        }
        let mut playback_region = region(7, 0, 127);
        playback_region.start_frame = 2;
        playback_region.end_frame = 6;
        playback_region.loop_points = Some(SampleLoop {
            start_frame: 3,
            end_frame: 5,
        });
        playback_region.sample_rate = 2;
        playback_region.attack_secs = 0.0;
        playback_region.sustain_level = 1.0;

        let decoded =
            decode_sample_region(&sf2, playback_region.clone(), 1).expect("region decode");
        assert_eq!(decoded.sample.pcm_i16, vec![30, 40, 50, 60]);
        assert_eq!(
            decoded.loop_points,
            Some(SampleLoop {
                start_frame: 1,
                end_frame: 3,
            })
        );

        let mut scheduled = event("nonzero-region", 127);
        scheduled.duration_secs = 3.0;
        let action =
            schedule_sample_note_on(1, scheduled, &playback_region, 1.0).expect("sample action");
        let rendered = render_sample_region_action(&decoded, &action, 2).expect("region render");
        assert_eq!(rendered, vec![30, 40, 50, 40, 50, 40]);
    }

    #[test]
    fn region_loop_must_be_inside_the_asset_frame_range() {
        let mut invalid = region(1, 0, 127);
        invalid.start_frame = 10;
        invalid.end_frame = 20;
        invalid.loop_points = Some(SampleLoop {
            start_frame: 9,
            end_frame: 15,
        });
        assert_eq!(
            validate_sample_region(&invalid),
            Err(Error::InvalidZone("loop points"))
        );
    }

    #[cfg(feature = "sf3-vorbis")]
    #[test]
    fn sf3_region_decode_uses_the_same_buffer_relative_contract() {
        let data = include_bytes!("../../../tests/fixtures/synthetic.sf3");
        let full = decode_sf3_vorbis(data, 8_000, 2).expect("SF3 fixture");
        assert!(full.frame_count() >= 3, "fixture must have three frames");
        let mut playback_region = region(8, 0, 127);
        playback_region.start_frame = 1;
        playback_region.end_frame = 3;
        playback_region.sample_rate = 8_000;
        playback_region.compression = SampleCompression::Vorbis;
        playback_region.loop_points = Some(SampleLoop {
            start_frame: 2,
            end_frame: 3,
        });

        let decoded = decode_sample_region(data, playback_region, 2).expect("SF3 region decode");
        assert_eq!(decoded.sample.frame_count(), 2);
        assert_eq!(
            decoded.loop_points,
            Some(SampleLoop {
                start_frame: 1,
                end_frame: 2,
            })
        );
    }

    #[test]
    fn decodes_real_cc0_sf2_and_renders_non_silent_audio() {
        let data = include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2");
        let sample = decode_sf2_pcm16(data, 0, 1024, 44_100, 1).expect("CC0 SF2 fixture");
        assert_eq!(sample.sample_rate, 44_100);
        assert_eq!(sample.channels, 1);
        assert!(sample.pcm_i16.iter().any(|value| *value != 0));

        let mut playback_region = region(42, 0, 127);
        playback_region.attack_secs = 0.0;
        playback_region.sustain_level = 1.0;
        let action = schedule_sample_note_on(42, event("cc0-sf2", 127), &playback_region, 1.0)
            .expect("SF2 sample action");
        let rendered = render_sample_action(&sample, &action, 44_100).expect("SF2 render");
        assert!(!rendered.is_empty());
        assert!(rendered.iter().any(|value| *value != 0));
    }

    #[cfg(feature = "sf3-vorbis")]
    #[test]
    fn decodes_permitted_synthetic_sf3_vorbis_fixture() {
        assert_eq!(
            sf3_ogg_channels(include_bytes!("../../../tests/fixtures/synthetic.sf3"), 0),
            Some(2)
        );
        let sample = decode_sf3_vorbis(
            include_bytes!("../../../tests/fixtures/synthetic.sf3"),
            8000,
            2,
        )
        .expect("SF3 Vorbis fixture");
        assert_eq!(sample.sample_rate, 8000);
        assert_eq!(sample.channels, 2);
        assert!(!sample.pcm_i16.is_empty());
        assert!(sample.pcm_i16.iter().any(|value| *value != 0));
    }

    #[cfg(feature = "sf3-vorbis")]
    #[test]
    fn decodes_real_mit_sf3_vorbis_and_renders_non_silent_audio() {
        let data = include_bytes!("../../../tests/fixtures/FluidR3Mono_GM.sf3");
        let sample = decode_sf3_vorbis(data, 11_025, 1).expect("MIT SF3 fixture");
        assert_eq!(sample.sample_rate, 11_025);
        assert_eq!(sample.channels, 1);
        assert!(sample.pcm_i16.iter().any(|value| *value != 0));

        let mut playback_region = region(43, 0, 127);
        playback_region.attack_secs = 0.0;
        playback_region.sustain_level = 1.0;
        let action = schedule_sample_note_on(43, event("mit-sf3", 127), &playback_region, 1.0)
            .expect("SF3 sample action");
        let rendered = render_sample_action(&sample, &action, 11_025).expect("SF3 render");
        assert!(!rendered.is_empty());
        assert!(rendered.iter().any(|value| *value != 0));
    }
    fn sf(ogg: bool) -> Vec<u8> {
        let mut p = vec![0u8; 38 * 2];
        p[..6].copy_from_slice(b"Piano\0");
        p[20..22].copy_from_slice(&0u16.to_le_bytes());
        p[22..24].copy_from_slice(&0u16.to_le_bytes());
        p[38..42].copy_from_slice(b"EOP\0");
        let mut ph = b"phdr".to_vec();
        ph.extend((p.len() as u32).to_le_bytes());
        ph.extend(p);
        let mut list = b"LIST".to_vec();
        list.extend(((ph.len() + 4) as u32).to_le_bytes());
        list.extend(b"pdta");
        list.extend(ph);
        let mut out = b"RIFFxxxxsfbk".to_vec();
        out.extend(list);
        if ogg {
            out.extend(b"data");
            out.extend(4u32.to_le_bytes());
            out.extend(b"OggS");
        }
        out
    }
    #[test]
    fn loads_sf2_and_preset() {
        let asset = load(&sf(false), "test").expect("fixture");
        assert_eq!(asset.format, SoundFontFormat::Sf2);
        assert_eq!(asset.preset(0, 0).expect("preset").name, "Piano");
    }
    #[test]
    fn loads_sf3_marker() {
        assert_eq!(
            load(&sf(true), "test").expect("fixture").format,
            SoundFontFormat::Sf3
        );
    }

    #[test]
    fn materialized_asset_returns_deterministic_bounded_preset_snapshot() {
        let asset = load(&sf(false), "provider-1").expect("fixture");
        let wide = SoundFontPresetZone::new(0, 0, region(20, 0, 127)).expect("wide zone");
        let narrow = SoundFontPresetZone::new(0, 0, region(10, 60, 60)).expect("narrow zone");
        let materialized = asset
            .materialize_zones(
                [wide, narrow],
                [SoundFontZoneDiagnostic::MissingSample {
                    bank: 0,
                    program: 0,
                    sample_id: 99,
                }],
            )
            .expect("materialized asset");

        let snapshot = materialized.snapshot_for_preset(0, 0).expect("snapshot");
        assert_eq!(snapshot.format, SoundFontFormat::Sf2);
        assert_eq!(snapshot.provider_version, "provider-1");
        assert_eq!(snapshot.zones.len(), 2);
        assert_eq!(snapshot.zones[0].sample_id, 10);
        assert_eq!(snapshot.zones[1].sample_id, 20);
        assert_eq!(snapshot.diagnostics.len(), 1);
        assert!(matches!(
            snapshot.diagnostics[0],
            SoundFontZoneDiagnostic::MissingSample { sample_id: 99, .. }
        ));
    }

    #[test]
    fn materialized_asset_rejects_unbounded_zone_input() {
        let asset = load(&sf(false), "test").expect("fixture");
        let zones = std::iter::repeat_with(|| {
            SoundFontPresetZone::new(0, 0, region(1, 0, 127)).expect("zone")
        })
        .take(MAX_MATERIALIZED_ZONES + 1);
        assert_eq!(
            asset.materialize_zones(zones, []),
            Err(Error::TooManyZones(MAX_MATERIALIZED_ZONES + 1))
        );
    }

    #[test]
    fn materialized_sf3_snapshot_preserves_provider_format_and_diagnostics() {
        let asset = load(&sf(true), "sf3-provider").expect("fixture");
        let mut sf3_region = region(44, 0, 127);
        sf3_region.compression = SampleCompression::Vorbis;
        let zone = SoundFontPresetZone::new(0, 0, sf3_region).expect("SF3 zone");
        let materialized = asset
            .materialize_zones(
                [zone],
                [SoundFontZoneDiagnostic::UnsupportedGenerator {
                    bank: 0,
                    program: 0,
                    generator: "exclusiveClass".into(),
                }],
            )
            .expect("SF3 materialized asset");
        let snapshot = materialized.snapshot_for_preset(0, 0).expect("snapshot");
        assert_eq!(snapshot.format, SoundFontFormat::Sf3);
        assert_eq!(snapshot.provider_version, "sf3-provider");
        assert_eq!(snapshot.zones[0].compression, SampleCompression::Vorbis);
        assert!(matches!(
            snapshot.diagnostics[0],
            SoundFontZoneDiagnostic::UnsupportedGenerator { ref generator, .. }
                if generator == "exclusiveClass"
        ));
    }

    #[test]
    fn load_materialized_reads_real_sf2_generator_tables() {
        let materialized = load_materialized(
            include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2"),
            "fixture-provider",
        )
        .expect("real SF2 materialization");
        assert_eq!(materialized.asset.format, SoundFontFormat::Sf2);
        assert!(!materialized.zones().is_empty());
        let preset = materialized.zones().first().expect("materialized zone");
        let snapshot = materialized
            .snapshot_for_preset(preset.bank, preset.program)
            .expect("preset snapshot");
        assert!(!snapshot.zones.is_empty());
        assert_eq!(snapshot.zones[0].compression, SampleCompression::Pcm16);
    }

    #[test]
    fn load_materialized_reads_real_sf3_generator_tables() {
        let data = include_bytes!("../../../tests/fixtures/FluidR3Mono_GM.sf3");
        let materialized =
            load_materialized(data, "fixture-sf3-provider").expect("real SF3 materialization");
        assert_eq!(materialized.asset.format, SoundFontFormat::Sf3);
        assert!(!materialized.zones().is_empty());
        assert!(
            materialized
                .zones()
                .iter()
                .all(|zone| zone.region.compression == SampleCompression::Vorbis)
        );
        let zone = materialized.zones().first().expect("materialized zone");
        let snapshot = materialized
            .snapshot_for_preset(zone.bank, zone.program)
            .expect("snapshot");
        let metadata = snapshot.zones.first().expect("materialized zone");
        assert!(
            metadata.sample_id > 0,
            "fixture must exercise a non-first Ogg stream"
        );
        assert_eq!(metadata.start_frame, 0);
        #[cfg(feature = "sf3-vorbis")]
        let decoded = metadata
            .decode_sample_region(data)
            .expect("materialized SF3 decode");
        #[cfg(feature = "sf3-vorbis")]
        assert_eq!(decoded.sample.channels, metadata.decode_channels);
        #[cfg(feature = "sf3-vorbis")]
        assert!(!decoded.sample.pcm_i16.is_empty());
        #[cfg(not(feature = "sf3-vorbis"))]
        assert_eq!(
            metadata.decode_sample_region(data),
            Err(Error::UnsupportedCompression(SampleCompression::Vorbis))
        );
    }

    fn padded_upright_piano(total_at_least: usize) -> Vec<u8> {
        let mut data =
            include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2").to_vec();
        let pad = total_at_least.saturating_sub(data.len() + 8) + 1;
        let pad = pad + (pad & 1);
        data.extend(b"JUNK");
        data.extend((pad as u32).to_le_bytes());
        data.resize(data.len() + pad, 0);
        let riff_len = (data.len() - 8) as u32;
        data[4..8].copy_from_slice(&riff_len.to_le_bytes());
        data
    }

    #[test]
    fn host_limit_admits_assets_above_the_default_limit() {
        let data = padded_upright_piano(MAX_ASSET_BYTES + 1);
        assert!(data.len() > MAX_ASSET_BYTES);
        assert_eq!(load(&data, "p"), Err(Error::TooLarge(data.len())));
        assert!(matches!(
            load_materialized(&data, "p"),
            Err(Error::TooLarge(n)) if n == data.len()
        ));
        let limit = 128 * 1024 * 1024;
        let asset = load_with_limit(&data, "p", limit).expect("host limit");
        assert_eq!(asset.format, SoundFontFormat::Sf2);
        let materialized =
            load_materialized_with_limit(&data, "p", limit).expect("host limit materialized");
        assert!(!materialized.zones().is_empty());
    }

    #[test]
    fn host_limit_is_enforced_and_clamped_to_the_hard_cap() {
        let small = include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2");
        assert_eq!(
            load_with_limit(small, "p", small.len() - 1),
            Err(Error::TooLarge(small.len()))
        );
        assert!(matches!(
            load_materialized_with_limit(small, "p", small.len() - 1),
            Err(Error::TooLarge(_))
        ));
        assert!(load_with_limit(small, "p", usize::MAX).is_ok());
        // The hard cap applies even when the host asks for more.
        assert_eq!(effective_asset_limit(usize::MAX), MAX_ASSET_BYTES_HARD_CAP);
        assert_eq!(
            effective_asset_limit(MAX_ASSET_BYTES_HARD_CAP + 1),
            MAX_ASSET_BYTES_HARD_CAP
        );
        assert_eq!(effective_asset_limit(MAX_ASSET_BYTES), MAX_ASSET_BYTES);
    }

    #[test]
    fn malformed_generator_table_reports_source_location() {
        let mut data =
            include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2").to_vec();
        let pbag_offset = data
            .windows(4)
            .position(|chunk| chunk == b"pbag")
            .expect("pbag chunk")
            + 8;
        data[pbag_offset..pbag_offset + 2].copy_from_slice(&u16::MAX.to_le_bytes());
        let materialized = load_materialized(&data, "malformed-fixture").expect("diagnostics");
        let located = materialized
            .diagnostics()
            .iter()
            .find_map(|diagnostic| match diagnostic {
                SoundFontZoneDiagnostic::InvalidZoneAt { location, reason }
                    if reason == "preset generator range" =>
                {
                    Some(*location)
                }
                _ => None,
            })
            .expect("located malformed-zone diagnostic");
        assert_eq!(located.preset_index, 0);
        assert!(located.preset_bag_index.is_some());
        assert_eq!(located.bank, 0);
        assert_eq!(located.program, 0);
    }

    #[test]
    fn lifecycle_preserves_velocity_and_sustain() {
        let mut b = PlaybackBoundary::new(PlaybackConfig {
            max_polyphony: 1,
            ..Default::default()
        })
        .expect("config");
        let actions = b.note_on(event("n", 100)).expect("note");
        assert!(
            actions.iter().any(
                |action| matches!(action, Action::NoteOn { event, .. } if event.velocity == 100)
            )
        );
        assert!(b.set_sustain(true, 0.1).expect("sustain").is_empty());
        assert!(b.note_off(Some("n"), 0.2).expect("off").is_empty());
        assert_eq!(b.set_sustain(false, 0.3).expect("release").len(), 1);
        // A note-on past the polyphony limit steals the oldest voice; without sustain a
        // note-off releases its voice at once.
        b.note_on(event("a", 90)).expect("note");
        let stolen = b.note_on(event("b", 90)).expect("note");
        assert!(matches!(stolen[0], Action::VoiceStolen { .. }));
        let off = b.note_off(Some("b"), 0.25).expect("off");
        assert!(matches!(off[..], [Action::NoteOff { release_secs, .. }] if release_secs == 0.25));
        assert_eq!(b.active_voice_count(), 0);
        b.cleanup();
        assert_eq!(b.active_voice_count(), 0);
    }

    #[test]
    fn the_sample_cache_stays_within_its_limit_and_events_are_validated() {
        let mut b = PlaybackBoundary::new(PlaybackConfig {
            max_cached_samples: 2,
            ..Default::default()
        })
        .expect("config");
        for sample in [1, 2, 2, 3] {
            b.cache_sample(sample);
        }
        // Caching a sample again does not count twice, and the cache never exceeds its limit.
        assert_eq!(b.cached_sample_count(), 2);
        b.cache_sample(1);
        assert_eq!(b.cached_sample_count(), 2);
        b.cleanup();
        assert_eq!(b.cached_sample_count(), 0);
        assert!(
            PlaybackBoundary::new(PlaybackConfig {
                max_cached_samples: 0,
                ..Default::default()
            })
            .is_err()
        );
        let mut b = PlaybackBoundary::new(PlaybackConfig::default()).expect("config");
        assert!(b.note_off(Some("n"), f64::NAN).is_err());
        assert!(b.set_sustain(true, -1.0).is_err());
        assert!(b.note_on(event("n", 0)).is_err());
        assert!(b.note_off(Some("missing"), 0.1).expect("off").is_empty());
    }
}
