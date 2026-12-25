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
