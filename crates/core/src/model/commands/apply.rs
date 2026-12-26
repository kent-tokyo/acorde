use super::*;

/// Upper bound for `NewScore`, matching the importers' measure limit, so that one command
/// cannot exhaust host memory.
const MAX_NEW_SCORE_MEASURES: u32 = 10_000;

pub fn apply_command(cmd: &Command, score: &mut Score) -> Result<(), Error> {
    match cmd {
        Command::AddNote(c) => apply_add_note(c, score),
        Command::AddPitch(c) => apply_add_pitch(c, score),
        Command::SetDuration(c) => apply_set_duration(c, score),
        Command::DeleteNote(c) => apply_delete_note(c, score),
        Command::AddMeasure(c) => apply_add_measure(c, score),
        Command::DeleteMeasure(c) => apply_delete_measure(c, score),
        Command::SetTempo(c) => {
            score.settings.tempo_bpm = c.bpm;
            Ok(())
        }
        Command::NewScore(c) => {
            if c.measure_count > MAX_NEW_SCORE_MEASURES {
                return Err(Error::InvalidCommand(format!(
                    "a new score holds at most {MAX_NEW_SCORE_MEASURES} measures"
                )));
            }
            let mut s = match c.template {
                Some(kind) => Score::template(kind),
                None => Score::new(
                    &c.title,
                    c.tempo_bpm,
                    c.time_numerator,
                    c.time_denominator,
                    c.key_fifths,
                    c.measure_count,
                ),
            };
            if c.template.is_some() {
                s.metadata.title = c.title.clone();
                s.metadata.composer = c.composer.clone();
                s.settings.tempo_bpm = c.tempo_bpm;
                s.settings.time_signature = TimeSignature {
                    numerator: c.time_numerator,
                    denominator: c.time_denominator,
                };
                s.settings.key_signature = KeySignature {
                    fifths: c.key_fifths,
                    mode: "major".to_string(),
                };
                for part in &mut s.parts {
                    for staff in &mut part.staves {
                        staff.measures.clear();
                        for i in 0..c.measure_count {
                            let mut m = Measure::empty(c.time_numerator, c.time_denominator);
                            m.number = i + 1;
                            staff.measures.push(m);
                        }
                    }
                }
            }
            *score = s;
            Ok(())
        }
        Command::AddHairpin(c) => apply_add_hairpin(c, score),
        Command::ToggleTie(c) => apply_toggle_tie(c, score),
        Command::SetDynamic(c) => apply_set_dynamic(c, score),
        Command::SetHiddenArticulations(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            if c.hidden.iter().any(|&i| i >= note.articulations.len()) {
                return Err(Error::InvalidCommand(
                    "hidden articulation index is out of range".into(),
                ));
            }
            let mut hidden = c.hidden.clone();
            hidden.sort_unstable();
            hidden.dedup();
            note.hidden_articulations = hidden;
            Ok(())
        }
        Command::SetDynamicPlacement(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .dynamic_above = c.above;
            Ok(())
        }
        Command::ToggleArticulation(c) => apply_toggle_articulation(c, score),
        Command::SetKeySignature(c) => {
            score.settings.key_signature = KeySignature {
                fifths: c.fifths,
                mode: "major".to_string(),
            };
            Ok(())
        }
        Command::SetTimeSignature(c) => apply_set_time_signature(c, score),
        Command::SetBarline(c) => apply_set_barline(c, score),
        Command::AddPart(c) => apply_add_part(c, score),
        Command::DeletePart(c) => apply_delete_part(c, score),
        Command::ReorderParts(c) => apply_reorder_parts(c, score),
        Command::SetMetadata(c) => apply_set_metadata(c, score),
        Command::SetRehearsalMark(c) => {
            for_each_measure_at(score, c.measure_index, |m| {
                m.rehearsal = c.text.clone();
            });
            Ok(())
        }
        Command::SetNavigationMark(c) => {
            for_each_measure_at(score, c.measure_index, |m| {
                m.navigation = c.mark.clone();
                m.navigation_text = None;
            });
            Ok(())
        }
        Command::SetChordSymbol(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .chord_symbol = c.chord.clone();
            Ok(())
        }
        Command::SetHarmonyRange(c) => {
            if let Some(end) = &c.end
                && !score
                    .parts
                    .get(end.part)
                    .and_then(|part| part.staves.get(end.staff))
                    .and_then(|staff| staff.measures.get(end.measure))
                    .and_then(|measure| measure.voices.get(end.voice))
                    .and_then(|voice| voice.get(end.note))
                    .is_some()
            {
                return Err(Error::InvalidCommand(
                    "harmony range end does not point to an existing note".into(),
                ));
            }
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            let chord = note.chord_symbol.as_mut().ok_or_else(|| {
                Error::InvalidCommand("cannot set a harmony range without a chord symbol".into())
            })?;
            chord.range_end = c.end.clone();
            Ok(())
        }
        Command::SetFiguredBass(c) => {
            for part in &mut score.parts {
                for staff in &mut part.staves {
                    if let Some(measure) = staff.measures.get_mut(c.measure_index) {
                        measure.figured_bass = c.figures.clone();
                    }
                }
            }
            Ok(())
        }
        Command::SetHarpPedalDiagrams(c) => {
            let measure = score
                .parts
                .get_mut(c.part_index)
                .ok_or(Error::PartNotFound(c.part_index))?
                .staves
                .get_mut(c.staff_index)
                .ok_or(Error::StaffNotFound(c.staff_index))?
                .measures
                .get_mut(c.measure_index)
                .ok_or(Error::MeasureNotFound(c.measure_index))?;
            measure.harp_pedal_diagrams = c.diagrams.clone();
            Ok(())
        }
        Command::SetAccordionRegistrations(c) => {
            if c.registrations.iter().any(|r| {
                !(r.position_beats.is_finite() && r.position_beats >= 0.0)
                    || r.middle > 3
                    || !(r.high || r.low || r.middle > 0)
            }) {
                return Err(Error::InvalidCommand(
                    "a registration needs a position, 0 to 3 middle dots and at least one dot"
                        .into(),
                ));
            }
            let measure = score
                .parts
                .get_mut(c.part_index)
                .ok_or(Error::PartNotFound(c.part_index))?
                .staves
                .get_mut(c.staff_index)
                .ok_or(Error::StaffNotFound(c.staff_index))?
                .measures
                .get_mut(c.measure_index)
                .ok_or(Error::MeasureNotFound(c.measure_index))?;
            measure.accordion_registrations = c.registrations.clone();
            Ok(())
        }
        Command::SetBellowsMarks(c) => {
            if c.marks
                .iter()
                .any(|m| !(m.position_beats.is_finite() && m.position_beats >= 0.0))
            {
                return Err(Error::InvalidCommand(
                    "bellows mark position must be finite and not negative".into(),
                ));
            }
            let measure = score
                .parts
                .get_mut(c.part_index)
                .ok_or(Error::PartNotFound(c.part_index))?
                .staves
                .get_mut(c.staff_index)
                .ok_or(Error::StaffNotFound(c.staff_index))?
                .measures
                .get_mut(c.measure_index)
                .ok_or(Error::MeasureNotFound(c.measure_index))?;
            measure.bellows_marks = c.marks.clone();
            Ok(())
        }
        Command::SetTimedDynamics(c) => {
            let measure = score
                .parts
                .get_mut(c.part_index)
                .ok_or(Error::PartNotFound(c.part_index))?
                .staves
                .get_mut(c.staff_index)
                .ok_or(Error::StaffNotFound(c.staff_index))?
                .measures
                .get_mut(c.measure_index)
                .ok_or(Error::MeasureNotFound(c.measure_index))?;
            measure.timed_dynamics = c.dynamics.clone();
            Ok(())
        }
        Command::SetGrace(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            if note.is_rest {
                return Err(Error::InvalidCommand(
                    "cannot make a rest into a grace note".into(),
                ));
            }
            note.is_grace = c.is_grace;
            note.grace_slash = c.slash;
            Ok(())
        }
        Command::SetOttava(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            note.ottava_start = c.ottava_start;
            note.ottava_end = c.ottava_end;
            Ok(())
        }
        Command::SetLyric(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            match c.verse.unwrap_or(1) {
                0 => Err(Error::InvalidCommand(
                    "lyric verse numbers start at 1".into(),
                )),
                1 => {
                    note.lyric = c.lyric.clone();
                    Ok(())
                }
                verse if verse > VerseLyric::MAX_VERSE => Err(Error::InvalidCommand(format!(
                    "lyric verse {verse} exceeds {}",
                    VerseLyric::MAX_VERSE
                ))),
                verse => {
                    note.additional_lyrics.retain(|entry| entry.verse != verse);
                    if let Some(lyric) = &c.lyric {
                        note.additional_lyrics.push(VerseLyric {
                            verse,
                            lyric: lyric.clone(),
                        });
                        note.additional_lyrics.sort_by_key(|entry| entry.verse);
                    }
                    Ok(())
                }
            }
        }
        Command::SetMultiRest(c) => {
            for_each_measure_at(score, c.measure_index, |m| {
                m.multi_rest_count = c.count;
            });
            Ok(())
        }
        Command::AddPedal(c) => apply_add_pedal(c, score),
        Command::SetVolta(c) => {
            for_each_measure_at(score, c.measure_index, |m| {
                m.volta = c.volta.clone();
            });
            Ok(())
        }
        Command::SetClef(c) => apply_set_clef(c, score),
        Command::SetPartName(c) => apply_set_part_name(c, score),
        Command::SetMidiInstrument(c) => apply_set_midi_instrument(c, score),
        Command::SetPercussionKit(c) => apply_set_percussion_kit(c, score),
        Command::SetInstrumentDefinition(c) => apply_set_instrument_definition(c, score),
        Command::SetMeasureInstrumentChange(c) => apply_set_measure_instrument_change(c, score),
        Command::SetMeasureTablatureChange(c) => apply_set_measure_tablature_change(c, score),
        Command::SetMidMeasureClefs(c) => apply_set_mid_measure_clefs(c, score),
        Command::UpsertScoreView(c) => apply_upsert_score_view(c, score),
        Command::RemoveScoreView(c) => apply_remove_score_view(c, score),
        Command::SetTranspose(c) => apply_set_transpose(c, score),
        Command::TransposeStaffRegion(c) => apply_transpose_staff_region(c, score),
        Command::SetTempoAtMeasure(c) => {
            for_each_measure_at(score, c.measure_index, |m| {
                m.tempo = c.bpm;
            });
            Ok(())
        }
        Command::SetTempoRampAtMeasure(c) => {
            for_each_measure_at(score, c.measure_index, |m| {
                m.tempo_ramp_to = c.target_bpm;
            });
            Ok(())
        }
        Command::PasteVoice(c) => apply_paste_voice(c, score),
        Command::PasteRange(c) => apply_paste_range(c, score),
        Command::PasteScoreFragment(c) => apply_paste_score_fragment(c, score),
        Command::ExchangeVoices(c) => apply_exchange_voices(c, score),
        Command::MoveOrCopyVoiceRange(c) => apply_move_or_copy_voice_range(c, score),
        Command::SplitMeasure(c) => apply_split_measure(c, score),
        Command::JoinMeasures(c) => apply_join_measures(c, score),
        Command::ImplodeStaves(c) => apply_implode_staves(c, score),
        Command::ExplodeVoices(c) => apply_explode_voices(c, score),
        Command::ExplodeChordPitches(c) => apply_explode_chord_pitches(c, score),
        Command::ScaleVoiceRange(c) => apply_scale_voice_range(c, score),
        Command::SetSystemBreak(c) => {
            for_each_measure_at(score, c.measure_index, |m| {
                m.system_break = c.value;
            });
            Ok(())
        }
        Command::SetPageBreak(c) => {
            for_each_measure_at(score, c.measure_index, |m| {
                m.page_break = c.value;
            });
            Ok(())
        }
        Command::SetSectionBreak(c) => {
            if c.measure_index >= score.measure_count() {
                return Err(Error::MeasureNotFound(c.measure_index));
            }
            for_each_measure_at(score, c.measure_index, |m| {
                m.section_break = c.value;
            });
            Ok(())
        }
        Command::ToggleSlur(c) => apply_toggle_slur(c, score),
        Command::AddStaff(c) => apply_add_staff(c, score),
        Command::DeleteStaff(c) => apply_delete_staff(c, score),
        Command::SetTuplet(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice_index,
                c.note_index,
            )?
            .tuplet = c.tuplet.clone();
            Ok(())
        }
        Command::RespellScore(c) => {
            respell_score(score, c.prefer_flat);
            Ok(())
        }
        Command::RespellScoreToKey(_) => {
            respell_score_to_key(score);
            Ok(())
        }
        Command::CycleEnharmonicSpelling(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            if note.is_rest || note.is_unpitched || note.pitches.is_empty() {
                return Err(Error::InvalidCommand(
                    "enharmonic spelling requires a pitched note".into(),
                ));
            }
            match c.pitch_index {
                Some(index) => {
                    let pitch = note.pitches.get_mut(index).ok_or_else(|| {
                        Error::InvalidCommand(format!("pitch index {index} out of range"))
                    })?;
                    *pitch = pitch.next_enharmonic();
                }
                None => {
                    for pitch in &mut note.pitches {
                        *pitch = pitch.next_enharmonic();
                    }
                }
            }
            Ok(())
        }
        Command::ResequenceRehearsalMarks(c) => apply_resequence_rehearsal_marks(c, score),
        Command::SetSystemBreakInterval(c) => apply_system_break_interval(c, score),
        Command::RemoveTrailingEmptyMeasures(_) => apply_remove_trailing_empty_measures(score),
        Command::UnrollRepeats(_) => unroll::apply_unroll_repeats(score),
        Command::RealizeChordSymbols(c) => realize::apply_realize_chord_symbols(c, score),
        Command::RespellStaffRegion(c) => {
            respell_staff_region(
                score,
                c.part_index,
                c.staff_index,
                c.start_measure,
                c.end_measure,
                c.policy,
            )?;
            Ok(())
        }
        Command::SetStem(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice_index,
                c.note_index,
            )?
            .stem_up = c.stem_up;
            Ok(())
        }
        Command::SetArpeggio(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice_index,
                c.note_index,
            )?;
            note.arpeggiate = c.direction;
            note.arpeggio_undirected = false;
            note.pitch_arpeggios.clear();
            if c.direction.is_none() {
                note.arpeggio_number = None;
            }
            Ok(())
        }
        Command::SetTechniqueText(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .technique_text = c.text.clone();
            Ok(())
        }
        Command::SetArpeggioNumber(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice_index,
                c.note_index,
            )?
            .arpeggio_number = c.number;
            Ok(())
        }
        Command::SetTupletDisplay(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice_index,
                c.note_index,
            )?
            .tuplet_display = c.display.clone();
            Ok(())
        }
        Command::SetGlissando(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            note.glissando_start = c.start;
            note.glissando_end = c.end;
            Ok(())
        }
        Command::SetCrossStaff(c) => {
            let staff_count = score
                .parts
                .get(c.part_index)
                .ok_or(Error::PartNotFound(c.part_index))?
                .staves
                .len();
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            if let Some(ref placement) = c.placement
                && placement.target_staff == c.staff_index
            {
                return Err(Error::InvalidCommand(
                    "cross-staff target must differ from source staff".into(),
                ));
            }
            if let Some(ref placement) = c.placement
                && placement.target_staff >= staff_count
            {
                return Err(Error::StaffNotFound(placement.target_staff));
            }
            note.cross_staff = c.placement.clone();
            Ok(())
        }
        Command::SetFingering(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            note.fingering = c.fingering;
            note.fingerings = c.fingering.into_iter().collect();
            Ok(())
        }
        Command::SetFingerings(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            note.fingerings = c.fingerings.clone();
            note.fingering = note.fingerings.first().copied();
            Ok(())
        }
        Command::SetStringNumber(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .string_number = c.string_number;
            Ok(())
        }
        Command::SetTabPosition(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            note.string_number = c.position.as_ref().map(|position| position.string);
            note.tab_position = c.position.clone();
            note.tab_positions = c.position.iter().cloned().collect();
            Ok(())
        }
        Command::SetGuitarTechnique(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .guitar_technique = c.technique.clone();
            Ok(())
        }
        Command::SetGuitarBendAlter(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .guitar_bend_alter_cents = c.alter_cents;
            Ok(())
        }
        Command::SetGuitarBendCurve(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .guitar_bend_curve = c.points.clone();
            Ok(())
        }
        Command::SetNoteHead(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .note_head = c.note_head.clone();
            Ok(())
        }
        Command::SetCue(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .is_cue = c.is_cue;
            Ok(())
        }
        Command::SetHidden(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .hidden = c.hidden;
            Ok(())
        }
        Command::SetUnpitched(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .is_unpitched = c.is_unpitched;
            Ok(())
        }
        Command::SetInstrumentId(c) => {
            get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?
            .instrument_id = c.instrument_id.clone();
            Ok(())
        }
        Command::SetNotePlacement(c) => {
            let note = get_note_mut(
                score,
                c.part_index,
                c.staff_index,
                c.measure_index,
                c.voice,
                c.note_index,
            )?;
            for value in [c.offset_x, c.offset_y, c.relative_x, c.relative_y] {
                if value.is_some_and(|value| !value.is_finite()) {
                    return Err(Error::InvalidCommand(
                        "note placement offsets must be finite".into(),
                    ));
                }
            }
            note.offset_x = c.offset_x;
            note.offset_y = c.offset_y;
            note.relative_x = c.relative_x;
            note.relative_y = c.relative_y;
            Ok(())
        }
        Command::SetExpressionText(c) => {
            for_each_measure_at(score, c.measure_index, |m| {
                m.expression_text = c.text.clone();
            });
            Ok(())
        }
        Command::SetMeasureText(c) => apply_set_measure_text(c, score),
        Command::SetScoreText(c) => apply_set_score_text(c, score),
        Command::SetScoreStyleOverrides(c) => apply_set_score_style_overrides(c, score),
        Command::SetObjectStyleOverrides(c) => apply_set_object_style_overrides(c, score),
        Command::SetTablatureConfig(c) => apply_set_tablature_config(c, score),
        Command::SetStaffPresentation(c) => apply_set_staff_presentation(c, score),
        Command::ToggleTrillLine(c) => apply_toggle_trill_line(c, score),
        Command::SetPartGroup(c) => {
            if let Some(group) = &c.group {
                score
                    .part_groups
                    .retain(|g| g.first_part != group.first_part || g.last_part != group.last_part);
                score.part_groups.push(group.clone());
            } else {
                // When None, the command carries no range info so we clear all groups.
                score.part_groups.clear();
            }
            Ok(())
        }
        Command::AddSpanner(c) => {
            if score
                .spanners
                .iter()
                .any(|spanner| spanner.id == c.spanner.id)
            {
                return Err(Error::InvalidCommand(format!(
                    "notation spanner id already exists: {}",
                    c.spanner.id
                )));
            }
            score.spanners.push(c.spanner.clone());
            Ok(())
        }
        Command::UpdateSpanner(c) => {
            let index = score
                .spanners
                .iter()
                .position(|spanner| spanner.id == c.spanner.id)
                .ok_or_else(|| {
                    Error::InvalidCommand(format!(
                        "notation spanner id does not exist: {}",
                        c.spanner.id
                    ))
                })?;
            let previous = score.spanners[index].clone();
            score.spanners[index] = c.spanner.clone();
            clear_legacy_spanner_endpoints(score, &previous);
            clear_legacy_spanner_endpoints(score, &c.spanner);
            Ok(())
        }
        Command::RemoveSpanner(c) => {
            let index = score
                .spanners
                .iter()
                .position(|spanner| spanner.id == c.id)
                .ok_or_else(|| {
                    Error::InvalidCommand(format!("notation spanner id does not exist: {}", c.id))
                })?;
            let removed = score.spanners.remove(index);
            clear_legacy_spanner_endpoints(score, &removed);
            Ok(())
        }
        Command::Batch(c) => {
            for cmd in &c.commands {
                apply_command(cmd, score)?;
            }
            Ok(())
        }
    }
}
