use super::*;

/// A logical system placed on a page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct SystemLayout {
    pub address: SystemAddress,
    pub system_index: usize,
    pub page_index: usize,
    pub measure_indices: Vec<usize>,
    /// Physical intervals represented by the system, including multi-rest spans.
    #[serde(default)]
    pub measure_spans: Vec<MeasureSpan>,
    /// Span segments touching this system, with start/end ownership for host continuation marks.
    #[serde(default)]
    pub span_segments: Vec<SpanSegment>,
    /// Repeat, ending, navigation, and rehearsal marks belonging to this system.
    #[serde(default)]
    pub measure_marks: Vec<MeasureMark>,
    pub top_mm: f32,
    pub height_mm: f32,
    pub break_reason: BreakReason,
}

/// Stable address of a page within one print-layout result.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct PageAddress {
    pub page_index: usize,
}

/// Stable address of a system, including global and page-local positions.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct SystemAddress {
    pub system_index: usize,
    pub page_index: usize,
    pub index_on_page: usize,
}

/// Physical measure interval represented by one visual measure slot.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct MeasureSpan {
    pub first_measure: usize,
    pub last_measure: usize,
}

/// A span's intersection with one printed system.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpanSegment {
    pub span_index: usize,
    pub starts_here: bool,
    pub ends_here: bool,
}

/// A cross-system span's intersection with one printed page.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct PageSpanSegment {
    pub span_index: usize,
    pub starts_here: bool,
    pub ends_here: bool,
}

/// Host-neutral notation marks attached to one physical measure in a print system.
///
/// This is presentation metadata only: playback order remains the responsibility of
/// [`acorde_core::measure_sequence`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct MeasureMark {
    pub measure_index: usize,
    pub repeat_start: bool,
    pub repeat_end: bool,
    pub volta_number: Option<u8>,
    pub volta_kind: Option<String>,
    pub navigation: Option<String>,
    pub rehearsal: Option<String>,
    /// Explicit and legacy measure-level text in deterministic source order.
    #[serde(default)]
    pub text_annotations: Vec<StyledText>,
}

/// Explains why a system or page ended at its final measure.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub enum BreakReason {
    MeasureCapacity,
    ExplicitSystemBreak,
    ExplicitPageBreak,
    SectionBreak,
    PageCapacity,
    EndOfScore,
    TitlePage,
}

/// One page in a [`PrintLayoutResult`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct PageLayout {
    pub address: PageAddress,
    pub page_index: usize,
    pub page_number: Option<usize>,
    #[serde(default)]
    pub color_policy: PrintColorPolicy,
    #[serde(default)]
    pub crop_mark_policy: CropMarkPolicy,
    #[serde(default)]
    pub glyph_resources: GlyphResourcePolicy,
    #[serde(default)]
    pub publication: PagePublication,
    pub width_mm: f32,
    pub height_mm: f32,
    /// Physical x-coordinate of the notation content area, including the left safe margin.
    pub content_left_mm: f32,
    pub content_width_mm: f32,
    pub content_height_mm: f32,
    pub bleed_top_mm: f32,
    pub bleed_right_mm: f32,
    pub bleed_bottom_mm: f32,
    pub bleed_left_mm: f32,
    pub systems: Vec<SystemLayout>,
    /// Span intersections on this page, aggregated from its systems.
    #[serde(default)]
    pub span_segments: Vec<PageSpanSegment>,
    /// Repeat and navigation marks on this page, in physical measure order.
    #[serde(default)]
    pub measure_marks: Vec<MeasureMark>,
    pub break_reason: BreakReason,
}

/// A host-neutral page export descriptor.
///
/// This is intentionally geometry and metadata only. Hosts may turn each descriptor into
/// SVG, PDF, or another artifact without making this crate depend on a file format or UI API.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct PageArtifact {
    pub address: PageAddress,
    pub page_index: usize,
    pub page_number: Option<usize>,
    pub width_mm: f32,
    pub height_mm: f32,
    pub content_width_mm: f32,
    pub content_height_mm: f32,
    pub measure_span: Option<MeasureSpan>,
    pub diagnostics: Vec<PageArtifactDiagnostic>,
    pub layout: PageLayout,
}

/// Version of the serializable page-render tree contract.
pub const PAGE_RENDER_TREE_CONTRACT_VERSION: u16 = 1;

/// Canonical score address or page-owned publication address for one render node.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum PageRenderAddress {
    Note(NoteAddr),
    Spanner {
        id: String,
    },
    Publication {
        page_index: usize,
        block_index: usize,
    },
    Resource {
        page_index: usize,
        resource_key: String,
    },
    Frame {
        page_index: usize,
        frame_index: usize,
    },
}

/// Backend-neutral semantic node in a page render tree.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum PageRenderNodeKind {
    Note,
    Rest,
    Spanner { starts_here: bool, ends_here: bool },
    PublicationBlock,
    Resource,
    Frame,
}

/// One node with its physical page and system ownership.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PageRenderNode {
    pub address: PageRenderAddress,
    pub kind: PageRenderNodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<SystemAddress>,
}

/// Deterministic semantic tree for one physical page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PageRenderTree {
    pub contract_version: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_id: Option<String>,
    pub page: PageArtifact,
    pub nodes: Vec<PageRenderNode>,
}

impl PageRenderTree {
    /// Verify that every serialized node still refers to this page and to a
    /// canonical score or publication object. Hosts can run this before using
    /// a persisted tree, rather than trusting page-local indices.
    pub fn validate(&self, score: &Score) -> Result<(), PrintLayoutError> {
        if self.contract_version != PAGE_RENDER_TREE_CONTRACT_VERSION {
            return Err(PrintLayoutError::UnsupportedPageRenderTreeContractVersion {
                found: self.contract_version,
            });
        }
        let view = self
            .view_id
            .as_deref()
            .map(|view_id| {
                score
                    .views
                    .iter()
                    .find(|view| view.id == view_id)
                    .ok_or(PrintLayoutError::InvalidView)
            })
            .transpose()?;
        for (node_index, node) in self.nodes.iter().enumerate() {
            let system = node.system.and_then(|address| {
                self.page
                    .layout
                    .systems
                    .iter()
                    .find(|system| system.address == address)
            });
            let score_owned = matches!(
                &node.address,
                PageRenderAddress::Note(_) | PageRenderAddress::Spanner { .. }
            );
            if score_owned != node.system.is_some() || node.system.is_some() && system.is_none() {
                return Err(PrintLayoutError::InvalidRenderTreeNode { node_index });
            }
            let valid = match &node.address {
                PageRenderAddress::Note(address) => score
                    .parts
                    .get(address.part)
                    .and_then(|part| part.staves.get(address.staff))
                    .and_then(|staff| staff.measures.get(address.measure))
                    .and_then(|measure| measure.voices.get(address.voice))
                    .and_then(|voice| voice.get(address.note))
                    .is_some_and(|note| {
                        matches!(
                            (&node.kind, note.is_rest),
                            (PageRenderNodeKind::Note, false) | (PageRenderNodeKind::Rest, true)
                        )
                    }),
                PageRenderAddress::Spanner { id } => {
                    matches!(&node.kind, PageRenderNodeKind::Spanner { .. })
                        && score.spanners.iter().any(|span| span.id == *id)
                }
                PageRenderAddress::Publication {
                    page_index,
                    block_index,
                } => {
                    matches!(&node.kind, PageRenderNodeKind::PublicationBlock)
                        && *page_index == self.page.page_index
                        && self
                            .page
                            .layout
                            .publication
                            .text_blocks
                            .get(*block_index)
                            .is_some()
                }
                PageRenderAddress::Resource {
                    page_index,
                    resource_key,
                } => {
                    matches!(&node.kind, PageRenderNodeKind::Resource)
                        && *page_index == self.page.page_index
                        && self
                            .page
                            .layout
                            .publication
                            .image_resources
                            .iter()
                            .any(|image| image.resource_key == *resource_key)
                }
                PageRenderAddress::Frame {
                    page_index,
                    frame_index,
                } => {
                    matches!(&node.kind, PageRenderNodeKind::Frame)
                        && *page_index == self.page.page_index
                        && self
                            .page
                            .layout
                            .publication
                            .frames
                            .get(*frame_index)
                            .is_some()
                }
            };
            if !valid {
                return Err(PrintLayoutError::InvalidRenderTreeNode { node_index });
            }
            let visible_in_view = match (&node.address, view) {
                (PageRenderAddress::Note(address), Some(view)) => {
                    view.parts.contains(&address.part)
                        && !view.layout.hidden_staves.iter().any(|hidden| {
                            hidden.part == address.part && hidden.staff == address.staff
                        })
                }
                (PageRenderAddress::Spanner { id }, Some(view)) => score
                    .spanners
                    .iter()
                    .find(|spanner| spanner.id == *id)
                    .is_some_and(|spanner| {
                        let endpoint_is_visible = |part: usize, staff: usize| {
                            view.parts.contains(&part)
                                && !view
                                    .layout
                                    .hidden_staves
                                    .iter()
                                    .any(|hidden| hidden.part == part && hidden.staff == staff)
                        };
                        endpoint_is_visible(spanner.start.part, spanner.start.staff)
                            && endpoint_is_visible(spanner.end.part, spanner.end.staff)
                    }),
                _ => true,
            };
            if !visible_in_view {
                return Err(PrintLayoutError::InvalidRenderTreeNode { node_index });
            }
        }
        Ok(())
    }
}

/// Typed, host-neutral diagnostics attached to a page export descriptor.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub enum PageArtifactDiagnostic {
    /// The page uses a host-owned glyph resource and must be resolved by the exporter.
    GlyphResourceRequired,
    /// Host-provided glyph extents exceed the page content area on one or more sides.
    GlyphOverflow {
        left: bool,
        top: bool,
        right: bool,
        bottom: bool,
    },
    /// A span continues across a page boundary and needs a continuation mark in the host.
    SpanContinuation {
        span_index: usize,
        starts_here: bool,
        ends_here: bool,
    },
}

impl PageLayout {
    /// Return the inclusive physical measure range represented on this page.
    pub fn measure_span(&self) -> Option<MeasureSpan> {
        let mut spans = self
            .systems
            .iter()
            .flat_map(|system| system.measure_spans.iter().copied());
        let first = spans.next()?;
        Some(spans.fold(first, |range, span| MeasureSpan {
            first_measure: range.first_measure.min(span.first_measure),
            last_measure: range.last_measure.max(span.last_measure),
        }))
    }

    /// Whether a span continues into or out of another printed page.
    pub fn has_span_continuation(&self) -> bool {
        self.span_segments
            .iter()
            .any(|segment| !segment.starts_here || !segment.ends_here)
    }

    /// Build deterministic page diagnostics from optional host-computed glyph extents.
    ///
    /// Extents are expressed relative to the page content origin. This keeps overflow
    /// detection independent of fonts and renderers while allowing a host to report a
    /// clipping risk before producing an SVG, PDF, or print artifact.
    pub fn artifact_diagnostics(
        &self,
        glyph_extents: Option<GlyphExtents>,
    ) -> Vec<PageArtifactDiagnostic> {
        let mut diagnostics = Vec::new();
        if matches!(self.glyph_resources, GlyphResourcePolicy::HostProvided(_)) {
            diagnostics.push(PageArtifactDiagnostic::GlyphResourceRequired);
        }
        if let Some(extents) = glyph_extents {
            let overflow = PageArtifactDiagnostic::GlyphOverflow {
                left: extents.left_mm < 0.0,
                top: extents.top_mm < 0.0,
                right: extents.right_mm > self.content_width_mm,
                bottom: extents.bottom_mm > self.content_height_mm,
            };
            if let PageArtifactDiagnostic::GlyphOverflow {
                left,
                top,
                right,
                bottom,
            } = overflow
                && (left || top || right || bottom)
            {
                diagnostics.push(overflow);
            }
        }
        diagnostics.extend(
            self.span_segments
                .iter()
                .filter(|segment| !segment.starts_here || !segment.ends_here)
                .map(|segment| PageArtifactDiagnostic::SpanContinuation {
                    span_index: segment.span_index,
                    starts_here: segment.starts_here,
                    ends_here: segment.ends_here,
                }),
        );
        diagnostics
    }
}

/// Deterministic page/system geometry for a score.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PrintLayoutResult {
    pub contract_version: u16,
    pub pages: Vec<PageLayout>,
}

impl PrintLayoutResult {
    /// Validate page and system addresses before consuming a serialized layout.
    ///
    /// Layouts produced by [`compute_print_layout`] satisfy this contract. The explicit
    /// validation is useful for hosts that persist or transport `PrintLayoutResult` values.
    pub fn validate(&self) -> Result<(), PrintLayoutError> {
        if self.contract_version != PRINT_LAYOUT_CONTRACT_VERSION {
            return Err(PrintLayoutError::UnsupportedContractVersion {
                found: self.contract_version,
            });
        }
        let mut expected_system_index = 0;
        let mut previous_page_number = None;
        let mut numbered_pages = None;
        for (page_index, page) in self.pages.iter().enumerate() {
            if page.page_index != page_index || page.address.page_index != page_index {
                return Err(PrintLayoutError::InvalidPageAddress { page_index });
            }
            if !page.width_mm.is_finite()
                || !page.height_mm.is_finite()
                || page.width_mm <= 0.0
                || page.height_mm <= 0.0
                || !page.content_width_mm.is_finite()
                || !page.content_left_mm.is_finite()
                || page.content_left_mm < 0.0
                || !page.content_height_mm.is_finite()
                || page.content_width_mm <= 0.0
                || page.content_height_mm <= 0.0
                || page.content_left_mm + page.content_width_mm > page.width_mm
                || page.content_height_mm > page.height_mm
                || !page.bleed_top_mm.is_finite()
                || !page.bleed_right_mm.is_finite()
                || !page.bleed_bottom_mm.is_finite()
                || !page.bleed_left_mm.is_finite()
                || page.bleed_top_mm < 0.0
                || page.bleed_right_mm < 0.0
                || page.bleed_bottom_mm < 0.0
                || page.bleed_left_mm < 0.0
            {
                return Err(PrintLayoutError::InvalidPageGeometry { page_index });
            }
            if page.publication.image_resources.iter().any(|image| {
                !publication_image_resource_is_valid(image, page.width_mm, page.height_mm)
            }) || page
                .publication
                .frames
                .iter()
                .any(|frame| !publication_frame_is_valid(frame, page.width_mm, page.height_mm))
                || !publication_page_sections_are_valid(&page.publication.sections)
                || !publication_page_spacers_are_valid(&page.publication.spacers)
            {
                return Err(PrintLayoutError::InvalidPublicationMetadata { page_index });
            }
            let is_title_break = page.break_reason == BreakReason::TitlePage;
            if is_title_break != page.publication.is_title_page
                || (is_title_break && (page_index != 0 || !page.systems.is_empty()))
            {
                return Err(PrintLayoutError::InvalidTitlePage { page_index });
            }
            match page.page_number {
                Some(page_number)
                    if page_number == 0
                        || numbered_pages == Some(false)
                        || page_index.checked_add(1) != Some(page_number)
                        || previous_page_number.is_some_and(|previous| page_number <= previous) =>
                {
                    return Err(PrintLayoutError::InvalidPageNumber { page_index });
                }
                Some(page_number) => {
                    numbered_pages = Some(true);
                    previous_page_number = Some(page_number);
                }
                None if numbered_pages == Some(true) => {
                    return Err(PrintLayoutError::InvalidPageNumber { page_index });
                }
                None => numbered_pages = Some(false),
            }
            let mut previous_system_bottom_mm = 0.0;
            for (index_on_page, system) in page.systems.iter().enumerate() {
                if system.page_index != page_index
                    || system.address.page_index != page_index
                    || system.address.index_on_page != index_on_page
                    || system.system_index != expected_system_index
                    || system.address.system_index != expected_system_index
                {
                    return Err(PrintLayoutError::InvalidSystemAddress {
                        page_index,
                        index_on_page,
                        system_index: expected_system_index,
                    });
                }
                let system_bottom_mm = system.top_mm + system.height_mm;
                if !system.top_mm.is_finite()
                    || system.top_mm < 0.0
                    || !system.height_mm.is_finite()
                    || system.height_mm <= 0.0
                    || !system_bottom_mm.is_finite()
                    || system_bottom_mm > page.height_mm
                    || system.top_mm < previous_system_bottom_mm
                {
                    return Err(PrintLayoutError::InvalidSystemGeometry {
                        page_index,
                        index_on_page,
                    });
                }
                previous_system_bottom_mm = system_bottom_mm;
                expected_system_index += 1;
            }
        }
        Ok(())
    }

    /// Retrieve one page artifact by its stable address without recomputing layout.
    pub fn page(&self, address: PageAddress) -> Option<&PageLayout> {
        self.pages
            .get(address.page_index)
            .filter(|page| page.address == address)
    }

    /// Export validated page descriptors for host renderers and archival backends.
    ///
    /// The returned vector preserves physical page order. No filesystem, PDF backend, font
    /// loader, or renderer-specific object is involved; hosts can serialize or render each
    /// descriptor independently. Validation happens before any descriptor is returned.
    pub fn export_page_artifacts(&self) -> Result<Vec<PageArtifact>, PrintLayoutError> {
        self.validate()?;
        Ok(self
            .pages
            .iter()
            .map(|page| PageArtifact {
                address: page.address,
                page_index: page.page_index,
                page_number: page.page_number,
                width_mm: page.width_mm,
                height_mm: page.height_mm,
                content_width_mm: page.content_width_mm,
                content_height_mm: page.content_height_mm,
                measure_span: page.measure_span(),
                diagnostics: page.artifact_diagnostics(None),
                layout: page.clone(),
            })
            .collect())
    }

    /// Project this validated pagination and score into page-owned semantic nodes.
    ///
    /// Nodes keep canonical score addresses so a host never has to reverse-engineer
    /// ownership from SVG groups or page-local indices.
    pub fn export_page_render_trees(
        &self,
        score: &Score,
    ) -> Result<Vec<PageRenderTree>, PrintLayoutError> {
        let artifacts = self.export_page_artifacts()?;
        Ok(self
            .pages
            .iter()
            .zip(artifacts)
            .map(|(page, artifact)| {
                let mut nodes = Vec::new();
                for system in &page.systems {
                    for span in &system.measure_spans {
                        for (part_index, part) in score.parts.iter().enumerate() {
                            for (staff_index, staff) in part.staves.iter().enumerate() {
                                for measure_index in span.first_measure..=span.last_measure {
                                    let Some(measure) = staff.measures.get(measure_index) else {
                                        continue;
                                    };
                                    for (voice, notes) in measure.voices.iter().enumerate() {
                                        for (note, value) in notes.iter().enumerate() {
                                            nodes.push(PageRenderNode {
                                                address: PageRenderAddress::Note(NoteAddr {
                                                    part: part_index,
                                                    staff: staff_index,
                                                    measure: measure_index,
                                                    voice,
                                                    note,
                                                }),
                                                kind: if value.is_rest {
                                                    PageRenderNodeKind::Rest
                                                } else {
                                                    PageRenderNodeKind::Note
                                                },
                                                system: Some(system.address),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for segment in &system.span_segments {
                        if let Some(spanner) = score.spanners.get(segment.span_index) {
                            nodes.push(PageRenderNode {
                                address: PageRenderAddress::Spanner {
                                    id: spanner.id.clone(),
                                },
                                kind: PageRenderNodeKind::Spanner {
                                    starts_here: segment.starts_here,
                                    ends_here: segment.ends_here,
                                },
                                system: Some(system.address),
                            });
                        }
                    }
                }
                for (block_index, _) in page.publication.text_blocks.iter().enumerate() {
                    nodes.push(PageRenderNode {
                        address: PageRenderAddress::Publication {
                            page_index: page.page_index,
                            block_index,
                        },
                        kind: PageRenderNodeKind::PublicationBlock,
                        system: None,
                    });
                }
                for image in &page.publication.image_resources {
                    nodes.push(PageRenderNode {
                        address: PageRenderAddress::Resource {
                            page_index: page.page_index,
                            resource_key: image.resource_key.clone(),
                        },
                        kind: PageRenderNodeKind::Resource,
                        system: None,
                    });
                }
                for (frame_index, _) in page.publication.frames.iter().enumerate() {
                    nodes.push(PageRenderNode {
                        address: PageRenderAddress::Frame {
                            page_index: page.page_index,
                            frame_index,
                        },
                        kind: PageRenderNodeKind::Frame,
                        system: None,
                    });
                }
                PageRenderTree {
                    contract_version: PAGE_RENDER_TREE_CONTRACT_VERSION,
                    view_id: None,
                    page: artifact,
                    nodes,
                }
            })
            .collect())
    }

    /// Export page trees for a linked view without rewriting canonical source addresses.
    pub fn export_page_render_trees_for_view(
        &self,
        score: &Score,
        view_id: &str,
    ) -> Result<Vec<PageRenderTree>, PrintLayoutError> {
        let view = score
            .views
            .iter()
            .find(|view| view.id == view_id)
            .ok_or(PrintLayoutError::InvalidView)?;
        let selected_parts = &view.parts;
        let hidden_staves = &view.layout.hidden_staves;
        let staff_is_visible = |part: usize, staff: usize| {
            selected_parts.contains(&part)
                && !hidden_staves
                    .iter()
                    .any(|hidden| hidden.part == part && hidden.staff == staff)
        };
        let mut trees = self.export_page_render_trees(score)?;
        for tree in &mut trees {
            tree.view_id = Some(view.id.clone());
            tree.nodes.retain(|node| match &node.address {
                PageRenderAddress::Note(address) => staff_is_visible(address.part, address.staff),
                PageRenderAddress::Spanner { id } => score
                    .spanners
                    .iter()
                    .find(|spanner| spanner.id == *id)
                    .is_some_and(|spanner| {
                        staff_is_visible(spanner.start.part, spanner.start.staff)
                            && staff_is_visible(spanner.end.part, spanner.end.staff)
                    }),
                PageRenderAddress::Publication { .. } => true,
                PageRenderAddress::Resource { .. } => true,
                PageRenderAddress::Frame { .. } => true,
            });
        }
        Ok(trees)
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
#[non_exhaustive]
pub enum PrintLayoutError {
    #[error("page turn tempo and minimum silence must be positive")]
    InvalidPageTurnTiming,
    #[error("unsupported page render tree contract version {found}")]
    UnsupportedPageRenderTreeContractVersion { found: u16 },
    #[error("page render tree node {node_index} has invalid ownership or address")]
    InvalidRenderTreeNode { node_index: usize },
    #[error("unknown score view")]
    InvalidView,
    #[error("paper dimensions must be finite and greater than zero")]
    InvalidPaperDimensions,
    #[error("margins must be finite and non-negative")]
    InvalidMargins,
    #[error("system height must be finite, positive, and fit the usable page area")]
    InvalidSystemHeight,
    #[error("print scale must be finite and greater than zero")]
    InvalidScale,
    #[error("margins leave no usable page area")]
    NoUsablePageArea,
    #[error("keep-together range is outside the score or reversed")]
    InvalidKeepTogetherRange,
    #[error("keep-together range exceeds the measures-per-system capacity")]
    KeepTogetherExceedsSystemCapacity,
    #[error("keep-together range conflicts with an explicit system or page break")]
    KeepTogetherConflictsWithExplicitBreak,
    #[error("repeat section exceeds the systems-per-page capacity")]
    RepeatRangeExceedsPageCapacity,
    #[error("extracted part index is outside the score")]
    InvalidPartIndex,
    #[error("publication line height must be finite and greater than zero")]
    InvalidPublicationLineHeight,
    #[error("host-provided glyph resource key must not be empty")]
    InvalidGlyphResourceKey,
    #[error("publication image resource {index} is invalid")]
    InvalidPublicationImageResource { index: usize },
    #[error("publication section {index} is invalid")]
    InvalidPublicationSection { index: usize },
    #[error("publication section {index} starts inside a keep-together range")]
    PublicationSectionConflictsWithKeepTogether { index: usize },
    #[error("publication spacer {index} is invalid or cannot fit before one system")]
    InvalidPublicationSpacer { index: usize },
    #[error("publication frame {index} is invalid")]
    InvalidPublicationFrame { index: usize },
    #[error("unsupported print layout contract version {found}")]
    UnsupportedContractVersion { found: u16 },
    #[error("page {page_index} has an inconsistent stable address")]
    InvalidPageAddress { page_index: usize },
    #[error("page {page_index} has an invalid or non-monotonic page number")]
    InvalidPageNumber { page_index: usize },
    #[error("page {page_index} has inconsistent title-page metadata")]
    InvalidTitlePage { page_index: usize },
    #[error(
        "system {system_index} at page {page_index}, position {index_on_page} has an inconsistent stable address"
    )]
    InvalidSystemAddress {
        page_index: usize,
        index_on_page: usize,
        system_index: usize,
    },
    #[error("page {page_index} has invalid physical geometry")]
    InvalidPageGeometry { page_index: usize },
    #[error("page {page_index} has invalid publication metadata")]
    InvalidPublicationMetadata { page_index: usize },
    #[error("system at page {page_index}, position {index_on_page} has invalid physical geometry")]
    InvalidSystemGeometry {
        page_index: usize,
        index_on_page: usize,
    },
}
