use super::*;

/// A pitch's `@pname`/`@oct` and accidental, or for an unpitched (percussion) note only
/// `@loc`, the staff step above the bottom line (E4), as the reader takes it.
fn append_mei_note_position(out: &mut String, note: &Note, pitch: &Pitch, shown: Option<bool>) {
    if note.is_unpitched {
        let step = "CDEFGAB".find(pitch.step.to_char()).unwrap_or(0) as i32;
        out.push_str(&format!(
            " loc=\"{}\"",
            i32::from(pitch.octave) * 7 + step - 30
        ));
    } else if let Some(shown) = shown {
        append_mei_pitch_attrs(out, pitch, shown);
    } else {
        append_mei_pname_oct(out, pitch);
    }
    let shape = match note.note_head {
        acorde_core::NoteHead::X => "x",
        acorde_core::NoteHead::Cross => "+",
        acorde_core::NoteHead::Diamond => "diamond",
        acorde_core::NoteHead::Slash => "slash",
        acorde_core::NoteHead::Triangle => "isotriangle",
        _ => return,
    };
    out.push_str(&format!(" head.shape=\"{shape}\""));
}

pub(super) fn append_mei_note(
    out: &mut String,
    note: &Note,
    id: &str,
    written: &[bool],
    tab_courses: Option<u8>,
) -> Result<(), Error> {
    if let Some(courses) = tab_courses
        && !note.is_rest
        && !note.pitches.is_empty()
    {
        // Tablature staves use <tabGrp> with string/fret on each note (pitch kept as well).
        let dur = mei_dur(&note.duration);
        out.push_str(&format!("<tabGrp xml:id=\"{id}\" dur=\"{dur}\""));
        if note.dot_count > 0 {
            out.push_str(&format!(" dots=\"{}\"", note.dot_count));
        }
        let per_pitch = has_per_pitch_ties(note);
        if !per_pitch && let Some(tie) = mei_tie(note.tie_start, note.tie_end) {
            out.push_str(&format!(" tie=\"{tie}\""));
        }
        out.push('>');
        // tabGrp carries no grace or stem attributes, so they go on its notes. On-note
        // articulations stay out: Verovio (6.3) crashes on `@artic` inside a tabGrp.
        for (index, pitch) in note.pitches.iter().enumerate() {
            out.push_str(&format!("<note xml:id=\"{id}_p{}\"", index + 1));
            append_mei_pitch_attrs(out, pitch, false);
            if per_pitch
                && let Some(tie) = mei_tie(note.pitch_tie_start(index), note.pitch_tie_end(index))
            {
                out.push_str(&format!(" tie=\"{tie}\""));
            }
            append_mei_grace_and_stem(out, note);
            if note.hidden {
                out.push_str(" visible=\"false\"");
            }
            let tab = note
                .tab_positions
                .get(index)
                .or_else(|| (index == 0).then_some(note.tab_position.as_ref()).flatten());
            if let Some(tab) = tab {
                // acorde string 1 is the lowest; MEI course 1 is the highest.
                let course = if tab.string >= 1 && tab.string <= courses {
                    courses + 1 - tab.string
                } else {
                    tab.string
                };
                out.push_str(&format!(
                    " tab.course=\"{course}\" tab.fret=\"{}\"",
                    tab.fret
                ));
            }
            if index == 0 && (note.lyric.is_some() || !note.additional_lyrics.is_empty()) {
                out.push('>');
                append_mei_verses(out, note);
                out.push_str("</note>");
            } else {
                out.push_str("/>");
            }
        }
        out.push_str("</tabGrp>");
        return Ok(());
    }
    let shown = |index: usize| written.get(index).copied().unwrap_or(true);
    let dur = mei_dur(&note.duration);
    let is_chord = !note.is_rest && note.pitches.len() > 1;
    if note.is_rest {
        // A hidden rest is MEI's `<space>`.
        let element = if note.hidden { "space" } else { "rest" };
        out.push_str(&format!("<{element} dur=\"{dur}\""));
        if let Some(display) = note.rest_display.as_ref().filter(|_| !note.hidden) {
            out.push_str(&format!(
                " ploc=\"{}\" oloc=\"{}\"",
                format!("{:?}", display.step).to_lowercase(),
                display.octave
            ));
        }
    } else if is_chord {
        out.push_str(&format!("<chord xml:id=\"{id}\" dur=\"{dur}\""));
        append_mei_grace_and_stem(out, note);
    } else if let Some(pitch) = note.pitches.first() {
        out.push_str(&format!("<note xml:id=\"{id}\""));
        // A requested accidental is written as an `<accid>` child, which carries its role.
        let requested = mei_requested_accid(pitch, note.accidental_display(0)).is_some();
        append_mei_note_position(out, note, pitch, (!requested).then(|| shown(0)));
        if note.is_parenthesized(0) {
            out.push_str(" enclose=\"paren\"");
        }
        out.push_str(&format!(" dur=\"{dur}\""));
        append_mei_grace_and_stem(out, note);
    } else {
        return Err(Error::Xml("cannot serialize note without pitch".into()));
    }
    if note.is_rest {
        out.push_str(&format!(" xml:id=\"{id}\""));
    }
    if note.dot_count > 0 {
        out.push_str(&format!(" dots=\"{}\"", note.dot_count));
    }
    if note.hidden && !note.is_rest {
        out.push_str(" visible=\"false\"");
    }
    let tie = if has_per_pitch_ties(note) {
        None
    } else {
        mei_tie(note.tie_start, note.tie_end)
    };
    if let Some(tie) = tie {
        out.push_str(&format!(" tie=\"{tie}\""));
    }
    if let Some(cross) = &note.cross_staff {
        out.push_str(&format!(
            " staff=\"{}\"",
            cross.target_staff.saturating_add(1)
        ));
    }
    if !note.is_rest {
        let artic = mei_artic_values(note);
        if !artic.is_empty() {
            out.push_str(&format!(" artic=\"{artic}\""));
        }
    }
    let has_verses = note.lyric.is_some() || !note.additional_lyrics.is_empty();
    if is_chord {
        out.push('>');
        for (index, pitch) in note.pitches.iter().enumerate() {
            out.push_str(&format!("<note xml:id=\"{id}_p{}\"", index + 1));
            let requested = mei_requested_accid(pitch, note.accidental_display(index));
            let written = requested.is_none().then(|| shown(index));
            append_mei_note_position(out, note, pitch, written);
            if note.is_parenthesized(index) {
                out.push_str(" enclose=\"paren\"");
            }
            if has_per_pitch_ties(note)
                && let Some(tie) = mei_tie(note.pitch_tie_start(index), note.pitch_tie_end(index))
            {
                out.push_str(&format!(" tie=\"{tie}\""));
            }
            match requested {
                Some(accid) => out.push_str(&format!(">{accid}</note>")),
                None => out.push_str("/>"),
            }
        }
        append_mei_verses(out, note);
        out.push_str("</chord>");
    } else if !note.is_rest
        && let Some(accid) = note
            .pitches
            .first()
            .and_then(|pitch| mei_requested_accid(pitch, note.accidental_display(0)))
    {
        out.push('>');
        out.push_str(&accid);
        append_mei_verses(out, note);
        out.push_str("</note>");
    } else if has_verses && !note.is_rest {
        out.push('>');
        append_mei_verses(out, note);
        out.push_str("</note>");
    } else {
        out.push_str("/>");
    }
    Ok(())
}

/// Find the note that closes a span opened at (`measure_index`, `voice_index`, `note_index`),
/// searching forward in the same staff and voice across measure boundaries. The opening note
/// itself is accepted only when no later note closes the span.
pub(super) fn mei_span_end(
    staff: &Staff,
    measure_index: usize,
    voice_index: usize,
    note_index: usize,
    is_end: impl Fn(&Note) -> bool,
) -> Option<(usize, usize)> {
    const MAX_SPAN_MEASURES: usize = 256;
    let later = staff
        .measures
        .iter()
        .enumerate()
        .skip(measure_index)
        .take(MAX_SPAN_MEASURES)
        .find_map(|(index, measure)| {
            let skip = if index == measure_index {
                note_index + 1
            } else {
                0
            };
            measure
                .voices
                .get(voice_index)?
                .iter()
                .enumerate()
                .skip(skip)
                .find_map(|(note, candidate)| is_end(candidate).then_some((index, note)))
        });
    later.or_else(|| {
        staff
            .measures
            .get(measure_index)
            .and_then(|measure| measure.voices.get(voice_index))
            .and_then(|voice| voice.get(note_index))
            .filter(|note| is_end(note))
            .map(|_| (measure_index, note_index))
    })
}

/// Measure-level MEI control events (`<dynam>`, `<hairpin>`, `<slur>`, `<pedal>`) addressed by
/// `@startid`/`@endid`, the form Verovio renders. Spans may end in a later measure.
pub(super) fn append_mei_control_events(
    out: &mut String,
    staves: &[Staff],
    measure_index: usize,
    labels: &[String],
    meter_unit: u8,
) {
    for (staff_index, staff) in staves.iter().enumerate() {
        let Some(measure) = staff.measures.get(measure_index) else {
            continue;
        };
        let id_at = |measure: usize, voice: usize, note: usize| {
            mei_note_id(&labels[measure], staff_index, voice, note)
        };
        let n = staff_index + 1;
        for text in &measure.texts {
            let Some(kind) = mei_text_style_type(&text.style) else {
                continue;
            };
            if text.metronome.is_some() {
                continue;
            }
            let tstamp = mei_tstamp(text.position_beats, meter_unit);
            // Words authored as separate elements stay separate.
            let runs: Vec<&str> = if text.runs.len() > 1 && text.runs.join(" ") == text.text {
                text.runs.iter().map(String::as_str).collect()
            } else {
                vec![text.text.as_str()]
            };
            for run in runs {
                out.push_str(&format!(
                    "<dir type=\"{kind}\" staff=\"{n}\" tstamp=\"{tstamp}\""
                ));
                if let Some(place) = &text.placement {
                    out.push_str(&format!(" place=\"{}\"", escape(place)));
                }
                out.push_str(&format!(">{}</dir>", escape(run)));
            }
        }
        for direction in &measure.timed_dynamics {
            let words = if direction.components.is_empty() {
                direction.dynamic.to_musicxml_str().to_string()
            } else {
                direction
                    .components
                    .iter()
                    .filter_map(|component| match component {
                        acorde_core::DynamicDirectionComponent::Dynamic(dynamic) => {
                            Some(dynamic.to_musicxml_str().to_string())
                        }
                        acorde_core::DynamicDirectionComponent::Text(text)
                        | acorde_core::DynamicDirectionComponent::Written(text) => {
                            Some(text.clone())
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let place = match direction.above {
                Some(true) => " place=\"above\"",
                Some(false) => " place=\"below\"",
                None => "",
            };
            out.push_str(&format!(
                "<dynam type=\"acorde-timed\" staff=\"{n}\" tstamp=\"{}\"{place}>{}</dynam>",
                mei_tstamp(Some(direction.position_beats), meter_unit),
                escape(&words)
            ));
        }
        for (voice_index, voice) in measure.voices.iter().enumerate() {
            for (note_index, note) in voice.iter().enumerate() {
                let start_id = id_at(measure_index, voice_index, note_index);
                if let Some(dynamic) = &note.dynamic {
                    out.push_str(&format!(
                        "<dynam staff=\"{n}\" startid=\"#{start_id}\">{}</dynam>",
                        dynamic.to_musicxml_str()
                    ));
                }
                if let Some(up) = note.arpeggiate
                    && !note.is_rest
                {
                    let order = if up { "up" } else { "down" };
                    // Verovio takes @plist, but not a tabGrp as its target.
                    let plist = if staff.tablature.is_none() {
                        format!(" plist=\"#{start_id}\"")
                    } else {
                        String::new()
                    };
                    out.push_str(&format!(
                        "<arpeg staff=\"{n}\" startid=\"#{start_id}\"{plist} order=\"{order}\"/>"
                    ));
                }
                for (element, form) in note.articulations.iter().filter_map(mei_mark_element) {
                    out.push_str(&format!("<{element} staff=\"{n}\" startid=\"#{start_id}\""));
                    let form = if element == "fermata" && note.fermata_inverted {
                        Some("inv")
                    } else {
                        form
                    };
                    if let Some(form) = form {
                        out.push_str(&format!(" form=\"{form}\""));
                    }
                    out.push_str("/>");
                }
                if let Some(kind) = note.hairpin_start
                    && let Some((end_measure, end_note)) =
                        mei_span_end(staff, measure_index, voice_index, note_index, |note| {
                            note.hairpin_end
                        })
                {
                    let form = match kind {
                        HairpinKind::Crescendo => "cres",
                        HairpinKind::Decrescendo => "dim",
                    };
                    let placement = match note.hairpin_above {
                        Some(true) => " place=\"above\"",
                        Some(false) => " place=\"below\"",
                        None => "",
                    };
                    out.push_str(&format!(
                        "<hairpin form=\"{form}\" staff=\"{n}\" startid=\"#{start_id}\" endid=\"#{}\"{placement}/>",
                        id_at(end_measure, voice_index, end_note)
                    ));
                }
                if note.slur_start
                    && let Some((end_measure, end_note)) =
                        mei_span_end(staff, measure_index, voice_index, note_index, |note| {
                            note.slur_end
                        })
                {
                    out.push_str(&format!(
                        "<slur staff=\"{n}\" startid=\"#{start_id}\" endid=\"#{}\"/>",
                        id_at(end_measure, voice_index, end_note)
                    ));
                }
                if let Some(kind) = note.ottava_start
                    && let Some((end_measure, end_note)) =
                        mei_span_end(staff, measure_index, voice_index, note_index, |note| {
                            note.ottava_end
                        })
                {
                    out.push_str(&format!(
                        "<octave staff=\"{n}\" startid=\"#{start_id}\" endid=\"#{}\" dis=\"{}\" dis.place=\"{}\"/>",
                        id_at(end_measure, voice_index, end_note),
                        kind.musicxml_size(),
                        if matches!(kind, OttavaKind::Va8 | OttavaKind::Ma15) {
                            "above"
                        } else {
                            "below"
                        }
                    ));
                }
                if note.pedal_start
                    && let Some((end_measure, end_note)) =
                        mei_span_end(staff, measure_index, voice_index, note_index, |note| {
                            note.pedal_end
                        })
                {
                    out.push_str(&format!(
                        "<pedal dir=\"down\" staff=\"{n}\" startid=\"#{start_id}\" endid=\"#{}\"/>",
                        id_at(end_measure, voice_index, end_note)
                    ));
                }
            }
        }
    }
}

/// MEI `@artic` value for marks written on the note or chord itself.
/// The space-separated MEI `@artic` value for a note's on-note articulations.
pub(super) fn mei_artic_values(note: &Note) -> String {
    note.articulations
        .iter()
        .filter_map(mei_artic_value)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A note's single-note tremolo slash count, clamped to MEI's `@stem.mod` range.
pub(super) fn mei_tremolo_slashes(note: &Note) -> Option<u8> {
    note.articulations
        .iter()
        .find_map(|articulation| match articulation {
            Articulation::Tremolo(slashes) if *slashes > 0 => Some((*slashes).min(6)),
            _ => None,
        })
}

/// `@grace` plus `@stem.mod`: a slashed grace stem, or the slashes of a single-note tremolo.
pub(super) fn append_mei_grace_and_stem(out: &mut String, note: &Note) {
    if note.is_grace {
        out.push_str(" grace=\"acc\"");
        if note.grace_slash {
            out.push_str(" stem.mod=\"1slash\"");
        }
    } else if let Some(slashes) = mei_tremolo_slashes(note) {
        out.push_str(&format!(" stem.mod=\"{slashes}slash\""));
    }
}

pub(super) fn mei_artic_value(articulation: &Articulation) -> Option<&'static str> {
    Some(match articulation {
        Articulation::Staccato => "stacc",
        Articulation::Staccatissimo => "stacciss",
        Articulation::Tenuto => "ten",
        Articulation::Accent => "acc",
        Articulation::Marcato => "marc",
        Articulation::Shake => "shake",
        Articulation::UpBow => "upbow",
        Articulation::DownBow => "dnbow",
        Articulation::Harmonic => "harm",
        Articulation::OpenString => "open",
        Articulation::Stopped => "stop",
        Articulation::SnapPizzicato => "snap",
        Articulation::Tap | Articulation::LeftHandTap => "tap",
        Articulation::Scoop => "scoop",
        Articulation::Plop => "plop",
        Articulation::Doit => "doit",
        Articulation::Falloff => "fall",
        _ => return None,
    })
}

/// MEI control element (and `@form`) for marks that MEI encodes outside the note.
pub(super) fn mei_mark_element(
    articulation: &Articulation,
) -> Option<(&'static str, Option<&'static str>)> {
    Some(match articulation {
        Articulation::Fermata => ("fermata", None),
        Articulation::Trill => ("trill", None),
        Articulation::Mordent => ("mordent", Some("lower")),
        Articulation::InvertedMordent => ("mordent", Some("upper")),
        Articulation::Turn => ("turn", Some("upper")),
        Articulation::InvertedTurn => ("turn", Some("lower")),
        Articulation::BreathMark => ("breath", None),
        Articulation::Caesura => ("caesura", None),
        _ => return None,
    })
}

pub(super) fn parse_mei_mark(element: &[u8], form: Option<&str>) -> Option<Articulation> {
    Some(match (element, form) {
        (b"fermata", _) => Articulation::Fermata,
        (b"trill", _) => Articulation::Trill,
        (b"mordent", Some("upper")) => Articulation::InvertedMordent,
        (b"mordent", _) => Articulation::Mordent,
        (b"turn", Some("lower")) => Articulation::InvertedTurn,
        (b"turn", _) => Articulation::Turn,
        (b"breath", _) => Articulation::BreathMark,
        (b"caesura", _) => Articulation::Caesura,
        _ => return None,
    })
}

pub(super) fn push_articulation(note: &mut Note, articulation: Articulation) {
    if !note.articulations.contains(&articulation) {
        note.articulations.push(articulation);
    }
}

pub(super) fn mei_staff_group_symbol(symbol: &PartGroupSymbol) -> &'static str {
    match symbol {
        PartGroupSymbol::None => "none",
        PartGroupSymbol::Square => "bracketsq",
        PartGroupSymbol::Brace => "brace",
        PartGroupSymbol::Line => "line",
        PartGroupSymbol::Bracket => "bracket",
        _ => "none",
    }
}

/// Emit `<staffDef>`s for one staff list whose global MEI numbers start after `offset`.
/// `single_label` attaches an instrument label to a lone staff as `<staffDef><label/>`.
pub(super) fn append_mei_staff_defs_at(
    out: &mut String,
    staves: &[Staff],
    groups: &[StaffGroup],
    offset: usize,
    single_label: Option<&str>,
    first_content: &str,
) {
    for staff_index in 0..staves.len() {
        let mut openings = groups
            .iter()
            .filter(|group| group.first_staff == staff_index && group.last_staff < staves.len())
            .collect::<Vec<_>>();
        openings.sort_by_key(|group| std::cmp::Reverse(group.last_staff));
        for group in openings {
            out.push_str(&format!(
                "<staffGrp symbol=\"{}\"{}>",
                mei_staff_group_symbol(&group.symbol),
                if group.barlines_connect {
                    " bar.thru=\"true\""
                } else {
                    ""
                }
            ));
        }
        let mut clef_attrs = mei_clef(&staves[staff_index].clef, "clef.");
        if staves[staff_index].clef == Clef::Percussion
            && let Some(line) = staves[staff_index]
                .measures
                .first()
                .and_then(|measure| measure.clef_display.as_ref())
                .and_then(|display| display.line)
        {
            clef_attrs = clef_attrs.replace("clef.line=\"3\"", &format!("clef.line=\"{line}\""));
        }
        let tablature = staves[staff_index].tablature.as_ref();
        match tablature {
            Some(tab) => out.push_str(&format!(
                "<staffDef n=\"{}\" notationtype=\"tab.guitar\" lines=\"{}\" clef.shape=\"TAB\" clef.line=\"5\"",
                offset + staff_index + 1,
                tab.lines
            )),
            None => out.push_str(&format!(
                "<staffDef n=\"{}\"{clef_attrs}",
                offset + staff_index + 1,
            )),
        }
        let transpose = staves[staff_index].transpose_semitones;
        if transpose != 0 {
            out.push_str(&format!(
                " trans.diat=\"{}\" trans.semi=\"{transpose}\"",
                mei_transpose_steps(transpose)
            ));
        }
        let tuning = tablature.map(mei_tuning).unwrap_or_default();
        let first = if staff_index == 0 { first_content } else { "" };
        let content = format!("{first}{tuning}");
        let content = content.as_str();
        match single_label {
            Some(label) => out.push_str(&format!(
                "><label>{}</label>{content}</staffDef>",
                escape(label)
            )),
            None if !content.is_empty() => out.push_str(&format!(">{content}</staffDef>")),
            None => out.push_str("/>"),
        }
        let mut closings = groups
            .iter()
            .filter(|group| group.last_staff == staff_index && group.first_staff < group.last_staff)
            .collect::<Vec<_>>();
        closings.sort_by_key(|group| group.first_staff);
        for _ in closings {
            out.push_str("</staffGrp>");
        }
    }
}

/// `<tuning>` for a tablature staff, one `<course>` per string (course 1 = highest string).
pub(super) fn mei_tuning(tab: &acorde_core::TablatureConfig) -> String {
    let mut out = String::from("<tuning>");
    let courses = tab.tuning_midi.len();
    // acorde's tuning runs low to high; MEI course 1 is the highest string.
    for (index, midi) in tab.tuning_midi.iter().enumerate() {
        let Ok(midi) = u8::try_from(*midi) else {
            continue;
        };
        out.push_str(&format!("<course n=\"{}\"", courses - index));
        append_mei_pitch_attrs(&mut out, &Pitch::from_midi(midi.min(127), false), false);
        out.push_str("/>");
    }
    out.push_str("</tuning>");
    out
}

/// `<instrDef>` carrying a part's MIDI channel and program, when either differs from the default.
pub(super) fn mei_instr_def(part: &Part) -> String {
    if part.midi_channel == 0 && part.midi_program == 0 {
        return String::new();
    }
    format!(
        "<instrDef midi.channel=\"{}\" midi.instrnum=\"{}\"/>",
        part.midi_channel, part.midi_program
    )
}

pub(super) fn mei_part_label(part: &Part, index: usize) -> String {
    if !part.name.trim().is_empty() {
        part.name.trim().to_string()
    } else if !part.short_name.trim().is_empty() {
        part.short_name.trim().to_string()
    } else {
        format!("Part {}", index + 1)
    }
}

pub(super) fn mei_group_open(out: &mut String, symbol: &PartGroupSymbol, barlines_connect: bool) {
    out.push_str(&format!(
        "<staffGrp symbol=\"{}\"{}>",
        mei_staff_group_symbol(symbol),
        if barlines_connect {
            " bar.thru=\"true\""
        } else {
            ""
        }
    ));
}

/// Emit one labelled unit per part (Verovio/MuseScore form): a lone staff becomes
/// `<staffDef><label/></staffDef>`, a multi-staff part a labelled `<staffGrp>`. Part groups
/// become enclosing `<staffGrp>`s.
pub(super) fn append_mei_part_staff_defs(out: &mut String, score: &Score) {
    let mut offset = 0usize;
    let part_count = score.parts.len();
    for (part_index, part) in score.parts.iter().enumerate() {
        let mut openings = score
            .part_groups
            .iter()
            .filter(|group| {
                group.first_part == part_index
                    && group.first_part < group.last_part
                    && group.last_part < part_count
            })
            .collect::<Vec<_>>();
        openings.sort_by_key(|group| std::cmp::Reverse(group.last_part));
        for group in openings {
            mei_group_open(out, &group.symbol, group.barlines_connect);
        }
        let label = mei_part_label(part, part_index);
        if part.staves.len() == 1 {
            append_mei_staff_defs_at(
                out,
                &part.staves,
                &[],
                offset,
                Some(&label),
                &mei_instr_def(part),
            );
        } else {
            let whole = part.staff_groups.iter().position(|group| {
                group.first_staff == 0 && group.last_staff + 1 == part.staves.len()
            });
            match whole {
                Some(index) => mei_group_open(
                    out,
                    &part.staff_groups[index].symbol,
                    part.staff_groups[index].barlines_connect,
                ),
                None => out.push_str("<staffGrp>"),
            }
            out.push_str(&format!("<label>{}</label>", escape(&label)));
            out.push_str(&mei_instr_def(part));
            let inner = part
                .staff_groups
                .iter()
                .enumerate()
                .filter(|(index, _)| Some(*index) != whole)
                .map(|(_, group)| group.clone())
                .collect::<Vec<_>>();
            append_mei_staff_defs_at(out, &part.staves, &inner, offset, None, "");
            out.push_str("</staffGrp>");
        }
        let closings = score
            .part_groups
            .iter()
            .filter(|group| {
                group.last_part == part_index
                    && group.first_part < group.last_part
                    && group.last_part < part_count
            })
            .count();
        for _ in 0..closings {
            out.push_str("</staffGrp>");
        }
        offset += part.staves.len();
    }
}

/// Flatten every part into one staff list with global MEI staff numbering. Harmony ranges are
/// re-addressed to the flattened staff index so `@endid` stays resolvable across parts.
pub(super) fn mei_flatten_parts(score: &Score) -> Score {
    let mut flat = score.clone();
    let offsets = score
        .parts
        .iter()
        .scan(0usize, |offset, part| {
            let start = *offset;
            *offset += part.staves.len();
            Some(start)
        })
        .collect::<Vec<_>>();
    let mut merged = Part::new(&score.parts[0].name, &score.parts[0].short_name);
    let mut staff_offsets = Vec::new();
    for (part_index, part) in flat.parts.drain(..).enumerate() {
        let offset = offsets[part_index];
        merged
            .staff_groups
            .extend(part.staff_groups.into_iter().map(|group| StaffGroup {
                first_staff: group.first_staff + offset,
                last_staff: group.last_staff + offset,
                ..group
            }));
        staff_offsets.extend(std::iter::repeat_n(offset, part.staves.len()));
        merged.staves.extend(part.staves);
    }
    for (staff, &part_offset) in merged.staves.iter_mut().zip(&staff_offsets) {
        for measure in &mut staff.measures {
            for voice in &mut measure.voices {
                for note in voice {
                    if let Some(end) = note
                        .chord_symbol
                        .as_mut()
                        .and_then(|chord| chord.range_end.as_mut())
                    {
                        end.staff += offsets.get(end.part).copied().unwrap_or(0);
                        end.part = 0;
                    }
                    if let Some(cross) = note.cross_staff.as_mut() {
                        cross.target_staff += part_offset;
                    }
                }
            }
        }
    }
    flat.parts = vec![merged];
    flat
}

pub(super) fn append_mei_chord_definitions(out: &mut String, definitions: &[ChordDefinition]) {
    if definitions.is_empty() {
        return;
    }
    out.push_str("<chordTable>");
    for definition in definitions {
        out.push_str("<chordDef");
        if let Some(id) = &definition.id {
            out.push_str(&format!(" xml:id=\"{}\"", escape(id)));
        }
        if let Some(label) = &definition.label {
            out.push_str(&format!(" label=\"{}\"", escape(label)));
        }
        if let Some(kind) = &definition.kind {
            out.push_str(&format!(" type=\"{}\"", escape(kind)));
        }
        if let Some(position) = definition.fret_position {
            out.push_str(&format!(" tab.pos=\"{position}\""));
        }
        if let Some(strings) = &definition.tab_strings {
            out.push_str(&format!(" tab.strings=\"{}\"", escape(strings)));
        }
        if let Some(courses) = &definition.tab_courses {
            out.push_str(&format!(" tab.courses=\"{}\"", escape(courses)));
        }
        if definition.members.is_empty() {
            out.push_str("/>");
            continue;
        }
        out.push('>');
        for member in &definition.members {
            out.push_str("<chordMember");
            if let Some(id) = &member.id {
                out.push_str(&format!(" xml:id=\"{}\"", escape(id)));
            }
            if let Some(pitch) = &member.pitch {
                out.push_str(&format!(
                    " pname=\"{}\" oct=\"{}\"",
                    pitch.step.to_char().to_ascii_lowercase(),
                    pitch.octave
                ));
                let accid = match (pitch.alter, pitch.microtone_cents) {
                    (0, -75) => Some("3qf"),
                    (0, -50) => Some("qf"),
                    (0, -25) => Some("1qf"),
                    (0, 25) => Some("1qs"),
                    (0, 50) => Some("qs"),
                    (0, 75) => Some("3qs"),
                    (-2, 0) => Some("ff"),
                    (-1, 0) => Some("f"),
                    (1, 0) => Some("s"),
                    (2, 0) => Some("ss"),
                    _ => None,
                };
                if let Some(accid) = accid {
                    out.push_str(&format!(" accid.ges=\"{accid}\""));
                }
            }
            if let Some(string) = member.tab_string {
                out.push_str(&format!(" tab.string=\"{string}\""));
            }
            if let Some(course) = member.tab_course {
                out.push_str(&format!(" tab.course=\"{course}\""));
            }
            if let Some(fret) = member.tab_fret {
                out.push_str(&format!(" tab.fret=\"{fret}\""));
            }
            if let Some(fingering) = member.fingering {
                out.push_str(&format!(" tab.fing=\"{fingering}\""));
            }
            out.push_str("/>");
        }
        for barre in &definition.barres {
            out.push_str("<barre");
            if let Some(start) = &barre.start_member {
                out.push_str(&format!(" startid=\"{}\"", escape(start)));
            }
            if let Some(end) = &barre.end_member {
                out.push_str(&format!(" endid=\"{}\"", escape(end)));
            }
            if let Some(fret) = barre.fret {
                out.push_str(&format!(" fret=\"{fret}\""));
            }
            if let Some(label) = &barre.label {
                out.push_str(&format!(" label=\"{}\"", escape(label)));
            }
            if let Some(kind) = &barre.kind {
                out.push_str(&format!(" type=\"{}\"", escape(kind)));
            }
            out.push_str("/>");
        }
        out.push_str("</chordDef>");
    }
    out.push_str("</chordTable>");
}

/// Explicit beam runs (`Begin` … `End`) that nest cleanly with the tuplet ranges.
pub(super) fn mei_beam_groups(
    states: &[BeamState],
    tuplets: &[(usize, usize)],
) -> Vec<(usize, usize)> {
    let mut groups = Vec::new();
    let mut start = None;
    for (index, state) in states.iter().enumerate() {
        match state {
            BeamState::Begin => start = Some(index),
            BeamState::Continue | BeamState::ForwardHook | BeamState::BackwardHook => {}
            BeamState::End => {
                if let Some(first) = start.take()
                    && first < index
                {
                    groups.push((first, index));
                }
            }
            BeamState::None | BeamState::BeginEnd => start = None,
            _ => start = None,
        }
    }
    groups.retain(|&(first, last)| {
        tuplets.iter().all(|&(a, b)| {
            last < a || b < first || (first <= a && b <= last) || (a <= first && last <= b)
        })
    });
    groups
}

/// `<dir type>` values carrying acorde's typed measure text styles.
pub(super) fn mei_text_style_type(style: &TextStyle) -> Option<&'static str> {
    Some(match style {
        TextStyle::Expression => "acorde-expression",
        TextStyle::Technique => "acorde-technique",
        TextStyle::Lyrics => "acorde-lyrics",
        TextStyle::RehearsalMark => "acorde-rehearsal",
        TextStyle::Generic => "acorde-generic",
        TextStyle::ChordSymbol | TextStyle::FiguredBass => return None,
        _ => "acorde-generic",
    })
}

pub(super) fn parse_mei_text_style(value: &str) -> Option<TextStyle> {
    Some(match value {
        "acorde-expression" => TextStyle::Expression,
        "acorde-technique" => TextStyle::Technique,
        "acorde-lyrics" => TextStyle::Lyrics,
        "acorde-rehearsal" => TextStyle::RehearsalMark,
        "acorde-generic" => TextStyle::Generic,
        _ => return None,
    })
}

pub(super) fn mei_note_id(label: &str, staff: usize, voice: usize, note: usize) -> String {
    format!("n{}_{}_{}_{}", label, staff + 1, voice + 1, note + 1)
}

/// Per-measure id labels: the measure number, made unique when numbers repeat (pickups numbered
/// 0 twice, restarted numbering, second endings) so every `xml:id` stays distinct.
pub(super) fn mei_measure_labels(staves: &[Staff]) -> Vec<String> {
    let count = staves
        .iter()
        .map(|staff| staff.measures.len())
        .max()
        .unwrap_or(0);
    let mut seen = HashSet::new();
    (0..count)
        .map(|index| {
            let number = staves
                .iter()
                .find_map(|staff| staff.measures.get(index))
                .map_or((index + 1) as u32, |measure| measure.number);
            if seen.insert(number) {
                number.to_string()
            } else {
                format!("{number}x{}", index + 1)
            }
        })
        .collect()
}

pub(super) fn append_mei_measure_staves(
    out: &mut String,
    staves: &[Staff],
    measure_index: usize,
    label: &str,
    default_time: &TimeSignature,
    staff_fifths: &[i8],
) -> Result<(), Error> {
    for (staff_index, staff) in staves.iter().enumerate() {
        let Some(measure) = staff.measures.get(measure_index) else {
            continue;
        };
        let written =
            mei_written_accidentals(measure, staff_fifths.get(staff_index).copied().unwrap_or(0));
        out.push_str(&format!("<staff n=\"{}\">", staff_index + 1));
        // Verovio resolves a cross-staff note through the layer with the same @n on the target
        // staff, so make sure that layer exists (empty when this staff has nothing in it).
        let mut cross_layers = staves
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != staff_index)
            .filter_map(|(_, other)| other.measures.get(measure_index))
            .flat_map(|other| {
                other
                    .voices
                    .iter()
                    .enumerate()
                    .filter_map(|(voice_index, voice)| {
                        voice
                            .iter()
                            .any(|note| {
                                note.cross_staff
                                    .as_ref()
                                    .is_some_and(|cross| cross.target_staff == staff_index)
                            })
                            .then_some(voice_index)
                    })
            })
            .filter(|voice_index| {
                measure
                    .voices
                    .get(*voice_index)
                    .is_none_or(|voice| voice.is_empty())
            })
            .collect::<Vec<_>>();
        cross_layers.sort_unstable();
        cross_layers.dedup();
        let repeated: Vec<acorde_core::MidMeasureClef> = measure
            .repeated_clefs
            .iter()
            .filter_map(|repeated| {
                let offset = acorde_core::MeasureLength::from_beats(repeated.position_beats)?;
                Some(acorde_core::MidMeasureClef {
                    offset,
                    clef: repeated.clef.clone(),
                })
            })
            .collect();
        let mut clef_change = measure.clef.clone().or_else(|| {
            measure
                .repeated_clefs
                .iter()
                .find(|repeated| repeated.position_beats <= 1e-9)
                .map(|repeated| repeated.clef.clone())
        });
        // Each mid-bar clef goes in the first layer with a note starting at or after it.
        let mut pending_mid_clefs: Vec<&acorde_core::MidMeasureClef> =
            measure.mid_clefs.iter().chain(repeated.iter()).collect();
        pending_mid_clefs.sort_by(|a, b| {
            let beats = |change: &acorde_core::MidMeasureClef| change.offset.beats().unwrap_or(0.0);
            beats(a).total_cmp(&beats(b))
        });
        for (voice_index, voice) in measure.voices.iter().enumerate() {
            if voice.is_empty() {
                continue;
            }
            out.push_str(&format!("<layer n=\"{}\">", voice_index + 1));
            if let Some(clef) = clef_change.take() {
                out.push_str(&format!("<clef{}/>", mei_clef(&clef, "")));
            }
            let last_start: f64 = voice
                .iter()
                .rev()
                .skip(1)
                .filter(|note| !note.is_grace)
                .map(Note::beats)
                .sum();
            let (hosted, rest): (Vec<_>, Vec<_>) =
                pending_mid_clefs.drain(..).partition(|change| {
                    change
                        .offset
                        .beats()
                        .is_some_and(|offset| offset <= last_start + 1e-9)
                });
            pending_mid_clefs = rest;
            let mut hosted = hosted.into_iter().peekable();
            let mut note_start = 0.0;
            let tuplets = crate::tuplet_groups(voice);
            // Without explicit beaming, write the default beat grouping so renderers that do not
            // auto-beam (Verovio) show beams rather than flags.
            let beam_states = if voice.iter().all(|note| note.beam == BeamState::None) {
                compute_beams(voice, measure.time_sig.as_ref().unwrap_or(default_time))
            } else {
                voice.iter().map(|note| note.beam).collect()
            };
            let beams = mei_beam_groups(&beam_states, &tuplets);
            for (note_index, note) in voice.iter().enumerate() {
                while let Some(change) = hosted.next_if(|change| {
                    change
                        .offset
                        .beats()
                        .is_some_and(|offset| offset <= note_start + 1e-9)
                }) {
                    out.push_str(&format!("<clef{}/>", mei_clef(&change.clef, "")));
                }
                if !note.is_grace {
                    note_start += note.beats();
                }
                // Outer containers open first: a tuplet enclosing a beam, or a beam enclosing
                // whole tuplets; identical ranges put the tuplet outside.
                let mut openings = tuplets
                    .iter()
                    .filter(|group| group.0 == note_index)
                    .map(|group| (group.1, true))
                    .chain(
                        beams
                            .iter()
                            .filter(|group| group.0 == note_index)
                            .map(|group| (group.1, false)),
                    )
                    .collect::<Vec<_>>();
                openings.sort_by_key(|(end, is_tuplet)| (std::cmp::Reverse(*end), !is_tuplet));
                for (_, is_tuplet) in &openings {
                    match (is_tuplet, &note.tuplet) {
                        (true, Some(tuplet)) => out.push_str(&format!(
                            "<tuplet num=\"{}\" numbase=\"{}\">",
                            tuplet.actual_notes, tuplet.normal_notes
                        )),
                        _ => out.push_str("<beam>"),
                    }
                }
                let id = mei_note_id(label, staff_index, voice_index, note_index);
                if voice.len() == 1 && note.is_plain_whole_rest() {
                    let visible = if note.hidden {
                        " visible=\"false\""
                    } else {
                        ""
                    };
                    out.push_str(&format!("<mRest xml:id=\"{id}\"{visible}/>"));
                    continue;
                }
                append_mei_note(
                    out,
                    note,
                    &id,
                    written
                        .get(&(voice_index, note_index))
                        .map_or(&[][..], Vec::as_slice),
                    staff.tablature.as_ref().map(|tab| {
                        if tab.tuning_midi.is_empty() {
                            tab.lines
                        } else {
                            tab.tuning_midi.len() as u8
                        }
                    }),
                )?;
                let mut closings = tuplets
                    .iter()
                    .filter(|group| group.1 == note_index)
                    .map(|group| (group.0, true))
                    .chain(
                        beams
                            .iter()
                            .filter(|group| group.1 == note_index)
                            .map(|group| (group.0, false)),
                    )
                    .collect::<Vec<_>>();
                closings.sort_by_key(|(start, is_tuplet)| (std::cmp::Reverse(*start), *is_tuplet));
                for (_, is_tuplet) in closings {
                    out.push_str(if is_tuplet { "</tuplet>" } else { "</beam>" });
                }
            }
            out.push_str("</layer>");
        }
        for voice_index in cross_layers {
            out.push_str(&format!("<layer n=\"{}\"/>", voice_index + 1));
        }
        if let Some(count) = measure.multi_rest_count {
            let rest = if count == 1 {
                "<mRest/>".to_string()
            } else {
                format!("<multiRest num=\"{count}\"/>")
            };
            // MEI keeps measure rests inside a layer; a measure that also has notes keeps the
            // historical staff-level placement.
            if measure.voices.iter().all(|voice| voice.is_empty()) {
                out.push_str(&format!("<layer n=\"1\">{rest}</layer>"));
            } else {
                out.push_str(&rest);
            }
        }
        out.push_str("</staff>");
    }
    Ok(())
}

/// A layer `<clef>` read after notes is a mid-bar change at that point; one after the bar's
/// last note begins the next bar. Changes are kept in time order.
pub(super) fn settle_mei_mid_clefs(staff: &mut Staff) {
    for index in 0..staff.measures.len() {
        if staff.measures[index].mid_clefs.is_empty() {
            continue;
        }
        let bar_beats = staff.measures[index]
            .voices
            .iter()
            .map(|voice| {
                voice
                    .iter()
                    .filter(|note| !note.is_grace)
                    .map(Note::beats)
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        let changes = std::mem::take(&mut staff.measures[index].mid_clefs);
        let (mut inside, after): (Vec<_>, Vec<_>) = changes.into_iter().partition(|change| {
            change
                .offset
                .beats()
                .is_some_and(|offset| offset < bar_beats - 1e-9)
        });
        inside.sort_by(|a, b| {
            let beats = |change: &acorde_core::MidMeasureClef| change.offset.beats().unwrap_or(0.0);
            beats(a).total_cmp(&beats(b))
        });
        staff.measures[index].mid_clefs = inside;
        if let Some(last) = after.into_iter().last()
            && let Some(next) = staff.measures.get_mut(index + 1)
            && next.clef.is_none()
        {
            next.clef = Some(last.clef);
        }
    }
}

/// Voltas of a staff as (first bar, last bar, number), non-overlapping and in order.
pub(super) fn mei_volta_spans(staff: &Staff) -> Vec<(usize, usize, u8)> {
    let mut spans = Vec::new();
    let mut open: Option<(usize, u8)> = None;
    for (index, measure) in staff.measures.iter().enumerate() {
        let Some(volta) = &measure.volta else {
            continue;
        };
        match volta.kind.as_str() {
            "begin" => {
                if let Some((start, number)) = open.take() {
                    spans.push((start, index.saturating_sub(1).max(start), number));
                }
                open = Some((index, volta.number));
            }
            "begin_end" => {
                if let Some((start, number)) = open.take() {
                    spans.push((start, index.saturating_sub(1).max(start), number));
                }
                spans.push((index, index, volta.number));
            }
            "end" => {
                let (start, number) = open.take().unwrap_or((index, volta.number));
                spans.push((start, index, number));
            }
            _ => {}
        }
    }
    if let Some((start, number)) = open {
        spans.push((start, staff.measures.len().saturating_sub(1), number));
    }
    spans
}

/// Serialize the score subset understood by [`parse_mei`].
pub fn serialize_mei(score: &Score) -> Result<String, Error> {
    // Export reads span endpoints from note flags; include spans held only as typed spanners.
    let mut materialized = score.with_legacy_spanner_flags();
    let irregular = mei_irregular_lengths(&materialized);
    if !irregular.is_empty() {
        mei_fill_irregular_measures(materialized.to_mut(), &irregular);
    }
    let score: &Score = &materialized;
    if score.parts.is_empty() || score.parts.iter().all(|part| part.staves.is_empty()) {
        return Err(Error::Empty);
    }
    let multi_part = score.parts.len() > 1;
    let flattened;
    let original = score;
    let score = if multi_part {
        flattened = mei_flatten_parts(score);
        &flattened
    } else {
        score
    };
    let mut out = String::from(
        "<mei xmlns=\"http://www.music-encoding.org/ns/mei\" meiversion=\"5.1\"><meiHead>",
    );
    out.push_str("<fileDesc><titleStmt><title>");
    out.push_str(&escape(&score.metadata.title));
    let staves = &score.parts[0].staves;
    let time = &score.settings.time_signature;
    let mut running_time = time.clone();
    let labels = mei_measure_labels(staves);
    let mut staff_fifths = vec![score.settings.key_signature.fifths; staves.len()];
    let mut staff_keys = vec![score.settings.key_signature.clone(); staves.len()];
    let mut staff_times = vec![score.settings.time_signature.clone(); staves.len()];
    out.push_str("</title></titleStmt></fileDesc></meiHead><music><body><mdiv><score>");
    append_mei_chord_definitions(&mut out, &score.chord_definitions);
    out.push_str(&format!(
        "<scoreDef meter.count=\"{}\" meter.unit=\"{}\"{}{}><staffGrp>",
        time.numerator,
        time.denominator,
        mei_meter_symbol(staves.first().and_then(|staff| staff.measures.first())),
        mei_key_attrs(&score.settings.key_signature)
    ));
    // A named single part is written like one part of a multi-part score so its name survives
    // as a <label>; the importer's placeholder name "MEI" is not worth writing back.
    let named_single_part = {
        let name = score.parts[0].name.trim();
        !name.is_empty() && name != "MEI"
    };
    if multi_part || named_single_part {
        append_mei_part_staff_defs(&mut out, original);
    } else {
        append_mei_staff_defs_at(
            &mut out,
            staves,
            &score.parts[0].staff_groups,
            0,
            None,
            &mei_instr_def(&score.parts[0]),
        );
    }
    out.push_str("</staffGrp></scoreDef><section>");
    let measure_count = staves
        .iter()
        .map(|staff| staff.measures.len())
        .max()
        .unwrap_or(0);
    // Voltas on the first staff become `<ending>` elements around their bars.
    let volta_spans = staves.first().map(mei_volta_spans).unwrap_or_default();
    for measure_index in 0..measure_count {
        if let Some(changed) = staves
            .iter()
            .find_map(|staff| staff.measures.get(measure_index))
            .and_then(|measure| measure.time_sig.clone())
        {
            running_time = changed;
        }
        for (staff_index, staff) in staves.iter().enumerate() {
            if let Some(key) = staff
                .measures
                .get(measure_index)
                .and_then(|measure| measure.key_sig.as_ref())
            {
                staff_fifths[staff_index] = key.fifths;
                staff_keys[staff_index] = key.clone();
            }
            if let Some(time) = staff
                .measures
                .get(measure_index)
                .and_then(|measure| measure.time_sig.as_ref())
            {
                staff_times[staff_index] = time.clone();
            }
        }
        let number = staves
            .iter()
            .find_map(|staff| staff.measures.get(measure_index))
            .map_or((measure_index + 1) as u32, |measure| measure.number);
        write_score_def_change(&mut out, staves, measure_index, &staff_keys, &staff_times);
        open_ending(&mut out, staves, &volta_spans, measure_index);
        out.push_str(&format!("<measure n=\"{number}\""));
        if irregular.contains_key(&measure_index) {
            out.push_str(" metcon=\"false\"");
        }
        if let Some(first) = staves
            .iter()
            .find_map(|staff| staff.measures.get(measure_index))
        {
            // Barlines are measure attributes in MEI (`<barLine>` inside <staff> is not valid).
            for (name, barline) in [
                ("left", &first.barline_left),
                ("right", &first.barline_right),
            ] {
                if !matches!(barline, Barline::Normal) {
                    out.push_str(&format!(" {name}=\"{}\"", mei_barline(barline.clone())));
                }
            }
        }
        out.push('>');
        write_tempos(&mut out, staves, measure_index, &running_time);
        write_harmony_and_figures(&mut out, staves, measure_index);
        for (staff_index, staff) in staves.iter().enumerate() {
            let Some(measure) = staff.measures.get(measure_index) else {
                continue;
            };
            for (voice_index, voice) in measure.voices.iter().enumerate() {
                for (note_index, note) in voice.iter().enumerate() {
                    let Some(chord) = &note.chord_symbol else {
                        continue;
                    };
                    let id =
                        mei_note_id(&labels[measure_index], staff_index, voice_index, note_index);
                    out.push_str(&format!("<harm startid=\"#{id}\""));
                    if let Some(placement) = &chord.placement {
                        out.push_str(&format!(" place=\"{}\"", escape(placement)));
                    }
                    if chord.extender {
                        out.push_str(" extender=\"true\"");
                    }
                    if let Some(degree) = &chord.harmonic_degree {
                        out.push_str(&format!(" deg=\"{}\"", escape(degree)));
                    }
                    if let Some(function) = &chord.harmony_function {
                        out.push_str(&format!(" func=\"{}\"", escape(function)));
                    }
                    if let Some(harmony_type) = &chord.harmony_type {
                        out.push_str(&format!(" type=\"{}\"", escape(harmony_type)));
                    }
                    if let Some(chord_ref) = &chord.chord_ref {
                        out.push_str(&format!(" chordref=\"{}\"", escape(chord_ref)));
                    }
                    if let Some(end) = &chord.range_end
                        && staves
                            .get(end.staff)
                            .and_then(|staff| staff.measures.get(end.measure))
                            .is_some()
                    {
                        let end_id =
                            mei_note_id(&labels[end.measure], end.staff, end.voice, end.note);
                        out.push_str(&format!(" endid=\"#{end_id}\""));
                    }
                    out.push_str(&format!(">{}</harm>", escape(&chord.display_text())));
                }
            }
        }
        if let Some(measure) = staves
            .iter()
            .find_map(|staff| staff.measures.get(measure_index))
        {
            if let Some(rehearsal) = measure.rehearsal.as_deref() {
                out.push_str("<reh>");
                out.push_str(&escape(rehearsal));
                out.push_str("</reh>");
            }
            // A styled text with the same words carries them, run by run.
            if let Some(expression) = measure.expression_text.as_deref()
                && !measure.texts.iter().any(|text| {
                    text.style == TextStyle::Expression
                        && text.metronome.is_none()
                        && text.text == expression
                })
            {
                out.push_str("<dir>");
                out.push_str(&escape(expression));
                out.push_str("</dir>");
            }
            if let Some(navigation) = measure.navigation.as_deref() {
                match measure.navigation_position_beats {
                    Some(at) => out.push_str(&format!(
                        "<dir staff=\"1\" tstamp=\"{}\">",
                        mei_tstamp(Some(at), running_time.denominator)
                    )),
                    None => out.push_str("<dir>"),
                }
                out.push_str(&escape(navigation_text(navigation)));
                out.push_str("</dir>");
            }
        }
        append_mei_measure_staves(
            &mut out,
            staves,
            measure_index,
            &labels[measure_index],
            &running_time,
            &staff_fifths,
        )?;
        append_mei_control_events(
            &mut out,
            staves,
            measure_index,
            &labels,
            running_time.denominator,
        );
        out.push_str("</measure>");
        if let Some(first) = staves
            .iter()
            .find_map(|staff| staff.measures.get(measure_index))
        {
            if first.page_break {
                out.push_str("<pb/>");
            } else if first.system_break {
                out.push_str("<sb/>");
            }
        }
        if volta_spans.iter().any(|(_, end, _)| *end == measure_index) {
            out.push_str("</ending>");
        }
    }
    out.push_str("</section></score></mdiv></body></music></mei>");
    Ok(out)
}

/// The MEI `@tstamp` (beats of the meter, from 1) of a position in quarter-note beats.
fn mei_tstamp(position_beats: Option<f64>, meter_unit: u8) -> String {
    let beats = position_beats.filter(|at| at.is_finite()).unwrap_or(0.0);
    let tstamp = 1.0 + beats.max(0.0) * f64::from(meter_unit) / 4.0;
    let text = format!("{tstamp:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn mei_key_attrs(key: &KeySignature) -> String {
    let mode = if key.mode.is_empty() || key.mode == "major" {
        String::new()
    } else {
        format!(" key.mode=\"{}\"", escape(&key.mode))
    };
    format!(" keysig=\"{}\"{mode}", mei_key_signature(key))
}

fn mei_meter_symbol(measure: Option<&acorde_core::Measure>) -> &'static str {
    match measure.and_then(|measure| measure.time_symbol) {
        Some(acorde_core::TimeSymbol::Common) => " meter.sym=\"common\"",
        Some(acorde_core::TimeSymbol::Cut) => " meter.sym=\"cut\"",
        _ => "",
    }
}

/// `@mm` and, for a printed metronome equation, its note value; `type="metronome"` marks the
/// latter so that a bare playback tempo stays one.
fn mei_tempo_attrs(mark: Option<&acorde_core::MetronomeMark>, qpm: f64) -> String {
    let unit = mark.filter(|mark| mark.per_minute > 0).and_then(|mark| {
        match mark.beat_unit {
            acorde_core::Duration::Whole => Some(1),
            acorde_core::Duration::Half => Some(2),
            acorde_core::Duration::Quarter => Some(4),
            acorde_core::Duration::Eighth => Some(8),
            acorde_core::Duration::Sixteenth => Some(16),
            _ => None,
        }
        .map(|unit| (unit, mark))
    });
    match unit {
        Some((unit, mark)) => {
            let dots = if mark.beat_unit_dots > 0 {
                format!(" mm.dots=\"{}\"", mark.beat_unit_dots)
            } else {
                String::new()
            };
            format!(
                " mm=\"{}\" mm.unit=\"{unit}\"{dots} type=\"metronome\"",
                mark.per_minute
            )
        }
        None => format!(" mm=\"{}\" mm.unit=\"4\"", qpm.round()),
    }
}

/// A `<scoreDef>` before a bar that changes key or meter.
fn write_score_def_change(
    out: &mut String,
    staves: &[Staff],
    measure_index: usize,
    staff_keys: &[KeySignature],
    staff_times: &[TimeSignature],
) {
    // Key changes are score-wide unless the staves changing key disagree (a part with a
    // different signature): then every staff gets its own `<staffDef keysig>`.
    let key_changes: Vec<&KeySignature> = staves
        .iter()
        .filter_map(|staff| staff.measures.get(measure_index)?.key_sig.as_ref())
        .collect();
    let per_staff_keys = key_changes.windows(2).any(|pair| pair[0] != pair[1]);
    // Likewise meters: a part in another meter gets its own `<staffDef meter.count>`.
    let time_changes: Vec<&TimeSignature> = staves
        .iter()
        .filter_map(|staff| staff.measures.get(measure_index)?.time_sig.as_ref())
        .collect();
    let per_staff_times = time_changes.windows(2).any(|pair| pair[0] != pair[1])
        || (!time_changes.is_empty() && staff_times.windows(2).any(|pair| pair[0] != pair[1]));
    if let Some(first) = staves
        .iter()
        .find_map(|staff| staff.measures.get(measure_index))
        && (first.time_sig.is_some() || !key_changes.is_empty() || !time_changes.is_empty())
    {
        out.push_str("<scoreDef");
        if let Some(time) = first.time_sig.as_ref().filter(|_| !per_staff_times) {
            out.push_str(&format!(
                " meter.count=\"{}\" meter.unit=\"{}\"",
                time.numerator, time.denominator
            ));
            out.push_str(mei_meter_symbol(Some(first)));
        }
        if per_staff_keys || per_staff_times {
            if !per_staff_keys && let Some(key) = key_changes.first() {
                out.push_str(&mei_key_attrs(key));
            }
            out.push_str("><staffGrp>");
            for (staff_index, (key, time)) in staff_keys.iter().zip(staff_times).enumerate() {
                out.push_str(&format!("<staffDef n=\"{}\"", staff_index + 1));
                if per_staff_keys {
                    out.push_str(&mei_key_attrs(key));
                }
                if per_staff_times {
                    out.push_str(&format!(
                        " meter.count=\"{}\" meter.unit=\"{}\"",
                        time.numerator, time.denominator
                    ));
                }
                out.push_str("/>");
            }
            out.push_str("</staffGrp></scoreDef>");
        } else {
            if let Some(key) = key_changes.first() {
                out.push_str(&mei_key_attrs(key));
            }
            out.push_str("/>");
        }
    }
}

/// The `<ending>` element of a volta starting at this bar.
fn open_ending(
    out: &mut String,
    staves: &[Staff],
    volta_spans: &[(usize, usize, u8)],
    measure_index: usize,
) {
    if let Some(&(start, _, ending)) = volta_spans
        .iter()
        .find(|(start, _, _)| *start == measure_index)
    {
        // Several passes: `@n="1-2"` (a token) and `@label="1., 2."`.
        let passes = staves
            .first()
            .and_then(|staff| staff.measures.get(start))
            .and_then(|measure| measure.volta.as_ref())
            .map_or_else(|| vec![ending], acorde_core::VoltaBracket::passes);
        let consecutive = passes.windows(2).all(|pair| pair[1] == pair[0] + 1);
        let n = match passes.as_slice() {
            [first, .., last] if consecutive => format!("{first}-{last}"),
            _ => ending.to_string(),
        };
        let label = passes
            .iter()
            .map(|pass| format!("{pass}."))
            .collect::<Vec<_>>()
            .join(", ");
        let discontinue = volta_spans
            .iter()
            .find(|(first, _, _)| *first == start)
            .and_then(|(_, last, _)| staves.first()?.measures.get(*last))
            .is_some_and(|measure| measure.volta_discontinue);
        let lend = if discontinue { " lendsym=\"none\"" } else { "" };
        out.push_str(&format!("<ending n=\"{n}\" label=\"{label}\"{lend}>"));
    }
}

/// The bar's tempo marks and their metronome equations.
fn write_tempos(
    out: &mut String,
    staves: &[Staff],
    measure_index: usize,
    running_time: &TimeSignature,
) {
    let bpm = staves
        .iter()
        .find_map(|staff| staff.measures.get(measure_index).and_then(|m| m.tempo));
    let tempo_text = staves.iter().find_map(|staff| {
        staff
            .measures
            .get(measure_index)
            .and_then(|m| m.tempo_text.as_deref())
    });
    let mark = staves.iter().find_map(|staff| {
        staff
            .measures
            .get(measure_index)
            .and_then(|m| m.metronome_mark.as_ref())
            .filter(|mark| mark.position_beats.is_none())
    });
    // Later tempos inside the bar, each with the metronome equation it prints.
    if let Some(measure) = staves
        .first()
        .and_then(|staff| staff.measures.get(measure_index))
    {
        for change in &measure.tempo_changes {
            if change.position_beats <= 1e-9 {
                continue;
            }
            let later = measure
                .metronome_mark
                .iter()
                .chain(measure.texts.iter().filter_map(|t| t.metronome.as_ref()))
                .find(|mark| {
                    mark.position_beats
                        .is_some_and(|at| (at - change.position_beats).abs() < 1e-6)
                });
            out.push_str(&format!(
                "<tempo staff=\"1\" tstamp=\"{}\"{}/>",
                mei_tstamp(Some(change.position_beats), running_time.denominator),
                mei_tempo_attrs(later, change.bpm)
            ));
        }
    }
    // A tempo mark on the first staff at the bar's start: its words and metronome value.
    match (bpm, tempo_text) {
        (Some(bpm), Some(text)) => out.push_str(&format!(
            "<tempo staff=\"1\" tstamp=\"1\"{}>{}</tempo>",
            mei_tempo_attrs(mark, f64::from(bpm)),
            escape(text)
        )),
        (Some(bpm), None) => match mark {
            Some(mark) => out.push_str(&format!(
                "<tempo{}/>",
                mei_tempo_attrs(Some(mark), f64::from(bpm))
            )),
            None => out.push_str(&format!("<tempo mm=\"{bpm}\"/>")),
        },
        (None, Some(text)) => out.push_str(&format!(
            "<tempo staff=\"1\" tstamp=\"1\">{}</tempo>",
            escape(text)
        )),
        (None, None) => {}
    }
}

fn write_harmony_and_figures(out: &mut String, staves: &[Staff], measure_index: usize) {
    for text in staves
        .iter()
        .find_map(|staff| staff.measures.get(measure_index))
        .into_iter()
        .flat_map(|measure| measure.texts.iter())
        .filter(|text| text.style == TextStyle::ChordSymbol)
    {
        out.push_str("<harm>");
        out.push_str(&escape(&text.text));
        out.push_str("</harm>");
    }
    if let Some(measure) = staves
        .iter()
        .find_map(|staff| staff.measures.get(measure_index))
    {
        if !measure.figured_bass.is_empty() {
            out.push_str("<fb>");
            for figure in &measure.figured_bass {
                if figure.extender {
                    out.push_str("<f extender=\"true\">");
                } else {
                    out.push_str("<f>");
                }
                if let Some(prefix) = &figure.prefix {
                    out.push_str(&escape(prefix));
                }
                if let Some(alter) = &figure.alter {
                    out.push_str(&escape(match alter.as_str() {
                        "1" => "#",
                        "-1" => "b",
                        "0" => "♮",
                        _ => alter.as_str(),
                    }));
                }
                out.push_str(&escape(&figure.number));
                if let Some(suffix) = &figure.suffix {
                    out.push_str(&escape(suffix));
                }
                out.push_str("</f>");
            }
            out.push_str("</fb>");
        } else {
            for text in measure
                .texts
                .iter()
                .filter(|text| text.style == TextStyle::FiguredBass)
            {
                out.push_str("<fb><f>");
                out.push_str(&escape(&text.text));
                out.push_str("</f></fb>");
            }
        }
    }
}
