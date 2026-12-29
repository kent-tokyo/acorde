use super::*;

impl MusicXmlReader<'_> {
    /// `<time>` closed.
    pub(super) fn end_time(&mut self) -> Result<(), Error> {
        if self.attrs.pending_time_composite || self.attrs.pending_time_parts.len() > 1 {
            let source = self
                .attrs
                .pending_time_parts
                .iter()
                .map(|(beats, beat_type)| format!("{beats}/{beat_type}"))
                .collect::<Vec<_>>()
                .join("+");
            let combined = combine_time_signatures(&self.attrs.pending_time_parts);
            if let Some(time) = &combined {
                self.attrs.current_time = time.clone();
            }
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.composite-time-signature",
                if combined.is_some() {
                    "a composite or multiple time signature is imported as one meter with the same measure length"
                } else {
                    "a composite or multiple time signature cannot be represented"
                },
            );
            diagnostic.source_location = Some(format!(
                "/score-partwise/measure[{n}]/attributes/time",
                n = self.cursor.current_measure_number
            ));
            diagnostic.preserved_value = Some(source);
            self.tolerated.push(diagnostic);
        }
        self.attrs.pending_time_parts.clear();
        self.attrs.pending_time_beats = None;
        self.attrs.pending_time_composite = false;
        let symbol = self.attrs.pending_time_symbol.take();
        self.attrs.current_time_symbol = match symbol.as_deref() {
            Some("common")
                if self.attrs.current_time.numerator == 4
                    && self.attrs.current_time.denominator == 4 =>
            {
                Some(TimeSymbol::Common)
            }
            Some("cut")
                if matches!(
                    (
                        self.attrs.current_time.numerator,
                        self.attrs.current_time.denominator
                    ),
                    (2, 2) | (4, 2)
                ) =>
            {
                Some(TimeSymbol::Cut)
            }
            None | Some("normal") => None,
            Some(_) => {
                self.tolerated.push(crate::Diagnostic::warning(
                    "musicxml.unsupported-time-symbol",
                    "MusicXML time symbol is unsupported or disagrees with its beat values",
                ));
                None
            }
        };
        let parts = std::mem::take(&mut self.attrs.pending_time_text);
        let senza_misura = std::mem::take(&mut self.attrs.pending_senza_misura);
        let unsaid = senza_misura
            || parts.len() > 1
            || parts.iter().any(|(beats, _)| beats.contains('+'))
            || (symbol.as_deref().is_some_and(|symbol| symbol != "normal")
                && self.attrs.current_time_symbol.is_none());
        self.attrs.current_time_display = unsaid.then(|| {
            let mut display = acorde_core::TimeDisplay::default();
            display.symbol = symbol;
            display.parts = parts;
            display.senza_misura = senza_misura;
            display.time = self.attrs.current_time.clone();
            display
        });
        Ok(())
    }

    /// `<clef>` closed.
    pub(super) fn end_clef(&mut self) -> Result<(), Error> {
        self.attrs.in_clef = false;
        // Clefs the model lacks (French violin, 15ma, sub-bass) keep their family.
        let clef = Clef::from_sign(
            &self.attrs.clef_sign,
            self.attrs.clef_line,
            self.attrs.clef_octave_change,
        )
        .or_else(|| Clef::from_sign(&self.attrs.clef_sign, None, self.attrs.clef_octave_change))
        .or_else(|| Clef::from_sign(&self.attrs.clef_sign, None, 0))
        .unwrap_or(Clef::Treble);
        // `Clef` has no TAB, French violin or "none", and no line for percussion.
        let sign = self.attrs.clef_sign.as_str();
        let differs = match sign {
            "" => false,
            "percussion" => self.attrs.clef_line.is_some(),
            _ => {
                sign != clef.to_musicxml_sign()
                    || self
                        .attrs
                        .clef_line
                        .is_some_and(|line| line != clef.musicxml_line())
            }
        };
        let display = differs.then(|| acorde_core::ClefDisplay::new(sign, self.attrs.clef_line));
        if let Some(pi) = self.part_index {
            let staff_index = self.attrs.current_clef_staff_number.max(1) - 1;
            let measure_index = self.score.parts[pi].staves[0]
                .measures
                .len()
                .saturating_sub(1);
            // Before any of that staff's notes in the bar, it governs the
            // whole bar; otherwise it takes effect where it is read.
            let staff_silent = self.score.parts[pi]
                .staves
                .get(staff_index)
                .and_then(|staff| staff.measures.get(measure_index))
                .is_none_or(|measure| {
                    measure
                        .voices
                        .iter()
                        .all(|voice| voice.iter().all(|note| note.is_grace))
                });
            // A second clef further on in such a bar is a change within it.
            let opened = (measure_index == 0 && self.attrs.first_bar_clefs.contains(&staff_index))
                || self.score.parts[pi]
                    .staves
                    .get(staff_index)
                    .and_then(|staff| staff.measures.get(measure_index))
                    .is_some_and(|measure| measure.clef.is_some());
            let offset = if self.cursor.measure_cursor_ticks == 0 || (staff_silent && !opened) {
                0.0
            } else {
                f64::from(self.cursor.measure_cursor_ticks)
                    / f64::from(self.cursor.current_divisions.max(1))
            };
            if measure_index == 0 && offset == 0.0 {
                self.attrs.first_bar_clefs.push(staff_index);
            }
            if staff_index == 0 && offset == 0.0 {
                self.attrs.current_clef = clef;
                self.attrs.current_clef_display = display;
                self.attrs.first_staff_bar_clef_read = true;
            } else {
                // Applied once every staff's bars exist; see below.
                if staff_index == 0 {
                    self.attrs.current_clef = clef.clone();
                    self.attrs.current_clef_display = display.clone();
                }
                self.attrs.staff_clef_events.push((
                    pi,
                    staff_index,
                    measure_index,
                    offset,
                    clef,
                    display,
                ));
            }
        }
        Ok(())
    }

    /// `<staff-details>` closed.
    pub(super) fn end_staff_details(&mut self) -> Result<(), Error> {
        self.attrs.in_staff_details = false;
        if let Some(lines) = self.attrs.staff_lines
            && (1..=64).contains(&lines)
            && let Some(pi) = self.part_index
            && let Some(staff) = self.score.parts[pi]
                .staves
                .get_mut(self.attrs.staff_details_number - 1)
        {
            staff.presentation.lines = lines;
            if !self.attrs.staff_tunings.is_empty() {
                let config = acorde_core::TablatureConfig {
                    lines,
                    tuning_midi: self
                        .attrs
                        .staff_tunings
                        .iter()
                        .filter(|(line, _)| *line <= lines)
                        .map(|(_, midi)| *midi)
                        .collect(),
                    // MusicXML tuning is the open tuning before the capo, and
                    // frets count from the capo, matching TablatureConfig.
                    capo: self.attrs.staff_capo.unwrap_or(0),
                };
                staff.presentation.kind = StaffKind::Tablature;
                if staff.measures.len() <= 1 {
                    staff.tablature = Some(config);
                } else if let Some(measure) = staff.measures.last_mut() {
                    measure.tablature_change = Some(config);
                }
            }
        }
        Ok(())
    }

    /// `<duration>` closed.
    pub(super) fn end_duration(&mut self) -> Result<(), Error> {
        let duration = self
            .current_text
            .trim()
            .parse::<u32>()
            .map_err(|_| Error::Xml("invalid backup duration".into()))?;
        self.cursor.measure_cursor_ticks =
            match self.cursor.measure_cursor_ticks.checked_sub(duration) {
                Some(cursor) => cursor,
                None => {
                    self.cursor.backup_deficit_ticks = self
                        .cursor
                        .backup_deficit_ticks
                        .saturating_add(duration - self.cursor.measure_cursor_ticks);
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.backup-underflow",
                        "<backup> moves before the measure start; clamped to the start",
                    );
                    diagnostic.source_location = Some(format!(
                        "/score-partwise/measure[{n}]/backup",
                        n = self.cursor.current_measure_number
                    ));
                    self.tolerated.push(diagnostic);
                    0
                }
            };
        self.cursor.last_note_start = None;
        self.cursor.last_note_cross_home = None;
        Ok(())
    }

    /// `<measure>` closed.
    pub(super) fn end_measure(&mut self) -> Result<(), Error> {
        self.cursor.measure_ordinal += 1;
        let bar_keys = std::mem::take(&mut self.attrs.bar_keys);
        if bar_keys.iter().any(|change| change.position_beats > 0.0)
            && let Some(pi) = self.part_index
            && let Some(measure) = self.score.parts[pi].staves[0].measures.last_mut()
        {
            measure.mid_keys = bar_keys;
        }
        if !self.harmony.pending_figured_groups.is_empty() {
            if let Some(pi) = self.part_index
                && let Some(measure) = self.score.parts[pi].staves[0].measures.last_mut()
            {
                attach_pending_figured_bass(
                    measure,
                    &mut self.harmony.pending_figured_groups,
                    &mut self.harmony.pending_figured_texts,
                    f64::from(self.cursor.measure_cursor_ticks)
                        / f64::from(self.cursor.current_divisions.max(1)),
                    0,
                );
            }
            self.harmony.pending_figured_groups.clear();
            self.harmony.pending_figured_texts.clear();
            self.tolerated.push(crate::Diagnostic::warning(
                "musicxml.figured-bass-without-following-note",
                "Figured bass has no following regular note; staff ownership is uncertain",
            ));
        }
        // Content shorter than the time signature is an authored pickup or
        // irregular bar: keep its length instead of padding it with rests. Notes
        // whose written values fill the bar exactly keep it regular even when
        // their durations add up differently (durations rounded to a coarse
        // `divisions`, such as sixteenths of 4 ticks when a quarter has 17).
        let written_fill = self.part_index.is_some_and(|pi| {
            let bar_beats = self.attrs.current_time.total_beats();
            let bars = self.score.parts[pi].staves[0].measures.len();
            let mut longest: f64 = 0.0;
            for staff in &self.score.parts[pi].staves {
                if staff.measures.len() != bars {
                    continue;
                }
                if let Some(measure) = staff.measures.last() {
                    for voice in &measure.voices {
                        // A lone whole rest is how a full-measure rest is kept,
                        // whatever its bar's length, so it says nothing about it.
                        if matches!(voice.as_slice(), [only] if only.is_rest
                            && only.duration == Duration::Whole
                            && only.dot_count == 0
                            && only.tuplet.is_none())
                        {
                            continue;
                        }
                        longest = longest.max(voice.iter().map(Note::beats).sum());
                    }
                }
            }
            (longest - bar_beats).abs() < 1e-6
        });
        let actual_length =
            musicxml_measure_ticks(&self.attrs.current_time, self.cursor.current_divisions)
                .ok()
                .filter(|bar_ticks| {
                    self.cursor.measure_content_ticks > 0
                        && self.cursor.measure_content_ticks != *bar_ticks
                        && !written_fill
                })
                .and_then(|_| {
                    MeasureLength::from_ticks(
                        self.cursor.measure_content_ticks,
                        self.cursor.current_divisions,
                    )
                });
        if let Some(pi) = self.part_index {
            let bar_index = self.score.parts[pi].staves[0].measures.len();
            for staff in &mut self.score.parts[pi].staves {
                if staff.measures.len() == bar_index
                    && let Some(measure) = staff.measures.last_mut()
                {
                    measure.actual_length = actual_length;
                }
            }
        }
        if let Some(pi) = self.part_index
            && let Some(m) = self.score.parts[pi].staves[0].measures.last_mut()
        {
            let total_beats = actual_length
                .and_then(|length| length.beats())
                .unwrap_or_else(|| self.attrs.current_time.total_beats());
            for (slot, voice) in m.voices.iter_mut().enumerate() {
                if voice.is_empty()
                    || (voice.len() == 1 && self.cursor.measure_rest_slots.contains(&slot))
                {
                    continue;
                }
                let mut used: f64 = voice.iter().map(|n| n.beats()).sum();
                // A remainder shorter than a sixty-fourth (playback-only notes
                // of odd lengths) is left open: a rest would overfill the bar.
                while total_beats - used >= Duration::SixtyFourth.beats(0) - 1e-9 {
                    let remaining = total_beats - used;
                    // Time the source leaves empty is filled with hidden
                    // rests: MusicXML draws nothing there.
                    let mut rest = Note::rest(Duration::whole_filling_beats(remaining));
                    rest.hidden = true;
                    used += rest.beats();
                    voice.push(rest);
                }
            }
        }
        if let (Some(pi), Some(count)) = (self.part_index, self.attrs.measure_repeat_active) {
            // The measure's written content (typically a rest) stands for the
            // repeated measures: store a playable copy of them instead.
            let bar_index = self.score.parts[pi].staves[0].measures.len();
            let back = usize::from(count);
            for staff in &mut self.score.parts[pi].staves {
                if staff.measures.len() != bar_index || bar_index <= back {
                    continue;
                }
                let source = staff.measures[bar_index - 1 - back].clone();
                if let Some(target) = staff.measures.last_mut() {
                    target.repeat_content_from(&source);
                    if count == 1 {
                        target.measure_repeat = Some(1);
                    }
                }
            }
        }
        Ok(())
    }
}
