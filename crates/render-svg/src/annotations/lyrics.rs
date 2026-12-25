use super::*;

/// One syllable and where its verse line lies.
struct Syllable<'a> {
    lyric: &'a acorde_core::Lyric,
    class: &'static str,
    key: String,
    /// Lines below (or, set above the staff, over) verse 1.
    verse_offset: f32,
}

impl<'a> BarAnnotations<'a> {
    pub(super) fn push_lyrics(&self, collected: &mut Collected<'a>, placed: &PlacedNote<'a>) {
        let &BarAnnotations {
            part,
            staff,
            measure_idx,
            space,
            lyric_ascent_u,
            ..
        } = self;
        let &PlacedNote {
            note,
            voice_idx,
            note_idx,
            band,
            bottom: note_bottom,
            ..
        } = placed;
        // Verse 1 of the lyrics sits on one line below the staff (lower only when a note
        // reaches below it), with dynamics under a lyric line moved above the staff.
        // The baseline leaves 1.8 spaces under the staff and 0.6 under the lowest note above
        // the lyric's cap height.
        let lyric_baseline = band.lyric_baseline_y.unwrap_or_else(|| {
            (band.bottom_y + (1.8 + lyric_ascent_u) * space)
                .max(note_bottom + (0.6 + lyric_ascent_u) * space)
        });
        let key = format!("lyric:{part}:{staff}:{measure_idx}:{voice_idx}:{note_idx}");
        if let Some(lyric) = &note.lyric {
            let syllable = Syllable {
                lyric,
                class: "acorde-lyric",
                key: key.clone(),
                verse_offset: 0.0,
            };
            self.push_syllable(collected, placed, syllable, lyric_baseline);
        }
        // Verse n sits (n - 1) lyric lines below verse 1, so each verse keeps one line
        // across notes even when an earlier verse is absent on a note.
        for entry in &note.additional_lyrics {
            let syllable = Syllable {
                lyric: &entry.lyric,
                class: "acorde-lyric-verse",
                key: format!("{key}:verse{}", entry.verse),
                verse_offset: crate::render::lyric_verse_spacing_u() * f32::from(entry.verse - 1),
            };
            self.push_syllable(collected, placed, syllable, lyric_baseline);
        }
    }

    fn push_syllable(
        &self,
        collected: &mut Collected<'a>,
        placed: &PlacedNote<'a>,
        syllable: Syllable<'_>,
        lyric_baseline: f32,
    ) {
        let &BarAnnotations {
            space,
            lyric_font_size_u,
            lyric_char_width_u,
            lyric_ascent_u,
            ..
        } = self;
        let &PlacedNote { x, band, .. } = placed;
        let Syllable {
            lyric,
            class,
            key,
            verse_offset,
        } = syllable;
        let text = lyric.text.clone();
        collected.annotations.push(SemanticAnnotation::Text {
            class,
            text: text.clone(),
            x,
            italic: false,
        });
        let width =
            crate::render::lyric_collision_width_with_char_width_u(&text, lyric_char_width_u)
                * space;
        let above = lyric.placement_above == Some(true) && crate::render::measured_print_active();
        let mut value = GlyphPlacement::default();
        value.resource_key = key;
        value.metrics = {
            let mut value = GlyphMetrics::default();
            value.advance_mm = 0.0;
            value.left_mm = -width / 2.0;
            value.top_mm = -lyric_ascent_u * space;
            value.width_mm = width;
            value.height_mm = (lyric_ascent_u + 0.25 * lyric_font_size_u) * space;
            value
        };
        value.x_mm = x;
        value.y_mm = if above {
            band.lyric_above_baseline_y
                .unwrap_or(band.top_y - 8.0 * space)
                - verse_offset * space
        } else {
            lyric_baseline + verse_offset * space
        };
        value.priority = 1;
        collected.owner.push(
            value,
            GlyphCollisionClass::Annotation,
            if above {
                GlyphCollisionDirection::Up
            } else {
                GlyphCollisionDirection::Down
            },
        );
    }
}
