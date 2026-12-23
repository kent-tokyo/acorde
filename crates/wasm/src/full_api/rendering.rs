use super::*;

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
        acorde_render_svg::render_svg_with_layout_config(&score, &layout, &config).map_err(js_err)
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
        acorde_render_svg::render_svg_with_layout_config(&score, &subset, &config).map_err(js_err)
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
        acorde_render_svg::render_svg_metadata_with_config(&score, &layout, &config)
            .map_err(js_err)?
    } else {
        acorde_render_svg::render_svg_metadata(&score, &layout, &options).map_err(js_err)?
    };
    serde_json::to_string(&metadata)
        .map_err(|e| js_err(format!("metadata serialization failed: {e}")))
}
