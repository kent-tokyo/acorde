use super::*;

pub(super) fn page_publication(
    score: &Score,
    measure_score: &Score,
    config: &PrintConfig,
    systems: &[SystemLayout],
    is_title_page: bool,
    page_number: Option<usize>,
) -> PagePublication {
    let metadata = &score.metadata;
    let part_labels = if config.publication.show_part_names {
        let parts = match config.part_layout {
            PartLayoutPolicy::FullScore => score.parts.iter().enumerate().collect::<Vec<_>>(),
            PartLayoutPolicy::ExtractedPart { part_index } => score
                .parts
                .get(part_index)
                .into_iter()
                .enumerate()
                .map(|(index, part)| (part_index + index, part))
                .collect(),
        };
        parts
            .into_iter()
            .filter(|(_, part)| {
                (!part.name_hidden && !part.name.is_empty())
                    || (!part.short_name_hidden && !part.short_name.is_empty())
            })
            .map(|(part_index, part)| PartLabel {
                part_index,
                name: part.name.clone(),
                short_name: part.short_name.clone(),
                name_hidden: part.name_hidden,
                short_name_hidden: part.short_name_hidden,
            })
            .collect()
    } else {
        Vec::new()
    };
    let part_groups = if matches!(config.part_layout, PartLayoutPolicy::FullScore) {
        score
            .part_groups
            .iter()
            .map(|group| PartGroupMark {
                first_part: group.first_part,
                last_part: group.last_part,
                symbol: group.symbol.clone(),
                barlines_connect: group.barlines_connect,
            })
            .collect()
    } else {
        Vec::new()
    };
    let measure_numbers = if config.publication.show_measure_numbers {
        let staff = measure_score
            .parts
            .first()
            .and_then(|part| part.staves.first());
        systems
            .iter()
            .flat_map(|system| system.measure_indices.iter().copied())
            .filter_map(|index| staff.and_then(|staff| staff.measures.get(index)))
            .map(|measure| measure.number)
            .collect()
    } else {
        Vec::new()
    };
    let (paper_width, paper_height) = config.paper_size.dimensions_mm();
    let (page_width, page_height) = if matches!(config.orientation, PageOrientation::Landscape) {
        (paper_height, paper_width)
    } else {
        (paper_width, paper_height)
    };
    let mut text_blocks = Vec::new();
    let header_text = if config.publication.header_template.is_configured() {
        config.publication.header_template.resolve(page_number)
    } else {
        config
            .publication
            .header_text
            .as_ref()
            .or(config.publication.running_title.as_ref())
    };
    if !is_title_page && let Some(text) = header_text {
        text_blocks.push(PublicationTextBlock {
            role: PublicationTextRole::Header,
            text: text.clone(),
            x_mm: config.margin_left_mm + config.safe_left_mm,
            y_mm: config.margin_top_mm,
            width_mm: page_width
                - config.margin_left_mm
                - config.margin_right_mm
                - config.safe_left_mm
                - config.safe_right_mm,
            height_mm: config.publication.line_height_mm,
            alignment: config.publication.header_alignment,
        });
    }
    let footer_text = if config.publication.footer_template.is_configured() {
        config.publication.footer_template.resolve(page_number)
    } else {
        config.publication.footer_text.as_ref()
    };
    if let Some(text) = footer_text {
        text_blocks.push(PublicationTextBlock {
            role: PublicationTextRole::Footer,
            text: text.clone(),
            x_mm: config.margin_left_mm + config.safe_left_mm,
            y_mm: page_height - config.margin_bottom_mm,
            width_mm: page_width
                - config.margin_left_mm
                - config.margin_right_mm
                - config.safe_left_mm
                - config.safe_right_mm,
            height_mm: config.publication.line_height_mm,
            alignment: config.publication.footer_alignment,
        });
    }
    if config.publication.page_number_in_footer
        && let Some(page_number) = page_number
    {
        let (paper_width, paper_height) = config.paper_size.dimensions_mm();
        let (page_width, page_height) = if matches!(config.orientation, PageOrientation::Landscape)
        {
            (paper_height, paper_width)
        } else {
            (paper_width, paper_height)
        };
        text_blocks.push(PublicationTextBlock {
            role: PublicationTextRole::Footer,
            text: page_number.to_string(),
            x_mm: config.margin_left_mm + config.safe_left_mm,
            y_mm: page_height - config.margin_bottom_mm,
            width_mm: page_width
                - config.margin_left_mm
                - config.margin_right_mm
                - config.safe_left_mm
                - config.safe_right_mm,
            height_mm: config.publication.line_height_mm,
            alignment: config.publication.footer_alignment,
        });
    }
    if is_title_page {
        let content_height = page_height
            - config.margin_top_mm
            - config.margin_bottom_mm
            - config.safe_top_mm
            - config.safe_bottom_mm;
        let title_x = config.margin_left_mm + config.safe_left_mm;
        let title_width = page_width
            - config.margin_left_mm
            - config.margin_right_mm
            - config.safe_left_mm
            - config.safe_right_mm;
        let title_y = config.margin_top_mm + config.safe_top_mm + content_height * 0.30;
        if !metadata.display_title().trim().is_empty() {
            text_blocks.push(PublicationTextBlock {
                role: PublicationTextRole::Title,
                text: metadata.display_title().to_owned(),
                x_mm: title_x,
                y_mm: title_y,
                width_mm: title_width,
                height_mm: config.publication.line_height_mm,
                alignment: config.publication.title_alignment,
            });
        }
        if !metadata.display_subtitle().trim().is_empty() {
            text_blocks.push(PublicationTextBlock {
                role: PublicationTextRole::Subtitle,
                text: metadata.display_subtitle().to_owned(),
                x_mm: title_x,
                y_mm: title_y
                    + config.publication.line_height_mm
                        * (2.5 + metadata.display_title().lines().count().saturating_sub(1) as f32),
                width_mm: title_width,
                height_mm: config.publication.line_height_mm,
                alignment: config.publication.title_alignment,
            });
        }
        let credit = match (metadata.composer.trim(), metadata.lyricist.trim()) {
            (composer, lyricist) if !composer.is_empty() && !lyricist.is_empty() => {
                format!("{composer} / {lyricist}")
            }
            (composer, _lyricist) if !composer.is_empty() => composer.to_string(),
            (_, lyricist) => lyricist.to_string(),
        };
        if !credit.is_empty() {
            text_blocks.push(PublicationTextBlock {
                role: PublicationTextRole::Credit,
                text: credit,
                x_mm: title_x,
                y_mm: title_y
                    + config.publication.line_height_mm
                        * (5.0
                            + metadata.display_title().lines().count().saturating_sub(1) as f32
                            + metadata
                                .display_subtitle()
                                .lines()
                                .count()
                                .saturating_sub(1) as f32),
                width_mm: title_width,
                height_mm: config.publication.line_height_mm,
                alignment: config.publication.title_alignment,
            });
        }
        if !metadata.copyright.trim().is_empty() {
            text_blocks.push(PublicationTextBlock {
                role: PublicationTextRole::Copyright,
                text: metadata.copyright.clone(),
                x_mm: title_x,
                y_mm: page_height - config.margin_bottom_mm,
                width_mm: title_width,
                height_mm: config.publication.line_height_mm,
                alignment: config.publication.title_alignment,
            });
        }
    }
    let image_resources = config
        .publication
        .image_resources
        .iter()
        .filter(|image| {
            matches!(
                (is_title_page, image.placement),
                (
                    true,
                    PublicationImagePlacement::TitlePage | PublicationImagePlacement::EveryPage
                ) | (
                    false,
                    PublicationImagePlacement::MusicPages | PublicationImagePlacement::EveryPage
                )
            )
        })
        .cloned()
        .collect();
    let sections = if is_title_page {
        Vec::new()
    } else {
        config
            .publication
            .sections
            .iter()
            .filter(|section| {
                systems
                    .iter()
                    .any(|system| system.measure_indices.contains(&section.first_measure))
            })
            .cloned()
            .collect()
    };
    let spacers = if is_title_page {
        Vec::new()
    } else {
        config
            .publication
            .spacers
            .iter()
            .filter(|spacer| {
                systems
                    .iter()
                    .any(|system| system.measure_indices.contains(&spacer.before_measure))
            })
            .cloned()
            .collect()
    };
    let frames = config
        .publication
        .frames
        .iter()
        .filter(|frame| {
            matches!(
                (is_title_page, frame.placement),
                (
                    true,
                    PublicationFramePlacement::TitlePage | PublicationFramePlacement::EveryPage
                ) | (
                    false,
                    PublicationFramePlacement::MusicPages | PublicationFramePlacement::EveryPage
                )
            )
        })
        .cloned()
        .collect();
    PagePublication {
        is_title_page,
        title: metadata.display_title().to_owned(),
        movement_title: metadata.display_subtitle().to_owned(),
        composer: metadata.composer.clone(),
        lyricist: metadata.lyricist.clone(),
        dedication: metadata.print_dedication.clone(),
        copyright: metadata.copyright.clone(),
        running_title: config.publication.running_title.clone(),
        score_texts: score.texts.clone(),
        part_labels,
        part_groups,
        measure_numbers,
        text_blocks,
        image_resources,
        sections,
        spacers,
        frames,
    }
}

/// Spread a page's systems over its usable height so the space below the last system is not
/// left empty. Each system's pitch grows to at most 1.6 times its reserved height, which also
/// lets the renderer use a larger staff space. Spacers and fixed-height policies keep their
/// authored positions.
pub(super) fn justify_page_systems(
    mut systems: Vec<SystemLayout>,
    config: &PrintConfig,
    content_height_mm: f32,
) -> Vec<SystemLayout> {
    const MAX_STRETCH: f32 = 1.6;
    if !matches!(config.system_height_policy, SystemHeightPolicy::StaffAware)
        || config.system_spacing == SystemSpacing::Packed
        || !config.publication.spacers.is_empty()
    {
        return systems;
    }
    let Some(first) = systems.first() else {
        return systems;
    };
    let (first_top, height) = (first.top_mm, first.height_mm);
    let bottom = config.margin_top_mm + config.safe_top_mm + content_height_mm;
    let pitch = ((bottom - first_top) / systems.len() as f32).min(MAX_STRETCH * height);
    if !pitch.is_finite() || pitch <= height {
        return systems;
    }
    // Use the previous stored bottom as the next top. Independent multiplication
    // and addition can round to opposite sides of the same physical boundary.
    let mut top = first_top;
    for system in &mut systems {
        system.top_mm = top;
        system.height_mm = pitch.min(bottom - top);
        top = system.top_mm + system.height_mm;
    }
    systems
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_page_layout(
    score: &Score,
    layout_score: &Score,
    config: &PrintConfig,
    systems: Vec<SystemLayout>,
    page_index: usize,
    page_number: Option<usize>,
    width_mm: f32,
    height_mm: f32,
    content_width_mm: f32,
    content_height_mm: f32,
    break_reason: BreakReason,
    is_title_page: bool,
) -> PageLayout {
    let systems = justify_page_systems(systems, config, content_height_mm);
    let publication = page_publication(
        score,
        layout_score,
        config,
        &systems,
        is_title_page,
        page_number,
    );
    let span_segments = if is_title_page {
        Vec::new()
    } else {
        page_span_segments(&systems)
    };
    let measure_marks = if is_title_page {
        Vec::new()
    } else {
        page_measure_marks(&systems)
    };
    PageLayout {
        address: PageAddress { page_index },
        page_index,
        page_number,
        color_policy: config.color_policy,
        crop_mark_policy: config.crop_mark_policy,
        glyph_resources: config.glyph_resources.clone(),
        publication,
        width_mm,
        height_mm,
        content_left_mm: config.margin_left_mm + config.safe_left_mm,
        content_width_mm,
        content_height_mm,
        bleed_top_mm: config.bleed_top_mm,
        bleed_right_mm: config.bleed_right_mm,
        bleed_bottom_mm: config.bleed_bottom_mm,
        bleed_left_mm: config.bleed_left_mm,
        span_segments,
        measure_marks,
        systems,
        break_reason,
    }
}

/// The score a print layout is computed from: the score itself, or a copy holding only
/// the extracted part.
pub(super) fn score_for_part_layout(
    score: &Score,
    policy: PartLayoutPolicy,
) -> Result<std::borrow::Cow<'_, Score>, PrintLayoutError> {
    let PartLayoutPolicy::ExtractedPart { part_index } = policy else {
        return Ok(std::borrow::Cow::Borrowed(score));
    };
    let Some(part) = score.parts.get(part_index) else {
        return Err(PrintLayoutError::InvalidPartIndex);
    };
    let mut selected = score.clone();
    selected.parts = vec![part.clone()];
    selected.part_groups.clear();
    Ok(std::borrow::Cow::Owned(selected))
}

pub(super) fn validate_publication_sections(
    score: &Score,
    sections: &[PublicationSection],
    keep_together: &[KeepTogetherRange],
) -> Result<(), PrintLayoutError> {
    let measure_count = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map_or(0, |staff| staff.measures.len());
    let mut previous_start = None;
    for (index, section) in sections.iter().enumerate() {
        if section.first_measure >= measure_count
            || section.title.trim().is_empty()
            || section.title.len() > 1024
            || previous_start.is_some_and(|previous| previous >= section.first_measure)
        {
            return Err(PrintLayoutError::InvalidPublicationSection { index });
        }
        if keep_together.iter().any(|range| {
            range.first_measure < section.first_measure
                && section.first_measure <= range.last_measure
        }) {
            return Err(PrintLayoutError::PublicationSectionConflictsWithKeepTogether { index });
        }
        previous_start = Some(section.first_measure);
    }
    Ok(())
}

pub(super) fn validate_publication_spacers(
    score: &Score,
    spacers: &[PublicationSpacer],
    keep_together: &[KeepTogetherRange],
    content_height_mm: f32,
    scaled_system_height_mm: f32,
) -> Result<(), PrintLayoutError> {
    let measure_count = score
        .parts
        .first()
        .and_then(|part| part.staves.first())
        .map_or(0, |staff| staff.measures.len());
    let mut previous_measure = None;
    for (index, spacer) in spacers.iter().enumerate() {
        if spacer.before_measure >= measure_count
            || !spacer.height_mm.is_finite()
            || spacer.height_mm <= 0.0
            || spacer.height_mm + scaled_system_height_mm > content_height_mm
            || previous_measure.is_some_and(|previous| previous >= spacer.before_measure)
            || keep_together.iter().any(|range| {
                range.first_measure < spacer.before_measure
                    && spacer.before_measure <= range.last_measure
            })
        {
            return Err(PrintLayoutError::InvalidPublicationSpacer { index });
        }
        previous_measure = Some(spacer.before_measure);
    }
    Ok(())
}

pub(super) fn spacer_height_before_measure(
    spacers: &[PublicationSpacer],
    measure_index: usize,
) -> f32 {
    spacers
        .iter()
        .find(|spacer| spacer.before_measure == measure_index)
        .map_or(0.0, |spacer| spacer.height_mm)
}

pub(super) fn split_rows_at_measure_starts(
    rows: Vec<crate::RowLayout>,
    starts: &[usize],
) -> Vec<crate::RowLayout> {
    if starts.is_empty() {
        return rows;
    }
    let mut split_rows = Vec::with_capacity(rows.len() + starts.len());
    for row in rows {
        let mut cuts = vec![0, row.measure_indices.len()];
        for start in starts {
            if let Some(position) = row.measure_indices.iter().position(|index| index == start) {
                cuts.push(position);
            }
        }
        cuts.sort_unstable();
        cuts.dedup();
        for window in cuts.windows(2) {
            if window[0] < window[1] {
                split_rows.push(crate::RowLayout {
                    measure_indices: row.measure_indices[window[0]..window[1]].to_vec(),
                });
            }
        }
    }
    split_rows
}

pub(super) fn publication_image_resource_is_valid(
    image: &PublicationImageResource,
    width_mm: f32,
    height_mm: f32,
) -> bool {
    let safe_key = !image.resource_key.trim().is_empty()
        && image.resource_key.len() <= 256
        && !image.resource_key.contains("..")
        && !image.resource_key.contains(['/', '\\', ':']);
    let safe_alt_text = !image.alt_text.trim().is_empty() && image.alt_text.len() <= 4096;
    let finite_geometry = [image.x_mm, image.y_mm, image.width_mm, image.height_mm]
        .iter()
        .all(|value| value.is_finite());
    let fits_page = image.x_mm >= 0.0
        && image.y_mm >= 0.0
        && image.width_mm > 0.0
        && image.height_mm > 0.0
        && image.x_mm + image.width_mm <= width_mm
        && image.y_mm + image.height_mm <= height_mm;
    safe_key && safe_alt_text && finite_geometry && fits_page
}

pub(super) fn publication_frame_is_valid(
    frame: &PublicationFrame,
    width_mm: f32,
    height_mm: f32,
) -> bool {
    let finite_geometry = [
        frame.x_mm,
        frame.y_mm,
        frame.width_mm,
        frame.height_mm,
        frame.stroke_width_mm,
    ]
    .iter()
    .all(|value| value.is_finite());
    let fits_page = frame.x_mm >= 0.0
        && frame.y_mm >= 0.0
        && frame.width_mm > 0.0
        && frame.height_mm > 0.0
        && frame.stroke_width_mm > 0.0
        && frame.x_mm + frame.width_mm <= width_mm
        && frame.y_mm + frame.height_mm <= height_mm;
    finite_geometry && fits_page
}

pub(super) fn publication_page_sections_are_valid(sections: &[PublicationSection]) -> bool {
    sections.iter().enumerate().all(|(index, section)| {
        !section.title.trim().is_empty()
            && section.title.len() <= 1024
            && (index == 0 || sections[index - 1].first_measure < section.first_measure)
    })
}

pub(super) fn publication_page_spacers_are_valid(spacers: &[PublicationSpacer]) -> bool {
    spacers.iter().enumerate().all(|(index, spacer)| {
        spacer.height_mm.is_finite()
            && spacer.height_mm > 0.0
            && (index == 0 || spacers[index - 1].before_measure < spacer.before_measure)
    })
}

pub(super) fn validate_print_config(
    config: &PrintConfig,
) -> Result<(f32, f32, f32), PrintLayoutError> {
    let (mut width_mm, mut height_mm) = config.paper_size.dimensions_mm();
    if !width_mm.is_finite() || !height_mm.is_finite() || width_mm <= 0.0 || height_mm <= 0.0 {
        return Err(PrintLayoutError::InvalidPaperDimensions);
    }
    if matches!(config.orientation, PageOrientation::Landscape) {
        std::mem::swap(&mut width_mm, &mut height_mm);
    }

    let margins = [
        config.margin_top_mm,
        config.margin_right_mm,
        config.margin_bottom_mm,
        config.margin_left_mm,
        config.bleed_top_mm,
        config.bleed_right_mm,
        config.bleed_bottom_mm,
        config.bleed_left_mm,
        config.safe_top_mm,
        config.safe_right_mm,
        config.safe_bottom_mm,
        config.safe_left_mm,
    ];
    if margins
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return Err(PrintLayoutError::InvalidMargins);
    }
    if !config.system_height_mm.is_finite() || config.system_height_mm <= 0.0 {
        return Err(PrintLayoutError::InvalidSystemHeight);
    }
    if !config.scale.is_finite() || config.scale <= 0.0 {
        return Err(PrintLayoutError::InvalidScale);
    }
    let scaled_system_height_mm = config.system_height_mm * config.scale;
    if !scaled_system_height_mm.is_finite() || scaled_system_height_mm <= 0.0 {
        return Err(PrintLayoutError::InvalidScale);
    }
    if !config.publication.line_height_mm.is_finite() || config.publication.line_height_mm <= 0.0 {
        return Err(PrintLayoutError::InvalidPublicationLineHeight);
    }
    for (index, image) in config.publication.image_resources.iter().enumerate() {
        if !publication_image_resource_is_valid(image, width_mm, height_mm) {
            return Err(PrintLayoutError::InvalidPublicationImageResource { index });
        }
    }
    for (index, frame) in config.publication.frames.iter().enumerate() {
        if !publication_frame_is_valid(frame, width_mm, height_mm) {
            return Err(PrintLayoutError::InvalidPublicationFrame { index });
        }
    }
    if matches!(&config.glyph_resources, GlyphResourcePolicy::HostProvided(key) if key.trim().is_empty())
    {
        return Err(PrintLayoutError::InvalidGlyphResourceKey);
    }
    Ok((width_mm, height_mm, scaled_system_height_mm))
}

pub(super) fn score_has_lyrics(score: &Score) -> bool {
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .flat_map(|staff| &staff.measures)
        .any(|measure| {
            measure
                .voices
                .iter()
                .flatten()
                .any(|note| note.lyric.is_some() || !note.additional_lyrics.is_empty())
        })
}
