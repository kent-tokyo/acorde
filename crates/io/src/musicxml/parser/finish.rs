use super::*;

impl MusicXmlReader<'_> {
    /// Settle what needs the whole document and hand over the score.
    pub(super) fn finish(mut self) -> Result<Score, Error> {
        if self.score.parts.is_empty() {
            return Err(Error::Empty);
        }
        if self.score.metadata.composer.trim().is_empty() {
            self.score.metadata.composer = std::mem::take(&mut self.header.untyped_composer);
        }
        apply_untyped_title_credits(&mut self.score.metadata, self.header.untyped_title_credits);
        self.spans
            .slur_events
            .sort_by(|(a, a_time, _), (b, b_time, _)| {
                a.part
                    .cmp(&b.part)
                    .then(a.measure.cmp(&b.measure))
                    .then_with(|| a_time.total_cmp(b_time))
            });
        let mut slur_open = HashMap::new();
        let mut slur_part = None;
        for (address, _, event) in self.spans.slur_events {
            if slur_part != Some(address.part) {
                slur_open.clear();
                slur_part = Some(address.part);
            }
            apply_spanner_event(
                &mut self.score,
                &mut slur_open,
                event,
                address,
                self.tolerated,
            )?;
        }
        for (part_index, id, position) in self.note.kit_display_positions {
            if let Some(instrument) = self.score.parts.get_mut(part_index).and_then(|part| {
                part.percussion_instruments
                    .iter_mut()
                    .find(|instrument| instrument.id == id)
            }) && instrument.staff_position.is_none()
            {
                instrument.staff_position = Some(position);
            }
        }
        // An unpitched note whose kit instrument (and so its sound) is unknown plays its display
        // pitch; say so once per part.
        for (part_index, part) in self.score.parts.iter().enumerate() {
            let unresolved = part
                .staves
                .iter()
                .flat_map(|staff| staff.measures.iter())
                .flat_map(|measure| measure.voices.iter().flatten())
                .any(|note| {
                    note.is_unpitched
                        && (0..note.pitches.len())
                            .any(|index| part.percussion_key(note, index).is_none())
                });
            if unresolved {
                let mut diagnostic = crate::Diagnostic::warning(
                    "musicxml.unpitched-without-instrument",
                    "an unpitched note names no percussion instrument with a <midi-unpitched> key; \
                     playback uses its display pitch",
                );
                diagnostic.source_location =
                    Some(format!("/score-partwise/part[{}]", part_index + 1));
                self.tolerated.push(diagnostic);
            }
        }
        for (part, symbol) in self.score.parts.iter_mut().zip(self.part_list.part_symbols) {
            pad_declared_staff_measures(part);
            // A MusicXML barline belongs to a part's measure. A secondary staff may
            // not have had a current measure when the barline event was read; copy
            // the primary staff's final barlines after all staves have been padded.
            if let Some((first, rest)) = part.staves.split_first_mut() {
                for staff in rest {
                    for (target, source) in staff.measures.iter_mut().zip(&first.measures) {
                        target.barline_left = source.barline_left.clone();
                        target.barline_right = source.barline_right.clone();
                    }
                }
            }
            let count = part.staves.len();
            if let Some((symbol, top, bottom)) = symbol {
                let first_staff = top.unwrap_or(0);
                let last_staff = bottom.unwrap_or_else(|| count.saturating_sub(1));
                if count == 0 || first_staff > last_staff || last_staff >= count {
                    return Err(Error::Xml(
                        "part-symbol staff range is out of bounds".into(),
                    ));
                }
                part.staff_groups.push(StaffGroup {
                    first_staff,
                    last_staff,
                    symbol,
                    barlines_connect: true,
                });
            } else if count > 1 {
                part.staff_groups.push(StaffGroup {
                    first_staff: 0,
                    last_staff: count - 1,
                    symbol: PartGroupSymbol::Brace,
                    barlines_connect: true,
                });
            }
            // The first staff's opening clef is read into its first bar; mirror it on the staff.
            if let Some(staff) = part.staves.first_mut()
                && let Some(clef) = staff
                    .measures
                    .first()
                    .and_then(|measure| measure.clef.clone())
            {
                staff.clef = clef;
            }
        }
        let bar_count = self
            .score
            .parts
            .iter()
            .flat_map(|part| &part.staves)
            .map(|staff| staff.measures.len())
            .max()
            .unwrap_or(0);
        let mut bar_starts = vec![0.0];
        for measure in 0..bar_count {
            bar_starts.push(bar_starts[measure] + self.score.playback_measure_beats(measure));
        }
        for (pi, staff, mi, mut event) in self.spans.timed_pedal_events {
            // A pedal belongs to its own staff's timeline: under another part's
            // meter a press late in a longer bar fell into the next one (Faltis's
            // "Heimkehr", voice in 3/2 over a 9/4 piano, v95 print holdout).
            let staff_starts = self
                .score
                .parts
                .get(pi)
                .and_then(|part| part.staves.get(staff))
                .map(|own| {
                    let mut starts = vec![0.0];
                    for measure in 0..own.measures.len() {
                        starts.push(
                            starts[measure]
                                + own.measure_beats(measure, &self.score.settings.time_signature),
                        );
                    }
                    starts
                });
            let bar_starts = staff_starts.as_ref().unwrap_or(&bar_starts);
            let bar_count = bar_starts.len().saturating_sub(1);
            let Some(&start) = bar_starts.get(mi) else {
                continue;
            };
            let absolute = start + event.position_beats;
            if absolute < 0.0 || absolute > *bar_starts.last().unwrap_or(&0.0) {
                self.tolerated.push(crate::Diagnostic::warning(
                    "musicxml.timed-pedal-outside-score",
                    "A pedal direction outside the score could not be assigned to a measure",
                ));
                continue;
            }
            let target = bar_starts
                .partition_point(|&value| value <= absolute)
                .saturating_sub(1)
                .min(bar_count.saturating_sub(1));
            event.position_beats = absolute - bar_starts[target];
            if let Some(measure) = self
                .score
                .parts
                .get_mut(pi)
                .and_then(|part| part.staves.get_mut(staff))
                .and_then(|staff| staff.measures.get_mut(target))
            {
                measure.timed_pedals.push(event);
            } else {
                self.tolerated.push(crate::Diagnostic::warning(
                    "musicxml.timed-pedal-missing-staff",
                    "A pedal direction references a missing staff",
                ));
            }
        }
        // Retain the legacy note flags when a direction lands exactly on a note. The
        // independent events remain authoritative for timed output and rendering.
        for part in &mut self.score.parts {
            for staff in &mut part.staves {
                for measure in &mut staff.measures {
                    for pedal in &measure.timed_pedals {
                        let target = measure.voices.iter_mut().find_map(|voice| {
                            let mut beat = 0.0;
                            voice.iter_mut().find(|note| {
                                let here = !note.is_grace
                                    && !note.is_cue
                                    && (beat - pedal.position_beats).abs() < 1e-9;
                                beat += note.beats();
                                here
                            })
                        });
                        if let Some(note) = target {
                            if pedal.down {
                                note.pedal_start = true;
                            } else {
                                note.pedal_end = true;
                            }
                        }
                    }
                }
            }
        }
        // Keep the older last-note flag when a drawn pedal line releases exactly
        // at that note's end. Off-note releases remain independent timed events.
        for spanner in self.score.spanners.clone() {
            if spanner.kind != NotationSpannerKind::Pedal {
                continue;
            }
            let address = &spanner.end;
            let Some(staff) = self
                .score
                .parts
                .get(address.part)
                .and_then(|part| part.staves.get(address.staff))
            else {
                continue;
            };
            let Some(voice) = staff
                .measures
                .get(address.measure)
                .and_then(|measure| measure.voices.get(address.voice))
            else {
                continue;
            };
            let Some(note) = voice.get(address.note) else {
                continue;
            };
            let end = bar_starts.get(address.measure).copied().unwrap_or(0.0)
                + voice
                    .iter()
                    .take(address.note)
                    .map(Note::beats)
                    .sum::<f64>()
                + note.beats();
            let has_release = staff
                .measures
                .iter()
                .enumerate()
                .any(|(measure_index, measure)| {
                    let start = bar_starts.get(measure_index).copied().unwrap_or(0.0);
                    measure.timed_pedals.iter().any(|pedal| {
                        !pedal.down
                            && pedal.number == spanner.number.unwrap_or(1)
                            && (start + pedal.position_beats - end).abs() < 1e-9
                    })
                });
            if has_release
                && (end - bar_starts.last().copied().unwrap_or(0.0)).abs() < 1e-9
                && let Some(note) = self
                    .score
                    .parts
                    .get_mut(address.part)
                    .and_then(|part| part.staves.get_mut(address.staff))
                    .and_then(|staff| staff.measures.get_mut(address.measure))
                    .and_then(|measure| measure.voices.get_mut(address.voice))
                    .and_then(|voice| voice.get_mut(address.note))
            {
                note.pedal_end = true;
            }
        }
        resolve_direction_dynamics(
            &mut self.score,
            self.direction.direction_dynamics,
            self.tolerated,
        );
        // A clef read before a staff's notes in a bar changes that bar. One read partway through
        // is a mid-bar change at that point, and one read after the bar's content (a cue for the
        // next system) takes effect at the next barline. A pitch never depends on its clef.
        for (part_index, staff_index, measure_index, offset, clef, display) in
            self.attrs.staff_clef_events
        {
            let Some(part) = self.score.parts.get_mut(part_index) else {
                continue;
            };
            // The bar ends where its longest voice on any staff ends.
            let bar_beats = part
                .staves
                .iter()
                .filter_map(|staff| staff.measures.get(measure_index))
                .flat_map(|measure| measure.voices.iter())
                .map(|voice| {
                    voice
                        .iter()
                        .filter(|note| !note.is_grace)
                        .map(Note::beats)
                        .sum::<f64>()
                })
                .fold(0.0, f64::max);
            let Some(staff) = part.staves.get_mut(staff_index) else {
                continue;
            };
            let previous = clef_in_effect(staff, measure_index, offset);
            if offset > 0.0 && offset < bar_beats - 1e-9 {
                if clef == previous
                    && let Some(measure) = staff.measures.get_mut(measure_index)
                {
                    measure
                        .repeated_clefs
                        .push(acorde_core::RepeatedClef::new(offset, clef.clone()));
                }
                if let Some(measure) = staff.measures.get_mut(measure_index)
                    && let Some(offset) = acorde_core::MeasureLength::from_beats(offset)
                    && clef != previous
                {
                    measure.mid_clefs.retain(|change| change.offset != offset);
                    measure.mid_clefs.push(acorde_core::MidMeasureClef {
                        offset,
                        clef: clef.clone(),
                    });
                    measure.mid_clefs.sort_by(|a, b| {
                        let beats = |change: &acorde_core::MidMeasureClef| {
                            change.offset.beats().unwrap_or(0.0)
                        };
                        beats(a).total_cmp(&beats(b))
                    });
                }
                continue;
            }
            let target = if offset == 0.0 {
                measure_index
            } else {
                measure_index + 1
            };
            if target == 0 {
                staff.clef = clef.clone();
                if let Some(measure) = staff.measures.first_mut() {
                    measure.clef_display = display;
                }
            } else if let Some(measure) = staff.measures.get_mut(target) {
                if clef == previous && measure.clef.is_none() {
                    measure
                        .repeated_clefs
                        .push(acorde_core::RepeatedClef::new(0.0, clef.clone()));
                }
                measure.clef = (clef != previous || measure.clef.is_some()).then(|| clef.clone());
                measure.clef_display = measure.clef.as_ref().and(display);
            }
        }
        for measure in self
            .score
            .parts
            .iter_mut()
            .flat_map(|part| &mut part.staves)
            .flat_map(|staff| &mut staff.measures)
        {
            measure.figured_bass_groups.sort_by(|a, b| {
                a.voice
                    .cmp(&b.voice)
                    .then_with(|| a.position_beats.total_cmp(&b.position_beats))
            });
            if let Some(last) = measure.figured_bass_groups.last() {
                measure.figured_bass = last.figures.clone();
            }
        }
        // The score's signatures are the opening ones (as the ABC and MuseScore readers set them);
        // later changes stay on their measures. `current_time` and `current_key` hold the last
        // ones read, so they are not used here.
        if let Some(opening) = self
            .score
            .parts
            .iter()
            .filter_map(|part| part.staves.first())
            .find_map(|staff| staff.measures.first())
        {
            if let Some(time) = &opening.time_sig {
                self.score.settings.time_signature = time.clone();
            }
            if let Some(key) = &opening.key_sig {
                self.score.settings.key_signature = key.clone();
            }
        }
        for (pi, measure, offset, program) in self.part_list.sound_program_changes {
            let start: f64 = (0..measure)
                .map(|m| self.score.playback_measure_beats(m))
                .sum();
            let part = &mut self.score.parts[pi];
            part.midi_program_changes.push(MidiProgramChange {
                tick: ((start + offset) * 480.0).round() as u64,
                channel: part.midi_channel,
                program,
            });
            part.midi_program_changes.sort_by_key(|change| change.tick);
        }

        Ok(self.score)
    }
}
