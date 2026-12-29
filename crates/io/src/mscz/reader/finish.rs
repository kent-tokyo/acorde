use super::*;

impl MscxReader {
    /// Settle what needs the whole document and hand over the score.
    pub(crate) fn finish(mut self) -> Result<Score, Error> {
        if self.element_count == 0 {
            return Err(Error::Xml("empty document".into()));
        }
        for (id, measures) in self.staff_measures.iter_mut() {
            close_final_volta(measures);
            for &index in &self.system_lock_breaks {
                if let Some(measure) = measures.get_mut(index) {
                    measure.system_break = true;
                }
            }
            // MuseScore ends a score with a final barline unless the bar says otherwise.
            if self.measure.last_barline_written.get(id) == Some(&false)
                && let Some(last) = measures.last_mut()
                && last.barline_right == Barline::Normal
            {
                last.barline_right = Barline::Final;
            }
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
        hide_lone_instrument_name(&mut score, self.marks.hide_lone_instrument_name);
        beam_common_time_eighths(&mut score);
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

/// MuseScore does not print the name of a score's only instrument.
fn hide_lone_instrument_name(score: &mut Score, hide: bool) {
    if hide && let [part] = score.parts.as_mut_slice() {
        part.name_hidden = true;
        part.short_name_hidden = true;
    }
}

/// MuseScore beams four plain eighths across a half bar of 4/4, where the metre-based
/// grouping of [`Score::apply_auto_beams`] stops at each beat.
fn beam_common_time_eighths(score: &mut Score) {
    let default_meter = score.settings.time_signature.clone();
    for part in &mut score.parts {
        for staff in &mut part.staves {
            let mut meter = default_meter.clone();
            for measure in &mut staff.measures {
                if let Some(change) = &measure.time_sig {
                    meter = change.clone();
                }
                if (meter.numerator, meter.denominator) != (4, 4) {
                    continue;
                }
                for voice in &mut measure.voices {
                    beam_half_bars(voice);
                }
            }
        }
    }
}

fn beam_half_bars(voice: &mut [Note]) {
    let mut starts = Vec::with_capacity(voice.len());
    let mut position = 0.0;
    for note in voice.iter() {
        starts.push(position);
        if !note.is_grace {
            position += note.beats();
        }
    }
    for half in [0.0, 2.0] {
        let Some(first) = voice
            .iter()
            .enumerate()
            .position(|(index, note)| !note.is_grace && (starts[index] - half).abs() < 1e-9)
        else {
            continue;
        };
        let Some(group) = voice.get_mut(first..first + 4) else {
            continue;
        };
        if group.iter().all(|note| {
            !note.is_rest
                && !note.is_grace
                && !note.is_cue
                && !note.hidden
                && !note.explicit_unbeamed
                && note.beam == BeamState::None
                && note.duration == Duration::Eighth
                && note.dot_count == 0
                && note.tuplet.is_none()
        }) {
            group[0].beam = BeamState::Begin;
            group[1].beam = BeamState::Continue;
            group[2].beam = BeamState::Continue;
            group[3].beam = BeamState::End;
        }
    }
}
