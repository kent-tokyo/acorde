use super::*;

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
