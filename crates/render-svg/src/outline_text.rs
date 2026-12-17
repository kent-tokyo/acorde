//! Turn generated SVG text into the exact font outlines measured by the print pass.

use crate::{FontMetricsError, TextFont};
use std::fmt::Write as _;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum OutlineTextError {
    #[error("generated page XML is invalid: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("text outline failed: {0}")]
    Font(#[from] FontMetricsError),
    #[error("generated SVG text has unsupported {attribute}")]
    Unsupported { attribute: &'static str },
    #[error("generated SVG text contains non-finite or invalid coordinates")]
    Geometry,
    #[error("outlined page exceeds 16 MiB")]
    PageTooLarge,
}

fn number(node: roxmltree::Node<'_, '_>, attribute: &str) -> Result<f32, OutlineTextError> {
    let value = node
        .attribute(attribute)
        .ok_or(OutlineTextError::Geometry)?
        .parse::<f32>()
        .map_err(|_| OutlineTextError::Geometry)?;
    if !value.is_finite() {
        return Err(OutlineTextError::Geometry);
    }
    Ok(value)
}

pub(crate) fn outline_page_text(
    svg: &str,
    font: &TextFont<'_>,
) -> Result<String, OutlineTextError> {
    if svg.len() > 16 * 1024 * 1024 {
        return Err(OutlineTextError::PageTooLarge);
    }
    let document = roxmltree::Document::parse(svg)?;
    let mut output = String::with_capacity(svg.len());
    let mut cursor = 0;
    for node in document.descendants().filter(|n| n.has_tag_name("text")) {
        if node.children().any(|child| child.is_element()) {
            return Err(OutlineTextError::Unsupported {
                attribute: "nested text markup",
            });
        }
        let text = node.text().unwrap_or("");
        let x = number(node, "x")?;
        let y = number(node, "y")?;
        let size = number(node, "font-size")?;
        let metrics = font.measure(text, size)?;
        let (advance, tracking, x_scale) = if node.attribute("textLength").is_some() {
            let target = number(node, "textLength")?;
            if target <= 0.0 {
                return Err(OutlineTextError::Geometry);
            }
            match node.attribute("lengthAdjust").unwrap_or("spacing") {
                "spacing" if metrics.cluster_count > 1 => (
                    target,
                    (target - metrics.advance_mm) / (metrics.cluster_count - 1) as f32,
                    1.0,
                ),
                "spacing" => (metrics.advance_mm, 0.0, 1.0),
                "spacingAndGlyphs" if metrics.advance_mm > 0.0 => {
                    (target, 0.0, target / metrics.advance_mm)
                }
                _ => {
                    return Err(OutlineTextError::Unsupported {
                        attribute: "lengthAdjust",
                    });
                }
            }
        } else {
            (metrics.advance_mm, 0.0, 1.0)
        };
        let path = font.outline_with_tracking(text, size, tracking)?;
        let offset = match node.attribute("text-anchor").unwrap_or("start") {
            "start" => 0.0,
            "middle" => advance / 2.0,
            "end" => advance,
            _ => {
                return Err(OutlineTextError::Unsupported {
                    attribute: "text-anchor",
                });
            }
        };
        let slant = match node.attribute("font-style").unwrap_or("normal") {
            "normal" => 0.0,
            "italic" | "oblique" => -0.212_556_56,
            _ => {
                return Err(OutlineTextError::Unsupported {
                    attribute: "font-style",
                });
            }
        };
        let weight = match node.attribute("font-weight").unwrap_or("normal") {
            "normal" | "400" => 0.0,
            "bold" | "700" => size * 0.025,
            _ => {
                return Err(OutlineTextError::Unsupported {
                    attribute: "font-weight",
                });
            }
        };
        let range = node.range();
        output.push_str(&svg[cursor..range.start]);
        let _ = write!(
            output,
            "<g data-acorde-outlined-text=\"true\" data-text=\"{}\" data-font-size=\"{size}\" data-text-advance=\"{}\"",
            crate::render::escape_xml(text),
            advance
        );
        for attribute in node.attributes() {
            if !matches!(
                attribute.name(),
                "x" | "y"
                    | "font-size"
                    | "font-family"
                    | "font-style"
                    | "font-weight"
                    | "text-anchor"
                    | "textLength"
                    | "lengthAdjust"
            ) {
                let _ = write!(
                    output,
                    " {}=\"{}\"",
                    attribute.name(),
                    crate::render::escape_xml(attribute.value())
                );
            }
        }
        if let Some(shape @ ("rectangle" | "square")) = node.attribute("data-acorde-enclosure") {
            let (left, top, right, bottom) = crate::font_metrics::text_enclosure_bounds(
                &metrics,
                size,
                slant,
                shape == "square",
                0.16,
            );
            let left = x - offset + left;
            let right = x - offset + right;
            let height = bottom - top;
            let top = y + top;
            let _ = write!(
                output,
                "><title>{}</title><rect class=\"acorde-text-enclosure\" x=\"{left}\" y=\"{top}\" width=\"{}\" height=\"{height}\" fill=\"none\" stroke=\"black\" stroke-width=\"{}\"/><path d=\"{path}\" transform=\"matrix({x_scale} 0 {slant} 1 {} {y})\"",
                crate::render::escape_xml(text),
                right - left,
                size * 0.04,
                x - offset
            );
        } else {
            let _ = write!(
                output,
                "><title>{}</title><path d=\"{path}\" transform=\"matrix({x_scale} 0 {slant} 1 {} {y})\"",
                crate::render::escape_xml(text),
                x - offset
            );
        }
        if weight > 0.0 {
            let _ = write!(
                output,
                " stroke=\"black\" stroke-width=\"{weight}\" stroke-linejoin=\"round\""
            );
        }
        output.push_str("/></g>");
        cursor = range.end;
        if output.len() > 16 * 1024 * 1024 {
            return Err(OutlineTextError::PageTooLarge);
        }
    }
    output.push_str(&svg[cursor..]);
    if output.len() > 16 * 1024 * 1024 {
        return Err(OutlineTextError::PageTooLarge);
    }
    // Outlined pages are kept for the whole engraving and returned; drop the growth slack.
    output.shrink_to_fit();
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT: &[u8] = include_bytes!("../tests/fixtures/Tuffy.ttf");

    fn page(text_attributes: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><text x="10" y="20" font-size="4" {text_attributes}>Allegro</text></svg>"#
        )
    }

    fn transform(svg: &str) -> String {
        let start = svg
            .find("transform=\"matrix(")
            .expect("outlined text has a transform")
            + 18;
        svg[start..start + svg[start..].find(')').unwrap()].to_string()
    }

    #[test]
    fn text_length_anchor_slant_and_weight_become_the_outline_transform() {
        let font = TextFont::new(FONT, 0).unwrap();
        let natural = outline_page_text(&page(""), &font).unwrap();
        let advance: f32 = natural
            .split("data-text-advance=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .and_then(|value| value.parse().ok())
            .unwrap();
        assert!(advance > 0.0);
        assert!(!natural.contains("<text"));
        assert_eq!(transform(&natural), "1 0 0 1 10 20");

        // Stretching glyphs scales x; spacing keeps the glyph scale and reports the target.
        let target = advance * 2.0;
        let stretched = outline_page_text(
            &page(&format!(
                r#"textLength="{target}" lengthAdjust="spacingAndGlyphs""#
            )),
            &font,
        )
        .unwrap();
        assert!(transform(&stretched).starts_with("2 0 0 1 "), "{stretched}");
        let spaced = outline_page_text(&page(&format!(r#"textLength="{target}""#)), &font).unwrap();
        assert!(spaced.contains(&format!("data-text-advance=\"{target}\"")));
        assert!(transform(&spaced).starts_with("1 0 0 1 "));

        // An end anchor moves the outline left by its advance; italic shears; bold strokes.
        let anchored = outline_page_text(
            &page(r#"text-anchor="end" font-style="italic" font-weight="700""#),
            &font,
        )
        .unwrap();
        let parts: Vec<f32> = transform(&anchored)
            .split(' ')
            .map(|value| value.parse().unwrap())
            .collect();
        assert!(parts[2] < 0.0, "italic shears the outline");
        assert!((parts[4] - (10.0 - advance)).abs() < 1e-4);
        assert!(anchored.contains("stroke-width=\"0.1\""), "{anchored}");
        let middle = outline_page_text(&page(r#"text-anchor="middle""#), &font).unwrap();
        assert!(
            (transform(&middle)
                .split(' ')
                .nth(4)
                .unwrap()
                .parse::<f32>()
                .unwrap()
                - (10.0 - advance / 2.0))
                .abs()
                < 1e-4
        );
    }

    #[test]
    fn text_the_print_pass_cannot_outline_exactly_is_refused() {
        let font = TextFont::new(FONT, 0).unwrap();
        for (attributes, expected) in [
            (r#"text-anchor="inherit""#, Some("text-anchor")),
            (r#"font-style="backslant""#, Some("font-style")),
            (r#"font-weight="300""#, Some("font-weight")),
            (
                r#"textLength="20" lengthAdjust="squeeze""#,
                Some("lengthAdjust"),
            ),
            (r#"textLength="0""#, None),
            (r#"textLength="wide""#, None),
        ] {
            match (outline_page_text(&page(attributes), &font), expected) {
                (Err(OutlineTextError::Unsupported { attribute }), Some(name)) => {
                    assert_eq!(attribute, name)
                }
                (Err(OutlineTextError::Geometry), None) => {}
                (other, _) => panic!("{attributes}: {other:?}"),
            }
        }
        let nested = r#"<svg xmlns="http://www.w3.org/2000/svg"><text x="1" y="1" font-size="4"><tspan>a</tspan></text></svg>"#;
        assert!(matches!(
            outline_page_text(nested, &font),
            Err(OutlineTextError::Unsupported {
                attribute: "nested text markup"
            })
        ));
        let huge = format!("<svg>{}</svg>", " ".repeat(16 * 1024 * 1024));
        assert!(matches!(
            outline_page_text(&huge, &font),
            Err(OutlineTextError::PageTooLarge)
        ));
    }
}
