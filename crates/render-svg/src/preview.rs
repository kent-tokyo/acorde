//! Small SVG previews of the opening measures of a score.
//!
//! A preview is meant for lists such as a song picker: it renders only the first few measures,
//! on one system, without score-level heading text, at a small staff size. It uses the same
//! renderer as [`render_svg`](crate::render_svg); only the input score is trimmed.

use acorde_core::{ObjectStyleTarget, Score};
use serde::{Deserialize, Serialize};

use crate::{RenderError, SvgRenderConfig, SvgRenderOptions, render_svg_with_config};

/// Largest number of measures a preview renders.
pub const MAX_PREVIEW_MEASURES: usize = 64;

/// Options for [`render_preview_svg`].
///
/// Every field has a default, so partial JSON such as `{"measures":2}` deserializes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct PreviewOptions {
    /// How many measures to render from the start of the score, `1..=64`. A pickup measure
    /// counts as one measure. Default: 4.
    pub measures: usize,
    /// SVG width in pixels. Default: 480.
    pub width: f32,
    /// Distance between adjacent staff lines in pixels. Default: 8.
    pub staff_size: f32,
    /// Measures per system. `None` (the default) puts every previewed measure on one system.
    pub measures_per_system: Option<usize>,
    /// Keep score-level text such as the title and composer. Default: `false`.
    pub show_title: bool,
    /// Emit the `data-*` note hooks used for click-to-position. Default: `false`.
    pub interactive: bool,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            measures: 4,
            width: 480.0,
            staff_size: 8.0,
            measures_per_system: None,
            show_title: false,
            interactive: false,
        }
    }
}

impl PreviewOptions {
    /// Default options that render the first `measures` measures.
    pub fn new(measures: usize) -> Self {
        Self {
            measures,
            ..Self::default()
        }
    }

    /// Set the SVG width in pixels.
    pub fn with_width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Set the distance between adjacent staff lines in pixels.
    pub fn with_staff_size(mut self, staff_size: f32) -> Self {
        self.staff_size = staff_size;
        self
    }

    /// Wrap the preview after this many measures per system.
    pub fn with_measures_per_system(mut self, measures_per_system: usize) -> Self {
        self.measures_per_system = Some(measures_per_system);
        self
    }

    /// Keep score-level text such as the title and composer.
    pub fn with_title(mut self, show_title: bool) -> Self {
        self.show_title = show_title;
        self
    }

    /// Emit the `data-*` note hooks used for click-to-position.
    pub fn with_interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }
}

/// Return a copy of `score` that keeps only its first `measures` measures.
///
/// Spanners and object style overrides that reach a removed measure are dropped, and linked
/// views are removed. Score-level text (title, composer, …) is removed unless `keep_texts` is set.
pub fn preview_score(score: &Score, measures: usize, keep_texts: bool) -> Score {
    let mut preview = score.clone();
    for part in &mut preview.parts {
        for staff in &mut part.staves {
            staff.measures.truncate(measures);
        }
    }
    preview
        .spanners
        .retain(|spanner| spanner.start.measure < measures && spanner.end.measure < measures);
    preview
        .object_style_overrides
        .retain(|style| match &style.target {
            ObjectStyleTarget::MeasureText { measure, .. } => *measure < measures,
            ObjectStyleTarget::Note { address } => address.measure < measures,
            ObjectStyleTarget::ScoreText { .. } => keep_texts,
            #[allow(unreachable_patterns)]
            _ => true,
        });
    if !keep_texts {
        preview.texts.clear();
    }
    preview.views.clear();
    preview
}

/// Render the first measures of `score` as a small, single-system SVG.
///
/// ```
/// use acorde_core::Score;
/// use acorde_render_svg::{PreviewOptions, render_preview_svg};
///
/// let score = Score::default();
/// let svg = render_preview_svg(&score, &PreviewOptions::new(2).with_width(320.0)).unwrap();
/// assert!(svg.starts_with("<svg"));
/// ```
pub fn render_preview_svg(score: &Score, options: &PreviewOptions) -> Result<String, RenderError> {
    if options.measures == 0 || options.measures > MAX_PREVIEW_MEASURES {
        return Err(RenderError::InvalidOptions {
            reason: format!("preview measures must be within 1..={MAX_PREVIEW_MEASURES}"),
        });
    }
    if options.measures_per_system == Some(0) {
        return Err(RenderError::InvalidOptions {
            reason: "preview measures_per_system must be at least 1".into(),
        });
    }
    let preview = preview_score(score, options.measures, options.show_title);
    let svg_options = SvgRenderOptions {
        width: options.width,
        staff_size: options.staff_size,
        measures_per_system: options.measures_per_system.unwrap_or(options.measures),
        interactive: options.interactive,
    };
    render_svg_with_config(&preview, &SvgRenderConfig::new(svg_options))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{NotationSpanner, NotationSpannerKind, NoteAddr};

    const TUNE: &str = "X:1\nT:Preview Title\nC:Someone\nM:4/4\nL:1/4\nK:G\n\
        G A B c | d e f g | a g f e | d c B A | G A B c | d e f g | a g f e | d4 |]";

    fn tune() -> Score {
        acorde_io::parse_abc(TUNE).unwrap()
    }

    fn addr(measure: usize) -> NoteAddr {
        NoteAddr {
            part: 0,
            staff: 0,
            measure,
            voice: 0,
            note: 0,
        }
    }

    #[test]
    fn preview_keeps_only_requested_measures() {
        let mut score = tune();
        score.spanners.push(NotationSpanner::new(
            "inside",
            NotationSpannerKind::Slur,
            addr(0),
            addr(1),
        ));
        score.spanners.push(NotationSpanner::new(
            "crossing",
            NotationSpannerKind::Slur,
            addr(1),
            addr(5),
        ));
        let preview = preview_score(&score, 2, false);
        assert_eq!(preview.parts[0].staves[0].measures.len(), 2);
        assert_eq!(preview.spanners.len(), 1);
        assert_eq!(preview.spanners[0].id, "inside");
        assert!(preview.texts.is_empty());
        assert_eq!(
            preview_score(&score, 99, true).parts[0].staves[0]
                .measures
                .len(),
            8
        );
    }

    #[test]
    fn preview_svg_is_one_small_system() {
        let svg = render_preview_svg(&tune(), &PreviewOptions::new(3)).unwrap();
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("1 systems"), "{svg}");
        assert!(svg.contains("width=\"480.00\""));
        assert!(!svg.contains("data-note-addr"));
        let full = crate::render_svg(&tune(), &SvgRenderOptions::default()).unwrap();
        assert!(svg.len() < full.len());
    }

    #[test]
    fn preview_can_wrap_and_be_interactive() {
        let options = PreviewOptions::new(4)
            .with_measures_per_system(2)
            .with_width(300.0)
            .with_staff_size(6.0)
            .with_title(true)
            .with_interactive(true);
        let svg = render_preview_svg(&tune(), &options).unwrap();
        assert!(svg.contains("2 systems"), "{svg}");
        assert!(svg.contains("data-note-addr"));
    }

    #[test]
    fn preview_rejects_bad_measure_counts() {
        let score = tune();
        for measures in [0, MAX_PREVIEW_MEASURES + 1] {
            assert!(matches!(
                render_preview_svg(&score, &PreviewOptions::new(measures)),
                Err(RenderError::InvalidOptions { .. })
            ));
        }
        assert!(matches!(
            render_preview_svg(&score, &PreviewOptions::new(2).with_measures_per_system(0)),
            Err(RenderError::InvalidOptions { .. })
        ));
    }

    #[test]
    fn preview_options_deserialize_from_partial_json() {
        let options: PreviewOptions = serde_json::from_str(r#"{"measures":2}"#).unwrap();
        assert_eq!(options, PreviewOptions::new(2));
    }
}
