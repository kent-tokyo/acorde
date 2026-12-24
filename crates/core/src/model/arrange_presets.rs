//! Versioned, on-demand preset selection over the explicit layered arrangement engine.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

use super::arrange::{
    ACCORDION_CHORD_BASE_MIDI, AccordionBassMode, AccordionInversion, AccordionMelodicVoice,
    AccordionPattern, AccordionSwingPolicy, GuidedArrangeDiagnostic, LayeredAccordionOptions,
    LayeredAccordionResult, PositionedAccordionChord, arrange_with_layers,
};
use super::notation::Clef;
use super::score::{Note, NoteAddr, Score, Staff};

const CONTRACT_VERSION: u16 = 1;
const ENGINE_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "+arrangement-presets.3");
const TWO_STAFF_ENGINE_VERSION: &str = "1.3.14+arrangement-presets.2";
const LEGACY_ENGINE_VERSION: &str = "1.3.4+arrangement-presets.1";
const LEGACY_FINGERPRINT_VERSION: u16 = 1;
const CONTENT_FINGERPRINT_VERSION: u16 = 2;
const CONTENT_FINGERPRINT_PREFIX: &str = "v2:";
const MAX_SHUFFLE_MEASURES: usize = 128;
const MAX_SHUFFLE_CHORDS: usize = 512;
const MAX_SHUFFLE_POOL: usize = 32;
const MAX_SHUFFLE_NOTES: usize = 8192;
const MAX_SHUFFLE_SELECTIONS: usize = 4;
const LAYER_CONTRACT_VERSION: u16 = 1;
const LAYER_ENGINE_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "+arrangement-layers.2");
const TWO_STAFF_LAYER_ENGINE_VERSION: &str = "1.3.14+arrangement-layers.1";
const MAX_LAYER_SHUFFLE_COMBINATIONS: usize = 64;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccordionPresetSelection {
    pub chords: Vec<PositionedAccordionChord>,
    pub alternative_chords: Option<Vec<PositionedAccordionChord>>,
    pub inversion: Option<AccordionInversion>,
    pub bass_mode: AccordionBassMode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccordionPresetConfig {
    pub contract_version: u16,
    pub engine_version: String,
    /// Legacy values are 16 hex digits; `v2:` normalizes regenerated object UUIDs.
    pub input_fingerprint: String,
    pub preset_id: String,
    pub options: LayeredAccordionOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccordionPresetResult {
    pub score: Option<Score>,
    pub resolved_config: Option<AccordionPresetConfig>,
    pub diagnostics: Vec<GuidedArrangeDiagnostic>,
    pub source_notes: Vec<NoteAddr>,
    pub generated_notes: Vec<NoteAddr>,
    pub notated_swing: bool,
    /// The seed is encoded as decimal text so JavaScript does not lose 64-bit precision.
    pub seed: Option<String>,
    pub contract_version: u16,
    pub engine_version: String,
    pub input_fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccordionShuffleOptions {
    pub selection: AccordionPresetSelection,
    /// Additional explicit harmony/inversion choices; Acorde samples compatible combinations.
    #[serde(default)]
    pub alternative_selections: Vec<AccordionPresetSelection>,
    pub allowed_preset_ids: Vec<String>,
    /// Unsigned 64-bit decimal text; identical input and seed select the same eligible ID.
    pub seed: String,
    pub previous_config: Option<AccordionPresetConfig>,
}

/// A resolved composition of the supported layers, independent of any built-in preset ID.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccordionLayerConfig {
    pub contract_version: u16,
    pub engine_version: String,
    pub input_fingerprint: String,
    pub options: LayeredAccordionOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccordionLayerResult {
    pub score: Option<Score>,
    pub resolved_config: Option<AccordionLayerConfig>,
    pub resolved_chords: Vec<PositionedAccordionChord>,
    pub diagnostics: Vec<GuidedArrangeDiagnostic>,
    pub source_notes: Vec<NoteAddr>,
    pub generated_notes: Vec<NoteAddr>,
    pub notated_swing: bool,
    /// The seed is decimal text so JavaScript does not lose 64-bit precision.
    pub seed: Option<String>,
    pub contract_version: u16,
    pub engine_version: String,
    pub input_fingerprint: String,
}

/// A prior result can come from the free layer API or a built-in preset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "config", rename_all = "kebab-case")]
pub enum AccordionPreviousConfig {
    Layers(AccordionLayerConfig),
    Preset(AccordionPresetConfig),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccordionLayerShuffleOptions {
    pub selection: AccordionPresetSelection,
    #[serde(default)]
    pub alternative_selections: Vec<AccordionPresetSelection>,
    /// Include `null` to allow no accompaniment layer.
    pub allowed_accompaniments: Vec<Option<AccordionPattern>>,
    pub allowed_melodic_voices: Vec<AccordionMelodicVoice>,
    pub allowed_swing_policies: Vec<AccordionSwingPolicy>,
    /// Unsigned 64-bit decimal text.
    pub seed: String,
    pub previous_config: Option<AccordionPreviousConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccordionPresetDescription {
    pub id: String,
    pub accompaniment: Option<AccordionPattern>,
    pub melodic_voice: AccordionMelodicVoice,
    pub swing: AccordionSwingPolicy,
    pub requires_free_bass: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccordionPresetCapabilities {
    pub contract_version: u16,
    pub engine_version: String,
    pub source_profile: String,
    pub max_shuffled_measures: usize,
    pub max_shuffled_chords: usize,
    pub max_shuffled_pool: usize,
    pub max_shuffled_source_notes: usize,
    pub max_shuffled_selections: usize,
    pub presets: Vec<AccordionPresetDescription>,
}

const PRESETS: &[(
    &str,
    Option<AccordionPattern>,
    AccordionMelodicVoice,
    AccordionSwingPolicy,
    bool,
)] = &[
    (
        "held-chord",
        Some(AccordionPattern::HeldBassChord),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "bass-pulse",
        Some(AccordionPattern::BassChordPulse),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "alternating-bass",
        Some(AccordionPattern::AlternatingBassChord),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "rising-arpeggio",
        Some(AccordionPattern::RisingArpeggio),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        true,
    ),
    (
        "alberti-bass",
        Some(AccordionPattern::AlbertiBass),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        true,
    ),
    (
        "offbeat-chords",
        Some(AccordionPattern::OffbeatChords),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "swing-pulse",
        Some(AccordionPattern::BassChordPulse),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::NotatedAccompanimentTwoToOne,
        false,
    ),
    (
        "walking-bass",
        Some(AccordionPattern::WalkingBass),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        true,
    ),
    (
        "third-below",
        None,
        AccordionMelodicVoice::ThirdBelow,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "sixth-below",
        None,
        AccordionMelodicVoice::SixthBelow,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "octave-below",
        None,
        AccordionMelodicVoice::OctaveBelow,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "swing-third",
        Some(AccordionPattern::BassChordPulse),
        AccordionMelodicVoice::ThirdBelow,
        AccordionSwingPolicy::NotatedAccompanimentTwoToOne,
        false,
    ),
    (
        "walking-third",
        Some(AccordionPattern::WalkingBass),
        AccordionMelodicVoice::ThirdBelow,
        AccordionSwingPolicy::Straight,
        true,
    ),
    (
        "driving-bass-chord",
        Some(AccordionPattern::DrivingBassChord),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "driving-bass-chord-light",
        Some(AccordionPattern::DrivingBassChordLight),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "fine-bass-chord",
        Some(AccordionPattern::FineBassChord),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "habanera",
        Some(AccordionPattern::Habanera),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "waltz-bass",
        Some(AccordionPattern::WaltzBassChord),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        false,
    ),
    (
        "waltz-alternating-bass",
        Some(AccordionPattern::WaltzAlternatingBassChord),
        AccordionMelodicVoice::Unchanged,
        AccordionSwingPolicy::Straight,
        false,
    ),
];

pub fn accordion_preset_capabilities() -> AccordionPresetCapabilities {
    AccordionPresetCapabilities {
        contract_version: CONTRACT_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        source_profile:
            "validated one-part, one-staff monophonic melody with explicit positioned chords"
                .to_string(),
        max_shuffled_measures: MAX_SHUFFLE_MEASURES,
        max_shuffled_chords: MAX_SHUFFLE_CHORDS,
        max_shuffled_pool: MAX_SHUFFLE_POOL,
        max_shuffled_source_notes: MAX_SHUFFLE_NOTES,
        max_shuffled_selections: MAX_SHUFFLE_SELECTIONS,
        presets: PRESETS
            .iter()
            .map(
                |(id, accompaniment, melodic_voice, swing, requires_free_bass)| {
                    AccordionPresetDescription {
                        id: (*id).to_string(),
                        accompaniment: *accompaniment,
                        melodic_voice: *melodic_voice,
                        swing: *swing,
                        requires_free_bass: *requires_free_bass,
                    }
                },
            )
            .collect(),
    }
}

fn hash_score(score: &Score) -> Result<String, serde_json::Error> {
    let data = serde_json::to_vec(score)?;
    let hash = data.iter().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    });
    Ok(format!("{hash:016x}"))
}

fn normalize_object_uuid(id: &mut String, seen: &mut BTreeMap<String, String>) {
    if Uuid::parse_str(id).is_err() {
        return;
    }
    if let Some(normalized) = seen.get(id) {
        *id = normalized.clone();
    } else {
        let normalized = format!("acorde-object-uuid-{}", seen.len());
        seen.insert(id.clone(), normalized.clone());
        *id = normalized;
    }
}

fn content_fingerprint(score: &Score) -> Result<String, serde_json::Error> {
    let mut canonical = score.clone();
    let mut seen = BTreeMap::new();
    normalize_object_uuid(&mut canonical.id, &mut seen);
    for part in &mut canonical.parts {
        normalize_object_uuid(&mut part.id, &mut seen);
        for staff in &mut part.staves {
            for measure in &mut staff.measures {
                for voice in &mut measure.voices {
                    for note in voice {
                        normalize_object_uuid(&mut note.id, &mut seen);
                    }
                }
            }
        }
    }
    // Spanners refer to note addresses, which remain in the hashed score.
    for spanner in &mut canonical.spanners {
        normalize_object_uuid(&mut spanner.id, &mut seen);
    }
    for view in &mut canonical.views {
        normalize_object_uuid(&mut view.id, &mut seen);
    }
    hash_score(&canonical)
}

pub(super) fn input_fingerprint(score: &Score) -> Result<String, serde_json::Error> {
    content_fingerprint(score).map(|hash| format!("{CONTENT_FINGERPRINT_PREFIX}{hash}"))
}

fn fingerprint_version(fingerprint: &str) -> Option<u16> {
    if fingerprint.starts_with(CONTENT_FINGERPRINT_PREFIX)
        && fingerprint.len() == CONTENT_FINGERPRINT_PREFIX.len() + 16
        && fingerprint[CONTENT_FINGERPRINT_PREFIX.len()..]
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        Some(CONTENT_FINGERPRINT_VERSION)
    } else if fingerprint.len() == 16 && fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(LEGACY_FINGERPRINT_VERSION)
    } else {
        None
    }
}

fn fingerprint_for_version(
    score: &Score,
    version: u16,
) -> Result<Option<String>, serde_json::Error> {
    match version {
        LEGACY_FINGERPRINT_VERSION => hash_score(score).map(Some),
        CONTENT_FINGERPRINT_VERSION => input_fingerprint(score).map(Some),
        _ => Ok(None),
    }
}

fn engine_matches_config(config: &AccordionPresetConfig) -> bool {
    match fingerprint_version(&config.input_fingerprint) {
        Some(LEGACY_FINGERPRINT_VERSION) => config.engine_version == LEGACY_ENGINE_VERSION,
        Some(CONTENT_FINGERPRINT_VERSION) => {
            config.engine_version == ENGINE_VERSION
                || config.engine_version == TWO_STAFF_ENGINE_VERSION
        }
        _ => false,
    }
}

fn error(
    fingerprint: String,
    seed: Option<String>,
    code: &str,
    message: impl Into<String>,
) -> AccordionPresetResult {
    AccordionPresetResult {
        score: None,
        resolved_config: None,
        diagnostics: vec![GuidedArrangeDiagnostic {
            code: code.to_string(),
            message: message.into(),
            measure_index: None,
        }],
        source_notes: Vec::new(),
        generated_notes: Vec::new(),
        notated_swing: false,
        seed,
        contract_version: CONTRACT_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        input_fingerprint: fingerprint,
    }
}

fn options_for(id: &str, selection: AccordionPresetSelection) -> Option<LayeredAccordionOptions> {
    let (_, accompaniment, melodic_voice, swing, _) =
        PRESETS.iter().find(|preset| preset.0 == id)?;
    Some(LayeredAccordionOptions {
        chords: selection.chords,
        alternative_chords: selection.alternative_chords,
        inversion: selection.inversion,
        accompaniment: *accompaniment,
        melodic_voice: *melodic_voice,
        swing: *swing,
        bass_mode: selection.bass_mode,
    })
}

fn accompaniment_rest(note: &Note) -> Note {
    let mut rest = Note::rest(note.duration.clone());
    rest.dot_count = note.dot_count;
    rest.tuplet = note.tuplet.clone();
    rest.tuplet_boundary = note.tuplet_boundary;
    rest
}

/// Project the generated left hand onto two written staves. Standard-bass
/// generation uses disjoint registers for bass buttons and chord tones, even
/// with alternating fifths or slash chords. The free-bass templates used by
/// the profiled APIs can contain other voicings and do not enter this path.
fn split_standard_bass_staves(result: &mut LayeredAccordionResult) {
    if result.resolved_options.bass_mode != AccordionBassMode::StandardBass
        || result.resolved_options.accompaniment.is_none()
    {
        return;
    }
    if let Some(score) = result.score.as_mut() {
        split_standard_bass_score(score, &mut result.generated_notes);
    }
}

/// Split the generated button realization while preserving source addresses.
pub(super) fn split_standard_bass_score(score: &mut Score, generated_notes: &mut Vec<NoteAddr>) {
    let Some(part) = score.parts.first_mut() else {
        return;
    };
    let Some(bass) = part.staves.get_mut(1) else {
        return;
    };
    let mut chords = Staff::new(Clef::Treble);
    chords.measures.reserve(bass.measures.len());
    // Both voices keep one slot for every original event. Generated notes on
    // the melody staff retain their original addresses and order.
    let mut addresses = Vec::with_capacity(generated_notes.len());
    for (measure, bass_bar) in bass.measures.iter_mut().enumerate() {
        let notes = std::mem::take(&mut bass_bar.voices[0]);
        let mut chord_bar = bass_bar.clone();
        for (index, mut note) in notes.into_iter().enumerate() {
            if note.is_rest {
                chord_bar.voices[0].push(accompaniment_rest(&note));
                bass_bar.voices[0].push(note);
                continue;
            }
            let is_bass =
                |pitch: &crate::Pitch| pitch.to_midi() < i16::from(ACCORDION_CHORD_BASE_MIDI);
            let has_bass = note.pitches.iter().any(is_bass);
            let has_chord = note.pitches.iter().any(|pitch| !is_bass(pitch));
            let (bass_note, chord_note) = match (has_bass, has_chord) {
                (true, true) => {
                    let mut chord = note.clone();
                    chord.id = Uuid::new_v4().to_string();
                    chord.chord_symbol = None;
                    chord.pitches.retain(|pitch| !is_bass(pitch));
                    note.pitches.retain(is_bass);
                    (note, chord)
                }
                (true, false) => {
                    let rest = accompaniment_rest(&note);
                    (note, rest)
                }
                _ => (accompaniment_rest(&note), note),
            };
            for (staff, sounding) in [(1, has_chord), (2, has_bass)] {
                if sounding {
                    addresses.push(NoteAddr {
                        part: 0,
                        staff,
                        measure,
                        voice: 0,
                        note: index,
                    });
                }
            }
            bass_bar.voices[0].push(bass_note);
            chord_bar.voices[0].push(chord_note);
        }
        chords.measures.push(chord_bar);
    }
    part.staves.insert(1, chords);
    addresses.extend(generated_notes.drain(..).filter(|addr| addr.staff == 0));
    *generated_notes = addresses;
}

fn run(
    score: &Score,
    config: AccordionPresetConfig,
    seed: Option<String>,
) -> AccordionPresetResult {
    let mut result = arrange_with_layers(score, config.options.clone());
    if config.engine_version == ENGINE_VERSION {
        split_standard_bass_staves(&mut result);
    }
    AccordionPresetResult {
        score: result.score,
        resolved_config: Some(config.clone()),
        diagnostics: result.diagnostics,
        source_notes: result.source_notes,
        generated_notes: result.generated_notes,
        notated_swing: result.notated_swing,
        seed,
        contract_version: CONTRACT_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        input_fingerprint: config.input_fingerprint,
    }
}

/// Choose one stable preset ID. No host-side pitch or rhythm generation is needed.
pub fn arrange_accordion_preset(
    score: &Score,
    selection: AccordionPresetSelection,
    preset_id: &str,
) -> AccordionPresetResult {
    let Ok(fingerprint) = input_fingerprint(score) else {
        return error(
            String::new(),
            None,
            "invalid-input",
            "source score cannot be serialized",
        );
    };
    let Some(options) = options_for(preset_id, selection) else {
        return error(
            fingerprint,
            None,
            "unknown-preset",
            format!("unknown preset ID: {preset_id}"),
        );
    };
    run(
        score,
        AccordionPresetConfig {
            contract_version: CONTRACT_VERSION,
            engine_version: ENGINE_VERSION.to_string(),
            input_fingerprint: fingerprint,
            preset_id: preset_id.to_string(),
            options,
        },
        None,
    )
}

/// Replay a resolved configuration without sampling, checking contract and input identity.
pub fn arrange_from_resolved_preset(
    score: &Score,
    config: AccordionPresetConfig,
) -> AccordionPresetResult {
    let Ok(fingerprint) = input_fingerprint(score) else {
        return error(
            String::new(),
            None,
            "invalid-input",
            "source score cannot be serialized",
        );
    };
    if config.contract_version != CONTRACT_VERSION || !engine_matches_config(&config) {
        return error(
            fingerprint,
            None,
            "unsupported-version",
            "resolved configuration requires another arrangement engine/contract version",
        );
    }
    let expected = fingerprint_for_version(
        score,
        fingerprint_version(&config.input_fingerprint).unwrap_or_default(),
    )
    .ok()
    .flatten();
    if expected.as_deref() != Some(config.input_fingerprint.as_str()) {
        return error(
            fingerprint,
            None,
            "input-mismatch",
            "resolved configuration belongs to another input Score",
        );
    }
    let selection = AccordionPresetSelection {
        chords: config.options.chords.clone(),
        alternative_chords: config.options.alternative_chords.clone(),
        inversion: config.options.inversion,
        bass_mode: config.options.bass_mode,
    };
    if options_for(&config.preset_id, selection).as_ref() != Some(&config.options) {
        return error(
            fingerprint,
            None,
            "invalid-configuration",
            "preset ID does not match its resolved options",
        );
    }
    run(score, config, None)
}

fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

type PlaybackSignature = Vec<(u8, u64, u64)>;

fn event_signature(score: &Score) -> PlaybackSignature {
    let mut signature: PlaybackSignature = crate::to_playback_events(score, &Default::default())
        .into_iter()
        .map(|event| {
            (
                event.pitch_midi,
                event.time_beats.to_bits(),
                event.duration_beats.to_bits(),
            )
        })
        .collect();
    signature.sort_unstable();
    signature
}

/// Sample a bounded, compatible preset pool. An exhausted pool returns a diagnostic promptly.
pub fn shuffle_accordion_preset(
    score: &Score,
    request: AccordionShuffleOptions,
) -> AccordionPresetResult {
    let Ok(fingerprint) = input_fingerprint(score) else {
        return error(
            String::new(),
            Some(request.seed),
            "invalid-input",
            "source score cannot be serialized",
        );
    };
    let seed = Some(request.seed.clone());
    let Ok(parsed_seed) = request.seed.parse::<u64>() else {
        return error(
            fingerprint,
            seed,
            "invalid-seed",
            "seed must be unsigned 64-bit decimal text",
        );
    };
    if score.parts.len() != 1
        || score.parts[0].staves.len() != 1
        || score.parts[0].staves[0].measures.len() > MAX_SHUFFLE_MEASURES
        || score.parts[0].staves[0]
            .measures
            .iter()
            .flat_map(|measure| measure.voices.iter())
            .map(Vec::len)
            .sum::<usize>()
            > MAX_SHUFFLE_NOTES
        || request.selection.chords.len() > MAX_SHUFFLE_CHORDS
        || request
            .selection
            .alternative_chords
            .as_ref()
            .is_some_and(|chords| chords.len() > MAX_SHUFFLE_CHORDS)
        || request.allowed_preset_ids.len() > MAX_SHUFFLE_POOL
        || request.alternative_selections.len() + 1 > MAX_SHUFFLE_SELECTIONS
        || request.alternative_selections.iter().any(|selection| {
            selection.chords.len() > MAX_SHUFFLE_CHORDS
                || selection
                    .alternative_chords
                    .as_ref()
                    .is_some_and(|chords| chords.len() > MAX_SHUFFLE_CHORDS)
        })
    {
        return error(
            fingerprint,
            seed,
            "input-too-large",
            "shuffle supports one melody staff, at most 128 measures, 8192 source notes, 512 chords per selection, 4 selections and 32 allowed IDs",
        );
    }
    if request
        .allowed_preset_ids
        .iter()
        .any(|id| !PRESETS.iter().any(|preset| preset.0 == id))
    {
        return error(
            fingerprint,
            seed,
            "unknown-preset",
            "allowed pool includes an unknown preset ID",
        );
    }
    if request.previous_config.as_ref().is_some_and(|previous| {
        previous.contract_version != CONTRACT_VERSION
            || !engine_matches_config(previous)
            || fingerprint_for_version(
                score,
                fingerprint_version(&previous.input_fingerprint).unwrap_or_default(),
            )
            .ok()
            .flatten()
            .as_deref()
                != Some(previous.input_fingerprint.as_str())
    }) {
        return error(
            fingerprint,
            seed,
            "previous-mismatch",
            "previous configuration requires this input and engine version",
        );
    }
    let previous_signature = if let Some(previous) = &request.previous_config {
        let replay = arrange_from_resolved_preset(score, previous.clone());
        let Some(previous_score) = replay.score else {
            return error(
                fingerprint,
                seed,
                "previous-mismatch",
                "previous configuration cannot be reproduced on this input",
            );
        };
        Some(event_signature(&previous_score))
    } else {
        None
    };
    let mut eligible = Vec::new();
    for (id, _, _, _, _) in PRESETS {
        if !request
            .allowed_preset_ids
            .iter()
            .any(|allowed| allowed == id)
        {
            continue;
        }
        for selection in std::iter::once(&request.selection).chain(&request.alternative_selections)
        {
            let trial = arrange_accordion_preset(score, selection.clone(), id);
            let (Some(candidate), Some(config)) = (trial.score, trial.resolved_config) else {
                continue;
            };
            if eligible.iter().any(|(_, known, _)| known == &config) {
                continue;
            }
            eligible.push((*id, config, event_signature(&candidate)));
        }
    }
    if eligible.is_empty() {
        return error(
            fingerprint,
            seed,
            "empty-eligible-pool",
            "no allowed preset can realize this input, harmony and bass mode",
        );
    }
    if let Some(previous) = &request.previous_config {
        eligible.retain(|(_, config, signature)| {
            config != previous && previous_signature.as_ref() != Some(signature)
        });
        if eligible.is_empty() {
            return error(
                fingerprint,
                seed,
                "no-different-result",
                "no eligible preset differs musically from the previous configuration",
            );
        }
    }
    let fingerprint_seed = u64::from_str_radix(
        fingerprint
            .strip_prefix(CONTENT_FINGERPRINT_PREFIX)
            .unwrap_or(&fingerprint),
        16,
    )
    .unwrap_or(0);
    let selected = eligible
        [(splitmix64(parsed_seed ^ fingerprint_seed) % eligible.len() as u64) as usize]
        .1
        .clone();
    let mut result = arrange_from_resolved_preset(score, selected);
    result.seed = seed;
    result
}

fn layer_error(
    fingerprint: String,
    seed: Option<String>,
    code: &str,
    message: impl Into<String>,
) -> AccordionLayerResult {
    AccordionLayerResult {
        score: None,
        resolved_config: None,
        resolved_chords: Vec::new(),
        diagnostics: vec![GuidedArrangeDiagnostic {
            code: code.to_string(),
            message: message.into(),
            measure_index: None,
        }],
        source_notes: Vec::new(),
        generated_notes: Vec::new(),
        notated_swing: false,
        seed,
        contract_version: LAYER_CONTRACT_VERSION,
        engine_version: LAYER_ENGINE_VERSION.to_string(),
        input_fingerprint: fingerprint,
    }
}

fn run_layers(
    score: &Score,
    config: AccordionLayerConfig,
    seed: Option<String>,
) -> AccordionLayerResult {
    let mut result = arrange_with_layers(score, config.options.clone());
    if config.engine_version == LAYER_ENGINE_VERSION {
        split_standard_bass_staves(&mut result);
    }
    AccordionLayerResult {
        score: result.score,
        resolved_config: Some(config.clone()),
        resolved_chords: result.resolved_chords,
        diagnostics: result.diagnostics,
        source_notes: result.source_notes,
        generated_notes: result.generated_notes,
        notated_swing: result.notated_swing,
        seed,
        contract_version: LAYER_CONTRACT_VERSION,
        engine_version: LAYER_ENGINE_VERSION.to_string(),
        input_fingerprint: config.input_fingerprint,
    }
}

/// Resolve and arrange any supported layer combination into a shareable configuration.
pub fn arrange_accordion_layers(
    score: &Score,
    options: LayeredAccordionOptions,
) -> AccordionLayerResult {
    let Ok(fingerprint) = input_fingerprint(score) else {
        return layer_error(
            String::new(),
            None,
            "invalid-input",
            "source score cannot be serialized",
        );
    };
    run_layers(
        score,
        AccordionLayerConfig {
            contract_version: LAYER_CONTRACT_VERSION,
            engine_version: LAYER_ENGINE_VERSION.to_string(),
            input_fingerprint: fingerprint,
            options,
        },
        None,
    )
}

/// Replay a free layer configuration after validating its contract, engine and source score.
pub fn arrange_from_resolved_layers(
    score: &Score,
    config: AccordionLayerConfig,
) -> AccordionLayerResult {
    let Ok(fingerprint) = input_fingerprint(score) else {
        return layer_error(
            String::new(),
            None,
            "invalid-input",
            "source score cannot be serialized",
        );
    };
    if config.contract_version != LAYER_CONTRACT_VERSION
        || (config.engine_version != LAYER_ENGINE_VERSION
            && config.engine_version != TWO_STAFF_LAYER_ENGINE_VERSION)
        || fingerprint_version(&config.input_fingerprint) != Some(CONTENT_FINGERPRINT_VERSION)
    {
        return layer_error(
            fingerprint,
            None,
            "unsupported-version",
            "resolved layer configuration requires another arrangement engine/contract version",
        );
    }
    if config.input_fingerprint != fingerprint {
        return layer_error(
            fingerprint,
            None,
            "input-mismatch",
            "resolved layer configuration belongs to another input Score",
        );
    }
    run_layers(score, config, None)
}

fn layer_shuffle_too_large(score: &Score, request: &AccordionLayerShuffleOptions) -> bool {
    let selections = std::iter::once(&request.selection).chain(&request.alternative_selections);
    let combinations = [
        request.alternative_selections.len().saturating_add(1),
        request.allowed_accompaniments.len(),
        request.allowed_melodic_voices.len(),
        request.allowed_swing_policies.len(),
    ]
    .into_iter()
    .fold(1usize, usize::saturating_mul);
    score.parts.len() != 1
        || score.parts[0].staves.len() != 1
        || score.parts[0].staves[0].measures.len() > MAX_SHUFFLE_MEASURES
        || score.parts[0].staves[0]
            .measures
            .iter()
            .flat_map(|measure| measure.voices.iter())
            .map(Vec::len)
            .sum::<usize>()
            > MAX_SHUFFLE_NOTES
        || request.alternative_selections.len() + 1 > MAX_SHUFFLE_SELECTIONS
        || request.allowed_accompaniments.len() > 12
        || request.allowed_melodic_voices.len() > 4
        || request.allowed_swing_policies.len() > 2
        || combinations > MAX_LAYER_SHUFFLE_COMBINATIONS
        || selections.into_iter().any(|selection| {
            selection.chords.len() > MAX_SHUFFLE_CHORDS
                || selection
                    .alternative_chords
                    .as_ref()
                    .is_some_and(|chords| chords.len() > MAX_SHUFFLE_CHORDS)
        })
}

/// Sample compatible, explicit layer combinations from a bounded cartesian pool.
pub fn shuffle_accordion_layers(
    score: &Score,
    request: AccordionLayerShuffleOptions,
) -> AccordionLayerResult {
    let Ok(fingerprint) = input_fingerprint(score) else {
        return layer_error(
            String::new(),
            Some(request.seed),
            "invalid-input",
            "source score cannot be serialized",
        );
    };
    let seed = Some(request.seed.clone());
    let Ok(parsed_seed) = request.seed.parse::<u64>() else {
        return layer_error(
            fingerprint,
            seed,
            "invalid-seed",
            "seed must be unsigned 64-bit decimal text",
        );
    };
    if layer_shuffle_too_large(score, &request) {
        return layer_error(
            fingerprint,
            seed,
            "input-too-large",
            "layer shuffle supports one melody staff, 128 measures, 8192 notes, 512 chords per selection, 4 selections and 64 combinations",
        );
    }
    let previous_signature = if let Some(previous) = &request.previous_config {
        let previous_score = match previous {
            AccordionPreviousConfig::Layers(config) => {
                arrange_from_resolved_layers(score, config.clone()).score
            }
            AccordionPreviousConfig::Preset(config) => {
                arrange_from_resolved_preset(score, config.clone()).score
            }
        };
        let Some(previous_score) = previous_score else {
            return layer_error(
                fingerprint,
                seed,
                "previous-mismatch",
                "previous configuration cannot be reproduced on this input and engine",
            );
        };
        Some(event_signature(&previous_score))
    } else {
        None
    };

    let mut eligible: Vec<(AccordionLayerConfig, PlaybackSignature)> = Vec::new();
    for selection in std::iter::once(&request.selection).chain(&request.alternative_selections) {
        for &accompaniment in &request.allowed_accompaniments {
            for &melodic_voice in &request.allowed_melodic_voices {
                for &swing in &request.allowed_swing_policies {
                    let options = LayeredAccordionOptions {
                        chords: selection.chords.clone(),
                        alternative_chords: selection.alternative_chords.clone(),
                        inversion: selection.inversion,
                        accompaniment,
                        melodic_voice,
                        swing,
                        bass_mode: selection.bass_mode,
                    };
                    let trial = arrange_accordion_layers(score, options);
                    let (Some(candidate), Some(config)) = (trial.score, trial.resolved_config)
                    else {
                        continue;
                    };
                    let signature = event_signature(&candidate);
                    if eligible.iter().all(|(_, known)| known != &signature) {
                        eligible.push((config, signature));
                    }
                }
            }
        }
    }
    if eligible.is_empty() {
        return layer_error(
            fingerprint,
            seed,
            "empty-eligible-pool",
            "no allowed layer combination can realize this input and harmony",
        );
    }
    if let Some(previous_signature) = previous_signature.as_ref() {
        eligible.retain(|(_, signature)| signature != previous_signature);
        if eligible.is_empty() {
            return layer_error(
                fingerprint,
                seed,
                "no-different-result",
                "no eligible layer combination differs musically from the previous result",
            );
        }
    }
    let fingerprint_seed = u64::from_str_radix(
        fingerprint
            .strip_prefix(CONTENT_FINGERPRINT_PREFIX)
            .unwrap_or(&fingerprint),
        16,
    )
    .unwrap_or(0);
    let selected = eligible
        [(splitmix64(parsed_seed ^ fingerprint_seed) % eligible.len() as u64) as usize]
        .0
        .clone();
    let mut result = arrange_from_resolved_layers(score, selected);
    result.seed = seed;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Duration, Note, Pitch};

    fn fixture() -> (Score, AccordionPresetSelection) {
        let mut score = Score::new("preset", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::from_midi(67, false), Duration::Whole)];
        let selection = AccordionPresetSelection {
            chords: vec![PositionedAccordionChord {
                measure_index: 0,
                offset_beats: 0.0,
                chord: serde_json::from_value(serde_json::json!({
                    "root": "C", "kind": "major-seventh", "bass": null
                }))
                .unwrap(),
            }],
            alternative_chords: None,
            inversion: None,
            bass_mode: AccordionBassMode::FreeBass,
        };
        (score, selection)
    }

    #[test]
    fn half_beat_pickups_keep_preset_phase_and_full_following_bars() {
        for (pickup_beats, duration, dotted) in [
            (0.5, Duration::Eighth, false),
            (1.5, Duration::Quarter, true),
        ] {
            let mut score = Score::new("six-eight pickup", 120, 6, 8, 0, 3);
            let first = &mut score.parts[0].staves[0].measures[0];
            first.actual_length = super::super::score::MeasureLength::from_beats(pickup_beats);
            let mut pickup = Note::new(Pitch::from_midi(69, false), duration);
            pickup.dot_count = u8::from(dotted);
            first.voices[0] = vec![pickup];
            for measure in score.parts[0].staves[0].measures.iter_mut().skip(1) {
                let mut note = Note::new(Pitch::from_midi(74, false), Duration::Half);
                note.dot_count = 1;
                measure.voices[0] = vec![note];
            }
            let original = serde_json::to_value(&score.parts[0].staves[0]).unwrap();
            let selection = AccordionPresetSelection {
                chords: vec![PositionedAccordionChord {
                    measure_index: 0,
                    offset_beats: 0.0,
                    chord: serde_json::from_value(serde_json::json!({
                        "root": "D", "kind": "major", "bass": null
                    }))
                    .unwrap(),
                }],
                alternative_chords: None,
                inversion: None,
                bass_mode: AccordionBassMode::FreeBass,
            };
            for preset in ["bass-pulse", "alternating-bass", "offbeat-chords"] {
                let result = arrange_accordion_preset(&score, selection.clone(), preset);
                assert!(
                    result.diagnostics.is_empty(),
                    "{pickup_beats} {preset}: {:?}",
                    result.diagnostics
                );
                let arranged = result.score.as_ref().unwrap();
                assert_eq!(
                    serde_json::to_value(&arranged.parts[0].staves[0]).unwrap(),
                    original
                );
                let rhythm = |bar: usize| {
                    arranged.parts[0].staves[1].measures[bar].voices[0]
                        .iter()
                        .map(|note| {
                            (
                                note.is_rest,
                                note.pitches.iter().map(Pitch::to_midi).collect::<Vec<_>>(),
                                note.beats(),
                            )
                        })
                        .collect::<Vec<_>>()
                };
                let pickup = rhythm(0);
                assert_eq!(pickup.iter().map(|note| note.2).sum::<f64>(), pickup_beats);
                match (preset, pickup_beats) {
                    ("bass-pulse", 0.5) => assert_eq!(pickup, vec![(false, vec![38], 0.5)]),
                    ("bass-pulse", 1.5) => assert_eq!(
                        pickup,
                        vec![(false, vec![62, 66, 69], 0.5), (false, vec![38], 1.0)]
                    ),
                    ("alternating-bass", 0.5) => {
                        assert_eq!(pickup, vec![(false, vec![45], 0.5)])
                    }
                    ("alternating-bass", 1.5) => assert_eq!(
                        pickup,
                        vec![(false, vec![62, 66, 69], 0.5), (false, vec![45], 1.0)]
                    ),
                    ("offbeat-chords", 0.5) => {
                        assert_eq!(pickup, vec![(false, vec![62, 66, 69], 0.5)])
                    }
                    ("offbeat-chords", 1.5) => assert_eq!(
                        pickup,
                        vec![
                            (false, vec![62, 66, 69], 0.5),
                            (true, vec![], 0.5),
                            (false, vec![62, 66, 69], 0.5),
                        ]
                    ),
                    _ => unreachable!(),
                }
                let full = rhythm(1);
                if preset == "bass-pulse" || preset == "alternating-bass" {
                    assert_eq!(
                        full,
                        vec![
                            (false, vec![38], 1.0),
                            (false, vec![62, 66, 69], 1.0),
                            (
                                false,
                                vec![if preset == "bass-pulse" { 38 } else { 45 }],
                                1.0
                            ),
                        ]
                    );
                } else {
                    assert_eq!(full.len(), 6);
                    assert_eq!(full.iter().map(|note| note.2).sum::<f64>(), 3.0);
                    assert!(
                        full.iter()
                            .enumerate()
                            .all(|(index, note)| note.0 == index.is_multiple_of(2))
                    );
                }
                let replay = arrange_from_resolved_preset(&score, result.resolved_config.unwrap());
                assert!(replay.diagnostics.is_empty(), "{:?}", replay.diagnostics);
                assert_eq!(
                    event_signature(arranged),
                    event_signature(replay.score.as_ref().unwrap())
                );
            }
        }
    }

    #[test]
    fn pickup_chord_change_preserves_half_beat_pattern_phase() {
        let mut score = Score::new("pickup chord change", 120, 6, 8, 0, 1);
        let first = &mut score.parts[0].staves[0].measures[0];
        first.actual_length = super::super::score::MeasureLength::from_beats(1.5);
        let mut melody = Note::new(Pitch::from_midi(69, false), Duration::Quarter);
        melody.dot_count = 1;
        first.voices[0] = vec![melody];
        let selection = AccordionPresetSelection {
            chords: [(0.0, "D"), (0.5, "G")]
                .into_iter()
                .map(|(offset_beats, root)| PositionedAccordionChord {
                    measure_index: 0,
                    offset_beats,
                    chord: serde_json::from_value(serde_json::json!({
                        "root": root, "kind": "major", "bass": null
                    }))
                    .unwrap(),
                })
                .collect(),
            alternative_chords: None,
            inversion: None,
            bass_mode: AccordionBassMode::FreeBass,
        };
        let pulse = arrange_accordion_preset(&score, selection.clone(), "bass-pulse");
        assert!(pulse.diagnostics.is_empty(), "{:?}", pulse.diagnostics);
        let notes = &pulse.score.as_ref().unwrap().parts[0].staves[1].measures[0].voices[0];
        assert_eq!(notes.len(), 2);
        assert_eq!(
            notes[0]
                .pitches
                .iter()
                .map(Pitch::to_midi)
                .collect::<Vec<_>>(),
            vec![62, 66, 69]
        );
        assert_eq!(notes[0].beats(), 0.5);
        assert_eq!(notes[1].pitches[0].to_midi(), 43);
        assert_eq!(notes[1].beats(), 1.0);

        let offbeat = arrange_accordion_preset(&score, selection, "offbeat-chords");
        assert!(offbeat.diagnostics.is_empty(), "{:?}", offbeat.diagnostics);
        let notes = &offbeat.score.as_ref().unwrap().parts[0].staves[1].measures[0].voices[0];
        assert_eq!(notes.len(), 3);
        assert_eq!(
            notes[0]
                .pitches
                .iter()
                .map(Pitch::to_midi)
                .collect::<Vec<_>>(),
            vec![62, 66, 69]
        );
        assert!(notes[1].is_rest);
        assert_eq!(
            notes[2]
                .pitches
                .iter()
                .map(Pitch::to_midi)
                .collect::<Vec<_>>(),
            vec![67, 71, 74]
        );
    }

    #[test]
    fn capability_ids_are_stable_and_unique() {
        let capabilities = accordion_preset_capabilities();
        assert_eq!(capabilities.contract_version, 1);
        assert_eq!(capabilities.presets.len(), 19);
        let ids: std::collections::BTreeSet<_> = capabilities
            .presets
            .iter()
            .map(|preset| preset.id.as_str())
            .collect();
        assert_eq!(ids.len(), capabilities.presets.len());
        assert!(ids.contains("swing-third"));
        assert!(ids.contains("walking-bass"));
        assert!(ids.contains("waltz-bass"));
        assert!(ids.contains("waltz-alternating-bass"));
        assert!(ids.contains("fine-bass-chord"));
        assert!(ids.contains("habanera"));
    }

    #[test]
    fn resolved_config_roundtrip_reproduces_musical_output() {
        let (score, selection) = fixture();
        let first = arrange_accordion_preset(&score, selection, "swing-third");
        assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
        assert!(first.notated_swing);
        let config: AccordionPresetConfig = serde_json::from_str(
            &serde_json::to_string(first.resolved_config.as_ref().unwrap()).unwrap(),
        )
        .unwrap();
        let replay = arrange_from_resolved_preset(&score, config);
        assert!(replay.diagnostics.is_empty(), "{:?}", replay.diagnostics);
        assert_eq!(first.resolved_config, replay.resolved_config);
        assert_eq!(first.source_notes, replay.source_notes);
        assert_eq!(first.generated_notes, replay.generated_notes);
        assert_eq!(
            event_signature(first.score.as_ref().unwrap()),
            event_signature(replay.score.as_ref().unwrap())
        );
        assert_eq!(
            score.parts[0].staves[0].measures[0].voices[0][0].pitches[0].to_midi(),
            67
        );
    }

    #[test]
    fn reparsed_equivalent_score_replays_with_new_source_ids() {
        let (first, selection) = fixture();
        let (second, _) = fixture();
        assert_ne!(first.id, second.id);
        assert_ne!(first.parts[0].id, second.parts[0].id);
        assert_ne!(
            first.parts[0].staves[0].measures[0].voices[0][0].id,
            second.parts[0].staves[0].measures[0].voices[0][0].id
        );
        let selected = arrange_accordion_preset(&first, selection, "rising-arpeggio");
        let config = selected.resolved_config.clone().unwrap();
        assert_eq!(fingerprint_version(&config.input_fingerprint), Some(2));
        assert_eq!(config.engine_version, ENGINE_VERSION);
        let mut mismatched_engine = config.clone();
        mismatched_engine.engine_version = LEGACY_ENGINE_VERSION.to_string();
        assert_eq!(
            arrange_from_resolved_preset(&second, mismatched_engine).diagnostics[0].code,
            "unsupported-version"
        );
        let replay = arrange_from_resolved_preset(&second, config);
        assert!(replay.diagnostics.is_empty(), "{:?}", replay.diagnostics);
        let replayed = replay.score.unwrap();
        assert_eq!(
            replayed.parts[0].staves[0].measures[0].voices[0][0].id,
            second.parts[0].staves[0].measures[0].voices[0][0].id
        );
        assert_eq!(replay.source_notes, selected.source_notes);
        assert_eq!(replay.generated_notes, selected.generated_notes);
        assert_eq!(
            event_signature(&replayed),
            event_signature(selected.score.as_ref().unwrap())
        );
    }

    #[test]
    fn content_fingerprint_rejects_changed_music_and_preserves_legacy_strict_replay() {
        let (first, selection) = fixture();
        let selected = arrange_accordion_preset(&first, selection, "held-chord");
        let config = selected.resolved_config.unwrap();
        let mut variants = Vec::new();
        let (mut changed_pitch, _) = fixture();
        changed_pitch.parts[0].staves[0].measures[0].voices[0][0].pitches[0] =
            Pitch::from_midi(68, false);
        variants.push(changed_pitch);
        let (mut changed_duration, _) = fixture();
        changed_duration.parts[0].staves[0].measures[0].voices[0][0].duration = Duration::Half;
        variants.push(changed_duration);
        let (mut changed_tie, _) = fixture();
        changed_tie.parts[0].staves[0].measures[0].voices[0][0].tie_start = true;
        variants.push(changed_tie);
        let (mut changed_tuplet, _) = fixture();
        changed_tuplet.parts[0].staves[0].measures[0].voices[0][0].tuplet_boundary =
            Some(crate::TupletBoundary::Start);
        variants.push(changed_tuplet);
        let (mut changed_repeat, _) = fixture();
        changed_repeat.parts[0].staves[0].measures[0].barline_right = crate::Barline::RepeatEnd;
        variants.push(changed_repeat);
        let (mut changed_chord, _) = fixture();
        changed_chord.parts[0].staves[0].measures[0].voices[0][0].chord_symbol =
            Some(config.options.chords[0].chord.clone());
        variants.push(changed_chord);
        let (mut changed_setting, _) = fixture();
        changed_setting.settings.tempo_bpm += 1;
        variants.push(changed_setting);
        for changed in variants {
            let replay = arrange_from_resolved_preset(&changed, config.clone());
            assert!(replay.score.is_none());
            assert_eq!(replay.diagnostics[0].code, "input-mismatch");
        }

        let mut legacy = config.clone();
        legacy.engine_version = LEGACY_ENGINE_VERSION.to_string();
        legacy.input_fingerprint = hash_score(&first).unwrap();
        let restored: AccordionPresetConfig =
            serde_json::from_value(serde_json::to_value(&legacy).unwrap()).unwrap();
        assert_eq!(fingerprint_version(&restored.input_fingerprint), Some(1));
        assert!(
            arrange_from_resolved_preset(&first, restored.clone())
                .score
                .is_some()
        );
        let (reparsed, _) = fixture();
        assert_eq!(
            arrange_from_resolved_preset(&reparsed, restored).diagnostics[0].code,
            "input-mismatch"
        );
    }

    #[test]
    fn content_fingerprint_preserves_spanner_addresses_and_id_topology() {
        let (mut first, _) = fixture();
        first.spanners.push(
            serde_json::from_value(serde_json::json!({
                "id": Uuid::new_v4().to_string(),
                "kind": "Slur",
                "start": {"part":0,"staff":0,"measure":0,"voice":0,"note":0},
                "end": {"part":0,"staff":0,"measure":0,"voice":0,"note":0}
            }))
            .unwrap(),
        );
        let mut reparsed = first.clone();
        reparsed.id = Uuid::new_v4().to_string();
        reparsed.parts[0].id = Uuid::new_v4().to_string();
        reparsed.parts[0].staves[0].measures[0].voices[0][0].id = Uuid::new_v4().to_string();
        reparsed.spanners[0].id = Uuid::new_v4().to_string();
        assert_eq!(
            content_fingerprint(&first).unwrap(),
            content_fingerprint(&reparsed).unwrap()
        );
        reparsed.spanners[0].end.note = 1;
        assert_ne!(
            content_fingerprint(&first).unwrap(),
            content_fingerprint(&reparsed).unwrap()
        );

        let (mut two_notes, _) = fixture();
        two_notes.parts[0].staves[0].measures[0].voices[0][0].duration = Duration::Half;
        two_notes.parts[0].staves[0].measures[0].voices[0]
            .push(Note::new(Pitch::from_midi(67, false), Duration::Half));
        let mut aliased = two_notes.clone();
        aliased.parts[0].staves[0].measures[0].voices[0][1].id =
            aliased.parts[0].staves[0].measures[0].voices[0][0]
                .id
                .clone();
        assert_ne!(
            content_fingerprint(&two_notes).unwrap(),
            content_fingerprint(&aliased).unwrap()
        );
    }

    #[test]
    fn seeded_shuffle_is_repeatable_and_excludes_previous_configuration() {
        let (score, selection) = fixture();
        let request = AccordionShuffleOptions {
            selection,
            alternative_selections: Vec::new(),
            allowed_preset_ids: vec!["swing-third".into(), "walking-third".into()],
            seed: "18446744073709551615".into(),
            previous_config: None,
        };
        let first = shuffle_accordion_preset(&score, request.clone());
        let again = shuffle_accordion_preset(&score, request.clone());
        assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
        assert_eq!(first.seed.as_deref(), Some("18446744073709551615"));
        assert_eq!(first.resolved_config, again.resolved_config);
        assert_eq!(
            event_signature(first.score.as_ref().unwrap()),
            event_signature(again.score.as_ref().unwrap())
        );

        let mut different_request = request;
        different_request.previous_config = first.resolved_config.clone();
        let different = shuffle_accordion_preset(&score, different_request.clone());
        assert!(
            different.diagnostics.is_empty(),
            "{:?}",
            different.diagnostics
        );
        assert_ne!(
            first.resolved_config.as_ref().unwrap().preset_id,
            different.resolved_config.as_ref().unwrap().preset_id
        );
        different_request.allowed_preset_ids = vec![first.resolved_config.unwrap().preset_id];
        let singleton = shuffle_accordion_preset(&score, different_request);
        assert!(singleton.score.is_none());
        assert_eq!(singleton.diagnostics[0].code, "no-different-result");
    }

    #[test]
    fn shuffle_rejects_a_different_id_with_identical_music() {
        let (mut score, selection) = fixture();
        score.parts[0].staves[0].measures[0].actual_length =
            super::super::score::MeasureLength::from_beats(1.0);
        score.parts[0].staves[0].measures[0].voices[0][0].duration = Duration::Quarter;
        let previous = arrange_accordion_preset(&score, selection.clone(), "bass-pulse");
        assert!(
            previous.diagnostics.is_empty(),
            "{:?}",
            previous.diagnostics
        );
        let request = AccordionShuffleOptions {
            selection,
            alternative_selections: Vec::new(),
            allowed_preset_ids: vec!["alternating-bass".into()],
            seed: "7".into(),
            previous_config: previous.resolved_config,
        };
        let result = shuffle_accordion_preset(&score, request);
        assert!(result.score.is_none());
        assert_eq!(result.diagnostics[0].code, "no-different-result");
    }

    #[test]
    fn shuffle_selects_an_explicit_alternative_harmony_without_host_combination_enumeration() {
        let (score, mut basic) = fixture();
        basic.chords[0].chord.kind = "major".into();
        let mut color = basic.clone();
        color.chords[0].chord.root = "F".into();
        let previous = arrange_accordion_preset(&score, basic.clone(), "held-chord");
        let request = AccordionShuffleOptions {
            selection: basic,
            alternative_selections: vec![color],
            allowed_preset_ids: vec!["held-chord".into()],
            seed: "42".into(),
            previous_config: previous.resolved_config,
        };
        let result = shuffle_accordion_preset(&score, request);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let config = result.resolved_config.unwrap();
        assert_eq!(config.preset_id, "held-chord");
        assert_eq!(config.options.chords[0].chord.root, "F");
    }

    #[test]
    fn shuffle_reports_empty_pool_and_incompatible_standard_bass() {
        let (score, mut selection) = fixture();
        selection.bass_mode = AccordionBassMode::StandardBass;
        selection.chords[0].chord.kind = "augmented".into();
        let request = AccordionShuffleOptions {
            selection,
            alternative_selections: Vec::new(),
            allowed_preset_ids: vec!["walking-bass".into(), "swing-pulse".into()],
            seed: "42".into(),
            previous_config: None,
        };
        let incompatible = shuffle_accordion_preset(&score, request.clone());
        assert!(incompatible.score.is_none());
        assert_eq!(incompatible.diagnostics[0].code, "empty-eligible-pool");
        let empty = shuffle_accordion_preset(
            &score,
            AccordionShuffleOptions {
                allowed_preset_ids: vec![],
                ..request.clone()
            },
        );
        assert_eq!(empty.diagnostics[0].code, "empty-eligible-pool");
        let unknown = shuffle_accordion_preset(
            &score,
            AccordionShuffleOptions {
                allowed_preset_ids: vec!["not-a-preset".into()],
                ..request
            },
        );
        assert_eq!(unknown.diagnostics[0].code, "unknown-preset");
    }

    #[test]
    fn replay_rejects_wrong_engine_input_and_tampered_options() {
        let (score, selection) = fixture();
        let valid = arrange_accordion_preset(&score, selection, "walking-bass")
            .resolved_config
            .unwrap();
        let mut wrong_engine = valid.clone();
        wrong_engine.contract_version = 2;
        assert_eq!(
            arrange_from_resolved_preset(&score, wrong_engine).diagnostics[0].code,
            "unsupported-version"
        );
        let mut wrong_input = valid.clone();
        wrong_input.input_fingerprint = "v2:0000000000000000".into();
        assert_eq!(
            arrange_from_resolved_preset(&score, wrong_input).diagnostics[0].code,
            "input-mismatch"
        );
        let mut tampered = valid;
        tampered.options.melodic_voice = AccordionMelodicVoice::ThirdBelow;
        assert_eq!(
            arrange_from_resolved_preset(&score, tampered).diagnostics[0].code,
            "invalid-configuration"
        );
    }
}
