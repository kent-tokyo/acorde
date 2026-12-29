use super::*;

impl MusicXmlReader<'_> {
    /// A self-closing element.
    pub(super) fn on_empty(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        let tag = e.name().as_ref().to_string();
        if self.part_list.in_score_part && matches!(tag.as_str(), "part-name" | "part-abbreviation")
        {
            let hidden = attr_str(e, "print-object").as_deref() == Some("no");
            if tag == "part-name" {
                self.part_list.pending_part_name_hidden = hidden;
            } else {
                self.part_list.pending_part_abbreviation_hidden = hidden;
            }
        }
        if tag == "unpitched" && self.note.in_note {
            // No display-step/octave: MusicXML draws it on the middle staff line.
            // The staff is not known yet, so use the treble middle line.
            self.note.note_is_unpitched = true;
            self.note.note_step = Step::B;
            self.note.note_octave = 4;
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.unpitched-default-position",
                "an <unpitched/> note without display-step/display-octave is placed on B4 (the treble middle line)",
            );
            diagnostic.source_location = Some(format!(
                "/score-partwise/measure[{n}]/note/unpitched",
                n = self.cursor.current_measure_number
            ));
            self.tolerated.push(diagnostic);
        }
        if self.direction.in_dynamics {
            match musicxml_dynamic(&tag) {
                Some(dynamic) if self.note.in_note => self.note.note_inline_dynamic = Some(dynamic),
                Some(dynamic) => {
                    self.direction.pending_direction_dynamic = Some(dynamic);
                    let component = if dynamic.to_musicxml_str() == tag {
                        acorde_core::DynamicDirectionComponent::Dynamic(dynamic)
                    } else {
                        acorde_core::DynamicDirectionComponent::Written(tag.clone())
                    };
                    self.direction.pending_dynamic_components.push(component);
                }
                None => {
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.unsupported-dynamic",
                        "a dynamic outside acorde's set (other-dynamics) is not imported",
                    );
                    diagnostic.source_location = Some(format!(
                        "/score-partwise/measure[{n}]/dynamics/{tag}",
                        n = self.cursor.current_measure_number
                    ));
                    self.tolerated.push(diagnostic);
                }
            }
        }
        match tag.as_str() {
            "accordion-registration" if self.direction.in_direction_type => {
                self.direction
                    .pending_accordion_registrations
                    .push(Default::default());
            }
            "accordion-high" if self.direction.pending_accordion_registration.is_some() => {
                if let Some(registration) = self.direction.pending_accordion_registration.as_mut() {
                    registration.high = true;
                }
            }
            "accordion-low" if self.direction.pending_accordion_registration.is_some() => {
                if let Some(registration) = self.direction.pending_accordion_registration.as_mut() {
                    registration.low = true;
                }
            }
            "other-direction" if self.direction.in_direction_type => {
                if let Some(direction) = musicxml_bellows_glyph(e) {
                    self.direction.pending_bellows.push(direction);
                }
            }
            "part-symbol" => return Err(Error::Xml("empty part-symbol".into())),
            "voice" if self.note.in_note => {
                return Err(Error::Xml("MusicXML voice must not be empty".into()));
            }
            "per-minute" if self.direction.in_metronome => {
                self.direction.metronome_per_minute = Some(String::new());
            }
            "extend" if self.harmony.in_figured_figure => {
                self.harmony.figured_extend_type = Some(attr_str(e, "type").unwrap_or_default());
                self.harmony.figured_figure_extender = matches!(
                    self.harmony.figured_extend_type.as_deref(),
                    Some("") | Some("start") | Some("continue")
                );
            }
            "elision" if self.lyric.in_lyric => {
                self.lyric.lyric_elision = Some(LYRIC_ELISION.to_string())
            }
            "extend" if self.lyric.in_lyric => {
                self.lyric.lyric_extend =
                    matches!(attr_str(e, "type").as_deref(), None | Some("start"));
            }
            "measure-repeat" if attr_str(e, "type").as_deref() == Some("stop") => {
                self.attrs.measure_repeat_active = None;
            }
            "measure-repeat" => {
                // An empty start marker repeats one measure.
                self.attrs.measure_repeat_active = Some(1);
            }
            "print" => apply_print_breaks(&mut self.score, self.part_index, e, self.tolerated),
            "rest" if self.note.in_note => {
                self.note.note_rest = true;
                self.note.note_is_measure_rest = attr_is_yes(e, "measure");
            }
            "instrument" if self.note.in_note => self.note.note_instrument_id = attr_str(e, "id"),
            "dot" if self.note.in_note => {
                self.note.note_dots = self.note.note_dots.saturating_add(1).min(4)
            }
            "beat-unit-dot" if self.direction.in_metronome => {
                self.direction.metronome_dots =
                    self.direction.metronome_dots.saturating_add(1).min(4);
            }
            "chord" if self.note.in_note => self.note.note_chord = true,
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
            "slur" if self.note.in_note => match attr_str(e, "type").as_deref() {
                Some("start") => {
                    self.note.note_slur_start = true;
                    self.spans.note_spanner_events.push(ParsedSpannerEvent {
                        kind: NotationSpannerKind::Slur,
                        action: SpannerAction::Start,
                        number: parse_spanner_number(attr_str(e, "number"))?,
                        line_type: attr_str(e, "line-type"),
                        text: None,
                        placement: slur_start_placement(e),
                        ottava_size: None,
                    });
                }
                Some("stop") => {
                    self.note.note_slur_end = true;
                    self.spans.note_spanner_events.push(ParsedSpannerEvent {
                        kind: NotationSpannerKind::Slur,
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
            "tie" | "tied" if self.note.in_note => match attr_str(e, "type").as_deref() {
                Some("start") => self.note.note_tie_start = true,
                Some("stop") => self.note.note_tie_end = true,
                _ => {}
            },
            "staccato" if self.note.in_artic_block => {
                self.note.pending_articulations.push(Articulation::Staccato)
            }
            "staccatissimo" if self.note.in_artic_block => self
                .note
                .pending_articulations
                .push(Articulation::Staccatissimo),
            "accent" if self.note.in_artic_block => {
                self.note.pending_articulations.push(Articulation::Accent)
            }
            "detached-legato" if self.note.in_artic_block => {
                self.note.note_detached_legato = true;
                self.note.pending_articulations.push(Articulation::Staccato);
                self.note.pending_articulations.push(Articulation::Tenuto);
            }
            "tenuto" if self.note.in_artic_block => {
                self.note.pending_articulations.push(Articulation::Tenuto)
            }
            "strong-accent" if self.note.in_artic_block => {
                self.note.note_marcato_down = attr_str(e, "type").as_deref() == Some("down");
                self.note.pending_articulations.push(Articulation::Marcato)
            }
            "spiccato"
            | "stress"
            | "unstress"
            | "soft-accent"
            | "delayed-turn"
            | "delayed-inverted-turn"
            | "vertical-turn"
            | "inverted-vertical-turn"
            | "schleifer"
            | "thumb-position"
            | "double-tongue"
            | "triple-tongue"
            | "haydn"
                if self.note.in_notations =>
            {
                if let Some(mark) = EXTRA_NOTATIONS
                    .iter()
                    .find(|mark| mark.split_once('/').is_some_and(|(_, name)| name == tag))
                {
                    self.note.note_extra_notations.push((*mark).to_string());
                }
            }
            "natural" | "artificial" | "base-pitch" | "touching-pitch" | "sounding-pitch"
                if self.note.in_technical_block =>
            {
                if let Some(mark) = EXTRA_NOTATIONS
                    .iter()
                    .find(|mark| mark.strip_prefix("technical/harmonic>") == Some(tag.as_str()))
                {
                    self.note.note_extra_notations.push((*mark).to_string());
                }
            }
            "trill-mark" if self.note.in_ornament_block => {
                self.note.pending_articulations.push(Articulation::Trill)
            }
            "mordent" if self.note.in_ornament_block => {
                self.note.pending_articulations.push(Articulation::Mordent)
            }
            "inverted-mordent" if self.note.in_ornament_block => self
                .note
                .pending_articulations
                .push(Articulation::InvertedMordent),
            "turn" if self.note.in_ornament_block => {
                self.note.pending_articulations.push(Articulation::Turn)
            }
            "inverted-turn" if self.note.in_ornament_block => self
                .note
                .pending_articulations
                .push(Articulation::InvertedTurn),
            "shake" if self.note.in_ornament_block => {
                self.note.pending_articulations.push(Articulation::Shake)
            }
            "tremolo" if self.note.in_ornament_block => self
                .note
                .pending_articulations
                .push(Articulation::Tremolo(1)),
            // Standard MusicXML puts <slide> in <notations>; older acorde output put it
            // in <technical>.
            "slide" if self.note.in_technical_block || self.note.in_notations => {
                if attr_str(e, "type").as_deref() == Some("stop") {
                    self.note.note_slide_stop = true;
                } else {
                    self.note.pending_guitar_technique = Some(GuitarTechnique::Slide);
                }
            }
            "non-arpeggiate" if self.note.in_notations => {
                self.note.note_non_arpeggiate = attr_str(e, "type");
            }
            "hammer-on" if self.note.in_technical_block => {
                self.note.note_technique_stop |= attr_str(e, "type").as_deref() == Some("stop");
                self.note.pending_guitar_technique = Some(GuitarTechnique::HammerOn);
            }
            "pull-off" if self.note.in_technical_block => {
                self.note.note_technique_stop |= attr_str(e, "type").as_deref() == Some("stop");
                self.note.pending_guitar_technique = Some(GuitarTechnique::PullOff);
            }
            "up-bow" if self.note.in_technical_block => {
                self.note.pending_articulations.push(Articulation::UpBow)
            }
            "down-bow" if self.note.in_technical_block => {
                self.note.pending_articulations.push(Articulation::DownBow)
            }
            "harmonic" if self.note.in_technical_block => {
                self.note.pending_articulations.push(Articulation::Harmonic)
            }
            "open-string" if self.note.in_technical_block => self
                .note
                .pending_articulations
                .push(Articulation::OpenString),
            "stopped" if self.note.in_technical_block => {
                self.note.pending_articulations.push(Articulation::Stopped)
            }
            "snap-pizzicato" if self.note.in_technical_block => self
                .note
                .pending_articulations
                .push(Articulation::SnapPizzicato),
            "tap" if self.note.in_technical_block => self.note.pending_articulations.push(
                if attr_str(e, "hand").as_deref() == Some("left") {
                    Articulation::LeftHandTap
                } else {
                    Articulation::Tap
                },
            ),
            "fermata" if self.note.in_notations => {
                self.note.note_fermata_inverted |=
                    attr_str(e, "type").as_deref() == Some("inverted");
                self.note.pending_articulations.push(Articulation::Fermata)
            }
            "breath-mark" if self.note.in_notations => self
                .note
                .pending_articulations
                .push(Articulation::BreathMark),
            "caesura" if self.note.in_notations => {
                self.note.pending_articulations.push(Articulation::Caesura)
            }
            "scoop" if self.note.in_notations => {
                self.note.pending_articulations.push(Articulation::Scoop)
            }
            "plop" if self.note.in_notations => {
                self.note.pending_articulations.push(Articulation::Plop)
            }
            "doit" if self.note.in_notations => {
                self.note.pending_articulations.push(Articulation::Doit)
            }
            "falloff" if self.note.in_notations => {
                self.note.pending_articulations.push(Articulation::Falloff)
            }
            "arpeggiate" if self.note.in_notations => {
                let dir = attr_str(e, "direction");
                self.note.note_arpeggiate = Some(!matches!(dir.as_deref(), Some("down")));
                self.note.note_arpeggio_undirected = dir.is_none();
                self.note.note_arpeggio_number = attr_str(e, "number")
                    .and_then(|n| n.parse().ok())
                    .filter(|n| *n > 0);
            }
            "grace" if self.note.in_note => {
                self.note.note_is_grace = true;
                self.note.note_grace_slash = attr_is_yes(e, "slash");
            }
            "cue" if self.note.in_note => {
                self.note.note_is_cue = true;
            }
            "part-group" => {
                self.empty_part_group(e)?;
            }
            "wavy-line" if self.note.in_notations => match attr_str(e, "type").as_deref() {
                Some("start") => {
                    self.note.note_trill_line_start = true;
                    self.spans.note_spanner_events.push(ParsedSpannerEvent {
                        kind: NotationSpannerKind::TrillLine,
                        action: SpannerAction::Start,
                        number: parse_spanner_number(attr_str(e, "number"))?,
                        line_type: attr_str(e, "line-type"),
                        text: None,
                        placement: attr_str(e, "placement"),
                        ottava_size: None,
                    });
                }
                Some("stop") => {
                    self.note.note_trill_line_end = true;
                    self.spans.note_spanner_events.push(ParsedSpannerEvent {
                        kind: NotationSpannerKind::TrillLine,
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
            "wedge" => {
                self.spans.pending_direction_wedge_number =
                    parse_spanner_number(attr_str(e, "number"))?;
                match attr_str(e, "type").as_deref() {
                    Some("crescendo") => {
                        self.spans.pending_direction_wedge = Some(Some(HairpinKind::Crescendo));
                    }
                    Some("diminuendo") | Some("decrescendo") => {
                        self.spans.pending_direction_wedge = Some(Some(HairpinKind::Decrescendo));
                    }
                    Some("stop") => self.spans.pending_direction_wedge = Some(None),
                    _ => {}
                }
            }
            "octave-shift" => {
                self.empty_octave_shift(e)?;
            }
            "dashes" if self.direction.in_direction_type => match attr_str(e, "type").as_deref() {
                Some("start") => {
                    self.spans
                        .pending_direction_spanner_events
                        .push(ParsedSpannerEvent {
                            kind: NotationSpannerKind::Dashes,
                            action: SpannerAction::Start,
                            number: parse_spanner_number(attr_str(e, "number"))?,
                            line_type: Some("dashed".to_string()),
                            text: None,
                            placement: self.direction.pending_direction_placement.clone(),
                            ottava_size: None,
                        });
                }
                Some("stop") => {
                    if let Some(address) = self.cursor.last_note_address.clone() {
                        apply_spanner_event(
                            &mut self.score,
                            &mut self.spans.open_spanners,
                            ParsedSpannerEvent {
                                kind: NotationSpannerKind::Dashes,
                                action: SpannerAction::Stop,
                                number: parse_spanner_number(attr_str(e, "number"))?,
                                line_type: Some("dashed".to_string()),
                                text: None,
                                placement: self.direction.pending_direction_placement.clone(),
                                ottava_size: None,
                            },
                            address,
                            self.tolerated,
                        )?;
                    }
                }
                _ => {}
            },
            "senza-misura" => self.attrs.pending_senza_misura = true,
            "pedal" if attr_str(e, "line").as_deref() == Some("no") => {
                let number = parse_spanner_number(attr_str(e, "number"))?;
                let hidden = attr_str(e, "sign").as_deref() == Some("no");
                match attr_str(e, "type").as_deref() {
                    Some("start" | "resume") => {
                        self.spans.pending_timed_pedals.push((true, number, hidden));
                    }
                    Some("stop" | "discontinue") => {
                        self.spans
                            .pending_timed_pedals
                            .push((false, number, hidden));
                    }
                    Some("change") => {
                        self.spans
                            .pending_timed_pedals
                            .push((false, number, hidden));
                        self.spans.pending_timed_pedals.push((true, number, hidden));
                    }
                    _ => {}
                }
            }
            "pedal" => match attr_str(e, "type").as_deref() {
                Some("start" | "resume") => {
                    if attr_str(e, "type").as_deref() == Some("resume") {
                        self.spans
                            .pedal_start_types
                            .insert(parse_spanner_number(attr_str(e, "number"))?, "resume");
                    }
                    self.spans.pending_timed_pedals.push((
                        true,
                        parse_spanner_number(attr_str(e, "number"))?,
                        true,
                    ));
                    self.spans
                        .pending_direction_spanner_events
                        .push(ParsedSpannerEvent {
                            kind: NotationSpannerKind::Pedal,
                            action: SpannerAction::Start,
                            number: parse_spanner_number(attr_str(e, "number"))?,
                            line_type: attr_str(e, "line"),
                            text: unsigned_pedal_text(e),
                            placement: self.direction.pending_direction_placement.clone(),
                            ottava_size: None,
                        });
                }
                Some("stop" | "discontinue" | "change") => {
                    // Keep the line's note anchor for drawing, and the independent
                    // score-time position for playback between note onsets.
                    let change = attr_str(e, "type").as_deref() == Some("change");
                    let number = parse_spanner_number(attr_str(e, "number"))?;
                    self.spans.pending_timed_pedals.push((false, number, true));
                    if let Some(address) = self
                        .cursor
                        .last_note_address
                        .clone()
                        .or_else(|| self.cursor.previous_measure_last_note_address.clone())
                    {
                        let spanner_count = self.score.spanners.len();
                        apply_spanner_event(
                            &mut self.score,
                            &mut self.spans.open_spanners,
                            ParsedSpannerEvent {
                                kind: NotationSpannerKind::Pedal,
                                action: SpannerAction::Stop,
                                number,
                                line_type: attr_str(e, "line"),
                                text: None,
                                placement: self.direction.pending_direction_placement.clone(),
                                ottava_size: None,
                            },
                            address,
                            self.tolerated,
                        )?;
                        let start_type = self.spans.pedal_start_types.remove(&number);
                        if self.score.spanners.len() > spanner_count
                            && let Some(spanner) = self.score.spanners.last_mut()
                        {
                            spanner.start_type = start_type.map(str::to_string);
                            spanner.end_type = change.then(|| "change".to_string());
                        }
                        if change {
                            self.spans.pedal_start_types.insert(number, "change");
                        }
                    } else {
                        return Err(Error::Xml(
                            "MusicXML pedal stop has no preceding note".into(),
                        ));
                    }
                    if change {
                        self.spans.pending_timed_pedals.push((true, number, true));
                        self.spans
                            .pending_direction_spanner_events
                            .push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::Pedal,
                                action: SpannerAction::Start,
                                number,
                                line_type: attr_str(e, "line"),
                                text: unsigned_pedal_text(e),
                                placement: self.direction.pending_direction_placement.clone(),
                                ottava_size: None,
                            });
                    }
                }
                _ => {}
            },
            "ending" if self.cursor.in_barline => apply_musicxml_ending(
                &mut self.score,
                self.part_index,
                &self.cursor.barline_location,
                attr_str(e, "number"),
                attr_str(e, "type"),
                attr_str(e, "print-object").as_deref() == Some("no"),
            ),
            "segno" if self.direction.in_direction_type => {
                self.direction.pending_navigation = Some("Segno".to_string())
            }
            "coda" if self.direction.in_direction_type => {
                self.direction.pending_navigation = Some("Coda".to_string())
            }
            "sound" if self.direction.in_direction => {
                self.empty_sound(e)?;
            }
            "sound" if !self.direction.in_direction && !self.note.in_note => self.bare_sound(e),
            "repeat" if self.cursor.in_barline => {
                let dir = attr_str(e, "direction").unwrap_or_default();
                if let Some(pi) = self.part_index {
                    for staff in &mut self.score.parts[pi].staves {
                        let Some(m) = staff.measures.last_mut() else {
                            continue;
                        };
                        match dir.as_str() {
                            "forward" => m.barline_left = Barline::RepeatStart,
                            "backward" => m.barline_right = Barline::RepeatEnd,
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl MusicXmlReader<'_> {
    /// `<part-group>` self-closed.
    pub(super) fn empty_part_group(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        let pg_type = attr_str(e, "type").unwrap_or_default();
        let pg_num = attr_str(e, "number").unwrap_or_else(|| "1".to_string());
        if pg_type == "start" {
            self.part_list.open_groups.insert(
                pg_num.clone(),
                (
                    self.part_list.part_list_part_count,
                    PartGroupSymbol::None,
                    false,
                ),
            );
        } else if pg_type == "stop"
            && let Some((first_part, symbol, barlines_connect)) =
                self.part_list.open_groups.remove(&pg_num)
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
        Ok(())
    }

    /// `<octave-shift>` self-closed.
    pub(super) fn empty_octave_shift(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        let shift_type = attr_str(e, "type").unwrap_or_default();
        let shift_size: u8 = attr_str(e, "size")
            .and_then(|s| s.parse().ok())
            .unwrap_or(8);
        match shift_type.as_str() {
            // Notes carry their sounding pitch; `up` displays them higher,
            // which is an 8vb (15mb), and `down` an 8va (15ma).
            "up" => {
                let number = parse_spanner_number(attr_str(e, "number"))?;
                self.spans
                    .open_ottava_types
                    .insert(number, shift_type.clone());
                self.spans.pending_ottava_start = Some(if shift_size >= 15 {
                    OttavaKind::Mb15
                } else {
                    OttavaKind::Vb8
                });
                self.spans
                    .pending_direction_spanner_events
                    .push(ParsedSpannerEvent {
                        kind: NotationSpannerKind::Ottava,
                        action: SpannerAction::Start,
                        number,
                        line_type: attr_str(e, "line-type"),
                        text: None,
                        placement: self.direction.pending_direction_placement.clone(),
                        ottava_size: Some(shift_size),
                    });
            }
            "down" => {
                let number = parse_spanner_number(attr_str(e, "number"))?;
                self.spans
                    .open_ottava_types
                    .insert(number, shift_type.clone());
                self.spans.pending_ottava_start = Some(if shift_size >= 15 {
                    OttavaKind::Ma15
                } else {
                    OttavaKind::Va8
                });
                self.spans
                    .pending_direction_spanner_events
                    .push(ParsedSpannerEvent {
                        kind: NotationSpannerKind::Ottava,
                        action: SpannerAction::Start,
                        number,
                        line_type: attr_str(e, "line-type"),
                        text: None,
                        placement: self.direction.pending_direction_placement.clone(),
                        ottava_size: Some(shift_size),
                    });
            }
            "stop" => {
                let number = parse_spanner_number(attr_str(e, "number"))?;
                // The legacy flag marks the same note as the typed stop: the latest one read.
                if let Some(address) = self.cursor.last_note_address.as_ref()
                    && let Some(n) = self.score.parts[address.part]
                        .staves
                        .get_mut(address.staff)
                        .and_then(|staff| staff.measures.get_mut(address.measure))
                        .and_then(|measure| measure.voices.get_mut(address.voice))
                        .and_then(|voice| voice.get_mut(address.note))
                {
                    n.ottava_end = true;
                }
                let address = self.cursor.last_note_address.clone().ok_or_else(|| {
                    Error::Xml("MusicXML octave-shift stop has no preceding note".into())
                })?;
                apply_spanner_event(
                    &mut self.score,
                    &mut self.spans.open_spanners,
                    ParsedSpannerEvent {
                        kind: NotationSpannerKind::Ottava,
                        action: SpannerAction::Stop,
                        number,
                        line_type: attr_str(e, "line-type"),
                        text: None,
                        placement: self.direction.pending_direction_placement.clone(),
                        ottava_size: Some(shift_size),
                    },
                    address,
                    self.tolerated,
                )?;
                // An orphan stop was already reported by apply_spanner_event.
                if let Some(ottava_type) = self.spans.open_ottava_types.remove(&number)
                    && let Some(spanner) = self.score.spanners.last_mut()
                {
                    spanner.ottava_type = Some(ottava_type);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// A bare `<sound tempo>` in the first bar sets the playback tempo without a visible
    /// metronome mark.
    pub(super) fn bare_sound(&mut self, e: &BytesStart<'_>) {
        if let (Some(0), Some(bpm)) = (
            self.part_index,
            attr_str(e, "tempo").and_then(|s| s.trim().parse::<f64>().ok()),
        ) && self.score.parts[0].staves[0].measures.len() == 1
        {
            self.score.settings.tempo_bpm = bpm.round().clamp(1.0, 65535.0) as u16;
            // Record that the source wrote it: the writer adds no tempo to a score
            // that never had one.
            let first = &mut self.score.parts[0].staves[0].measures[0];
            first
                .tempo_changes
                .retain(|change| change.position_beats > 1e-9);
            first
                .tempo_changes
                .insert(0, acorde_core::TempoChange::new(0.0, bpm));
        }
    }

    /// `<sound>` self-closed.
    pub(super) fn empty_sound(&mut self, e: &BytesStart<'_>) -> Result<(), Error> {
        if attr_present(e, "dacapo")
            && !matches!(
                self.direction.pending_navigation.as_deref(),
                Some("DaCapoAlFine" | "DaCapoAlCoda")
            )
        {
            self.direction.pending_navigation = Some("DaCapo".to_string());
        }
        if attr_present(e, "dalsegno")
            && !matches!(
                self.direction.pending_navigation.as_deref(),
                Some("DalSegnoAlFine" | "DalSegnoAlCoda")
            )
        {
            self.direction.pending_navigation = Some("DalSegno".to_string());
        }
        if attr_present(e, "fine") {
            self.direction.pending_navigation = Some("Fine".to_string());
        }
        if attr_present(e, "tocoda") {
            self.direction.pending_navigation = Some("ToCoda".to_string());
        }
        if let Some(bpm) = attr_str(e, "tempo")
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|bpm| bpm.is_finite() && *bpm > 0.0)
        {
            self.direction.pending_sound_tempo = Some(bpm);
        }
        Ok(())
    }
}
