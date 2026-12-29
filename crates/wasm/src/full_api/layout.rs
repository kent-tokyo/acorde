use super::*;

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
pub fn plan_part_page_turns(
    score_json: &str,
    config_json: &str,
    bpm: u16,
    minimum_ms: u32,
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config = parse_json(config_json, "print config", MAX_OPTIONS_JSON_BYTES)?;
    let result =
        acorde_layout::plan_part_page_turns(&score, &config, bpm, minimum_ms).map_err(js_err)?;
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
    let result =
        acorde_render_svg::engrave_print_pages(&score, &config, font_bytes).map_err(js_err)?;
    serde_json::to_string(&result)
        .map_err(|error| js_err(format!("measured print serialization failed: {error}")))
}

/// A faster [`engrave_print_pages`] for an editing view: the score is engraved once, without
/// the search for better system and page breaks, so breaks can differ from the full
/// engraving. The JSON has the same fields.
#[cfg(feature = "measured-print")]
#[wasm_bindgen]
pub fn engrave_print_preview_pages(
    score_json: &str,
    config_json: &str,
    font_bytes: &[u8],
) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let config: acorde_layout::PrintConfig =
        parse_json(config_json, "print config", MAX_OPTIONS_JSON_BYTES)?;
    let result = acorde_render_svg::engrave_print_preview_pages(&score, &config, font_bytes, &[])
        .map_err(js_err)?;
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
