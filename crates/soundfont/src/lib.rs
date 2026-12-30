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
pub use full_sf2::{
    PresetSubstitution, ScheduledSynth, SynthOptions, render_offline_wav_full_sf2,
    render_offline_wav_with_options,
};
#[cfg(feature = "full-sf2")]
mod effects;
#[cfg(feature = "full-sf2")]
mod prepare;
#[cfg(feature = "full-sf2")]
mod reeds;
#[cfg(any(feature = "recorded-reeds", feature = "loadable-reeds"))]
pub use reeds::recorded::load_reed_recordings;
mod sf2;
use sf2::*;
mod decode;
use decode::*;
pub use decode::{
    decode_materialized_sample_region, decode_sample_region, decode_sf2_pcm16, decode_sf3_vorbis,
    decode_sf3_vorbis_sample, render_sample_action, render_sample_region_action,
};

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
    let presets = read_presets(data, max_bytes)?;
    let format = sample_format(data);
    Ok(SoundFontAsset {
        format,
        checksum: fnv1a(data),
        provider_version: provider_version.into(),
        presets,
    })
}

/// SF3 when the data holds an Ogg page anywhere.
pub(crate) fn sample_format(data: &[u8]) -> SoundFontFormat {
    if data.windows(4).any(|w| w == b"OggS") {
        SoundFontFormat::Sf3
    } else {
        SoundFontFormat::Sf2
    }
}

/// The presets of a SoundFont, with every check [`load_with_limit`] makes.
pub(crate) fn read_presets(data: &[u8], max_bytes: usize) -> Result<Vec<SoundFontPreset>, Error> {
    if data.len() > effective_asset_limit(max_bytes) {
        return Err(Error::TooLarge(data.len()));
    }
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"sfbk" {
        return Err(Error::InvalidHeader);
    }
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
    Ok(presets)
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
mod tests;
