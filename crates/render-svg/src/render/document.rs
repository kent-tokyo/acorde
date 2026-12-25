use super::*;

mod column;
use column::*;
mod context;
use context::*;
mod row;
use row::*;
mod row_cache;
pub(crate) use row_cache::RowCache;
mod row_plan;
use row_plan::*;

pub(crate) fn build_svg(
    score: &Score,
    layout: &LayoutResult,
    options: &SvgRenderOptions,
) -> Result<String, RenderError> {
    build_svg_with_config(score, layout, &SvgRenderConfig::new(options.clone()))
}

pub(crate) fn build_svg_with_config(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
) -> Result<String, RenderError> {
    build_svg_with_metadata_config(score, layout, config).map(|(svg, _)| svg)
}

pub(crate) fn build_svg_with_metadata(
    score: &Score,
    layout: &LayoutResult,
    options: &SvgRenderOptions,
) -> Result<(String, RenderMetadata), RenderError> {
    build_svg_with_metadata_config(score, layout, &SvgRenderConfig::new(options.clone()))
}

pub(crate) fn build_svg_with_metadata_config(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
) -> Result<(String, RenderMetadata), RenderError> {
    build_svg_with_metadata_placement(score, layout, config, None, None)
}

pub(crate) fn build_svg_with_metadata_placement(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
    print_placement: Option<&PrintRowPlacement<'_>>,
    lyric_space_after: Option<&mut [f32]>,
) -> Result<(String, RenderMetadata), RenderError> {
    let (svg, metadata) = build_svg_inner(
        score,
        layout,
        config,
        print_placement,
        lyric_space_after,
        true,
        None,
    )?;
    Ok((svg, metadata.ok_or(RenderError::EmptyScore)?))
}

/// The notation of `score` as the inside of the score group, without the enclosing
/// `<svg>` and `<g class="acorde-score">` elements and without the render metadata,
/// which print pages, cut from this body, do not use.
pub(crate) fn build_print_svg_body(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
    print_placement: Option<&PrintRowPlacement<'_>>,
    lyric_space_after: Option<&mut [f32]>,
    row_cache: Option<&mut RowCache>,
) -> Result<String, RenderError> {
    Ok(build_svg_inner(
        score,
        layout,
        config,
        print_placement,
        lyric_space_after,
        false,
        row_cache,
    )?
    .0)
}

/// With `document`, the whole SVG document and its render metadata; otherwise only the
/// body of the score group.
pub(super) fn build_svg_inner(
    score: &Score,
    layout: &LayoutResult,
    config: &SvgRenderConfig,
    print_placement: Option<&PrintRowPlacement<'_>>,
    lyric_space_after: Option<&mut [f32]>,
    document: bool,
    mut row_cache: Option<&mut RowCache>,
) -> Result<(String, Option<RenderMetadata>), RenderError> {
    let options: &SvgRenderOptions = config;
    // Spans authored only as typed spanners are drawn from their endpoint notes' flags.
    let materialized = score.with_legacy_spanner_flags();
    let score: &Score = &materialized;
    validate_options(config)?;
    let _music_font = smufl::scope(config.glyph_source().smufl_family());
    let _beat_grids = PartBeatGridScope::new();
    let _staff_facts = super::staff_facts::StaffFactsScope::new(score);
    let _column_plans = super::columns::ColumnPlansScope::new();
    let _slur_sides = crate::spans::SlurSidesScope::new(layout);
    let ctx = RenderContext::new(score, layout, config, print_placement)?;

    let mut state = RenderState::new(layout.rows.len(), lyric_space_after);
    let mut volta = OpenVolta::default();
    for (row_idx, row) in layout.rows.iter().enumerate() {
        if row.measure_indices.is_empty() {
            continue;
        }
        let plan = plan_row(&ctx, row_idx, row)?;
        state.row_edges[row_idx] = (
            plan.left_margin_u * ctx.space,
            plan.left_margin_u * ctx.space + plan.row_content_width,
        );
        record_row_baselines(&ctx, &plan, &mut state);
        volta = match row_cache.as_deref_mut() {
            // Lyric space is reported by drawing, so it is never taken from the cache.
            Some(cache) if state.lyric_space_after.is_none() => {
                cache.render_row(&ctx, &plan, &mut state, volta)?
            }
            _ => render_row(&ctx, &plan, &mut state, volta)?,
        };
    }
    render_connections(&ctx, &mut state);

    let body = state.body;
    if !document {
        return Ok((body, None));
    }
    let svg = format_svg(score, layout, &body, options.width, ctx.total_height);
    let metadata = build_render_metadata(
        score,
        &ctx.staff_refs,
        state.note_points.into_map(),
        ctx.space,
        options.width,
        ctx.total_height,
    );
    Ok((svg, Some(metadata)))
}

/// Everything that joins systems or measures, drawn once all of them are placed.
#[cfg_attr(not(feature = "font-metrics"), allow(unused_variables))]
fn render_connections(ctx: &RenderContext<'_>, state: &mut RenderState<'_>) {
    let RenderContext {
        score,
        layout,
        options,
        print_placement,
        space,
        ref row_tops,
        ..
    } = *ctx;
    let RenderState {
        body,
        note_points,
        beam_tip_points,
        staff_bottoms,
        measure_lefts,
        resolved_annotation_obstacles,
        row_extents,
        row_edges,
        lyric_baselines,
        upper_lyric_baselines,
        ..
    } = state;
    if measured_print_active() {
        render_grouped_arpeggios(body, score, note_points, space);
    }
    #[cfg(feature = "font-metrics")]
    if measured_print_active() {
        crate::lyric_connections::render(
            body,
            score,
            note_points,
            resolved_annotation_obstacles,
            row_extents,
            lyric_baselines,
            upper_lyric_baselines,
            space,
        );
    }
    if !measured_print_active() {
        render_cross_measure_lyric_hyphens(
            body,
            score,
            note_points,
            resolved_annotation_obstacles,
            space,
        );
        render_lyric_extenders(
            body,
            score,
            note_points,
            resolved_annotation_obstacles,
            space,
            if print_placement.is_some() {
                PRINT_LYRIC_CHAR_WIDTH_U
            } else {
                LYRIC_CHAR_WIDTH_U
            },
        );
    }
    render_cross_measure_tab_technique_connections(
        body,
        score,
        note_points,
        row_edges,
        space,
        resolved_annotation_obstacles,
    );
    render_all_spans(
        body,
        score,
        layout,
        note_points,
        beam_tip_points,
        row_tops,
        staff_bottoms,
        measure_lefts,
        row_edges,
        space,
        options.interactive,
        resolved_annotation_obstacles,
    );
}
