use super::*;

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

/// Serialize a score (JSON string) to a compressed MusicXML (`.mxl`) archive.
#[cfg(feature = "export-formats")]
#[wasm_bindgen]
pub fn serialize_mxl(score_json: &str) -> Result<Vec<u8>, JsValue> {
    let score = score_from_json(score_json)?;
    acorde_io::serialize_mxl(&score).map_err(js_err)
}

/// Serialize a score to LilyPond source and return an ExportReport JSON string.
#[cfg(feature = "export-formats")]
#[wasm_bindgen]
pub fn serialize_lilypond_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_io::serialize_lilypond_with_report(&score).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Serialize a score to Humdrum `**kern` and return an ExportReport JSON string.
#[cfg(feature = "export-formats")]
#[wasm_bindgen]
pub fn serialize_kern_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_io::serialize_kern_with_report(&score).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Parse a Capella `.capx` file (byte array) and return the score as a JSON string.
#[cfg(feature = "capella")]
#[wasm_bindgen]
pub fn parse_capx(data: &[u8]) -> Result<String, JsValue> {
    let score = acorde_io::parse_capx(data).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse a Capella `.capx` file and return an ImportReport JSON string.
#[cfg(feature = "capella")]
#[wasm_bindgen]
pub fn parse_capx_report(data: &[u8]) -> Result<String, JsValue> {
    let report = acorde_io::parse_capx_with_report(data).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Parse a NoteWorthy Composer `.nwctxt` file (byte array) and return the score as a JSON string.
#[cfg(feature = "nwc")]
#[wasm_bindgen]
pub fn parse_nwctxt(data: &[u8]) -> Result<String, JsValue> {
    let score = acorde_io::parse_nwctxt(data).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse a NoteWorthy Composer `.nwctxt` file and return an ImportReport JSON string.
#[cfg(feature = "nwc")]
#[wasm_bindgen]
pub fn parse_nwctxt_report(data: &[u8]) -> Result<String, JsValue> {
    let report = acorde_io::parse_nwctxt_with_report(data).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Parse a MuseData file (byte array) and return the score as a JSON string.
#[cfg(feature = "musedata")]
#[wasm_bindgen]
pub fn parse_musedata(data: &[u8]) -> Result<String, JsValue> {
    let score = acorde_io::parse_musedata(data).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse a MuseData file and return an ImportReport JSON string.
#[cfg(feature = "musedata")]
#[wasm_bindgen]
pub fn parse_musedata_report(data: &[u8]) -> Result<String, JsValue> {
    let report = acorde_io::parse_musedata_with_report(data).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Parse a bagpipe `.bww` tune (byte array) and return the score as a JSON string.
#[cfg(feature = "bww")]
#[wasm_bindgen]
pub fn parse_bww(data: &[u8]) -> Result<String, JsValue> {
    let score = acorde_io::parse_bww(data).map_err(js_err)?;
    score_to_json(&score)
}

/// Parse a bagpipe `.bww` tune and return an ImportReport JSON string.
#[cfg(feature = "bww")]
#[wasm_bindgen]
pub fn parse_bww_report(data: &[u8]) -> Result<String, JsValue> {
    let report = acorde_io::parse_bww_with_report(data).map_err(js_err)?;
    serde_json::to_string(&report).map_err(|e| js_err(format!("report serialization failed: {e}")))
}

/// Parse an MNX document (experimental) and return the score as a JSON string.
#[cfg(feature = "mnx")]
#[wasm_bindgen]
pub fn parse_mnx(text: &str) -> Result<String, JsValue> {
    let score = acorde_io::parse_mnx(text).map_err(js_err)?;
    score_to_json(&score)
}

/// Serialize a score to MNX (experimental) and return an ExportReport JSON string.
#[cfg(feature = "mnx")]
#[wasm_bindgen]
pub fn serialize_mnx_report(score_json: &str) -> Result<String, JsValue> {
    let score = score_from_json(score_json)?;
    let report = acorde_io::serialize_mnx_with_report(&score).map_err(js_err)?;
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
pub fn serialize_performance_midi(
    score_json: &str,
    options_json: &str,
) -> Result<Vec<u8>, JsValue> {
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
        options.playback =
            serde_json::from_value(value).map_err(|e| js_err(format!("invalid options: {e}")))?;
    }
    acorde_io::serialize_performance_midi_with_options(&score, &options).map_err(js_err)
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
