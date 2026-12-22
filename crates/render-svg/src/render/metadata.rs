use super::*;

pub(super) fn format_svg(
    score: &Score,
    layout: &LayoutResult,
    body: &str,
    width: f32,
    height: f32,
) -> String {
    let title = escape_xml(&score.metadata.title);
    let description = escape_xml(&format!(
        "{} parts, {} systems",
        score.parts.len(),
        layout.rows.len().max(1)
    ));
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" role="img"><title>{title}</title><desc>{description}</desc><g class="acorde-score">{body}</g></svg>"#,
        w = f(width),
        h = f(height),
        title = title,
        description = description,
    )
}

pub(super) fn build_render_metadata(
    score: &Score,
    staff_refs: &[(usize, usize)],
    note_points: NotePointMap,
    space: f32,
    width: f32,
    total_height: f32,
) -> RenderMetadata {
    let mut address_bounds: Vec<AddressBounds> = note_points
        .into_iter()
        .map(
            |((part, staff, measure, voice, note), (x, y, _, _))| AddressBounds {
                part,
                staff,
                measure,
                voice,
                note,
                x: x - 0.6 * space,
                y: y - 0.6 * space,
                width: 1.2 * space,
                height: 1.2 * space,
            },
        )
        .collect();
    address_bounds.sort_by_key(|b| (b.part, b.staff, b.measure, b.voice, b.note));
    let measure_count = staff_refs
        .iter()
        .map(|&(part, staff)| score.parts[part].staves[staff].measures.len())
        .max()
        .unwrap_or(0);
    let note_count = address_bounds.len();
    let score_texts = collect_score_texts(score);
    let text_annotations = collect_text_annotations(score);
    let tablature_positions = collect_tablature_positions(score);
    let tablature_staves = collect_tablature_staves(score, staff_refs);
    let tablature_changes = collect_tablature_changes(score, staff_refs);
    let harmony_ranges = collect_harmony_ranges(score);
    let tablature_technique_connections = collect_tablature_technique_connections(score);
    let note_semantics = collect_note_semantics(score);
    let object_style_overrides = score.object_style_overrides.clone();
    let harp_pedal_diagrams = collect_harp_pedal_diagrams(score);
    let staff_presentations = score
        .parts
        .iter()
        .enumerate()
        .flat_map(|(part, value)| {
            value.staves.iter().enumerate().map(move |(staff, value)| {
                crate::StaffPresentationMetadata {
                    part,
                    staff,
                    presentation: value.presentation.clone(),
                }
            })
        })
        .collect();
    let section_breaks = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map(|staff| {
            staff
                .measures
                .iter()
                .enumerate()
                .filter_map(|(measure, value)| value.section_break.then_some(measure))
                .collect()
        })
        .unwrap_or_default();
    let accessible_text = format!(
        "{}; {} parts, {} staves, {} measures, {} note events",
        score.metadata.title,
        score.parts.len(),
        staff_refs.len(),
        measure_count,
        note_count
    );
    RenderMetadata {
        contract_version: SVG_CONTRACT_VERSION,
        width,
        height: total_height,
        part_count: score.parts.len(),
        staff_count: staff_refs.len(),
        measure_count,
        note_count,
        view: None,
        accessible_text,
        address_bounds,
        score_texts,
        text_annotations,
        tablature_positions,
        tablature_staves,
        tablature_changes,
        harmony_ranges,
        tablature_technique_connections,
        note_semantics,
        object_style_overrides,
        harp_pedal_diagrams,
        section_breaks,
        staff_presentations,
    }
}
