use super::*;

impl MusicXmlReader<'_> {
    /// A closing tag.
    pub(super) fn on_end(
        &mut self,
        reader: &mut Reader<&[u8]>,
        e: &quick_xml::events::BytesEnd<'_>,
    ) -> Result<(), Error> {
        self.depth = self.depth.saturating_sub(1);
        let tag = e.name().as_ref().to_string();
        match tag.as_str() {
            "part" => {
                self.end_part()?;
            }
            "glissando" if self.note.in_notations => {
                let text = self.current_text.trim();
                if !text.is_empty()
                    && let Some(event) =
                        self.spans
                            .note_spanner_events
                            .iter_mut()
                            .rev()
                            .find(|event| {
                                event.kind == NotationSpannerKind::Glissando && event.text.is_none()
                            })
                {
                    event.text = Some(text.to_string());
                }
            }
            "instrument-name" if self.part_list.in_score_instrument => {
                let name = self.current_text.trim();
                if !name.is_empty() {
                    self.part_list.score_instrument_name = Some(name.to_string());
                }
            }
            "part-name" if self.part_list.in_score_part => {
                self.part_list.pending_part_name = self.current_text.trim().to_string();
                reader.config_mut().trim_text(true);
            }
            "part-abbreviation" if self.part_list.in_score_part => {
                self.part_list.pending_part_abbreviation = self.current_text.trim().to_string();
                reader.config_mut().trim_text(true);
            }
            // MusicXML numbers percussion keys 1–128; the model holds the 0-based GM key.
            "midi-unpitched" if self.part_list.in_score_instrument => {
                self.part_list.score_instrument_key = musicxml_midi_unpitched(&self.current_text);
            }
            "midi-unpitched" if self.part_list.in_midi_instrument => {
                if let Some(key) = musicxml_midi_unpitched(&self.current_text) {
                    self.part_list
                        .midi_unpitched_by_id
                        .insert(self.part_list.midi_instrument_id.clone(), key);
                }
            }
            "score-instrument" if self.part_list.in_score_instrument => {
                if !self.part_list.score_instrument_id.is_empty() {
                    self.part_list
                        .part_percussion
                        .entry(self.part_list.score_part_id.clone())
                        .or_default()
                        .push({
                            let mut value = PercussionInstrument::default();
                            value.id = self.part_list.score_instrument_id.clone();
                            value.name = self.part_list.score_instrument_name.take();
                            value.midi_unpitched = self.part_list.score_instrument_key;
                            value
                        });
                }
                self.part_list.in_score_instrument = false;
                self.part_list.score_instrument_id.clear();
                self.part_list.score_instrument_key = None;
            }
            "midi-instrument" if self.part_list.in_score_part => {
                self.part_list.in_midi_instrument = false;
            }
            "midi-instrument" => self.part_list.in_sound_midi_instrument = false,
            "midi-program" if self.part_list.in_sound_midi_instrument => {
                if let (Some(pi), Ok(program)) =
                    (self.part_index, self.current_text.trim().parse::<u16>())
                {
                    let measure = self.score.parts[pi].staves[0]
                        .measures
                        .len()
                        .saturating_sub(1);
                    self.part_list.sound_program_changes.push((
                        pi,
                        measure,
                        f64::from(self.cursor.measure_cursor_ticks)
                            / f64::from(self.cursor.current_divisions.max(1)),
                        program.saturating_sub(1).min(127) as u8,
                    ));
                }
            }
            "score-part" if self.part_list.in_score_part => {
                self.end_score_part()?;
            }
            "group-symbol" if self.part_list.in_part_group => {
                self.part_list.part_group_symbol = match self.current_text.trim() {
                    "none" => PartGroupSymbol::None,
                    "square" => PartGroupSymbol::Square,
                    "brace" => PartGroupSymbol::Brace,
                    "line" => PartGroupSymbol::Line,
                    _ => PartGroupSymbol::Bracket,
                };
            }
            "part-symbol" => {
                self.end_part_symbol()?;
            }
            "group-barline" if self.part_list.in_part_group => {
                self.part_list.part_group_barlines = self.current_text.trim() == "yes";
            }
            "part-group" if self.part_list.in_part_group => {
                self.end_part_group()?;
            }
            "midi-channel" if self.part_list.in_midi_instrument => {
                self.part_list.pending_midi_channel = self
                    .current_text
                    .parse::<u16>()
                    .unwrap_or(1)
                    .saturating_sub(1)
                    .min(15) as u8;
            }
            "midi-program" if self.part_list.in_midi_instrument => {
                self.part_list.pending_midi_program = self
                    .current_text
                    .parse::<u16>()
                    .unwrap_or(1)
                    .saturating_sub(1)
                    .min(127) as u8;
                self.part_list.midi_program_by_id.insert(
                    self.part_list.midi_instrument_id.clone(),
                    self.part_list.pending_midi_program,
                );
            }
            "volume" if self.part_list.in_midi_instrument => {
                self.part_list.pending_midi_volume = volume_to_cc(self.current_text.trim());
            }
            "pan" if self.part_list.in_midi_instrument => {
                self.part_list.pending_midi_pan = pan_to_cc(self.current_text.trim());
            }
            "root" if self.harmony.in_harmony => self.harmony.in_harmony_root = false,
            "numeral" if self.harmony.in_harmony => self.harmony.in_harmony_numeral = false,
            "numeral-key" if self.harmony.in_harmony_numeral => self.harmony.in_numeral_key = false,
            "numeral-root" if self.harmony.in_harmony_numeral => {
                if let Some(numeral) = &mut self.harmony.harmony_written.numeral {
                    numeral.root = self.current_text.trim().parse().unwrap_or(1);
                }
            }
            "numeral-alter" if self.harmony.in_harmony_numeral => {
                if let Some(numeral) = &mut self.harmony.harmony_written.numeral {
                    numeral.alter = self
                        .current_text
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .unwrap_or(0.0);
                }
            }
            "numeral-fifths" if self.harmony.in_numeral_key => {
                if let Some(key) = self
                    .harmony
                    .harmony_written
                    .numeral
                    .as_mut()
                    .and_then(|n| n.key.as_mut())
                {
                    key.fifths = self.current_text.trim().parse().unwrap_or(0);
                }
            }
            "numeral-mode" if self.harmony.in_numeral_key => {
                if let Some(key) = self
                    .harmony
                    .harmony_written
                    .numeral
                    .as_mut()
                    .and_then(|n| n.key.as_mut())
                {
                    key.mode = self.current_text.trim().to_owned();
                }
            }
            "inversion" if self.harmony.in_harmony => {
                self.harmony.harmony_written.inversion = self.current_text.trim().parse().ok()
            }
            "bass" if self.harmony.in_harmony => self.harmony.in_harmony_bass = false,
            "degree-value" if self.harmony.in_harmony_degree => {
                self.harmony.harmony_degree_value = self.current_text.trim().to_string();
            }
            "degree-alter" if self.harmony.in_harmony_degree => {
                self.harmony.harmony_degree_alter = self.current_text.trim().to_string();
            }
            "degree-type" if self.harmony.in_harmony_degree => {
                self.harmony.harmony_degree_type = self.current_text.trim().to_string();
            }
            "degree" if self.harmony.in_harmony_degree => {
                if let Ok(value) = self.harmony.harmony_degree_value.parse::<u8>()
                    && value > 0
                {
                    self.harmony.harmony_degrees.push(ChordDegree {
                        value,
                        alter: self
                            .harmony
                            .harmony_degree_alter
                            .parse::<f32>()
                            .unwrap_or(0.0)
                            .round() as i8,
                        kind: self.harmony.harmony_degree_type.clone(),
                    });
                }
                self.harmony.in_harmony_degree = false;
            }
            "root-step" if self.harmony.in_harmony_root => {
                self.harmony.harmony_root_step = self.current_text.trim().to_string();
            }
            "root-alter" if self.harmony.in_harmony_root => {
                self.harmony.harmony_root_alter =
                    self.current_text.parse::<f32>().unwrap_or(0.0).round() as i8;
            }
            "bass-step" if self.harmony.in_harmony_bass => {
                self.harmony.harmony_bass_step = self.current_text.trim().to_string();
            }
            "bass-alter" if self.harmony.in_harmony_bass => {
                self.harmony.harmony_bass_alter =
                    self.current_text.parse::<f32>().unwrap_or(0.0).round() as i8;
            }
            "kind" if self.harmony.in_harmony => {
                self.harmony.harmony_kind = match (
                    self.current_text.trim(),
                    self.harmony.harmony_kind_text.as_deref(),
                ) {
                    ("other", Some("add9")) => "major-add9",
                    ("other", Some("madd9")) => "minor-add9",
                    (kind, _) => kind,
                }
                .to_string();
            }
            "function" if self.harmony.in_harmony => {
                let value = self.current_text.trim();
                self.harmony.harmony_function = (!value.is_empty()).then(|| value.to_string());
            }
            "harmony" => {
                self.end_harmony()?;
            }
            "figure-number" if self.harmony.in_figured_bass => {
                let value = self.current_text.trim();
                if !value.is_empty() {
                    self.harmony.figured_figure_number = value.to_string();
                }
            }
            "figure-alter" if self.harmony.in_figured_bass => {
                self.harmony.figured_figure_alter = self.current_text.trim().to_string();
            }
            "prefix" if self.harmony.in_figured_bass => {
                self.harmony.figured_figure_prefix = self.current_text.trim().to_string();
            }
            "suffix" if self.harmony.in_figured_bass => {
                self.harmony.figured_figure_suffix = self.current_text.trim().to_string();
            }
            "figure" if self.harmony.in_figured_figure => {
                self.end_figure()?;
            }
            "figured-bass" => {
                self.end_figured_bass()?;
            }
            "work" => self.header.in_work = false,
            "identification" => self.header.in_identification = false,
            "bar-style" if self.cursor.in_barline && self.cursor.barline_location == "right" => {
                let authored = self.current_text.trim();
                if matches!(
                    authored,
                    "heavy" | "heavy-heavy" | "heavy-light" | "tick" | "short"
                ) && let Some(pi) = self.part_index
                {
                    for staff in &mut self.score.parts[pi].staves {
                        if let Some(m) = staff.measures.last_mut() {
                            m.barline_right_style = Some(authored.to_owned());
                        }
                    }
                }
                let style = match authored {
                    "light-heavy" | "heavy-heavy" => Some(Barline::Final),
                    "light-light" => Some(Barline::Double),
                    "dashed" => Some(Barline::Dashed),
                    "dotted" => Some(Barline::Dotted),
                    "none" => Some(Barline::Invisible),
                    _ => None,
                };
                if let (Some(style), Some(pi)) = (style, self.part_index) {
                    for staff in &mut self.score.parts[pi].staves {
                        if let Some(m) = staff.measures.last_mut()
                            && matches!(m.barline_right, Barline::Normal)
                        {
                            m.barline_right = style.clone();
                        }
                    }
                }
            }
            "barline" => self.cursor.in_barline = false,
            "pedal-tuning" if self.direction.in_harp_pedal_tuning => {
                self.direction.in_harp_pedal_tuning = false;
                let index = match self.direction.harp_pedal_step {
                    Step::D => 0,
                    Step::C => 1,
                    Step::B => 2,
                    Step::E => 3,
                    Step::F => 4,
                    Step::G => 5,
                    Step::A => 6,
                };
                let position = match self.direction.harp_pedal_alter {
                    -1 => HarpPedalPosition::Flat,
                    1 => HarpPedalPosition::Sharp,
                    _ => HarpPedalPosition::Natural,
                };
                if let Some(diagram) = self.direction.pending_harp_pedal_diagram.as_mut() {
                    diagram.positions[index] = position;
                }
            }
            "harp-pedals" if self.direction.in_harp_pedals => {
                self.direction.in_harp_pedals = false;
                if let Some(diagram) = self.direction.pending_harp_pedal_diagram.take() {
                    self.direction.pending_harp_pedal_diagrams.push(diagram);
                }
            }
            "accordion-middle" => {
                if let Some(registration) = self.direction.pending_accordion_registration.as_mut() {
                    registration.middle = self
                        .current_text
                        .trim()
                        .parse::<u8>()
                        .unwrap_or(1)
                        .clamp(1, 3);
                }
            }
            "accordion-registration" => {
                if let Some(registration) = self.direction.pending_accordion_registration.take() {
                    self.direction
                        .pending_accordion_registrations
                        .push(registration);
                }
            }
            "direction-type" => self.direction.in_direction_type = false,
            "beat-unit" if self.direction.in_metronome => {
                self.direction.metronome_beat_unit = match self.current_text.trim() {
                    "whole" => Some(Duration::Whole),
                    "half" => Some(Duration::Half),
                    "quarter" => Some(Duration::Quarter),
                    "eighth" => Some(Duration::Eighth),
                    "16th" => Some(Duration::Sixteenth),
                    "32nd" => Some(Duration::ThirtySecond),
                    "64th" => Some(Duration::SixtyFourth),
                    "breve" => Some(Duration::Breve),
                    "long" => Some(Duration::Longa),
                    _ => None,
                };
            }
            "per-minute" if self.direction.in_metronome => {
                self.direction.metronome_per_minute = Some(self.current_text.trim().to_owned());
            }
            "metronome" if self.direction.in_metronome => {
                self.end_metronome()?;
            }
            "direction" => {
                self.end_direction()?;
            }
            "attributes" => {
                // The measure is created before its child attributes are parsed. Apply
                // the completed state here so the first measure is not stuck with the
                // defaults (and later per-measure changes remain addressable).
                // An `<attributes>` with only a clef, say, restates neither meter nor
                // key; the first bar always states both.
                if let Some(pi) = self.part_index
                    && let measures = &mut self.score.parts[pi].staves[0].measures
                    && let first = measures.len() == 1
                    && let Some(m) = measures.last_mut()
                {
                    if first || self.attrs.time_written {
                        m.time_sig = Some(self.attrs.current_time.clone());
                        m.time_symbol = self.attrs.current_time_symbol;
                        m.time_display = self.attrs.current_time_display.clone();
                        m.time_sig_hidden = self.attrs.current_time_hidden;
                    }
                    if first {
                        self.attrs.first_bar_key |= self.attrs.key_written;
                        self.attrs.first_bar_time |= self.attrs.time_written;
                    }
                    if first || self.attrs.key_written {
                        m.key_sig = Some(self.attrs.current_key.clone());
                        m.key_steps = self.attrs.current_key_steps.clone();
                    }
                    if std::mem::take(&mut self.attrs.first_staff_bar_clef_read) {
                        m.clef = Some(self.attrs.current_clef.clone());
                        m.clef_display = self.attrs.current_clef_display.clone();
                    }
                }
            }
            "words" if self.direction.in_direction_type => {
                self.end_words(reader)?;
            }
            "other-direction" if self.direction.in_direction_type => {
                if self.current_text.trim() == BELLOWS_CHANGE_TEXT {
                    self.direction
                        .pending_bellows
                        .push(BellowsDirection::Change);
                } else {
                    self.direction.pending_section_break =
                        self.current_text.trim() == "acorde:section-break";
                }
            }
            "rehearsal" if self.direction.in_direction_type => {
                reader.config_mut().trim_text(true);
                if !self.current_text.is_empty() {
                    if let Some(previous) = self.direction.pending_rehearsal.as_mut() {
                        if self.direction.pending_rehearsal_parts.is_empty() {
                            self.direction
                                .pending_rehearsal_parts
                                .push(previous.clone());
                        }
                        self.direction
                            .pending_rehearsal_parts
                            .push(self.current_text.clone());
                        previous.push_str(&self.current_text);
                        let mut diagnostic = crate::Diagnostic::warning(
                            "musicxml.rehearsal-components-flattened",
                            "multiple rehearsal components are joined; individual formatting and positions are not preserved",
                        );
                        diagnostic.source_location = Some(format!(
                            "/score-partwise/measure[{n}]/direction/rehearsal",
                            n = self.cursor.current_measure_number
                        ));
                        self.tolerated.push(diagnostic);
                    } else {
                        self.direction.pending_rehearsal = Some(self.current_text.clone());
                    }
                }
            }
            "work-title" if self.header.in_work => {
                reader.config_mut().trim_text(true);
                self.score.metadata.title = self.current_text.trim().to_owned();
            }
            "work-number" if self.header.in_work => {
                reader.config_mut().trim_text(true);
                self.score.metadata.work_number = self.current_text.trim().to_owned();
            }
            "credit-type" if self.header.in_credit => self
                .header
                .credit_types
                .push(self.current_text.trim().to_owned()),
            "credit-words" if self.header.in_credit => {
                reader.config_mut().trim_text(true);
                self.header.credit_text.push_str(&self.current_text);
            }
            "credit" if self.header.in_credit => {
                self.end_credit()?;
            }
            "movement-title" => {
                reader.config_mut().trim_text(true);
                let text = self.current_text.trim().to_owned();
                self.score.metadata.movement_title = text.clone();
                if self.score.metadata.title.is_empty()
                    || self.score.metadata.title == "Untitled Score"
                {
                    self.score.metadata.title = text;
                }
            }
            "creator" if self.header.in_identification => {
                reader.config_mut().trim_text(true);
                let text = self.current_text.trim();
                let target = match self.header.creator_type.as_str() {
                    "composer" => Some(&mut self.score.metadata.composer),
                    "lyricist" => Some(&mut self.score.metadata.lyricist),
                    _ => None,
                };
                if let Some(target) = target
                    && target.is_empty()
                    && !text.is_empty()
                {
                    *target = text.to_string();
                }
                self.header.creator_type.clear();
            }
            "rights" if self.header.in_identification => {
                reader.config_mut().trim_text(true);
                if self.score.metadata.copyright.is_empty() {
                    self.score.metadata.copyright = self.current_text.trim().to_string();
                }
            }
            "divisions" => {
                self.cursor.divisions_authored = true;
                self.cursor.current_divisions = self.current_text.parse().unwrap_or(480);
            }
            "beats" => {
                self.attrs.pending_beats_text = self.current_text.trim().to_owned();
                // Composite beats (`3+2`) are summed.
                let text = self.current_text.trim();
                let sum = text
                    .split('+')
                    .map(|part| part.trim().parse::<u32>().ok())
                    .try_fold(0u32, |total, part| total.checked_add(part?));
                self.attrs.pending_time_beats = sum.map(|sum| (sum, text.contains('+')));
                self.attrs.current_time.numerator = self.current_text.parse().unwrap_or(4);
            }
            "beat-type" => {
                if self.attrs.pending_time_text.len() < 16 {
                    self.attrs.pending_time_text.push((
                        std::mem::take(&mut self.attrs.pending_beats_text),
                        self.current_text.trim().to_owned(),
                    ));
                }
                self.attrs.current_time.denominator = self.current_text.parse().unwrap_or(4);
                if let (Some((beats, composite)), Ok(beat_type)) = (
                    self.attrs.pending_time_beats.take(),
                    self.current_text.trim().parse::<u32>(),
                ) && self.attrs.pending_time_parts.len() < 16
                {
                    self.attrs.pending_time_composite |= composite;
                    self.attrs.pending_time_parts.push((beats, beat_type));
                }
            }
            "time" => {
                self.end_time()?;
            }
            "key" => {
                if let Some((staff, previous, written)) = self.attrs.staff_key.take() {
                    let key = std::mem::replace(&mut self.attrs.current_key, previous);
                    self.attrs.key_written = written;
                    if let Some(pi) = self.part_index {
                        let measure = self.score.parts[pi].staves[0].measures.len();
                        self.attrs
                            .staff_keys
                            .push((staff, measure.saturating_sub(1), key));
                    }
                } else if self.attrs.bar_keys.len() < 64 {
                    let beats = f64::from(self.cursor.measure_cursor_ticks)
                        / f64::from(self.cursor.current_divisions.max(1));
                    let mut change =
                        acorde_core::MidMeasureKey::new(beats, self.attrs.current_key.clone());
                    change.steps = self.attrs.current_key_steps.clone();
                    self.attrs.bar_keys.push(change);
                }
            }
            "key-step" => {
                self.attrs.pending_key_step = Some(self.current_text.trim().to_owned());
            }
            "key-alter" => {
                if let Some(step) = self.attrs.pending_key_step.take()
                    && self.attrs.current_key_steps.len() < 16
                {
                    self.attrs
                        .current_key_steps
                        .push(acorde_core::KeyStep::new(step, self.current_text.trim()));
                }
            }
            "fifths" => {
                self.attrs.current_key.fifths = self.current_text.parse().unwrap_or(0);
            }
            "mode" => {
                self.attrs.current_key.mode = self.current_text.clone();
            }
            "sign" if self.attrs.in_clef => {
                self.attrs.clef_sign = self.current_text.trim().to_string();
            }
            "line" if self.attrs.in_clef => {
                self.attrs.clef_line = self.current_text.trim().parse().ok();
            }
            "clef-octave-change" if self.attrs.in_clef => {
                self.attrs.clef_octave_change = self.current_text.trim().parse().unwrap_or(0);
            }
            "clef" if self.attrs.in_clef => {
                self.end_clef()?;
            }
            "transpose" => {
                self.attrs.in_transpose = false;
                // Written-to-sounding interval: `<chromatic>` semitones plus
                // `<octave-change>` octaves (a guitar or a double bass sounds an octave
                // below its written notes), for the staff it names or every staff.
                let semitones = (self.attrs.transpose_chromatic + 12 * self.attrs.transpose_octaves)
                    .clamp(i32::from(i8::MIN), i32::from(i8::MAX))
                    as i8;
                if let Some(pi) = self.part_index {
                    for (staff_index, staff) in self.score.parts[pi].staves.iter_mut().enumerate() {
                        if self
                            .attrs
                            .transpose_staff
                            .is_none_or(|number| number == staff_index)
                        {
                            staff.transpose_semitones = semitones;
                        }
                    }
                }
            }
            "chromatic" if self.attrs.in_transpose => {
                self.attrs.transpose_chromatic = self.current_text.trim().parse().unwrap_or(0);
            }
            "octave-change" if self.attrs.in_transpose => {
                self.attrs.transpose_octaves = self.current_text.trim().parse().unwrap_or(0);
            }
            "step" if self.note.in_pitch => {
                self.note.note_step = match self.current_text.as_str() {
                    "C" => Step::C,
                    "D" => Step::D,
                    "E" => Step::E,
                    "F" => Step::F,
                    "G" => Step::G,
                    "A" => Step::A,
                    "B" => Step::B,
                    _ => Step::C,
                };
            }
            "pedal-step" if self.direction.in_harp_pedal_tuning => {
                self.direction.harp_pedal_step = match self.current_text.trim() {
                    "C" => Step::C,
                    "D" => Step::D,
                    "E" => Step::E,
                    "F" => Step::F,
                    "G" => Step::G,
                    "A" => Step::A,
                    "B" => Step::B,
                    _ => Step::C,
                };
            }
            "pedal-alter" if self.direction.in_harp_pedal_tuning => {
                self.direction.harp_pedal_alter =
                    self.current_text.trim().parse().unwrap_or(0).clamp(-1, 1);
            }
            "octave" if self.note.in_pitch => {
                self.note.note_octave = self.current_text.parse().unwrap_or(4);
            }
            "alter" if self.note.in_pitch => {
                let value = self.current_text.parse::<f32>().unwrap_or(0.0);
                self.note.note_alter = value.trunc().clamp(-127.0, 127.0) as i8;
                self.note.note_microtone_cents = ((value - self.note.note_alter as f32) * 100.0)
                    .round()
                    .clamp(-99.0, 99.0) as i16;
            }
            "pitch" => self.note.in_pitch = false,
            "display-step" if self.note.in_unpitched || self.note.note_rest => {
                self.note.note_rest_display = self.note.note_rest;
                self.note.note_step = match self.current_text.trim() {
                    "C" => Step::C,
                    "D" => Step::D,
                    "E" => Step::E,
                    "F" => Step::F,
                    "G" => Step::G,
                    "A" => Step::A,
                    "B" => Step::B,
                    _ => Step::C,
                };
            }
            "display-octave" if self.note.in_unpitched || self.note.note_rest => {
                self.note.note_octave = self.current_text.trim().parse().unwrap_or(4);
            }
            "unpitched" if self.note.in_unpitched => self.note.in_unpitched = false,
            "measure-style" => self.attrs.in_measure_style = false,
            "measure-repeat" if self.attrs.measure_repeat_start_pending => {
                self.attrs.measure_repeat_start_pending = false;
                self.attrs.measure_repeat_active =
                    Some(self.current_text.trim().parse::<u8>().unwrap_or(1).max(1));
            }
            "multiple-rest" if self.attrs.in_multiple_rest => {
                self.attrs.in_multiple_rest = false;
                let count: u8 = self.current_text.parse().unwrap_or(1);
                if count >= 2
                    && let Some(pi) = self.part_index
                    && let Some(m) = self.score.parts[pi].staves[0].measures.last_mut()
                {
                    m.multi_rest_count = Some(count);
                }
            }
            "staff-lines" if self.attrs.in_staff_details => {
                self.attrs.staff_lines = self.current_text.trim().parse().ok();
            }
            "tuning-step" if self.attrs.in_staff_tuning => {
                self.attrs.staff_tuning_step = match self.current_text.trim() {
                    "C" => Step::C,
                    "D" => Step::D,
                    "E" => Step::E,
                    "F" => Step::F,
                    "G" => Step::G,
                    "A" => Step::A,
                    "B" => Step::B,
                    _ => Step::C,
                };
            }
            "tuning-octave" if self.attrs.in_staff_tuning => {
                self.attrs.staff_tuning_octave = self.current_text.trim().parse().unwrap_or(4);
            }
            "tuning-alter" if self.attrs.in_staff_tuning => {
                self.attrs.staff_tuning_alter =
                    self.current_text.trim().parse().unwrap_or(0).clamp(-2, 2);
            }
            "staff-tuning" if self.attrs.in_staff_tuning => {
                self.attrs.in_staff_tuning = false;
                if let Some(line) = self.attrs.staff_tuning_line.take()
                    && (1..=64).contains(&line)
                {
                    let pitch = acorde_core::Pitch::with_alter(
                        self.attrs.staff_tuning_step.clone(),
                        self.attrs.staff_tuning_octave,
                        self.attrs.staff_tuning_alter,
                    )
                    .to_midi();
                    self.attrs.staff_tunings.push((line, pitch));
                }
            }
            "capo" if self.attrs.in_staff_details => {
                self.attrs.staff_capo = self.current_text.trim().parse::<u8>().ok();
            }
            "staff-details" => {
                self.end_staff_details()?;
            }
            "syllabic" if self.lyric.in_lyric => {
                self.lyric.lyric_syllabic = self.current_text.trim().to_string()
            }
            "text" if self.lyric.in_lyric => {
                // Syllables elided onto one note keep their connector (‿) in the text.
                // Only XML whitespace is padding; a no-break space is part of the words.
                let text = self.current_text.trim_matches([' ', '\t', '\r', '\n']);
                match self.lyric.lyric_elision.take() {
                    Some(connector) if !self.lyric.lyric_text.is_empty() && !text.is_empty() => {
                        self.lyric.lyric_text.push_str(&connector);
                        self.lyric.lyric_text.push_str(text);
                    }
                    _ if text.is_empty() => {}
                    _ => self.lyric.lyric_text = text.to_string(),
                }
            }
            "elision" if self.lyric.in_lyric => {
                let connector = self.current_text.trim();
                self.lyric.lyric_elision = Some(if connector.is_empty() {
                    LYRIC_ELISION.to_string()
                } else {
                    connector.to_string()
                });
            }
            "lyric" if self.lyric.in_lyric => {
                self.lyric.in_lyric = false;
                if !self.lyric.lyric_text.is_empty() {
                    self.lyric.note_lyrics.push((
                        self.lyric.lyric_number,
                        Lyric {
                            placement_above: self.lyric.lyric_placement_above.take(),
                            text: std::mem::take(&mut self.lyric.lyric_text),
                            syllabic: if self.lyric.lyric_syllabic.is_empty() {
                                "single".to_string()
                            } else {
                                self.lyric.lyric_syllabic.clone()
                            },
                            extend: std::mem::take(&mut self.lyric.lyric_extend),
                        },
                    ));
                }
                self.lyric.lyric_extend = false;
                self.lyric.lyric_placement_above = None;
                self.lyric.lyric_syllabic = "single".to_string();
            }
            "offset" if self.direction.in_direction => {
                if let Ok(offset_ticks) = self.current_text.trim().parse::<f64>() {
                    let beats = (f64::from(self.cursor.measure_cursor_ticks) + offset_ticks)
                        / f64::from(self.cursor.current_divisions.max(1));
                    if beats.is_finite() {
                        self.direction.pending_direction_position_beats =
                            (beats != 0.0).then_some(beats);
                    }
                }
            }
            "duration" if self.cursor.in_backup => {
                self.end_duration()?;
            }
            "duration" if self.cursor.in_forward => {
                let duration = self
                    .current_text
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| Error::Xml("invalid forward duration".into()))?;
                let repaid = duration.min(self.cursor.backup_deficit_ticks);
                self.cursor.backup_deficit_ticks -= repaid;
                let duration = duration - repaid;
                let measure_ticks = musicxml_measure_ticks(
                    &self.attrs.current_time,
                    self.cursor.current_divisions,
                )?;
                self.cursor.measure_cursor_ticks = self
                    .cursor
                    .measure_cursor_ticks
                    .checked_add(duration)
                    .filter(|cursor| *cursor <= measure_ticks.saturating_mul(MAX_OVERFULL_FACTOR))
                    .ok_or_else(|| Error::Xml("MusicXML forward cursor overflow".into()))?;
                self.cursor.measure_content_ticks = self
                    .cursor
                    .measure_content_ticks
                    .max(self.cursor.measure_cursor_ticks);
                self.cursor.last_note_start = None;
                self.cursor.last_note_cross_home = None;
            }
            "duration" if self.harmony.in_figured_bass => {
                self.harmony.figured_bass_duration = self
                    .current_text
                    .trim()
                    .parse::<u32>()
                    .ok()
                    // MuseScore writes 0 for figures that just sit on
                    // their note; that is the same as no duration.
                    .filter(|&ticks| ticks > 0)
                    .map(|ticks| {
                        f64::from(ticks) / f64::from(self.cursor.current_divisions.max(1))
                    });
            }
            "duration" if self.note.in_note => {
                self.note.note_duration_ticks = Some(
                    self.current_text
                        .trim()
                        .parse::<u32>()
                        .map_err(|_| Error::Xml("invalid note duration".into()))?,
                );
            }
            "actual-notes" if self.note.in_time_modification => {
                self.note.note_tuplet_actual = self.current_text.trim().parse().ok();
            }
            "tuplet-actual" => self.note.in_tuplet_actual = false,
            "tuplet-number" if self.note.in_tuplet_actual => {
                self.note.note_tuplet_number =
                    self.current_text.trim().parse().ok().filter(|&n| n > 0);
            }
            "normal-notes" if self.note.in_time_modification => {
                self.note.note_tuplet_normal = self.current_text.trim().parse().ok();
            }
            "time-modification" if self.note.in_time_modification => {
                self.note.in_time_modification = false;
            }
            "backup" => self.cursor.in_backup = false,
            "forward" => self.cursor.in_forward = false,
            "voice" if self.note.in_note => {
                self.end_voice()?;
            }
            "staves" if !self.note.in_note => {
                // A declared staff count materializes every canonical staff, even
                // when a staff has no numbered clef or no notes in the first measure.
                if let Some(pi) = self.part_index
                    && let Some(count) = self
                        .current_text
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|number| (1..=MAX_STAVES).contains(number))
                {
                    while self.score.parts[pi].staves.len() < count {
                        self.score.parts[pi].staves.push(Staff::new(Clef::Treble));
                    }
                }
            }
            "accidental-mark" | "pluck" if self.note.in_notations => {
                let group = match tag.as_str() {
                    "pluck" => "technical",
                    _ if self.note.in_ornament_block => "ornaments",
                    _ => "notations",
                };
                let text = self.current_text.trim();
                if !text.is_empty() && text.len() <= 32 {
                    self.note
                        .note_extra_notations
                        .push(format!("{group}/{tag}={text}"));
                }
            }
            "other-dynamics" if self.direction.in_dynamics => {
                let text = self.current_text.trim();
                let preserved = self.direction.in_direction_type && !text.is_empty();
                if preserved {
                    self.direction.pending_dynamic_components.push(
                        acorde_core::DynamicDirectionComponent::Text(text.to_owned()),
                    );
                }
                let mut diagnostic = crate::Diagnostic::warning(
                    "musicxml.unsupported-dynamic",
                    if preserved {
                        "other-dynamics text is displayed but not mapped to a playback dynamic"
                    } else {
                        "a dynamic outside acorde's set (other-dynamics) is not imported"
                    },
                );
                diagnostic.source_location = Some(format!(
                    "/score-partwise/measure[{n}]/dynamics/other-dynamics",
                    n = self.cursor.current_measure_number
                ));
                self.tolerated.push(diagnostic);
            }
            "dynamics" => {
                if self.direction.in_direction_type
                    && self.direction.pending_direction_dynamic.is_none()
                {
                    for component in self.direction.pending_dynamic_components.drain(..) {
                        if let acorde_core::DynamicDirectionComponent::Text(text) = component {
                            self.direction.pending_other_dynamics |=
                                self.direction.pending_word_runs.is_empty();
                            self.direction.pending_expression_text =
                                Some(match self.direction.pending_expression_text.take() {
                                    Some(previous) => format!("{previous} {text}"),
                                    None => text,
                                });
                        }
                    }
                }
                self.direction.in_dynamics = false;
            }
            "staff" if self.direction.in_direction && !self.note.in_note => {
                self.direction.pending_direction_staff = self
                    .current_text
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|number| (1..=MAX_STAVES).contains(number))
                    .map_or(0, |number| number - 1);
            }
            "staff" if self.note.in_note => {
                self.note.note_staff = self
                    .current_text
                    .parse::<usize>()
                    .ok()
                    .filter(|number| (1..=MAX_STAVES).contains(number))
                    .unwrap_or(1);
            }
            "type" if self.note.in_note => self.note.note_type = self.current_text.clone(),
            "tremolo" if self.note.pending_tremolo => {
                let n: u8 = self.current_text.trim().parse().unwrap_or(1);
                self.note
                    .pending_articulations
                    .push(Articulation::Tremolo(n));
                self.note.pending_tremolo = false;
            }
            "notations" => {
                if self.note.notations_hidden {
                    self.note.pending_hidden_articulations.extend(
                        self.note.notations_articulation_start
                            ..self.note.pending_articulations.len(),
                    );
                }
                self.note.in_notations = false;
                self.note.notations_hidden = false;
            }
            "articulations" => self.note.in_artic_block = false,
            "ornaments" => self.note.in_ornament_block = false,
            "technical" => self.note.in_technical_block = false,
            "fingering" if self.note.in_technical_block => {
                if let Ok(fingering) = self.current_text.trim().parse() {
                    self.note.pending_fingerings.push(fingering);
                }
            }
            "string" if self.note.in_technical_block => {
                self.note.pending_string_number = self.current_text.trim().parse().ok();
            }
            "fret" if self.note.in_technical_block => {
                self.note.pending_fret = self.current_text.trim().parse().ok();
            }
            "other-technical"
                if self.note.in_technical_block
                    && self.current_text.trim().eq_ignore_ascii_case("vibrato") =>
            {
                self.note.pending_articulations.push(Articulation::Vibrato)
            }
            "other-technical" if self.note.in_technical_block => {
                let t = self.current_text.trim().to_string();
                if !t.is_empty() {
                    self.note.pending_technique_text = Some(t);
                }
            }
            "bend" if self.note.in_technical_block => {
                self.note.pending_guitar_technique = Some(GuitarTechnique::Bend);
            }
            "bend-alter" if self.note.in_technical_block => {
                self.note.pending_guitar_bend_alter_cents = self
                    .current_text
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .map(|value| (value * 100.0).round().clamp(-32768.0, 32767.0) as i16);
            }
            // Standard MusicXML puts <slide> in <notations>; older acorde output put it
            // in <technical>.
            "slide" if self.note.in_technical_block || self.note.in_notations => {
                if std::mem::take(&mut self.note.slide_is_stop) {
                    self.note.note_slide_stop = true;
                } else {
                    self.note.pending_guitar_technique = Some(GuitarTechnique::Slide);
                }
            }
            "hammer-on" if self.note.in_technical_block => {
                self.note.pending_guitar_technique = Some(GuitarTechnique::HammerOn);
            }
            "pull-off" if self.note.in_technical_block => {
                self.note.pending_guitar_technique = Some(GuitarTechnique::PullOff);
            }
            // The primary level defines the group; deeper levels are sub-beams.
            "beam" if self.note.in_note => {
                let state = match self.current_text.trim() {
                    "begin" => acorde_core::BeamState::Begin,
                    "continue" => acorde_core::BeamState::Continue,
                    "end" => acorde_core::BeamState::End,
                    "forward hook" => acorde_core::BeamState::ForwardHook,
                    "backward hook" => acorde_core::BeamState::BackwardHook,
                    _ => acorde_core::BeamState::None,
                };
                if self.note.note_beam_level == 1 {
                    self.note.note_beam = state;
                } else if (2..=8).contains(&self.note.note_beam_level) {
                    let index = usize::from(self.note.note_beam_level - 2);
                    if self.note.note_secondary_beams.len() <= index {
                        self.note
                            .note_secondary_beams
                            .resize(index + 1, acorde_core::BeamState::None);
                    }
                    self.note.note_secondary_beams[index] = state;
                }
            }
            "stem" if self.note.in_note => {
                self.note.note_stem_none = self.current_text.trim() == "none";
                self.note.note_hidden |= self.note.note_stem_none && self.note.note_head_none;
                self.note.note_stem_up = match self.current_text.trim() {
                    "up" => Some(true),
                    "down" => Some(false),
                    _ => None,
                };
            }
            "notehead" if self.note.in_note => {
                self.note.note_head_none = self.current_text.trim() == "none";
                self.note.note_hidden |= self.note.note_stem_none && self.note.note_head_none;
                self.note.pending_note_head = Some(match self.current_text.trim() {
                    "diamond" => NoteHead::Diamond,
                    "x" => NoteHead::X,
                    "slash" => NoteHead::Slash,
                    "cross" => NoteHead::Cross,
                    "triangle" => NoteHead::Triangle,
                    "normal" | "" => NoteHead::Normal,
                    // Shapes the model has no variant for are kept by name.
                    other => {
                        self.note.note_head_name = Some(other.to_string());
                        NoteHead::Normal
                    }
                });
            }
            "measure" => {
                self.end_measure()?;
            }
            "note" => {
                self.end_note()?;
            }
            _ => {}
        }
        Ok(())
    }
}
