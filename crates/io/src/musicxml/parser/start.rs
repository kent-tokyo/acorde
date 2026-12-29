use super::*;

impl MusicXmlReader<'_> {
    /// An opening tag.
    pub(super) fn on_start(
        &mut self,
        reader: &mut Reader<&[u8]>,
        e: &BytesStart<'_>,
    ) -> Result<(), Error> {
        self.element_count += 1;
        self.depth += 1;
        if self.element_count > MAX_ELEMENTS {
            return Err(Error::Xml("too many elements".into()));
        }
        if self.depth > MAX_DEPTH {
            return Err(Error::Xml("nesting too deep".into()));
        }
        let tag = e.name().as_ref().to_string();
        self.current_text.clear();

        match tag.as_str() {
            // `<sound>` with children (`<swing>`) means the same as a self-closing one.
            "sound" if self.direction.in_direction => self.empty_sound(e)?,
            "sound" if !self.note.in_note => self.bare_sound(e),
            "identification" => self.header.in_identification = true,
            "print" => apply_print_breaks(&mut self.score, self.part_index, e, self.tolerated),
            "creator" if self.header.in_identification => {
                self.header.creator_type = attr_str(e, "type").unwrap_or_default();
                // "Benj Pasek &amp; Justin Paul": spaces around an XML reference
                // arrive in separate text events, which trimming would drop.
                reader.config_mut().trim_text(false);
            }
            "rights" if self.header.in_identification => reader.config_mut().trim_text(false),
            "work-title" | "work-number" if self.header.in_work => {
                reader.config_mut().trim_text(false);
            }
            "movement-title" => reader.config_mut().trim_text(false),
            // A positioned rest may contain display-step/display-octave children.
            // Empty rests are handled by the Event::Empty branch below.
            "rest" if self.note.in_note => {
                self.note.note_rest = true;
                self.note.note_is_measure_rest = attr_is_yes(e, "measure");
            }
            // Paired and self-closing fermata elements have the same XML meaning.
            "fermata" if self.note.in_notations => {
                self.note.note_fermata_inverted |=
                    attr_str(e, "type").as_deref() == Some("inverted");
                self.note.pending_articulations.push(Articulation::Fermata)
            }
            // MusicXML breath marks commonly carry a glyph name such as `comma`.
            // The text does not change our articulation kind, but the paired element
            // must be imported just like `<breath-mark/>`.
            "breath-mark" if self.note.in_artic_block => self
                .note
                .pending_articulations
                .push(Articulation::BreathMark),
            "caesura" if self.note.in_artic_block => {
                self.note.pending_articulations.push(Articulation::Caesura)
            }
            // `<tap>T</tap>`: tapping with its displayed text.
            "tap" if self.note.in_technical_block => self.note.pending_articulations.push(
                if attr_str(e, "hand").as_deref() == Some("left") {
                    Articulation::LeftHandTap
                } else {
                    Articulation::Tap
                },
            ),
            "hammer-on" | "pull-off" if self.note.in_technical_block => {
                self.note.note_technique_stop |= attr_str(e, "type").as_deref() == Some("stop");
            }
            "non-arpeggiate" if self.note.in_notations => {
                self.note.note_non_arpeggiate = attr_str(e, "type");
            }
            "notehead" if self.note.in_note => {
                self.note.note_parenthesized = attr_str(e, "parentheses").as_deref() == Some("yes");
            }
            "accidental" if self.note.in_note => {
                let yes = |name: &str| attr_str(e, name).as_deref() == Some("yes");
                self.note.note_accidental_display = if yes("parentheses") || yes("bracket") {
                    AccidentalDisplay::Parenthesized
                } else if yes("editorial") {
                    AccidentalDisplay::Editorial
                } else if yes("cautionary") {
                    AccidentalDisplay::Cautionary
                } else {
                    AccidentalDisplay::Explicit
                };
            }
            "score-part" => {
                self.part_list.in_score_part = true;
                self.part_list.score_part_id = attr_str(e, "id").unwrap_or_default();
                self.part_list.pending_part_name.clear();
                self.part_list.pending_part_abbreviation.clear();
                self.part_list.pending_part_name_hidden = false;
                self.part_list.pending_part_abbreviation_hidden = false;
                self.part_list.pending_midi_channel = 0;
                self.part_list.pending_midi_program = 0;
                self.part_list.pending_midi_volume = None;
                self.part_list.pending_midi_pan = None;
                self.part_list.part_list_part_count += 1;
            }
            "part-name" | "part-abbreviation" if self.part_list.in_score_part => {
                let hidden = attr_str(e, "print-object").as_deref() == Some("no");
                if tag == "part-name" {
                    self.part_list.pending_part_name_hidden = hidden;
                } else {
                    self.part_list.pending_part_abbreviation_hidden = hidden;
                }
                // Preserve spaces around XML references, which arrive as separate events.
                reader.config_mut().trim_text(false);
            }
            "clef" => {
                self.attrs.in_clef = true;
                self.attrs.clef_sign.clear();
                self.attrs.clef_line = None;
                self.attrs.clef_octave_change = 0;
                self.attrs.current_clef_staff_number = attr_str(e, "number")
                    .and_then(|value| value.parse().ok())
                    .filter(|number: &usize| (1..=MAX_STAVES).contains(number))
                    .unwrap_or(1);
                if let Some(pi) = self.part_index {
                    while self.score.parts[pi].staves.len() < self.attrs.current_clef_staff_number {
                        self.score.parts[pi].staves.push(Staff::new(Clef::Treble));
                    }
                }
            }
            "senza-misura" => self.attrs.pending_senza_misura = true,
            // A key without `<mode>` does not inherit the previous key's.
            "key" => {
                if let Some(staff) = attr_str(e, "number")
                    .and_then(|number| number.parse::<usize>().ok())
                    .filter(|number| (2..=16).contains(number))
                {
                    self.attrs.staff_key = Some((
                        staff - 1,
                        self.attrs.current_key.clone(),
                        self.attrs.key_written,
                    ));
                }
                self.attrs.current_key_steps.clear();
                self.attrs.key_written = true;
                self.attrs.current_key.mode = KeySignature::default().mode;
            }
            "attributes" => {
                self.attrs.key_written = false;
                self.attrs.time_written = false;
            }
            "time" => {
                self.attrs.time_written = true;
                self.attrs.pending_time_symbol = attr_str(e, "symbol");
                self.attrs.pending_time_text.clear();
                self.attrs.pending_senza_misura = false;
                self.attrs.current_time_hidden =
                    attr_str(e, "print-object").as_deref() == Some("no");
            }
            "score-instrument" if self.part_list.in_score_part => {
                self.part_list.in_score_instrument = true;
                self.part_list.score_instrument_id = attr_str(e, "id").unwrap_or_default();
                self.part_list.score_instrument_name = None;
                self.part_list.score_instrument_key = None;
            }
            "part-group" => {
                self.part_list.in_part_group = true;
                self.part_list.part_group_number =
                    attr_str(e, "number").unwrap_or_else(|| "1".to_string());
                self.part_list.part_group_type = attr_str(e, "type").unwrap_or_default();
                self.part_list.part_group_symbol = PartGroupSymbol::None;
                self.part_list.part_group_barlines = false;
            }
            "midi-instrument" if self.part_list.in_score_part => {
                self.part_list.in_midi_instrument = true;
                self.part_list.midi_instrument_id = attr_str(e, "id").unwrap_or_default();
            }
            "midi-instrument" if self.part_index.is_some() => {
                self.part_list.in_sound_midi_instrument = true
            }
            "harmony" => {
                self.harmony.in_harmony = true;
                self.harmony.harmony_root_step.clear();
                self.harmony.harmony_root_alter = 0;
                self.harmony.harmony_kind.clear();
                self.harmony.harmony_written = acorde_core::WrittenHarmony::default();
                self.harmony.in_harmony_numeral = false;
                self.harmony.in_numeral_key = false;
                self.harmony.harmony_kind_text = None;
                self.harmony.harmony_function = None;
                self.harmony.harmony_bass_step.clear();
                self.harmony.harmony_bass_alter = 0;
                self.harmony.harmony_placement = attr_str(e, "placement");
                self.harmony.harmony_degrees.clear();
            }
            "figured-bass" => {
                self.harmony.in_figured_bass = true;
                self.harmony.figured_bass_text.clear();
                self.harmony.in_figured_figure = false;
                self.harmony.figured_figure_number.clear();
                self.harmony.figured_figure_alter.clear();
                self.harmony.figured_figure_prefix.clear();
                self.harmony.figured_figure_suffix.clear();
                self.harmony.figured_bass_figures.clear();
                self.harmony.figured_extend_types.clear();
                self.harmony.figured_bass_duration = None;
            }
            "figure" if self.harmony.in_figured_bass => {
                self.harmony.figured_figure_extender = false;
                self.harmony.figured_extend_type = None;
                self.harmony.in_figured_figure = true;
                self.harmony.figured_figure_number.clear();
                self.harmony.figured_figure_alter.clear();
                self.harmony.figured_figure_prefix.clear();
                self.harmony.figured_figure_suffix.clear();
            }
            "extend" if self.harmony.in_figured_figure => {
                self.harmony.figured_extend_type = Some(attr_str(e, "type").unwrap_or_default());
                self.harmony.figured_figure_extender = matches!(
                    self.harmony.figured_extend_type.as_deref(),
                    Some("") | Some("start") | Some("continue")
                );
            }
            "root" if self.harmony.in_harmony => self.harmony.in_harmony_root = true,
            "root-step" if self.harmony.in_harmony_root => {
                self.harmony.harmony_written.root_text = attr_str(e, "text")
            }
            "kind" if self.harmony.in_harmony => {
                self.harmony.harmony_written.kind_text = attr_str(e, "text");
                self.harmony.harmony_kind_text = self.harmony.harmony_written.kind_text.clone();
            }
            "inversion" if self.harmony.in_harmony => {
                self.harmony.harmony_written.inversion_text = attr_str(e, "text")
            }
            "numeral" if self.harmony.in_harmony => self.harmony.in_harmony_numeral = true,
            "numeral-root" if self.harmony.in_harmony_numeral => {
                self.harmony.harmony_written.numeral = Some(acorde_core::HarmonyNumeral {
                    root: 1,
                    text: attr_str(e, "text"),
                    alter: 0.0,
                    key: None,
                });
            }
            "numeral-key" if self.harmony.in_harmony_numeral => {
                self.harmony.in_numeral_key = true;
                if let Some(numeral) = &mut self.harmony.harmony_written.numeral {
                    numeral.key = Some(KeySignature {
                        fifths: 0,
                        mode: "major".into(),
                    });
                }
            }
            "bass" if self.harmony.in_harmony => self.harmony.in_harmony_bass = true,
            "degree" if self.harmony.in_harmony => {
                self.harmony.in_harmony_degree = true;
                self.harmony.harmony_degree_value.clear();
                self.harmony.harmony_degree_alter.clear();
                self.harmony.harmony_degree_type.clear();
            }
            "degree-value" if self.harmony.in_harmony_degree => {}
            "degree-alter" if self.harmony.in_harmony_degree => {}
            "degree-type" if self.harmony.in_harmony_degree => {}
            "work" => self.header.in_work = true,
            "credit" => {
                self.header.in_credit = true;
                self.header.credit_page = attr_str(e, "page")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1);
                self.header.credit_types.clear();
                self.header.credit_text.clear();
                self.header.credit_formatting_lost = false;
                self.header.credit_word_count = 0;
                self.header.credit_centered_top = false;
                self.header.credit_right = false;
                self.header.credit_font_size = 0.0;
                self.header.credit_default_y = None;
            }
            "credit-words" if self.header.in_credit => {
                self.header.credit_word_count += 1;
                if self.header.credit_word_count == 1 {
                    let align = attr_str(e, "justify").or_else(|| attr_str(e, "halign"));
                    let centered = align.as_deref() == Some("center");
                    self.header.credit_right = align.as_deref() == Some("right");
                    self.header.credit_centered_top =
                        centered && attr_str(e, "valign").as_deref() != Some("bottom");
                    self.header.credit_font_size = attr_str(e, "font-size")
                        .and_then(|value| value.trim().parse().ok())
                        .unwrap_or(0.0);
                    self.header.credit_default_y =
                        attr_str(e, "default-y").and_then(|value| value.trim().parse().ok());
                }
                self.header.credit_formatting_lost |=
                    e.attributes().next().is_some() || self.header.credit_word_count > 1;
                reader.config_mut().trim_text(false);
            }
            // An ending with its printed text (`<ending …>1.</ending>`) is not empty.
            "ending" if self.cursor.in_barline => apply_musicxml_ending(
                &mut self.score,
                self.part_index,
                &self.cursor.barline_location,
                attr_str(e, "number"),
                attr_str(e, "type"),
                attr_str(e, "print-object").as_deref() == Some("no"),
            ),
            "barline" => {
                self.cursor.in_barline = true;
                self.cursor.barline_location =
                    attr_str(e, "location").unwrap_or_else(|| "right".to_string());
            }
            "transpose" => {
                self.attrs.in_transpose = true;
                self.attrs.transpose_chromatic = 0;
                self.attrs.transpose_octaves = 0;
                self.attrs.transpose_staff = attr_str(e, "number")
                    .and_then(|value| value.parse::<usize>().ok())
                    .and_then(|number| number.checked_sub(1));
            }
            "direction" => {
                self.direction.in_direction = true;
                self.direction.pending_words_enclosure = None;
                self.direction.pending_word_runs.clear();
                self.direction.pending_other_dynamics = false;
                self.direction.pending_rehearsal_enclosure = None;
                self.direction.pending_direction_position_beats =
                    (self.cursor.measure_cursor_ticks != 0).then(|| {
                        f64::from(self.cursor.measure_cursor_ticks)
                            / f64::from(self.cursor.current_divisions.max(1))
                    });
                self.direction.pending_direction_placement = attr_str(e, "placement");
                self.direction.pending_direction_offset_x = attr_str(e, "default-x")
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| value.is_finite());
                self.direction.pending_direction_offset_y = attr_str(e, "default-y")
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| value.is_finite());
                self.direction.pending_direction_relative_x = attr_str(e, "relative-x")
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| value.is_finite());
                self.direction.pending_direction_relative_y = attr_str(e, "relative-y")
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| value.is_finite());
            }
            "direction-type" => self.direction.in_direction_type = true,
            "metronome" if self.direction.in_direction_type => {
                self.direction.in_metronome = true;
                self.direction.metronome_beat_unit = None;
                self.direction.metronome_left = None;
                self.direction.metronome_dots = 0;
                self.direction.metronome_per_minute = None;
                self.direction.metronome_words_before = self
                    .direction
                    .pending_expression_text
                    .clone()
                    .unwrap_or_default();
                self.direction.metronome_parentheses = attr_is_yes(e, "parentheses");
            }
            "beat-unit-dot" if self.direction.in_metronome => {
                self.direction.metronome_dots =
                    self.direction.metronome_dots.saturating_add(1).min(4);
            }
            "dynamics" if self.direction.in_direction_type || self.note.in_notations => {
                self.direction.in_dynamics = true;
                if self.note.in_notations && self.note.in_note {
                    self.note.note_inline_dynamic_above = match attr_str(e, "placement").as_deref()
                    {
                        Some("above") => Some(true),
                        Some("below") => Some(false),
                        _ => None,
                    };
                }
            }
            // Print-style position attributes belong on the text element; they take
            // precedence over the legacy acorde placement on <direction>.
            "words" | "rehearsal" if self.direction.in_direction_type => {
                self.start_words(reader, e, &tag)?;
            }
            "accordion-registration" if self.direction.in_direction_type => {
                self.direction.pending_accordion_registration =
                    Some(AccordionRegistration::default());
            }
            "other-direction" if self.direction.in_direction_type => {
                if let Some(direction) = musicxml_bellows_glyph(e) {
                    self.direction.pending_bellows.push(direction);
                }
            }
            "harp-pedals" if self.direction.in_direction_type => {
                self.direction.in_harp_pedals = true;
                self.direction.pending_harp_pedal_diagram = Some(HarpPedalDiagram::default());
            }
            "pedal-tuning" if self.direction.in_harp_pedals => {
                self.direction.in_harp_pedal_tuning = true;
                self.direction.harp_pedal_step = Step::C;
                self.direction.harp_pedal_alter = 0;
            }
            "measure-style" => self.attrs.in_measure_style = true,
            "staff-details" => {
                self.attrs.in_staff_details = true;
                self.attrs.staff_details_number = attr_str(e, "number")
                    .and_then(|value| value.parse().ok())
                    .filter(|number: &usize| (1..=MAX_STAVES).contains(number))
                    .unwrap_or(1);
                if let Some(pi) = self.part_index {
                    while self.score.parts[pi].staves.len() < self.attrs.staff_details_number {
                        self.score.parts[pi].staves.push(Staff::new(Clef::Treble));
                    }
                }
                self.attrs.staff_lines = None;
                self.attrs.staff_tunings.clear();
                self.attrs.staff_capo = None;
            }
            "staff-tuning" if self.attrs.in_staff_details => {
                self.attrs.in_staff_tuning = true;
                self.attrs.staff_tuning_line = attr_str(e, "line").and_then(|v| v.parse().ok());
                self.attrs.staff_tuning_step = Step::C;
                self.attrs.staff_tuning_alter = 0;
                self.attrs.staff_tuning_octave = 4;
            }
            "multiple-rest" if self.attrs.in_measure_style => self.attrs.in_multiple_rest = true,
            "measure-repeat" if self.attrs.in_measure_style => {
                match attr_str(e, "type").as_deref() {
                    Some("stop") => self.attrs.measure_repeat_active = None,
                    _ => self.attrs.measure_repeat_start_pending = true,
                }
            }
            "notations" if self.note.in_note => {
                self.note.in_notations = true;
                self.note.notations_hidden = attr_str(e, "print-object").as_deref() == Some("no");
                self.note.notations_articulation_start = self.note.pending_articulations.len();
            }
            "tuplet" if self.note.in_notations => {
                add_tuplet_boundary(
                    &mut self.note.note_tuplet_boundary,
                    attr_str(e, "type").as_deref(),
                );
                match attr_str(e, "type").as_deref() {
                    Some("start") => {
                        self.note.open_tuplets = self.note.open_tuplets.saturating_add(1)
                    }
                    Some("stop") => {
                        self.note.note_tuplet_stops = self.note.note_tuplet_stops.saturating_add(1)
                    }
                    _ => {}
                }
                if let Some(display) = tuplet_display(e, self.note.notations_hidden) {
                    self.note.note_tuplet_display = Some(display);
                }
            }
            "tuplet-actual" if self.note.in_notations => self.note.in_tuplet_actual = true,
            "articulations" if self.note.in_notations => self.note.in_artic_block = true,
            "ornaments" if self.note.in_notations => self.note.in_ornament_block = true,
            "technical" if self.note.in_notations => self.note.in_technical_block = true,
            // `<harmonic>` may carry `<natural/>` or `<artificial/>` children.
            "harmonic" if self.note.in_technical_block => {
                self.note.pending_articulations.push(Articulation::Harmonic)
            }
            // The second beat unit of `quarter. = half` starts: keep the first.
            "beat-unit" if self.direction.in_metronome => {
                if let Some(first) = self.direction.metronome_beat_unit.take() {
                    self.direction.metronome_left = Some((first, self.direction.metronome_dots));
                    self.direction.metronome_dots = 0;
                }
            }
            "slide" => {
                self.note.slide_is_stop = attr_str(e, "type").as_deref() == Some("stop");
            }
            "glissando" if self.note.in_notations => match attr_str(e, "type").as_deref() {
                Some("start") => {
                    self.note.note_glissando_start = true;
                    self.spans.note_spanner_events.push(ParsedSpannerEvent {
                        kind: NotationSpannerKind::Glissando,
                        action: SpannerAction::Start,
                        number: parse_spanner_number(attr_str(e, "number"))?,
                        line_type: attr_str(e, "line-type"),
                        text: None,
                        placement: attr_str(e, "placement"),
                        ottava_size: None,
                    });
                }
                Some("stop") => {
                    self.note.note_glissando_end = true;
                    self.spans.note_spanner_events.push(ParsedSpannerEvent {
                        kind: NotationSpannerKind::Glissando,
                        action: SpannerAction::Stop,
                        number: parse_spanner_number(attr_str(e, "number"))?,
                        line_type: attr_str(e, "line-type"),
                        text: None,
                        placement: attr_str(e, "placement"),
                        ottava_size: None,
                    });
                }
                _ => {}
            },
            "tremolo" if self.note.in_ornament_block => {
                self.note.pending_tremolo_pair =
                    attr_str(e, "type").filter(|kind| kind == "start" || kind == "stop");
                self.note.pending_tremolo = true;
            }
            "lyric" if self.note.in_note => {
                self.lyric.in_lyric = true;
                self.lyric.lyric_placement_above = match attr_str(e, "placement").as_deref() {
                    Some("above") => Some(true),
                    Some("below") => Some(false),
                    _ => None,
                };
                self.lyric.lyric_text.clear();
                self.lyric.lyric_elision = None;
                self.lyric.lyric_syllabic = "single".to_string();
                self.lyric.lyric_number = attr_str(e, "number")
                    .and_then(|value| value.trim().parse::<u8>().ok())
                    .filter(|verse| (1..=VerseLyric::MAX_VERSE).contains(verse));
            }
            "time-modification" if self.note.in_note => {
                self.note.in_time_modification = true;
                self.note.note_tuplet_actual = None;
                self.note.note_tuplet_normal = None;
            }
            "beam" if self.note.in_note => {
                self.note.note_beam_level = attr_str(e, "number")
                    .and_then(|value| value.parse::<u8>().ok())
                    .unwrap_or(1);
            }
            "note" => {
                self.start_note(e)?;
            }
            "tie" | "tied" if self.note.in_note => match attr_str(e, "type").as_deref() {
                Some("start") => self.note.note_tie_start = true,
                Some("stop") => self.note.note_tie_end = true,
                _ => {}
            },
            "pitch" => self.note.in_pitch = true,
            "instrument" if self.note.in_note => {
                self.note.note_instrument_id = attr_str(e, "id");
            }
            "unpitched" if self.note.in_note => {
                self.note.in_unpitched = true;
                self.note.note_is_unpitched = true;
            }
            "part" => {
                self.start_part(e)?;
            }
            "part-symbol" => {
                self.start_part_symbol(e)?;
            }
            "measure" => {
                self.start_measure(e)?;
            }
            "backup" => self.cursor.in_backup = true,
            "forward" => self.cursor.in_forward = true,
            _ => {}
        }
        Ok(())
    }
}

impl MusicXmlReader<'_> {
    /// `<words>` opened.
    pub(super) fn start_words(
        &mut self,
        reader: &mut Reader<&[u8]>,
        e: &BytesStart<'_>,
        tag: &str,
    ) -> Result<(), Error> {
        // Spaces may separate successive formatted components, and
        // spaces around XML references arrive in separate events
        // ("passage &lt;i&gt;piano" lost its space).
        reader.config_mut().trim_text(false);
        // White or fully transparent words are an engraver's invisible
        // spacer (Holmès's "Dans les bois" sets white boxed dots); a print
        // must not show them.
        self.direction.words_unprinted =
            tag == "words" && attr_str(e, "color").is_some_and(|color| invisible_color(&color));
        if !self.direction.words_unprinted {
            if tag == "rehearsal" && self.direction.pending_rehearsal.is_none() {
                self.direction.pending_rehearsal_enclosure = attr_str(e, "enclosure");
            } else if tag == "words" {
                self.direction.pending_words_enclosure = attr_str(e, "enclosure");
            }
            let position = |name: &str| {
                attr_str(e, name)
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| value.is_finite())
            };
            if let Some(value) = position("default-x") {
                self.direction.pending_direction_offset_x = Some(value);
            }
            if let Some(value) = position("default-y") {
                self.direction.pending_direction_offset_y = Some(value);
            }
            if let Some(value) = position("relative-x") {
                self.direction.pending_direction_relative_x = Some(value);
            }
            if let Some(value) = position("relative-y") {
                self.direction.pending_direction_relative_y = Some(value);
            }
        }
        Ok(())
    }

    /// `<note>` opened.
    pub(super) fn start_note(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        self.note.in_note = true;
        self.note.note_hidden = attr_str(e, "print-object").as_deref() == Some("no");
        self.note.note_head_none = false;
        self.note.note_stem_none = false;
        self.lyric.note_lyrics.clear();
        self.note.note_inline_dynamic = None;
        self.note.note_inline_dynamic_above = None;
        // A note's default-x/default-y are absolute positions in the source
        // engraver's layout (from the measure's left barline and the staff's top
        // line). acorde lays measures out itself, and `offset_x`/`offset_y` are
        // nudges from the computed position, so those values are not imported;
        // relative-x/relative-y are.
        self.note.note_offset_x = None;
        self.note.note_offset_y = None;
        self.note.note_relative_x = attr_str(e, "relative-x")
            .and_then(|value| value.parse().ok())
            .filter(|value: &f64| value.is_finite());
        self.note.note_relative_y = attr_str(e, "relative-y")
            .and_then(|value| value.parse().ok())
            .filter(|value: &f64| value.is_finite());
        self.note.note_rest = false;
        self.note.note_is_measure_rest = false;
        self.note.note_rest_display = false;
        self.note.note_fermata_inverted = false;
        self.note.note_chord = false;
        self.note.note_voice = 1;
        self.note.note_staff = 1;
        self.note.note_dots = 0;
        self.note.note_alter = 0;
        self.note.note_microtone_cents = 0;
        self.note.in_unpitched = false;
        self.note.note_is_unpitched = false;
        self.note.note_instrument_id = None;
        self.note.note_step = Step::C;
        self.note.note_octave = 4;
        self.note.note_duration_ticks = None;
        self.note.note_is_grace = false;
        self.note.note_grace_slash = false;
        self.note.note_is_cue = false;
        self.note.note_tuplet_actual = None;
        self.note.note_tuplet_normal = None;
        self.note.note_tuplet_boundary = None;
        self.note.note_tuplet_display = None;
        self.note.in_tuplet_actual = false;
        self.note.note_tuplet_number = None;
        self.note.in_time_modification = false;
        self.note.note_trill_line_start = false;
        self.note.note_trill_line_end = false;
        self.note.note_type.clear();
        self.note.note_accidental_display = AccidentalDisplay::Auto;
        self.note.note_parenthesized = false;
        self.note.note_slur_start = false;
        self.note.note_slur_end = false;
        self.note.note_tie_start = false;
        self.note.note_tie_end = false;
        self.note.note_glissando_start = false;
        self.note.note_glissando_end = false;
        self.spans.note_spanner_events.clear();
        self.note.pending_articulations.clear();
        self.note.pending_hidden_articulations.clear();
        self.note.pending_tremolo = false;
        self.note.pending_tremolo_pair = None;
        self.note.note_arpeggiate = None;
        self.note.note_arpeggio_number = None;
        self.note.pending_fingerings.clear();
        self.note.pending_string_number = None;
        self.note.pending_fret = None;
        self.note.pending_technique_text = None;
        self.note.pending_guitar_technique = None;
        self.note.note_slide_stop = false;
        self.note.note_technique_stop = false;
        self.note.note_head_name = None;
        self.note.note_extra_notations.clear();
        self.note.note_non_arpeggiate = None;
        self.note.note_detached_legato = false;
        self.note.note_marcato_down = false;
        self.note.pending_guitar_bend_alter_cents = None;
        self.note.note_stem_up = None;
        self.note.note_beam = acorde_core::BeamState::None;
        self.note.note_secondary_beams.clear();
        self.note.pending_note_head = None;
        Ok(())
    }

    /// `<part>` opened.
    pub(super) fn start_part(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        if self.score.parts.len() >= MAX_PARTS {
            return Err(Error::Xml("too many parts".into()));
        }
        let id = attr_str(e, "id").unwrap_or_default();
        let (name, abbreviation, name_hidden, abbreviation_hidden) = self
            .part_list
            .part_names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| (id.clone(), String::new(), false, false));
        // A part declared with an empty <part-name/> has no printed name; only
        // a part missing from the part list takes its id.
        let mut part = Part::new(&name, &abbreviation);
        part.name_hidden = name_hidden;
        part.short_name_hidden = abbreviation_hidden;
        if let Some(&(ch, prog, volume, pan)) = self.part_list.part_midi.get(&id) {
            part.midi_channel = ch;
            part.midi_program = prog;
            for (controller, value) in [(7, volume), (10, pan)] {
                if let Some(value) = value {
                    part.midi_control_changes.push(MidiControlChange {
                        tick: 0,
                        channel: ch,
                        controller,
                        value,
                    });
                }
            }
        }
        part.percussion_instruments = self
            .part_list
            .part_percussion
            .remove(&id)
            .unwrap_or_default();
        part.staves.push(Staff::new(Clef::Treble));
        self.score.parts.push(part);
        self.part_list.part_symbols.push(None);
        self.part_index = Some(self.score.parts.len() - 1);
        self.cursor.current_divisions = 480;
        self.cursor.divisions_authored = false;
        self.attrs.current_time = TimeSignature::default();
        self.attrs.current_time_symbol = None;
        self.attrs.current_time_display = None;
        self.attrs.pending_time_symbol = None;
        // Until the part writes a <time>, its assumed 4/4 is not printed
        // (Peri's Euridice opens with an incipit bar of the original clef
        // and no meter; the meter starts in the next bar).
        self.attrs.current_time_hidden = true;
        self.attrs.current_key = KeySignature::default();
        self.attrs.current_clef = Clef::Treble;
        self.attrs.current_clef_display = None;
        self.cursor.current_measure_number = 0;
        self.cursor.measure_ordinal = 0;
        self.cursor.source_voice_slots.clear();
        self.cursor.preferred_source_voice_slots.clear();
        self.attrs.measure_repeat_active = None;
        Ok(())
    }

    /// `<part-symbol>` opened.
    pub(super) fn start_part_symbol(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        if [
            "default-x",
            "default-y",
            "relative-x",
            "relative-y",
            "color",
        ]
        .iter()
        .any(|name| attr_present(e, name))
        {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.part-symbol-formatting-not-preserved",
                "part-symbol position and color are not represented",
            );
            diagnostic.source_location = Some(format!(
                "/score-partwise/measure[{n}]/attributes/part-symbol",
                n = self.cursor.current_measure_number
            ));
            self.tolerated.push(diagnostic);
        }
        let parse_staff = |name: &str| -> Result<Option<usize>, Error> {
            attr_str(e, name)
                .map(|value| {
                    value
                        .parse::<usize>()
                        .ok()
                        .filter(|v| (1..=MAX_STAVES).contains(v))
                        .map(|v| v - 1)
                        .ok_or_else(|| Error::Xml("invalid part-symbol staff number".into()))
                })
                .transpose()
        };
        self.part_list.part_symbol_bounds =
            Some((parse_staff("top-staff")?, parse_staff("bottom-staff")?));
        Ok(())
    }

    /// `<measure>` opened.
    pub(super) fn start_measure(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        self.cursor.current_measure_number = attr_str(e, "number")
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| self.cursor.current_measure_number.saturating_add(1));
        if let Some(pi) = self.part_index {
            if self.score.parts[pi].staves[0].measures.len() >= MAX_MEASURES {
                return Err(Error::Xml("too many measures".into()));
            }
            let ts = self.attrs.current_time.clone();
            let mut m = Measure::empty(ts.numerator, ts.denominator);
            m.number = self.cursor.current_measure_number;
            m.voices[0].clear();
            if self.score.parts[pi].staves[0].measures.is_empty() {
                m.time_sig = Some(self.attrs.current_time.clone());
                m.time_symbol = self.attrs.current_time_symbol;
                m.time_display = self.attrs.current_time_display.clone();
                m.time_sig_hidden = self.attrs.current_time_hidden;
                m.key_sig = Some(self.attrs.current_key.clone());
                m.clef = Some(self.attrs.current_clef.clone());
                m.clef_display = self.attrs.current_clef_display.clone();
            }
            self.score.parts[pi].staves[0].measures.push(m);
        }
        self.cursor.measure_cursor_ticks = 0;
        self.cursor.backup_deficit_ticks = 0;
        self.harmony.figured_bass_offset_beats = 0.0;
        self.cursor.measure_content_ticks = 0;
        self.cursor.measure_rest_slots.clear();
        self.cursor.voice_cursor_ticks.clear();
        self.cursor.source_voice_slots.clear();
        self.cursor.last_note_start = None;
        self.cursor.last_note_cross_home = None;
        self.cursor.previous_measure_last_note_address = self
            .cursor
            .last_note_address
            .as_ref()
            .filter(|address| Some(address.part) == self.part_index)
            .cloned();
        self.cursor.last_note_address = None;
        Ok(())
    }
}
