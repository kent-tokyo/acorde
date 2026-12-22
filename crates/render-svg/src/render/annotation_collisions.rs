use super::*;

pub(super) fn validate_annotation_collision_metrics(
    id: &str,
    metrics: &SvgAnnotationMetrics,
) -> Result<(), RenderAnnotationError> {
    if !metrics.left_px.is_finite()
        || !metrics.top_px.is_finite()
        || !metrics.width_px.is_finite()
        || !metrics.height_px.is_finite()
        || metrics.width_px < 0.0
        || metrics.height_px < 0.0
    {
        return Err(RenderAnnotationError::InvalidCollisionMetrics { id: id.into() });
    }
    Ok(())
}

pub(super) fn resolve_annotation_collisions(
    annotations: &mut [(
        SvgAnnotation,
        Option<(SvgAnnotationMetrics, SvgAnnotationCollisionPolicy)>,
    )],
) -> Result<(), RenderAnnotationError> {
    let selected = annotations
        .iter()
        .enumerate()
        .filter_map(|(index, (annotation, collision))| {
            collision.map(|(metrics, policy)| {
                (
                    index,
                    annotation.id.clone(),
                    annotation.x,
                    annotation.y,
                    metrics,
                    policy,
                )
            })
        })
        .collect::<Vec<_>>();
    if selected.len() < 2 {
        return Ok(());
    }
    let mut placements = selected
        .iter()
        .map(|(_, id, x, y, metrics, policy)| {
            let mut value = acorde_layout::GlyphPlacement::default();
            value.resource_key = id.clone();
            value.metrics = {
                let mut value = acorde_layout::GlyphMetrics::default();
                value.advance_mm = 0.0;
                value.left_mm = metrics.left_px;
                value.top_mm = metrics.top_px;
                value.width_mm = metrics.width_px;
                value.height_mm = metrics.height_px;
                value
            };
            value.x_mm = *x;
            value.y_mm = *y;
            value.priority = policy.priority;
            value
        })
        .collect::<Vec<_>>();
    let classes = selected
        .iter()
        .map(|(_, _, _, _, _, policy)| policy.class)
        .collect::<Vec<_>>();
    let directions = selected
        .iter()
        .map(|(_, _, _, _, _, policy)| policy.direction)
        .collect::<Vec<_>>();
    acorde_layout::resolve_glyph_collisions_constrained(
        &mut placements,
        &classes,
        &directions,
        SVG_ANNOTATION_COLLISION_GAP_PX,
    )
    .map_err(|_| RenderAnnotationError::CollisionResolution {
        id: selected[0].1.clone(),
    })?;
    for ((index, id, _, _, _, _), placement) in selected.into_iter().zip(placements) {
        annotations[index].0.x = placement.x_mm;
        annotations[index].0.y = placement.y_mm;
        debug_assert_eq!(annotations[index].0.id, id);
    }
    Ok(())
}
