use super::*;

/// What fitting the notation to the pages reads.
pub(super) struct BodyRequest<'a> {
    pub(super) score: &'a Score,
    pub(super) layout: &'a PrintLayoutResult,
    pub(super) score_layout: &'a LayoutResult,
    pub(super) logical: &'a LayoutResult,
    pub(super) cache: &'a PrintScoreCache,
    pub(super) glyphs: &'a SvgGlyphSource,
    pub(super) measured_geometry: Option<&'a [render::MeasuredRowGeometry]>,
    pub(super) system_insets_mm: Option<&'a [f32]>,
    pub(super) row_tops_mm: &'a [f32],
    pub(super) offset_mm: f32,
    pub(super) min_system_height_mm: f32,
    pub(super) staff_gap: f32,
}

/// Draw the notation, widening staff gaps until the resolved lyrics fit between staves.
pub(super) fn fit_print_body(
    request: &BodyRequest<'_>,
    mut staff_gaps: Vec<f32>,
) -> Result<PrintBody, PrintRenderError> {
    let &BodyRequest {
        score,
        layout,
        score_layout,
        logical,
        cache,
        glyphs,
        measured_geometry,
        system_insets_mm,
        row_tops_mm,
        offset_mm,
        min_system_height_mm,
        staff_gap,
    } = request;
    let first = &layout.pages[0];
    let mut pass = 0;
    loop {
        let (top_u, system_u, bottom_u) =
            render::print_row_metrics(score, score_layout, &staff_gaps)?;
        let required_u = top_u + system_u + bottom_u;
        let minimum_mm = required_u
            * if render::measured_print_active() {
                PREFERRED_STAFF_SPACE_MM
            } else {
                MIN_STAFF_SPACE_MM
            };
        if measured_geometry.is_none() && min_system_height_mm < minimum_mm {
            return Err(PrintRenderError::SystemTooShort {
                height_mm: min_system_height_mm,
                minimum_mm,
            });
        }
        if let Some(geometry) = measured_geometry {
            for (system, row) in layout.pages.iter().flat_map(|p| &p.systems).zip(geometry) {
                let minimum_mm =
                    (row.top_u + row.system_u + row.bottom_u) * PREFERRED_STAFF_SPACE_MM;
                if system.height_mm + 0.001 < minimum_mm {
                    return Err(PrintRenderError::SystemTooShort {
                        height_mm: system.height_mm,
                        minimum_mm,
                    });
                }
            }
        }
        let space_mm = if measured_geometry.is_some() {
            PREFERRED_STAFF_SPACE_MM
        } else {
            (min_system_height_mm / required_u).min(PREFERRED_STAFF_SPACE_MM)
        };
        let space_px = space_mm * PX_PER_MM;
        // Measured print hangs the shared system margins (brace, overhang) into the
        // page margin so the staff lines span exactly the content width.
        let (side_left_u, side_right_u) = if measured_geometry.is_some() {
            render::measured_side_margins_u(score, score_layout)?
        } else {
            (0.0, 0.0)
        };
        let options = SvgRenderOptions {
            width: first.content_width_mm * PX_PER_MM + (side_left_u + side_right_u) * space_px,
            staff_size: space_px,
            measures_per_system: score_layout
                .rows
                .iter()
                .map(|row| row.measure_indices.len())
                .max()
                .unwrap_or(1)
                .max(1),
            interactive: false,
        };
        let staff_offsets = render::print_staff_offsets(score, &staff_gaps, &[]);
        let config = SvgRenderConfig::new(options)
            .with_staff_gap(staff_gap)
            .with_staff_gaps(staff_gaps.clone())
            .with_measure_text_scale(3.0)
            .with_glyph_source(glyphs.clone());
        let row_tops_px = row_tops_mm
            .iter()
            .enumerate()
            .map(|(index, top)| {
                top * PX_PER_MM
                    + measured_geometry
                        .as_ref()
                        .map_or(top_u, |rows| rows[index].top_u)
                        * space_px
            })
            .collect::<Vec<_>>();
        let mut row_width_factors = print_row_width_factors(
            score,
            logical,
            cache,
            &score_layout.rows,
            first.content_width_mm,
            space_mm,
        )?;
        let mut row_left_offsets_px = vec![-side_left_u * space_px; score_layout.rows.len()];
        if let Some(insets) = system_insets_mm {
            if insets.len() != score_layout.rows.len() {
                return Err(RenderError::InvalidOptions {
                    reason: "system inset count must match the number of systems".into(),
                }
                .into());
            }
            for ((factor, offset), inset) in row_width_factors
                .iter_mut()
                .zip(&mut row_left_offsets_px)
                .zip(insets)
            {
                *factor = factor.min((first.content_width_mm - inset) / first.content_width_mm);
                *offset = inset * PX_PER_MM - side_left_u * space_px;
            }
        }
        let row_staff_gaps = measured_geometry
            .as_ref()
            .map(|rows| rows.iter().map(|r| r.gaps_u.clone()).collect::<Vec<_>>());
        let row_lyric_baselines = measured_geometry.as_ref().map(|rows| {
            rows.iter()
                .map(|r| r.lyric_baselines_u.clone())
                .collect::<Vec<_>>()
        });
        let placement = PrintRowPlacement {
            row_tops_px: &row_tops_px,
            row_width_factors: &row_width_factors,
            row_left_offsets_px: &row_left_offsets_px,
            canvas_height_px: offset_mm * PX_PER_MM,
            row_staff_gaps_u: row_staff_gaps.as_deref(),
            row_lyric_baselines_u: row_lyric_baselines.as_deref(),
        };
        let mut needed = staff_gaps.clone();
        // Systems of an earlier attempt at this body no longer stand anywhere.
        cache.rows.borrow_mut().take_placed();
        let body = render::build_print_svg_body(
            score,
            score_layout,
            &config,
            Some(&placement),
            if measured_geometry.is_none() {
                Some(&mut needed)
            } else {
                None
            },
            measured_geometry
                .is_some()
                .then(|| cache.rows.borrow_mut())
                .as_deref_mut(),
        )?;
        if needed
            .iter()
            .zip(&staff_gaps)
            .all(|(need, gap)| need - gap <= 0.01)
        {
            return Ok(PrintBody {
                placed: cache.rows.borrow_mut().take_placed(),
                body,
                staff_offsets,
                row_tops_px,
                space_px,
            });
        }
        if pass >= 8 {
            return Err(RenderError::InvalidOptions {
                reason: "resolved lyrics do not fit between adjacent staves".into(),
            }
            .into());
        }
        staff_gaps = needed;
        pass += 1;
    }
}
