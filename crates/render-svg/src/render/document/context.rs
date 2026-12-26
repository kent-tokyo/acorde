use super::*;

/// Check the dimensions and the music font before any scope that uses them is opened.
pub(super) fn validate_options(config: &SvgRenderConfig) -> Result<(), RenderError> {
    let options: &SvgRenderOptions = config;
    let space = options.staff_size;
    if !options.width.is_finite() || options.width <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "width must be finite and positive".into(),
        });
    }
    if !space.is_finite() || space <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "staff_size must be finite and positive".into(),
        });
    }
    if !config.staff_gap().is_finite() || config.staff_gap() <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "staff_gap must be finite and positive".into(),
        });
    }
    if !config.measure_text_scale().is_finite() || config.measure_text_scale() <= 0.0 {
        return Err(RenderError::InvalidOptions {
            reason: "measure_text_scale must be finite and positive".into(),
        });
    }
    let music_font = config.glyph_source().smufl_family();
    if music_font.is_some_and(|family| {
        family.trim().is_empty()
            || family.len() > 256
            || family
                .chars()
                .any(|c| !crate::is_valid_xml_char(c) || c.is_control())
    }) {
        return Err(RenderError::InvalidOptions {
            reason: "SMuFL font family must be non-empty printable text of at most 256 bytes"
                .into(),
        });
    }
    Ok(())
}

/// What every system of one rendering shares: the score, its layout and the dimensions
/// derived from both once, before any system is drawn.
pub(super) struct RenderContext<'a> {
    pub(super) score: &'a Score,
    pub(super) layout: &'a LayoutResult,
    pub(super) config: &'a SvgRenderConfig,
    pub(super) options: &'a SvgRenderOptions,
    pub(super) print_placement: Option<&'a PrintRowPlacement<'a>>,
    pub(super) space: f32,
    pub(super) staff_refs: Vec<(usize, usize)>,
    pub(super) mandatory: HashMap<AccKey, i8>,
    pub(super) courtesy: HashMap<AccKey, i8>,
    pub(super) measured_row_start_left_u: Option<MeasuredRowMargins>,
    pub(super) left_margin_u: f32,
    pub(super) staff_gaps: Option<&'a [f32]>,
    pub(super) staff_gap: f32,
    pub(super) staff_heights_u: Vec<f32>,
    pub(super) content_width: f32,
    pub(super) total_height: f32,
    pub(super) row_tops: Vec<f32>,
    pub(super) upper_lyric_offsets: Vec<f32>,
    pub(super) ottava_shifts: HashMap<NoteKey, i32>,
}

impl<'a> RenderContext<'a> {
    /// Check the score against its layout and settle the measurements that do not depend on a system.
    pub(super) fn new(
        score: &'a Score,
        layout: &'a LayoutResult,
        config: &'a SvgRenderConfig,
        print_placement: Option<&'a PrintRowPlacement<'a>>,
    ) -> Result<Self, RenderError> {
        let options: &'a SvgRenderOptions = config;
        let space = options.staff_size;
        if options.measures_per_system == 0 {
            return Err(RenderError::InvalidOptions {
                reason: "measures_per_system must be positive".into(),
            });
        }
        let staff_refs = collect_staff_refs(score);
        if staff_refs.is_empty() {
            return Err(RenderError::EmptyScore);
        }
        validate_inputs(score, layout, &staff_refs)?;
        // Fail fast on any staff whose base clef this renderer cannot position.
        for &(pi, si) in &staff_refs {
            geometry::clef_bottom_line(&score.parts[pi].staves[si].clef)?;
        }

        let mandatory: HashMap<AccKey, i8> = layout
            .accidentals
            .iter()
            .map(|a| {
                (
                    (
                        a.part,
                        a.staff,
                        a.measure,
                        a.voice,
                        a.note_index,
                        a.pitch_index,
                    ),
                    a.alter,
                )
            })
            .collect();
        let courtesy: HashMap<AccKey, i8> = layout
            .courtesy_accidentals
            .iter()
            .map(|a| {
                (
                    (
                        a.part,
                        a.staff,
                        a.measure,
                        a.voice,
                        a.note_index,
                        a.pitch_index,
                    ),
                    a.alter,
                )
            })
            .collect();
        let (top_margin_u, bottom_margin_u) = content_margins(score, layout, &staff_refs);
        let row_edges = RowEdges::from_layout(layout);
        // Measured print reserves only the shared margin on every system; a measure
        // that needs more room when it starts a system indents only that system, so
        // one offset direction no longer narrows the whole score.
        let measured_row_start_left_u = measured_print_active()
            .then(|| measured_row_start_margins_u(score, &staff_refs, &mandatory, &courtesy));
        let (left_margin_u, right_margin_u) = match &measured_row_start_left_u {
            Some(margins) => (margins.left_u, margins.right_u),
            None => content_horizontal_margins(
                score,
                &staff_refs,
                &mandatory,
                &courtesy,
                Some(&row_edges),
            ),
        };

        let staff_gaps = config.staff_gaps();
        if let Some(gaps) = staff_gaps
            && (gaps.len() != staff_refs.len().saturating_sub(1)
                || gaps.iter().any(|gap| !gap.is_finite() || *gap <= 0.0))
        {
            return Err(RenderError::InvalidOptions {
                reason: "staff_gaps must contain one positive finite value per staff pair".into(),
            });
        }
        let staff_gap = if staff_gaps.is_some() {
            config.staff_gap()
        } else {
            required_hairpin_staff_gap(score, layout, config.staff_gap())
        };
        let staff_heights_u: Vec<f32> = staff_refs
            .iter()
            .map(|&(part, staff)| staff_height_u(score, part, staff))
            .collect();
        let system_height_u: f32 = staff_heights_u.iter().sum::<f32>()
            + staff_gaps.map_or(
                staff_refs.len().saturating_sub(1) as f32 * staff_gap,
                |gaps| gaps.iter().sum::<f32>(),
            );

        // On screen each further lyric verse takes its own line between systems. Print
        // places its systems from the measured extents instead.
        let system_gap_u = if measured_print_active() {
            SYSTEM_GAP_U
        } else {
            SYSTEM_GAP_U + f32::from(last_lyric_verse(score) - 1) * lyric_verse_spacing_u()
        };
        let content_width = options.width - (left_margin_u + right_margin_u) * space;
        if !content_width.is_finite() || content_width <= 0.0 {
            return Err(RenderError::InvalidOptions {
                reason: "content-aware margins leave no usable SVG width".into(),
            });
        }
        let calculated_height = top_margin_u * space
            + layout.rows.len().max(1) as f32 * system_height_u * space
            + layout.rows.len().saturating_sub(1) as f32 * system_gap_u * space
            + bottom_margin_u * space;
        let total_height = if let Some(placement) = print_placement {
            if placement.row_tops_px.len() != layout.rows.len()
                || placement.row_width_factors.len() != layout.rows.len()
                || placement.row_left_offsets_px.len() != layout.rows.len()
                || placement
                    .row_left_offsets_px
                    .iter()
                    // Measured print may hang the shared side margin into the page margin.
                    .any(|x| !x.is_finite() || *x < -left_margin_u * space - 1e-3)
                || placement.row_staff_gaps_u.is_some_and(|rows| {
                    rows.len() != layout.rows.len()
                        || rows.iter().any(|gaps| {
                            gaps.len() != staff_refs.len().saturating_sub(1)
                                || gaps.iter().any(|gap| {
                                    !gap.is_finite()
                                        || *gap < 0.0
                                        || (*gap == 0.0 && !condense_empty_staves())
                                })
                        })
                })
                || placement.row_lyric_baselines_u.is_some_and(|rows| {
                    rows.len() != layout.rows.len()
                        || rows.iter().any(|baselines| {
                            baselines.len() != staff_refs.len()
                                || baselines.iter().any(|value| !value.is_finite())
                        })
                })
                || !placement.canvas_height_px.is_finite()
                || placement.canvas_height_px <= 0.0
                || placement
                    .row_tops_px
                    .iter()
                    .any(|top| !top.is_finite() || *top < 0.0)
                || placement
                    .row_width_factors
                    .iter()
                    .any(|factor| !factor.is_finite() || *factor <= 0.0 || *factor > 1.0)
            {
                return Err(RenderError::InvalidOptions {
                    reason: "print row positions and canvas height must be finite and valid".into(),
                });
            }
            placement.canvas_height_px
        } else {
            calculated_height
        };

        let row_tops: Vec<f32> = (0..layout.rows.len())
            .map(|row_idx| {
                print_placement.map_or(
                    {
                        top_margin_u * space
                            + row_idx as f32 * (system_height_u + system_gap_u) * space
                    },
                    |placement| placement.row_tops_px[row_idx],
                )
            })
            .collect();
        let upper_lyric_offsets: Vec<f32> = staff_refs
            .iter()
            .map(|&(part, staff)| staff_upper_lyric_baseline_u(&score.parts[part], staff))
            .collect();
        let ottava_shifts = ottava_display_shifts(score);

        Ok(Self {
            score,
            layout,
            config,
            options,
            print_placement,
            space,
            staff_refs,
            mandatory,
            courtesy,
            measured_row_start_left_u,
            left_margin_u,
            staff_gaps,
            staff_gap,
            staff_heights_u,
            content_width,
            total_height,
            row_tops,
            upper_lyric_offsets,
            ottava_shifts,
        })
    }
}

/// What the systems drawn so far have produced, needed by the spans and connections that
/// are drawn once every system is in place.
pub(super) struct RenderState<'a> {
    pub(super) body: String,
    pub(super) note_points: NotePoints,
    pub(super) beam_tip_points: NoteTipMap,
    pub(super) staff_bottoms: HashMap<(usize, usize, usize), f32>,
    /// A staff's lyric baseline is a whole-staff measurement, computed once rather than
    /// once per system; per-system recomputation made rendering quadratic in measures.
    pub(super) staff_lyric_baselines: HashMap<(usize, usize), f32>,
    pub(super) measure_lefts: HashMap<(usize, usize), f32>,
    pub(super) resolved_annotation_obstacles: Vec<acorde_layout::GlyphPlacement>,
    pub(super) row_extents: Vec<(f32, f32)>,
    pub(super) row_edges: Vec<(f32, f32)>,
    pub(super) lyric_baselines: HashMap<(usize, usize, usize), f32>,
    pub(super) upper_lyric_baselines: HashMap<(usize, usize, usize), f32>,
    pub(super) lyric_space_after: Option<&'a mut [f32]>,
}

impl<'a> RenderState<'a> {
    pub(super) fn new(rows: usize, lyric_space_after: Option<&'a mut [f32]>) -> Self {
        Self {
            body: String::new(),
            note_points: NotePoints::default(),
            beam_tip_points: NoteTipMap::default(),
            staff_bottoms: HashMap::new(),
            staff_lyric_baselines: HashMap::new(),
            measure_lefts: HashMap::new(),
            resolved_annotation_obstacles: Vec::new(),
            row_extents: vec![(0.0, 0.0); rows],
            row_edges: vec![(0.0, 0.0); rows],
            lyric_baselines: HashMap::new(),
            upper_lyric_baselines: HashMap::new(),
            lyric_space_after,
        }
    }
}

/// The highest lyric verse number in `score`, at least 1.
fn last_lyric_verse(score: &Score) -> u8 {
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .flat_map(|staff| &staff.measures)
        .flat_map(|measure| measure.voices.iter().flatten())
        .flat_map(|note| note.additional_lyrics.iter().map(|entry| entry.verse))
        .fold(1, u8::max)
}
