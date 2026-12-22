#[cfg(all(
    feature = "playback-only",
    not(any(feature = "full", feature = "viewer"))
))]
mod playback_only;
#[cfg(all(
    feature = "playback-only",
    not(any(feature = "full", feature = "viewer"))
))]
pub use playback_only::*;

#[cfg(not(all(feature = "playback-only", not(any(feature = "full", feature = "viewer")))))]
#[rustfmt::skip]
mod full_api {
use acorde_core::{Command, Score};
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;

// ── helpers ───────────────────────────────────────────────────────────────────

const MAX_SCORE_JSON_BYTES: usize = 16 * 1024 * 1024;
const MAX_LAYOUT_JSON_BYTES: usize = 32 * 1024 * 1024;
const MAX_OPTIONS_JSON_BYTES: usize = 64 * 1024;
#[cfg(feature = "unstable-arrangement")]
const MAX_CHORD_PLAN_JSON_BYTES: usize = 2 * 1024 * 1024;
// Resolved harmony stores the original permissions and selected chord plan.
#[cfg(feature = "unstable-arrangement")]
const MAX_HARMONY_REPLAY_JSON_BYTES: usize = 8 * 1024 * 1024;
const MAX_SMALL_JSON_BYTES: usize = 256 * 1024;
#[cfg(feature = "soundfont")]
const MAX_SOUNDFONT_BYTES: usize = acorde_soundfont::MAX_ASSET_BYTES;

fn js_err(msg: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&msg.to_string())
}

fn parse_json<T: DeserializeOwned>(
    json: &str,
    label: &str,
    max_bytes: usize,
) -> Result<T, JsValue> {
    if json.len() > max_bytes {
        return Err(js_err(format!(
            "{label} JSON exceeds limit: {} bytes",
            json.len()
        )));
    }
    serde_json::from_str(json).map_err(|e| js_err(format!("invalid {label} JSON: {e}")))
}

fn score_from_json(json: &str) -> Result<Score, JsValue> {
    parse_json(json, "score", MAX_SCORE_JSON_BYTES)
}

fn validated_score_from_json(json: &str) -> Result<Score, JsValue> {
    let score = score_from_json(json)?;
    if !acorde_core::validate(&score).is_valid() {
        return Err(js_err("score failed structural validation"));
    }
    Ok(score)
}

fn score_to_json(score: &Score) -> Result<String, JsValue> {
    serde_json::to_string(score).map_err(|e| js_err(format!("score serialization failed: {e}")))
}

/// Parse SVG options; the config is `Some` only when an extended setting (`staff_gap`,
/// `auto_beam_unmarked`, `smufl_font`) is present, so plain options keep the legacy path.
fn svg_render_options(
    options_json: &str,
) -> Result<
    (
        acorde_render_svg::SvgRenderOptions,
        Option<acorde_render_svg::SvgRenderConfig>,
    ),
    JsValue,
> {
    let value: serde_json::Value = parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let staff_gap = value
        .get("staff_gap")
        .map(|value| {
            serde_json::from_value::<f32>(value.clone())
                .map_err(|error| js_err(format!("invalid staff_gap: {error}")))
        })
        .transpose()?;
    let auto_beam_unmarked = value
        .get("auto_beam_unmarked")
        .map(|value| {
            serde_json::from_value::<bool>(value.clone())
                .map_err(|error| js_err(format!("invalid auto_beam_unmarked: {error}")))
        })
        .transpose()?
        .unwrap_or(false);
    let smufl_font = value
        .get("smufl_font")
        .map(|value| {
            serde_json::from_value::<String>(value.clone())
                .map_err(|error| js_err(format!("invalid smufl_font: {error}")))
        })
        .transpose()?;
    let options: acorde_render_svg::SvgRenderOptions = serde_json::from_value(value)
        .map_err(|error| js_err(format!("invalid options JSON: {error}")))?;
    if staff_gap.is_none() && !auto_beam_unmarked && smufl_font.is_none() {
        return Ok((options, None));
    }
    let mut config = acorde_render_svg::SvgRenderConfig::new(options.clone());
    if let Some(staff_gap) = staff_gap {
        config = config.with_staff_gap(staff_gap);
    }
    if auto_beam_unmarked {
        config = config.with_auto_beams();
    }
    if let Some(family) = smufl_font {
        config = config.with_smufl_font(family);
    }
    Ok((options, Some(config)))
}

fn render_svg_from_json(score: &Score, options_json: &str) -> Result<String, JsValue> {
    let (options, config) = svg_render_options(options_json)?;
    if let Some(config) = config {
        acorde_render_svg::render_svg_with_config(
            score,
            &config,
        )
        .map_err(js_err)
    } else {
        acorde_render_svg::render_svg(score, &options).map_err(js_err)
    }
}

fn render_preview_from_json(score: &Score, options_json: &str) -> Result<String, JsValue> {
    let options: acorde_render_svg::PreviewOptions =
        parse_json(options_json, "preview options", MAX_OPTIONS_JSON_BYTES)?;
    acorde_render_svg::render_preview_svg(score, &options).map_err(js_err)
}

#[cfg(feature = "omr")]
fn recognize_omr_png_json(data: &[u8], config_json: &str) -> Result<String, String> {
    if config_json.len() > MAX_SMALL_JSON_BYTES {
        return Err(format!(
            "OMR config JSON exceeds limit: {} bytes",
            config_json.len()
        ));
    }
    let config: acorde_omr::RecognitionConfig =
        serde_json::from_str(config_json).map_err(|e| format!("invalid OMR config JSON: {e}"))?;
    let report = acorde_omr::recognize_png(data, &config).map_err(|e| e.to_string())?;
    serde_json::to_string(&report).map_err(|e| format!("OMR report serialization failed: {e}"))
}

/// Return the version of the browser-facing SVG metadata contract.
#[wasm_bindgen]
pub fn svg_contract_version() -> u32 {
    acorde_render_svg::SVG_CONTRACT_VERSION
}

/// Return the version of the host-neutral glyph resource descriptor contract.
#[wasm_bindgen]
pub fn glyph_resource_contract_version() -> u32 {
    u32::from(acorde_layout::GLYPH_RESOURCE_CONTRACT_VERSION)
}

/// Return the version of the untrusted OMR proposal contract.
#[cfg(feature = "omr")]
#[wasm_bindgen]
pub fn omr_proposal_contract_version() -> u32 {
    acorde_core::OMR_PROPOSAL_CONTRACT_VERSION
}

/// Analyze a bounded PNG image and return a reviewable OMR report as JSON.
///
/// The result includes an editable draft score, a provider-neutral proposal, source geometry, and
/// diagnostics. It never applies a command or writes an MSCZ file. Hosts must build a command plan
/// from the proposal, present any diagnostics for review, and only then use the ordinary
/// `ScoreEngine` and `serialize_mscz` APIs.
#[cfg(feature = "omr")]
#[wasm_bindgen]
pub fn recognize_omr_png(data: &[u8], config_json: &str) -> Result<String, JsValue> {
    recognize_omr_png_json(data, config_json).map_err(js_err)
}

/// Validate and return a host-provided glyph resource descriptor JSON object.
///
/// This checks metadata only; font loading, licensing verification, and embedding remain
/// responsibilities of the consuming host.
#[wasm_bindgen]
pub fn validate_glyph_resource_descriptor(descriptor_json: &str) -> Result<String, JsValue> {
    let descriptor: acorde_layout::GlyphResourceDescriptor = parse_json(
        descriptor_json,
        "glyph resource descriptor",
        MAX_SMALL_JSON_BYTES,
    )?;
    descriptor.validate().map_err(js_err)?;
    serde_json::to_string(&descriptor).map_err(|e| {
        js_err(format!(
            "glyph resource descriptor serialization failed: {e}"
        ))
    })
}

// ── MusicXML ──────────────────────────────────────────────────────────────────

/// Parse a MusicXML string and return the score as a JSON string.
#[cfg(feature = "musicxml")]
#[wasm_bindgen]
pub fn parse_musicxml(xml: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_musicxml(xml).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse MusicXML and render the canonical score directly to SVG.
///
/// This convenience path reuses the documented MusicXML parser and the same SVG renderer as
/// native callers; use `parse_musicxml_report` when source-located import diagnostics are needed.
#[cfg(feature = "musicxml")]
#[wasm_bindgen]
pub fn parse_musicxml_render_svg(xml: &str, options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_musicxml(xml).map_err(js_err)?;
    render_svg_from_json(&score, options_json)
}

/// Parse MusicXML and return an [`acorde_io::ImportReport`] JSON string.
#[cfg(feature = "musicxml")]
#[wasm_bindgen]
pub fn parse_musicxml_report(xml: &str) -> Result<String, JsValue> {
    let report = acorde_io::parse_musicxml_with_report(xml).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Parse a compressed MXL file (byte array) and return the score as a JSON string.
#[cfg(feature = "musicxml")]
#[wasm_bindgen]
pub fn parse_mxl(data: &[u8]) -> Result<String, JsValue> {
    let score = acorde_io::parse_mxl(data).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse a compressed MusicXML (MXL) archive and return an ImportReport JSON string.
#[cfg(feature = "musicxml")]
#[wasm_bindgen]
pub fn parse_mxl_report(data: &[u8]) -> Result<String, JsValue> {
    let report = acorde_io::parse_mxl_with_report(data).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Parse a Guitar Pro 6 (`.gpx`) or 7/8 (`.gp`) file (byte array) and return the score as JSON.
#[cfg(feature = "gp")]
#[wasm_bindgen]
pub fn parse_gp(data: &[u8]) -> Result<String, JsValue> {
    let score = acorde_io::parse_gp(data).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse a Guitar Pro 6/7/8 (`.gpx`/`.gp`) file and return an ImportReport JSON string.
#[cfg(feature = "gp")]
#[wasm_bindgen]
pub fn parse_gp_report(data: &[u8]) -> Result<String, JsValue> {
    let report = acorde_io::parse_gp_with_report(data).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Parse a compressed MusicXML (MXL) archive and render its canonical score directly to SVG.
#[cfg(feature = "musicxml")]
#[wasm_bindgen]
pub fn parse_mxl_render_svg(data: &[u8], options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_mxl(data).map_err(js_err)?;
    render_svg_from_json(&score, options_json)
}

/// Serialize a score (JSON string) to MusicXML.
#[cfg(feature = "musicxml")]
#[wasm_bindgen]
pub fn serialize_musicxml(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    acorde_io::serialize_musicxml(&score).map_err(js_err)
}

/// Serialize a score to MusicXML and return an [`acorde_io::ExportReport`] JSON string.
#[cfg(feature = "musicxml")]
#[wasm_bindgen]
pub fn serialize_musicxml_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_io::serialize_musicxml_with_report(&score).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

// ── MEI ──────────────────────────────────────────────────────────────────────

/// Parse the documented MEI subset and return the score as a JSON string.
#[cfg(feature = "mei")]
#[wasm_bindgen]
pub fn parse_mei(xml: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_mei(xml).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse the documented MEI subset and render the canonical score directly to SVG.
///
/// This convenience path is equivalent to `parse_mei` followed by `render_score_svg`; it does
/// not broaden MEI support or hide source diagnostics from `parse_mei_report`.
#[cfg(feature = "mei")]
#[wasm_bindgen]
pub fn parse_mei_render_svg(xml: &str, options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_mei(xml).map_err(js_err)?;
    render_svg_from_json(&score, options_json)
}

/// Parse the documented MEI subset and return an ImportReport JSON string.
#[cfg(feature = "mei")]
#[wasm_bindgen]
pub fn parse_mei_report(xml: &str) -> Result<String, JsValue> {
    let report = acorde_io::parse_mei_with_report(xml).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Serialize a score to the documented MEI subset.
#[cfg(feature = "mei")]
#[wasm_bindgen]
pub fn serialize_mei(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    acorde_io::serialize_mei(&score).map_err(js_err)
}

/// Serialize a score to MEI and return an ExportReport JSON string.
#[cfg(feature = "mei")]
#[wasm_bindgen]
pub fn serialize_mei_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_io::serialize_mei_with_report(&score).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

// ── MIDI ──────────────────────────────────────────────────────────────────────

/// Parse a MuseScore .mscz ZIP file (byte array) and return the score as a JSON string.
#[wasm_bindgen]
pub fn parse_mscz(data: &[u8]) -> Result<String, JsValue> {
    let score = acorde_io::parse_mscz(data).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse a MuseScore .mscz archive and render its bounded canonical score directly to SVG.
#[wasm_bindgen]
pub fn parse_mscz_render_svg(data: &[u8], options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_mscz(data).map_err(js_err)?;
    render_svg_from_json(&score, options_json)
}

/// Parse a MuseScore .mscz archive and return an ImportReport JSON string.
#[wasm_bindgen]
pub fn parse_mscz_report(data: &[u8]) -> Result<String, JsValue> {
    let report = acorde_io::parse_mscz_with_report(data).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Parse a MuseScore .mscx XML string and return the score as a JSON string.
#[wasm_bindgen]
pub fn parse_mscx(xml: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_mscx(xml).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse a MuseScore .mscx XML document and render its bounded canonical score directly to SVG.
#[wasm_bindgen]
pub fn parse_mscx_render_svg(xml: &str, options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_mscx(xml).map_err(js_err)?;
    render_svg_from_json(&score, options_json)
}

/// Parse a MuseScore .mscx XML document and return an ImportReport JSON string.
#[wasm_bindgen]
pub fn parse_mscx_report(xml: &str) -> Result<String, JsValue> {
    let report = acorde_io::parse_mscx_with_report(xml).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Serialize a score to the deterministic canonical MuseScore MSCX subset.
#[wasm_bindgen]
pub fn serialize_mscx(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    acorde_io::serialize_mscx(&score).map_err(js_err)
}

/// Serialize a score to MSCX and return structured export diagnostics.
#[wasm_bindgen]
pub fn serialize_mscx_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_io::serialize_mscx_with_report(&score).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Serialize a score to a deterministic canonical MuseScore MSCZ archive.
#[wasm_bindgen]
pub fn serialize_mscz(score_json: &str) -> Result<Vec<u8>, JsValue> {
    let score = score_from_json(score_json)?;
    acorde_io::serialize_mscz(&score).map_err(js_err)
}

/// Serialize a score to MSCZ and return structured export diagnostics.
#[wasm_bindgen]
pub fn serialize_mscz_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_io::serialize_mscz_with_report(&score).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Parse a MIDI file (byte array) and return the score as a JSON string.
#[cfg(feature = "midi")]
#[wasm_bindgen]
pub fn parse_midi(data: &[u8]) -> Result<String, JsValue> {
    let score = acorde_io::parse_midi(data).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse MIDI bytes and render the canonical score directly to SVG.
///
/// MIDI notation is necessarily a bounded projection of performance events; this helper does
/// not invent notation semantics that are absent from the MIDI input. Use `parse_midi_report`
/// for source-located conversion diagnostics.
#[cfg(feature = "midi")]
#[wasm_bindgen]
pub fn parse_midi_render_svg(data: &[u8], options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_midi(data).map_err(js_err)?;
    render_svg_from_json(&score, options_json)
}

/// Parse MIDI and return an ImportReport JSON string.
#[cfg(feature = "midi")]
#[wasm_bindgen]
pub fn parse_midi_report(data: &[u8]) -> Result<String, JsValue> {
    let report = acorde_io::parse_midi_with_report(data).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Serialize a score (JSON string) to MIDI bytes (`Uint8Array` in JS).
#[cfg(feature = "midi")]
#[wasm_bindgen]
pub fn serialize_midi(score_json: &str) -> Result<Vec<u8>, JsValue> {
    let score = score_from_json(score_json)?;
    acorde_io::serialize_midi(&score).map_err(js_err)
}

/// Serialize a score to MIDI and return an ExportReport JSON string.
#[cfg(feature = "midi")]
#[wasm_bindgen]
pub fn serialize_midi_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_io::serialize_midi_with_report(&score).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Serialize a region of a score to MIDI bytes.
///
/// Only measures with physical index in `[start_measure, end_measure]` are exported.
/// The MIDI file starts at tick 0 regardless of the region offset.
#[cfg(feature = "midi")]
#[wasm_bindgen]
pub fn serialize_midi_region(
    score_json: &str,
    start_measure: usize,
    end_measure: usize,
) -> Result<Vec<u8>, JsValue> {
    let score = score_from_json(score_json)?;
    acorde_io::serialize_midi_region(&score, (start_measure, end_measure)).map_err(js_err)
}

/// Write the realized performance of a score as MIDI bytes.
///
/// Unlike [`serialize_midi`], which keeps notation for round trips, this plays out ornaments,
/// grace notes, tremolo and arpeggios, and turns bends, slides, glissandi, vibrato, scoops,
/// falls and microtones into pitch-bend messages (RPN range 24 semitones).
///
/// `options_json` is partial `PlaybackOptions` JSON; pass `""` or `"{}"` for the defaults,
/// which play ornaments out in the key (`"realization_profile":"ornament-arpeggio-v2"`).
#[cfg(feature = "midi")]
#[wasm_bindgen]
pub fn serialize_performance_midi(score_json: &str, options_json: &str) -> Result<Vec<u8>, JsValue> {
    let score = score_from_json(score_json)?;
    let mut options = acorde_io::PerformanceMidiOptions::default();
    if !options_json.trim().is_empty() {
        let mut value: serde_json::Value =
            parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
        if let Some(object) = value.as_object_mut() {
            object
                .entry("realization_profile")
                .or_insert_with(|| serde_json::json!("ornament-arpeggio-v2"));
        }
        options.playback = serde_json::from_value(value)
            .map_err(|e| js_err(format!("invalid options: {e}")))?;
    }
    acorde_io::serialize_performance_midi_with_options(&score, &options).map_err(js_err)
}

// ── Playback ──────────────────────────────────────────────────────────────────

/// Compute playback events for a score (JSON string).
///
/// Returns a JSON array of `PlaybackEvent` objects, sorted by `time_beats`.
/// Each event includes: `time_beats`, `time_secs`, `pitch_midi`, `velocity`,
/// `duration_beats`, `duration_secs`, `pedal`, `part_index`.
///
/// `bpm`: override tempo in BPM. Pass `0` to use the score's own tempo.
/// `muted_parts_json`: JSON array of part indices to silence, e.g. `"[0,2]"` or `"[]"`.
#[deprecated(
    since = "0.2.0",
    note = "Use `to_playback_events_ex(score_json, options_json)` instead."
)]
#[allow(deprecated)]
#[wasm_bindgen]
pub fn to_playback_events(
    score_json: &str,
    bpm: u16,
    muted_parts_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let muted_parts: Vec<usize> =
        parse_json(muted_parts_json, "muted_parts", MAX_SMALL_JSON_BYTES)?;
    let options = {
        let mut value = acorde_core::PlaybackOptions::default();
        value.bpm_override = if bpm == 0 { None } else { Some(bpm) };
        value.muted_parts = muted_parts;
        value
    };
    let events = acorde_core::to_playback_events_bounded(&score, &options).map_err(js_err)?;
    serde_json::to_string(&events)
        .map_err(|e| js_err(format!("playback serialization failed: {e}")))
}

/// Extended playback event generator accepting partial or full `PlaybackOptions` JSON.
///
/// Use this instead of [`to_playback_events`] when you need `loop_region` or other
/// options that cannot be expressed via positional parameters.
///
/// Omitted fields use [`acorde_core::PlaybackOptions::default`]. For example,
/// `{"loop_region":[2,5]}` restricts playback while retaining the default tempo,
/// swing, and metronome behavior. `shared_dynamics` and `shared_hairpins` accept
/// arrays of physical note addresses to share individual marks across a part's staves.
#[wasm_bindgen]
pub fn to_playback_events_ex(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let events = acorde_core::to_playback_events_bounded(&score, &options).map_err(js_err)?;
    serde_json::to_string(&events)
        .map_err(|e| js_err(format!("playback serialization failed: {e}")))
}

/// Playback as the JSON `@tonejs/midi` reads with `Midi.fromJSON`, one track per part,
/// channel and program. `options_json` is partial `PlaybackOptions` JSON.
#[wasm_bindgen]
pub fn to_tone_midi_json(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let events = acorde_core::to_playback_events_bounded(&score, &options).map_err(js_err)?;
    serde_json::to_string(&acorde_core::to_tone_midi_json(&events))
        .map_err(|e| js_err(format!("playback serialization failed: {e}")))
}

/// Opt-in shared-unison playback. Each result contains one event and its source note addresses.
#[wasm_bindgen]
pub fn to_playback_events_shared_unisons(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions = parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let events = acorde_core::to_playback_events_bounded(&score, &options).map_err(js_err)?;
    serde_json::to_string(&acorde_core::coalesce_shared_unisons(events))
        .map_err(|e| js_err(format!("playback serialization failed: {e}")))
}

/// Build the provider-neutral offline-render timing manifest as JSON.
///
/// This produces semantic scheduling data only; audio synthesis, sample assets and
/// encoding remain responsibilities of the calling host.
#[wasm_bindgen]
pub fn build_offline_render_manifest(
    score_json: &str,
    options_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let request: acorde_core::OfflineRenderRequest = parse_json(
        request_json,
        "offline render request",
        MAX_OPTIONS_JSON_BYTES,
    )?;
    let manifest =
        acorde_core::build_offline_render_manifest(&score, &options, &request).map_err(js_err)?;
    serde_json::to_string(&manifest)
        .map_err(|e| js_err(format!("offline render manifest serialization failed: {e}")))
}

/// Validate a persisted provider-neutral offline-render manifest.
///
/// Hosts can call this after transport or storage, before handing the schedule
/// to a synthesizer. It does not decode audio assets or invoke a provider.
#[wasm_bindgen]
pub fn validate_offline_render_manifest(manifest_json: &str) -> Result<(), JsValue> {
    let manifest: acorde_core::OfflineRenderManifest = parse_json(
        manifest_json,
        "offline render manifest",
        MAX_LAYOUT_JSON_BYTES,
    )?;
    manifest.validate().map_err(js_err)
}

/// Extract a versioned, host-neutral score fragment as JSON.
///
/// Selections are JSON-encoded `ScoreFragmentSelection` values. Clipboard
/// transport and pasteboard access remain responsibilities of the calling host.
#[wasm_bindgen]
pub fn extract_score_fragment(score_json: &str, selections_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let selections: Vec<acorde_core::ScoreFragmentSelection> = parse_json(
        selections_json,
        "score fragment selections",
        MAX_SMALL_JSON_BYTES,
    )?;
    let fragment = acorde_core::extract_score_fragment(&score, &selections).map_err(js_err)?;
    serde_json::to_string(&fragment)
        .map_err(|e| js_err(format!("score fragment serialization failed: {e}")))
}

/// Compare a host/backend playback event trace with an expected trace.
///
/// `expected_json` is normally produced by `to_playback_events_ex`; `actual_json` is supplied
/// by the browser host after scheduling. The result compares event identity and timing only;
/// Web Audio/device latency and rendered audio remain outside the WASM contract.
#[wasm_bindgen]
pub fn compare_playback_timing(
    expected_json: &str,
    actual_json: &str,
    tolerance_json: &str,
) -> Result<String, JsValue> {
    let expected: Vec<acorde_core::PlaybackEvent> =
        parse_json(expected_json, "expected playback", MAX_SCORE_JSON_BYTES)?;
    let actual: Vec<acorde_core::PlaybackEvent> =
        parse_json(actual_json, "actual playback", MAX_SCORE_JSON_BYTES)?;
    let tolerance: acorde_core::PlaybackTimingTolerance =
        parse_json(tolerance_json, "playback tolerance", MAX_SMALL_JSON_BYTES)?;
    let report =
        acorde_core::compare_playback_timing(&expected, &actual, &tolerance).map_err(js_err)?;
    serde_json::to_string(&report)
        .map_err(|e| js_err(format!("playback comparison serialization failed: {e}")))
}

/// A built-in SF2 synthesizer that plays a score in the browser.
///
/// It renders the same schedule as `acorde audio-render --full-sf2`: dynamics, articulations,
/// pedal, tempo changes, played-out ornaments, and bends, slides, glissandi and vibrato as pitch
/// motion. Call [`ScoreSynth::render`] from an audio callback (the npm package's
/// `acorde-wasm/player` does this with Web Audio) and [`ScoreSynth::seek_secs`] to jump.
#[cfg(feature = "soundfont")]
#[wasm_bindgen]
pub struct ScoreSynth {
    player: acorde_soundfont::ScheduledSynth,
    /// (start seconds, end seconds, note address) of every sounding event.
    notes: Vec<(f64, f64, acorde_core::NoteAddr)>,
    /// Beats per measure and seconds per beat at the start, for a count-in.
    count_in: (u8, f64),
}

#[cfg(feature = "soundfont")]
impl ScoreSynth {
    fn frame_at(&self, seconds: f64) -> usize {
        (seconds.max(0.0) * f64::from(self.player.sample_rate())).round() as usize
    }
}

#[cfg(feature = "soundfont")]
#[wasm_bindgen]
impl ScoreSynth {
    /// Prepare a score for playback with an SF2 SoundFont (`Uint8Array`).
    ///
    /// `options_json` is partial `PlaybackOptions` JSON (`""` for defaults; ornaments are played
    /// out in the key unless `realization_profile` says otherwise). `sample_rate` must be the
    /// audio context's rate, 16,000–192,000 Hz.
    #[wasm_bindgen(constructor)]
    pub fn new(
        score_json: &str,
        options_json: &str,
        soundfont: &[u8],
        sample_rate: u32,
    ) -> Result<ScoreSynth, JsValue> {
        if soundfont.len() > MAX_SOUNDFONT_BYTES {
            return Err(js_err(format!(
                "SoundFont exceeds limit: {} bytes",
                soundfont.len()
            )));
        }
        let score = score_from_json(score_json)?;
        let mut value: serde_json::Value = if options_json.trim().is_empty() {
            serde_json::json!({})
        } else {
            parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?
        };
        if let Some(object) = value.as_object_mut() {
            object
                .entry("realization_profile")
                .or_insert_with(|| serde_json::json!("ornament-arpeggio-v2"));
        }
        let options: acorde_core::PlaybackOptions =
            serde_json::from_value(value).map_err(|e| js_err(format!("invalid options: {e}")))?;
        let mut request = acorde_core::OfflineRenderRequest::default();
        request.sample_rate_hz = sample_rate;
        request.channels = 2;
        request.release_tail_millis = 1_000;
        let manifest = acorde_core::build_offline_render_manifest(&score, &options, &request)
            .map_err(js_err)?;
        let player = acorde_soundfont::ScheduledSynth::new(&manifest, soundfont)
            .map_err(|error| js_err(format!("cannot prepare synthesis: {error}")))?;
        let notes = manifest
            .events
            .iter()
            .filter_map(|event| {
                event.source.clone().map(|source| {
                    (
                        event.time_secs,
                        event.time_secs + event.duration_secs,
                        source,
                    )
                })
            })
            .collect();
        let beat = f64::from(score.settings.time_signature.denominator.max(1));
        let bpm = f64::from(
            options
                .bpm_override
                .unwrap_or(score.settings.tempo_bpm)
                .max(1),
        ) * options.tempo_multiplier.max(0.01);
        let count_in = (
            score.settings.time_signature.numerator,
            60.0 / bpm * 4.0 / beat,
        );
        Ok(ScoreSynth {
            player,
            notes,
            count_in,
        })
    }

    /// Render the next frames into two `Float32Array` channel buffers of equal length and
    /// return how many frames were written; `0` once playback has ended.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) -> usize {
        self.player.render(left, right)
    }

    /// Jump to `seconds` from the start.
    pub fn seek_secs(&mut self, seconds: f64) {
        let frame = self.frame_at(seconds);
        self.player.seek(frame);
    }

    /// Set the playback speed, 0.25–4 (1.0 is the written tempo). Pitch does not change.
    pub fn set_rate(&mut self, rate: f64) {
        self.player.set_rate(rate);
    }

    /// Play only `start_secs..end_secs`; `end_secs <= start_secs` restores the whole score.
    pub fn set_range_secs(&mut self, start_secs: f64, end_secs: f64) {
        let range = (end_secs > start_secs)
            .then(|| (self.frame_at(start_secs), self.frame_at(end_secs)));
        self.player.set_range(range);
    }

    /// Start the range (or the whole score) again when it ends.
    pub fn set_looping(&mut self, looping: bool) {
        self.player.set_looping(looping);
    }

    /// Set the velocity gain of one part, by part index; 0 mutes it.
    pub fn set_part_gain(&mut self, part: usize, gain: f32) {
        self.player.set_part_gain(part, gain);
    }

    /// Set the gain of metronome clicks (enabled with the `metronome` option).
    pub fn set_metronome_gain(&mut self, gain: f32) {
        self.player.set_metronome_gain(gain);
    }

    /// Seconds from the start of the next frame `render` produces.
    pub fn position_secs(&self) -> f64 {
        self.player.position() as f64 / f64::from(self.player.sample_rate())
    }

    /// Beats in the first measure, for a count-in.
    pub fn count_in_beats(&self) -> u8 {
        self.count_in.0
    }

    /// Seconds per beat of the first measure at playback rate 1.
    pub fn count_in_beat_secs(&self) -> f64 {
        self.count_in.1
    }

    /// Total length in seconds, including a one-second release tail.
    pub fn duration_secs(&self) -> f64 {
        self.player.frames() as f64 / f64::from(self.player.sample_rate())
    }

    /// Master volume; 1.0 is the default.
    pub fn set_master_volume(&mut self, volume: f32) {
        self.player.set_master_volume(volume);
    }

    /// Note addresses (`part:staff:measure:voice:note`) sounding at `seconds`, as a JSON array,
    /// for highlighting the score while it plays.
    pub fn sounding_notes_json(&self, seconds: f64) -> String {
        let mut addresses: Vec<String> = self
            .notes
            .iter()
            .filter(|(start, end, _)| *start <= seconds && seconds < *end)
            .map(|(_, _, source)| {
                format!(
                    "{}:{}:{}:{}:{}",
                    source.part, source.staff, source.measure, source.voice, source.note
                )
            })
            .collect();
        addresses.dedup();
        serde_json::to_string(&addresses).unwrap_or_else(|_| "[]".to_owned())
    }
}

/// Load a bounded SF2/SF3 asset and return one deterministic preset-zone snapshot as JSON.
///
/// Zone metadata is provider-neutral; decoding, synthesis, and licensed sample ownership stay
/// with the host. `bank` and `program` select the preset whose materialized zones are returned.
#[cfg(feature = "soundfont")]
#[wasm_bindgen]
pub fn soundfont_preset_snapshot(
    data: &[u8],
    provider_version: &str,
    bank: u16,
    program: u16,
) -> Result<String, JsValue> {
    if data.len() > MAX_SOUNDFONT_BYTES {
        return Err(js_err(format!(
            "SoundFont exceeds limit: {} bytes",
            data.len()
        )));
    }
    let materialized = acorde_soundfont::load_materialized(data, provider_version)
        .map_err(|error| js_err(format!("SoundFont load failed: {error}")))?;
    let snapshot = materialized
        .snapshot_for_preset(bank, program)
        .map_err(|error| js_err(format!("SoundFont preset snapshot failed: {error}")))?;
    serde_json::to_string(&snapshot)
        .map_err(|error| js_err(format!("SoundFont snapshot serialization failed: {error}")))
}

/// Project scheduled playback events onto authored tablature positions.
///
/// The result contains string/fret assignments and explicit diagnostics for missing positions,
/// invalid strings, unavailable tuning, or pitch mismatches. No position is invented here.
#[wasm_bindgen]
pub fn project_tablature_performance(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let report = acorde_core::project_tablature_performance(&score, &options).map_err(js_err)?;
    serde_json::to_string(&report)
        .map_err(|e| js_err(format!("tablature projection serialization failed: {e}")))
}

/// Verify authored tablature through the canonical score JSON round-trip.
#[wasm_bindgen]
pub fn tablature_round_trip_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_core::tablature_round_trip_report(&score).map_err(js_err)?;
    serde_json::to_string(&report)
        .map_err(|e| js_err(format!("tablature round-trip serialization failed: {e}")))
}

/// Map `elapsed_secs` to a `PlaybackPosition` JSON object (`{measure_index, beat}`).
///
/// Returns JSON `null` when `elapsed_secs` is negative or past the end of the score.
/// Pass the same `options_json` used for `to_playback_events_ex` for consistency.
#[wasm_bindgen]
pub fn compute_playback_position(
    score_json: &str,
    options_json: &str,
    elapsed_secs: f64,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::PlaybackOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let pos = acorde_core::compute_playback_position(&score, &options, elapsed_secs);
    serde_json::to_string(&pos).map_err(|e| js_err(format!("position serialization failed: {e}")))
}

// ── Layout ────────────────────────────────────────────────────────────────────

/// Compute layout for a score (JSON string) and return the result as a JSON string.
///
/// `measures_per_row` defaults to 4 when 0 is passed.
/// `concert_pitch` when true populates `concert_key_overrides` in the result.
#[deprecated(since = "0.2.0", note = "use compute_layout_ex instead")]
#[allow(deprecated)]
#[wasm_bindgen]
pub fn compute_layout(
    score_json: &str,
    measures_per_row: usize,
    concert_pitch: bool,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let per_row = if measures_per_row == 0 {
        4
    } else {
        measures_per_row
    };
    let config = acorde_layout::LayoutConfig {
        measures_per_row: per_row,
        concert_pitch,
        first_row_measures: None,
    };
    let result = acorde_layout::compute_layout(&score, &config);
    serde_json::to_string(&result).map_err(|e| js_err(format!("layout serialization failed: {e}")))
}

/// Compute layout with a full JSON [`LayoutConfig`].
///
/// Config example: `{"measures_per_row":4,"concert_pitch":false,"first_row_measures":3}`
/// Use this instead of `compute_layout` when you need `first_row_measures`.
#[wasm_bindgen]
pub fn compute_layout_ex(score_json: &str, config_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_layout::LayoutConfig =
        parse_json(config_json, "config", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_layout::compute_layout(&score, &config);
    serde_json::to_string(&result).map_err(|e| js_err(format!("layout serialization failed: {e}")))
}

/// Compute the host-neutral physical print layout for a score.
///
/// `config_json` is a serialized [`acorde_layout::PrintConfig`]. The returned
/// [`acorde_layout::PrintLayoutResult`] contains millimetre page/system geometry and metadata;
/// it does not emit PDF, load fonts, or access printer APIs.
#[wasm_bindgen]
pub fn compute_print_layout(score_json: &str, config_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_layout::PrintConfig =
        parse_json(config_json, "print config", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_layout::compute_print_layout(&score, &config).map_err(js_err)?;
    serde_json::to_string(&result)
        .map_err(|e| js_err(format!("print layout serialization failed: {e}")))
}

/// Reflow an extracted part around written rests and report short page turns.
#[wasm_bindgen]
pub fn plan_part_page_turns(score_json: &str, config_json: &str, bpm: u16, minimum_ms: u32) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config = parse_json(config_json, "print config", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_layout::plan_part_page_turns(&score, &config, bpm, minimum_ms).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

/// Compute the host-neutral physical print layout for one named linked score view.
///
/// View-local measure capacity and explicit system/page boundaries are applied without
/// changing the canonical score JSON.
#[wasm_bindgen]
pub fn compute_print_layout_for_view(
    score_json: &str,
    config_json: &str,
    view_id: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_layout::PrintConfig =
        parse_json(config_json, "print config", MAX_OPTIONS_JSON_BYTES)?;
    let result =
        acorde_layout::compute_print_layout_for_view(&score, &config, view_id).map_err(js_err)?;
    serde_json::to_string(&result)
        .map_err(|e| js_err(format!("view print layout serialization failed: {e}")))
}

/// Render the exact pages of a previously computed and validated print layout as SVG strings.
/// Returns a JSON array in page order. System breaks are taken from the supplied layout.
#[wasm_bindgen]
pub fn render_print_page_svgs(score_json: &str, layout_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let layout: acorde_layout::PrintLayoutResult =
        parse_json(layout_json, "print layout", MAX_LAYOUT_JSON_BYTES)?;
    let pages = acorde_render_svg::render_print_page_svgs(&score, &layout).map_err(js_err)?;
    serde_json::to_string(&pages)
        .map_err(|error| js_err(format!("print page SVG serialization failed: {error}")))
}

/// Measure supplied font bytes, choose physical systems and return their outlined SVG pages.
/// The JSON contains `layout`, `pages`, `staff_space_mm` and `measurements`.
/// Available with the opt-in `measured-print` feature; requires print scale 1.0.
#[cfg(feature = "measured-print")]
#[wasm_bindgen]
pub fn engrave_print_pages(
    score_json: &str,
    config_json: &str,
    font_bytes: &[u8],
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_layout::PrintConfig =
        parse_json(config_json, "print config", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_render_svg::engrave_print_pages(&score, &config, font_bytes).map_err(js_err)?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("measured print serialization failed: {error}")))
}

/// Export page-scoped semantic render trees using the same print configuration.
///
/// The result carries canonical score addresses for notes/rests plus page-owned
/// spanner and publication nodes; PDF/SVG encoding remains host-owned.
#[wasm_bindgen]
pub fn export_page_render_trees(score_json: &str, config_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_layout::PrintConfig =
        parse_json(config_json, "print config", MAX_OPTIONS_JSON_BYTES)?;
    let layout = acorde_layout::compute_print_layout(&score, &config).map_err(js_err)?;
    let trees = layout.export_page_render_trees(&score).map_err(js_err)?;
    serde_json::to_string(&trees)
        .map_err(|e| js_err(format!("page render tree serialization failed: {e}")))
}

/// Validate serialized page render trees against canonical score addresses.
#[wasm_bindgen]
pub fn validate_page_render_trees(score_json: &str, trees_json: &str) -> Result<(), JsValue> {
    let score = score_from_json(score_json)?;
    let trees: Vec<acorde_layout::PageRenderTree> =
        parse_json(trees_json, "page render trees", MAX_LAYOUT_JSON_BYTES)?;
    for tree in &trees {
        tree.validate(&score).map_err(js_err)?;
    }
    Ok(())
}

/// Export page-scoped semantic nodes for one named linked score view.
#[wasm_bindgen]
pub fn export_page_render_trees_for_view(
    score_json: &str,
    config_json: &str,
    view_id: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_layout::PrintConfig =
        parse_json(config_json, "print config", MAX_OPTIONS_JSON_BYTES)?;
    let layout =
        acorde_layout::compute_print_layout_for_view(&score, &config, view_id).map_err(js_err)?;
    let trees = layout
        .export_page_render_trees_for_view(&score, view_id)
        .map_err(js_err)?;
    serde_json::to_string(&trees)
        .map_err(|e| js_err(format!("page render tree serialization failed: {e}")))
}

// ── SVG rendering ────────────────────────────────────────────────────────────

/// Inspect SVG renderer capability boundaries and return source-located issues as JSON.
///
/// Browser hosts can call this before requesting SVG to present unsupported notation clearly.
#[wasm_bindgen]
pub fn render_preflight(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let issues = acorde_render_svg::render_preflight(&score);
    serde_json::to_string(&issues)
        .map_err(|e| js_err(format!("render preflight serialization failed: {e}")))
}

/// Render a score (JSON string) to an SVG string.
///
/// `options_json` is a (partial) [`acorde_render_svg::SvgRenderOptions`] JSON object, e.g.
/// `{"width":900,"staff_size":24,"measures_per_system":4,"interactive":true}` — every field
/// has a default, so `"{}"` renders with defaults. An optional `staff_gap` in staff spaces
/// uses the native [`acorde_render_svg::SvgRenderConfig`] path. Set
/// `"auto_beam_unmarked":true` to display meter-aware beams for unmarked short notes.
/// The four-field Rust options
/// struct remains source-compatible.
#[wasm_bindgen]
pub fn render_score_svg(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    render_svg_from_json(&score, options_json)
}

/// Render the first measures of a score (JSON string) as a small, single-system SVG preview.
///
/// `options_json` is a (partial) [`acorde_render_svg::PreviewOptions`] JSON object, e.g.
/// `{"measures":4,"width":480,"staff_size":8}`; `"{}"` renders the first four measures at
/// 480 px. Other fields: `measures_per_system` (default: every previewed measure on one
/// system), `show_title` (keep score-level text, default `false`) and `interactive`
/// (default `false`).
#[wasm_bindgen]
pub fn render_score_preview_svg(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    render_preview_from_json(&score, options_json)
}

/// Parse ABC Notation and render a small SVG preview of its first measures.
///
/// See [`render_score_preview_svg`] for `options_json`.
#[wasm_bindgen]
pub fn parse_abc_preview_svg(text: &str, options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_abc(text).map_err(js_err)?;
    render_preview_from_json(&score, options_json)
}

/// Parse a MuseScore .mscz archive and render a small SVG preview of its first measures.
///
/// See [`render_score_preview_svg`] for `options_json`.
#[wasm_bindgen]
pub fn parse_mscz_preview_svg(data: &[u8], options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_mscz(data).map_err(js_err)?;
    render_preview_from_json(&score, options_json)
}

/// Parse MusicXML and render a small SVG preview of its first measures.
///
/// See [`render_score_preview_svg`] for `options_json`.
#[cfg(feature = "musicxml")]
#[wasm_bindgen]
pub fn parse_musicxml_preview_svg(xml: &str, options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_musicxml(xml).map_err(js_err)?;
    render_preview_from_json(&score, options_json)
}

/// Parse compressed MusicXML (.mxl bytes) and render a small SVG preview of its first measures.
///
/// See [`render_score_preview_svg`] for `options_json`.
#[cfg(feature = "musicxml")]
#[wasm_bindgen]
pub fn parse_mxl_preview_svg(data: &[u8], options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_mxl(data).map_err(js_err)?;
    render_preview_from_json(&score, options_json)
}

/// Parse MIDI bytes and render a small SVG preview of its first measures.
///
/// See [`render_score_preview_svg`] for `options_json`.
#[cfg(feature = "midi")]
#[wasm_bindgen]
pub fn parse_midi_preview_svg(data: &[u8], options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_midi(data).map_err(js_err)?;
    render_preview_from_json(&score, options_json)
}

/// Render a score using a layout computed by [`compute_layout_ex`].
#[wasm_bindgen]
pub fn render_score_svg_with_layout(
    score_json: &str,
    layout_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let layout: acorde_layout::LayoutResult =
        parse_json(layout_json, "layout", MAX_LAYOUT_JSON_BYTES)?;
    let (options, config) = svg_render_options(options_json)?;
    if let Some(config) = config {
        acorde_render_svg::render_svg_with_layout_config(
            &score,
            &layout,
            &config,
        )
        .map_err(js_err)
    } else {
        acorde_render_svg::render_svg_with_layout(&score, &layout, &options).map_err(js_err)
    }
}

/// Render one system row from a precomputed layout. `row` is zero-based.
#[wasm_bindgen]
pub fn render_score_svg_row(
    score_json: &str,
    layout_json: &str,
    row: usize,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let layout: acorde_layout::LayoutResult =
        parse_json(layout_json, "layout", MAX_LAYOUT_JSON_BYTES)?;
    let (options, config) = svg_render_options(options_json)?;
    if let Some(config) = config {
            let mut subset = layout.clone();
            subset.rows = vec![
                layout
                    .rows
                    .get(row)
                    .cloned()
                    .ok_or_else(|| js_err(format!("invalid row: {row}")))?,
            ];
            acorde_render_svg::render_svg_with_layout_config(
                &score,
                &subset,
                &config,
            )
            .map_err(js_err)
    } else {
        acorde_render_svg::render_svg_row(&score, &layout, row, &options).map_err(js_err)
    }
}

/// Return deterministic SVG dimensions and NoteAddr-keyed hit-test bounds.
#[wasm_bindgen]
pub fn render_score_metadata(
    score_json: &str,
    layout_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let layout: acorde_layout::LayoutResult =
        parse_json(layout_json, "layout", MAX_LAYOUT_JSON_BYTES)?;
    let (options, config) = svg_render_options(options_json)?;
    let metadata = if let Some(config) = config {
        acorde_render_svg::render_svg_metadata_with_config(
            &score,
            &layout,
            &config,
        )
        .map_err(js_err)?
    } else {
        acorde_render_svg::render_svg_metadata(&score, &layout, &options).map_err(js_err)?
    };
    serde_json::to_string(&metadata)
        .map_err(|e| js_err(format!("metadata serialization failed: {e}")))
}

// ── GM lookup ─────────────────────────────────────────────────────────────────

/// Return the General MIDI Level 1 program name for a 0-based program number.
/// Returns `"Unknown"` for values >= 128.
#[wasm_bindgen]
pub fn gm_program_name(program: u8) -> String {
    acorde_core::program_name(program).to_string()
}

/// Return the General MIDI percussion instrument name for a MIDI note number (35–81).
/// Returns `"Unknown Drum"` outside the standard range.
#[wasm_bindgen]
pub fn gm_drum_name(note: u8) -> String {
    acorde_core::drum_name(note).to_string()
}

// ── ABC ───────────────────────────────────────────────────────────────────────

/// Parse an ABC Notation string and return the score as JSON.
#[wasm_bindgen]
pub fn parse_abc(text: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_abc(text).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse ABC Notation and render the canonical score directly to SVG.
///
/// This convenience path reuses the documented ABC parser and the same SVG renderer as native
/// callers; use `parse_abc_report` when source-located import diagnostics are required.
#[wasm_bindgen]
pub fn parse_abc_render_svg(text: &str, options_json: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_abc(text).map_err(js_err)?;
    render_svg_from_json(&score, options_json)
}

/// Parse ABC Notation and return an ImportReport JSON string.
#[wasm_bindgen]
pub fn parse_abc_report(text: &str) -> Result<String, JsValue> {
    let report = acorde_io::parse_abc_with_report(text).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Serialize a score (JSON string) to ABC Notation.
#[wasm_bindgen]
pub fn serialize_abc(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    acorde_io::serialize_abc(&score).map_err(js_err)
}

/// Serialize a score to ABC Notation and return an ExportReport JSON string.
#[wasm_bindgen]
pub fn serialize_abc_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_io::serialize_abc_with_report(&score).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

// ── Score operations ──────────────────────────────────────────────────────────

/// Validate a score. Returns a JSON `ValidationReport` with `errors` and `warnings` arrays.
#[wasm_bindgen]
pub fn validate_score(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_core::validate(&score);
    serde_json::to_string(&report)
        .map_err(|e| js_err(format!("validation serialization failed: {e}")))
}

/// Transpose all notes in a score by `semitones` (positive = up).
#[wasm_bindgen]
pub fn transpose_score(score_json: &str, semitones: i8) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let transposed = acorde_core::transpose_checked(&score, semitones).map_err(js_err)?;
    score_to_json(&transposed)
}

/// Assign deterministic string/fret positions to eligible tablature notes.
///
/// Existing positions, rests, chords, and notes outside the configured 0–24 fret
/// range are preserved unchanged. Returns the updated score JSON.
#[wasm_bindgen]
pub fn assign_tablature_positions(score_json: &str) -> Result<String, JsValue> {
    let mut score = score_from_json(score_json)?;
    acorde_core::assign_tablature_positions(&mut score);
    score_to_json(&score)
}

/// Select one authored fingering candidate without modifying the score.
///
/// `policy` accepts `source-order`, `lowest`, or `highest`. The result is a
/// JSON number, or `null` when the addressed note has no fingering candidates.
#[wasm_bindgen]
pub fn select_fingering(
    score_json: &str,
    part: usize,
    staff: usize,
    measure: usize,
    voice: usize,
    note: usize,
    policy: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let policy = match policy {
        "source-order" | "source" => acorde_core::FingeringSelectionPolicy::SourceOrder,
        "lowest" | "lowest-number" => acorde_core::FingeringSelectionPolicy::LowestNumber,
        "highest" | "highest-number" => acorde_core::FingeringSelectionPolicy::HighestNumber,
        _ => {
            return Err(js_err(
                "unknown fingering policy; expected source-order, lowest, or highest",
            ));
        }
    };
    let addressed_note = score
        .parts
        .get(part)
        .and_then(|part_value| part_value.staves.get(staff))
        .and_then(|staff_value| staff_value.measures.get(measure))
        .and_then(|measure_value| measure_value.voices.get(voice))
        .and_then(|voice_value| voice_value.get(note))
        .ok_or_else(|| js_err("fingering note address is out of range"))?;
    let selected = addressed_note.select_fingering(policy);
    serde_json::to_string(&selected)
        .map_err(|e| js_err(format!("fingering selection serialization failed: {e}")))
}

/// Extract a single part (0-based) from a score.
#[wasm_bindgen]
pub fn extract_part(score_json: &str, part_index: usize) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let extracted = score
        .extract_part_checked(part_index)
        .map_err(|err| match err {
            acorde_core::Error::PartNotFound(_) => {
                js_err(format!("part index {part_index} out of range"))
            }
            other => js_err(other),
        })?;
    score_to_json(&extracted)
}

/// Merge two scores: append parts of `score_b` into `score_a`.
#[wasm_bindgen]
pub fn merge_scores(score_a_json: &str, score_b_json: &str) -> Result<String, JsValue> {
    let a = score_from_json(score_a_json)?;
    let b = score_from_json(score_b_json)?;
    let merged = a.merge_checked(&b).map_err(js_err)?;
    score_to_json(&merged)
}

/// Compute the diff between two scores. Returns a JSON array of `ScoreChange` objects.
#[wasm_bindgen]
pub fn diff_scores(score_a_json: &str, score_b_json: &str) -> Result<String, JsValue> {
    let a = score_from_json(score_a_json)?;
    let b = score_from_json(score_b_json)?;
    let changes = acorde_core::diff(&a, &b);
    serde_json::to_string(&changes).map_err(|e| js_err(format!("diff serialization failed: {e}")))
}

/// Compare independently parsed scores by written musical position. Returns note addresses,
/// added/removed/modified classifications, changed fields and alignment diagnostics.
/// Existing structural diff and patch operations are unchanged.
#[wasm_bindgen]
pub fn compare_musical_positions(
    reference_json: &str,
    current_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let reference = score_from_json(reference_json)?;
    let current = score_from_json(current_json)?;
    let options: acorde_core::MusicalComparisonOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::compare_musical_positions(&reference, &current, &options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("musical comparison serialization failed: {error}")))
}

/// Compare two canonical score JSON values and return score and analysis gate status.
///
/// This is intentionally limited to canonical score inputs. Import/export diagnostics belong
/// to the format-specific `*_report` APIs and are not inferred here.
#[wasm_bindgen]
pub fn compatibility_report(score_a_json: &str, score_b_json: &str) -> Result<String, JsValue> {
    let a = score_from_json(score_a_json)?;
    let b = score_from_json(score_b_json)?;
    let changes = acorde_core::diff(&a, &b);
    let analysis_a = acorde_analysis::analyze_score(&a);
    let analysis_b = acorde_analysis::analyze_score(&b);
    let analysis_diff = acorde_analysis::diff_analysis(&analysis_a, &analysis_b);
    let report = serde_json::json!({
        "schema_version": 1,
        "change_count": changes.len(),
        "semantic_equivalent": changes.is_empty(),
        "analysis_changed_categories": analysis_diff.changed_categories,
        "analysis_equivalent": analysis_diff.is_empty(),
        "lossless": changes.is_empty(),
        "changes": changes,
    });
    serde_json::to_string(&report)
        .map_err(|e| js_err(format!("compatibility report serialization failed: {e}")))
}

/// Compute portable patch operations between two scores. The returned JSON array can be stored,
/// transmitted, and applied later with [`apply_score_patch`].
#[wasm_bindgen]
pub fn score_patch(score_a_json: &str, score_b_json: &str) -> Result<String, JsValue> {
    let a = score_from_json(score_a_json)?;
    let b = score_from_json(score_b_json)?;
    let patches = acorde_core::score_patch(&a, &b);
    serde_json::to_string(&patches).map_err(|e| js_err(format!("patch serialization failed: {e}")))
}

/// Apply a JSON array produced by [`score_patch`] to a score and return the patched score JSON.
/// The input score is never modified.
#[wasm_bindgen]
pub fn apply_score_patch(score_json: &str, patches_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let patches: Vec<acorde_core::ScorePatch> = serde_json::from_str(patches_json)
        .map_err(|e| js_err(format!("invalid score patch JSON: {e}")))?;
    let patched = acorde_core::apply_patch(&score, &patches).map_err(js_err)?;
    score_to_json(&patched)
}

/// Apply one JSON-encoded core command to a validated score without mutating the input.
///
/// The result is `{ "score": <score>, "hint": <change hint> }`, allowing stateless browser
/// adapters to keep their own snapshot/history boundary while reusing the same checked command
/// engine as the stateful [`ScoreEngine`] class. This is intentionally a single-command boundary;
/// callers needing one undo entry for several edits should use the stateful class or a core batch
/// command.
#[wasm_bindgen]
pub fn apply_score_command(score_json: &str, command_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let command: Command = parse_json(command_json, "command", MAX_SMALL_JSON_BYTES)?;
    let mut engine = acorde_core::ScoreEngine::new();
    engine.try_replace_score(score).map_err(js_err)?;
    let hint = engine.apply(command).map_err(js_err)?;
    serde_json::to_string(&serde_json::json!({
        "score": engine.score,
        "hint": hint,
    }))
    .map_err(|e| js_err(format!("command result serialization failed: {e}")))
}

/// Preview a structural command without changing the supplied score.
///
/// The returned `StructuralChangePlan` reports whether the command can apply,
/// affected note addresses, resulting voice structure, and conflict or
/// validation diagnostics. Only score-structural commands are accepted.
#[wasm_bindgen]
pub fn plan_structural_change(score_json: &str, command_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let command: Command = parse_json(command_json, "command", MAX_SMALL_JSON_BYTES)?;
    let plan = acorde_core::plan_structural_change(&score, &command).map_err(js_err)?;
    serde_json::to_string(&plan)
        .map_err(|e| js_err(format!("structural change plan serialization failed: {e}")))
}

/// Compute statistics for a score (JSON string).
///
/// Returns a `ScoreStats` JSON object with fields:
/// `measure_count`, `note_count`, `rest_count`, `part_count`, `estimated_duration_secs`.
#[wasm_bindgen]
pub fn score_statistics(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let stats = score.statistics();
    serde_json::to_string(&stats)
        .map_err(|e| js_err(format!("statistics serialization failed: {e}")))
}

// ── Explainable analysis ─────────────────────────────────────────────────────

/// Analyze chord labels, adjacent melodic intervals, and major/minor key candidates.
///
/// Every result includes stable `NoteAddr` evidence and a rule identifier. Key estimation
/// preserves all tied best candidates rather than inventing a single answer.
#[wasm_bindgen]
pub fn analyze_score(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let analysis = acorde_analysis::analyze_score(&score);
    serde_json::to_string(&analysis)
        .map_err(|e| js_err(format!("analysis serialization failed: {e}")))
}

/// Locate written two-voice quartets across parts and bar lines as JSON.
///
/// The result has the same `score_fingerprint` and `quartets` fields as the
/// `acorde analyze-voice-leading` CLI command.
#[wasm_bindgen]
pub fn analyze_voice_leading_quartets(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let report = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "quartets": acorde_analysis::analyze_voice_leading_quartets(&score),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("voice-leading serialization failed: {error}")))
}

/// Read every sounding slice as a Roman numeral as JSON.
///
/// `key` is a key name such as `f# minor` (empty for the Aarden-Essen
/// estimate of the whole score); `local_radius` ≥ 0 estimates a key per
/// measure instead and is ignored when `key` is given. The result has the
/// same `score_fingerprint` and `roman_numerals` fields as the
/// `acorde analyze-roman` CLI command.
#[wasm_bindgen]
pub fn analyze_roman_numerals(
    score_json: &str,
    key: &str,
    local_radius: i32,
    prefer_secondary_dominants: bool,
) -> Result<String, JsValue> {
    use acorde_analysis::{RomanKeySource, SpelledKey};
    let source = if !key.trim().is_empty() {
        RomanKeySource::Fixed(
            SpelledKey::parse(key).ok_or_else(|| js_err(format!("unrecognized key name: {key}")))?,
        )
    } else if let Ok(radius) = usize::try_from(local_radius) {
        RomanKeySource::Local(radius)
    } else {
        RomanKeySource::Global
    };
    let score = validated_score_from_json(score_json)?;
    let report = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "roman_numerals": acorde_analysis::analyze_roman_numerals(&score, &source, prefer_secondary_dominants),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("roman numeral serialization failed: {error}")))
}

/// Realize a Roman numeral figure (`V65/V`, `It6`) in a key (`C major`,
/// `f# minor`) as JSON with `pitches` (such as `F#5`), `root`,
/// `scale_degree`, `roman_numeral` and `secondary_key`, as music21's
/// `RomanNumeral(figure, key)` does.
#[wasm_bindgen]
pub fn realize_roman_numeral(figure: &str, key: &str) -> Result<String, JsValue> {
    let key = acorde_analysis::SpelledKey::parse(key)
        .ok_or_else(|| js_err(format!("unrecognized key name: {key}")))?;
    let chord = acorde_analysis::roman_numeral_chord(figure, &key)
        .map_err(|error| js_err(format!("cannot read {figure}: {error}")))?;
    let name = |p: &acorde_core::Pitch| format!("{}{}", acorde_analysis::pitch_name(p), p.octave);
    let report = serde_json::json!({
        "figure": chord.figure,
        "key": chord.key.name(),
        "pitches": chord.pitches.iter().map(name).collect::<Vec<_>>(),
        "root": name(&chord.root),
        "scale_degree": chord.scale_degree,
        "roman_numeral": chord.roman_numeral,
        "secondary_key": chord.secondary_key.as_ref().map(acorde_analysis::SpelledKey::name),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("roman numeral serialization failed: {error}")))
}

/// Pitches of a scale as JSON (`kind`, `tonic`, `pitches`), as music21's
/// `getPitches(minPitch, maxPitch, direction)`; `min`, `max` and
/// `direction` (`asc`, `desc` or `bi`) may be empty.
#[wasm_bindgen]
pub fn scale_pitches(
    kind: &str,
    tonic: &str,
    min: &str,
    max: &str,
    direction: &str,
) -> Result<String, JsValue> {
    use acorde_analysis::ScaleDirection;
    let pitch = |text: &str| {
        acorde_analysis::parse_pitch_name(text)
            .ok_or_else(|| js_err(format!("unrecognized pitch name: {text}")))
    };
    let optional = |text: &str| (!text.is_empty()).then(|| pitch(text)).transpose();
    let kind = acorde_analysis::ScaleKind::parse(kind)
        .ok_or_else(|| js_err(format!("unknown scale kind: {kind}")))?;
    let direction = match direction {
        "" => None,
        "asc" => Some(ScaleDirection::Ascending),
        "desc" => Some(ScaleDirection::Descending),
        "bi" => Some(ScaleDirection::Bidirectional),
        other => return Err(js_err(format!("direction must be asc, desc or bi, not {other}"))),
    };
    let scale = acorde_analysis::ConcreteScale::new(kind, pitch(tonic)?);
    let pitches = scale
        .pitches(optional(min)?.as_ref(), optional(max)?.as_ref(), direction)
        .map_err(|error| js_err(format!("cannot realize the scale: {error}")))?;
    let name = |p: &acorde_core::Pitch| format!("{}{}", acorde_analysis::pitch_name(p), p.octave);
    let report = serde_json::json!({
        "kind": kind.name(),
        "tonic": name(scale.tonic()),
        "pitches": pitches.iter().map(name).collect::<Vec<_>>(),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("scale serialization failed: {error}")))
}

/// Melodic profile of every part and staff as JSON, with the same
/// `score_fingerprint` and `melodies` fields as `acorde analyze-melody`.
#[wasm_bindgen]
pub fn analyze_melody(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let report = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "melodies": acorde_analysis::analyze_melody(&score),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("melodic profile serialization failed: {error}")))
}

/// Keep only a selection of a score (music21-style `Stream` filtering).
///
/// `selection_json` is a `ScoreSelection` object such as
/// `{"parts":[0],"voices":[0],"measures":[4,11]}` (any field may be left
/// out). Unselected voices are emptied and the shape is kept, so note
/// addresses in any analysis of the returned score JSON name notes of the
/// original score.
#[wasm_bindgen]
pub fn select_score(score_json: &str, selection_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let selection: acorde_analysis::ScoreSelection = serde_json::from_str(selection_json)
        .map_err(|error| js_err(format!("invalid selection: {error}")))?;
    let selected = acorde_analysis::select_score(&score, &selection)
        .map_err(|error| js_err(error.to_string()))?;
    serde_json::to_string(&selected)
        .map_err(|error| js_err(format!("score serialization failed: {error}")))
}

/// The sounding slices of a score written as chords on a grand staff
/// (music21 `Score.chordify()`), as score JSON that can be rendered,
/// exported or analyzed again.
#[wasm_bindgen]
pub fn chordify_score(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    serde_json::to_string(&acorde_analysis::chordify_score(&score))
        .map_err(|error| js_err(format!("score serialization failed: {error}")))
}

/// Authentic and half cadence arrivals from the learned DCML detector, with
/// the same fields as `acorde analyze-cadences --method learned`.
#[wasm_bindgen]
pub fn analyze_learned_cadences(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let report = serde_json::json!({
        "score_fingerprint": acorde_analysis::score_fingerprint(&score),
        "method": "learned",
        "threshold": acorde_analysis::LEARNED_CADENCE_THRESHOLD,
        "learned_cadences": acorde_analysis::analyze_learned_cadences(&score),
    });
    serde_json::to_string(&report)
        .map_err(|error| js_err(format!("cadence serialization failed: {error}")))
}

/// Rank all major/minor keys in a score by the Aarden-Essen profile.
///
/// The returned JSON is an array of `KeyEstimate` objects. This opt-in route
/// leaves the default `analyze_score` contract unchanged.
#[wasm_bindgen]
pub fn estimate_keys_with_aarden_essen_profile(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let estimates = acorde_analysis::estimate_keys_with_aarden_essen_profile(&score);
    serde_json::to_string(&estimates)
        .map_err(|e| js_err(format!("key estimate serialization failed: {e}")))
}

/// Return the schema-versioned analysis cache key for a score JSON string.
#[wasm_bindgen]
pub fn analysis_cache_key(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    Ok(acorde_analysis::analysis_cache_key(&score))
}

/// Compare two serialized analysis results and return a deterministic category-level diff.
#[wasm_bindgen]
pub fn diff_analysis(previous_json: &str, current_json: &str) -> Result<String, JsValue> {
    let previous: acorde_analysis::AnalysisResult =
        parse_json(previous_json, "previous analysis", MAX_SMALL_JSON_BYTES)?;
    let current: acorde_analysis::AnalysisResult =
        parse_json(current_json, "current analysis", MAX_SMALL_JSON_BYTES)?;
    let diff = acorde_analysis::diff_analysis(&previous, &current);
    serde_json::to_string(&diff)
        .map_err(|e| js_err(format!("analysis diff serialization failed: {e}")))
}

/// Return deterministic analysis explanations whose evidence contains a NoteAddr JSON object.
#[wasm_bindgen]
pub fn analysis_provenance(analysis_json: &str, address_json: &str) -> Result<String, JsValue> {
    let analysis: acorde_analysis::AnalysisResult =
        parse_json(analysis_json, "analysis", MAX_SCORE_JSON_BYTES)?;
    let address: acorde_core::NoteAddr =
        parse_json(address_json, "analysis address", MAX_SMALL_JSON_BYTES)?;
    serde_json::to_string(&acorde_analysis::analysis_provenance(&analysis, &address))
        .map_err(|e| js_err(format!("analysis provenance serialization failed: {e}")))
}

/// Compare two analysis results and return the category diff plus before/after explanations.
#[wasm_bindgen]
pub fn explain_analysis_change(
    previous_json: &str,
    current_json: &str,
    address_json: &str,
) -> Result<String, JsValue> {
    let previous: acorde_analysis::AnalysisResult =
        parse_json(previous_json, "previous analysis", MAX_SCORE_JSON_BYTES)?;
    let current: acorde_analysis::AnalysisResult =
        parse_json(current_json, "current analysis", MAX_SCORE_JSON_BYTES)?;
    let address: acorde_core::NoteAddr =
        parse_json(address_json, "analysis address", MAX_SMALL_JSON_BYTES)?;
    serde_json::to_string(&acorde_analysis::explain_analysis_change(
        &previous, &current, &address,
    ))
    .map_err(|e| {
        js_err(format!(
            "analysis change explanation serialization failed: {e}"
        ))
    })
}

/// Return conservative analysis categories affected by a serialized engine change hint.
#[wasm_bindgen]
pub fn affected_analysis_categories(change_hint_json: &str) -> Result<String, JsValue> {
    let hint: acorde_core::ChangeHint =
        parse_json(change_hint_json, "change hint", MAX_SMALL_JSON_BYTES)?;
    let categories = acorde_analysis::affected_categories_for_change_hint(&hint);
    serde_json::to_string(&categories)
        .map_err(|e| js_err(format!("analysis impact serialization failed: {e}")))
}

/// Return a dependency-aware refresh plan for a serialized engine change hint.
#[wasm_bindgen]
pub fn analysis_refresh_plan(change_hint_json: &str) -> Result<String, JsValue> {
    let hint: acorde_core::ChangeHint =
        parse_json(change_hint_json, "change hint", MAX_SMALL_JSON_BYTES)?;
    serde_json::to_string(&acorde_analysis::analysis_refresh_plan(&hint))
        .map_err(|e| js_err(format!("analysis refresh plan serialization failed: {e}")))
}

/// JavaScript-visible bounded cache for deterministic score analysis.
#[wasm_bindgen]
pub struct AnalysisCache {
    inner: acorde_analysis::AnalysisCache,
}

#[wasm_bindgen]
impl AnalysisCache {
    /// Create an analysis cache with a fixed maximum number of score results.
    #[wasm_bindgen(constructor)]
    pub fn new(capacity: usize) -> Result<AnalysisCache, JsValue> {
        let inner = acorde_analysis::AnalysisCache::with_capacity(capacity).map_err(js_err)?;
        Ok(Self { inner })
    }

    /// Analyze one score JSON string, reusing a matching cached result.
    pub fn analyze(&mut self, score_json: &str) -> Result<String, JsValue> {
        let score = validated_score_from_json(score_json)?;
        let result = self.inner.analyze(&score);
        serde_json::to_string(&result)
            .map_err(|e| js_err(format!("analysis serialization failed: {e}")))
    }

    /// Analyze a JSON array of scores, preserving input order and reusing duplicate results.
    pub fn analyze_batch(&mut self, scores_json: &str) -> Result<String, JsValue> {
        let scores: Vec<Score> = parse_json(scores_json, "scores", MAX_SCORE_JSON_BYTES)?;
        if scores
            .iter()
            .any(|score| !acorde_core::validate(score).is_valid())
        {
            return Err(js_err("scores contain a structurally invalid score"));
        }
        let results = self.inner.analyze_batch(&scores);
        serde_json::to_string(&results)
            .map_err(|e| js_err(format!("analysis batch serialization failed: {e}")))
    }

    /// Reclaim a previous score snapshot and analyze its replacement.
    pub fn analyze_after_edit(
        &mut self,
        previous_json: &str,
        current_json: &str,
    ) -> Result<String, JsValue> {
        let previous = validated_score_from_json(previous_json)?;
        let current = validated_score_from_json(current_json)?;
        let result = self.inner.analyze_after_edit(&previous, &current);
        serde_json::to_string(&result)
            .map_err(|e| js_err(format!("analysis serialization failed: {e}")))
    }

    /// Reclaim a previous snapshot, analyze its replacement, and return changed categories.
    pub fn analyze_after_edit_with_diff(
        &mut self,
        previous_score_json: &str,
        previous_result_json: &str,
        current_json: &str,
    ) -> Result<String, JsValue> {
        let previous_score = validated_score_from_json(previous_score_json)?;
        let previous_result: acorde_analysis::AnalysisResult = parse_json(
            previous_result_json,
            "previous analysis",
            MAX_SMALL_JSON_BYTES,
        )?;
        let current = validated_score_from_json(current_json)?;
        let result =
            self.inner
                .analyze_after_edit_with_diff(&previous_score, &previous_result, &current);
        serde_json::to_string(&result)
            .map_err(|e| js_err(format!("analysis edit serialization failed: {e}")))
    }

    /// Recompute selected analysis categories after an edit and return a complete merged result.
    pub fn analyze_selected_after_edit(
        &mut self,
        previous_score_json: &str,
        previous_result_json: &str,
        current_json: &str,
        categories_json: &str,
    ) -> Result<String, JsValue> {
        let previous_score = validated_score_from_json(previous_score_json)?;
        let previous_result: acorde_analysis::AnalysisResult = parse_json(
            previous_result_json,
            "previous analysis",
            MAX_SMALL_JSON_BYTES,
        )?;
        let current = validated_score_from_json(current_json)?;
        let categories: Vec<acorde_analysis::AnalysisCategory> =
            parse_json(categories_json, "analysis categories", MAX_SMALL_JSON_BYTES)?;
        let result = self.inner.analyze_selected_after_edit(
            &previous_score,
            &previous_result,
            &current,
            &categories,
        );
        serde_json::to_string(&result)
            .map_err(|e| js_err(format!("selected analysis serialization failed: {e}")))
    }

    /// Apply a serialized ChangeHint and return the edited analysis plus category diff.
    pub fn analyze_after_edit_with_hint(
        &mut self,
        previous_score_json: &str,
        previous_result_json: &str,
        current_json: &str,
        change_hint_json: &str,
    ) -> Result<String, JsValue> {
        let previous_score = validated_score_from_json(previous_score_json)?;
        let previous_result: acorde_analysis::AnalysisResult = parse_json(
            previous_result_json,
            "previous analysis",
            MAX_SMALL_JSON_BYTES,
        )?;
        let current = validated_score_from_json(current_json)?;
        let hint: acorde_core::ChangeHint =
            parse_json(change_hint_json, "change hint", MAX_SMALL_JSON_BYTES)?;
        let result = self.inner.analyze_after_edit_with_hint(
            &previous_score,
            &previous_result,
            &current,
            &hint,
        );
        serde_json::to_string(&result)
            .map_err(|e| js_err(format!("hinted analysis serialization failed: {e}")))
    }

    /// Invalidate one score snapshot and return whether it was cached.
    pub fn invalidate(&mut self, score_json: &str) -> Result<bool, JsValue> {
        let score = validated_score_from_json(score_json)?;
        Ok(self.inner.invalidate(&score))
    }

    /// Return hit/miss counters as JSON.
    pub fn stats(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.inner.stats())
            .map_err(|e| js_err(format!("analysis cache stats serialization failed: {e}")))
    }

    /// Reset hit/miss counters without removing cached results.
    pub fn reset_stats(&mut self) {
        self.inner.reset_stats();
    }

    /// Remove all cached results.
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    /// Return the number of cached results.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Return the configured maximum number of cached results.
    pub fn capacity(&self) -> usize {
        self.inner.capacity()
    }

    /// Return whether the cache contains no results.
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

// ── Accordion arrangement ─────────────────────────────────────────────────────

#[cfg(feature = "unstable-arrangement")]
/// Rank a score's non-percussion parts by mean pitch for accordion arrangement.
/// Returns JSON `{ candidates: [{part_index, name, mean_pitch}], ambiguous }`.
/// `ambiguous` is true when the top two candidates' mean pitch is within 3
/// semitones — the caller should offer a right-hand-part picker.
#[wasm_bindgen]
pub fn analyze_for_accordion(score_json: &str) -> Result<String, JsValue> {
    let score = validated_score_from_json(score_json)?;
    let analysis = acorde_core::analyze_for_accordion(&score);
    serde_json::to_string(&analysis)
        .map_err(|e| js_err(format!("analysis serialization failed: {e}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Arrange a score onto a 2-staff accordion part (treble = right hand,
/// bass = left hand), reassigned to the Accordion GM program and
/// octave-fit to its practical range. Returns JSON `{ score, notes }`
/// where `notes` are human-readable messages about choices made.
///
/// `right_hand_part_index`: pass a non-negative index to force that part
/// onto the treble staff, or `-1` for the automatic mean-pitch ranking
/// from [`analyze_for_accordion`].
#[wasm_bindgen]
pub fn arrange_for_accordion(
    score_json: &str,
    right_hand_part_index: i32,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let override_index = if right_hand_part_index < 0 {
        None
    } else {
        Some(right_hand_part_index as usize)
    };
    let result = acorde_core::arrange_for_accordion(&score, override_index)
        .map_err(|e| js_err(format!("arrangement failed: {e}")))?;
    serde_json::to_string(&result)
        .map_err(|e| js_err(format!("arrange result serialization failed: {e}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Build a two-staff accordion arrangement from a melody and explicit positioned chords.
/// Returns a versioned result with a score on success or structured diagnostics on failure.
#[wasm_bindgen]
pub fn arrange_with_explicit_chords(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::GuidedAccordionOptions =
        parse_json(options_json, "arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_with_explicit_chords(&score, options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("arrangement result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Reduce selected source parts onto two accordion staves using an explicit loss policy.
/// Returns a score or source-located diagnostics with no partial lossless output.
#[wasm_bindgen]
pub fn arrange_for_accordion_with_options(
    score_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::AccordionReductionOptions =
        parse_json(options_json, "reduction options", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_for_accordion_with_options(&score, options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("reduction result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Split one polyphonic staff into a lossless free-bass candidate with explicit hand limits.
#[wasm_bindgen]
pub fn split_for_free_bass(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::FreeBassOptions = parse_json(options_json, "free-bass options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::split_for_free_bass(&score, options))
        .map_err(|error| js_err(format!("free-bass result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Create a reviewable simplified arrangement from an explicitly selected melody voice.
#[wasm_bindgen]
pub fn arrange_standard_bass(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::{arrange_standard_bass, StandardBassArrangementOptions};
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass(&score, &options))
        .map_err(|error| js_err(format!("standard-bass arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Propose editorial harmony for the selected melody, then arrange; the result is marked as proposed.
#[wasm_bindgen]
pub fn arrange_standard_bass_proposed_harmony(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_proposed::arrange_standard_bass_proposed_harmony;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_proposed_harmony(&score, &options))
        .map_err(|error| js_err(format!("proposed-harmony arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Arrange with the melody following explicit measure-range voice choices (phrases).
#[wasm_bindgen]
pub fn arrange_standard_bass_with_phrases(score_json: &str, options_json: &str, phrases_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_phrases::{arrange_standard_bass_with_phrases, MelodyPhrase};
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let phrases: Vec<MelodyPhrase> = parse_json(phrases_json, "melody phrases", MAX_SMALL_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_with_phrases(&score, &options, &phrases))
        .map_err(|error| js_err(format!("phrase arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Create a simplified arrangement with explicit melody pitch choices for chords.
#[wasm_bindgen]
pub fn arrange_standard_bass_with_pitch_selection(score_json: &str, options_json: &str, selections_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_pitch_selection::{arrange_standard_bass_with_pitch_selection, MelodyPitchSelection};
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let selections: Vec<MelodyPitchSelection> = parse_json(selections_json, "melody pitch selections", MAX_SMALL_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_with_pitch_selection(&score, &options, &selections))
        .map_err(|error| js_err(format!("pitch-selected arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate a standard-bass arrangement and screen button attacks in playback order.
#[wasm_bindgen]
pub fn arrange_standard_bass_screened(score_json: &str, options_json: &str, selections_json: &str, policy_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_pitch_selection::MelodyPitchSelection;
    use acorde_core::model::standard_bass_transition::{arrange_standard_bass_screened, StandardBassTransitionPolicy};
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let selections: Vec<MelodyPitchSelection> = parse_json(selections_json, "melody pitch selections", MAX_SMALL_JSON_BYTES)?;
    let policy: StandardBassTransitionPolicy = parse_json(policy_json, "standard-bass transition policy", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_screened(&score, &options, &selections, &policy))
        .map_err(|error| js_err(format!("screened arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Search same-sounding button alternatives and screen playback-order movement.
#[wasm_bindgen]
pub fn arrange_standard_bass_find_buttons(score_json: &str, options_json: &str, selections_json: &str, policy_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_pitch_selection::MelodyPitchSelection;
    use acorde_core::model::standard_bass_transition::StandardBassTransitionPolicy;
    use acorde_core::model::standard_bass_button_search::arrange_standard_bass_find_buttons;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let selections: Vec<MelodyPitchSelection> = parse_json(selections_json, "melody pitch selections", MAX_SMALL_JSON_BYTES)?;
    let policy: StandardBassTransitionPolicy = parse_json(policy_json, "standard-bass transition policy", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_find_buttons(&score, &options, &selections, &policy))
        .map_err(|error| js_err(format!("button search serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Search alternate button voicings with the same bass and chord pitch classes.
#[wasm_bindgen]
pub fn arrange_standard_bass_find_voicings(score_json: &str, options_json: &str, selections_json: &str, policy_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_pitch_selection::MelodyPitchSelection;
    use acorde_core::model::standard_bass_transition::StandardBassTransitionPolicy;
    use acorde_core::model::standard_bass_button_search::arrange_standard_bass_find_voicings;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let selections: Vec<MelodyPitchSelection> = parse_json(selections_json, "melody pitch selections", MAX_SMALL_JSON_BYTES)?;
    let policy: StandardBassTransitionPolicy = parse_json(policy_json, "standard-bass transition policy", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_find_voicings(&score, &options, &selections, &policy))
        .map_err(|error| js_err(format!("voicing search serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Validate positioned harmony against an explicit standard-bass profile.
#[wasm_bindgen]
pub fn profile_chord_plan(plan_json: &str, profile_json: &str, allow_omissions: bool, allow_additions: bool) -> Result<String, JsValue> {
    use acorde_core::model::profiled_chord_plan::profile_chord_plan;
    use acorde_core::model::standard_bass::StandardBassProfile;
    let plan: acorde_core::ChordPlan = parse_json(plan_json, "chord plan", MAX_CHORD_PLAN_JSON_BYTES)?;
    let profile: StandardBassProfile = parse_json(profile_json, "standard-bass profile", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&profile_chord_plan(&plan, &profile, allow_omissions, allow_additions))
        .map_err(|error| js_err(format!("profiled chord plan serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate simultaneous standard-bass actions with caller-supplied button labels.
#[wasm_bindgen]
pub fn arrange_standard_bass_with_annotations(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_annotations::arrange_standard_bass_with_annotations;
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_with_annotations(&score, &options))
        .map_err(|error| js_err(format!("annotated standard-bass arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate a bass-pulse preset using an explicit standard-bass button profile.
#[wasm_bindgen]
pub fn arrange_profiled_bass_pulse(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_preset::{arrange_profiled_bass_pulse, ProfiledBassPulseOptions};
    let score = score_from_json(score_json)?;
    let options: ProfiledBassPulseOptions = parse_json(options_json, "profiled bass-pulse options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_profiled_bass_pulse(&score, &options))
        .map_err(|error| js_err(format!("profiled bass-pulse serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate a supported accompaniment pattern using an explicit standard-bass button profile.
#[wasm_bindgen]
pub fn arrange_profiled_accompaniment(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_patterns::{arrange_profiled_accompaniment, ProfiledAccompanimentOptions};
    let score = score_from_json(score_json)?;
    let options: ProfiledAccompanimentOptions = parse_json(options_json, "profiled accompaniment options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_profiled_accompaniment(&score, &options))
        .map_err(|error| js_err(format!("profiled accompaniment serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Realize an accordion solo or a phrase-sharing duet on the supplied buttons.
#[wasm_bindgen]
pub fn arrange_performer_edition(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::performer_edition::{arrange_performer_edition, PerformerEditionRequest};
    let score = score_from_json(score_json)?;
    let options: PerformerEditionRequest = parse_json(options_json, "performer edition request", MAX_OPTIONS_JSON_BYTES)?;
    let result = arrange_performer_edition(&score, &options);
    serde_json::to_string(&result).map_err(|e| js_err(format!("performer edition serialization failed: {e}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Apply opt-in display beams, metric ties and polyphonic stem decisions to a score copy.
#[wasm_bindgen]
pub fn engrave_rhythm(score_json: &str, three_two: bool) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let engraved = acorde_core::model::rhythm_engraving::engrave_rhythm(&score, if three_two { [3, 2] } else { [2, 3] }).map_err(js_err)?;
    serde_json::to_string(&engraved).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Patterns, meters and melody layers supported with explicit standard-bass buttons.
#[wasm_bindgen]
pub fn profiled_accompaniment_capabilities() -> Result<String, JsValue> {
    serde_json::to_string(&acorde_core::model::standard_bass_patterns::profiled_accompaniment_capabilities())
        .map_err(|error| js_err(format!("profiled accompaniment capabilities serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Re-arrange a standard-bass edition after transposing its melody and harmony; the profile is unchanged.
#[wasm_bindgen]
pub fn arrange_standard_bass_transposed(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_transposition::{arrange_standard_bass_transposed, TransposedStandardBassOptions};
    let score = score_from_json(score_json)?;
    let options: TransposedStandardBassOptions = parse_json(options_json, "transposed standard-bass options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_transposed(&score, &options))
        .map_err(|error| js_err(format!("transposed standard-bass serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Classify a bounded range of transpositions against an unchanged standard-bass profile.
#[wasm_bindgen]
pub fn evaluate_standard_bass_transpositions(score_json: &str, search_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_transposition::{evaluate_standard_bass_transpositions, StandardBassTranspositionSearch};
    let score = score_from_json(score_json)?;
    let search: StandardBassTranspositionSearch = parse_json(search_json, "standard-bass transposition search", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&evaluate_standard_bass_transpositions(&score, &search))
        .map_err(|error| js_err(format!("transposition search serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate a simultaneous arrangement using explicit button rows and columns.
#[wasm_bindgen]
pub fn arrange_standard_bass_located(score_json: &str, options_json: &str, instrument_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::{StandardBassArrangementOptions, arrange_standard_bass_located};
    use acorde_core::model::standard_bass_button_layout::LocatedStandardBassProfile;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass options", MAX_OPTIONS_JSON_BYTES)?;
    let instrument: LocatedStandardBassProfile = parse_json(instrument_json, "located standard-bass profile", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_located(&score, &options, &instrument))
        .map_err(|error| js_err(format!("located standard-bass arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate a located arrangement and screen expanded playback transitions.
#[wasm_bindgen]
pub fn arrange_standard_bass_located_screened(score_json: &str, options_json: &str, instrument_json: &str, policy_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_button_layout::LocatedStandardBassProfile;
    use acorde_core::model::standard_bass_transition::{StandardBassTransitionPolicy, arrange_standard_bass_located_screened};
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass options", MAX_OPTIONS_JSON_BYTES)?;
    let instrument: LocatedStandardBassProfile = parse_json(instrument_json, "located standard-bass profile", MAX_OPTIONS_JSON_BYTES)?;
    let policy: StandardBassTransitionPolicy = parse_json(policy_json, "transition policy", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_located_screened(&score, &options, &instrument, &policy))
        .map_err(|error| js_err(format!("screened located arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Select melody pitches, use located buttons and screen playback transitions.
#[wasm_bindgen]
pub fn arrange_standard_bass_located_selected_screened(score_json: &str, options_json: &str, selections_json: &str, instrument_json: &str, policy_json: &str) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_button_layout::LocatedStandardBassProfile;
    use acorde_core::model::standard_bass_pitch_selection::MelodyPitchSelection;
    use acorde_core::model::standard_bass_transition::{StandardBassTransitionPolicy, arrange_standard_bass_located_selected_screened};
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass options", MAX_OPTIONS_JSON_BYTES)?;
    let selections: Vec<MelodyPitchSelection> = parse_json(selections_json, "melody pitch selections", MAX_SMALL_JSON_BYTES)?;
    let instrument: LocatedStandardBassProfile = parse_json(instrument_json, "located standard-bass profile", MAX_OPTIONS_JSON_BYTES)?;
    let policy: StandardBassTransitionPolicy = parse_json(policy_json, "transition policy", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&arrange_standard_bass_located_selected_screened(&score, &options, &selections, &instrument, &policy))
        .map_err(|error| js_err(format!("selected located arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Search located button paths after selecting authored melody pitches.
#[wasm_bindgen]
pub fn find_located_standard_bass_path(score_json: &str, options_json: &str, selections_json: &str, instrument_json: &str, policy_json: &str, allow_voicing_changes: bool) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_arrangement::StandardBassArrangementOptions;
    use acorde_core::model::standard_bass_button_layout::LocatedStandardBassProfile;
    use acorde_core::model::standard_bass_button_search::find_located_standard_bass_path;
    use acorde_core::model::standard_bass_pitch_selection::MelodyPitchSelection;
    use acorde_core::model::standard_bass_transition::StandardBassTransitionPolicy;
    let score = score_from_json(score_json)?;
    let options: StandardBassArrangementOptions = parse_json(options_json, "standard-bass options", MAX_OPTIONS_JSON_BYTES)?;
    let selections: Vec<MelodyPitchSelection> = parse_json(selections_json, "melody pitch selections", MAX_SMALL_JSON_BYTES)?;
    let instrument: LocatedStandardBassProfile = parse_json(instrument_json, "located standard-bass profile", MAX_OPTIONS_JSON_BYTES)?;
    let policy: StandardBassTransitionPolicy = parse_json(policy_json, "transition policy", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&find_located_standard_bass_path(&score, &options, &selections, &instrument, &policy, allow_voicing_changes))
        .map_err(|error| js_err(format!("located button search serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Find simultaneous candidates with caller-supplied button rows and columns.
#[wasm_bindgen]
pub fn located_standard_bass_candidates(profile_json: &str, chord_json: &str, previous_json: &str, allow_omissions: bool, allow_additions: bool) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass_button_layout::{LocatedStandardBassProfile, PreviousStandardBassButtons, located_standard_bass_candidates};
    let profile: LocatedStandardBassProfile = parse_json(profile_json, "located standard-bass profile", MAX_OPTIONS_JSON_BYTES)?;
    let chord: acorde_core::ChordSymbol = parse_json(chord_json, "chord symbol", MAX_OPTIONS_JSON_BYTES)?;
    let previous: Option<PreviousStandardBassButtons> = parse_json(previous_json, "previous buttons", MAX_OPTIONS_JSON_BYTES)?;
    let result = located_standard_bass_candidates(&profile, &chord, allow_omissions, allow_additions, previous.as_ref()).map_err(js_err)?;
    serde_json::to_string(&result).map_err(|error| js_err(format!("located candidate serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Find simultaneous standard-bass button combinations for an explicit chord and instrument profile.
/// Results are reviewable candidates, not a score or a physical-playability guarantee.
#[wasm_bindgen]
pub fn standard_bass_chord_candidates(
    profile_json: &str,
    chord_json: &str,
    allow_omissions: bool,
    allow_additions: bool,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass::{standard_bass_candidates, standard_bass_request_for_chord, StandardBassProfile};
    let profile: StandardBassProfile = parse_json(profile_json, "standard-bass profile", MAX_OPTIONS_JSON_BYTES)?;
    let chord: acorde_core::ChordSymbol = parse_json(chord_json, "chord symbol", MAX_OPTIONS_JSON_BYTES)?;
    let request = standard_bass_request_for_chord(&chord, allow_omissions, allow_additions)
        .map_err(js_err)?;
    let candidates = standard_bass_candidates(&profile, &request).map_err(js_err)?;
    serde_json::to_string(&candidates)
        .map_err(|error| js_err(format!("standard-bass candidate serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Find one bass plus two chord buttons for a chord. Opt-in, capped, and reviewable only.
#[wasm_bindgen]
pub fn standard_bass_double_chord_candidates(
    profile_json: &str,
    chord_json: &str,
    allow_omissions: bool,
    allow_additions: bool,
) -> Result<String, JsValue> {
    use acorde_core::model::standard_bass::{standard_bass_double_chord_candidates, standard_bass_request_for_chord, StandardBassProfile};
    let profile: StandardBassProfile = parse_json(profile_json, "standard-bass profile", MAX_OPTIONS_JSON_BYTES)?;
    let chord: acorde_core::ChordSymbol = parse_json(chord_json, "chord symbol", MAX_OPTIONS_JSON_BYTES)?;
    let request = standard_bass_request_for_chord(&chord, allow_omissions, allow_additions)
        .map_err(js_err)?;
    let candidates = standard_bass_double_chord_candidates(&profile, &request).map_err(js_err)?;
    serde_json::to_string(&candidates)
        .map_err(|error| js_err(format!("two-chord-button candidate serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Compose typed accompaniment, explicit harmony and melodic-voice layers.
#[wasm_bindgen]
pub fn arrange_with_layers(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::LayeredAccordionOptions =
        parse_json(options_json, "layered arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_with_layers(&score, options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("layered arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Apply explicit accompaniment and melodic layers to ranges of written measures.
#[wasm_bindgen]
pub fn arrange_accordion_plan(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::AccordionPlanOptions =
        parse_json(options_json, "arrangement plan", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_accordion_plan(&score, options))
        .map_err(|error| js_err(format!("arrangement plan serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a versioned measure-range plan against its matching source score.
#[wasm_bindgen]
pub fn arrange_from_resolved_plan(score_json: &str, config_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_core::AccordionPlanConfig =
        parse_json(config_json, "resolved arrangement plan", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_from_resolved_plan(&score, config))
        .map_err(|error| js_err(format!("arrangement plan serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Select one realizable explicit measure-range plan from bounded section choices.
#[wasm_bindgen]
pub fn shuffle_accordion_plan(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::AccordionPlanShuffleRequest =
        parse_json(request_json, "arrangement plan shuffle", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::shuffle_accordion_plan(&score, request))
        .map_err(|error| js_err(format!("arrangement plan shuffle serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate accompaniment changes and rests on explicit physical measure ranges.
#[wasm_bindgen]
pub fn arrange_with_sections(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::SectionedAccordionOptions =
        parse_json(options_json, "sectioned arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_with_sections(&score, options))
        .map_err(|error| js_err(format!("sectioned arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Apply measure-specific staff-local dynamics to the generated accompaniment.
#[wasm_bindgen]
pub fn arrange_sections_with_dynamics(
    score_json: &str,
    accompaniment_json: &str,
    dynamics_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let accompaniment: acorde_core::SectionedAccordionOptions =
        parse_json(accompaniment_json, "sectioned arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let dynamics: acorde_core::AccordionDynamicSchedule =
        parse_json(dynamics_json, "dynamic section options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_sections_with_dynamics(&score, accompaniment, dynamics))
        .map_err(|error| js_err(format!("dynamic section arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Select accompaniment and melodic harmony independently over written measures.
#[wasm_bindgen]
pub fn arrange_sections_with_melodic_voices(
    score_json: &str,
    accompaniment_json: &str,
    melodic_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let accompaniment: acorde_core::SectionedAccordionOptions =
        parse_json(accompaniment_json, "sectioned arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let melodic: acorde_core::AccordionMelodicSchedule =
        parse_json(melodic_json, "melodic section options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_sections_with_melodic_voices(&score, accompaniment, melodic))
        .map_err(|error| js_err(format!("melodic section arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Add caller-selected chord-tone responses inside two-beat melody rests.
#[wasm_bindgen]
pub fn arrange_with_response_fills(
    score_json: &str,
    accompaniment_json: &str,
    response_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let accompaniment: acorde_core::SectionedAccordionOptions =
        parse_json(accompaniment_json, "sectioned arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let response: acorde_core::AccordionResponseOptions =
        parse_json(response_json, "response fill options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_with_response_fills(&score, accompaniment, response))
        .map_err(|error| js_err(format!("response fill serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Arrange sections with standard-bass chord and bass notes on separate staves.
#[wasm_bindgen]
pub fn arrange_with_sections_readable_standard_bass(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options = parse_json(options_json, "sectioned arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_with_sections_readable_standard_bass(&score, options))
        .map_err(|error| js_err(format!("sectioned arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Add selected responses with standard-bass chord and bass notes on separate staves.
#[wasm_bindgen]
pub fn arrange_with_response_fills_readable_standard_bass(score_json: &str, accompaniment_json: &str, response_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let accompaniment = parse_json(accompaniment_json, "sectioned arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let response = parse_json(response_json, "response fill options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_with_response_fills_readable_standard_bass(&score, accompaniment, response))
        .map_err(|error| js_err(format!("response fill serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Append a chordal accompaniment part to any supported multi-part score.
#[wasm_bindgen]
pub fn arrange_chordal_pad(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::ChordalPadOptions =
        parse_json(options_json, "chordal pad options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_chordal_pad(&score, options))
        .map_err(|error| js_err(format!("chordal pad serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Append an independent bass line to an existing score.
#[wasm_bindgen]
pub fn arrange_bass_line(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::BassLineOptions =
        parse_json(options_json, "bass line options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_bass_line(&score, options))
        .map_err(|error| js_err(format!("bass line serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Unfold visits and choose inner-voice pitches in playback order.
#[wasm_bindgen]
pub fn arrange_inner_voices_performance(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::InnerVoicesRequest =
        parse_json(request_json, "inner-voice performance request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_inner_voices_performance(&score, request)
        .map_err(|error| js_err(format!("inner-voice performance failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner-voice performance serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild visit-specific inner voices against the saved written source.
#[wasm_bindgen]
pub fn replay_inner_voices_performance(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedInnerVoicesPerformance =
        parse_json(resolved_json, "resolved inner-voice performance", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_inner_voices_performance(&score, &resolved)
        .map_err(|error| js_err(format!("inner-voice performance replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner-voice performance replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Add two independently timed, chord-grounded inner voices.
#[wasm_bindgen]
pub fn arrange_inner_voices(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::InnerVoicesRequest =
        parse_json(request_json, "inner voices request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_inner_voices(&score, request)
        .map_err(|error| js_err(format!("inner voices failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner voices serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild independently timed inner voices from a source-bound contract.
#[wasm_bindgen]
pub fn replay_inner_voices(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedInnerVoices =
        parse_json(resolved_json, "resolved inner voices", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_inner_voices(&score, &resolved)
        .map_err(|error| js_err(format!("inner voices replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner voices replay serialization failed: {error}")))
}

/// Expand a chord into spelled tones with compound degrees, before voicing.
#[wasm_bindgen]
pub fn expand_harmony(chord_json: &str) -> Result<String, JsValue> {
    let chord: acorde_core::ChordSymbol =
        parse_json(chord_json, "harmony symbol", MAX_OPTIONS_JSON_BYTES)?;
    let expanded = acorde_core::expand_harmony(&chord).map_err(js_err)?;
    serde_json::to_string(&expanded).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Select ordered voices from interval-wide bass/melody context and transition edges.
#[wasm_bindgen]
pub fn plan_harmony_voicings(request_json: &str) -> Result<String, JsValue> {
    let request: acorde_core::HarmonyVoicingRequest =
        parse_json(request_json, "harmony voicing request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::plan_harmony_voicings(&request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Derive bass and melody context from a score and append spelled harmony voices.
#[wasm_bindgen]
pub fn arrange_harmony_voicings(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::HarmonyArrangementRequest =
        parse_json(request_json, "harmony arrangement request", MAX_CHORD_PLAN_JSON_BYTES)?;
    let result = acorde_core::arrange_harmony_voicings(&score, &request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a source-bound spelled harmony arrangement.
#[wasm_bindgen]
pub fn replay_harmony_arrangement(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedHarmonyArrangement =
        parse_json(resolved_json, "resolved harmony arrangement", MAX_HARMONY_REPLAY_JSON_BYTES)?;
    let result = acorde_core::replay_harmony_arrangement(&score, &resolved).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Select distinct plain, colored and rhythmic harmony arrangements.
#[wasm_bindgen]
pub fn suggest_harmony_groove_arrangements(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::HarmonyGrooveRequest =
        parse_json(request_json, "harmony groove request", MAX_CHORD_PLAN_JSON_BYTES)?;
    let result = acorde_core::suggest_harmony_groove_arrangements(&score, &request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Reproduce a selected groove after revalidating the saved permissions.
#[wasm_bindgen]
pub fn replay_harmony_groove_arrangement(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedHarmonyGrooveArrangement =
        parse_json(resolved_json, "resolved harmony groove", MAX_HARMONY_REPLAY_JSON_BYTES)?;
    let result = acorde_core::replay_harmony_groove_arrangement(&score, &resolved).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a harmony/groove candidate and screen its actual left-hand playback
/// against caller-supplied standard-bass button pitches.
#[wasm_bindgen]
pub fn screen_harmony_groove_standard_bass(
    score_json: &str,
    resolved_json: &str,
    profile_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedHarmonyGrooveArrangement =
        parse_json(resolved_json, "resolved harmony groove", MAX_HARMONY_REPLAY_JSON_BYTES)?;
    let profile: acorde_core::model::standard_bass::StandardBassProfile =
        parse_json(profile_json, "standard bass profile", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::screen_harmony_groove_standard_bass(&score, &resolved, &profile)
        .map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Screen explicit left-hand staves of a score against actual button pitches.
#[wasm_bindgen]
pub fn screen_standard_bass_staves(score_json: &str, staves_json: &str, profile_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let staves: Vec<acorde_core::HarmonyStaffRef> = parse_json(staves_json, "left-hand staves", MAX_OPTIONS_JSON_BYTES)?;
    let profile = parse_json(profile_json, "standard bass profile", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::screen_standard_bass_staves(&score, &staves, &profile).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Generate explicitly voiced legacy accompaniment with written bounds.
#[wasm_bindgen]
pub fn arrange_legacy_accompaniment(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request = parse_json(request_json, "legacy accompaniment request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_legacy_accompaniment(&score, &request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a legacy accompaniment only against its original source score.
#[wasm_bindgen]
pub fn replay_legacy_accompaniment(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved = parse_json(resolved_json, "resolved legacy accompaniment", MAX_HARMONY_REPLAY_JSON_BYTES)?;
    let result = acorde_core::replay_legacy_accompaniment(&score, &resolved).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Generate source-bound applied dominants and destination-key progressions.
#[wasm_bindgen]
pub fn suggest_phrase_harmony_targets(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::PhraseHarmonyTargetRequest =
        parse_json(request_json, "phrase harmony target request", MAX_CHORD_PLAN_JSON_BYTES)?;
    let result = acorde_core::suggest_phrase_harmony_targets(&score, &request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Replay the selected target-key progression after checking the original permissions.
#[wasm_bindgen]
pub fn replay_phrase_harmony_target(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedPhraseHarmonyTarget =
        parse_json(resolved_json, "resolved phrase harmony target", MAX_HARMONY_REPLAY_JSON_BYTES)?;
    let result = acorde_core::replay_phrase_harmony_target(&score, &resolved).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Generate an exact shared kick/bass rhythm with saved approach targets.
#[wasm_bindgen]
pub fn arrange_rhythm_section(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::RhythmSectionRequest = parse_json(request_json, "rhythm section request", MAX_CHORD_PLAN_JSON_BYTES)?;
    let result = acorde_core::arrange_rhythm_section(&score, &request).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}
#[cfg(feature = "unstable-arrangement")]
/// Rebuild a source-bound shared rhythm after verifying its saved choices.
#[wasm_bindgen]
pub fn replay_rhythm_section(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedRhythmSection = parse_json(resolved_json, "resolved rhythm section", MAX_HARMONY_REPLAY_JSON_BYTES)?;
    let result = acorde_core::replay_rhythm_section(&score, &resolved).map_err(js_err)?;
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Compose independently scheduled harmony, bass and countermelody parts.
#[wasm_bindgen]
pub fn arrange_ensemble_roles(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::EnsembleRoleOptions =
        parse_json(options_json, "ensemble role options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_ensemble_roles(&score, options))
        .map_err(|error| js_err(format!("ensemble role serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Coordinate section textures, role entrances, phrase endings and dynamics.
#[wasm_bindgen]
pub fn arrange_ensemble_form(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormRequest =
        parse_json(request_json, "ensemble form", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_ensemble_form(&score, &request))
        .map_err(|error| js_err(format!("ensemble form serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay the saved form against its original source and generator version.
#[wasm_bindgen]
pub fn replay_ensemble_form(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedEnsembleForm =
        parse_json(resolved_json, "resolved ensemble form", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::replay_ensemble_form(&score, &resolved))
        .map_err(|error| js_err(format!("ensemble form serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Regenerate a region in a source-bound form, keeping specified measures fixed.
#[wasm_bindgen]
pub fn regenerate_ensemble_form_region(score_json: &str, resolved_json: &str, treatment_json: &str, locks_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved = parse_json(resolved_json, "resolved ensemble form", MAX_OPTIONS_JSON_BYTES)?;
    let treatment = parse_json(treatment_json, "form section", MAX_OPTIONS_JSON_BYTES)?;
    let locks: Vec<usize> = parse_json(locks_json, "locked measures", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::model::ensemble_form::regenerate_ensemble_form_region(&score, &resolved, &treatment, &locks);
    serde_json::to_string(&result).map_err(js_err)
}

#[cfg(feature = "unstable-arrangement")]
/// Assign named instruments to selected parts after playback-order screening.
#[wasm_bindgen]
pub fn plan_instruments(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::InstrumentPlanRequest =
        parse_json(request_json, "instrument plan", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::plan_instruments(&score, &request)
        .map_err(|error| js_err(format!("instrument plan failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("instrument plan serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Recheck a saved instrument plan against its exact source score.
#[wasm_bindgen]
pub fn replay_instrument_plan(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedInstrumentPlan =
        parse_json(resolved_json, "resolved instrument plan", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_instrument_plan(&score, &resolved)
        .map_err(|error| js_err(format!("instrument plan replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("instrument plan replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Unfold a sectioned inner-voice form for playback and export.
#[wasm_bindgen]
pub fn arrange_form_inner_voices_performance(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::FormInnerVoicesRequest =
        parse_json(request_json, "inner-voice form performance request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_form_inner_voices_performance(&score, &request)
        .map_err(|error| js_err(format!("inner-voice form performance failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner-voice form performance serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a sectioned performance score against its original source.
#[wasm_bindgen]
pub fn replay_form_inner_voices_performance(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedFormInnerVoicesPerformance =
        parse_json(resolved_json, "resolved inner-voice form performance", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_form_inner_voices_performance(&score, &resolved)
        .map_err(|error| js_err(format!("inner-voice form performance replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner-voice form performance replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replace the chordal pad with two sectioned inner voices.
#[wasm_bindgen]
pub fn arrange_form_inner_voices(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::FormInnerVoicesRequest =
        parse_json(request_json, "inner-voice form request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_form_inner_voices(&score, &request)
        .map_err(|error| js_err(format!("inner-voice form failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner-voice form serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a sectioned inner-voice form against its saved source.
#[wasm_bindgen]
pub fn replay_form_inner_voices(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedFormInnerVoices =
        parse_json(resolved_json, "resolved inner-voice form", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_form_inner_voices(&score, &resolved)
        .map_err(|error| js_err(format!("inner-voice form replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("inner-voice form replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Coordinate a source-rhythm countermelody with every written form section.
#[wasm_bindgen]
pub fn arrange_ensemble_form_development(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormDevelopmentRequest =
        parse_json(request_json, "ensemble form development", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_ensemble_form_development(&score, &request)
        .map_err(|error| js_err(format!("ensemble form development failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("ensemble form development serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Develop the form while bounding each adjacent countermelody phrase entry.
#[wasm_bindgen]
pub fn arrange_ensemble_form_development_with_phrase_joins(
    score_json: &str,
    request_json: &str,
    max_leap_semitones: u8,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormDevelopmentRequest =
        parse_json(request_json, "ensemble form development", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_ensemble_form_development_with_phrase_joins(
        &score,
        &request,
        max_leap_semitones,
    )
    .map_err(|error| js_err(format!("ensemble form phrase join failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("ensemble form phrase join serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a form with rhythmic countermelody from its source-bound contract.
#[wasm_bindgen]
pub fn replay_ensemble_form_development(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedEnsembleFormDevelopment =
        parse_json(resolved_json, "resolved ensemble form development", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_ensemble_form_development(&score, &resolved)
        .map_err(|error| js_err(format!("ensemble form development replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("ensemble form development replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Suggest distinct whole-piece treatments with section-specific entrances and textures.
#[wasm_bindgen]
pub fn suggest_ensemble_form_proposals(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormProposalRequest =
        parse_json(request_json, "ensemble form proposal request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::suggest_ensemble_form_proposals(&score, &request)
        .map_err(|error| js_err(format!("ensemble form proposal failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("ensemble form proposal serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild a selected section-specific proposal from its source-bound contract.
#[wasm_bindgen]
pub fn replay_ensemble_form_proposal(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedFormProposal =
        parse_json(resolved_json, "resolved ensemble form proposal", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_ensemble_form_proposal(&score, &resolved)
        .map_err(|error| js_err(format!("ensemble form proposal replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("ensemble form proposal replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Select complete form variants with distinct source-rhythm treatments.
#[wasm_bindgen]
pub fn suggest_developed_form_proposals(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormProposalRequest =
        parse_json(request_json, "developed form proposal request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::suggest_developed_form_proposals(&score, &request)
        .map_err(|error| js_err(format!("developed form proposal failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("developed form proposal serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild a selected form and countermelody treatment from its saved contract.
#[wasm_bindgen]
pub fn replay_developed_form_proposal(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedDevelopedFormProposal =
        parse_json(resolved_json, "resolved developed form proposal", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_developed_form_proposal(&score, &resolved)
        .map_err(|error| js_err(format!("developed form proposal replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("developed form proposal replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Select sectioned arrangements across different locked chord plans.
#[wasm_bindgen]
pub fn suggest_cross_plan_forms(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::CrossPlanFormRequest =
        parse_json(request_json, "cross-plan form request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::suggest_cross_plan_forms(&score, &request)
        .map_err(|error| js_err(format!("cross-plan form search failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("cross-plan form serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Recheck a selected chord plan and form against the exact source score.
#[wasm_bindgen]
pub fn replay_cross_plan_form(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedCrossPlanForm =
        parse_json(resolved_json, "resolved cross-plan form", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_cross_plan_form(&score, &resolved)
        .map_err(|error| js_err(format!("cross-plan form replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("cross-plan form replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Realize a later repeat visit with a different generated ensemble texture.
#[wasm_bindgen]
pub fn arrange_ensemble_form_visits(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormVisitsRequest =
        parse_json(request_json, "ensemble form visits", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_ensemble_form_visits(&score, &request))
        .map_err(|error| js_err(format!("ensemble form visits serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay visit-specific generated events from a saved source-bound contract.
#[wasm_bindgen]
pub fn replay_ensemble_form_visits(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedFormVisits =
        parse_json(resolved_json, "resolved form visits", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::replay_ensemble_form_visits(&score, &resolved))
        .map_err(|error| js_err(format!("ensemble form visits serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Export a repeat-unfolded score for visit-specific generated performance.
#[wasm_bindgen]
pub fn arrange_ensemble_form_visits_score(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleFormVisitsRequest =
        parse_json(request_json, "ensemble form visits score", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_ensemble_form_visits_score(&score, &request))
        .map_err(|error| js_err(format!("ensemble form visits score serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild an unfolded performance score from its source-bound contract.
#[wasm_bindgen]
pub fn replay_ensemble_form_visits_score(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedFormVisits =
        parse_json(resolved_json, "resolved form visits score", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::replay_ensemble_form_visits_score(&score, &resolved))
        .map_err(|error| js_err(format!("ensemble form visits score serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Build a performance copy with independently scheduled source-melody rests.
#[wasm_bindgen]
pub fn arrange_ensemble_with_melody(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::EnsembleMelodyRequest =
        parse_json(request_json, "ensemble melody request", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_ensemble_with_melody(&score, request))
        .map_err(|error| js_err(format!("ensemble melody serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Append a motif-derived countermelody part beneath a selected source melody.
#[wasm_bindgen]
pub fn arrange_countermelody(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::CountermelodyOptions =
        parse_json(options_json, "countermelody options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_countermelody(&score, options))
        .map_err(|error| js_err(format!("countermelody serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Develop source motif rhythm and contour as imitation, inversion, answer or time scaling.
#[wasm_bindgen]
pub fn arrange_countermelody_development(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::CountermelodyDevelopmentRequest =
        parse_json(request_json, "countermelody development request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_countermelody_development(&score, &request)
        .map_err(|error| js_err(format!("countermelody development failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("countermelody development serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild a developed countermelody against the saved source-bound contract.
#[wasm_bindgen]
pub fn replay_countermelody_development(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedCountermelodyDevelopment =
        parse_json(resolved_json, "resolved countermelody development", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_countermelody_development(&score, &resolved)
        .map_err(|error| js_err(format!("countermelody development replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("countermelody development replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Move only explicitly permitted melody notes into preceding rests and develop a countermelody.
#[wasm_bindgen]
pub fn arrange_phrase_melody(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::PhraseMelodyRequest =
        parse_json(request_json, "phrase melody request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::arrange_phrase_melody(&score, &request)
        .map_err(|error| js_err(format!("phrase melody failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("phrase melody serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild a phrase melody from its saved source-bound settings.
#[wasm_bindgen]
pub fn replay_phrase_melody(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedPhraseMelody =
        parse_json(resolved_json, "resolved phrase melody", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::replay_phrase_melody(&score, &resolved)
        .map_err(|error| js_err(format!("phrase melody replay failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("phrase melody replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Select bounded, source-bound arrangements across harmony, rhythm and melody techniques.
#[wasm_bindgen]
pub fn suggest_integrated_arrangements(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::IntegratedArrangementRequest =
        parse_json(request_json, "integrated arrangement request", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::suggest_integrated_arrangements(&score, &request)
        .map_err(|error| js_err(format!("integrated arrangement failed: {error}")))?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("integrated arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay one selected integrated arrangement with all source and budget checks.
#[wasm_bindgen]
pub fn replay_integrated_arrangement(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedIntegratedArrangement =
        parse_json(resolved_json, "resolved integrated arrangement", MAX_HARMONY_REPLAY_JSON_BYTES)?;
    let score = acorde_core::replay_integrated_arrangement(&score, &resolved)
        .map_err(|error| js_err(format!("integrated arrangement replay failed: {error}")))?;
    serde_json::to_string(&score)
        .map_err(|error| js_err(format!("integrated arrangement replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Return a bounded set of distinct, replayable whole-score arrangements.
#[wasm_bindgen]
pub fn suggest_arrangement_proposals(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ArrangementProposalRequest =
        parse_json(request_json, "arrangement proposal request", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::suggest_arrangement_proposals(&score, &request))
        .map_err(|error| js_err(format!("arrangement proposal serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Rebuild one selected proposal from its resolved, source-bound contract.
#[wasm_bindgen]
pub fn replay_arrangement_proposal(score_json: &str, resolved_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedArrangementProposal =
        parse_json(resolved_json, "resolved arrangement proposal", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::replay_arrangement_proposal(&score, &resolved))
        .map_err(|error| js_err(format!("arrangement proposal replay serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replace selected generated measures while preserving source and locks.
#[wasm_bindgen]
pub fn regenerate_arrangement_region(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ArrangementRegionRequest =
        parse_json(request_json, "arrangement region request", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::regenerate_arrangement_region(&score, request))
        .map_err(|error| js_err(format!("arrangement region serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Generate accompaniment sections and revoice only their free-bass block chords.
#[wasm_bindgen]
pub fn arrange_sections_with_voice_leading(score_json: &str, sections_json: &str, voicing_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let sections: acorde_core::SectionedAccordionOptions =
        parse_json(sections_json, "sectioned arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let voicing: acorde_core::AccordionVoicingOptions =
        parse_json(voicing_json, "accompaniment voicing options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_sections_with_voice_leading(&score, sections, voicing))
        .map_err(|error| js_err(format!("voice-led sectioned arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Revoice free-bass block chords while preserving harmony, melody and rhythm.
#[wasm_bindgen]
pub fn arrange_with_voice_leading(score_json: &str, layers_json: &str, voicing_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let layers: acorde_core::LayeredAccordionOptions =
        parse_json(layers_json, "layered arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    let voicing: acorde_core::AccordionVoicingOptions =
        parse_json(voicing_json, "accompaniment voicing options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_with_voice_leading(&score, layers, voicing))
        .map_err(|error| js_err(format!("voice-led arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Sustain an explicitly selected bass note, with optional chord-based melodic layers.
#[wasm_bindgen]
pub fn arrange_with_drone(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::AccordionDroneOptions =
        parse_json(options_json, "drone arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_with_drone(&score, options))
        .map_err(|error| js_err(format!("drone arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Compose arbitrary supported layers and return a versioned, replayable configuration.
#[wasm_bindgen]
pub fn arrange_accordion_layers(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::LayeredAccordionOptions =
        parse_json(options_json, "layered arrangement options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_accordion_layers(&score, options))
        .map_err(|error| js_err(format!("layered arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a versioned free layer configuration against the matching source score.
#[wasm_bindgen]
pub fn arrange_from_resolved_layers(
    score_json: &str,
    config_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_core::AccordionLayerConfig =
        parse_json(config_json, "resolved layers", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_from_resolved_layers(&score, config))
        .map_err(|error| js_err(format!("layered arrangement serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Select a compatible free layer combination with a decimal u64 seed.
#[wasm_bindgen]
pub fn shuffle_accordion_layers(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::AccordionLayerShuffleOptions =
        parse_json(request_json, "layer shuffle request", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::shuffle_accordion_layers(&score, request))
        .map_err(|error| js_err(format!("layer shuffle result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Describe stable accordion preset IDs, constraints and contract version.
#[wasm_bindgen]
pub fn accordion_preset_capabilities() -> Result<String, JsValue> {
    serde_json::to_string(&acorde_core::accordion_preset_capabilities())
        .map_err(|error| js_err(format!("preset capabilities serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Arrange a score from a chosen preset ID and explicit chord selection.
/// Deterministically insert conservative passing or neighbor notes into a cloned score.
#[wasm_bindgen]
pub fn insert_melodic_notes(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::MelodicInsertionOptions = parse_json(options_json, "melodic insertion options", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::insert_melodic_notes(&score, options)).map_err(|error| js_err(format!("melodic insertion result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Evaluate explicit harmony and local keys, then apply the selected melodic insertions.
#[wasm_bindgen]
pub fn insert_melodic_notes_with_context(
    score_json: &str,
    options_json: &str,
    context_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::MelodicInsertionOptions =
        parse_json(options_json, "melodic insertion options", MAX_OPTIONS_JSON_BYTES)?;
    let context: acorde_core::MelodicInsertionContext =
        parse_json(context_json, "melodic insertion context", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::insert_melodic_notes_with_context(
        &score, options, &context,
    ))
    .map_err(|error| js_err(format!("contextual melodic insertion serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
#[wasm_bindgen]
pub fn arrange_accordion_preset(
    score_json: &str,
    selection_json: &str,
    preset_id: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let selection: acorde_core::AccordionPresetSelection =
        parse_json(selection_json, "preset selection", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_accordion_preset(
        &score, selection, preset_id,
    ))
    .map_err(|error| js_err(format!("preset result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Recreate a score from a resolved configuration, without sampling.
#[wasm_bindgen]
pub fn arrange_from_resolved_preset(
    score_json: &str,
    config_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_core::AccordionPresetConfig =
        parse_json(config_json, "resolved preset", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_from_resolved_preset(&score, config))
        .map_err(|error| js_err(format!("preset result serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Choose and arrange an eligible preset with a 64-bit decimal seed.
#[wasm_bindgen]
pub fn shuffle_accordion_preset(
    score_json: &str,
    request_json: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::AccordionShuffleOptions =
        parse_json(request_json, "shuffle request", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::shuffle_accordion_preset(&score, request))
        .map_err(|error| js_err(format!("shuffle result serialization failed: {error}")))
}

/// Return the total duration of a score in seconds (uses score tempo and repeat structure).
#[wasm_bindgen]
pub fn score_duration_secs(score_json: &str) -> Result<f64, JsValue> {
    let score = score_from_json(score_json)?;
    Ok(acorde_core::score_duration_secs(&score))
}

/// Duration in seconds for measures `start_measure..=end_measure` (0-based, inclusive).
///
/// Useful for computing progress-bar lengths when `loop_region` is active.
#[wasm_bindgen]
pub fn score_duration_secs_region(
    score_json: &str,
    start_measure: usize,
    end_measure: usize,
) -> Result<f64, JsValue> {
    let score = score_from_json(score_json)?;
    Ok(acorde_core::score_duration_secs_region(
        &score,
        (start_measure, end_measure),
    ))
}

/// Respell all pitches in a score (no undo). Returns the modified score as a JSON string.
///
/// `prefer_flat`: when `true` uses flat spellings (e.g. Db instead of C#).
#[wasm_bindgen]
pub fn respell_score(score_json: &str, prefer_flat: bool) -> Result<String, JsValue> {
    let mut score = score_from_json(score_json)?;
    acorde_core::respell_score(&mut score, prefer_flat);
    score_to_json(&score)
}

/// Respell all pitches to match the score's key signature (no undo).
///
/// Flat-key signatures use flat spellings; sharp-key and C major use sharps.
#[wasm_bindgen]
pub fn respell_score_to_key(score_json: &str) -> Result<String, JsValue> {
    let mut score = score_from_json(score_json)?;
    acorde_core::respell_score_to_key(&mut score);
    score_to_json(&score)
}

/// Return the number of beats available in a voice before the measure is full (≥ 0.0).
///
/// Correctly accounts for tuplet scaling via `Note::beats()`.
/// Returns an error if any index is out of range.
#[wasm_bindgen]
pub fn measure_beats_remaining(
    score_json: &str,
    part_index: usize,
    staff_index: usize,
    measure_index: usize,
    voice_index: usize,
) -> Result<f64, JsValue> {
    let score = score_from_json(score_json)?;
    acorde_core::measure_beats_remaining(
        &score,
        part_index,
        staff_index,
        measure_index,
        voice_index,
    )
    .map_err(js_err)
}

/// Convert a MIDI note number (0–127) to a `Pitch` JSON object.
///
/// `prefer_flat`: `true` = Db/Eb/Gb/Ab/Bb spelling; `false` = C#/D#/F#/G#/A#.
#[wasm_bindgen]
pub fn pitch_from_midi(midi: u8, prefer_flat: bool) -> Result<String, JsValue> {
    let pitch = acorde_core::Pitch::from_midi(midi, prefer_flat);
    serde_json::to_string(&pitch).map_err(|e| js_err(format!("pitch serialization failed: {e}")))
}

/// Parse scientific pitch notation (`"C4"`, `"F#5"`, `"Bb3"`) into a `Pitch` JSON object.
///
/// Returns an error if the string cannot be parsed.
#[wasm_bindgen]
pub fn pitch_from_str(s: &str) -> Result<String, JsValue> {
    let pitch: acorde_core::Pitch = s
        .parse()
        .map_err(|_| js_err(format!("invalid pitch string: {s}")))?;
    serde_json::to_string(&pitch).map_err(|e| js_err(format!("pitch serialization failed: {e}")))
}

// ── Theory ────────────────────────────────────────────────────────────────────

/// Compute the signed chromatic interval from `pitch1` to `pitch2`.
///
/// Returns an `Interval` JSON object with fields `semitones` (signed i16) and a
/// `display` string such as `"P5"`, `"M3"`, `"m7"`.
#[wasm_bindgen]
pub fn interval_between(pitch1_json: &str, pitch2_json: &str) -> Result<String, JsValue> {
    let a: acorde_core::Pitch = serde_json::from_str(pitch1_json)
        .map_err(|e| js_err(format!("invalid pitch1 JSON: {e}")))?;
    let b: acorde_core::Pitch = serde_json::from_str(pitch2_json)
        .map_err(|e| js_err(format!("invalid pitch2 JSON: {e}")))?;
    let iv = acorde_core::Interval::between(&a, &b);
    serde_json::to_string(&iv).map_err(|e| js_err(format!("interval serialization failed: {e}")))
}

/// Return the accidental alter (`-1`, `0`, or `+1`) for a diatonic step in a key signature.
///
/// `step_char`: single letter `"C"`, `"D"`, `"E"`, `"F"`, `"G"`, `"A"`, or `"B"` (case-insensitive).
#[wasm_bindgen]
pub fn key_alter_for_step(key_json: &str, step_char: &str) -> Result<i8, JsValue> {
    let key: acorde_core::KeySignature =
        serde_json::from_str(key_json).map_err(|e| js_err(format!("invalid key JSON: {e}")))?;
    let step = acorde_core::Step::from_char(
        step_char
            .chars()
            .next()
            .ok_or_else(|| js_err("empty step_char"))?,
    )
    .ok_or_else(|| js_err(format!("invalid step character: {step_char}")))?;
    Ok(key.alter_for_step(&step))
}

/// True if `pitch` is diatonic to the given key signature (octave-independent).
#[wasm_bindgen]
pub fn key_contains_pitch(key_json: &str, pitch_json: &str) -> Result<bool, JsValue> {
    let key: acorde_core::KeySignature =
        serde_json::from_str(key_json).map_err(|e| js_err(format!("invalid key JSON: {e}")))?;
    let pitch: acorde_core::Pitch =
        serde_json::from_str(pitch_json).map_err(|e| js_err(format!("invalid pitch JSON: {e}")))?;
    Ok(key.contains_pitch(&pitch))
}

/// Human-readable key name: `"C major"`, `"G major"`, `"F# minor"`, `"Bb major"` etc.
#[wasm_bindgen]
pub fn key_display_name(key_json: &str) -> Result<String, JsValue> {
    let key: acorde_core::KeySignature =
        serde_json::from_str(key_json).map_err(|e| js_err(format!("invalid key JSON: {e}")))?;
    Ok(key.display_name())
}

/// Detect the chord name from a JSON array of `Pitch` objects.
///
/// Returns a `ChordSymbol` JSON object, or JSON `null` if fewer than 2 pitches are
/// provided or no template matches.
/// Inversions are detected automatically; slash-chord bass is set when applicable.
#[wasm_bindgen]
pub fn detect_chord(pitches_json: &str) -> Result<String, JsValue> {
    let pitches: Vec<acorde_core::Pitch> = serde_json::from_str(pitches_json)
        .map_err(|e| js_err(format!("invalid pitches JSON: {e}")))?;
    let result = acorde_core::detect_chord(&pitches);
    serde_json::to_string(&result).map_err(|e| js_err(format!("chord serialization failed: {e}")))
}

/// Add display chord symbols backed by actual lower-hand block chords in a source score.
/// Returns JSON with a newly annotated score, source/target note addresses, count and
/// diagnostics. Neither input is modified; an absent source lower staff adds no symbols.
#[wasm_bindgen]
pub fn annotate_authored_chords(
    target_json: &str,
    source_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let target = score_from_json(target_json)?;
    let source = score_from_json(source_json)?;
    let options: acorde_core::AuthoredChordOptions =
        parse_json(options_json, "options", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_core::annotate_from_authored_chords(&target, &source, &options);
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("authored chord serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Extract exact source chord positions and a loss-aware preset selection.
#[wasm_bindgen]
pub fn extract_chord_plan(score_json: &str, options_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let options: acorde_core::ChordPlanExtractionOptions =
        parse_json(options_json, "chord plan extraction", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::extract_chord_plan(&score, &options))
        .map_err(|error| js_err(format!("chord plan serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Suggest bounded, explicitly attributed chord plans from a canonical melody.
#[wasm_bindgen]
pub fn suggest_chord_plans(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ChordProposalRequest =
        parse_json(request_json, "chord proposal", MAX_CHORD_PLAN_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::suggest_chord_plans(&score, &request))
        .map_err(|error| js_err(format!("chord proposals serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Reharmonize while retaining selected zero-based source-plan entry indices.
#[wasm_bindgen]
pub fn suggest_chord_plans_at_positions(score_json: &str, request_json: &str, positions_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ChordProposalRequest =
        parse_json(request_json, "chord proposal", MAX_CHORD_PLAN_JSON_BYTES)?;
    let positions: Vec<acorde_core::ChordPlanPosition> =
        parse_json(positions_json, "harmonic positions", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::suggest_chord_plans_at_positions(&score, &request, &positions))
        .map_err(|error| js_err(format!("positioned chord proposals serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Reharmonize while retaining selected zero-based source-plan entry indices.
#[wasm_bindgen]
pub fn suggest_chord_plans_with_locks(score_json: &str, request_json: &str, locks_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ChordProposalRequest =
        parse_json(request_json, "chord proposal", MAX_CHORD_PLAN_JSON_BYTES)?;
    let locks: Vec<usize> = parse_json(locks_json, "chord locks", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::suggest_chord_plans_with_locks(&score, &request, &locks))
        .map_err(|error| js_err(format!("locked chord proposals serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Build harmonic-change positions from caller-authored phrase pacing.
#[wasm_bindgen]
pub fn suggest_phrase_harmony(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::PhraseHarmonyRequest =
        parse_json(request_json, "phrase harmony request", MAX_OPTIONS_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::suggest_phrase_harmony(&score, &request))
        .map_err(|error| js_err(format!("phrase harmony serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Assess each proposed harmony against the strict built-in preset engine.
#[wasm_bindgen]
pub fn assess_chord_presets(score_json: &str, request_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let request: acorde_core::ChordProposalRequest =
        parse_json(request_json, "chord proposal", MAX_CHORD_PLAN_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::assess_chord_presets(&score, &request))
        .map_err(|error| js_err(format!("chord preset assessment serialization failed: {error}")))
}

#[cfg(feature = "unstable-arrangement")]
/// Replay a persisted chord proposal through an independently selected preset.
#[wasm_bindgen]
pub fn arrange_from_chord_proposal(
    score_json: &str,
    resolved_json: &str,
    preset_id: &str,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let resolved: acorde_core::ResolvedChordProposal =
        parse_json(resolved_json, "resolved chord proposal", MAX_CHORD_PLAN_JSON_BYTES)?;
    serde_json::to_string(&acorde_core::arrange_from_chord_proposal(
        &score, &resolved, preset_id,
    ))
    .map_err(|error| js_err(format!("proposed arrangement serialization failed: {error}")))
}

/// Return the Roman numeral analysis of a chord in the context of a key.
///
/// `chord_json`: JSON-encoded `ChordSymbol` (e.g. `{"root":"G","kind":"dominant","bass":null}`).
/// `key_json`: JSON-encoded `KeySignature` (e.g. `{"fifths":0,"mode":"major"}`).
/// Returns a JSON string such as `"V7"`, `"ii"`, `"viio"`, or JSON `null` if the chord root
/// falls outside the key's scale.
#[wasm_bindgen]
pub fn roman_numeral(chord_json: &str, key_json: &str) -> Result<String, JsValue> {
    let chord: acorde_core::ChordSymbol =
        serde_json::from_str(chord_json).map_err(|e| js_err(format!("invalid chord JSON: {e}")))?;
    let key: acorde_core::KeySignature =
        serde_json::from_str(key_json).map_err(|e| js_err(format!("invalid key JSON: {e}")))?;
    let result = acorde_core::roman_numeral(&chord, &key);
    serde_json::to_string(&result).map_err(|e| js_err(format!("serialization failed: {e}")))
}

/// Find the scale that best fits a set of pitches.
///
/// `pitches_json`: JSON array of `Pitch` objects.
/// Returns a JSON `Scale` object (`{"root":{…},"kind":"Major"}`) or JSON `null` if the array
/// is empty.
#[wasm_bindgen]
pub fn best_fit_scale(pitches_json: &str) -> Result<String, JsValue> {
    let pitches: Vec<acorde_core::Pitch> = serde_json::from_str(pitches_json)
        .map_err(|e| js_err(format!("invalid pitches JSON: {e}")))?;
    let result = acorde_core::Scale::best_fit(&pitches);
    serde_json::to_string(&result).map_err(|e| js_err(format!("serialization failed: {e}")))
}

/// MIDI note number of the middle staff line for a `Clef` JSON value.
///
/// Used for stem direction heuristics. Treble=71 (B4), Bass=50 (D3), Alto=60 (C4),
/// Tenor=57 (A3), Percussion=71.
#[wasm_bindgen]
pub fn clef_middle_line_midi(clef_json: &str) -> Result<u8, JsValue> {
    let clef: acorde_core::Clef =
        serde_json::from_str(clef_json).map_err(|e| js_err(format!("invalid clef JSON: {e}")))?;
    Ok(clef.middle_line_midi())
}

/// Suggest stem direction for a set of pitches in a given clef.
///
/// Returns `true` if the stem should point up (average MIDI < middle line),
/// `false` for stem down. Empty pitch arrays (rests) always return `true`.
///
/// `pitches_json`: JSON array of `Pitch` objects.
/// `clef_json`: JSON-encoded `Clef` value (e.g. `"\"Treble\""`).
#[wasm_bindgen]
pub fn suggested_stem_up(pitches_json: &str, clef_json: &str) -> Result<bool, JsValue> {
    let pitches: Vec<acorde_core::Pitch> = serde_json::from_str(pitches_json)
        .map_err(|e| js_err(format!("invalid pitches JSON: {e}")))?;
    let clef: acorde_core::Clef =
        serde_json::from_str(clef_json).map_err(|e| js_err(format!("invalid clef JSON: {e}")))?;
    Ok(acorde_core::suggested_stem_up(&pitches, &clef))
}

/// Compute recommended `BeamState` values for a voice's notes.
///
/// Groups beamable notes (eighth or shorter, non-rest) within beat boundaries
/// derived from the time signature. Returns a JSON array of `BeamState` strings.
///
/// `notes_json`: JSON array of `Note` objects (a full voice).
/// `time_sig_json`: JSON-encoded `TimeSignature`.
#[wasm_bindgen]
pub fn compute_beams(notes_json: &str, time_sig_json: &str) -> Result<String, JsValue> {
    let notes: Vec<acorde_core::Note> =
        serde_json::from_str(notes_json).map_err(|e| js_err(format!("invalid notes JSON: {e}")))?;
    let time_sig: acorde_core::TimeSignature = serde_json::from_str(time_sig_json)
        .map_err(|e| js_err(format!("invalid time_sig JSON: {e}")))?;
    let states = acorde_core::compute_beams(&notes, &time_sig);
    serde_json::to_string(&states).map_err(|e| js_err(format!("beam serialization failed: {e}")))
}

/// Write meter-aware beam states into every voice of a score (JSON string) that has no
/// authored beams, and return the updated score JSON.
///
/// Use this for newly composed notes: afterwards `render_score_svg` and
/// `serialize_musicxml` show the same beat-based groups without any display option.
/// Voices that already carry a beam state are left unchanged, and notes marked
/// `explicit_unbeamed` stay flagged. See `acorde_core::Score::apply_auto_beams`.
#[wasm_bindgen]
pub fn apply_auto_beams(score_json: &str) -> Result<String, JsValue> {
    let mut score = score_from_json(score_json)?;
    score.apply_auto_beams();
    score_to_json(&score)
}

/// Return the stable i18n key for a JSON-encoded `Command`.
///
/// Returns strings like `"AddNote"`, `"SetTempo"`, etc.
/// Use this to look up translations without hard-coding English labels.
#[wasm_bindgen]
pub fn command_key_from_json(cmd_json: &str) -> Result<String, JsValue> {
    let cmd: acorde_core::Command =
        serde_json::from_str(cmd_json).map_err(|e| js_err(format!("invalid command JSON: {e}")))?;
    Ok(acorde_core::command_key(&cmd))
}

// ── ScoreEngine ───────────────────────────────────────────────────────────────

/// JavaScript-visible wrapper around `acorde_core::ScoreEngine`.
///
/// All Score and Command values are passed as JSON strings.
#[wasm_bindgen]
pub struct ScoreEngine {
    inner: acorde_core::ScoreEngine,
}

impl Default for ScoreEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl ScoreEngine {
    /// Create a new engine with a default score.
    #[wasm_bindgen(constructor)]
    pub fn new() -> ScoreEngine {
        ScoreEngine {
            inner: acorde_core::ScoreEngine::new(),
        }
    }

    /// Return the current score as a JSON string.
    pub fn get_score(&self) -> Result<String, JsValue> {
        score_to_json(&self.inner.score)
    }

    /// Return the current undo/redo version counter.
    pub fn get_version(&self) -> u64 {
        self.inner.version
    }

    /// Apply a command (JSON string). Returns a [`ChangeHint`] JSON string on success.
    pub fn apply(&mut self, cmd_json: &str) -> Result<String, JsValue> {
        let cmd: Command = serde_json::from_str(cmd_json)
            .map_err(|e| js_err(format!("invalid command JSON: {e}")))?;
        let hint = self.inner.apply(cmd).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear a chord-symbol harmony range from typed `NoteAddr` JSON values.
    ///
    /// `start_json` identifies the note carrying the chord symbol. `end_json` is either a
    /// `NoteAddr` object or JSON `null` to clear the range. The operation is undoable and is
    /// equivalent to applying the `SetHarmonyRange` command directly.
    pub fn set_harmony_range(
        &mut self,
        start_json: &str,
        end_json: &str,
    ) -> Result<String, JsValue> {
        let start: acorde_core::NoteAddr =
            parse_json(start_json, "harmony range start", MAX_SMALL_JSON_BYTES)?;
        let end: Option<acorde_core::NoteAddr> =
            parse_json(end_json, "harmony range end", MAX_SMALL_JSON_BYTES)?;
        let command = acorde_core::Command::SetHarmonyRange({
            let mut value = acorde_core::SetHarmonyRangeCmd::default();
            value.part_index = start.part;
            value.staff_index = start.staff;
            value.measure_index = start.measure;
            value.voice = start.voice;
            value.note_index = start.note;
            value.end = end;
            value
        });
        let hint = self.inner.apply(command).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear a staff's tablature configuration from typed JSON.
    ///
    /// `config_json` is either a [`TablatureConfig`] object or JSON `null`. The operation is
    /// undoable and is equivalent to applying the `SetTablatureConfig` command directly.
    pub fn set_tablature_config(
        &mut self,
        part_index: usize,
        staff_index: usize,
        config_json: &str,
    ) -> Result<String, JsValue> {
        let config: Option<acorde_core::TablatureConfig> =
            parse_json(config_json, "tablature config", MAX_SMALL_JSON_BYTES)?;
        let command =
            acorde_core::Command::SetTablatureConfig(acorde_core::SetTablatureConfigCmd {
                part_index,
                staff_index,
                config,
            });
        let hint = self.inner.apply(command).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear MusicXML-compatible note placement offsets in tenths.
    pub fn set_note_placement(
        &mut self,
        note_json: &str,
        offset_x: Option<f64>,
        offset_y: Option<f64>,
        relative_x: Option<f64>,
        relative_y: Option<f64>,
    ) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr =
            parse_json(note_json, "note placement address", MAX_SMALL_JSON_BYTES)?;
        let command = acorde_core::Command::SetNotePlacement({
            let mut value = acorde_core::SetNotePlacementCmd::default();
            value.part_index = addr.part;
            value.staff_index = addr.staff;
            value.measure_index = addr.measure;
            value.voice = addr.voice;
            value.note_index = addr.note;
            value.offset_x = offset_x;
            value.offset_y = offset_y;
            value.relative_x = relative_x;
            value.relative_y = relative_y;
            value
        });
        let hint = self.inner.apply(command).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Undo the last command. Returns a [`ChangeHint`] JSON string on success.
    pub fn undo(&mut self) -> Result<String, JsValue> {
        let hint = self.inner.undo().map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Redo the last undone command. Returns a [`ChangeHint`] JSON string on success.
    pub fn redo(&mut self) -> Result<String, JsValue> {
        let hint = self.inner.redo().map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Apply multiple commands as a single undoable batch. Returns a [`ChangeHint`] JSON string.
    pub fn apply_batch(&mut self, cmds_json: &str) -> Result<String, JsValue> {
        let cmds: Vec<Command> = serde_json::from_str(cmds_json)
            .map_err(|e| js_err(format!("invalid commands JSON: {e}")))?;
        let hint = self.inner.batch_apply(cmds).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Apply multiple commands as a single undoable batch with an explicit label.
    ///
    /// The `label` is used as the undo/redo key (e.g. `"ApplyAI"`, `"PasteSelection"`).
    pub fn apply_batch_labeled(&mut self, cmds_json: &str, label: &str) -> Result<String, JsValue> {
        let cmds: Vec<Command> = serde_json::from_str(cmds_json)
            .map_err(|e| js_err(format!("invalid commands JSON: {e}")))?;
        let hint = self
            .inner
            .batch_apply_labeled(cmds, label)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Replace the entire score (JSON string).
    pub fn replace_score(&mut self, score_json: &str) -> Result<(), JsValue> {
        let score = score_from_json(score_json)?;
        self.inner
            .try_replace_score(score)
            .map_err(|err| JsValue::from_str(&err.to_string()))
    }

    /// Copy a voice into the engine's clipboard.
    pub fn copy_voice(
        &mut self,
        part_index: usize,
        staff_index: usize,
        measure_index: usize,
        voice_index: usize,
    ) -> Result<(), JsValue> {
        self.inner
            .copy_voice(part_index, staff_index, measure_index, voice_index)
            .map_err(js_err)
    }

    /// Paste the clipboard into a voice (undo-able). Returns a [`ChangeHint`] JSON string.
    pub fn paste_voice(
        &mut self,
        part_index: usize,
        staff_index: usize,
        measure_index: usize,
        voice_index: usize,
    ) -> Result<String, JsValue> {
        let hint = self
            .inner
            .paste_voice(part_index, staff_index, measure_index, voice_index)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Label of the next undoable command, or `undefined` if nothing to undo.
    pub fn get_undo_label(&self) -> Option<String> {
        self.inner.undo_label()
    }

    /// Label of the next redoable command, or `undefined` if nothing to redo.
    pub fn get_redo_label(&self) -> Option<String> {
        self.inner.redo_label()
    }

    /// i18n key of the next undoable command (e.g. `"SetTempo"`), or `undefined`.
    pub fn get_undo_key(&self) -> Option<String> {
        self.inner.undo_key()
    }

    /// i18n key of the next redoable command, or `undefined`.
    pub fn get_redo_key(&self) -> Option<String> {
        self.inner.redo_key()
    }

    /// Copy a range of voice measures into the range clipboard.
    ///
    /// `start_json` / `end_json` are JSON-encoded `NoteAddr` objects.
    /// `start` and `end` must share the same `part`, `staff`, and `voice`.
    pub fn copy_range(&mut self, start_json: &str, end_json: &str) -> Result<(), JsValue> {
        let start: acorde_core::NoteAddr = serde_json::from_str(start_json)
            .map_err(|e| js_err(format!("invalid start NoteAddr: {e}")))?;
        let end: acorde_core::NoteAddr = serde_json::from_str(end_json)
            .map_err(|e| js_err(format!("invalid end NoteAddr: {e}")))?;
        self.inner.copy_range(start, end).map_err(js_err)
    }

    /// Paste the range clipboard at `target` (undo-able). Returns a [`ChangeHint`] JSON string.
    pub fn paste_range(&mut self, target_json: &str) -> Result<String, JsValue> {
        let target: acorde_core::NoteAddr = serde_json::from_str(target_json)
            .map_err(|e| js_err(format!("invalid target NoteAddr: {e}")))?;
        let hint = self.inner.paste_range(target).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Paste a versioned ScoreFragment at `target_json` as one undoable command.
    ///
    /// The fragment and target use the same JSON schema as the native core
    /// API. System clipboard access remains a host responsibility.
    pub fn paste_score_fragment(
        &mut self,
        fragment_json: &str,
        target_json: &str,
    ) -> Result<String, JsValue> {
        let fragment: acorde_core::ScoreFragment =
            parse_json(fragment_json, "score fragment", MAX_SCORE_JSON_BYTES)?;
        let target: acorde_core::NoteAddr =
            parse_json(target_json, "score fragment target", MAX_SMALL_JSON_BYTES)?;
        let hint = self
            .inner
            .paste_score_fragment(fragment, target)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Export the command history as a JSON string for crash recovery or replay.
    ///
    /// The result can be stored and later restored with [`restore_history`].
    pub fn export_history(&self) -> Result<String, JsValue> {
        let h = self.inner.export_history();
        serde_json::to_string(&h).map_err(|e| js_err(format!("history serialization failed: {e}")))
    }

    /// Compare two exported histories without replaying them.
    pub fn compare_histories(left_json: &str, right_json: &str) -> Result<String, JsValue> {
        let left: acorde_core::EngineHistory =
            parse_json(left_json, "left history", MAX_SCORE_JSON_BYTES)?;
        let right: acorde_core::EngineHistory =
            parse_json(right_json, "right history", MAX_SCORE_JSON_BYTES)?;
        serde_json::to_string(&left.compare(&right))
            .map_err(|e| js_err(format!("history comparison serialization failed: {e}")))
    }

    /// Return explainable details when two exported histories diverge.
    pub fn history_conflict(left_json: &str, right_json: &str) -> Result<String, JsValue> {
        let left: acorde_core::EngineHistory =
            parse_json(left_json, "left history", MAX_SCORE_JSON_BYTES)?;
        let right: acorde_core::EngineHistory =
            parse_json(right_json, "right history", MAX_SCORE_JSON_BYTES)?;
        serde_json::to_string(&left.conflict(&right))
            .map_err(|e| js_err(format!("history conflict serialization failed: {e}")))
    }

    /// Append a remote history when it is a safe extension of the current command log.
    pub fn append_history_extension(&mut self, json: &str) -> Result<usize, JsValue> {
        let history: acorde_core::EngineHistory =
            parse_json(json, "incoming history", MAX_SCORE_JSON_BYTES)?;
        self.inner
            .append_history_extension(&history)
            .map_err(js_err)
    }

    /// Restore an engine from a previously exported history JSON string.
    ///
    /// Replays all commands against the initial score. Returns an error if replay fails.
    pub fn restore_history(&mut self, json: &str) -> Result<(), JsValue> {
        let history: acorde_core::EngineHistory =
            serde_json::from_str(json).map_err(|e| js_err(format!("invalid history JSON: {e}")))?;
        let restored = acorde_core::ScoreEngine::from_history(history).map_err(js_err)?;
        self.inner = restored;
        Ok(())
    }

    /// Toggle slur between two notes. Returns a [`ChangeHint`] JSON string.
    ///
    /// `start_json` and `end_json` are JSON-encoded `NoteAddr` objects.
    pub fn toggle_slur(&mut self, start_json: &str, end_json: &str) -> Result<String, JsValue> {
        let start: acorde_core::NoteAddr = serde_json::from_str(start_json)
            .map_err(|e| js_err(format!("invalid start NoteAddr: {e}")))?;
        let end: acorde_core::NoteAddr = serde_json::from_str(end_json)
            .map_err(|e| js_err(format!("invalid end NoteAddr: {e}")))?;
        let hint = self.inner.toggle_slur(start, end).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Add a new staff to an existing part. Returns a [`ChangeHint`] JSON string.
    ///
    /// `clef`: `"Treble"` / `"Bass"` / `"Alto"` / `"Tenor"` / `"Percussion"`, or an octave or C
    /// clef (`"Treble8vb"`, `"Treble8va"`, `"Bass8vb"`, `"Bass8va"`, `"Soprano"`,
    /// `"MezzoSoprano"`, `"Baritone"`).
    pub fn add_staff(&mut self, part_index: usize, clef: &str) -> Result<String, JsValue> {
        let clef = acorde_core::Clef::from_name(clef).unwrap_or(acorde_core::Clef::Treble);
        let hint = self.inner.add_staff(part_index, clef).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Delete a staff from a part. Fails if it is the last remaining staff.
    /// Returns a [`ChangeHint`] JSON string.
    pub fn delete_staff(
        &mut self,
        part_index: usize,
        staff_index: usize,
    ) -> Result<String, JsValue> {
        let hint = self
            .inner
            .delete_staff(part_index, staff_index)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear the tuplet on a note (undo-able). Returns a [`ChangeHint`] JSON string.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `tuplet_json`: JSON-encoded `TupletInfo`, or `"null"` to clear.
    pub fn set_tuplet(&mut self, addr_json: &str, tuplet_json: &str) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let tuplet: Option<acorde_core::TupletInfo> = serde_json::from_str(tuplet_json)
            .map_err(|e| js_err(format!("invalid tuplet JSON: {e}")))?;
        let hint = self.inner.set_tuplet(addr, tuplet).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Respell all pitches in the score (undo-able). Returns a [`ChangeHint`] JSON string.
    ///
    /// `prefer_flat`: when `true` uses flat spellings (e.g. Db instead of C#).
    pub fn respell_score(&mut self, prefer_flat: bool) -> Result<String, JsValue> {
        let hint = self.inner.respell_score(prefer_flat).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Respell all pitches to match the key signature (undo-able). Returns a [`ChangeHint`] JSON string.
    pub fn respell_score_to_key(&mut self) -> Result<String, JsValue> {
        let hint = self.inner.respell_score_to_key().map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Respell one staff's measure range `start_measure..end_measure` (end exclusive, undo-able).
    /// Returns a [`ChangeHint`] JSON string.
    ///
    /// `policy`: `"flat"`, `"sharp"`, or `"key"` (the key signature in effect at each measure).
    /// Tie chains crossing the range boundary keep one spelling.
    pub fn respell_staff_region(
        &mut self,
        part_index: usize,
        staff_index: usize,
        start_measure: usize,
        end_measure: usize,
        policy: &str,
    ) -> Result<String, JsValue> {
        let policy: acorde_core::RespellPolicy =
            serde_json::from_value(serde_json::Value::String(policy.to_string()))
                .map_err(|e| js_err(format!("invalid respell policy: {e}")))?;
        let hint = self
            .inner
            .respell_staff_region(part_index, staff_index, start_measure, end_measure, policy)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear the stem direction on a note (undo-able). Returns a [`ChangeHint`] JSON string.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `stem_up_json`: `"true"` (up) | `"false"` (down) | `"null"` (auto).
    pub fn set_stem(&mut self, addr_json: &str, stem_up_json: &str) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let stem_up: Option<bool> = serde_json::from_str(stem_up_json)
            .map_err(|e| js_err(format!("invalid stem_up value: {e}")))?;
        let hint = self.inner.set_stem(addr, stem_up).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set the duration and dot count on a note (undo-able). Returns a [`ChangeHint`] JSON string.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `duration_json`: JSON-encoded `Duration` such as `"Quarter"`.
    pub fn set_duration(
        &mut self,
        addr_json: &str,
        duration_json: &str,
        dot_count: u8,
    ) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let duration: acorde_core::Duration = serde_json::from_str(duration_json)
            .map_err(|e| js_err(format!("invalid duration: {e}")))?;
        let hint = self
            .inner
            .set_duration(addr, duration, dot_count)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear the arpeggio direction on a note (undo-able). Returns a [`ChangeHint`] JSON string.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `direction_json`: `"true"` (up) | `"false"` (down) | `"null"` (clear).
    pub fn set_arpeggio(
        &mut self,
        addr_json: &str,
        direction_json: &str,
    ) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let direction: Option<bool> = serde_json::from_str(direction_json)
            .map_err(|e| js_err(format!("invalid direction value: {e}")))?;
        let hint = self.inner.set_arpeggio(addr, direction).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Toggle a trill line span between two notes.
    ///
    /// `start_json` / `end_json`: JSON-encoded `NoteAddr`.
    pub fn toggle_trill_line(
        &mut self,
        start_json: &str,
        end_json: &str,
    ) -> Result<String, JsValue> {
        let start: acorde_core::NoteAddr = serde_json::from_str(start_json)
            .map_err(|e| js_err(format!("invalid start NoteAddr: {e}")))?;
        let end: acorde_core::NoteAddr = serde_json::from_str(end_json)
            .map_err(|e| js_err(format!("invalid end NoteAddr: {e}")))?;
        let hint = self.inner.toggle_trill_line(start, end).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear the cue flag on a note. Cue notes have zero beats.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `is_cue`: `true` to mark as cue, `false` to clear.
    pub fn set_cue(&mut self, addr_json: &str, is_cue: bool) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let hint = self.inner.set_cue(addr, is_cue).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Hide or show a note or rest; a hidden one keeps its time and sound but is not drawn.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    pub fn set_hidden(&mut self, addr_json: &str, hidden: bool) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let hint = self.inner.set_hidden(addr, hidden).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set or clear the unpitched flag while retaining display placement.
    pub fn set_unpitched(
        &mut self,
        addr_json: &str,
        is_unpitched: bool,
    ) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let hint = self
            .inner
            .set_unpitched(addr, is_unpitched)
            .map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Set the note head shape on a note.
    ///
    /// `addr_json`: JSON-encoded `NoteAddr`.
    /// `note_head_json`: JSON-encoded `NoteHead` (e.g. `"\"Diamond\""`, `"\"Normal\""`).
    pub fn set_note_head(
        &mut self,
        addr_json: &str,
        note_head_json: &str,
    ) -> Result<String, JsValue> {
        let addr: acorde_core::NoteAddr = serde_json::from_str(addr_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let note_head: acorde_core::NoteHead = serde_json::from_str(note_head_json)
            .map_err(|e| js_err(format!("invalid NoteHead: {e}")))?;
        let hint = self.inner.set_note_head(addr, note_head).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }

    /// Begin a slur at `start`. Must be followed by `end_slur` to complete it.
    ///
    /// `start_json`: JSON-encoded `NoteAddr`.
    pub fn begin_slur(&mut self, start_json: &str) -> Result<(), JsValue> {
        let start: acorde_core::NoteAddr = serde_json::from_str(start_json)
            .map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        self.inner.begin_slur(start).map_err(js_err)
    }

    /// Complete a slur that was started with `begin_slur`. Returns a [`ChangeHint`] JSON string.
    ///
    /// `end_json`: JSON-encoded `NoteAddr`. Returns an error if `begin_slur` was not called first.
    pub fn end_slur(&mut self, end_json: &str) -> Result<String, JsValue> {
        let end: acorde_core::NoteAddr =
            serde_json::from_str(end_json).map_err(|e| js_err(format!("invalid NoteAddr: {e}")))?;
        let hint = self.inner.end_slur(end).map_err(js_err)?;
        serde_json::to_string(&hint).map_err(|e| js_err(format!("hint serialization failed: {e}")))
    }
}

// ── tests ─────────────────────────────────────────────────────────────────────

// Native unit tests can exercise successful JSON boundaries. Error paths that
// create JsValue require the wasm32 runtime and are covered by browser tests.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(feature = "musicxml")]
    fn native_web_voice_leading_quartets_match_analysis_and_cli_shape() {
        let score_json = parse_musicxml(include_str!(
            "../../../tests/fixtures/voice_leading_crossbar.musicxml"
        ))
        .unwrap();
        let score: Score = serde_json::from_str(&score_json).unwrap();
        let output: serde_json::Value =
            serde_json::from_str(&analyze_voice_leading_quartets(&score_json).unwrap()).unwrap();
        assert_eq!(
            output["score_fingerprint"],
            acorde_analysis::score_fingerprint(&score)
        );
        assert_eq!(
            output["quartets"],
            serde_json::to_value(acorde_analysis::analyze_voice_leading_quartets(&score)).unwrap()
        );
        assert_eq!(output["quartets"].as_array().unwrap().len(), 3);
    }

    #[test]
    #[cfg(feature = "musicxml")]
    fn selection_chordify_and_learned_cadences_match_native() {
        let score_json = parse_musicxml(include_str!(
            "../../../tests/fixtures/voice_leading_crossbar.musicxml"
        ))
        .unwrap();
        let score: Score = serde_json::from_str(&score_json).unwrap();
        let selection = r#"{"voices":[0],"measures":[0,0]}"#;
        let selected: Score =
            serde_json::from_str(&select_score(&score_json, selection).unwrap()).unwrap();
        let native = acorde_analysis::select_score(
            &score,
            &acorde_analysis::ScoreSelection::new()
                .with_voices([0])
                .with_measures(0, 0),
        )
        .unwrap();
        assert_eq!(
            acorde_analysis::chordify(&selected),
            acorde_analysis::chordify(&native)
        );
        let chords: Score = serde_json::from_str(&chordify_score(&score_json).unwrap()).unwrap();
        assert_eq!(chords.parts[0].staves.len(), 2);
        let cadences: serde_json::Value =
            serde_json::from_str(&analyze_learned_cadences(&score_json).unwrap()).unwrap();
        assert_eq!(
            cadences["learned_cadences"],
            serde_json::to_value(acorde_analysis::analyze_learned_cadences(&score)).unwrap()
        );
    }

    #[cfg(feature = "unstable-arrangement")]
    #[test]
    fn chord_plan_and_proposal_json_match_native_contracts() {
        let mut score = Score::new("chord plan JSON", 120, 4, 4, 0, 1);
        let mut note = acorde_core::Note::new(
            acorde_core::Pitch::from_midi(60, false), acorde_core::Duration::Whole,
        );
        note.chord_symbol = acorde_core::detect_chord(&[
            acorde_core::Pitch::from_midi(60, false),
            acorde_core::Pitch::from_midi(64, false),
            acorde_core::Pitch::from_midi(67, false),
        ]);
        score.parts[0].staves[0].measures[0].voices[0] = vec![note];
        let input = score_to_json(&score).unwrap();
        let wasm_extracted: serde_json::Value = serde_json::from_str(&extract_chord_plan(&input, "{}").unwrap()).unwrap();
        let native_extracted = serde_json::to_value(acorde_core::extract_chord_plan(&score, &Default::default())).unwrap();
        assert_eq!(wasm_extracted, native_extracted);
        let source_plan = native_extracted["plan"].clone();
        let request = serde_json::json!({"source_plan":source_plan});
        let wasm_proposals: serde_json::Value = serde_json::from_str(&suggest_chord_plans(&input, &request.to_string()).unwrap()).unwrap();
        let native_request: acorde_core::ChordProposalRequest = serde_json::from_value(request).unwrap();
        let native_proposals = serde_json::to_value(acorde_core::suggest_chord_plans(&score, &native_request)).unwrap();
        assert_eq!(wasm_proposals, native_proposals);
        assert_eq!(wasm_proposals["candidates"][0]["id"], "provided-v1");
        let wasm_assessment: serde_json::Value = serde_json::from_str(&assess_chord_presets(&input, &serde_json::to_string(&native_request).unwrap()).unwrap()).unwrap();
        let native_assessment = serde_json::to_value(acorde_core::assess_chord_presets(&score, &native_request)).unwrap();
        assert_eq!(wasm_assessment, native_assessment);
        let resolved = wasm_proposals["candidates"][0]["resolved"].to_string();
        let replay: serde_json::Value = serde_json::from_str(&arrange_from_chord_proposal(&input, &resolved, "held-chord").unwrap()).unwrap();
        assert!(replay["diagnostics"].as_array().unwrap().is_empty());
        assert!(replay["arrangement"]["score"].is_object());
    }

    #[cfg(feature = "unstable-arrangement")]
    #[test]
    fn long_abc_melody_chord_proposals_replay_through_json_api() {
        for count in [129, 261] {
            let abc = format!("X:1\nM:4/4\nL:1/4\nK:C\n{}", "C D E F|".repeat(count));
            let score = parse_abc(&abc).unwrap();
            let proposals: serde_json::Value = serde_json::from_str(&suggest_chord_plans(&score, "{}").unwrap()).unwrap();
            assert!(proposals["diagnostics"].as_array().unwrap().is_empty(), "{proposals}");
            let resolved = proposals["candidates"][0]["resolved"].to_string();
            let replay: serde_json::Value = serde_json::from_str(&arrange_from_chord_proposal(&score, &resolved, "held-chord").unwrap()).unwrap();
            assert!(replay["diagnostics"].as_array().unwrap().is_empty(), "{replay}");
            assert!(replay["arrangement"]["score"].is_object());
        }
    }

    #[test]
    fn viewer_auto_beam_json_is_opt_in_and_preserves_playback() {
        let mut score = Score::new("viewer beams", 120, 4, 4, 1, 1);
        score.parts[0].staves[0].measures[0].voices[0] = (0..4)
            .map(|_| acorde_core::Note::new(acorde_core::Pitch::from_midi(60, false), acorde_core::Duration::Eighth))
            .collect();
        let before = serde_json::to_value(&score).unwrap();
        let playback_before = acorde_core::to_playback_events(&score, &Default::default());
        let standard = render_svg_from_json(&score, "{}").unwrap();
        let auto = render_svg_from_json(&score, r#"{"auto_beam_unmarked":true}"#).unwrap();
        assert!(!standard.contains("acorde-beam"));
        assert_eq!(auto.matches("class=\"acorde-beam\"").count(), 2);
        assert_eq!(serde_json::to_value(&score).unwrap(), before);
        assert_eq!(
            serde_json::to_value(acorde_core::to_playback_events(&score, &Default::default()))
                .unwrap(),
            serde_json::to_value(playback_before).unwrap()
        );
    }

    #[cfg(feature = "musicxml")]
    #[test]
    fn applied_auto_beams_agree_between_svg_and_musicxml() {
        let mut score = Score::new("composed", 120, 3, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = (0..6)
            .map(|_| {
                acorde_core::Note::new(
                    acorde_core::Pitch::from_midi(67, false),
                    acorde_core::Duration::Eighth,
                )
            })
            .collect();
        let beamed = apply_auto_beams(&serde_json::to_string(&score).unwrap()).unwrap();
        let svg = render_score_svg(&beamed, "{}").unwrap();
        assert_eq!(svg.matches("class=\"acorde-beam\"").count(), 3);
        let xml = serialize_musicxml(&beamed).unwrap();
        assert_eq!(xml.matches("<beam number=\"1\">begin</beam>").count(), 3);
        assert_eq!(xml.matches("<beam number=\"1\">end</beam>").count(), 3);
        // Applying again changes nothing: the voice is now authored.
        assert_eq!(apply_auto_beams(&beamed).unwrap(), beamed);
    }

    #[cfg(feature = "omr")]
    fn synthetic_omr_png() -> Vec<u8> {
        use png::{BitDepth, ColorType, Encoder};

        let (width, height) = (160_u32, 70_u32);
        let mut pixels = vec![255_u8; (width * height) as usize];
        let mut darken = |x: u32, y: u32| pixels[(y * width + x) as usize] = 0;
        for y in [20, 25, 30, 35, 40] {
            for x in 8..152 {
                darken(x, y);
            }
        }
        for x in [8, 80, 151] {
            for y in 20..41 {
                darken(x, y);
            }
        }
        for center_x in [35, 115] {
            for y in 27..34 {
                for x in center_x - 4..=center_x + 4 {
                    let dx = x as i32 - center_x as i32;
                    let dy = y as i32 - 30;
                    if dx * dx + dy * dy <= 16 {
                        darken(x, y);
                    }
                }
            }
        }
        let mut encoded = Vec::new();
        let mut encoder = Encoder::new(&mut encoded, width, height);
        encoder.set_color(ColorType::Grayscale);
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&pixels).unwrap();
        drop(writer);
        encoded
    }

    #[test]
    #[cfg(feature = "omr")]
    fn omr_png_report_is_available_without_a_wasm_runtime() {
        let config = serde_json::to_string(&acorde_omr::RecognitionConfig::default()).unwrap();
        let report: serde_json::Value =
            serde_json::from_str(&recognize_omr_png_json(&synthetic_omr_png(), &config).unwrap())
                .unwrap();
        assert_eq!(report["proposal"]["contract_version"], 1);
        assert_eq!(
            report["proposal"]["measures"].as_array().map(Vec::len),
            Some(2)
        );
    }

    #[test]
    fn score_roundtrip_via_json() {
        let score = Score::default();
        let json = score_to_json(&score).unwrap();
        let back: Score = serde_json::from_str(&json).unwrap();
        assert_eq!(score.id, back.id);
    }

    #[test]
    fn engine_default_score_has_parts() {
        let engine = ScoreEngine::new();
        // score_to_json calls serde but not JsValue, safe on native
        let json = serde_json::to_string(&engine.inner.score).unwrap();
        assert!(json.contains("parts"));
    }

    #[test]
    fn engine_respells_one_staff_region_with_typed_policy() {
        let mut score = Score::new("Respell", 120, 4, 4, 0, 2);
        for measure in &mut score.parts[0].staves[0].measures {
            measure.voices[0] = vec![acorde_core::Note::new(
                acorde_core::Pitch::with_alter(acorde_core::Step::C, 4, 1),
                acorde_core::Duration::Whole,
            )];
        }
        let mut engine = ScoreEngine::new();
        engine.inner.try_replace_score(score).unwrap();
        let hint = engine.respell_staff_region(0, 0, 1, 2, "flat").unwrap();
        assert!(hint.contains("\"playback_dirty\":true"));
        let spelling = |engine: &ScoreEngine, measure: usize| {
            let pitch =
                &engine.inner.score.parts[0].staves[0].measures[measure].voices[0][0].pitches[0];
            (pitch.step.clone(), pitch.alter)
        };
        assert_eq!(spelling(&engine, 0), (acorde_core::Step::C, 1));
        assert_eq!(spelling(&engine, 1), (acorde_core::Step::D, -1));
    }

    #[test]
    fn engine_version_increments_on_apply() {
        use acorde_core::Command;
        let mut engine = ScoreEngine::new();
        let v0 = engine.get_version();
        let cmd = Command::SetTempo(acorde_core::SetTempoCmd { bpm: 120 });
        let cmd_json = serde_json::to_string(&cmd).unwrap();
        engine.apply(&cmd_json).unwrap();
        assert_eq!(engine.get_version(), v0 + 1);
    }

    #[test]
    fn playback_json_exposes_typed_source_address() {
        let mut score = Score::new("Playback", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 4),
            acorde_core::Duration::Quarter,
        )];
        score.parts[0]
            .midi_control_changes
            .push(acorde_core::MidiControlChange {
                tick: 480,
                channel: 2,
                controller: 64,
                value: 127,
            });
        score.parts[0]
            .midi_pitch_bends
            .push(acorde_core::MidiPitchBend {
                tick: 480,
                channel: 2,
                value: -512,
            });
        score.parts[0]
            .midi_program_changes
            .push(acorde_core::MidiProgramChange {
                tick: 480,
                channel: 2,
                program: 41,
            });
        score.parts[0]
            .midi_aftertouch
            .push(acorde_core::MidiAftertouch {
                tick: 480,
                channel: 2,
                key: Some(64),
                value: 88,
            });
        score.parts[0]
            .midi_pitch_bends
            .push(acorde_core::MidiPitchBend {
                tick: 480,
                channel: 2,
                value: -512,
            });
        score.parts[0]
            .midi_program_changes
            .push(acorde_core::MidiProgramChange {
                tick: 480,
                channel: 2,
                program: 41,
            });
        score.parts[0]
            .midi_aftertouch
            .push(acorde_core::MidiAftertouch {
                tick: 480,
                channel: 2,
                key: Some(64),
                value: 88,
            });
        let score_json = serde_json::to_string(&score).unwrap();
        let options_json = "{}";
        let events: Vec<acorde_core::PlaybackEvent> =
            serde_json::from_str(&to_playback_events_ex(&score_json, options_json).unwrap())
                .unwrap();
        assert_eq!(events[0].address.as_deref(), Some("0:0:0:0:0"));
        assert_eq!(events[0].source.as_ref().map(|source| source.note), Some(0));
    }

    #[test]
    fn wasm_json_preserves_dense_editing_semantics_and_sparse_voice_playback() {
        use acorde_core::{
            CrossStaff, Duration, NotationSpanner, NotationSpannerKind, Note, NoteAddr, Pitch, Step,
        };
        let mut score = Score::new("WASM semantics", 120, 4, 4, 0, 1);
        let mut chord = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
        chord.pitches.push(Pitch::new(Step::E, 4));
        chord.cross_staff = Some(CrossStaff {
            target_staff: 1,
            target_voice: Some(0),
        });
        let mut grace = Note::new(Pitch::new(Step::D, 4), Duration::Eighth);
        grace.is_grace = true;
        score.parts[0].staves[0].measures[0].voices[2] = vec![grace, chord];
        score.parts[0].staves[0].measures[0].source_voice_numbers[2] = Some(7);
        score.spanners.push(NotationSpanner::new("cross-staff-slur", NotationSpannerKind::Slur, NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 2,
                note: 1,
            }, NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 2,
                note: 1,
            }));

        let json = score_to_json(&score).expect("score serializes");
        let restored: Score = serde_json::from_str(&json).expect("score deserializes");
        assert_eq!(
            restored.parts[0].staves[0].measures[0].source_voice_numbers[2],
            Some(7)
        );
        assert_eq!(restored.spanners, score.spanners);
        assert_eq!(
            restored.parts[0].staves[0].measures[0].voices[2][1].cross_staff,
            score.parts[0].staves[0].measures[0].voices[2][1].cross_staff
        );

        let events =
            acorde_core::to_playback_events(&restored, &acorde_core::PlaybackOptions::default());
        assert_eq!(events.len(), 3, "written grace sounds and chord expands");
        assert_eq!(events[0].source.as_ref().map(|source| source.note), Some(0));
        assert_eq!(events[0].time_beats, 0.0);
        assert_eq!(events[1].time_beats, 0.125);
        assert_eq!(events[2].time_beats, 0.125);
        assert!(
            events
                .iter()
                .all(|event| event.source_voice_number == Some(7))
        );
    }

    #[test]
    fn expressive_edit_commands_roundtrip_through_wasm_json_and_history() {
        use acorde_core::{
            ChordSymbol, CrossStaff, ScoreTemplate, SetChordSymbolCmd, SetCrossStaffCmd,
            SetGraceCmd,
        };

        let mut engine = ScoreEngine::new();
        let mut score = Score::template(ScoreTemplate::Piano);
        for staff in &mut score.parts[0].staves {
            staff.measures[0].voices[0] = vec![acorde_core::Note::new(
                acorde_core::Pitch::new(acorde_core::Step::C, 4),
                acorde_core::Duration::Quarter,
            )];
        }
        engine
            .replace_score(&serde_json::to_string(&score).unwrap())
            .unwrap();
        let chord = Command::SetChordSymbol({
            let mut value = SetChordSymbolCmd::default();
            value.part_index = 0;
            value.staff_index = 0;
            value.measure_index = 0;
            value.voice = 0;
            value.note_index = 0;
            value.chord = Some({
                let mut value = ChordSymbol::default();
                value.root = "C".into();
                value.kind = "major".into();
                value.placement = Some("above".into());
                value
            });
            value
        });
        let grace = Command::SetGrace({
            let mut value = SetGraceCmd::default();
            value.part_index = 0;
            value.staff_index = 0;
            value.measure_index = 0;
            value.voice = 0;
            value.note_index = 0;
            value.is_grace = true;
            value.slash = true;
            value
        });
        let cross_staff = Command::SetCrossStaff({
            let mut value = SetCrossStaffCmd::default();
            value.part_index = 0;
            value.staff_index = 0;
            value.measure_index = 0;
            value.voice = 0;
            value.note_index = 0;
            value.placement = Some(CrossStaff {
                target_staff: 1,
                target_voice: Some(1),
            });
            value
        });

        for command in [chord, grace, cross_staff] {
            engine
                .apply(&serde_json::to_string(&command).unwrap())
                .unwrap();
        }
        let changed: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        let note = &changed.parts[0].staves[0].measures[0].voices[0][0];
        assert_eq!(
            note.chord_symbol
                .as_ref()
                .map(|symbol| symbol.root.as_str()),
            Some("C")
        );
        assert!(note.is_grace && note.grace_slash);
        assert_eq!(
            note.cross_staff
                .as_ref()
                .map(|placement| placement.target_staff),
            Some(1)
        );

        engine.undo().unwrap();
        engine.undo().unwrap();
        engine.undo().unwrap();
        let restored: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        let note = &restored.parts[0].staves[0].measures[0].voices[0][0];
        assert!(note.chord_symbol.is_none());
        assert!(!note.is_grace && note.cross_staff.is_none());
    }

    #[test]
    fn wasm_json_remaps_cross_staff_spanner_through_sparse_voice_insertion() {
        use acorde_core::{
            AddNoteCmd, AddSpannerCmd, Duration, NotationSpanner, NotationSpannerKind, Note,
            NoteAddr, Pitch, ScoreTemplate, Step,
        };

        let mut score = Score::template(ScoreTemplate::Piano);
        for staff in &mut score.parts[0].staves {
            staff.measures[0].voices[0] =
                vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
        }
        score.parts[0].staves[0].measures[0].source_voice_numbers[0] = Some(7);

        let spanner = {
            let mut value = NotationSpanner::new("wasm-cross-staff", NotationSpannerKind::Slur, NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 0,
                note: 0,
            }, NoteAddr {
                part: 0,
                staff: 1,
                measure: 0,
                voice: 0,
                note: 0,
            });
            value.number = Some(1);
            value
        };
        let insertion = Command::AddNote({
            let mut value = AddNoteCmd::default();
            value.part_index = 0;
            value.staff_index = 0;
            value.measure_index = 0;
            value.voice = 0;
            value.position = 0;
            value.pitch = Some(Pitch::new(Step::D, 4));
            value.duration = Duration::Quarter;
            value.dot_count = 0;
            value.is_rest = false;
            value.tuplet = None;
            value
        });

        let mut engine = ScoreEngine::new();
        engine
            .replace_score(&serde_json::to_string(&score).unwrap())
            .unwrap();
        for command in [Command::AddSpanner(AddSpannerCmd { spanner }), insertion] {
            engine
                .apply(&serde_json::to_string(&command).unwrap())
                .unwrap();
        }

        let changed: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(
            changed.parts[0].staves[0].measures[0].source_voice_numbers[0],
            Some(7)
        );
        let span = &changed.spanners[0];
        assert_eq!(span.start.note, 1);
        assert_eq!((span.end.staff, span.end.voice, span.end.note), (1, 0, 0));

        engine.undo().unwrap();
        let undone: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(undone.spanners[0].start.note, 0);
        engine.redo().unwrap();
        let redone: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(redone.spanners[0].start.note, 1);
    }

    #[test]
    fn tab_position_command_roundtrips_through_json() {
        let command = acorde_core::Command::SetTabPosition({
            let mut value = acorde_core::SetTabPositionCmd::default();
            value.part_index = 0;
            value.staff_index = 0;
            value.measure_index = 0;
            value.voice = 0;
            value.note_index = 0;
            value.position = Some(acorde_core::TabPosition { string: 2, fret: 3 });
            value
        });
        let json = serde_json::to_string(&command).unwrap();
        let decoded: acorde_core::Command = serde_json::from_str(&json).unwrap();
        assert_eq!(acorde_core::command_key(&decoded), "SetTabPosition");
    }

    #[test]
    fn part_reorder_command_is_available_through_json_engine_api() {
        let mut engine = ScoreEngine::new();
        let add = acorde_core::Command::AddPart({
            let mut value = acorde_core::AddPartCmd::default();
            value.name = "Flute".into();
            value.short_name = "Fl.".into();
            value.clefs = vec!["Treble".into()];
            value.midi_channel = 1;
            value.midi_program = 73;
            value
        });
        engine.apply(&serde_json::to_string(&add).unwrap()).unwrap();
        let reorder =
            acorde_core::Command::ReorderParts(acorde_core::ReorderPartsCmd { order: vec![1, 0] });
        engine
            .apply(&serde_json::to_string(&reorder).unwrap())
            .unwrap();
        let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(score.parts[0].name, "Flute");
    }

    #[test]
    fn object_style_override_command_is_available_through_json_engine_api() {
        let mut engine = ScoreEngine::new();
        let score_text = acorde_core::Command::SetScoreText(acorde_core::SetScoreTextCmd {
            text_index: 0,
            text: Some(acorde_core::StyledText::new(acorde_core::TextStyle::Expression, "dolce")),
        });
        engine
            .apply(&serde_json::to_string(&score_text).unwrap())
            .unwrap();

        let styles = acorde_core::Command::SetObjectStyleOverrides(
            acorde_core::SetObjectStyleOverridesCmd {
                overrides: vec![acorde_core::ObjectStyleOverride {
                    target: acorde_core::ObjectStyleTarget::ScoreText { text_index: 0 },
                    property: acorde_core::ViewStyleProperty::TextScale,
                    value: 1.25,
                    provenance: None,
                }],
            },
        );
        engine
            .apply(&serde_json::to_string(&styles).unwrap())
            .unwrap();
        let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(score.object_style_overrides.len(), 1);
        engine.undo().unwrap();
        let restored: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert!(restored.object_style_overrides.is_empty());
    }

    #[test]
    fn tablature_config_command_is_available_through_json_engine_api() {
        let command =
            acorde_core::Command::SetTablatureConfig(acorde_core::SetTablatureConfigCmd {
                part_index: 0,
                staff_index: 0,
                config: Some(acorde_core::TablatureConfig {
                    lines: 6,
                    tuning_midi: vec![40, 45, 50, 55, 59, 64],
                    capo: 2,
                }),
            });
        let command_json = serde_json::to_string(&command).unwrap();
        let mut engine = ScoreEngine::new();
        engine.apply(&command_json).unwrap();
        let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(
            score.parts[0].staves[0]
                .tablature
                .as_ref()
                .map(|tab| tab.capo),
            Some(2)
        );
    }

    #[test]
    fn section_break_command_is_available_through_json_boundary() {
        let score = Score::new("sections", 120, 4, 4, 0, 3);
        let command = acorde_core::Command::SetSectionBreak(acorde_core::SetSectionBreakCmd {
            measure_index: 1,
            value: true,
        });
        let result = apply_score_command(
            &serde_json::to_string(&score).unwrap(),
            &serde_json::to_string(&command).unwrap(),
        )
        .unwrap();
        let result: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(
            result["score"]["parts"][0]["staves"][0]["measures"][1]["section_break"],
            true
        );
        assert_eq!(result["hint"]["scope"], "Global");
    }

    #[test]
    fn typed_tablature_config_engine_api_supports_clear_and_undo() {
        let mut engine = ScoreEngine::new();
        engine
            .set_tablature_config(
                0,
                0,
                r#"{"lines":6,"tuning_midi":[40,45,50,55,59,64],"capo":2}"#,
            )
            .unwrap();
        let configured: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(
            configured.parts[0].staves[0]
                .tablature
                .as_ref()
                .map(|tab| tab.lines),
            Some(6)
        );

        engine.set_tablature_config(0, 0, "null").unwrap();
        let cleared: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert!(cleared.parts[0].staves[0].tablature.is_none());
        engine.undo().unwrap();
        let restored: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(
            restored.parts[0].staves[0]
                .tablature
                .as_ref()
                .map(|tab| tab.capo),
            Some(2)
        );
    }

    #[test]
    fn measure_text_command_is_available_through_json_engine_api() {
        let command = acorde_core::Command::SetMeasureText({
            let mut value = acorde_core::SetMeasureTextCmd::default();
            value.part_index = 0;
            value.staff_index = 0;
            value.measure_index = 0;
            value.text_index = 0;
            value.text = Some(acorde_core::StyledText::new(acorde_core::TextStyle::RehearsalMark, "A".to_owned()));
            value
        });
        let command_json = serde_json::to_string(&command).unwrap();
        let mut engine = ScoreEngine::new();
        engine.apply(&command_json).unwrap();
        let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(score.parts[0].staves[0].measures[0].texts[0].text, "A");
        engine.undo().unwrap();
        let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert!(score.parts[0].staves[0].measures[0].texts.is_empty());
        engine.redo().unwrap();
        let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(
            score.parts[0].staves[0].measures[0].texts[0].style,
            acorde_core::TextStyle::RehearsalMark
        );
    }

    #[test]
    fn score_text_command_is_available_through_json_engine_api() {
        let command = acorde_core::Command::SetScoreText(acorde_core::SetScoreTextCmd {
            text_index: 0,
            text: Some({
                let mut value = acorde_core::StyledText::new(acorde_core::TextStyle::Expression, "Prelude".to_owned());
                value.offset_x = Some(12.0);
                value.offset_y = Some(-8.0);
                value
            }),
        });
        let command_json = serde_json::to_string(&command).unwrap();
        let mut engine = ScoreEngine::new();
        engine.apply(&command_json).unwrap();
        let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(score.texts[0].text, "Prelude");
        assert_eq!(score.texts[0].offset_x, Some(12.0));
        engine.undo().unwrap();
        let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert!(score.texts.is_empty());
        engine.redo().unwrap();
        let score: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(score.texts[0].style, acorde_core::TextStyle::Expression);
    }

    #[test]
    fn typed_harmony_range_api_sets_and_clears_endpoint() {
        let mut score = Score::new("Harmony", 120, 4, 4, 0, 2);
        score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 4),
            acorde_core::Duration::Whole,
        )];
        score.parts[0].staves[0].measures[1].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::G, 4),
            acorde_core::Duration::Whole,
        )];
        score.parts[0].staves[0].measures[0].voices[0][0].chord_symbol =
            Some({
                let mut value = acorde_core::ChordSymbol::default();
                value.root = "C".to_owned();
                value.kind = "major".to_owned();
                value.extender = true;
                value
            });

        let mut engine = ScoreEngine::new();
        let score_json = serde_json::to_string(&score).unwrap();
        engine.replace_score(&score_json).unwrap();
        engine
            .set_harmony_range(
                r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#,
                r#"{"part":0,"staff":0,"measure":1,"voice":0,"note":0}"#,
            )
            .unwrap();
        let changed: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(
            changed.parts[0].staves[0].measures[0].voices[0][0]
                .chord_symbol
                .as_ref()
                .and_then(|chord| chord.range_end.as_ref())
                .map(|end| end.measure),
            Some(1)
        );
        engine
            .set_harmony_range(
                r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#,
                "null",
            )
            .unwrap();
        let cleared: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert!(
            cleared.parts[0].staves[0].measures[0].voices[0][0]
                .chord_symbol
                .as_ref()
                .is_some_and(|chord| chord.range_end.is_none())
        );
    }

    #[test]
    fn score_patch_json_roundtrip_applies_changes() {
        let mut before = Score::new("Before", 120, 4, 4, 0, 1);
        let mut after = before.clone();
        after.metadata.title = "After".to_string();
        after.settings.tempo_bpm = 96;
        after.texts.push(acorde_core::StyledText::new(acorde_core::TextStyle::Expression, "Prelude".to_owned()));
        let patches = acorde_core::score_patch(&before, &after);
        let json = serde_json::to_string(&patches).unwrap();
        let decoded: Vec<acorde_core::ScorePatch> = serde_json::from_str(&json).unwrap();
        before = acorde_core::apply_patch(&before, &decoded).unwrap();
        assert_eq!(before.metadata.title, "After");
        assert_eq!(before.settings.tempo_bpm, 96);
        assert_eq!(before.texts[0].text, "Prelude");
    }

    #[test]
    fn stateless_command_boundary_returns_changed_score_and_hint() {
        let score = Score::default();
        let command = acorde_core::Command::SetNotePlacement({
            let mut value = acorde_core::SetNotePlacementCmd::default();
            value.part_index = 0;
            value.staff_index = 0;
            value.measure_index = 0;
            value.voice = 0;
            value.note_index = 0;
            value.offset_x = Some(8.0);
            value.offset_y = Some(-2.0);
            value.relative_x = None;
            value.relative_y = None;
            value
        });
        let result = apply_score_command(
            &serde_json::to_string(&score).unwrap(),
            &serde_json::to_string(&command).unwrap(),
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(
            value["score"]["parts"][0]["staves"][0]["measures"][0]["voices"][0][0]["offset_x"],
            8.0
        );
        assert_eq!(value["hint"]["layout_dirty"], true);
    }

    #[test]
    fn structural_change_plan_is_available_to_wasm_hosts() {
        use acorde_core::{Duration, ImplodeStavesCmd, Note, Pitch, ScoreTemplate, Step};

        let mut score = Score::template(ScoreTemplate::Piano);
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::C, 5), Duration::Whole)];
        score.parts[0].staves[1].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::E, 3), Duration::Whole)];
        let command = Command::ImplodeStaves({
            let mut value = ImplodeStavesCmd::default();
            value.part_index = 0;
            value.source_staves = vec![0, 1];
            value.target_staff = 0;
            value.start_measure = 0;
            value.end_measure = 0;
            value
        });
        let result = plan_structural_change(
            &serde_json::to_string(&score).unwrap(),
            &serde_json::to_string(&command).unwrap(),
        )
        .unwrap();
        let plan: acorde_core::StructuralChangePlan = serde_json::from_str(&result).unwrap();
        assert!(plan.can_apply);
        assert_eq!(plan.command_key, "ImplodeStaves");
    }

    #[test]
    #[cfg(all(feature = "musicxml", feature = "mei", feature = "midi"))]
    fn native_web_format_boundaries_preserve_a_reparsable_score() {
        let abc = include_str!("../../../tests/fixtures/sample.abc");
        let original = parse_abc(abc).expect("ABC imports through the public boundary");
        let baseline = score_statistics(&original).unwrap();
        assert!(baseline.contains("note_count"));
        assert!(parse_abc_report(abc).unwrap().contains("diagnostics"));

        let xml = serialize_musicxml(&original).unwrap();
        let from_xml = parse_musicxml(&xml).unwrap();
        assert!(parse_musicxml_report(&xml).unwrap().contains("diagnostics"));
        assert!(
            parse_musicxml_render_svg(&xml, "{}")
                .unwrap()
                .contains("<svg")
        );
        assert!(
            serialize_musicxml_report(&original)
                .unwrap()
                .contains("output")
        );

        let mei = serialize_mei(&from_xml).unwrap();
        assert!(parse_mei(&mei).unwrap().contains("parts"));
        assert!(parse_mei_report(&mei).unwrap().contains("diagnostics"));
        assert!(parse_mei_render_svg(&mei, "{}").unwrap().contains("<svg"));
        assert!(serialize_mei_report(&from_xml).unwrap().contains("output"));

        let mscx = serialize_mscx(&original).unwrap();
        assert!(parse_mscx(&mscx).unwrap().contains("parts"));
        assert!(parse_mscx_report(&mscx).unwrap().contains("diagnostics"));
        assert!(parse_mscx_render_svg(&mscx, "{}").unwrap().contains("<svg"));
        assert!(serialize_mscx_report(&original).unwrap().contains("output"));

        let mscz = serialize_mscz(&original).unwrap();
        assert!(parse_mscz(&mscz).unwrap().contains("parts"));
        assert!(parse_mscz_report(&mscz).unwrap().contains("diagnostics"));
        assert!(parse_mscz_render_svg(&mscz, "{}").unwrap().contains("<svg"));
        assert!(serialize_mscz_report(&original).unwrap().contains("output"));

        let performance = serialize_performance_midi(&original, "").unwrap();
        assert_eq!(&performance[..4], b"MThd");
        let authored =
            serialize_performance_midi(&original, r#"{"realization_profile":"authored"}"#).unwrap();
        assert_eq!(&authored[..4], b"MThd");

        let midi = serialize_midi(&original).unwrap();
        assert!(parse_midi(&midi).unwrap().contains("parts"));
        assert!(parse_midi_report(&midi).unwrap().contains("diagnostics"));
        assert!(parse_midi_render_svg(&midi, "{}").unwrap().contains("<svg"));
        assert!(serialize_midi_report(&original).unwrap().contains("output"));
        assert!(
            serialize_midi_region(&original, 0, 0)
                .unwrap()
                .starts_with(b"MThd")
        );

        let exported_abc = serialize_abc(&original).unwrap();
        assert!(parse_abc(&exported_abc).unwrap().contains("parts"));
        assert!(serialize_abc_report(&original).unwrap().contains("output"));
    }

    #[test]
    #[cfg(feature = "musicxml")]
    fn shared_unison_playback_binding_retains_sources() {
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>A</step><octave>3</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note><backup><duration>4</duration></backup><note><pitch><step>A</step><octave>3</octave></pitch><duration>4</duration><voice>2</voice><type>whole</type></note></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).unwrap();
        let ordinary: Vec<acorde_core::PlaybackEvent> = serde_json::from_str(&to_playback_events_ex(&score, "{}").unwrap()).unwrap();
        let shared: Vec<acorde_core::SharedUnisonPlaybackEvent> = serde_json::from_str(&to_playback_events_shared_unisons(&score, "{}").unwrap()).unwrap();
        assert_eq!(ordinary.len(), 2);
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].sources.len(), 2);
    }

    #[test]
    fn native_web_playback_and_layout_boundaries_agree_on_one_score() {
        let score = parse_abc("X:1\nT:Timing\nM:4/4\nL:1/4\nK:C\nCDEF|GABc|\n").unwrap();
        let events = to_playback_events_ex(&score, "{}").unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<acorde_core::PlaybackEvent>>(&events)
                .unwrap()
                .len(),
            8
        );
        #[allow(deprecated)]
        let legacy = to_playback_events(&score, 0, "[]").unwrap();
        assert_eq!(events, legacy);
        let tolerance =
            serde_json::to_string(&acorde_core::PlaybackTimingTolerance::default()).unwrap();
        let comparison = compare_playback_timing(&events, &events, &tolerance).unwrap();
        assert!(comparison.contains("within_tolerance"));
        assert_ne!(
            compute_playback_position(&score, "{}", 0.1).unwrap(),
            "null"
        );
        assert!(score_duration_secs(&score).unwrap() > 0.0);
        assert!(score_duration_secs_region(&score, 0, 0).unwrap() > 0.0);

        let layout = compute_layout_ex(&score, r#"{"measures_per_row":2}"#).unwrap();
        #[allow(deprecated)]
        let legacy_layout = compute_layout(&score, 2, false).unwrap();
        assert_eq!(layout, legacy_layout);
        assert!(render_preflight(&score).unwrap().contains("["));
        assert!(render_score_svg(&score, "{}").unwrap().contains("<svg"));
        assert!(
            render_score_svg_with_layout(&score, &layout, "{}")
                .unwrap()
                .contains("<svg")
        );
        assert!(
            render_score_svg_row(&score, &layout, 0, "{}")
                .unwrap()
                .contains("<svg")
        );
        assert!(
            render_score_metadata(&score, &layout, "{}")
                .unwrap()
                .contains("width")
        );

        let print = serde_json::to_string(&acorde_layout::PrintPreset::A4Score.config()).unwrap();
        let physical = compute_print_layout(&score, &print).unwrap();
        assert!(physical.contains("pages"));
        let trees = export_page_render_trees(&score, &print).unwrap();
        validate_page_render_trees(&score, &trees).unwrap();
        assert!(
            !serde_json::from_str::<Vec<acorde_layout::PageRenderTree>>(&trees)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn native_web_aarden_essen_key_option_returns_all_candidates() {
        let score = parse_abc("X:1\nT:Analysis\nM:4/4\nL:1/8\nK:C\nCDEFGABc|\n").unwrap();
        let result = estimate_keys_with_aarden_essen_profile(&score).unwrap();
        let parsed: Vec<acorde_analysis::KeyEstimate> = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed.len(), 30);
        assert!(parsed.iter().all(|estimate| {
            estimate.rule_id == "duration-weighted-aarden-essen-profile-ranking"
        }));
    }

    #[test]
    fn native_web_analysis_cache_and_score_diffs_keep_the_same_evidence() {
        let score = parse_abc("X:1\nT:Analysis\nM:4/4\nL:1/4\nK:C\nCEGc|\n").unwrap();
        let result = analyze_score(&score).unwrap();
        let address = r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#;
        assert!(
            diff_analysis(&result, &result)
                .unwrap()
                .contains("changed_categories")
        );
        assert!(
            analysis_provenance(&result, address)
                .unwrap()
                .starts_with('[')
        );
        assert!(
            explain_analysis_change(&result, &result, address)
                .unwrap()
                .contains("changed_categories")
        );
        assert!(!analysis_cache_key(&score).unwrap().is_empty());
        assert!(
            compatibility_report(&score, &score)
                .unwrap()
                .contains("\"semantic_equivalent\":true")
        );
        assert_eq!(diff_scores(&score, &score).unwrap(), "[]");
        let patch = score_patch(&score, &score).unwrap();
        assert_eq!(patch, "[]");
        assert_eq!(apply_score_patch(&score, &patch).unwrap(), score);

        let mut cache = AnalysisCache::new(2).unwrap();
        assert!(cache.is_empty());
        assert_eq!(cache.capacity(), 2);
        assert_eq!(cache.analyze(&score).unwrap(), result);
        assert_eq!(cache.len(), 1);
        let scores = serde_json::to_string(&vec![
            serde_json::from_str::<Score>(&score).unwrap(),
            serde_json::from_str::<Score>(&score).unwrap(),
        ])
        .unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<serde_json::Value>>(&cache.analyze_batch(&scores).unwrap())
                .unwrap()
                .len(),
            2
        );
        assert_eq!(cache.analyze_after_edit(&score, &score).unwrap(), result);
        assert!(
            cache
                .analyze_after_edit_with_diff(&score, &result, &score)
                .unwrap()
                .contains("\"analysis\"")
        );
        assert_eq!(
            cache
                .analyze_selected_after_edit(&score, &result, &score, "[]")
                .unwrap(),
            result
        );
        let tempo = Command::SetTempo(acorde_core::SetTempoCmd { bpm: 96 });
        let edited = apply_score_command(&score, &serde_json::to_string(&tempo).unwrap()).unwrap();
        let hint = serde_json::from_str::<serde_json::Value>(&edited).unwrap()["hint"].to_string();
        assert!(
            affected_analysis_categories(&hint)
                .unwrap()
                .starts_with('[')
        );
        assert!(analysis_refresh_plan(&hint).unwrap().contains("categories"));
        assert!(
            cache
                .analyze_after_edit_with_hint(&score, &result, &score, &hint)
                .unwrap()
                .contains("\"analysis\"")
        );
        assert!(cache.stats().unwrap().contains("hits"));
        assert!(cache.invalidate(&score).unwrap());
        cache.reset_stats();
        cache.clear();
        assert!(cache.is_empty());
    }

    #[test]
    fn native_web_engine_history_replays_edits_and_clips_voice() {
        let score = parse_abc("X:1\nT:Edit\nM:4/4\nL:1/4\nK:C\nCDEF|GABc|\n").unwrap();
        let command = Command::SetTempo(acorde_core::SetTempoCmd { bpm: 96 });
        let command_json = serde_json::to_string(&command).unwrap();
        let mut engine = ScoreEngine::new();
        engine.replace_score(&score).unwrap();
        let version = engine.get_version();
        let hint = engine.apply(&command_json).unwrap();
        assert_eq!(engine.get_version(), version + 1);
        assert!(hint.contains("playback_dirty"));
        assert_eq!(engine.get_undo_key().as_deref(), Some("SetTempo"));
        assert!(engine.get_undo_label().is_some());
        assert_eq!(command_key_from_json(&command_json).unwrap(), "SetTempo");
        engine.undo().unwrap();
        assert!(engine.get_redo_label().is_some());
        assert_eq!(engine.get_redo_key().as_deref(), Some("SetTempo"));
        engine.redo().unwrap();
        let snapshot = engine.get_score().unwrap();
        assert!(snapshot.contains("\"tempo_bpm\":96"));

        engine.copy_voice(0, 0, 0, 0).unwrap();
        engine.paste_voice(0, 0, 1, 0).unwrap();
        let copied: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_eq!(copied.parts[0].staves[0].measures[1].voices[0].len(), 4);
        let history = engine.export_history().unwrap();
        assert_eq!(
            ScoreEngine::compare_histories(&history, &history).unwrap(),
            "\"Equivalent\""
        );
        assert_eq!(
            ScoreEngine::history_conflict(&history, &history).unwrap(),
            "null"
        );
        let mut restored = ScoreEngine::new();
        restored.restore_history(&history).unwrap();
        assert_eq!(restored.get_score().unwrap(), engine.get_score().unwrap());
    }

    #[test]
    fn native_web_clipboards_preserve_music_and_refresh_fragment_ids() {
        let score = parse_abc("X:1\nM:4/4\nL:1/4\nK:C\nCDEF|GABc|z4|z4|\n").unwrap();
        let mut engine = ScoreEngine::new();
        engine.replace_score(&score).unwrap();
        let source = acorde_core::NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note: 0,
        };
        let target = acorde_core::NoteAddr {
            measure: 2,
            ..source.clone()
        };
        let source_json = serde_json::to_string(&source).unwrap();
        let target_json = serde_json::to_string(&target).unwrap();

        engine.copy_range(&source_json, &source_json).unwrap();
        engine.paste_range(&target_json).unwrap();
        let pasted: acorde_core::Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        let first = &pasted.parts[0].staves[0].measures[0].voices[0];
        let copied = &pasted.parts[0].staves[0].measures[2].voices[0];
        assert_eq!(copied.len(), first.len());
        assert_eq!(
            copied.iter().map(acorde_core::Note::beats).sum::<f64>(),
            first.iter().map(acorde_core::Note::beats).sum::<f64>()
        );
        engine.undo().unwrap();

        let selection = acorde_core::ScoreFragmentSelection {
            start: source,
            end: acorde_core::NoteAddr {
                measure: 1,
                ..target.clone()
            },
        };
        let fragment = extract_score_fragment(
            &score,
            &serde_json::to_string(&[selection]).unwrap(),
        )
        .unwrap();
        engine.paste_score_fragment(&fragment, &target_json).unwrap();
        let pasted: acorde_core::Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        let original = &pasted.parts[0].staves[0].measures[0].voices[0][0];
        let copied = &pasted.parts[0].staves[0].measures[2].voices[0][0];
        assert_eq!(copied.pitches, original.pitches);
        assert_ne!(copied.id, original.id);
    }

    #[cfg(feature = "unstable-arrangement")]
    #[test]
    fn native_web_theory_and_score_helpers_use_the_same_json_contract() {
        let score = parse_abc("X:1\nT:Theory\nM:4/4\nL:1/4\nK:C\nCEGc|\n").unwrap();
        assert!(validate_score(&score).unwrap().contains("errors"));
        let transposed = transpose_score(&score, 2).unwrap();
        assert_ne!(transposed, score);
        assert_eq!(assign_tablature_positions(&score).unwrap(), score);
        assert_eq!(
            select_fingering(&score, 0, 0, 0, 0, 0, "lowest").unwrap(),
            "null"
        );
        let part = extract_part(&score, 0).unwrap();
        assert_eq!(serde_json::from_str::<Score>(&part).unwrap().parts.len(), 1);
        assert_eq!(
            serde_json::from_str::<Score>(&merge_scores(&score, &score).unwrap())
                .unwrap()
                .parts
                .len(),
            2
        );
        assert!(
            tablature_round_trip_report(&score)
                .unwrap()
                .contains("diagnostics")
        );
        assert!(
            project_tablature_performance(&score, "{}")
                .unwrap()
                .contains("events")
        );

        let c = pitch_from_str("C4").unwrap();
        let e = pitch_from_midi(64, false).unwrap();
        assert!(interval_between(&c, &e).unwrap().contains("semitones"));
        let key = serde_json::to_string(&acorde_core::KeySignature::default()).unwrap();
        assert_eq!(key_alter_for_step(&key, "C").unwrap(), 0);
        assert!(key_contains_pitch(&key, &c).unwrap());
        assert_eq!(key_display_name(&key).unwrap(), "C major");
        let pitches = format!("[{c},{e},{}]", pitch_from_str("G4").unwrap());
        let chord = detect_chord(&pitches).unwrap();
        assert_ne!(chord, "null");
        assert_ne!(roman_numeral(&chord, &key).unwrap(), "null");
        assert_ne!(best_fit_scale(&pitches).unwrap(), "null");
        assert_eq!(clef_middle_line_midi("\"Treble\"").unwrap(), 71);
        assert!(suggested_stem_up(&pitches, "\"Treble\"").unwrap());

        let parsed: Score = serde_json::from_str(&score).unwrap();
        let measure = &parsed.parts[0].staves[0].measures[0];
        let notes = serde_json::to_string(&measure.voices[0]).unwrap();
        let time = serde_json::to_string(&measure.time_sig).unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<serde_json::Value>>(&compute_beams(&notes, &time).unwrap())
                .unwrap()
                .len(),
            4
        );
        assert_eq!(measure_beats_remaining(&score, 0, 0, 0, 0).unwrap(), 0.0);
        assert_eq!(respell_score(&score, false).unwrap(), score);
        assert_eq!(respell_score_to_key(&score).unwrap(), score);
        assert!(
            analyze_for_accordion(&score)
                .unwrap()
                .contains("candidates")
        );
    }

    #[cfg(feature = "unstable-arrangement")]
    #[test]
    fn guided_accordion_json_matches_native_event_timing() {
        let mut score = acorde_core::Score::new("guided", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::from_midi(72, false),
            acorde_core::Duration::Whole,
        )];
        let options: acorde_core::GuidedAccordionOptions = serde_json::from_value(serde_json::json!({
            "pattern": "alternating-bass-chord",
            "chords": [{
                "measure_index": 0,
                "offset_beats": 0.0,
                "chord": {"root": "C", "kind": "major", "bass": null}
            }]
        }))
        .unwrap();
        let native = acorde_core::arrange_with_explicit_chords(&score, options.clone());
        let web: acorde_core::GuidedAccordionResult = serde_json::from_str(
            &arrange_with_explicit_chords(
                &serde_json::to_string(&score).unwrap(),
                &serde_json::to_string(&options).unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(web.contract_version, native.contract_version);
        assert_eq!(web.diagnostics, native.diagnostics);
        let events = |score: &acorde_core::Score| {
            acorde_core::to_playback_events(score, &Default::default())
                .into_iter()
                .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
                .collect::<Vec<_>>()
        };
        assert_eq!(events(web.score.as_ref().unwrap()), events(native.score.as_ref().unwrap()));
        assert_eq!(web.generated_notes, native.generated_notes);
    }

    #[cfg(feature = "unstable-arrangement")]
    #[test]
    fn viewer_json_replays_reparsed_abc_and_keeps_repeated_chord_phase() {
        let abc = "X:1\nM:4/4\nL:1/4\nQ:1/4=60\nK:C\nC E G c|";
        let first = parse_abc(abc).unwrap();
        let second = parse_abc(abc).unwrap();
        let first_score: acorde_core::Score = serde_json::from_str(&first).unwrap();
        let second_score: acorde_core::Score = serde_json::from_str(&second).unwrap();
        assert_ne!(first_score.id, second_score.id);
        let chord = serde_json::json!({
            "measure_index":0,"offset_beats":0.0,
            "chord":{"root":"C","kind":"major","bass":null,"degrees":[]}
        });
        let mut redundant = chord.clone();
        redundant["offset_beats"] = serde_json::json!(2.0);
        let arrange = |chords: Vec<serde_json::Value>| -> acorde_core::GuidedAccordionResult {
            serde_json::from_str(&arrange_with_explicit_chords(&first,
                &serde_json::json!({"pattern":"alternating-bass-chord","chords":chords}).to_string()).unwrap()).unwrap()
        };
        let single = arrange(vec![chord.clone()]);
        let repeated = arrange(vec![chord.clone(), redundant.clone()]);
        let pitches = |result: &acorde_core::GuidedAccordionResult| {
            result.score.as_ref().unwrap().parts[0].staves[1].measures[0].voices[0]
                .iter().map(|note| note.pitches.iter().map(acorde_core::Pitch::to_midi).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        assert_eq!(pitches(&single), pitches(&repeated));
        assert_eq!(pitches(&repeated)[2], vec![43]);
        let selection = serde_json::json!({
            "chords":[chord, redundant], "alternative_chords":null,
            "inversion":null,"bass_mode":"free-bass"
        });
        let selected: acorde_core::AccordionPresetResult = serde_json::from_str(
            &arrange_accordion_preset(&first, &selection.to_string(), "alternating-bass").unwrap()).unwrap();
        let config = selected.resolved_config.unwrap();
        assert!(config.input_fingerprint.starts_with("v2:"));
        let replay: acorde_core::AccordionPresetResult = serde_json::from_str(
            &arrange_from_resolved_preset(&second, &serde_json::to_string(&config).unwrap()).unwrap()).unwrap();
        assert!(replay.diagnostics.is_empty(), "{:?}", replay.diagnostics);
        let native = acorde_core::arrange_from_resolved_preset(&second_score, config);
        assert_eq!(replay.source_notes, native.source_notes);
        assert_eq!(replay.generated_notes, native.generated_notes);
        let replay_score = replay.score.unwrap();
        assert_eq!(replay_score.parts[0].staves[0].measures[0].voices[0][0].id,
            second_score.parts[0].staves[0].measures[0].voices[0][0].id);
        let events = |score: &acorde_core::Score| acorde_core::to_playback_events(score, &Default::default())
            .into_iter().map(|event| (event.pitch_midi, event.time_beats, event.duration_beats)).collect::<Vec<_>>();
        assert_eq!(events(&replay_score), events(native.score.as_ref().unwrap()));
    }

    #[cfg(feature = "unstable-arrangement")]
    #[test]
    fn layered_accordion_json_matches_native_events_and_provenance() {
        let mut score = acorde_core::Score::new("layered", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::from_midi(67, false),
            acorde_core::Duration::Whole,
        )];
        let options: acorde_core::LayeredAccordionOptions = serde_json::from_value(serde_json::json!({
            "chords": [{
                "measure_index": 0,
                "offset_beats": 0.0,
                "chord": {"root": "C", "kind": "major-seventh", "bass": null}
            }],
            "alternative_chords": null,
            "inversion": "first",
            "accompaniment": "bass-chord-pulse",
            "melodic_voice": "third-below",
            "swing": "notated-accompaniment-two-to-one",
            "bass_mode": "free-bass"
        }))
        .unwrap();
        let native = acorde_core::arrange_with_layers(&score, options.clone());
        let web: acorde_core::LayeredAccordionResult = serde_json::from_str(
            &arrange_with_layers(
                &serde_json::to_string(&score).unwrap(),
                &serde_json::to_string(&options).unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(web.diagnostics.is_empty(), "{:?}", web.diagnostics);
        assert_eq!(web.contract_version, native.contract_version);
        assert_eq!(web.resolved_chords, native.resolved_chords);
        assert_eq!(web.source_notes, native.source_notes);
        assert_eq!(web.generated_notes, native.generated_notes);
        assert_eq!(web.notated_swing, native.notated_swing);
        let events = |score: &acorde_core::Score| {
            acorde_core::to_playback_events(score, &Default::default())
                .into_iter()
                .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
                .collect::<Vec<_>>()
        };
        assert_eq!(events(web.score.as_ref().unwrap()), events(native.score.as_ref().unwrap()));
    }

    #[cfg(feature = "unstable-arrangement")]
    #[test]
    fn preset_json_matches_native_seeded_selection_and_replay() {
        let mut score = acorde_core::Score::new("preset", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::from_midi(67, false),
            acorde_core::Duration::Whole,
        )];
        let score_json = serde_json::to_string(&score).unwrap();
        let request: acorde_core::AccordionShuffleOptions = serde_json::from_value(serde_json::json!({
            "selection": {
                "chords": [{"measure_index":0,"offset_beats":0.0,"chord":{"root":"C","kind":"major-seventh","bass":null}}],
                "alternative_chords": null,
                "inversion": null,
                "bass_mode": "free-bass"
            },
            "allowed_preset_ids": ["swing-third", "walking-third"],
            "seed": "18446744073709551615",
            "previous_config": null
        })).unwrap();
        let native = acorde_core::shuffle_accordion_preset(&score, request.clone());
        let web: acorde_core::AccordionPresetResult = serde_json::from_str(
            &shuffle_accordion_preset(&score_json, &serde_json::to_string(&request).unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(web.diagnostics.is_empty(), "{:?}", web.diagnostics);
        assert_eq!(web.resolved_config, native.resolved_config);
        assert_eq!(web.source_notes, native.source_notes);
        assert_eq!(web.generated_notes, native.generated_notes);
        let config_json = serde_json::to_string(web.resolved_config.as_ref().unwrap()).unwrap();
        let replay: acorde_core::AccordionPresetResult = serde_json::from_str(
            &arrange_from_resolved_preset(&score_json, &config_json).unwrap(),
        )
        .unwrap();
        let signature = |score: &acorde_core::Score| {
            acorde_core::to_playback_events(score, &Default::default())
                .into_iter()
                .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
                .collect::<Vec<_>>()
        };
        assert_eq!(signature(web.score.as_ref().unwrap()), signature(native.score.as_ref().unwrap()));
        assert_eq!(signature(web.score.as_ref().unwrap()), signature(replay.score.as_ref().unwrap()));
        let capabilities: acorde_core::AccordionPresetCapabilities =
            serde_json::from_str(&accordion_preset_capabilities().unwrap()).unwrap();
        assert_eq!(capabilities.contract_version, web.contract_version);
    }

    #[cfg(feature = "unstable-arrangement")]
    #[test]
    fn standard_bass_chord_candidates_json_matches_native() {
        use acorde_core::model::standard_bass::{standard_bass_candidates, standard_bass_request_for_chord, StandardBassProfile, StandardBassCandidate};
        let profile_json = r#"{"bass_buttons":[{"id":"C","position":0,"midi":36}],"chord_buttons":[{"id":"Em","position":1,"midi":[64,67,71]}],"max_distance":1}"#;
        let chord_json = r#"{"root":"C","kind":"major-seventh","bass":null}"#;
        let actual: Vec<StandardBassCandidate> = serde_json::from_str(&standard_bass_chord_candidates(profile_json, chord_json, false, false).unwrap()).unwrap();
        let profile: StandardBassProfile = serde_json::from_str(profile_json).unwrap();
        let chord: acorde_core::ChordSymbol = serde_json::from_str(chord_json).unwrap();
        let request = standard_bass_request_for_chord(&chord, false, false).unwrap();
        assert_eq!(actual, standard_bass_candidates(&profile, &request).unwrap());
        assert_eq!(actual[0].chord_button_id, "Em");
    }

    #[cfg(feature = "unstable-arrangement")]
    #[test]
    fn free_bass_json_preserves_events_and_required_instrument() {
        let mut score = acorde_core::Score::new("split", 90, 4, 4, 0, 1);
        let mut note = acorde_core::Note::new(acorde_core::Pitch::from_midi(48, false), acorde_core::Duration::Whole);
        note.pitches.push(acorde_core::Pitch::from_midi(67, false));
        score.parts[0].staves[0].measures[0].voices[0] = vec![note];
        let result: acorde_core::FreeBassResult = serde_json::from_str(&split_for_free_bass(&serde_json::to_string(&score).unwrap(), "{}").unwrap()).unwrap();
        assert!(result.score.is_some());
        assert_eq!(result.source_map.len(), 2);
        assert_eq!(result.required_bass_mode, acorde_core::AccordionBassMode::FreeBass);
        assert!(result.requires_performer_review);
    }

    #[cfg(feature = "unstable-arrangement")]
    #[test]
    fn accordion_reduction_json_matches_native_provenance() {
        let mut score = acorde_core::Score::new("reduction", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::from_midi(72, false),
            acorde_core::Duration::Whole,
        )];
        let mut bass = score.parts[0].clone();
        bass.staves[0].measures[0].voices[0][0].pitches[0] =
            acorde_core::Pitch::from_midi(48, false);
        score.parts.push(bass);
        let options: acorde_core::AccordionReductionOptions = serde_json::from_value(serde_json::json!({
            "right_hand_part_index": 0,
            "left_hand_part_indices": [1],
            "loss_policy": "require-all",
            "octave_fit": false
        }))
        .unwrap();
        let native = acorde_core::arrange_for_accordion_with_options(&score, options.clone());
        let web: acorde_core::AccordionReductionResult = serde_json::from_str(
            &arrange_for_accordion_with_options(
                &serde_json::to_string(&score).unwrap(),
                &serde_json::to_string(&options).unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(web.diagnostics, native.diagnostics);
        assert_eq!(web.source_map, native.source_map);
        assert_eq!(web.transposition_semitones, native.transposition_semitones);
        let pitches = |score: &acorde_core::Score| {
            acorde_core::to_playback_events(score, &Default::default())
                .into_iter()
                .map(|event| (event.pitch_midi, event.time_beats, event.duration_beats))
                .collect::<Vec<_>>()
        };
        assert_eq!(pitches(web.score.as_ref().unwrap()), pitches(native.score.as_ref().unwrap()));
    }

    #[test]
    fn native_web_offline_manifest_and_view_tree_keep_valid_addresses() {
        let mut score = Score::new("Views", 120, 4, 4, 0, 2);
        score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 4),
            acorde_core::Duration::Whole,
        )];
        score
            .views
            .push(acorde_core::ScoreView::linked_part("part", "Part", 0));
        let json = score_to_json(&score).unwrap();
        let request = serde_json::to_string(&acorde_core::OfflineRenderRequest::default()).unwrap();
        let manifest = build_offline_render_manifest(&json, "{}", &request).unwrap();
        validate_offline_render_manifest(&manifest).unwrap();
        let physical = compute_print_layout_for_view(&json, "{}", "part").unwrap();
        assert!(physical.contains("pages"));
        let trees = export_page_render_trees_for_view(&json, "{}", "part").unwrap();
        validate_page_render_trees(&json, &trees).unwrap();
        let selection = acorde_core::ScoreFragmentSelection {
            start: acorde_core::NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 0,
                note: 0,
            },
            end: acorde_core::NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 0,
                note: 0,
            },
        };
        let fragment =
            extract_score_fragment(&json, &serde_json::to_string(&vec![selection]).unwrap())
                .unwrap();
        assert!(fragment.contains("voices"));
    }

    #[test]
    fn native_web_typed_note_edits_are_undoable_and_keep_addresses() {
        let score = parse_abc("X:1\nT:Edits\nM:4/4\nL:1/4\nK:C\nCDEF|\n").unwrap();
        let first = r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#;
        let second = r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":1}"#;
        let mut engine = ScoreEngine::new();
        engine.replace_score(&score).unwrap();
        engine
            .set_note_placement(first, Some(2.0), None, None, None)
            .unwrap();
        engine.set_stem(first, "true").unwrap();
        engine.set_duration(first, "\"Quarter\"", 0).unwrap();
        engine.set_arpeggio(first, "true").unwrap();
        engine.set_cue(first, true).unwrap();
        engine.set_hidden(first, true).unwrap();
        engine.set_unpitched(first, true).unwrap();
        engine.set_note_head(first, "\"Diamond\"").unwrap();
        let edited: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        let note = &edited.parts[0].staves[0].measures[0].voices[0][0];
        assert_eq!(note.offset_x, Some(2.0));
        assert_eq!(note.stem_up, Some(true));
        assert!(note.is_cue && note.hidden && note.is_unpitched);
        assert_eq!(note.note_head, acorde_core::NoteHead::Diamond);
        engine.undo().unwrap();
        let undone: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        assert_ne!(
            undone.parts[0].staves[0].measures[0].voices[0][0].note_head,
            acorde_core::NoteHead::Diamond
        );
        engine.redo().unwrap();

        engine.toggle_slur(first, second).unwrap();
        engine.toggle_trill_line(first, second).unwrap();
        let with_spans: Score = serde_json::from_str(&engine.get_score().unwrap()).unwrap();
        let voice = &with_spans.parts[0].staves[0].measures[0].voices[0];
        assert!(voice[0].slur_start && voice[1].slur_end);
        assert!(voice[0].trill_line_start && voice[1].trill_line_end);
        engine.copy_range(first, second).unwrap();
        engine.paste_range(first).unwrap();
        assert!(engine.get_version() > 2);
    }

    #[test]
    fn web_beam_inference_keeps_fifteen_in_eight_tuplet_separate_from_next_beat() {
        let pitch = acorde_core::Pitch::new(acorde_core::Step::C, 4);
        let mut run = acorde_core::Note::new(pitch.clone(), acorde_core::Duration::ThirtySecond);
        run.tuplet = Some(acorde_core::TupletInfo {
            actual_notes: 15,
            normal_notes: 8,
        });
        let mut notes = vec![run; 15];
        notes.extend([
            acorde_core::Note::new(pitch.clone(), acorde_core::Duration::Eighth),
            acorde_core::Note::new(pitch, acorde_core::Duration::Eighth),
        ]);
        let meter = acorde_core::TimeSignature {
            numerator: 2,
            denominator: 4,
        };
        let beams: Vec<acorde_core::BeamState> = serde_json::from_str(
            &compute_beams(
                &serde_json::to_string(&notes).unwrap(),
                &serde_json::to_string(&meter).unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(beams[14], acorde_core::BeamState::End);
        assert_eq!(
            beams[15..],
            [acorde_core::BeamState::Begin, acorde_core::BeamState::End]
        );
    }
}

// WASM integration tests — run with `wasm-pack test --headless --chrome`
#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

    #[cfg(feature = "measured-print")]
    #[wasm_bindgen_test]
    fn measured_print_browser_uses_supplied_font_and_preserves_verses() {
        let score = acorde_io::parse_mxl(include_bytes!("../../../tests/fixtures/openscore_lieder_aloha_oe.mxl")).unwrap();
        let config = {
            let mut value = acorde_layout::PrintConfig::default();
            value.measures_per_system = 8;
            value
        };
        let font = include_bytes!("../../render-svg/tests/fixtures/Tuffy.ttf");
        let output = engrave_print_pages(&serde_json::to_string(&score).unwrap(),
            &serde_json::to_string(&config).unwrap(), font).unwrap();
        let value: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(value["staff_space_mm"], 1.8);
        // The native measured-print regression pins the same input and settings: the choir
        // staves rest after the first system and are left out, so the song takes two pages.
        assert_eq!(value["pages"].as_array().unwrap().len(), 2);
        let pages = value["pages"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect::<String>();
        assert!(pages.contains("data-acorde-outlined-text"));
        assert!(pages.contains("acorde-lyric-extender\" data-verse=\"2\""));
        assert!(!pages.contains("<text "));
        assert!(engrave_print_pages(&serde_json::to_string(&score).unwrap(),
            &serde_json::to_string(&config).unwrap(), &[]).is_err());
    }

    #[cfg(feature = "unstable-arrangement")]
    #[wasm_bindgen_test]
    fn browser_chord_plan_proposals_replay_and_render() {
        let mut score = Score::new("chord proposals browser", 120, 4, 4, 0, 1);
        let mut note = acorde_core::Note::new(
            acorde_core::Pitch::from_midi(60, false), acorde_core::Duration::Whole,
        );
        note.chord_symbol = acorde_core::detect_chord(&[
            acorde_core::Pitch::from_midi(60, false),
            acorde_core::Pitch::from_midi(64, false),
            acorde_core::Pitch::from_midi(67, false),
        ]);
        score.parts[0].staves[0].measures[0].voices[0] = vec![note];
        let input = score_to_json(&score).unwrap();
        let extracted: serde_json::Value = serde_json::from_str(&extract_chord_plan(&input, "{}").unwrap()).unwrap();
        assert_eq!(extracted["plan"]["entries"][0]["position"]["offset"]["numerator"], 0);
        let request = serde_json::json!({"source_plan":extracted["plan"]});
        let proposals: serde_json::Value = serde_json::from_str(&suggest_chord_plans(&input, &request.to_string()).unwrap()).unwrap();
        let resolved = proposals["candidates"][0]["resolved"].to_string();
        let replay: serde_json::Value = serde_json::from_str(&arrange_from_chord_proposal(&input, &resolved, "held-chord").unwrap()).unwrap();
        assert!(replay["diagnostics"].as_array().unwrap().is_empty());
        let arranged = replay["arrangement"]["score"].to_string();
        assert!(render_score_svg(&arranged, "{}").unwrap().contains("<svg"));
        assert!(!to_playback_events_ex(&arranged, "{}").unwrap().is_empty());
    }

    #[cfg(feature = "unstable-arrangement")]
    #[wasm_bindgen_test]
    fn browser_long_abc_chord_proposals_are_replayable() {
        let abc = format!("X:1\nM:4/4\nL:1/4\nK:C\n{}", "C D E F|".repeat(261));
        let score = parse_abc(&abc).unwrap();
        let proposals: serde_json::Value = serde_json::from_str(&suggest_chord_plans(&score, "{}").unwrap()).unwrap();
        assert!(proposals["diagnostics"].as_array().unwrap().is_empty());
        let resolved = proposals["candidates"][0]["resolved"].to_string();
        let replay: serde_json::Value = serde_json::from_str(&arrange_from_chord_proposal(&score, &resolved, "held-chord").unwrap()).unwrap();
        assert!(replay["diagnostics"].as_array().unwrap().is_empty());
        assert!(replay["arrangement"]["score"].is_object());
    }

    #[wasm_bindgen_test]
    fn browser_print_page_svgs_use_supplied_physical_layout() {
        let score = score_to_json(&Score::new("Print", 120, 4, 4, 0, 2)).unwrap();
        let layout = compute_print_layout(&score, r#"{"measures_per_system":1,"systems_per_page":1}"#).unwrap();
        let pages: Vec<String> = serde_json::from_str(&render_print_page_svgs(&score, &layout).unwrap()).unwrap();
        assert_eq!(pages.len(), 2);
        assert!(pages.iter().all(|page| page.contains("width=\"210.000mm\" height=\"297.000mm\"")));
        assert!(pages[0].contains("acorde-page-number"));
        assert_ne!(pages[0], pages[1]);
        assert!(render_print_page_svgs(&score, "{}").is_err());
    }

    #[wasm_bindgen_test]
    fn browser_musical_position_comparison_keeps_later_beats_aligned() {
        let parse = |notes: &str| parse_abc(&format!("X:1\nM:4/4\nL:1/8\nK:C\n{notes}|")).unwrap();
        let reference = parse("C2 D2 E2 F2");
        let current = parse("C C D2 E2 F2");
        let report: serde_json::Value = serde_json::from_str(
            &compare_musical_positions(&reference, &current, "{}").unwrap(),
        ).unwrap();
        let addresses: Vec<_> = report["changes"].as_array().unwrap().iter()
            .filter_map(|change| change["current"]["note"].as_u64()).collect();
        assert_eq!(addresses, vec![0, 1]);
        assert_eq!(report["changes"][0]["reference"]["note"], 0);
        assert!(report["diagnostics"].as_array().unwrap().is_empty());
        let independent = parse("C2 D2 E2 F2");
        let equal: serde_json::Value = serde_json::from_str(
            &compare_musical_positions(&reference, &independent, "{}").unwrap(),
        ).unwrap();
        assert!(equal["changes"].as_array().unwrap().is_empty());
        let straight = parse("C D E2 F2 G2");
        let swing = parse("(3:2:2 C2 D E2 F2 G2");
        let swung: serde_json::Value = serde_json::from_str(
            &compare_musical_positions(&straight, &swing, "{}").unwrap(),
        ).unwrap();
        let swung_addresses: Vec<_> = swung["changes"].as_array().unwrap().iter()
            .filter_map(|change| change["current"]["note"].as_u64()).collect();
        assert_eq!(swung_addresses, vec![0, 1]);
    }

    #[wasm_bindgen_test]
    fn browser_authored_chord_annotations_return_provenance_without_changing_input() {
        let mut source = Score::new("source chords", 120, 4, 4, 0, 1);
        let mut lower = source.parts[0].clone();
        lower.id = "lower".into();
        source.parts.push(lower);
        source.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::from_midi(62, false), acorde_core::Duration::Quarter,
        )];
        let mut chord = acorde_core::Note::new(
            acorde_core::Pitch::from_midi(62, false), acorde_core::Duration::Half,
        );
        chord.pitches = [62, 66, 69]
            .map(|pitch| acorde_core::Pitch::from_midi(pitch, false)).to_vec();
        source.parts[1].staves[0].measures[0].voices[0] = vec![chord];
        let original = score_to_json(&source).unwrap();
        let report: serde_json::Value = serde_json::from_str(
            &annotate_authored_chords(&original, &original, "{}").unwrap(),
        ).unwrap();
        assert_eq!(report["count"], 1);
        assert_eq!(report["annotations"][0]["source"]["part"], 1);
        assert_eq!(report["annotations"][0]["target"]["note"], 0);
        assert_eq!(report["score"]["parts"][0]["staves"][0]["measures"][0]["voices"][0][0]["chord_symbol"]["root"], "D");
        let annotated = serde_json::to_string(&report["score"]).unwrap();
        assert!(render_score_svg(&annotated, "{}").unwrap().contains("acorde-chord-symbol"));
        let restored: serde_json::Value = serde_json::from_str(
            &parse_mscz(&serialize_mscz(&annotated).unwrap()).unwrap(),
        ).unwrap();
        assert_eq!(restored["parts"][0]["staves"][0]["measures"][0]["voices"][0][0]["chord_symbol"]["root"], "D");
        assert_eq!(score_to_json(&source).unwrap(), original);
    }

    #[wasm_bindgen_test]
    fn browser_auto_beams_work_with_precomputed_layout_and_rows() {
        let mut score = Score::new("viewer beams", 120, 4, 4, 1, 1);
        score.parts[0].staves[0].measures[0].voices[0] = (0..4)
            .map(|_| acorde_core::Note::new(acorde_core::Pitch::from_midi(60, false), acorde_core::Duration::Eighth))
            .collect();
        let score_json = score_to_json(&score).unwrap();
        let layout_json = compute_layout_ex(&score_json, r#"{"measures_per_row":4}"#).unwrap();
        let options = r#"{"auto_beam_unmarked":true}"#;
        let whole = render_score_svg(&score_json, options).unwrap();
        let with_layout = render_score_svg_with_layout(&score_json, &layout_json, options).unwrap();
        let row = render_score_svg_row(&score_json, &layout_json, 0, options).unwrap();
        assert_eq!(whole, with_layout);
        assert!(row.contains("acorde-beam"));
        assert!(render_score_svg(&score_json, "{}").unwrap().contains("acorde-flag"));
    }

    #[cfg(feature = "unstable-arrangement")]
    #[wasm_bindgen_test]
    fn layered_arrangement_renders_plays_and_exports_in_viewer() {
        let mut source = Score::new("layered browser", 120, 4, 4, 0, 1);
        source.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::from_midi(67, false),
            acorde_core::Duration::Whole,
        )];
        let input = score_to_json(&source).expect("source serializes");
        let options = r#"{"chords":[{"measure_index":0,"offset_beats":0.0,"chord":{"root":"C","kind":"major-seventh","bass":null}}],"alternative_chords":null,"inversion":null,"accompaniment":"walking-bass","melodic_voice":"third-below","swing":"straight","bass_mode":"free-bass"}"#;
        let result: acorde_core::LayeredAccordionResult = serde_json::from_str(
            &arrange_with_layers(&input, options).expect("arrangement runs"),
        )
        .expect("result parses");
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let arranged = score_to_json(result.score.as_ref().expect("score returned"))
            .expect("arranged score serializes");
        let svg = render_score_svg(&arranged, "{}").expect("SVG renders");
        assert!(svg.contains("data-note-addr"));
        let events: Vec<acorde_core::PlaybackEvent> = serde_json::from_str(
            &to_playback_events_ex(&arranged, "{}").expect("playback computes"),
        )
        .expect("events parse");
        assert!(events.iter().any(|event| event.pitch_midi == 64));
        let mscz = serialize_mscz(&arranged).expect("MSCZ exports");
        let restored: Score = serde_json::from_str(&parse_mscz(&mscz).expect("MSCZ reparses"))
            .expect("restored score parses");
        assert_eq!(restored.parts[0].staves[0].measures[0].voices[0][0].pitches,
            source.parts[0].staves[0].measures[0].voices[0][0].pitches);
    }

    #[cfg(feature = "unstable-arrangement")]
    mod standard_bass_staves_fixture {
        include!("../../../tests/fixtures/arrangement/standard_bass_staves.rs");
    }

    #[cfg(feature = "unstable-arrangement")]
    #[wasm_bindgen_test]
    fn browser_standard_bass_presets_preserve_playback_and_render_three_staves() {
        let baseline: std::collections::BTreeMap<String, Vec<(f64, f64, u8)>> =
            serde_json::from_str(include_str!(
                "../../../tests/fixtures/arrangement/standard-bass-staves-events.json"
            )).unwrap();
        let selection = serde_json::to_string(&standard_bass_staves_fixture::selection()).unwrap();
        let events = |score: &str| {
            let mut tuples: Vec<_> = serde_json::from_str::<Vec<acorde_core::PlaybackEvent>>(
                &to_playback_events_ex(score, "{}").unwrap(),
            ).unwrap().into_iter()
                .map(|event| (event.time_beats, event.duration_beats, event.pitch_midi))
                .collect();
            tuples.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
            tuples
        };
        for (preset, abc) in standard_bass_staves_fixture::EXAMPLES {
            let source = parse_abc(abc).unwrap();
            let result: acorde_core::AccordionPresetResult = serde_json::from_str(
                &arrange_accordion_preset(&source, &selection, preset).unwrap(),
            ).unwrap();
            let score = result.score.unwrap();
            assert_eq!(score.parts[0].staves.len(), 3, "{preset}");
            let json = score_to_json(&score).unwrap();
            let svg = render_score_svg(&json, r#"{"interactive":true}"#).unwrap();
            assert!(svg.contains("data-note-addr=\"0:1:") && svg.contains("data-note-addr=\"0:2:"));
            assert_eq!(events(&json), baseline[preset], "{preset}");
            #[cfg(feature = "musicxml")]
            assert_eq!(
                events(&parse_musicxml(&serialize_musicxml(&json).unwrap()).unwrap()),
                baseline[preset],
                "{preset} MusicXML"
            );
        }
    }

    #[cfg(feature = "unstable-arrangement")]
    #[wasm_bindgen_test]
    fn browser_nine_eight_preset_writes_bass_staff_and_playback() {
        let source = parse_abc("X:1\nM:9/8\nL:1/8\nK:C\nC3 C3 C3 |]").unwrap();
        let selection = r#"{"chords":[{"measure_index":0,"offset_beats":0,"chord":{"root":"C","kind":"major","bass":null}}],"alternative_chords":null,"inversion":null,"bass_mode":"standard-bass"}"#;
        for preset in ["bass-pulse", "alternating-bass", "offbeat-chords"] {
            let result: acorde_core::AccordionPresetResult = serde_json::from_str(
                &arrange_accordion_preset(&source, selection, preset).unwrap(),
            )
            .unwrap();
            assert!(result.diagnostics.is_empty(), "{preset}: {:?}", result.diagnostics);
            assert_eq!(result.score.as_ref().unwrap().parts[0].staves.len(), 3);
            assert!(result.generated_notes.iter().all(|address| address.staff > 0));
            let arranged = score_to_json(result.score.as_ref().unwrap()).unwrap();
            let svg = render_score_svg(&arranged, "{}").unwrap();
            assert!(svg.contains("<svg"));
            let events: Vec<acorde_core::PlaybackEvent> =
                serde_json::from_str(&to_playback_events_ex(&arranged, "{}").unwrap()).unwrap();
            assert!(events.iter().any(|event| {
                event.source.as_ref().is_some_and(|address| address.staff == 1)
            }));
        }
    }

    #[cfg(feature = "unstable-arrangement")]
    #[wasm_bindgen_test]
    fn preset_choose_shuffle_replay_and_render_in_viewer() {
        let mut source = Score::new("presets browser", 120, 4, 4, 0, 1);
        source.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::from_midi(67, false),
            acorde_core::Duration::Whole,
        )];
        let input = score_to_json(&source).expect("source serializes");
        let selection = r#"{"chords":[{"measure_index":0,"offset_beats":0.0,"chord":{"root":"C","kind":"major-seventh","bass":null}}],"alternative_chords":null,"inversion":null,"bass_mode":"free-bass"}"#;
        let capabilities: serde_json::Value = serde_json::from_str(
            &accordion_preset_capabilities().expect("capabilities serialize"),
        )
        .expect("capabilities parse");
        assert_eq!(capabilities["contract_version"], 1);
        for preset_id in ["swing-third", "walking-bass", "walking-third"] {
            let result: acorde_core::AccordionPresetResult = serde_json::from_str(
                &arrange_accordion_preset(&input, selection, preset_id).expect("preset arranges"),
            )
            .expect("result parses");
            assert!(result.diagnostics.is_empty(), "{preset_id}: {:?}", result.diagnostics);
            let arranged = score_to_json(result.score.as_ref().expect("score returned"))
                .expect("arranged score serializes");
            assert!(render_score_svg(&arranged, "{}").expect("SVG renders").contains("<svg"));
            let events: Vec<acorde_core::PlaybackEvent> = serde_json::from_str(
                &to_playback_events_ex(&arranged, "{}").expect("playback computes"),
            )
            .expect("events parse");
            assert!(events.iter().any(|event| event.pitch_midi == 67));
            if preset_id == "swing-third" {
                assert!(result.notated_swing);
                assert!(events.iter().any(|event| event.pitch_midi == 64));
            }
        }
        let request = format!(r#"{{"selection":{selection},"allowed_preset_ids":["swing-third","walking-third"],"seed":"42","previous_config":null}}"#);
        let shuffled: acorde_core::AccordionPresetResult = serde_json::from_str(
            &shuffle_accordion_preset(&input, &request).expect("shuffle arranges"),
        )
        .expect("shuffle parses");
        let config = serde_json::to_string(shuffled.resolved_config.as_ref().unwrap()).unwrap();
        let replay: acorde_core::AccordionPresetResult = serde_json::from_str(
            &arrange_from_resolved_preset(&input, &config).expect("replay arranges"),
        )
        .expect("replay parses");
        assert_eq!(shuffled.resolved_config, replay.resolved_config);
        let arranged = score_to_json(replay.score.as_ref().unwrap()).unwrap();
        assert!(!serialize_mscz(&arranged).expect("MSCZ exports").is_empty());
    }

    #[cfg(feature = "musicxml")]
    #[wasm_bindgen_test]
    fn parse_musicxml_empty_returns_err() {
        assert!(parse_musicxml("").is_err());
    }

    #[cfg(feature = "musicxml")]
    #[wasm_bindgen_test]
    fn parse_musicxml_garbage_returns_err() {
        assert!(parse_musicxml("not xml at all!!!").is_err());
    }

    #[wasm_bindgen_test]
    fn abc_svg_rendering_preserves_whitespace_beam_groups() {
        let abc = "X:1\nT:Beam test\nM:2/2\nL:1/8\nK:G\n|:G2BG DGBG:|\n";
        let svg = parse_abc_render_svg(abc, "{}").expect("renders ABC beam fixture");

        // `BG` and `DGBG` are separate adjacent-note runs. The spaces around them must not
        // be treated as formatting-only whitespace, or SVG would join the two beam groups.
        assert_eq!(svg.matches("acorde-beam").count(), 2);
    }

    #[wasm_bindgen_test]
    fn viewer_abc_layout_playback_and_mscz_contract() {
        let abc = "X:1\nT:Viewer contract\nM:4/4\nL:1/8\nK:C\nCDEF GABc|cBAG FEDC|\n";
        let score_json = parse_abc(abc).expect("ABC parses");
        let score: Score = serde_json::from_str(&score_json).expect("score JSON parses");
        let voice = &score.parts[0].staves[0].measures[0].voices[0];
        assert_eq!(voice.len(), 8);
        let notes_json = serde_json::to_string(voice).expect("notes serialize");
        let time_json =
            serde_json::to_string(&score.settings.time_signature).expect("meter serializes");
        let beams: Vec<acorde_core::BeamState> =
            serde_json::from_str(&compute_beams(&notes_json, &time_json).expect("beams compute"))
                .expect("beam JSON parses");
        assert_eq!(beams.len(), voice.len());
        let layout =
            compute_layout_ex(&score_json, r#"{"measures_per_row":4}"#).expect("layout computes");
        let svg = render_score_svg_with_layout(&score_json, &layout, "{}").expect("SVG renders");
        assert!(svg.contains("data-note-addr"));
        assert!(svg.contains("acorde-beam"));
        let events: Vec<acorde_core::PlaybackEvent> = serde_json::from_str(
            &to_playback_events_ex(&score_json, "{}").expect("playback events compute"),
        )
        .expect("playback JSON parses");
        assert_eq!(events.len(), 16);
        let mscz = serialize_mscz(&score_json).expect("MSCZ exports");
        let restored: Score = serde_json::from_str(&parse_mscz(&mscz).expect("MSCZ reparses"))
            .expect("restored score JSON parses");
        let restored_voice = &restored.parts[0].staves[0].measures[0].voices[0];
        assert_eq!(restored_voice.len(), voice.len());
        for (original, restored) in voice.iter().zip(restored_voice) {
            assert_eq!(original.pitches, restored.pitches);
            assert_eq!(original.duration, restored.duration);
            assert_eq!(original.dot_count, restored.dot_count);
        }
        let restored_events: Vec<acorde_core::PlaybackEvent> = serde_json::from_str(
            &to_playback_events_ex(&score_to_json(&restored).expect("score serializes"), "{}")
                .expect("restored playback computes"),
        )
        .expect("restored playback JSON parses");
        assert_eq!(
            serde_json::to_value(events).expect("events serialize"),
            serde_json::to_value(restored_events).expect("restored events serialize")
        );
    }

    #[wasm_bindgen_test]
    fn staff_gap_json_moves_lower_staff_without_changing_notes_or_playback() {
        let mut score = Score::new("staff gap", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 5),
            acorde_core::Duration::Whole,
        )];
        let mut lower = score.parts[0].staves[0].clone();
        lower.clef = acorde_core::Clef::Bass;
        lower.measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 3),
            acorde_core::Duration::Whole,
        )];
        score.parts[0].staves.push(lower);
        let score_json = score_to_json(&score).expect("score serializes");
        let layout_json =
            compute_layout_ex(&score_json, r#"{"measures_per_row":1}"#).expect("layout computes");
        let compact_options =
            r#"{"width":1200,"staff_size":10,"measures_per_system":1,"staff_gap":8}"#;
        let spacious_options =
            r#"{"width":1200,"staff_size":10,"measures_per_system":1,"staff_gap":20}"#;
        let compact_svg = render_score_svg(&score_json, compact_options).expect("compact SVG");
        let spacious_svg = render_score_svg(&score_json, spacious_options).expect("spacious SVG");
        assert_ne!(compact_svg, spacious_svg);
        assert_ne!(
            render_score_svg_with_layout(&score_json, &layout_json, compact_options)
                .expect("compact layout SVG"),
            render_score_svg_with_layout(&score_json, &layout_json, spacious_options)
                .expect("spacious layout SVG")
        );
        assert_ne!(
            render_score_svg_row(&score_json, &layout_json, 0, compact_options)
                .expect("compact row SVG"),
            render_score_svg_row(&score_json, &layout_json, 0, spacious_options)
                .expect("spacious row SVG")
        );
        let metadata = |options| -> acorde_render_svg::RenderMetadata {
            serde_json::from_str(
                &render_score_metadata(&score_json, &layout_json, options)
                    .expect("metadata renders"),
            )
            .expect("metadata JSON parses")
        };
        let compact = metadata(compact_options);
        let spacious = metadata(spacious_options);
        let bounds = |metadata: &acorde_render_svg::RenderMetadata, staff| {
            let note = metadata
                .address_bounds
                .iter()
                .find(|bounds| bounds.staff == staff)
                .expect("staff note has bounds");
            (note.y, note.height)
        };
        assert_eq!(compact.note_count, spacious.note_count);
        assert!((spacious.height - compact.height - 120.0).abs() < 0.1);
        assert!((bounds(&spacious, 1).0 - bounds(&compact, 1).0 - 120.0).abs() < 0.1);
        assert!((bounds(&spacious, 0).0 - bounds(&compact, 0).0).abs() < 0.1);
        assert!((bounds(&spacious, 1).1 - bounds(&compact, 1).1).abs() < 0.1);
        let playback = to_playback_events_ex(&score_json, "{}").expect("playback computes");
        assert_eq!(
            serde_json::from_str::<Vec<acorde_core::PlaybackEvent>>(&playback)
                .expect("events parse")
                .len(),
            2
        );
        assert_eq!(playback, to_playback_events_ex(&score_json, "{}").unwrap());
        assert!(render_score_svg(&score_json, r#"{"staff_gap":0}"#).is_err());
        assert!(render_score_svg(&score_json, r#"{"staff_gap":"bad"}"#).is_err());
    }

    #[wasm_bindgen_test]
    fn engine_undo_empty_returns_err() {
        let mut engine = ScoreEngine::new();
        assert!(engine.undo().is_err());
    }

    #[wasm_bindgen_test]
    fn browser_render_contract_roundtrips_and_rejects_bad_json() {
        let score_json = serde_json::to_string(&Score::default()).unwrap();
        let layout_json = compute_layout_ex(&score_json, r#"{"measures_per_row":4}"#).unwrap();
        let svg = render_score_svg_with_layout(&score_json, &layout_json, "{}").unwrap();
        assert!(svg.starts_with("<svg"));
        let row = render_score_svg_row(&score_json, &layout_json, 0, "{}").unwrap();
        assert!(row.starts_with("<svg"));
        let metadata = render_score_metadata(&score_json, &layout_json, "{}").unwrap();
        assert!(metadata.contains("contract_version"));
        assert!(metadata.contains("accessible_text"));
        assert!(metadata.contains("address_bounds"));
        assert!(metadata.contains("score_texts"));
        assert!(metadata.contains("tablature_positions"));
        assert!(metadata.contains("note_semantics"));
        assert_eq!(render_preflight(&score_json).unwrap(), "[]");
        assert_eq!(glyph_resource_contract_version(), 1);
        let descriptor = r#"{
            "contract_version":1,
            "resource_key":"publisher-font-v2",
            "metrics_contract_version":1,
            "license_notice":"licensed by publisher",
            "fallback":"Reject"
        }"#;
        assert!(validate_glyph_resource_descriptor(descriptor).is_ok());
        assert!(validate_glyph_resource_descriptor("{}").is_err());
        let print_layout = compute_print_layout(&score_json, "{}").unwrap();
        assert!(print_layout.contains("contract_version"));
        assert!(print_layout.contains("pages"));
        let page_trees = export_page_render_trees(&score_json, "{}").unwrap();
        assert!(page_trees.contains("contract_version"));
        assert!(page_trees.contains("nodes"));
        assert!(validate_page_render_trees(&score_json, &page_trees).is_ok());
        let native_trees = acorde_layout::compute_print_layout(
            &Score::default(),
            &acorde_layout::PrintConfig::default(),
        )
        .unwrap()
        .export_page_render_trees(&Score::default())
        .unwrap();
        // Compare both through JSON text: f32 fields print shortest-form there, while
        // `to_value` widens them to f64 (38.4 vs 38.400001525878906).
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&page_trees).unwrap(),
            serde_json::from_str::<serde_json::Value>(
                &serde_json::to_string(&native_trees).unwrap()
            )
            .unwrap()
        );
        assert!(compute_print_layout(&score_json, "not-json").is_err());
        assert!(render_score_svg_with_layout("{}", &layout_json, "{}").is_err());
        assert!(render_score_svg_row(&score_json, &layout_json, 99, "{}").is_err());
        assert!(render_score_metadata(&score_json, "not-json", "{}").is_err());

        let mut view_score = Score::default();
        let mut view = acorde_core::ScoreView::linked_part("part", "Part", 0);
        view.layout.measures_per_row = Some(1);
        view_score.views.push(view);
        let view_score_json = serde_json::to_string(&view_score).unwrap();
        let view_layout = compute_print_layout_for_view(&view_score_json, "{}", "part").unwrap();
        assert!(view_layout.contains("systems"));
        let view_trees = export_page_render_trees_for_view(&view_score_json, "{}", "part").unwrap();
        assert!(validate_page_render_trees(&view_score_json, &view_trees).is_ok());
    }

    #[wasm_bindgen_test]
    fn offline_manifest_matches_native_core_contract() {
        let mut score = Score::new("offline", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 4),
            acorde_core::Duration::Quarter,
        )];
        score.parts[0]
            .midi_control_changes
            .push(acorde_core::MidiControlChange {
                tick: 480,
                channel: 2,
                controller: 64,
                value: 127,
            });
        score.parts[0]
            .midi_pitch_bends
            .push(acorde_core::MidiPitchBend {
                tick: 480,
                channel: 2,
                value: -512,
            });
        score.parts[0]
            .midi_program_changes
            .push(acorde_core::MidiProgramChange {
                tick: 480,
                channel: 2,
                program: 41,
            });
        score.parts[0]
            .midi_aftertouch
            .push(acorde_core::MidiAftertouch {
                tick: 480,
                channel: 2,
                key: Some(64),
                value: 88,
            });
        let options = acorde_core::PlaybackOptions::default();
        let request = {
            let mut value = acorde_core::OfflineRenderRequest::default();
            value.sample_rate_hz = 48_000;
            value.release_tail_millis = 100;
            value
        };
        let score_json = serde_json::to_string(&score).unwrap();
        let options_json = serde_json::to_string(&options).unwrap();
        let request_json = serde_json::to_string(&request).unwrap();
        let wasm: serde_json::Value = serde_json::from_str(
            &build_offline_render_manifest(&score_json, &options_json, &request_json).unwrap(),
        )
        .unwrap();
        let native = serde_json::to_value(
            acorde_core::build_offline_render_manifest(&score, &options, &request).unwrap(),
        )
        .unwrap();
        assert_eq!(wasm, native);
        assert!(
            wasm["semantic_events"]
                .as_array()
                .is_some_and(|events| events.len() >= 4)
        );
        assert!(
            validate_offline_render_manifest(
                &serde_json::to_string(&wasm).expect("manifest JSON serializes")
            )
            .is_ok()
        );
        let mut invalid = wasm;
        invalid["duration_frames"] = serde_json::json!(1);
        assert!(
            validate_offline_render_manifest(
                &serde_json::to_string(&invalid).expect("invalid manifest JSON serializes")
            )
            .is_err()
        );
    }

    #[wasm_bindgen_test]
    fn tuplet_duration_scaling_matches_native_core_contract() {
        let mut score = Score::new("tuplet scaling", 120, 4, 4, 0, 1);
        let mut note = acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 4),
            acorde_core::Duration::Quarter,
        );
        note.tuplet = Some(acorde_core::TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        });
        score.parts[0].staves[0].measures[0].voices[0] = vec![note];
        let command = acorde_core::Command::ScaleVoiceRange(acorde_core::ScaleVoiceRangeCmd::new(
            0,
            0,
            0,
            0,
            0,
            acorde_core::DurationScale::Half,
        ));
        let score_json = serde_json::to_string(&score).unwrap();
        let command_json = serde_json::to_string(&command).unwrap();
        let mut wasm: serde_json::Value =
            serde_json::from_str(&apply_score_command(&score_json, &command_json).unwrap())
                .unwrap();

        let mut native = acorde_core::ScoreEngine::new();
        native.try_replace_score(score).unwrap();
        let hint = native.apply(command).unwrap();
        let mut native = serde_json::json!({ "score": native.score, "hint": hint });
        fn remove_generated_ids(value: &mut serde_json::Value) {
            match value {
                serde_json::Value::Array(items) => {
                    for item in items {
                        remove_generated_ids(item);
                    }
                }
                serde_json::Value::Object(object) => {
                    object.remove("id");
                    for value in object.values_mut() {
                        remove_generated_ids(value);
                    }
                }
                _ => {}
            }
        }
        remove_generated_ids(&mut wasm);
        remove_generated_ids(&mut native);
        assert_eq!(wasm, native);
    }

    #[wasm_bindgen_test]
    fn tuplet_measure_split_matches_native_core_contract() {
        let mut score = Score::new("tuplet split", 120, 4, 4, 0, 1);
        let ratio = acorde_core::TupletInfo {
            actual_notes: 3,
            normal_notes: 2,
        };
        let mut first = acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 4),
            acorde_core::Duration::Quarter,
        );
        first.tuplet = Some(ratio.clone());
        let mut second = acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::D, 4),
            acorde_core::Duration::Quarter,
        );
        second.tuplet = Some(ratio.clone());
        let mut third = acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::E, 4),
            acorde_core::Duration::Quarter,
        );
        third.tuplet = Some(ratio);
        let fourth = acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::F, 4),
            acorde_core::Duration::Half,
        );
        score.parts[0].staves[0].measures[0].voices[0] = vec![first, second, third, fourth];
        let command = acorde_core::Command::SplitMeasure(acorde_core::SplitMeasureCmd {
            measure_index: 0,
            split_at_beats: 2.0,
        });
        let score_json = serde_json::to_string(&score).unwrap();
        let command_json = serde_json::to_string(&command).unwrap();
        let wasm: serde_json::Value =
            serde_json::from_str(&apply_score_command(&score_json, &command_json).unwrap())
                .unwrap();

        let mut native = acorde_core::ScoreEngine::new();
        native.try_replace_score(score).unwrap();
        let hint = native.apply(command).unwrap();
        let native = serde_json::json!({ "score": native.score, "hint": hint });
        assert_eq!(wasm, native);
    }

    #[wasm_bindgen_test]
    fn score_fragment_matches_native_core_contract() {
        let mut score = Score::new("fragment", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = vec![acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 4),
            acorde_core::Duration::Quarter,
        )];
        let selections = vec![acorde_core::ScoreFragmentSelection {
            start: acorde_core::NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 0,
                note: 0,
            },
            end: acorde_core::NoteAddr {
                part: 0,
                staff: 0,
                measure: 0,
                voice: 0,
                note: 0,
            },
        }];
        let score_json = serde_json::to_string(&score).unwrap();
        let selections_json = serde_json::to_string(&selections).unwrap();
        let wasm: serde_json::Value =
            serde_json::from_str(&extract_score_fragment(&score_json, &selections_json).unwrap())
                .unwrap();
        let native =
            serde_json::to_value(acorde_core::extract_score_fragment(&score, &selections).unwrap())
                .unwrap();
        assert_eq!(wasm, native);
    }

    #[wasm_bindgen_test]
    fn browser_render_preflight_accepts_percussion_clef() {
        let mut score = Score::new("preflight", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].clef = acorde_core::Clef::Percussion;
        let score_json = serde_json::to_string(&score).unwrap();
        let report = render_preflight(&score_json).unwrap();
        assert_eq!(report, "[]");
    }

    #[wasm_bindgen_test]
    fn browser_render_preflight_preserves_text_boundary_diagnostics() {
        let mut score = Score::new("preflight", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0]
            .texts
            .push(acorde_core::StyledText::new(acorde_core::TextStyle::Expression, "bad\u{1}".to_string()));
        let score_json = serde_json::to_string(&score).unwrap();
        let report = render_preflight(&score_json).unwrap();
        assert!(report.contains("InvalidXmlCharacter"));
        assert!(report.contains("/score/part/1/staff/1/measure/1/text/1"));
    }

    #[cfg(feature = "soundfont")]
    #[wasm_bindgen_test]
    fn browser_soundfont_snapshot_exposes_materialized_zone_metadata() {
        let snapshot = soundfont_preset_snapshot(
            include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2"),
            "fixture-provider",
            0,
            0,
        )
        .unwrap();
        assert!(snapshot.contains("\"format\":\"Sf2\""));
        assert!(snapshot.contains("\"checksum\":"));
        assert!(snapshot.contains("\"provider_version\":\"fixture-provider\""));
        assert!(snapshot.contains("\"zones\":["));
    }

    #[wasm_bindgen_test]
    fn browser_analysis_cache_reuses_results_and_reports_stats() {
        let score_json = serde_json::to_string(&Score::default()).unwrap();
        let mut cache = AnalysisCache::new(2).unwrap();
        assert_eq!(cache.capacity(), 2);
        let first = cache.analyze(&score_json).unwrap();
        let second = cache.analyze(&score_json).unwrap();
        assert_eq!(first, second);
        assert_eq!(cache.len(), 1);
        let stats = cache.stats().unwrap();
        assert!(stats.contains("\"hits\":1"));
        assert!(stats.contains("\"misses\":1"));
    }

    #[wasm_bindgen_test]
    fn browser_analysis_preserves_microtonal_intervals_and_key_weights() {
        let mut score = Score::new("microtone", 120, 9, 8, 0, 1);
        let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
        voice.clear();
        voice.push(acorde_core::Note::new(
            acorde_core::Pitch::try_with_microtone(acorde_core::Step::C, 4, 0, 25)
                .expect("valid microtone"),
            acorde_core::Duration::Whole,
        ));
        voice.push(acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::D, 4),
            acorde_core::Duration::Eighth,
        ));
        let score_json = serde_json::to_string(&score).unwrap();
        let analysis = analyze_score(&score_json).unwrap();
        assert!(analysis.contains("\"cents\":175"));
        assert!(analysis.contains("\"weighted_covered_beats\":"));
        assert!(analysis.contains("\"total_duration_beats\":4.5"));
    }

    #[wasm_bindgen_test]
    fn browser_aarden_essen_keys_match_the_native_candidate_set() {
        let mut score = Score::default();
        let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
        voice.clear();
        for step in [
            acorde_core::Step::C,
            acorde_core::Step::D,
            acorde_core::Step::E,
            acorde_core::Step::F,
            acorde_core::Step::G,
            acorde_core::Step::A,
            acorde_core::Step::B,
            acorde_core::Step::C,
        ] {
            voice.push(acorde_core::Note::new(
                acorde_core::Pitch::new(step, 4),
                acorde_core::Duration::Eighth,
            ));
        }
        let score_json = serde_json::to_string(&score).unwrap();
        let result = estimate_keys_with_aarden_essen_profile(&score_json).unwrap();
        let parsed: Vec<acorde_analysis::KeyEstimate> = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed, acorde_analysis::estimate_keys_with_aarden_essen_profile(&score));
    }

    #[wasm_bindgen_test]
    fn browser_analysis_diff_reports_category_changes() {
        let previous_score = Score::default();
        let mut current_score = Score::default();
        let voice = &mut current_score.parts[0].staves[0].measures[0].voices[0];
        voice.clear();
        for step in [
            acorde_core::Step::C,
            acorde_core::Step::E,
            acorde_core::Step::G,
        ] {
            voice.push(acorde_core::Note::new(
                acorde_core::Pitch::new(step, 4),
                acorde_core::Duration::Quarter,
            ));
        }
        let previous = analyze_score(&serde_json::to_string(&previous_score).unwrap()).unwrap();
        let current = analyze_score(&serde_json::to_string(&current_score).unwrap()).unwrap();
        let diff = diff_analysis(&previous, &current).unwrap();
        assert!(diff.contains("Chords"));
        assert!(diff.contains("Intervals"));
    }

    #[wasm_bindgen_test]
    fn browser_compatibility_report_combines_score_and_analysis_gates() {
        let source = serde_json::to_string(&Score::default()).unwrap();
        let mut candidate_score = Score::default();
        candidate_score.metadata.title = "Candidate".to_owned();
        let candidate = serde_json::to_string(&candidate_score).unwrap();
        let report = compatibility_report(&source, &candidate).unwrap();
        assert!(report.contains("\"semantic_equivalent\":false"));
        assert!(report.contains("\"analysis_equivalent\":true"));
        assert!(report.contains("\"lossless\":false"));

        let identical = compatibility_report(&source, &source).unwrap();
        assert!(identical.contains("\"semantic_equivalent\":true"));
        assert!(identical.contains("\"analysis_equivalent\":true"));
        assert!(identical.contains("\"lossless\":true"));
    }

    #[wasm_bindgen_test]
    fn browser_analysis_explanation_roundtrips_provenance() {
        let mut score = Score::default();
        let voice = &mut score.parts[0].staves[0].measures[0].voices[0];
        voice.clear();
        for step in [
            acorde_core::Step::C,
            acorde_core::Step::E,
            acorde_core::Step::G,
        ] {
            voice.push(acorde_core::Note::new(
                acorde_core::Pitch::new(step, 4),
                acorde_core::Duration::Quarter,
            ));
        }
        let score_json = serde_json::to_string(&score).unwrap();
        let analysis = analyze_score(&score_json).unwrap();
        let address = r#"{"part":0,"staff":0,"measure":0,"voice":0,"note":0}"#;
        let provenance = analysis_provenance(&analysis, address).unwrap();
        assert!(provenance.contains("pitch-class-template"));
        let explanation = explain_analysis_change(&analysis, &analysis, address).unwrap();
        assert!(explanation.contains("pitch-class-template"));
        assert!(explanation.contains("previous"));
        assert!(explanation.contains("current"));
    }

    #[wasm_bindgen_test]
    fn browser_score_patch_roundtrips() {
        let before = serde_json::to_string(&Score::default()).unwrap();
        let mut after_score = Score::default();
        after_score.metadata.title = "Patched".to_string();
        let after = serde_json::to_string(&after_score).unwrap();
        let patches = score_patch(&before, &after).unwrap();
        let patched = apply_score_patch(&before, &patches).unwrap();
        assert!(patched.contains("Patched"));
        assert!(apply_score_patch(&before, "not-json").is_err());
    }

    #[wasm_bindgen_test]
    fn browser_fingering_selection_is_deterministic() {
        let mut score = Score::default();
        score.parts[0].staves[0].measures[0].voices[0].push(acorde_core::Note::new(
            acorde_core::Pitch::new(acorde_core::Step::C, 4),
            acorde_core::Duration::Quarter,
        ));
        let note = &mut score.parts[0].staves[0].measures[0].voices[0][0];
        note.fingerings = vec![3, 1, 4];
        note.fingering = Some(3);
        let score_json = serde_json::to_string(&score).unwrap();
        assert_eq!(
            select_fingering(&score_json, 0, 0, 0, 0, 0, "source-order").unwrap(),
            "3"
        );
        assert_eq!(
            select_fingering(&score_json, 0, 0, 0, 0, 0, "lowest").unwrap(),
            "1"
        );
        assert_eq!(
            select_fingering(&score_json, 0, 0, 0, 0, 0, "highest").unwrap(),
            "4"
        );
        assert!(select_fingering(&score_json, 9, 0, 0, 0, 0, "lowest").is_err());
    }

    #[wasm_bindgen_test]
    fn browser_json_limits_reject_oversized_inputs() {
        let oversized_score = "{".to_string() + &"x".repeat(MAX_SCORE_JSON_BYTES);
        assert!(render_score_svg(&oversized_score, "{}").is_err());

        let oversized_options = "{".to_string() + &"x".repeat(MAX_OPTIONS_JSON_BYTES);
        let score_json = serde_json::to_string(&Score::default()).unwrap();
        assert!(render_score_svg(&score_json, &oversized_options).is_err());
    }
}
}

#[cfg(not(all(
    feature = "playback-only",
    not(any(feature = "full", feature = "viewer"))
)))]
pub use full_api::*;
