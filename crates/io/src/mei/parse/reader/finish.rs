use super::*;

impl MeiReader {
    /// Settle what needs the whole document and hand over the score.
    pub(crate) fn finish(mut self) -> Result<Score, Error> {
        if self.note_count == 0
            || !self.score.parts[0]
                .staves
                .iter()
                .any(|staff| !staff.measures.is_empty())
        {
            return Err(Error::Empty);
        }
        // Before the control events, whose `@tstamp` may lie past the meter in a long bar.
        set_mei_irregular_lengths(&mut self.score.parts[0].staves, &self.irregular_measures);
        apply_mei_slurs(
            &mut self.score,
            &self.note.note_ids,
            self.control.pending_slurs,
        );
        for (start, end) in self.control.pending_ties {
            // `<tie>` control events (Verovio's form of @tie) set the note-level tie flags.
            // A tie from or to one note of a chord ties that pitch only.
            for (id, is_start) in [(start, true), (end, false)] {
                let id = id.trim_start_matches('#');
                if let Some(&location) = self.note.note_ids.get(id)
                    && let Some(note) = mei_note_mut(&mut self.score, location)
                {
                    match self.note.pitch_ids.get(id) {
                        Some(&index) if index < note.pitches.len() => {
                            let mut starts = note.pitch_tie_starts_or_uniform();
                            let mut ends = note.pitch_tie_ends_or_uniform();
                            if is_start {
                                starts[index] = true;
                            } else {
                                ends[index] = true;
                            }
                            note.set_pitch_ties(&starts, &ends);
                        }
                        _ if is_start => note.tie_start = true,
                        _ => note.tie_end = true,
                    }
                }
            }
        }
        apply_mei_ottavas(
            &mut self.score,
            &self.note.note_ids,
            self.control.pending_ottavas,
        );
        apply_mei_pedals(
            &mut self.score,
            &self.note.note_ids,
            self.control.pending_pedals,
        );
        apply_mei_control_events(
            &mut self.score,
            &self.note.note_ids,
            self.control.pending_dynams,
            self.control.pending_hairpins,
        );
        for (anchor, up) in self.control.pending_arpeggios {
            if let Some(location) = anchor.start(&self.score, &self.note.note_ids)
                && let Some(note) = mei_note_mut(&mut self.score, location)
            {
                note.arpeggiate = Some(up);
            }
        }
        for &(staff_index, line) in &self.percussion_clef_lines {
            if let Some(measure) = self.score.parts[0]
                .staves
                .get_mut(staff_index)
                .and_then(|staff| staff.measures.first_mut())
            {
                measure.clef_display =
                    Some(acorde_core::ClefDisplay::new("percussion", Some(line)));
            }
        }
        for (anchor, mark, inverted) in self.control.pending_marks {
            if let Some(location) = anchor.start(&self.score, &self.note.note_ids)
                && let Some(note) = mei_note_mut(&mut self.score, location)
            {
                push_articulation(note, mark);
                note.fermata_inverted |= inverted;
            }
        }
        // A common or cut meter sign is read once per bar but printed on every staff.
        if let Some((first, rest)) = self.score.parts[0].staves.split_first_mut() {
            for staff in rest {
                for (measure, source) in staff.measures.iter_mut().zip(&first.measures) {
                    measure.time_symbol = measure.time_symbol.or(source.time_symbol);
                }
            }
        }
        for measure_index in self.measure_changes {
            let Some((time, key, left, right)) = self.score.parts[0].staves[0]
                .measures
                .get(measure_index)
                .map(|measure| {
                    (
                        measure.time_sig.clone(),
                        measure.key_sig.clone(),
                        measure.barline_left.clone(),
                        measure.barline_right.clone(),
                    )
                })
            else {
                continue;
            };
            for staff in self.score.parts[0].staves.iter_mut().skip(1) {
                if let Some(measure) = staff.measures.get_mut(measure_index) {
                    if matches!(measure.barline_left, Barline::Normal) {
                        measure.barline_left = left.clone();
                    }
                    if matches!(measure.barline_right, Barline::Normal) {
                        measure.barline_right = right.clone();
                    }
                    if measure.time_sig.is_none()
                        && !self.staff_time_measures.contains(&measure_index)
                    {
                        measure.time_sig = time.clone();
                    }
                    if measure.key_sig.is_none()
                        && !self.staff_key_measures.contains(&measure_index)
                    {
                        measure.key_sig = key.clone();
                    }
                }
            }
        }
        // Every staff has its meters now: a bar that fills its own staff's meter is regular there.
        for &measure_index in &self.irregular_measures {
            for staff in &mut self.score.parts[0].staves {
                let meter = staff
                    .meter_at(measure_index, &self.score.settings.time_signature)
                    .total_beats();
                if let Some(measure) = staff.measures.get_mut(measure_index)
                    && measure
                        .actual_length
                        .and_then(|length| length.beats())
                        .is_some_and(|beats| (beats - meter).abs() < 1e-6)
                {
                    measure.actual_length = None;
                }
            }
        }
        apply_pending_harm_symbols(
            &mut self.score,
            &self.note.note_ids,
            self.harm.pending_harm_symbols,
        );
        for staff in &mut self.score.parts[0].staves {
            settle_mei_mid_clefs(staff);
        }
        if !self.title.trim().is_empty() {
            self.score.metadata.title = self.title.trim().to_string();
        }
        self.score.parts[0].staff_groups = self.layout.staff_groups;
        if let Some(root) = self.layout.layout_root.as_ref() {
            split_mei_parts(&mut self.score, root, &self.layout.staff_group_explicit);
        }
        // Endings belong to the whole score: every part's first staff carries them, as MusicXML
        // import gives them.
        let voltas: Vec<Option<acorde_core::VoltaBracket>> = self
            .score
            .parts
            .first()
            .and_then(|part| part.staves.first())
            .map(|staff| staff.measures.iter().map(|m| m.volta.clone()).collect())
            .unwrap_or_default();
        if voltas.iter().any(Option::is_some) {
            for part in self.score.parts.iter_mut().skip(1) {
                if let Some(staff) = part.staves.first_mut() {
                    for (measure, volta) in staff.measures.iter_mut().zip(&voltas) {
                        if measure.volta.is_none() {
                            measure.volta = volta.clone();
                        }
                    }
                }
            }
        }
        Ok(self.score)
    }
}
