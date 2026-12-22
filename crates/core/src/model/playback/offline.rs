use super::*;

/// Score material selected for an offline render.  Addresses remain those of the
/// source score even when a view or a range is selected.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum OfflineRenderScope {
    #[default]
    FullScore,
    MeasureRange {
        start: usize,
        end: usize,
    },
    Selection {
        addresses: Vec<NoteAddr>,
    },
}

/// Navigation realization selected by an offline-render request.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum OfflineRenderNavigationPolicy {
    /// Follow the score's authored repeats, jumps and endings.
    #[default]
    Authored,
}

/// One event with integer sample-frame boundaries for an offline renderer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OfflineRenderFrameEvent {
    pub event: PlaybackEvent,
    pub start_frame: u64,
    pub duration_frames: u64,
    pub end_frame: u64,
}

/// A non-note semantic action expressed on the same sample-frame clock as
/// [`OfflineRenderFrameEvent`].  Audio providers can consume these without
/// reverse-engineering notation from a note schedule.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum OfflineRenderSemanticEventKind {
    /// A measure-local instrument routing change. Providers apply this before
    /// attacks at the same frame rather than inferring it from note events.
    InstrumentChange {
        instrument_id: String,
        channel: u8,
        program: u8,
        transpose_semitones: i8,
    },
    Controller {
        channel: u8,
        controller: u8,
        value: u8,
    },
    /// Signed MIDI 14-bit pitch bend retained from the interchange timeline.
    PitchBend {
        channel: u8,
        value: i16,
    },
    /// MIDI program selection at a canonical score tick.
    ProgramChange {
        channel: u8,
        program: u8,
    },
    /// Channel pressure or key pressure at a canonical score tick.
    Aftertouch {
        channel: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<u8>,
        value: u8,
    },
    Tempo {
        bpm: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ramp_to_bpm: Option<u16>,
    },
    Navigation {
        marker: String,
    },
    Pedal {
        down: bool,
    },
    Articulation {
        articulation: Articulation,
    },
    GuitarBend {
        points: Vec<GuitarBendPoint>,
    },
    /// A semantic release boundary.  It intentionally has no synthesis
    /// parameters: providers decide how a release tail is rendered.
    ReleaseTail,
}

/// A source-addressable non-note action in an offline render manifest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OfflineRenderSemanticFrameEvent {
    pub kind: OfflineRenderSemanticEventKind,
    pub frame: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<NoteAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measure: Option<OfflineRenderMeasureAddress>,
}

/// Stable source location for a measure-scoped offline action.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OfflineRenderMeasureAddress {
    pub part: usize,
    pub staff: usize,
    pub measure: usize,
}

/// Machine-readable condition observed while deriving an offline schedule.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum OfflineRenderDiagnosticKind {
    /// A selected canonical note address did not yield a sounding event.
    UnresolvedSelectionAddress,
    /// A valid selection contained no sounding events after scheduling.
    EmptySelection,
}

/// Source-located diagnostic for a provider-neutral offline manifest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OfflineRenderDiagnostic {
    pub kind: OfflineRenderDiagnosticKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<NoteAddr>,
}

/// Encoded audio format requested from a host-side offline renderer.
///
/// The core does not encode audio; this keeps the requested output explicit in the deterministic
/// schedule handed to the native SF2 renderer, Composer, or another host.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub enum OfflineRenderFormat {
    #[default]
    Wav,
    Flac,
    Mp3,
}

/// Host-neutral parameters for an offline render operation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct OfflineRenderRequest {
    /// Requested encoded format. The host reports unsupported formats explicitly.
    #[serde(default)]
    pub format: OfflineRenderFormat,
    /// PCM sample rate used to convert event seconds to exact sample frames.
    #[serde(default = "default_offline_render_sample_rate")]
    pub sample_rate_hz: u32,
    /// Requested interleaved output channel count.
    #[serde(default = "default_offline_render_channels")]
    pub channels: u8,
    /// Stable name/version of the selected host provider, when already chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_identity: Option<String>,
    /// Stable provider asset identifier (for example a host preset or sample set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_identity: Option<String>,
    /// Optional linked view to resolve before event scheduling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_id: Option<String>,
    #[serde(default)]
    pub scope: OfflineRenderScope,
    #[serde(default)]
    pub navigation_policy: OfflineRenderNavigationPolicy,
    /// Extra release tail after the final sounding event, in milliseconds.
    #[serde(default)]
    pub release_tail_millis: u32,
    /// Full reproducible playback policy. When omitted, the legacy function
    /// argument is used and copied into the manifest for migration clarity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback_options: Option<PlaybackOptions>,
}

pub(super) fn default_offline_render_sample_rate() -> u32 {
    48_000
}

pub(super) fn default_offline_render_channels() -> u8 {
    2
}

impl Default for OfflineRenderRequest {
    fn default() -> Self {
        Self {
            format: OfflineRenderFormat::Wav,
            sample_rate_hz: default_offline_render_sample_rate(),
            channels: default_offline_render_channels(),
            provider_identity: None,
            asset_identity: None,
            view_id: None,
            scope: OfflineRenderScope::FullScore,
            navigation_policy: OfflineRenderNavigationPolicy::Authored,
            release_tail_millis: 0,
            playback_options: None,
        }
    }
}

/// Sample-accurate event schedule for a host-side offline render.
///
/// `duration_frames` is derived from the final event's end time and deliberately excludes codec
/// padding. A host owns synthesis, tail policy, file creation, and encoded bytes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct OfflineRenderManifest {
    pub contract_version: u16,
    pub playback_contract_version: u16,
    pub format: OfflineRenderFormat,
    pub sample_rate_hz: u32,
    pub channels: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_id: Option<String>,
    #[serde(default)]
    pub scope: OfflineRenderScope,
    #[serde(default)]
    pub navigation_policy: OfflineRenderNavigationPolicy,
    #[serde(default)]
    pub release_tail_frames: u64,
    /// The exact timing policy that produced this manifest.
    #[serde(default)]
    pub playback_options: PlaybackOptions,
    pub duration_frames: u64,
    pub events: Vec<PlaybackEvent>,
    /// Frame-quantized equivalents of `events`; retained alongside the legacy
    /// seconds schedule so v1 clients can migrate without losing semantics.
    #[serde(default)]
    pub frame_events: Vec<OfflineRenderFrameEvent>,
    /// Pedal, articulation, bend and release semantics on the exact output
    /// sample clock.  Note attacks remain in [`Self::frame_events`].
    #[serde(default)]
    pub semantic_events: Vec<OfflineRenderSemanticFrameEvent>,
    /// Realized pitch motion (bend, slide, glissando, vibrato, scoop/fall, microtone) of the
    /// events in [`Self::events`] that do not sound at a constant integer MIDI pitch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pitch_expressions: Vec<OfflineRenderPitchExpression>,
    #[serde(default)]
    pub diagnostics: Vec<OfflineRenderDiagnostic>,
}

/// The realized pitch motion of one manifest event, from
/// [`realize_pitch_expressions`](crate::realize_pitch_expressions).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OfflineRenderPitchExpression {
    /// Index into [`OfflineRenderManifest::events`] and `frame_events`.
    pub event_index: usize,
    pub expression: crate::PitchExpression,
}

impl OfflineRenderManifest {
    /// Validate a persisted provider-neutral schedule before a host hands it to
    /// a synthesizer. Legacy v1/v2 manifests remain readable; current manifests
    /// additionally require a one-to-one frame schedule for every note event.
    pub fn validate(&self) -> Result<(), crate::Error> {
        if !(1..=OFFLINE_RENDER_CONTRACT_VERSION).contains(&self.contract_version)
            || !(8_000..=384_000).contains(&self.sample_rate_hz)
            || !(1..=8).contains(&self.channels)
            || self.release_tail_frames > self.duration_frames
        {
            return Err(crate::Error::InvalidOfflineRenderRequest);
        }

        if self.contract_version >= 2 && self.frame_events.len() != self.events.len() {
            return Err(crate::Error::InvalidOfflineRenderRequest);
        }
        let mut latest_event_end = 0_u64;
        for (index, frame_event) in self.frame_events.iter().enumerate() {
            let Some(expected_event) = self.events.get(index) else {
                return Err(crate::Error::InvalidOfflineRenderRequest);
            };
            if frame_event.event != *expected_event
                || frame_event
                    .start_frame
                    .checked_add(frame_event.duration_frames)
                    != Some(frame_event.end_frame)
                || frame_event.end_frame > self.duration_frames
            {
                return Err(crate::Error::InvalidOfflineRenderRequest);
            }
            latest_event_end = latest_event_end.max(frame_event.end_frame);
        }
        let latest_semantic_frame = self
            .semantic_events
            .iter()
            .map(|event| event.frame)
            .max()
            .unwrap_or(0);
        if latest_semantic_frame > self.duration_frames
            || self
                .pitch_expressions
                .iter()
                .any(|expression| expression.event_index >= self.events.len())
        {
            return Err(crate::Error::InvalidOfflineRenderRequest);
        }
        if self.contract_version >= 2
            && latest_event_end
                .max(latest_semantic_frame)
                .checked_add(self.release_tail_frames)
                != Some(self.duration_frames)
        {
            return Err(crate::Error::InvalidOfflineRenderRequest);
        }
        Ok(())
    }
}

/// Host-reported result metadata for an [`OfflineRenderManifest`].
///
/// This is a result contract, not proof of audio quality or device-independent equivalence.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub struct OfflineRenderResult {
    pub contract_version: u16,
    pub format: OfflineRenderFormat,
    pub sample_rate_hz: u32,
    pub channels: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_identity: Option<String>,
    pub duration_frames: u64,
    pub output_bytes: u64,
}
