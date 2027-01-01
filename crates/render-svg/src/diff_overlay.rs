//! Boxes over chosen notes, for showing analysis evidence or the differences between scores.
//!
//! The box is centred on the note's anchor, so on a chord it marks the anchor notehead. Each kind
//! has its own line style as well as its own colour. The underlying engraving is unchanged.

use std::fmt::Write as _;

use acorde_core::{MusicalChange, MusicalChangeKind, NoteAddr, Score};
use acorde_layout::LayoutConfig;
use serde::{Deserialize, Serialize};

use crate::{
    RenderError, SvgRenderOptions, compute_layout, render, render_svg_metadata,
    render_svg_with_layout,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum HighlightKind {
    /// Notes referred to by an explanation.
    #[default]
    Focus,
    Added,
    Removed,
    Modified,
}

impl HighlightKind {
    /// `(colour, dash pattern, class suffix)`.
    fn style(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Focus => ("#1f6feb", "none", "focus"),
            Self::Added => ("#1a7f37", "none", "added"),
            Self::Removed => ("#cf222e", "6 3", "removed"),
            Self::Modified => ("#bc4c00", "2 2", "modified"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Highlight {
    pub note: NoteAddr,
    #[serde(default)]
    pub kind: HighlightKind,
    /// Tooltip text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl Highlight {
    pub fn new(note: NoteAddr, kind: HighlightKind) -> Self {
        Self {
            note,
            kind,
            label: None,
        }
    }
}

/// Highlights for one side of a comparison: removed and changed notes on the reference score, or
/// added and changed notes on the current one.
pub fn diff_highlights(changes: &[MusicalChange], reference_side: bool) -> Vec<Highlight> {
    changes
        .iter()
        .filter_map(|change| {
            let note = if reference_side {
                change.reference.clone()
            } else {
                change.current.clone()
            }?;
            let kind = match change.kind {
                MusicalChangeKind::Added => HighlightKind::Added,
                MusicalChangeKind::Removed => HighlightKind::Removed,
                _ => HighlightKind::Modified,
            };
            let mut highlight = Highlight::new(note, kind);
            if !change.changed_fields.is_empty() {
                highlight.label = Some(change.changed_fields.join(", "));
            }
            Some(highlight)
        })
        .collect()
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// [`render_svg`](crate::render_svg) with a box over each highlighted note. Without highlights the
/// output is the same as `render_svg`. A highlight whose note is not drawn is skipped.
pub fn render_svg_with_highlights(
    score: &Score,
    options: &SvgRenderOptions,
    highlights: &[Highlight],
) -> Result<String, RenderError> {
    let layout = compute_layout(
        score,
        &LayoutConfig {
            measures_per_row: render::lyric_fitting_measures_per_system(score, options),
            ..Default::default()
        },
    );
    let mut svg = render_svg_with_layout(score, &layout, options)?;
    if highlights.is_empty() {
        return Ok(svg);
    }
    let metadata = render_svg_metadata(score, &layout, options)?;
    let mut boxes = String::new();
    for highlight in highlights {
        let a = &highlight.note;
        let Some(bounds) = metadata.address_bounds.iter().find(|b| {
            (b.part, b.staff, b.measure, b.voice, b.note)
                == (a.part, a.staff, a.measure, a.voice, a.note)
        }) else {
            continue;
        };
        let (colour, dash, class) = highlight.kind.style();
        let _ = write!(
            boxes,
            r#"<rect class="acorde-highlight acorde-highlight-{class}" data-note-addr="{}:{}:{}:{}:{}" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="3" fill="{colour}" fill-opacity="0.18" stroke="{colour}" stroke-width="2" stroke-dasharray="{dash}">"#,
            a.part,
            a.staff,
            a.measure,
            a.voice,
            a.note,
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
        );
        if let Some(label) = &highlight.label {
            let _ = write!(boxes, "<title>{}</title>", escape(label));
        }
        boxes.push_str("</rect>");
    }
    if let Some(end) = svg.rfind("</svg>") {
        svg.insert_str(end, &boxes);
    }
    Ok(svg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acorde_core::{Duration, Note, Pitch};

    fn score() -> Score {
        let mut score = Score::new("overlay", 120, 4, 4, 0, 1);
        score.parts[0].staves[0].measures[0].voices[0] = [60, 62, 64, 65]
            .map(|midi| Note::new(Pitch::from_midi(midi, false), Duration::Quarter))
            .into();
        score
    }

    fn address(note: usize) -> NoteAddr {
        NoteAddr {
            part: 0,
            staff: 0,
            measure: 0,
            voice: 0,
            note,
        }
    }

    #[test]
    fn highlights_are_added_without_changing_the_engraving() {
        let (score, options) = (score(), SvgRenderOptions::default());
        let plain = crate::render_svg(&score, &options).unwrap();
        assert_eq!(
            render_svg_with_highlights(&score, &options, &[]).unwrap(),
            plain
        );
        let mut marked = Highlight::new(address(1), HighlightKind::Removed);
        marked.label = Some("a<b".into());
        let missing = Highlight::new(address(9), HighlightKind::Focus);
        let svg = render_svg_with_highlights(&score, &options, &[marked, missing]).unwrap();
        assert_eq!(svg.matches("acorde-highlight-removed").count(), 1);
        assert_eq!(svg.matches("<rect class=\"acorde-highlight").count(), 1);
        assert!(svg.contains("<title>a&lt;b</title>"));
        let start = svg.find("<rect class=\"acorde-highlight").unwrap();
        let end = svg.rfind("</svg>").unwrap();
        assert_eq!(format!("{}{}", &svg[..start], &svg[end..]), plain);
    }
}
