//! One `<Chord>` or `<Rest>`.
use super::*;

pub(super) fn write_note(
    xml: &mut String,
    note: &Note,
    melisma: Option<acorde_core::MeasureLength>,
    marks: Option<&SpanMarks>,
    (staff_in_part, middle_step): (usize, i16),
    (transpose, part): (i8, &acorde_core::Part),
    tie_context: (
        (usize, usize, usize, f64),
        &std::collections::HashMap<TieNoteKey, TieLocations>,
    ),
) -> Result<(), Error> {
    let (note_position, tie_locations) = tie_context;
    // A fermata is its own element before the chord or rest it sits over.
    if note
        .articulations
        .iter()
        .any(|articulation| matches!(articulation, Articulation::Fermata))
    {
        xml.push_str(if note.fermata_inverted {
            "<Fermata><subtype>fermataBelow</subtype></Fermata>"
        } else {
            "<Fermata><subtype>fermataAbove</subtype></Fermata>"
        });
    }
    let visible = if note.hidden {
        "<visible>0</visible>"
    } else {
        ""
    };
    if let Some(dynamic) = &note.dynamic {
        write!(
            xml,
            "<Dynamic>{}<subtype>{}</subtype><velocity>{}</velocity></Dynamic>",
            offset_element(note.dynamic_offset),
            dynamic.to_musicxml_str(),
            dynamic.to_velocity()
        )
        .map_err(fmt_error)?;
    }
    if note.is_rest {
        write!(
            xml,
            "<Rest>{visible}{}<durationType>{}</durationType>{}</Rest>",
            rest_offset(note, middle_step),
            duration_name(&note.duration),
            dots(note.dot_count)
        )
        .map_err(fmt_error)?;
        return Ok(());
    }
    if note.pitches.is_empty() {
        return Ok(());
    }
    if let Some(chord) = &note.chord_symbol {
        // MuseScore stores the root (and bass) as a tonal pitch class and the rest as a name.
        let text = chord.display_text();
        let name = text
            .strip_prefix(chord.root.as_str())
            .unwrap_or(&text)
            .split('/')
            .next()
            .unwrap_or_default();
        match spelled_tpc(&chord.root) {
            Some(root) => {
                write!(
                    xml,
                    "<Harmony><harmonyInfo><name>{}</name><root>{root}</root>",
                    escape(name)
                )
                .map_err(fmt_error)?;
                if let Some(bass) = chord.bass.as_deref().and_then(spelled_tpc) {
                    write!(xml, "<bass>{bass}</bass>").map_err(fmt_error)?;
                }
                xml.push_str("</harmonyInfo></Harmony>");
            }
            None => write!(
                xml,
                "<Harmony><harmonyInfo><name>{}</name></harmonyInfo></Harmony>",
                escape(&text)
            )
            .map_err(fmt_error)?,
        }
    }
    write!(
        xml,
        "<Chord><durationType>{}</durationType>{}",
        duration_name(&note.duration),
        dots(note.dot_count)
    )
    .map_err(fmt_error)?;
    // A cross-staff chord moves by a signed staff count within its part.
    if let Some(cross) = &note.cross_staff
        && cross.target_voice.is_none()
        && cross.target_staff != staff_in_part
    {
        let target = i64::try_from(cross.target_staff).unwrap_or(i64::MAX);
        let current = i64::try_from(staff_in_part).unwrap_or(0);
        write!(xml, "<staffMove>{}</staffMove>", target - current).map_err(fmt_error)?;
    }
    if note.is_grace {
        // A slashed grace note is an acciaccatura, an unslashed one an appoggiatura.
        xml.push_str(if note.grace_slash {
            "<acciaccatura/>"
        } else {
            "<appoggiatura/>"
        });
    }
    if let Some(stem_up) = note.stem_up {
        write!(
            xml,
            "<stemDirection>{}</stemDirection>",
            if stem_up { "up" } else { "down" }
        )
        .map_err(fmt_error)?;
    }
    if note.explicit_unbeamed && note.beam == BeamState::None {
        xml.push_str("<BeamMode>no</BeamMode>");
    } else if let Some(mode) = beam_mode(note.beam) {
        write!(xml, "<BeamMode>{mode}</BeamMode>").map_err(fmt_error)?;
    }
    xml.push_str(marks.map_or("", |marks| marks.inside.as_str()));
    if let Some(arpeggiate) = note.arpeggiate {
        write!(
            xml,
            "<Arpeggio><subtype>{}</subtype></Arpeggio>",
            if arpeggiate { "Up" } else { "Down" }
        )
        .map_err(fmt_error)?;
    }
    for (pitch_index, pitch) in note.pitches.iter().enumerate() {
        if let Some(key) = part.percussion_key(note, pitch_index) {
            write!(
                xml,
                "<Note><pitch>{key}</pitch><tpc>{}</tpc>",
                pitch_tpc(&Pitch::from_midi(key, false))
            )
            .map_err(fmt_error)?;
        } else if transpose == 0 {
            write!(
                xml,
                "<Note><pitch>{}</pitch><tpc>{}</tpc>",
                pitch.to_midi().clamp(0, 127),
                pitch_tpc(pitch)
            )
            .map_err(fmt_error)?;
        } else {
            // MuseScore stores concert pitch, with the written spelling in `tpc2`.
            let concert = transpose_pitch(pitch, transpose);
            write!(
                xml,
                "<Note><pitch>{}</pitch><tpc>{}</tpc><tpc2>{}</tpc2>",
                concert.to_midi().clamp(0, 127),
                pitch_tpc(&concert),
                pitch_tpc(pitch)
            )
            .map_err(fmt_error)?;
        }
        if note.note_head != NoteHead::Normal {
            write!(xml, "<head>{}</head>", note_head_name(&note.note_head)).map_err(fmt_error)?;
        }
        if note.is_parenthesized(pitch_index) {
            xml.push_str("<ghost>1</ghost>");
        }
        let display = note.accidental_display(pitch_index);
        if let Some(subtype) = microtone_subtype(pitch.microtone_cents) {
            write!(xml, "<Accidental>").map_err(fmt_error)?;
            write_accidental_role(xml, display)?;
            write!(xml, "<subtype>{subtype}</subtype></Accidental>").map_err(fmt_error)?;
        } else if display != AccidentalDisplay::Auto {
            // A requested accidental: placed by the user, in brackets when parenthesized.
            write!(xml, "<Accidental>").map_err(fmt_error)?;
            write_accidental_role(xml, display)?;
            write!(
                xml,
                "<subtype>{}</subtype></Accidental>",
                match pitch.alter {
                    ..=-2 => "accidentalDoubleFlat",
                    -1 => "accidentalFlat",
                    0 => "accidentalNatural",
                    1 => "accidentalSharp",
                    _ => "accidentalDoubleSharp",
                }
            )
            .map_err(fmt_error)?;
        }
        if let Some(position) = note
            .tab_positions
            .get(pitch_index)
            .or(note.tab_position.as_ref())
        {
            write!(
                xml,
                "<string>{}</string><fret>{}</fret>",
                position.string, position.fret
            )
            .map_err(fmt_error)?;
        }
        // Each note's own fingering; a single note (or a chord without per-note fingerings)
        // carries the note's list on its first note.
        let own: Vec<u8> = if note.pitches.len() > 1 && !note.pitch_fingerings.is_empty() {
            note.pitch_fingering(pitch_index).into_iter().collect()
        } else if pitch_index == 0 {
            if note.fingerings.is_empty() {
                note.fingering.into_iter().collect()
            } else {
                note.fingerings.clone()
            }
        } else {
            Vec::new()
        };
        // The offsets run parallel to `fingerings`; find each figure's place in it.
        let first = if note.pitches.len() > 1 && !note.pitch_fingerings.is_empty() {
            note.pitch_fingerings
                .iter()
                .take(pitch_index)
                .filter(|fingering| fingering.is_some())
                .count()
        } else {
            0
        };
        for (index, fingering) in own.into_iter().enumerate() {
            let offset = note.fingering_offsets.get(first + index).copied().flatten();
            write!(
                xml,
                "<Fingering>{}<text>{fingering}</text></Fingering>",
                offset_element(offset)
            )
            .map_err(fmt_error)?;
        }
        // A string number stands on the chord member without a fingering of its own.
        if let Some(string) = note.string_number
            && note.tab_position.is_none()
            && note.tab_positions.is_empty()
            && pitch_index
                == note
                    .pitch_fingerings
                    .iter()
                    .position(Option::is_none)
                    .unwrap_or(0)
        {
            write!(
                xml,
                "<Fingering><style>string_number</style><text>{string}</text></Fingering>"
            )
            .map_err(fmt_error)?;
        }
        match note.guitar_technique {
            Some(acorde_core::GuitarTechnique::Bend) => xml.push_str("<Bend/>"),
            Some(acorde_core::GuitarTechnique::Slide) => xml.push_str("<Slide/>"),
            Some(acorde_core::GuitarTechnique::HammerOn) => xml.push_str("<HammerOn/>"),
            Some(acorde_core::GuitarTechnique::PullOff) => xml.push_str("<PullOff/>"),
            None => {}
            Some(_) => {}
        }
        let (tie_start, tie_end) = (
            note.pitch_tie_start(pitch_index),
            note.pitch_tie_end(pitch_index),
        );
        if pitch_index == 0 {
            xml.push_str(marks.map_or("", |marks| marks.note.as_str()));
        }
        if note.pitch_incoming_partial_ties.get(pitch_index) == Some(&true) {
            xml.push_str("<PartialTie><partialSpannerDirection>incoming</partialSpannerDirection></PartialTie>");
        }
        let (measure, voice, index, beats) = note_position;
        let locations = tie_locations.get(&(measure, voice, index, pitch_index));
        if tie_end {
            xml.push_str("<Spanner type=\"Tie\">");
            if let Some(location) = note
                .pitch_tie_sources
                .get(pitch_index)
                .and_then(Option::as_ref)
            {
                xml.push_str("<prev><location>");
                for (name, value) in [
                    ("staves", &location.invalid_staves),
                    ("voices", &location.invalid_voices),
                    ("measures", &location.invalid_measures),
                ] {
                    if let Some(value) = value {
                        write!(xml, "<{name}>{}</{name}>", escape(value)).map_err(fmt_error)?;
                    }
                }
                if location.staves != 0 {
                    write!(xml, "<staves>{}</staves>", location.staves).map_err(fmt_error)?;
                }
                if location.voices != 0 {
                    write!(xml, "<voices>{}</voices>", location.voices).map_err(fmt_error)?;
                }
                if location.measures != 0 {
                    write!(xml, "<measures>{}</measures>", location.measures).map_err(fmt_error)?;
                }
                if let Some(fractions) = &location.fractions {
                    write!(xml, "<fractions>{}</fractions>", escape(fractions))
                        .map_err(fmt_error)?;
                }
                xml.push_str("</location></prev>");
            } else if let Some(previous) = locations.and_then(|tie| tie.previous) {
                write!(
                    xml,
                    "<prev>{}</prev>",
                    mscx_location((measure, beats), previous)
                )
                .map_err(fmt_error)?;
            } else {
                xml.push_str("<prev/>");
            }
            xml.push_str("</Spanner>");
        }
        if tie_start {
            xml.push_str("<Spanner type=\"Tie\">");
            if let Some(next) = locations.and_then(|tie| tie.next) {
                write!(
                    xml,
                    "<Tie/><next>{}</next>",
                    mscx_location((measure, beats), next)
                )
                .map_err(fmt_error)?;
            } else {
                xml.push_str("<next/>");
            }
            xml.push_str("</Spanner>");
        }
        xml.push_str(visible);
        xml.push_str("</Note>");
    }
    // MuseScore hides a chord by hiding each of its notes and its stem.
    if note.hidden {
        xml.push_str("<Stem><visible>0</visible></Stem>");
    }
    let detached_legato = note.detached_legato
        && note.articulations.contains(&Articulation::Staccato)
        && note.articulations.contains(&Articulation::Tenuto);
    if detached_legato {
        xml.push_str("<Articulation><subtype>articTenutoStaccatoAbove</subtype></Articulation>");
    }
    for articulation in &note.articulations {
        match articulation {
            Articulation::Staccato | Articulation::Tenuto if detached_legato => {}
            Articulation::Marcato if note.marcato_down => {
                xml.push_str("<Articulation><subtype>articMarcatoBelow</subtype></Articulation>");
            }
            Articulation::Tremolo(level) => {
                write!(
                    xml,
                    "<Tremolo><subtype>{}{}</subtype></Tremolo>",
                    if note.tremolo_pair.is_some() {
                        "c"
                    } else {
                        "r"
                    },
                    1u32 << (level.min(&8) + 2)
                )
                .map_err(fmt_error)?;
            }
            // A trill line draws its own "tr".
            Articulation::Trill if marks.is_some_and(|marks| marks.trill_line) => {}
            articulation => {
                if let Some(subtype) = articulation_subtype(articulation) {
                    write!(
                        xml,
                        "<Articulation><subtype>{subtype}</subtype></Articulation>"
                    )
                    .map_err(fmt_error)?;
                }
            }
        }
    }
    if let Some(lyric) = &note.lyric {
        let ticks = melisma.map_or_else(String::new, |length| {
            format!(
                "<ticks_f>{}/{}</ticks_f>",
                length.numerator, length.denominator
            )
        });
        write!(
            xml,
            "<Lyrics><syllabic>{}</syllabic>{ticks}<text>{}</text></Lyrics>",
            escape(&lyric.syllabic),
            escape(&lyric.text)
        )
        .map_err(fmt_error)?;
    }
    for entry in &note.additional_lyrics {
        // MuseScore numbers verses from zero in `<no>`.
        write!(
            xml,
            "<Lyrics><no>{}</no><syllabic>{}</syllabic><text>{}</text></Lyrics>",
            entry.verse - 1,
            escape(&entry.lyric.syllabic),
            escape(&entry.lyric.text)
        )
        .map_err(fmt_error)?;
    }
    for articulation in &note.articulations {
        let subtype = match articulation {
            Articulation::Falloff => 1,
            Articulation::Doit => 2,
            Articulation::Plop => 3,
            Articulation::Scoop => 4,
            _ => continue,
        };
        write!(xml, "<ChordLine><subtype>{subtype}</subtype></ChordLine>").map_err(fmt_error)?;
    }
    xml.push_str("</Chord>");
    // Breath marks and caesuras follow the chord they come after.
    for articulation in &note.articulations {
        let symbol = match articulation {
            Articulation::BreathMark => "breathMarkComma",
            Articulation::Caesura => "caesura",
            _ => continue,
        };
        write!(xml, "<Breath><symbol>{symbol}</symbol></Breath>").map_err(fmt_error)?;
    }
    Ok(())
}
