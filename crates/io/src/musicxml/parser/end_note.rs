use super::*;

impl MusicXmlReader<'_> {
    /// `<voice>` closed.
    pub(super) fn end_voice(&mut self) -> Result<(), Error> {
        let text = self.current_text.trim();
        self.note.note_voice = match text.parse::<i64>() {
            Ok(number) => u32::try_from(number).unwrap_or(0),
            Err(_) if !text.is_empty() => {
                let pi = self.part_index.unwrap_or(0);
                let next = self
                    .cursor
                    .named_voices
                    .keys()
                    .filter(|(p, _)| *p == pi)
                    .count();
                if next >= MAX_NAMED_VOICES {
                    return Err(Error::Xml(format!(
                        "MusicXML part has more than {MAX_NAMED_VOICES} named voices"
                    )));
                }
                let key = (pi, text.to_owned());
                if let Some(&number) = self.cursor.named_voices.get(&key) {
                    number
                } else {
                    let number = NAMED_VOICE_BASE + next as u32;
                    self.cursor.named_voices.insert(key, number);
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.named-voice",
                        "a <voice> that is not a number is imported as a numbered voice; its name is not kept",
                    );
                    diagnostic.source_location = Some(format!(
                        "/score-partwise/measure[{n}]/note/voice",
                        n = self.cursor.current_measure_number
                    ));
                    diagnostic.preserved_value = Some(text.to_owned());
                    self.tolerated.push(diagnostic);
                    number
                }
            }
            Err(_) => {
                return Err(Error::Xml("MusicXML voice must not be empty".into()));
            }
        };
        if self.note.note_voice == 0 || self.note.note_voice > MAX_SOURCE_VOICE_NUMBER {
            return Err(Error::Xml(format!(
                "MusicXML voice number must be between 1 and {MAX_SOURCE_VOICE_NUMBER}"
            )));
        }
        Ok(())
    }

    /// `<note>` closed.
    /// Without `<divisions>`, the first typed note says how long a duration unit is.
    fn infer_divisions(&mut self) {
        if self.cursor.divisions_authored
            || self.note.note_type.is_empty()
            || self.note.note_tuplet_actual.is_some()
        {
            return;
        }
        let beats = parse_duration_type(&self.note.note_type).beats(self.note.note_dots);
        if let Some(ticks) = self.note.note_duration_ticks {
            let divisions = f64::from(ticks) / beats;
            if divisions >= 1.0 && divisions.fract() == 0.0 && divisions <= f64::from(u32::MAX) {
                self.cursor.current_divisions = divisions as u32;
                self.cursor.divisions_authored = true;
            }
        }
    }

    pub(super) fn end_note(&mut self) -> Result<(), Error> {
        self.infer_divisions();
        if !self.note.note_is_grace && !self.note.note_chord {
            self.harmony.figured_bass_offset_beats = 0.0;
        }
        let tuplet_nested = self.note.open_tuplets >= 2;
        self.note.open_tuplets = self
            .note
            .open_tuplets
            .saturating_sub(self.note.note_tuplet_stops);
        self.note.note_tuplet_stops = 0;
        if let Some(pi) = self.part_index {
            let (target_staff_index, cross_target, cross_home) = self.staff_placement(pi);
            let tab_lines = self.score.parts[pi].staves[target_staff_index]
                .tablature
                .as_ref()
                .map(|tab| tab.lines);
            let measure_count = self.score.parts[pi].staves[0].measures.len();
            while self.score.parts[pi].staves[target_staff_index]
                .measures
                .len()
                < measure_count
            {
                let mut staff_measure = Measure::empty(
                    self.attrs.current_time.numerator,
                    self.attrs.current_time.denominator,
                );
                staff_measure.number = self.cursor.current_measure_number;
                staff_measure.voices[0].clear();
                self.score.parts[pi].staves[target_staff_index]
                    .measures
                    .push(staff_measure);
            }
            let mut completed_note_address = None;
            if let Some(m) = self.score.parts[pi].staves[target_staff_index]
                .measures
                .last_mut()
            {
                // A slot that only holds hidden notes and rests moved out of
                // another voice (overlapping rests, hidden chord members) is
                // given up when a fifth numbered voice needs it: the model has
                // four voices per staff, and these draw nothing.
                if !self
                    .cursor
                    .source_voice_slots
                    .contains_key(&(target_staff_index, self.note.note_voice))
                    && (0..m.voices.len()).all(|slot| {
                        self.cursor
                            .source_voice_slots
                            .iter()
                            .any(|(&(staff, _), &mapped)| {
                                staff == target_staff_index && mapped == slot
                            })
                    })
                {
                    let reclaimable = self
                        .cursor
                        .source_voice_slots
                        .iter()
                        .filter(|&(&(staff, number), &slot)| {
                            staff == target_staff_index
                                && number >= OVERLAP_VOICE_BASE
                                && m.voices[slot].iter().all(|note| note.hidden)
                        })
                        .map(|(&key, &slot)| (key, slot))
                        .min_by_key(|&(_, slot)| slot);
                    if let Some((key, slot)) = reclaimable {
                        self.cursor.source_voice_slots.remove(&key);
                        m.voices[slot].clear();
                        m.source_voice_numbers[slot] = None;
                        self.cursor
                            .voice_cursor_ticks
                            .remove(&(target_staff_index, slot));
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.dropped-hidden-voice",
                            "hidden notes or rests moved out of their voice were dropped to make room for a further numbered voice (four voices per staff)",
                        );
                        diagnostic.source_location = Some(format!(
                            "/score-partwise/measure[{n}]/note",
                            n = self.cursor.current_measure_number
                        ));
                        self.tolerated.push(diagnostic);
                    }
                }
                let mut voice_index = musicxml_voice_slot(
                    m,
                    &mut self.cursor.source_voice_slots,
                    &mut self.cursor.preferred_source_voice_slots,
                    target_staff_index,
                    self.note.note_voice,
                )?;
                // Some MuseScore exports place a full-measure rest after notes
                // in the same numbered voice, then back up over that rest and
                // continue the notes. Keep both timelines in separate model
                // voices instead of rejecting or dropping the rest.
                let detached_measure_rest = self.note.note_is_measure_rest
                    && !self.note.note_chord
                    && !m.voices[voice_index].is_empty();
                if detached_measure_rest {
                    let slot = (0..m.voices.len()).find(|slot| {
                        m.voices[*slot].is_empty()
                            && !self.cursor.source_voice_slots.iter().any(
                                |(&(staff, _), &mapped)| {
                                    staff == target_staff_index && mapped == *slot
                                },
                            )
                    });
                    let slot = slot.ok_or_else(|| {
                        Error::Xml(format!(
                            "MusicXML overlaid measure rest needs another voice in measure {}",
                            self.cursor.current_measure_number
                        ))
                    })?;
                    let synthetic_number = 1_000_000 - slot as u32;
                    m.source_voice_numbers[slot] = Some(synthetic_number);
                    self.cursor
                        .source_voice_slots
                        .insert((target_staff_index, synthetic_number), slot);
                    voice_index = slot;
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.recovered-overlaid-measure-rest",
                        "a measure rest overlapping notes of its numbered voice was moved to a separate voice",
                    );
                    diagnostic.source_location = Some(format!(
                        "/score-partwise/measure[{n}]/note",
                        n = self.cursor.current_measure_number
                    ));
                    self.tolerated.push(diagnostic);
                }
                if !self.note.note_is_grace
                    && !self.note.note_chord
                    && !self.harmony.pending_figured_groups.is_empty()
                {
                    attach_pending_figured_bass(
                        m,
                        &mut self.harmony.pending_figured_groups,
                        &mut self.harmony.pending_figured_texts,
                        f64::from(self.cursor.measure_cursor_ticks)
                            / f64::from(self.cursor.current_divisions.max(1)),
                        voice_index,
                    );
                }
                // A <chord/> member on another staff than its chord head
                // becomes its own note at the chord's onset on that staff.
                let mut split_chord_member = false;
                let mut hidden_chord_member = false;
                // Cue notes take time in MusicXML (their <duration> moves the
                // cursor, and a later <backup> counts it) even though the model
                // gives them none; see the voice cursor below.
                let duration_ticks = if self.note.note_is_grace {
                    0
                } else if self.note.note_is_cue {
                    self.note.note_duration_ticks.unwrap_or(0)
                } else {
                    self.note
                        .note_duration_ticks
                        .ok_or_else(|| Error::Xml("MusicXML note is missing duration".into()))?
                };
                let note_start = if self.note.note_chord {
                    let (staff, voice, start) = self
                        .cursor
                        .last_note_start
                        .ok_or_else(|| Error::Xml("MusicXML chord has no preceding note".into()))?;
                    let head_visible = m.voices[voice]
                        .last()
                        .is_some_and(|head| !head.hidden && !head.is_rest);
                    if staff == target_staff_index
                        && self.note.note_hidden
                        && head_visible
                        && !self.note.note_is_grace
                        && spare_voice_slot(
                            m,
                            &self.cursor.source_voice_slots,
                            &self.cursor.voice_cursor_ticks,
                            target_staff_index,
                            voice,
                            start,
                        )
                        .is_some()
                    {
                        // The model hides whole chords. A hidden member of a
                        // visible chord sounds from a hidden note in a spare
                        // voice instead of being drawn with its chord.
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.hidden-chord-member",
                            "a hidden <chord/> member of a visible chord is imported as a hidden note in a separate voice",
                        );
                        diagnostic.source_location = Some(format!(
                            "/score-partwise/measure[{n}]/note",
                            n = self.cursor.current_measure_number
                        ));
                        self.tolerated.push(diagnostic);
                        voice_index = voice;
                        split_chord_member = true;
                        hidden_chord_member = true;
                    } else if staff == target_staff_index
                        && !self.note.note_hidden
                        && m.voices[voice]
                            .last()
                            .is_some_and(|head| head.hidden && !head.is_rest)
                        && !self.note.note_is_grace
                        && spare_voice_slot(
                            m,
                            &self.cursor.source_voice_slots,
                            &self.cursor.voice_cursor_ticks,
                            target_staff_index,
                            voice,
                            start,
                        )
                        .is_some()
                    {
                        // The reverse case: a visible member of a chord whose
                        // first note is hidden is drawn from a spare voice,
                        // so hiding the chord does not hide it too. Later
                        // members of the chord join it there.
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.visible-chord-member",
                            "a visible <chord/> member of a chord whose first note is hidden is imported as a visible note in a separate voice",
                        );
                        diagnostic.source_location = Some(format!(
                            "/score-partwise/measure[{n}]/note",
                            n = self.cursor.current_measure_number
                        ));
                        self.tolerated.push(diagnostic);
                        voice_index = voice;
                        split_chord_member = true;
                    } else if staff == target_staff_index
                        && !self.note.note_is_grace
                        && m.voices[voice]
                            .last()
                            .is_some_and(|head| head.is_cue != self.note.note_is_cue)
                        && spare_voice_slot(
                            m,
                            &self.cursor.source_voice_slots,
                            &self.cursor.voice_cursor_ticks,
                            target_staff_index,
                            voice,
                            start,
                        )
                        .is_some()
                    {
                        // The model's cue size belongs to a whole chord. A cue
                        // member of a full-size chord (or the reverse) is drawn
                        // from a spare voice at the chord's onset instead.
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.cue-chord-member",
                            "a <chord/> member whose cue size differs from its chord is imported as a separate note in another voice",
                        );
                        diagnostic.source_location = Some(format!(
                            "/score-partwise/measure[{n}]/note",
                            n = self.cursor.current_measure_number
                        ));
                        self.tolerated.push(diagnostic);
                        voice_index = voice;
                        split_chord_member = true;
                    } else if staff == target_staff_index && voice != voice_index {
                        // Some exporters number a chord member's <voice>
                        // differently; it still belongs to its chord.
                        voice_index = voice;
                    } else if staff != target_staff_index {
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.chord-staff-mismatch",
                            "a <chord/> member sits on another staff than its chord (cross-staff chord); it is imported as a separate note at the same onset on its own staff",
                        );
                        diagnostic.source_location = Some(format!(
                            "/score-partwise/measure[{n}]/note",
                            n = self.cursor.current_measure_number
                        ));
                        self.tolerated.push(diagnostic);
                        split_chord_member = true;
                    }
                    start
                } else {
                    self.cursor.measure_cursor_ticks
                };
                // From here on a split member is placed like a chord head,
                // except that it leaves the measure cursor where it is.
                let note_chord = self.note.note_chord && !split_chord_member;
                let next_cursor = note_start
                    .checked_add(duration_ticks)
                    .ok_or_else(|| Error::Xml("MusicXML cursor overflow".into()))?;
                let bar_ticks = musicxml_measure_ticks(
                    &self.attrs.current_time,
                    self.cursor.current_divisions,
                )?;
                if !note_chord && next_cursor > bar_ticks.saturating_mul(MAX_OVERFULL_FACTOR) {
                    return Err(Error::Xml(format!(
                        "MusicXML note cursor exceeds measure duration in measure {} voice {} ({} / {}, divisions {}): {} + {}",
                        self.cursor.current_measure_number,
                        self.note.note_voice,
                        self.attrs.current_time.numerator,
                        self.attrs.current_time.denominator,
                        self.cursor.current_divisions,
                        note_start,
                        duration_ticks,
                    )));
                }
                // A note that starts before its numbered voice's cursor
                // (an overlapping <backup>, seen in hand-edited and
                // round-tripped files) keeps its written time in a spare voice
                // instead of failing the import.
                if !note_chord && !detached_measure_rest {
                    let cursor = *self
                        .cursor
                        .voice_cursor_ticks
                        .get(&(target_staff_index, voice_index))
                        .unwrap_or(&0);
                    let overlap = cursor.saturating_sub(note_start);
                    let rounded = self.cursor.current_divisions >= 1000
                        && overlap <= self.cursor.current_divisions / 1000;
                    if overlap > 0 && !rounded {
                        let spare = spare_voice_slot(
                            m,
                            &self.cursor.source_voice_slots,
                            &self.cursor.voice_cursor_ticks,
                            target_staff_index,
                            voice_index,
                            note_start,
                        );
                        if let Some(slot) = spare {
                            let synthetic_number = OVERLAP_VOICE_BASE + slot as u32;
                            // The moved note still belongs to its written voice;
                            // only its slot is separate (the synthetic number
                            // keys the slot while this measure is read).
                            m.source_voice_numbers[slot] =
                                m.source_voice_numbers[voice_index].or(Some(synthetic_number));
                            self.cursor
                                .source_voice_slots
                                .insert((target_staff_index, synthetic_number), slot);
                            voice_index = slot;
                            if !hidden_chord_member {
                                let mut diagnostic = crate::Diagnostic::warning(
                                    "musicxml.recovered-overlapping-voice",
                                    "a note starting before the end of the previous note in its numbered voice was moved to a separate voice at its written time",
                                );
                                diagnostic.source_location = Some(format!(
                                    "/score-partwise/measure[{n}]/note",
                                    n = self.cursor.current_measure_number
                                ));
                                self.tolerated.push(diagnostic);
                            }
                        }
                    }
                }
                let voice = &mut m.voices[voice_index];
                let mut model_note_start = if detached_measure_rest { 0 } else { note_start };
                if !note_chord {
                    let voice_cursor = *self
                        .cursor
                        .voice_cursor_ticks
                        .get(&(target_staff_index, voice_index))
                        .unwrap_or(&0);
                    if voice_cursor > model_note_start {
                        let overlap = voice_cursor - model_note_start;
                        let rounded = self.cursor.current_divisions >= 1000
                            && overlap <= self.cursor.current_divisions / 1000;
                        if rounded {
                            model_note_start = voice_cursor;
                            let mut diagnostic = crate::Diagnostic::warning(
                                "musicxml.rounded-voice-cursor",
                                "a sub-millibeat overlap from exported divisions was aligned with the preceding note",
                            );
                            diagnostic.source_location = Some(format!(
                                "/score-partwise/measure[{n}]/note",
                                n = self.cursor.current_measure_number
                            ));
                            self.tolerated.push(diagnostic);
                        } else {
                            return Err(Error::Xml(format!(
                                "MusicXML voice cursor moves backward in measure {} voice {} ({} > {}, divisions {})",
                                self.cursor.current_measure_number,
                                self.note.note_voice,
                                voice_cursor,
                                model_note_start,
                                self.cursor.current_divisions,
                            )));
                        }
                    }
                    append_gap_rests(
                        voice,
                        model_note_start - voice_cursor,
                        self.cursor.current_divisions,
                    )?;
                }
                // `<type>` is optional: without it the value comes from the
                // sounding duration when that is an exact note value.
                let note = build_note(
                    &mut self.note,
                    self.part_index,
                    duration_ticks,
                    self.cursor.current_divisions,
                );
                if note_chord {
                    if let Some(last) = voice.last_mut() {
                        last.slur_start |= self.note.note_slur_start;
                        last.slur_end |= self.note.note_slur_end;
                        merge_chord_lyrics(last, &mut self.lyric);
                        if let Some(end) = self.note.note_non_arpeggiate.take() {
                            match &mut last.non_arpeggiate {
                                Some(ends) if !ends.split(' ').any(|known| known == end) => {
                                    ends.push(' ');
                                    ends.push_str(&end);
                                }
                                Some(_) => {}
                                None => last.non_arpeggiate = Some(end),
                            }
                        }
                    }
                    if !self.spans.note_spanner_events.is_empty() && !voice.is_empty() {
                        completed_note_address = Some(NoteAddr {
                            part: pi,
                            staff: target_staff_index,
                            measure: measure_count - 1,
                            voice: voice_index,
                            note: voice.len() - 1,
                        });
                    }
                    merge_chord_member(
                        voice,
                        note,
                        &mut self.note,
                        self.part_index,
                        tab_lines,
                        self.cursor.current_measure_number,
                        self.tolerated,
                    )?;
                } else {
                    if voice.len() >= MAX_NOTES_PER_VOICE {
                        return Err(Error::Xml("too many notes in voice".into()));
                    }
                    let mut note = note;
                    let started_hairpins = apply_note_state(
                        &mut note,
                        &mut self.note,
                        &mut self.harmony,
                        &mut self.spans,
                        &mut self.lyric,
                        NoteTiming {
                            tuplet_nested,
                            duration_ticks,
                            divisions: self.cursor.current_divisions,
                        },
                        target_staff_index,
                        cross_target,
                        tab_lines,
                    );
                    let can_fallback_start = !note.is_rest && !note.is_grace;
                    voice.push(note);
                    if self.note.note_is_measure_rest && target_staff_index == 0 {
                        self.cursor.measure_rest_slots.push(voice_index);
                    }
                    let address = NoteAddr {
                        part: pi,
                        staff: target_staff_index,
                        measure: measure_count - 1,
                        voice: voice_index,
                        note: voice.len() - 1,
                    };
                    PlacedNote {
                        address: &address,
                        voice_index,
                        note_start,
                        model_note_start,
                        duration_ticks,
                        next_cursor,
                        note_chord,
                        split_chord_member,
                        hidden_chord_member,
                        detached_measure_rest,
                        cross_home,
                        can_fallback_start,
                        started_hairpins,
                    }
                    .record(
                        &mut self.cursor,
                        &mut self.spans,
                        self.note.note_is_cue,
                    )?;
                    completed_note_address = Some(address);
                }
            }
            if let Some(address) = completed_note_address {
                self.attach_note_spanners(address)?;
            }
        }
        self.note.in_note = false;
        Ok(())
    }
}

/// The note being read, without the marks that belong to a chord head only.
fn build_note(
    state: &mut NoteState,
    part_index: Option<usize>,
    duration_ticks: u32,
    divisions: u32,
) -> Note {
    let inferred =
        (state.note_type.is_empty() && !state.note_is_measure_rest && !state.note_is_grace)
            .then(|| {
                musicxml_value_from_ticks(
                    duration_ticks,
                    divisions,
                    state.note_tuplet_actual.zip(state.note_tuplet_normal),
                )
                // Shorter than any note value (a playback-only run of
                // 1/17 quarters): the shortest value, not a quarter.
                .or((duration_ticks > 0).then_some((Duration::HundredTwentyEighth, 0)))
            })
            .flatten();
    let dur = if state.note_is_measure_rest {
        Duration::Whole
    } else if let Some((value, _)) = &inferred {
        value.clone()
    } else {
        parse_duration_type(&state.note_type)
    };
    let dot_count = if state.note_is_measure_rest {
        0
    } else if let Some((_, dots)) = inferred {
        dots
    } else {
        state.note_dots
    };
    let mut note = if state.note_rest {
        let mut n = Note::rest(dur);
        n.rest_display = state
            .note_rest_display
            .then(|| Pitch::new(state.note_step.clone(), state.note_octave));
        n.dot_count = dot_count;
        n
    } else {
        let pitch = Pitch::with_microtone(
            state.note_step.clone(),
            state.note_octave,
            state.note_alter,
            state.note_microtone_cents,
        );
        let mut n = Note::new(pitch, dur);
        n.dot_count = dot_count;
        n.is_grace = state.note_is_grace;
        n.grace_slash = state.note_grace_slash;
        n.is_cue = state.note_is_cue;
        n.is_unpitched = state.note_is_unpitched;
        n.instrument_id = state.note_instrument_id.clone();
        // Where a kit instrument is drawn identifies it for chord
        // members, which keep no instrument id of their own.
        if state.note_is_unpitched
            && let (Some(pi), Some(id)) = (part_index, state.note_instrument_id.as_ref())
        {
            state.kit_display_positions.push((
                pi,
                id.clone(),
                PercussionInstrument::display_position(&n.pitches[0]),
            ));
        }
        n
    };
    note.offset_x = state.note_offset_x;
    note.offset_y = state.note_offset_y;
    note.relative_x = state.note_relative_x;
    note.relative_y = state.note_relative_y;
    note.tie_start = state.note_tie_start;
    note.tie_end = state.note_tie_end;
    if !note.is_rest && !note.is_unpitched {
        note.set_accidental_display(0, state.note_accidental_display);
    }
    if !note.is_rest && state.note_parenthesized {
        note.set_parenthesized(0, true);
    }
    note
}

/// Fold a `<chord/>` member into the note that opened the chord.
fn merge_chord_member(
    voice: &mut [Note],
    note: Note,
    state: &mut NoteState,
    part_index: Option<usize>,
    tab_lines: Option<u8>,
    measure_number: u32,
    tolerated: &mut Vec<crate::Diagnostic>,
) -> Result<(), Error> {
    let last = voice
        .last_mut()
        .ok_or_else(|| Error::Xml("MusicXML chord has no preceding note".into()))?;
    if last.is_rest || note.is_rest {
        return Err(Error::Xml("MusicXML chord cannot contain a rest".into()));
    }
    // MusicXML permits an ornament on any chord member;
    // the canonical note stores the chord as one event.
    for (index, mark) in state.pending_articulations.drain(..).enumerate() {
        if !matches!(mark, Articulation::Tremolo(_)) && !last.articulations.contains(&mark) {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.chord-member-articulation",
                "an articulation or technical mark on a <chord/> member that its chord does not carry is not imported",
            );
            diagnostic.source_location = Some(format!(
                "/score-partwise/measure[{n}]/note/notations",
                n = measure_number
            ));
            diagnostic.preserved_value = Some(format!("{mark:?}"));
            tolerated.push(diagnostic);
        }
        if matches!(mark, Articulation::Tremolo(_)) && !last.articulations.contains(&mark) {
            if state.pending_hidden_articulations.contains(&index) {
                last.hidden_articulations.push(last.articulations.len());
            }
            last.articulations.push(mark);
        }
    }
    if state.pending_tremolo_pair.is_some() {
        last.tremolo_pair = state.pending_tremolo_pair.take();
    }
    merge_musicxml_chord_arpeggio(
        last,
        state.note_arpeggiate.take(),
        state.note_arpeggio_undirected,
        state.note_arpeggio_number.take(),
    );
    merge_musicxml_chord_note(
        last,
        &note,
        MusicXmlChordNoteDetails {
            is_unpitched: state.note_is_unpitched,
            instrument_id: state.note_instrument_id.clone(),
            offset_x: state.note_offset_x,
            offset_y: state.note_offset_y,
            relative_x: state.note_relative_x,
            relative_y: state.note_relative_y,
            fingerings: std::mem::take(&mut state.pending_fingerings),
            string_number: state
                .pending_string_number
                .take()
                .map(|string| musicxml_string_to_internal(string, tab_lines)),
            fret: state.pending_fret.take(),
            technique_text: state.pending_technique_text.take(),
            note_head: state.pending_note_head.take(),
            guitar_technique: state.pending_guitar_technique.take(),
            guitar_bend_alter_cents: state.pending_guitar_bend_alter_cents.take(),
            stem_up: state.note_stem_up,
        },
    );
    if note.is_unpitched
        && let (Some(pi), Some(id), Some(pitch)) = (
            part_index,
            state.note_instrument_id.as_ref(),
            note.pitches.first(),
        )
    {
        state.kit_display_positions.push((
            pi,
            id.clone(),
            PercussionInstrument::display_position(pitch),
        ));
    }
    Ok(())
}

/// A lyric written on a `<chord/>` member belongs to the chord: verses it does not carry yet.
fn merge_chord_lyrics(last: &mut Note, lyric: &mut LyricState) {
    if lyric.note_lyrics.is_empty() {
        return;
    }
    let mut verses: Vec<(Option<u8>, acorde_core::Lyric)> = Vec::new();
    if let Some(first) = last.lyric.take() {
        verses.push((Some(1), first));
    }
    verses.extend(
        last.additional_lyrics
            .drain(..)
            .map(|extra| (Some(extra.verse), extra.lyric)),
    );
    let added: Vec<_> = std::mem::take(&mut lyric.note_lyrics)
        .into_iter()
        .filter(|(_, new)| !verses.iter().any(|(_, old)| old.text == new.text))
        .collect();
    verses.extend(added);
    crate::assign_note_verses(last, verses);
}

/// How long the note lasts, as needed to read its tuplet ratio.
struct NoteTiming {
    tuplet_nested: bool,
    duration_ticks: u32,
    divisions: u32,
}

/// Move everything waiting for the next note onto `note`; returns the hairpins it started.
#[allow(clippy::too_many_arguments)]
fn apply_note_state(
    note: &mut Note,
    state: &mut NoteState,
    harmony: &mut HarmonyState,
    spans: &mut SpansState,
    lyric: &mut LyricState,
    timing: NoteTiming,
    target_staff_index: usize,
    cross_target: Option<usize>,
    tab_lines: Option<u8>,
) -> Vec<(usize, u16, HairpinKind, Option<bool>)> {
    let NoteTiming {
        tuplet_nested,
        duration_ticks,
        divisions,
    } = timing;
    if let (Some(actual_notes), Some(normal_notes)) =
        (state.note_tuplet_actual, state.note_tuplet_normal)
        && actual_notes > 0
        && normal_notes > 0
    {
        // Inside nested tuplet brackets, <time-modification>
        // may give one level only; <duration> holds the real
        // length.
        let (actual_notes, normal_notes) = if !tuplet_nested {
            (actual_notes, normal_notes)
        } else {
            tuplet_ratio_from_duration(
                note.duration.beats(note.dot_count),
                (actual_notes, normal_notes),
                duration_ticks,
                divisions,
            )
        };
        note.tuplet = Some(TupletInfo {
            actual_notes,
            normal_notes,
        });
        note.tuplet_boundary = state.note_tuplet_boundary;
        note.tuplet_display = state.note_tuplet_display.clone();
        // A ratio taken from the duration is the sounding
        // one; the group still reads its written number,
        // or the number its <tuplet-actual> prints.
        if let Some(written) = state.note_tuplet_number.or(state.note_tuplet_actual)
            && written != actual_notes
            && let Some(display) = note.tuplet_display.as_mut()
            && display.number == acorde_core::TupletNumberDisplay::Actual
        {
            display.number = acorde_core::TupletNumberDisplay::Written(written);
        }
    }
    let mut started_hairpins = Vec::new();
    if !note.is_grace {
        let mut numbers = spans
            .staff_hairpin_starts
            .keys()
            .filter(|(staff, _)| *staff == target_staff_index || cross_target == Some(*staff))
            .copied()
            .collect::<Vec<_>>();
        numbers.sort_unstable();
        for (direction_staff, number) in numbers {
            if let Some((kind, above)) = spans
                .staff_hairpin_starts
                .remove(&(direction_staff, number))
            {
                spans
                    .staff_hairpin_start_positions
                    .remove(&(direction_staff, number));
                spans
                    .staff_hairpin_fallbacks
                    .remove(&(direction_staff, number));
                if note.hairpin_start.is_none() {
                    note.hairpin_start = Some(kind);
                    note.hairpin_above = above;
                }
                started_hairpins.push((direction_staff, number, kind, above));
            }
        }
    }
    if let Some(cs) = harmony.pending_chord.take() {
        note.chord_symbol = Some(cs);
    }
    if let Some(ok) = spans.pending_ottava_start.take() {
        note.ottava_start = Some(ok);
    }
    if state.note_slur_start {
        note.slur_start = true;
    }
    if state.note_slur_end {
        note.slur_end = true;
    }
    note.glissando_start = state.note_glissando_start;
    note.glissando_end = state.note_glissando_end;
    if let Some(arp) = state.note_arpeggiate.take() {
        note.arpeggiate = Some(arp);
        note.arpeggio_number = state.note_arpeggio_number.take();
        note.arpeggio_undirected = state.note_arpeggio_undirected;
    }
    if !state.pending_fingerings.is_empty() {
        note.fingerings = std::mem::take(&mut state.pending_fingerings);
        note.fingering = note.fingerings.first().copied();
    }
    if let Some(s) = state.pending_string_number.take() {
        note.string_number = Some(musicxml_string_to_internal(s, tab_lines));
    }
    if let (Some(string), Some(fret)) = (note.string_number, state.pending_fret.take()) {
        note.tab_position = Some(acorde_core::TabPosition { string, fret });
        note.tab_positions = note.tab_position.clone().into_iter().collect();
    }
    if let Some(t) = state.pending_technique_text.take() {
        note.technique_text = Some(t);
    }
    if let Some(nh) = state.pending_note_head.take() {
        note.note_head = nh;
    }
    if let Some(gt) = state.pending_guitar_technique.take() {
        note.guitar_technique = Some(gt);
    }
    if let Some(cents) = state.pending_guitar_bend_alter_cents.take() {
        note.guitar_bend_alter_cents = Some(cents);
    }
    if let Some(up) = state.note_stem_up {
        note.stem_up = Some(up);
    }
    note.slide_stop = state.note_slide_stop;
    note.technique_stop = state.note_technique_stop;
    note.notehead_name = state.note_head_name.take();
    note.non_arpeggiate = state.note_non_arpeggiate.take();
    note.detached_legato = state.note_detached_legato;
    note.marcato_down = state.note_marcato_down;
    note.beam = state.note_beam;
    note.secondary_beams = std::mem::take(&mut state.note_secondary_beams);
    if state.note_trill_line_start {
        note.trill_line_start = true;
    }
    if state.note_trill_line_end {
        note.trill_line_end = true;
    }
    if let Some(target_staff) = cross_target {
        note.cross_staff = Some(acorde_core::CrossStaff {
            target_staff,
            target_voice: None,
        });
    }
    note.tremolo_pair = state.pending_tremolo_pair.take();
    if !state.pending_articulations.is_empty() {
        note.articulations = std::mem::take(&mut state.pending_articulations);
        note.fermata_inverted = state.note_fermata_inverted;
        note.hidden_articulations = std::mem::take(&mut state.pending_hidden_articulations);
    }
    crate::assign_note_verses(note, std::mem::take(&mut lyric.note_lyrics));
    if !note.is_rest && !note.is_grace {
        note.dynamic = state.note_inline_dynamic.take();
        note.dynamic_above = state.note_inline_dynamic_above.take();
    }
    note.hidden = state.note_hidden;
    started_hairpins
}

/// Where a note was just placed, for the bookkeeping that follows it.
struct PlacedNote<'a> {
    address: &'a NoteAddr,
    voice_index: usize,
    note_start: u32,
    model_note_start: u32,
    duration_ticks: u32,
    next_cursor: u32,
    note_chord: bool,
    split_chord_member: bool,
    hidden_chord_member: bool,
    detached_measure_rest: bool,
    cross_home: Option<usize>,
    can_fallback_start: bool,
    started_hairpins: Vec<(usize, u16, HairpinKind, Option<bool>)>,
}

impl PlacedNote<'_> {
    /// Advance the voice and measure cursors past the note and open its hairpins.
    fn record(
        self,
        cursor: &mut CursorState,
        spans: &mut SpansState,
        is_cue: bool,
    ) -> Result<(), Error> {
        let PlacedNote {
            address,
            voice_index,
            note_start,
            model_note_start,
            duration_ticks,
            next_cursor,
            note_chord,
            split_chord_member,
            hidden_chord_member,
            detached_measure_rest,
            cross_home,
            can_fallback_start,
            started_hairpins,
        } = self;
        let target_staff_index = address.staff;
        if can_fallback_start {
            let onset = (
                address.measure,
                f64::from(note_start) / f64::from(cursor.current_divisions.max(1)),
            );
            for (key, written) in &spans.staff_hairpin_start_positions {
                if spans.staff_hairpin_starts.contains_key(key) && !position_after(*written, onset)
                {
                    spans
                        .staff_hairpin_fallbacks
                        .entry(*key)
                        .or_insert_with(|| address.clone());
                }
            }
        }
        // A zero-time cue note leaves the model voice where it was, so
        // the next note in this voice is placed after a gap rest at
        // its real time instead of drifting earlier.
        let model_next_cursor = model_note_start
            .checked_add(duration_ticks)
            .ok_or_else(|| Error::Xml("MusicXML voice cursor overflow".into()))?;
        cursor.voice_cursor_ticks.insert(
            (target_staff_index, voice_index),
            if is_cue && !note_chord {
                note_start
            } else if is_cue {
                cursor
                    .voice_cursor_ticks
                    .get(&(target_staff_index, voice_index))
                    .copied()
                    .unwrap_or(note_start)
            } else {
                model_next_cursor
            },
        );
        if !split_chord_member {
            cursor.measure_cursor_ticks = next_cursor;
        }
        cursor.measure_content_ticks = cursor.measure_content_ticks.max(if detached_measure_rest {
            duration_ticks
        } else if is_cue {
            next_cursor
        } else {
            model_next_cursor
        });
        if !hidden_chord_member {
            cursor.last_note_start = Some((target_staff_index, voice_index, note_start));
        }
        cursor.last_note_cross_home = cross_home;
        for (direction_staff, number, kind, above) in started_hairpins {
            let record = spans.hairpin_records.len();
            let start_position = (
                address.measure,
                f64::from(note_start) / f64::from(cursor.current_divisions.max(1)),
            );
            // A stop read before this start but timed after it.
            let early =
                spans
                    .early_hairpin_stops
                    .iter()
                    .position(|&(staff, stop_number, position)| {
                        staff == direction_staff
                            && stop_number == number
                            && position_after(position, start_position)
                    });
            spans.hairpin_records.push(HairpinRecord {
                start: address.clone(),
                end: None,
                kind,
                number,
                above,
                stop: early.map(|index| spans.early_hairpin_stops.remove(index).2),
            });
            if early.is_none() {
                spans
                    .open_hairpin_voices
                    .insert((direction_staff, number), (voice_index, record));
            }
        }
        cursor
            .last_voice_notes
            .insert((target_staff_index, voice_index), address.clone());
        cursor
            .last_staff_voice
            .insert(target_staff_index, voice_index);
        cursor.last_note_address = Some(address.clone());
        Ok(())
    }
}

impl MusicXmlReader<'_> {
    /// The staff a note belongs to: its model staff, the staff it is shown on when that
    /// differs, and the home staff of a cross-staff placement.
    fn staff_placement(&self, pi: usize) -> (usize, Option<usize>, Option<usize>) {
        let requested_staff_index = self.note.note_staff.saturating_sub(1);
        let staff_count = self.score.parts[pi].staves.len();
        // A beamed voice can begin on either staff. Keep a continuous
        // authored beam together even before its conventional home staff
        // has sounded; a backup/forward clears last_note_start.
        let beam_home = self.cursor.last_note_start.and_then(|(staff, slot, _)| {
            let previous = self.cursor.last_note_address.as_ref().and_then(|addr| {
                self.score
                    .parts
                    .get(addr.part)?
                    .staves
                    .get(addr.staff)?
                    .measures
                    .get(addr.measure)?
                    .voices
                    .get(addr.voice)?
                    .get(addr.note)
            })?;
            (staff != requested_staff_index
                && requested_staff_index < staff_count
                && self
                    .cursor
                    .source_voice_slots
                    .get(&(staff, self.note.note_voice))
                    == Some(&slot)
                && self.cursor.voice_cursor_ticks.get(&(staff, slot))
                    == Some(&self.cursor.measure_cursor_ticks)
                && matches!(
                    previous.beam,
                    acorde_core::BeamState::Begin | acorde_core::BeamState::Continue
                )
                && matches!(
                    self.note.note_beam,
                    acorde_core::BeamState::Continue | acorde_core::BeamState::End
                ))
            .then_some(staff)
        });
        let cross_home = if self.note.note_chord {
            self.cursor.last_note_cross_home
        } else {
            beam_home.or_else(|| {
                declared_cross_staff_home(
                    requested_staff_index,
                    staff_count,
                    self.note.note_voice,
                    self.cursor.measure_cursor_ticks,
                    &self.cursor.source_voice_slots,
                    &self.cursor.voice_cursor_ticks,
                    self.overfull_homes.contains(&(
                        pi,
                        self.cursor.measure_ordinal,
                        self.note.note_voice,
                    )),
                )
            })
        };
        let (target_staff_index, cross_target) = if let Some(home) = cross_home {
            (home, Some(requested_staff_index))
        } else if requested_staff_index < staff_count {
            (requested_staff_index, None)
        } else {
            // Legacy boundary: an undeclared staff stays a placement on the
            // first staff (diagnosed when the part declares `<staves>`).
            (0, Some(requested_staff_index))
        };
        (target_staff_index, cross_target, cross_home)
    }

    /// Open and close the spanners read with the note that was placed at `address`.
    fn attach_note_spanners(&mut self, address: NoteAddr) -> Result<(), Error> {
        for event in std::mem::take(&mut self.spans.pending_direction_spanner_events) {
            apply_spanner_event(
                &mut self.score,
                &mut self.spans.open_spanners,
                event,
                address.clone(),
                self.tolerated,
            )?;
        }
        for event in std::mem::take(&mut self.spans.note_spanner_events) {
            if event.kind == NotationSpannerKind::Slur {
                let onset = self
                    .cursor
                    .last_note_start
                    .map(|(_, _, ticks)| {
                        f64::from(ticks) / f64::from(self.cursor.current_divisions.max(1))
                    })
                    .unwrap_or_default();
                self.spans.slur_events.push((address.clone(), onset, event));
                continue;
            }
            apply_spanner_event(
                &mut self.score,
                &mut self.spans.open_spanners,
                event,
                address.clone(),
                self.tolerated,
            )?;
        }
        Ok(())
    }
}
