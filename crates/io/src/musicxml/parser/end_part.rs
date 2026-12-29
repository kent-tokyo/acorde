use super::*;

impl MusicXmlReader<'_> {
    /// `<part>` closed.
    pub(super) fn end_part(&mut self) -> Result<(), Error> {
        if let Some(pi) = self.part_index {
            let key = std::mem::take(&mut self.attrs.first_bar_key);
            let time = std::mem::take(&mut self.attrs.first_bar_time);
            let clefs = std::mem::take(&mut self.attrs.first_bar_clefs);
            for (si, index, staff_key) in std::mem::take(&mut self.attrs.staff_keys) {
                if let Some(measure) = self.score.parts[pi]
                    .staves
                    .get_mut(si)
                    .and_then(|staff| staff.measures.get_mut(index))
                {
                    measure.key_sig = Some(staff_key);
                }
            }
            for (si, staff) in self.score.parts[pi].staves.iter_mut().enumerate() {
                if let Some(measure) = staff.measures.first_mut() {
                    measure.key_unwritten = !key;
                    measure.time_unwritten = !time;
                    measure.clef_unwritten = !clefs.contains(&si);
                }
            }
            for record in self.spans.hairpin_records.drain(..) {
                let end = record.end.or_else(|| {
                    record.stop.and_then(|stop| {
                        end_hairpin_by_time(&mut self.score.parts[pi], &record.start, stop)
                    })
                });
                if let Some(end) = end {
                    let time = &self.score.settings.time_signature;
                    let part = &self.score.parts[pi];
                    let end_offset = record
                        .stop
                        .and_then(|stop| hairpin_offset(part, &end, true, stop, time));
                    let start_offset = record.written.and_then(|written| {
                        hairpin_offset(part, &record.start, false, written, time)
                    });
                    self.score.spanners.push({
                        let mut value = NotationSpanner::new(
                            format!("musicxml-hairpin-{}", self.score.spanners.len()),
                            match record.kind {
                                HairpinKind::Crescendo => NotationSpannerKind::HairpinCrescendo,
                                HairpinKind::Decrescendo => NotationSpannerKind::HairpinDecrescendo,
                            },
                            record.start,
                            end,
                        );
                        value.number = Some(record.number);
                        value.end_offset = end_offset;
                        value.start_offset = start_offset;
                        value.placement = record
                            .above
                            .map(|above| if above { "above" } else { "below" }.to_string());
                        value
                    });
                }
            }
        }
        self.spans.early_hairpin_stops.clear();
        self.spans.staff_hairpin_start_positions.clear();
        self.spans.staff_hairpin_fallbacks.clear();
        // Wedges still open at the end of the part have no stop to pair with.
        let mut unterminated = self
            .spans
            .open_hairpin_voices
            .drain()
            .map(|((staff, _), _)| staff)
            .collect::<Vec<_>>();
        unterminated.extend(
            self.spans
                .staff_hairpin_starts
                .drain()
                .map(|((staff, _), _)| staff),
        );
        unterminated.sort_unstable();
        unterminated.dedup();
        for staff in unterminated {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.unterminated-hairpin",
                "a wedge without a stop is not drawn",
            );
            diagnostic.source_location = Some(format!(
                "/score-partwise/part[{}]/staff[{}]/direction/wedge",
                self.score.parts.len(),
                staff + 1
            ));
            self.tolerated.push(diagnostic);
        }
        Ok(())
    }

    /// `<score-part>` closed.
    pub(super) fn end_score_part(&mut self) -> Result<(), Error> {
        if let Some(instruments) = self
            .part_list
            .part_percussion
            .get_mut(&self.part_list.score_part_id)
        {
            for instrument in instruments {
                if instrument.midi_unpitched.is_none() {
                    instrument.midi_unpitched = self
                        .part_list
                        .midi_unpitched_by_id
                        .get(&instrument.id)
                        .copied();
                }
                instrument.midi_program = self
                    .part_list
                    .midi_program_by_id
                    .get(&instrument.id)
                    .copied();
            }
        }
        self.part_list.midi_unpitched_by_id.clear();
        self.part_list.midi_program_by_id.clear();
        self.part_list.part_midi.insert(
            self.part_list.score_part_id.clone(),
            (
                self.part_list.pending_midi_channel,
                self.part_list.pending_midi_program,
                self.part_list.pending_midi_volume,
                self.part_list.pending_midi_pan,
            ),
        );
        self.part_list.part_names.insert(
            self.part_list.score_part_id.clone(),
            (
                self.part_list.pending_part_name.clone(),
                self.part_list.pending_part_abbreviation.clone(),
                self.part_list.pending_part_name_hidden,
                self.part_list.pending_part_abbreviation_hidden,
            ),
        );
        self.part_list.in_score_part = false;
        Ok(())
    }

    /// `<part-symbol>` closed.
    pub(super) fn end_part_symbol(&mut self) -> Result<(), Error> {
        let symbol = match self.current_text.trim() {
            "none" => PartGroupSymbol::None,
            "brace" => PartGroupSymbol::Brace,
            "line" => PartGroupSymbol::Line,
            "bracket" => PartGroupSymbol::Bracket,
            "square" => PartGroupSymbol::Square,
            _ => return Err(Error::Xml("invalid part-symbol value".into())),
        };
        if let (Some(pi), Some((top, bottom))) =
            (self.part_index, self.part_list.part_symbol_bounds.take())
        {
            let value = (symbol, top, bottom);
            if let Some(previous) = &self.part_list.part_symbols[pi] {
                if previous != &value {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.part-symbol-change-not-preserved",
                        "later part-symbol changes are not represented",
                    );
                    diagnostic.source_location = Some(format!(
                        "/score-partwise/part[{}]/measure[{}]/attributes/part-symbol",
                        pi + 1,
                        self.cursor.current_measure_number
                    ));
                    self.tolerated.push(diagnostic);
                }
            } else {
                self.part_list.part_symbols[pi] = Some(value);
            }
        }
        Ok(())
    }

    /// `<part-group>` closed.
    pub(super) fn end_part_group(&mut self) -> Result<(), Error> {
        if self.part_list.part_group_type == "start" {
            // <part-group type="start"> fires before the score-parts it covers,
            // so part_list_part_count is the 0-based index of the first covered part.
            self.part_list.open_groups.insert(
                self.part_list.part_group_number.clone(),
                (
                    self.part_list.part_list_part_count,
                    self.part_list.part_group_symbol.clone(),
                    self.part_list.part_group_barlines,
                ),
            );
        } else if self.part_list.part_group_type == "stop"
            && let Some((first_part, symbol, barlines_connect)) = self
                .part_list
                .open_groups
                .remove(&self.part_list.part_group_number)
        {
            let last_part = self.part_list.part_list_part_count.saturating_sub(1);
            if last_part >= first_part {
                self.score.part_groups.push(PartGroup {
                    first_part,
                    last_part,
                    symbol,
                    barlines_connect,
                });
            }
        }
        self.part_list.in_part_group = false;
        Ok(())
    }

    /// `<credit>` closed.
    pub(super) fn end_credit(&mut self) -> Result<(), Error> {
        let title_kind = self
            .header
            .credit_types
            .iter()
            .any(|kind| kind == "title" || kind == "subtitle");
        if title_kind
            && !self.header.credit_text.trim().is_empty()
            && (self.header.credit_page != 1
                || (self.header.credit_types.iter().any(|kind| kind == "title")
                    && !self.score.metadata.print_title.is_empty())
                || (self
                    .header
                    .credit_types
                    .iter()
                    .any(|kind| kind == "subtitle")
                    && !self.score.metadata.print_subtitle.is_empty()))
        {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.additional-title-credit-not-preserved",
                "additional or later-page title credit is not preserved",
            );
            diagnostic.source_location = Some("/score-partwise/credit".to_string());
            self.tolerated.push(diagnostic);
        }
        if self.header.credit_page == 1 && !self.header.credit_text.trim().is_empty() {
            let is_title = self.header.credit_types.iter().any(|kind| kind == "title");
            let is_subtitle = self
                .header
                .credit_types
                .iter()
                .any(|kind| kind == "subtitle");
            if self.header.credit_formatting_lost && (is_title || is_subtitle) {
                let mut diagnostic = crate::Diagnostic::warning(
                    "musicxml.credit-formatting-not-preserved",
                    "title credit text is retained, but individual formatting and positions are not preserved",
                );
                diagnostic.source_location =
                    Some("/score-partwise/credit/credit-words".to_string());
                self.tolerated.push(diagnostic);
            }
            if is_title && self.score.metadata.print_title.is_empty() {
                self.score.metadata.print_title = self.header.credit_text.trim().to_owned();
            } else if is_subtitle && self.score.metadata.print_subtitle.is_empty() {
                self.score.metadata.print_subtitle = self.header.credit_text.trim().to_owned();
            }
            // Older exports print the composer as an untyped, right-aligned credit.
            let text = self.header.credit_text.trim();
            if self.header.credit_types.is_empty()
                && self.header.credit_right
                && self.header.untyped_composer.is_empty()
                && !text.contains('©')
                && !text.to_ascii_lowercase().contains("copyright")
            {
                self.header.untyped_composer = text.to_owned();
            }
            if self.header.credit_types.is_empty() && self.header.credit_centered_top {
                self.header.untyped_title_credits.push(UntypedCredit {
                    font_size: self.header.credit_font_size,
                    default_y: self.header.credit_default_y,
                    text: self.header.credit_text.trim().to_owned(),
                });
            }
            // A composer or lyricist credit names the person when the
            // identification has no creator for them (PDMX exports, v103).
            for (kind, target) in [
                ("composer", &mut self.score.metadata.composer),
                ("lyricist", &mut self.score.metadata.lyricist),
            ] {
                if self.header.credit_types.iter().any(|k| k == kind) && target.is_empty() {
                    *target = self.header.credit_text.trim().to_owned();
                }
            }
            if self
                .header
                .credit_types
                .iter()
                .any(|kind| kind == "dedication")
                && self.score.metadata.print_dedication.is_empty()
            {
                self.score.metadata.print_dedication = self.header.credit_text.trim().to_owned();
            }
        }
        self.header.in_credit = false;
        Ok(())
    }
}
