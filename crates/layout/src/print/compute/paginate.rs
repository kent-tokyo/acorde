use super::*;

/// The page box every page is built with.
pub(super) struct Paginator<'a> {
    pub(super) score: &'a Score,
    pub(super) layout_score: &'a Score,
    pub(super) config: &'a PrintConfig,
    pub(super) width_mm: f32,
    pub(super) height_mm: f32,
    pub(super) content_width_mm: f32,
    pub(super) content_height_mm: f32,
}

/// How tall the systems are and how many a page may take.
pub(super) struct SystemPlan<'a> {
    pub(super) default_height_mm: f32,
    pub(super) measured_heights: Option<&'a [f32]>,
    pub(super) repeat_system_ranges: &'a [(usize, usize)],
    pub(super) page_capacities: &'a [usize],
    pub(super) systems_per_page: usize,
    pub(super) opening_credit_reserve_mm: f32,
}

impl Paginator<'_> {
    fn page_number(&self, page_index: usize) -> Option<usize> {
        match self.config.page_numbering {
            PageNumbering::None => None,
            PageNumbering::OneBased => Some(page_index + 1),
        }
    }

    fn page(
        &self,
        systems: Vec<SystemLayout>,
        page_index: usize,
        break_reason: BreakReason,
        title_page: bool,
    ) -> PageLayout {
        build_page_layout(
            self.score,
            self.layout_score,
            self.config,
            systems,
            page_index,
            self.page_number(page_index),
            self.width_mm,
            self.height_mm,
            self.content_width_mm,
            self.content_height_mm,
            break_reason,
            title_page,
        )
    }

    /// Stack the systems into pages.
    pub(super) fn paginate(
        &self,
        rows: &[crate::RowLayout],
        spans: &[crate::SpanMark],
        plan: &SystemPlan<'_>,
    ) -> Result<Vec<PageLayout>, PrintLayoutError> {
        let &Paginator {
            layout_score,
            config,
            content_height_mm,
            ..
        } = self;
        let mut pages = Vec::new();
        let mut page_systems: Vec<SystemLayout> = Vec::new();
        let mut page_used_height_mm = plan.opening_credit_reserve_mm;
        let mut page_index = 0;
        for (system_index, row) in rows.iter().enumerate() {
            let scaled_system_height_mm = plan
                .measured_heights
                .and_then(|h| h.get(system_index))
                .copied()
                .unwrap_or(plan.default_height_mm);
            if scaled_system_height_mm > content_height_mm {
                return Err(PrintLayoutError::InvalidSystemHeight);
            }
            let repeat_starts_here = plan
                .repeat_system_ranges
                .iter()
                .any(|(first, _)| *first == system_index);
            let section_starts_on_new_page =
                row.measure_indices.first().is_some_and(|measure_index| {
                    config.publication.sections.iter().any(|section| {
                        section.first_measure == *measure_index && section.start_on_new_page
                    })
                });
            let spacer_height_mm = row.measure_indices.first().map_or(0.0, |measure_index| {
                spacer_height_before_measure(&config.publication.spacers, *measure_index)
            });
            let spacer_requires_new_page = !page_systems.is_empty()
                && page_used_height_mm + spacer_height_mm + scaled_system_height_mm
                    > content_height_mm;
            if (repeat_starts_here || section_starts_on_new_page || spacer_requires_new_page)
                && !page_systems.is_empty()
            {
                let reason = if section_starts_on_new_page {
                    BreakReason::SectionBreak
                } else {
                    BreakReason::PageCapacity
                };
                let systems = std::mem::take(&mut page_systems);
                pages.push(self.page(systems, page_index, reason, false));
                page_index += 1;
                page_used_height_mm = 0.0;
            }
            let explicit_page_break = row.measure_indices.last().is_some_and(|&measure_index| {
                layout_score
                    .parts
                    .iter()
                    .flat_map(|part| part.staves.iter())
                    .filter_map(|staff| staff.measures.get(measure_index))
                    .any(|measure| measure.page_break)
            });
            let explicit_system_break = row.measure_indices.last().is_some_and(|&measure_index| {
                layout_score
                    .parts
                    .iter()
                    .flat_map(|part| part.staves.iter())
                    .filter_map(|staff| staff.measures.get(measure_index))
                    .any(|measure| measure.system_break)
            });
            let is_last_system = system_index + 1 == rows.len();
            let break_reason = if explicit_page_break {
                BreakReason::ExplicitPageBreak
            } else if explicit_system_break {
                BreakReason::ExplicitSystemBreak
            } else if is_last_system {
                BreakReason::EndOfScore
            } else {
                BreakReason::MeasureCapacity
            };
            let nominal_top_mm =
                config.margin_top_mm + config.safe_top_mm + page_used_height_mm + spacer_height_mm;
            // Repeated f32 additions can round differently for (origin + sum) and
            // (previous_top + previous_height). Keep the stored boxes non-overlapping.
            let top_mm = page_systems
                .last()
                .map_or(nominal_top_mm, |previous: &SystemLayout| {
                    nominal_top_mm.max(previous.top_mm + previous.height_mm)
                });
            let system = SystemLayout {
                address: SystemAddress {
                    system_index,
                    page_index,
                    index_on_page: page_systems.len(),
                },
                system_index,
                page_index,
                measure_indices: row.measure_indices.clone(),
                measure_spans: measure_spans(&layout_score, &row.measure_indices),
                span_segments: span_segments(spans, &row.measure_indices),
                measure_marks: measure_marks(&layout_score, &row.measure_indices),
                top_mm,
                height_mm: scaled_system_height_mm,
                break_reason,
            };
            page_systems.push(system);
            page_used_height_mm += spacer_height_mm + scaled_system_height_mm;

            let page_capacity = plan
                .page_capacities
                .get(page_index)
                .copied()
                .unwrap_or(plan.systems_per_page);
            let page_is_full = page_systems.len() >= page_capacity;
            if page_is_full || explicit_page_break {
                let page_break_reason = if explicit_page_break {
                    BreakReason::ExplicitPageBreak
                } else if is_last_system {
                    BreakReason::EndOfScore
                } else {
                    BreakReason::PageCapacity
                };
                let systems = std::mem::take(&mut page_systems);
                pages.push(self.page(systems, page_index, page_break_reason, false));
                page_index += 1;
                page_used_height_mm = 0.0;
            }
        }
        if !page_systems.is_empty() || pages.is_empty() {
            pages.push(self.page(page_systems, page_index, BreakReason::EndOfScore, false));
        }
        Ok(pages)
    }

    /// Put a title page first and renumber the pages after it.
    pub(super) fn prepend_title_page(&self, pages: &mut Vec<PageLayout>) {
        for page in pages.iter_mut() {
            page.page_index += 1;
            page.address.page_index = page.page_index;
            page.page_number = self.page_number(page.page_index);
            for system in &mut page.systems {
                system.page_index += 1;
                system.address.page_index = system.page_index;
            }
            page.publication = page_publication(
                self.score,
                self.layout_score,
                self.config,
                &page.systems,
                false,
                page.page_number,
            );
        }
        pages.insert(0, self.page(Vec::new(), 0, BreakReason::TitlePage, true));
    }
}
