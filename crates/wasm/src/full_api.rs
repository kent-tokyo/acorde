use acorde_core::{Command, Score};
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;

// ── helpers ───────────────────────────────────────────────────────────────────

pub(super) const MAX_SCORE_JSON_BYTES: usize = 16 * 1024 * 1024;
pub(super) const MAX_LAYOUT_JSON_BYTES: usize = 32 * 1024 * 1024;
pub(super) const MAX_OPTIONS_JSON_BYTES: usize = 64 * 1024;
#[cfg(feature = "unstable-arrangement")]
pub(super) const MAX_CHORD_PLAN_JSON_BYTES: usize = 2 * 1024 * 1024;
// Resolved harmony stores the original permissions and selected chord plan.
#[cfg(feature = "unstable-arrangement")]
pub(super) const MAX_HARMONY_REPLAY_JSON_BYTES: usize = 8 * 1024 * 1024;
pub(super) const MAX_SMALL_JSON_BYTES: usize = 256 * 1024;
#[cfg(feature = "soundfont")]
pub(super) const MAX_SOUNDFONT_BYTES: usize = acorde_soundfont::MAX_ASSET_BYTES;

pub(super) fn js_err(msg: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&msg.to_string())
}

pub(super) fn parse_json<T: DeserializeOwned>(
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

pub(super) fn score_from_json(json: &str) -> Result<Score, JsValue> {
    parse_json(json, "score", MAX_SCORE_JSON_BYTES)
}

pub(super) fn validated_score_from_json(json: &str) -> Result<Score, JsValue> {
    let score = score_from_json(json)?;
    if !acorde_core::validate(&score).is_valid() {
        return Err(js_err("score failed structural validation"));
    }
    Ok(score)
}

pub(super) fn score_to_json(score: &Score) -> Result<String, JsValue> {
    serde_json::to_string(score).map_err(|e| js_err(format!("score serialization failed: {e}")))
}

/// Parse SVG options; the config is `Some` only when an extended setting (`staff_gap`,
/// `auto_beam_unmarked`, `smufl_font`) is present, so plain options keep the legacy path.
pub(super) fn svg_render_options(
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

pub(super) fn render_svg_from_json(score: &Score, options_json: &str) -> Result<String, JsValue> {
    let (options, config) = svg_render_options(options_json)?;
    if let Some(config) = config {
        acorde_render_svg::render_svg_with_config(score, &config).map_err(js_err)
    } else {
        acorde_render_svg::render_svg(score, &options).map_err(js_err)
    }
}

pub(super) fn render_preview_from_json(
    score: &Score,
    options_json: &str,
) -> Result<String, JsValue> {
    let options: acorde_render_svg::PreviewOptions =
        parse_json(options_json, "preview options", MAX_OPTIONS_JSON_BYTES)?;
    acorde_render_svg::render_preview_svg(score, &options).map_err(js_err)
}

#[cfg(feature = "omr")]
pub(super) fn recognize_omr_png_json(data: &[u8], config_json: &str) -> Result<String, String> {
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

mod analysis;
pub use analysis::*;
mod arrangement;
pub use arrangement::*;
mod engine;
pub use engine::*;
mod formats;
pub use formats::*;
mod info;
pub use info::*;
mod layout;
pub use layout::*;
mod playback;
pub use playback::*;
mod rendering;
pub use rendering::*;
mod score_ops;
pub use score_ops::*;
mod theory;
pub use theory::*;

// Native unit tests can exercise successful JSON boundaries. Error paths that
// create JsValue require the wasm32 runtime and are covered by browser tests.
#[cfg(test)]
mod tests;
#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_tests;
