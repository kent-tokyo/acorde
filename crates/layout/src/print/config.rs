use super::*;

/// A paper size expressed in physical millimetres.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub enum PaperSize {
    A4,
    Letter,
    Legal,
    Custom { width_mm: f32, height_mm: f32 },
}

impl PaperSize {
    /// Portrait `(width, height)` of the paper in millimetres.
    pub fn dimensions_mm(self) -> (f32, f32) {
        match self {
            Self::A4 => (210.0, 297.0),
            Self::Letter => (215.9, 279.4),
            Self::Legal => (215.9, 355.6),
            Self::Custom {
                width_mm,
                height_mm,
            } => (width_mm, height_mm),
        }
    }
}

/// Page orientation for a logical print layout.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub enum PageOrientation {
    Portrait,
    Landscape,
}

/// Policy for the page number exposed in logical page metadata.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub enum PageNumbering {
    None,
    OneBased,
}

/// Policy for distributing systems when automatic pagination would leave a one-system final page.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum FinalPagePolicy {
    /// Preserve the configured page capacity, even when the final page is short.
    AllowSingleSystem,
    /// Redistribute automatically paginated systems as evenly as possible across pages.
    #[default]
    Balance,
}

/// How systems use the height left on a page after pagination.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum SystemSpacing {
    /// Spread each page's systems over its usable height, growing each system's height to at
    /// most 1.6 times its reserved height. A taller system lets renderers use a larger staff
    /// space.
    #[default]
    Justified,
    /// Stack systems at their reserved height from the top of the page.
    Packed,
}

/// How the physical height reserved for each music system is selected.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum SystemHeightPolicy {
    /// Reserve at least 16 mm for every staff beyond the first, plus a lyric-lane
    /// allowance when the score has multiple verses. This is a conservative
    /// pagination floor, not a shaped-glyph collision guarantee.
    #[default]
    StaffAware,
    /// Use `system_height_mm` exactly, for callers with measured system geometry.
    Fixed,
}

/// Policy for placing a partial pickup measure in the first system.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PickupPolicy {
    /// Keep a pickup with the following music (the default). The renderer gives its
    /// short duration a proportionally smaller horizontal column.
    #[default]
    Auto,
    /// Do not infer pickup measures from score content.
    Preserve,
    /// Detect a non-empty first measure shorter than its time signature and isolate it.
    DetectFirstMeasure,
}

/// Policy for preserving repeat-ending notation while systems are reflowed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum NotationBreakPolicy {
    /// Keep the score's normal automatic system breaks.
    #[default]
    Preserve,
    /// Keep each contiguous volta ending in one system when it fits.
    KeepVoltaTogether,
    /// Keep each repeat section on one page when it fits the page capacity.
    KeepRepeatsTogether,
}

/// Color intent for a print-capable host.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PrintColorPolicy {
    #[default]
    Monochrome,
    Preserve,
}

/// Whether a host should expose crop marks at the configured bleed boundary.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CropMarkPolicy {
    #[default]
    None,
    BleedEdges,
}

/// How a host resolves fonts and notation glyph resources for print output.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum GlyphResourcePolicy {
    /// Use the renderer's deterministic built-in vector glyphs where available.
    #[default]
    BuiltInVector,
    /// Resolve a host-owned resource identified by this stable application key.
    HostProvided(String),
}

/// Selects the score scope used by print pagination and notation metadata.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PartLayoutPolicy {
    /// Keep all parts in the score-level layout contract.
    #[default]
    FullScore,
    /// Produce an extracted-part layout for the zero-based part index.
    ExtractedPart { part_index: usize },
}

/// Alternate running text for odd and even numbered music pages.
///
/// When either field is present, the template replaces the legacy single header/footer text for
/// that role. A missing side intentionally emits no block, which supports mirror-page designs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct PublicationPageTemplate {
    pub odd: Option<String>,
    pub even: Option<String>,
}

/// The page scope in which a host should place a publication image resource.
///
/// The resource is identified by an opaque key; layout never reads a path, URL, or image bytes.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PublicationImagePlacement {
    /// Place the resource only on the generated title page.
    TitlePage,
    /// Place the resource on every non-title music page.
    #[default]
    MusicPages,
    /// Place the resource on every page, including a title page when one is generated.
    EveryPage,
}

/// A host-resolved image reference in physical print coordinates.
///
/// `resource_key` is deliberately an opaque identifier, not a filesystem path or URL. A host
/// owns retrieval, decoding, licensing, and raster/SVG safety checks before it draws anything.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct PublicationImageResource {
    pub resource_key: String,
    pub alt_text: String,
    #[serde(default)]
    pub placement: PublicationImagePlacement,
    pub x_mm: f32,
    pub y_mm: f32,
    pub width_mm: f32,
    pub height_mm: f32,
}

/// A named publication section beginning at one physical measure.
///
/// Sections belong to a `PrintConfig`, rather than the editable score, so a host can prepare
/// editions or parts with different headings and page starts without changing notation data.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PublicationSection {
    /// Zero-based physical measure at which this section begins.
    pub first_measure: usize,
    pub title: String,
    /// When true, begin this section on a fresh physical page.
    #[serde(default)]
    pub start_on_new_page: bool,
}

/// Extra vertical space inserted before the system that begins at one physical measure.
///
/// Spacers are publication policy, not score notation. Their height is consumed by pagination
/// and reflected in the following system's `top_mm`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PublicationSpacer {
    /// Zero-based physical measure at which the following system receives extra space.
    pub before_measure: usize,
    pub height_mm: f32,
}

/// The page scope in which a host should draw a publication frame.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PublicationFramePlacement {
    TitlePage,
    #[default]
    MusicPages,
    EveryPage,
}

/// A host-rendered rectangular publication frame in physical page coordinates.
///
/// This is geometry only. Stroke color, dashes, and PDF/SVG drawing remain a host policy.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct PublicationFrame {
    #[serde(default)]
    pub placement: PublicationFramePlacement,
    pub x_mm: f32,
    pub y_mm: f32,
    pub width_mm: f32,
    pub height_mm: f32,
    pub stroke_width_mm: f32,
}

impl PublicationPageTemplate {
    pub(super) fn is_configured(&self) -> bool {
        self.odd.is_some() || self.even.is_some()
    }

    pub(super) fn resolve(&self, page_number: Option<usize>) -> Option<&String> {
        match page_number {
            Some(number) if number % 2 == 0 => self.even.as_ref(),
            Some(_) => self.odd.as_ref(),
            None => None,
        }
    }
}

/// Host-neutral publication metadata policy carried into each page artifact.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
#[non_exhaustive]
pub struct PublicationConfig {
    /// Insert a metadata-only title page before the music pages.
    pub title_page: bool,
    /// Optional running title shown by a host on non-title pages.
    pub running_title: Option<String>,
    pub show_part_names: bool,
    pub show_measure_numbers: bool,
    /// Optional text placed in the logical page header.
    pub header_text: Option<String>,
    /// Optional text placed in the logical page footer.
    pub footer_text: Option<String>,
    /// Odd/even header text. When configured, this supersedes `header_text` and `running_title`.
    pub header_template: PublicationPageTemplate,
    /// Odd/even footer text. When configured, this supersedes `footer_text`.
    pub footer_template: PublicationPageTemplate,
    /// Add the logical page number as a footer text block when numbering is enabled.
    pub page_number_in_footer: bool,
    pub header_alignment: PublicationTextAlignment,
    pub footer_alignment: PublicationTextAlignment,
    pub title_alignment: PublicationTextAlignment,
    /// Logical line-box height for publication text blocks, in millimetres.
    pub line_height_mm: f32,
    /// Host-resolved publication images carried as safe opaque references.
    #[serde(default)]
    pub image_resources: Vec<PublicationImageResource>,
    /// Publication-only section headings and optional forced page starts.
    #[serde(default)]
    pub sections: Vec<PublicationSection>,
    /// Publication-only vertical gaps inserted before selected systems.
    #[serde(default)]
    pub spacers: Vec<PublicationSpacer>,
    /// Host-rendered page frames with validated physical geometry.
    #[serde(default)]
    pub frames: Vec<PublicationFrame>,
}

impl Default for PublicationConfig {
    fn default() -> Self {
        Self {
            title_page: false,
            running_title: None,
            show_part_names: true,
            show_measure_numbers: true,
            header_text: None,
            footer_text: None,
            header_template: PublicationPageTemplate::default(),
            footer_template: PublicationPageTemplate::default(),
            page_number_in_footer: false,
            header_alignment: PublicationTextAlignment::Left,
            footer_alignment: PublicationTextAlignment::Left,
            title_alignment: PublicationTextAlignment::Center,
            line_height_mm: 4.0,
            image_resources: Vec::new(),
            sections: Vec::new(),
            spacers: Vec::new(),
            frames: Vec::new(),
        }
    }
}

/// Semantic role for a host-rendered publication text block.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub enum PublicationTextRole {
    Header,
    Footer,
    Title,
    Subtitle,
    Credit,
    Copyright,
}

/// Horizontal alignment within a publication text block's physical width.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PublicationTextAlignment {
    #[default]
    Left,
    Center,
    Right,
}

/// A page text block with deterministic physical placement.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[non_exhaustive]
pub struct PublicationTextBlock {
    pub role: PublicationTextRole,
    pub text: String,
    pub x_mm: f32,
    pub y_mm: f32,
    pub width_mm: f32,
    pub height_mm: f32,
    #[serde(default)]
    pub alignment: PublicationTextAlignment,
}

/// A part label suitable for a score header or extracted-part host renderer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub struct PartLabel {
    pub part_index: usize,
    pub name: String,
    pub short_name: String,
    #[serde(default)]
    pub name_hidden: bool,
    #[serde(default)]
    pub short_name_hidden: bool,
}

/// A score-level part connector for a publication host.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PartGroupMark {
    pub first_part: usize,
    pub last_part: usize,
    pub symbol: PartGroupSymbol,
    pub barlines_connect: bool,
}

/// Publication information for one logical page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
#[non_exhaustive]
pub struct PagePublication {
    #[serde(default)]
    pub is_title_page: bool,
    pub title: String,
    pub movement_title: String,
    pub composer: String,
    pub lyricist: String,
    /// First-page line above the title (a dedication), printed small and italic.
    #[serde(default)]
    pub dedication: String,
    pub copyright: String,
    pub running_title: Option<String>,
    /// Score-level styled text retained for title-page and host publication rendering.
    #[serde(default)]
    pub score_texts: Vec<StyledText>,
    pub part_labels: Vec<PartLabel>,
    #[serde(default)]
    pub part_groups: Vec<PartGroupMark>,
    pub measure_numbers: Vec<u32>,
    #[serde(default)]
    pub text_blocks: Vec<PublicationTextBlock>,
    /// Image references selected for this page. Hosts resolve the opaque keys safely.
    #[serde(default)]
    pub image_resources: Vec<PublicationImageResource>,
    /// Publication sections that begin on this page, in physical measure order.
    #[serde(default)]
    pub sections: Vec<PublicationSection>,
    /// Publication spacers applied before systems on this page.
    #[serde(default)]
    pub spacers: Vec<PublicationSpacer>,
    /// Publication frames selected for this page.
    #[serde(default)]
    pub frames: Vec<PublicationFrame>,
}

/// A contiguous range of physical measures that must remain in one printed system.
///
/// Both endpoints are zero-based and inclusive. This is intentionally a layout request,
/// not a score-model mutation, so hosts can apply publication presets without changing the
/// editable score.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeepTogetherRange {
    pub first_measure: usize,
    pub last_measure: usize,
}

/// How printed systems are divided before page pagination.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PrintSystemBreakStrategy {
    /// Keep the established fixed measure capacity.
    #[default]
    FixedMeasureCount,
    /// Use score-relative notation demand to avoid putting dense measures in one system.
    NotationDensity,
}

/// Host-neutral inputs for deterministic page and system layout.
///
/// This contract describes physical page geometry only. It intentionally does not select
/// fonts, emit PDF, access printers, or perform filesystem I/O.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
#[non_exhaustive]
pub struct PrintConfig {
    pub paper_size: PaperSize,
    pub orientation: PageOrientation,
    pub margin_top_mm: f32,
    pub margin_right_mm: f32,
    pub margin_bottom_mm: f32,
    pub margin_left_mm: f32,
    pub bleed_top_mm: f32,
    pub bleed_right_mm: f32,
    pub bleed_bottom_mm: f32,
    pub bleed_left_mm: f32,
    pub safe_top_mm: f32,
    pub safe_right_mm: f32,
    pub safe_bottom_mm: f32,
    pub safe_left_mm: f32,
    pub system_height_mm: f32,
    /// Whether multiple staves increase the system's reserved physical height.
    #[serde(default)]
    pub system_height_policy: SystemHeightPolicy,
    /// Whether systems are spread over the page height or stacked at their reserved height.
    #[serde(default)]
    pub system_spacing: SystemSpacing,
    /// Content scale factor. `1.0` preserves the configured system height.
    pub scale: f32,
    pub measures_per_system: usize,
    /// System break policy. Density mode uses `measures_per_system` as an upper bound.
    #[serde(default)]
    pub system_break_strategy: PrintSystemBreakStrategy,
    /// Optional measure capacity for the first system, useful for pickup/title systems.
    #[serde(default)]
    pub first_system_measures: Option<usize>,
    #[serde(default)]
    pub pickup_policy: PickupPolicy,
    #[serde(default)]
    pub notation_break_policy: NotationBreakPolicy,
    /// Override the number of systems per page. When omitted it is derived from the usable
    /// page height and `system_height_mm`.
    pub systems_per_page: Option<usize>,
    pub page_numbering: PageNumbering,
    #[serde(default)]
    pub final_page_policy: FinalPagePolicy,
    #[serde(default)]
    pub color_policy: PrintColorPolicy,
    #[serde(default)]
    pub crop_mark_policy: CropMarkPolicy,
    #[serde(default)]
    pub glyph_resources: GlyphResourcePolicy,
    #[serde(default)]
    pub publication: PublicationConfig,
    #[serde(default)]
    pub part_layout: PartLayoutPolicy,
    /// Physical measure ranges that must not be split across systems.
    #[serde(default)]
    pub keep_together: Vec<KeepTogetherRange>,
}

impl Default for PrintConfig {
    fn default() -> Self {
        Self {
            paper_size: PaperSize::A4,
            orientation: PageOrientation::Portrait,
            margin_top_mm: 16.0,
            margin_right_mm: 14.0,
            margin_bottom_mm: 16.0,
            margin_left_mm: 14.0,
            bleed_top_mm: 0.0,
            bleed_right_mm: 0.0,
            bleed_bottom_mm: 0.0,
            bleed_left_mm: 0.0,
            safe_top_mm: 0.0,
            safe_right_mm: 0.0,
            safe_bottom_mm: 0.0,
            safe_left_mm: 0.0,
            system_height_mm: 24.0,
            system_height_policy: SystemHeightPolicy::StaffAware,
            system_spacing: SystemSpacing::Justified,
            scale: 1.0,
            measures_per_system: 4,
            system_break_strategy: PrintSystemBreakStrategy::FixedMeasureCount,
            first_system_measures: None,
            pickup_policy: PickupPolicy::Auto,
            notation_break_policy: NotationBreakPolicy::Preserve,
            systems_per_page: None,
            page_numbering: PageNumbering::OneBased,
            final_page_policy: FinalPagePolicy::Balance,
            color_policy: PrintColorPolicy::Monochrome,
            crop_mark_policy: CropMarkPolicy::None,
            glyph_resources: GlyphResourcePolicy::BuiltInVector,
            publication: PublicationConfig::default(),
            part_layout: PartLayoutPolicy::FullScore,
            keep_together: Vec::new(),
        }
    }
}

/// Version of the built-in host-neutral print preset data.
pub const PRINT_PRESET_SCHEMA_VERSION: u16 = 2;
/// Version of the serialized host-neutral print layout contract.
pub const PRINT_LAYOUT_CONTRACT_VERSION: u16 = 34;

/// Reproducible starting configurations for common publication workflows.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub enum PrintPreset {
    A4Score,
    LetterScore,
    A4Part { part_index: usize },
    LetterPart { part_index: usize },
}

impl PrintPreset {
    /// Build a configuration without consulting host defaults or installed resources.
    pub fn config(self) -> PrintConfig {
        let (paper_size, part_layout) = match self {
            Self::A4Score => (PaperSize::A4, PartLayoutPolicy::FullScore),
            Self::LetterScore => (PaperSize::Letter, PartLayoutPolicy::FullScore),
            Self::A4Part { part_index } => (
                PaperSize::A4,
                PartLayoutPolicy::ExtractedPart { part_index },
            ),
            Self::LetterPart { part_index } => (
                PaperSize::Letter,
                PartLayoutPolicy::ExtractedPart { part_index },
            ),
        };
        PrintConfig {
            paper_size,
            part_layout,
            ..PrintConfig::default()
        }
    }

    /// Build this preset with the publication title-page policy explicitly selected.
    pub fn config_with_title_page(self, title_page: bool) -> PrintConfig {
        let mut config = self.config();
        config.publication.title_page = title_page;
        config
    }

    /// Return the schema version for this preset data.
    pub const fn schema_version(self) -> u16 {
        PRINT_PRESET_SCHEMA_VERSION
    }
}
