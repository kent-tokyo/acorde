use super::*;

impl MscxReader {
    /// Settle what needs the whole document and hand over the score.
    pub(crate) fn finish(mut self) -> Result<Score, Error> {
        if self.element_count == 0 {
            return Err(Error::Xml("empty document".into()));
        }
        for measures in self.staff_measures.values_mut() {
            close_final_volta(measures);
        }

        let (mut score, staff_ids) = assemble_score(
            self.base_score,
            self.metadata,
            self.marks.score_texts,
            self.part.parts_meta,
            self.staff_measures,
            self.staff_clefs,
            StaffAssemblyData {
                tablature: self.staff_tablature,
                presentation_lines: self.staff_presentation_lines,
                transpose: self.part.staff_transpose,
                order: self.score_staff_order,
            },
        )?;
        complete_staff_marks(&mut score);
        // MuseScore beams by the metre and writes `BeamMode` only for the exceptions.
        score.apply_auto_beams_to_unmarked();
        apply_title_frame(&mut score.metadata, self.marks.title_frame);
        for (part, ids) in score.parts.iter_mut().zip(&staff_ids) {
            for (staff, id) in part.staves.iter_mut().zip(ids) {
                if self.tab_clef_staves.contains(id)
                    && let Some(first) = staff.measures.first_mut()
                {
                    first.clef_display = Some(acorde_core::ClefDisplay::new("TAB", Some(5)));
                }
            }
        }
        if let Some(bpm) = staff_ids
            .first()
            .and_then(|ids| ids.first())
            .and_then(|id| self.measure.hidden_opening_tempos.get(id))
        {
            score.settings.tempo_bpm = *bpm;
        }
        resolve_cross_voice_slurs(&mut score, &staff_ids, self.spanner.cross_voice_slurs);
        resolve_text_lines(&mut score, &staff_ids, self.spanner.text_lines);
        if self.create_multi_measure_rests {
            mark_multi_measure_rests(&mut score);
        }
        Ok(score)
    }
}

/// The first frame's titles are what the page prints, so they take precedence over the
/// `metaTag` values, which in a new MuseScore file still hold placeholders.
fn apply_title_frame(metadata: &mut acorde_core::ScoreMetadata, frame: TitleFrame) {
    if !frame.title.is_empty() {
        let placeholder = metadata.title.eq_ignore_ascii_case("untitled score")
            || metadata.title == acorde_core::ScoreMetadata::default().title
            || metadata.title.trim().is_empty();
        if placeholder {
            metadata.title = frame.title.join(" ").replace('\n', " ");
        }
        metadata.print_title = frame.title.join("\n");
    }
    if !frame.subtitle.is_empty() {
        metadata.print_subtitle = frame.subtitle.join("\n");
    }
    if !frame.composer.is_empty() {
        metadata.composer = frame.composer.join("\n");
    }
    if !frame.lyricist.is_empty() {
        metadata.lyricist = frame.lyricist.join("\n");
    }
}
