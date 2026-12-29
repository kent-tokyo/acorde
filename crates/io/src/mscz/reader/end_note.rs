use super::*;

impl MscxReader {
    /// `"Note" if self.note.in_note_elem`
    pub(super) fn end_note(&mut self) -> Result<(), Error> {
        // A transposing staff keeps written pitches: the concert pitch moved by
        // the instrument's interval, spelled by `tpc2` when present.
        let transpose = self
            .measure
            .current_staff_id
            .and_then(|id| self.part.staff_transpose.get(&id))
            .copied()
            .unwrap_or(0);
        let pitch = if transpose == 0 {
            tpc_midi_to_pitch(self.note.note_tpc, self.note.note_midi)
        } else {
            let written = self.note.note_midi - i32::from(transpose);
            match self.note.note_tpc2 {
                Some(tpc2) => tpc_midi_to_pitch(tpc2, written),
                // Without one, move the concert spelling by the interval on the circle
                // of fifths, which leaves an octave transposition's spelling alone.
                None => {
                    let fifths = (-i32::from(transpose) * 7 + 5).rem_euclid(12) - 5;
                    tpc_midi_to_pitch(self.note.note_tpc + fifths, written)
                }
            }
        };
        self.chord.chord_pitches.push(Pitch::with_microtone(
            pitch.step,
            pitch.octave,
            pitch.alter,
            self.note.note_microtone_cents,
        ));
        if let (Some(string), Some(fret)) = (self.note.note_tab_string, self.note.note_tab_fret) {
            self.chord
                .chord_tab_positions
                .push(TabPosition { string, fret });
        }
        self.chord.chord_tie_starts.push(self.note.note_tie_start);
        self.chord
            .chord_accidentals
            .push(self.note.note_accidental_display);
        self.chord.chord_ghosts.push(self.note.note_ghost);
        self.chord
            .chord_pitch_fingerings
            .push(self.note.note_fingerings.first().copied());
        self.chord
            .chord_fingerings
            .extend(self.note.note_fingerings.iter().copied());
        self.chord
            .chord_fingering_offsets
            .extend(self.note.note_fingering_offsets.iter().copied());
        if let Some(string) = self.note.note_string_number.take() {
            self.chord.chord_string_number = Some(string);
        }
        self.chord.chord_tie_ends.push(self.note.note_tie_end);
        self.chord
            .chord_partial_incoming
            .push(self.note.note_partial_incoming);
        self.chord
            .chord_tie_sources
            .push(self.note.note_tie_source.take());
        self.chord.chord_notes_hidden += usize::from(self.note.note_hidden);
        self.note.in_note_elem = false;
        Ok(())
    }

    /// `"Chord" if self.chord.in_chord`
    pub(super) fn end_chord(&mut self) -> Result<(), Error> {
        let dur = self
            .chord
            .chord_duration
            .clone()
            .unwrap_or(Duration::Quarter);
        if !self.chord.chord_pitches.is_empty() {
            let mut note = Note::new(self.chord.chord_pitches[0].clone(), dur);
            note.dot_count = self.chord.chord_dots;
            if std::mem::take(&mut self.chord.pending_fermata) {
                note.articulations.push(Articulation::Fermata);
                note.fermata_inverted = self.chord.fermata_inverted;
            }
            note.marcato_down = std::mem::take(&mut self.chord.marcato_down);
            note.detached_legato = std::mem::take(&mut self.chord.detached_legato);
            note.tie_start = self.chord.chord_tie_start;
            (note.glissando_start, note.glissando_end) = self.spanner.chord_glissando;
            note.tie_end = self.chord.chord_tie_end;
            note.slur_start = self.spanner.chord_slur_start;
            note.slur_end = self.spanner.chord_slur_end;
            note.pitches = self.chord.chord_pitches.clone();
            note.set_pitch_ties(&self.chord.chord_tie_starts, &self.chord.chord_tie_ends);
            if self.chord.chord_partial_incoming.contains(&true) {
                note.pitch_incoming_partial_ties = self.chord.chord_partial_incoming.clone();
            }
            if self.chord.chord_tie_sources.iter().any(Option::is_some) {
                note.pitch_tie_sources = self.chord.chord_tie_sources.clone();
            }
            if self
                .chord
                .chord_accidentals
                .iter()
                .any(|display| *display != AccidentalDisplay::Auto)
            {
                note.pitch_accidentals = self.chord.chord_accidentals.clone();
            }
            if self.chord.chord_ghosts.contains(&true) {
                note.pitch_parentheses = self.chord.chord_ghosts.clone();
            }
            note.tab_positions = self.chord.chord_tab_positions.clone();
            note.tab_position = note.tab_positions.first().cloned();
            // On a tablature staff the string comes with the fret position.
            if note.tab_positions.is_empty() {
                note.string_number = self.chord.chord_string_number;
            }
            note.fingerings = self.chord.chord_fingerings.clone();
            if self
                .chord
                .chord_fingering_offsets
                .iter()
                .any(Option::is_some)
            {
                note.fingering_offsets = self.chord.chord_fingering_offsets.clone();
            }
            note.fingering = note.fingerings.first().copied();
            if self.chord.chord_pitches.len() > 1
                && self
                    .chord
                    .chord_pitch_fingerings
                    .iter()
                    .any(Option::is_some)
            {
                note.pitch_fingerings = self.chord.chord_pitch_fingerings.clone();
            }
            note.guitar_technique = self.note.note_technique.clone();
            note.tuplet = self.chord.current_tuplet.clone();
            note.is_grace = self.chord.chord_is_grace;
            note.grace_slash = self.chord.chord_grace_slash;
            note.arpeggiate = self.chord.chord_arpeggiate;
            note.hidden = self.chord.chord_notes_hidden == self.chord.chord_pitches.len();
            // Held as the target's score-wide staff id until the part's staves
            // are known (`assemble_score` maps it to an index in the part).
            note.cross_staff = self
                .measure
                .current_staff_id
                .and_then(|id| i64::try_from(id).ok())
                .map(|id| id + self.chord.chord_staff_move)
                .filter(|_| self.chord.chord_staff_move != 0)
                .and_then(|target| usize::try_from(target).ok())
                .map(|target_staff| acorde_core::CrossStaff {
                    target_staff,
                    target_voice: None,
                });
            note.stem_up = self.chord.chord_stem_up;
            note.beam = self.chord.chord_beam;
            note.explicit_unbeamed = self.chord.chord_explicit_unbeamed;
            note.note_head = self.note.note_head.clone();
            note.chord_symbol = self.marks.pending_chord_symbol.take();
            if let Some(level) = self.chord.chord_tremolo {
                if self.chord.chord_tremolo_pair {
                    note.tremolo_pair = Some("start".into());
                }
                note.articulations.push(Articulation::Tremolo(level));
            }
            note.articulations
                .extend(self.chord.chord_articulations.iter().cloned());
            if let Some(dyn_val) = self.marks.pending_dynamic.take() {
                note.dynamic = Some(dyn_val);
                note.dynamic_offset = self.marks.pending_dynamic_offset.take();
            }
            crate::assign_note_verses(&mut note, std::mem::take(&mut self.marks.chord_lyrics));
            let v = self.chord.chord_voice.min(3);
            if !note.is_grace {
                if let Some((kind, above)) = self.spanner.pending_hairpin[v].take() {
                    note.hairpin_start = Some(kind);
                    note.hairpin_above = above;
                }
                note.pedal_start |= std::mem::take(&mut self.spanner.pending_pedal[v]);
                if let Some(kind) = self.spanner.pending_ottava[v].take() {
                    note.ottava_start = Some(kind);
                }
                note.slur_start |= std::mem::take(&mut self.spanner.pending_slur[v]);
                if std::mem::take(&mut self.spanner.pending_trill[v]) {
                    note.trill_line_start = true;
                    if !note.articulations.contains(&Articulation::Trill) {
                        note.articulations.push(Articulation::Trill);
                    }
                }
            }
            let staff_id = self.measure.current_staff_id.unwrap_or(1);
            let measure = self.staff_measures.get(&staff_id).map_or(0, Vec::len);
            if self.measure.backward_event_onset.is_some() {
                // Moved to another voice once the bar closes, so a
                // cross-voice slur from it cannot be located here.
                self.spanner.chord_cross_slurs.clear();
            }
            for location in self.spanner.chord_cross_slurs.drain(..) {
                self.spanner.cross_voice_slurs.push(CrossVoiceSlur {
                    staff_id,
                    measure,
                    voice: v,
                    note: self.measure.cur_voices[v].len(),
                    location,
                });
            }
            if let Some(onset) = self.measure.backward_event_onset.take() {
                let length = mscx_event_whole_fraction(&note)?;
                self.measure.backward_events.push((onset, note));
                advance_mscx_backward_cursor(
                    &mut self.measure.cur_voices[self.measure.measure_voice_index.min(3)],
                    &mut self.measure.voice_backward,
                    length,
                )?;
                self.measure.voice_has_backward_location = self.measure.voice_backward.0 != 0;
                if !self.measure.voice_has_backward_location {
                    self.measure.backward_base = None;
                }
                self.measure.voice_backward_beats = self.measure.voice_backward.0 as f64 * 4.0
                    / self.measure.voice_backward.1 as f64;
            } else {
                self.measure.cur_voices[v].push(note);
            }
        }
        self.measure.backward_event_onset = None;
        self.chord.in_chord = false;
        Ok(())
    }

    /// `"Rest" if self.chord.in_rest_elem`
    pub(super) fn end_rest(&mut self) -> Result<(), Error> {
        let dur = self
            .chord
            .chord_duration
            .clone()
            .unwrap_or(Duration::Quarter);
        let mut rest = Note::rest(dur);
        rest.dot_count = self.chord.chord_dots;
        rest.tuplet = self.chord.current_tuplet.clone();
        if std::mem::take(&mut self.chord.pending_fermata) {
            rest.articulations.push(Articulation::Fermata);
            rest.fermata_inverted = self.chord.fermata_inverted;
        }
        rest.hidden = self.chord.rest_hidden;
        // A dynamic stands at its own position, also when a rest stands there.
        rest.dynamic = self.marks.pending_dynamic.take();
        rest.dynamic_offset = self.marks.pending_dynamic_offset.take();
        rest.chord_symbol = self.marks.pending_chord_symbol.take();
        rest.slur_start = std::mem::take(&mut self.spanner.chord_slur_start);
        rest.slur_end = std::mem::take(&mut self.spanner.chord_slur_end);
        // Treble-relative here; `complete_staff_marks` moves it into the staff's clef.
        rest.rest_display = self
            .chord
            .rest_offset_y
            .take()
            .filter(|y| y.abs() >= 0.25 && y.abs() <= 16.0)
            .map(|y| pitch_at_step(34 - (2.0 * y).round() as i16));
        let v = self.chord.chord_voice.min(3);
        // Lines may start on a rest (a hairpin under a rest before the entry).
        if let Some((kind, above)) = self.spanner.pending_hairpin[v].take() {
            rest.hairpin_start = Some(kind);
            rest.hairpin_above = above;
        }
        rest.pedal_start = std::mem::take(&mut self.spanner.pending_pedal[v]);
        rest.ottava_start = self.spanner.pending_ottava[v].take();
        if let Some(onset) = self.measure.backward_event_onset.take() {
            let length = mscx_event_whole_fraction(&rest)?;
            self.measure.backward_events.push((onset, rest));
            advance_mscx_backward_cursor(
                &mut self.measure.cur_voices[self.measure.measure_voice_index.min(3)],
                &mut self.measure.voice_backward,
                length,
            )?;
            self.measure.voice_has_backward_location = self.measure.voice_backward.0 != 0;
            if !self.measure.voice_has_backward_location {
                self.measure.backward_base = None;
            }
            self.measure.voice_backward_beats =
                self.measure.voice_backward.0 as f64 * 4.0 / self.measure.voice_backward.1 as f64;
        } else {
            self.measure.cur_voices[v].push(rest);
        }
        self.chord.in_rest_elem = false;
        Ok(())
    }
}
