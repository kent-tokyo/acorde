use super::*;

/// Write, as `<attributes>` before the next note, each mid-bar clef change of a staff that
/// starts at or before `tick` (the next note's start). A change inside a note is written at
/// the next note boundary.
pub(super) fn push_due_mid_clefs<'a>(
    xml: &mut String,
    clefs: &mut std::iter::Peekable<impl Iterator<Item = &'a acorde_core::MidMeasureClef>>,
    tick: u32,
    staff_number: usize,
) {
    while let Some(change) = clefs.next_if(|change| {
        change
            .offset
            .beats()
            .is_some_and(|beats| (beats * f64::from(divisions())).round() <= f64::from(tick))
    }) {
        xml.push_str("      <attributes>\n");
        xml.push_str(&musicxml_clef(Some(staff_number), &change.clef, None));
        xml.push_str("      </attributes>\n");
    }
}

/// The bar's written keys, while they still end at its key signature; an edit that changes
/// the key leaves them behind.
pub(super) fn written_mid_keys(measure: &acorde_core::Measure) -> &[acorde_core::MidMeasureKey] {
    match (measure.mid_keys.last(), measure.key_sig.as_ref()) {
        (Some(last), Some(key)) if last.key == *key => &measure.mid_keys,
        _ => &[],
    }
}

/// Write each pending key that starts at or before `tick` as `<attributes>`.
pub(super) fn push_due_mid_keys<'a>(
    xml: &mut String,
    keys: &mut std::iter::Peekable<impl Iterator<Item = &'a acorde_core::MidMeasureKey>>,
    tick: u32,
) {
    while let Some(change) = keys.next_if(|change| mid_key_tick(change) <= tick) {
        xml.push_str("      <attributes>\n");
        push_key(xml, &change.key, &change.steps, None);
        xml.push_str("      </attributes>\n");
    }
}

pub(super) fn mid_key_tick(change: &acorde_core::MidMeasureKey) -> u32 {
    (change.position_beats.max(0.0) * f64::from(divisions())).round() as u32
}

/// Remove from `pending` the mid-bar clefs this voice can carry — those falling exactly on one of
/// its note onsets — so each is written once, in the first voice reaching it.
pub(super) fn take_hostable_mid_clefs<'a>(
    pending: &mut Vec<&'a acorde_core::MidMeasureClef>,
    voice: &[Note],
    measure_ticks: u32,
) -> Vec<&'a acorde_core::MidMeasureClef> {
    let onsets: Vec<u32> = voice
        .iter()
        .scan(0u32, |ticks, note| {
            let onset = *ticks;
            *ticks = ticks
                .saturating_add(serialized_note_timing(note, measure_ticks, voice.len() == 1).0);
            Some(onset)
        })
        .collect();
    let (hosted, rest): (Vec<_>, Vec<_>) = pending
        .drain(..)
        .partition(|change| mid_clef_tick(change).is_some_and(|tick| onsets.contains(&tick)));
    *pending = rest;
    hosted
}

fn mid_clef_tick(change: &acorde_core::MidMeasureClef) -> Option<u32> {
    change
        .offset
        .beats()
        .map(|beats| (beats * f64::from(divisions())).round() as u32)
}

/// Write the clef changes no voice has an onset for, moving the measure cursor to each one.
pub(super) fn push_unhosted_mid_clefs(
    xml: &mut String,
    pending: &mut Vec<&acorde_core::MidMeasureClef>,
    cursor_ticks: &mut u32,
    staff_number: usize,
) {
    for change in pending.drain(..) {
        let Some(tick) = mid_clef_tick(change) else {
            continue;
        };
        let (element, duration) = if tick < *cursor_ticks {
            ("backup", *cursor_ticks - tick)
        } else {
            ("forward", tick - *cursor_ticks)
        };
        if duration > 0 {
            xml.push_str(&format!(
                "      <{element}>\n        <duration>{duration}</duration>\n      </{element}>\n"
            ));
        }
        *cursor_ticks = tick;
        xml.push_str("      <attributes>\n");
        xml.push_str(&musicxml_clef(Some(staff_number), &change.clef, None));
        xml.push_str("      </attributes>\n");
    }
}

pub(super) fn serialized_voice_ticks(voice: &[Note], measure_ticks: u32) -> u32 {
    voice.iter().fold(0u32, |ticks, note| {
        ticks.saturating_add(serialized_note_timing(note, measure_ticks, voice.len() == 1).0)
    })
}

/// MusicXML `<capo>` follows `<staff-tuning>` inside `<staff-details>`: the tuning stays the open
/// tuning and the capo raises it by the given number of semitones, as in `TablatureConfig`.
pub(super) fn push_capo(xml: &mut String, capo: u8) {
    if capo > 0 {
        xml.push_str(&format!("          <capo>{capo}</capo>\n"));
    }
}

pub(super) fn musicxml_voice_number(measure: &acorde_core::Measure, slot: usize) -> u32 {
    measure.source_voice_numbers[slot].unwrap_or((slot + 1) as u32)
}

/// Voice number for a slot on a given staff. Without a retained source number, staff `n` uses the
/// conventional per-staff range (1–4, 5–8, …) so a cross-staff note still names its owning staff.
pub(super) fn musicxml_staff_voice_number(
    measure: &acorde_core::Measure,
    staff_index: usize,
    slot: usize,
) -> u32 {
    measure.source_voice_numbers[slot].unwrap_or((staff_index * 4 + slot + 1) as u32)
}

pub(super) fn serialized_note_timing(
    note: &Note,
    measure_ticks: u32,
    lone: bool,
) -> (u32, &'static str, u8, bool) {
    let ticks = serialized_note_ticks(note);
    let whole_rest = note.is_rest
        && matches!(note.duration, Duration::Whole)
        && note.dot_count == 0
        // A whole-based tuplet rest (e.g. a 4:3 hidden gap of three beats) keeps its own length.
        && note.tuplet.is_none();
    // A whole rest alone in a longer bar is a full-measure rest: shorter ones are padded to fill
    // the bar when read, so they are never alone.
    if whole_rest && lone && ticks < measure_ticks {
        return (measure_ticks, "whole", 0, true);
    }
    if whole_rest
        && ticks != measure_ticks
        // A whole rest longer than its bar can only be a full-measure rest, even
        // when no single note value has the bar's length (7/8, say).
        && let Some((duration_type, dot_count)) = duration_notation_for_ticks(measure_ticks)
            .or((measure_ticks < ticks).then_some(("whole", 0)))
    {
        return (measure_ticks, duration_type, dot_count, true);
    }
    (
        ticks,
        note.duration.to_musicxml_type(),
        note.dot_count,
        false,
    )
}

pub(super) fn duration_notation_for_ticks(ticks: u32) -> Option<(&'static str, u8)> {
    let divisions = divisions();
    let notations: [(u32, &str, u8); 9] = [
        (divisions * 4, "whole", 0),
        (divisions * 3, "half", 1),
        (divisions * 2, "half", 0),
        (divisions * 3 / 2, "quarter", 1),
        (divisions, "quarter", 0),
        (divisions * 3 / 4, "eighth", 1),
        (divisions / 2, "eighth", 0),
        (divisions * 3 / 8, "16th", 1),
        (divisions / 4, "16th", 0),
    ];
    notations
        .iter()
        .find_map(|(candidate, duration_type, dots)| {
            (*candidate == ticks).then_some((*duration_type, *dots))
        })
}

/// Exact tick length of an authored measure length at [`divisions`] per quarter note.
pub(super) fn measure_length_ticks(length: acorde_core::MeasureLength) -> Option<u32> {
    length.beats()?;
    let whole_note_ticks = u64::from(length.numerator).checked_mul(u64::from(divisions()) * 4)?;
    let denominator = u64::from(length.denominator);
    if whole_note_ticks % denominator != 0 {
        return None;
    }
    u32::try_from(whole_note_ticks / denominator).ok()
}

pub(super) fn time_signature_ticks(time: &TimeSignature) -> Option<u32> {
    let numerator = u64::from(time.numerator)
        .checked_mul(4)?
        .checked_mul(u64::from(divisions()))?;
    let ticks = numerator.checked_div(u64::from(time.denominator))?;
    u32::try_from(ticks).ok()
}

pub(super) fn serialized_note_ticks(note: &Note) -> u32 {
    if note.is_grace || note.is_cue {
        return 0;
    }
    cue_written_ticks(note)
}

/// Written length of a note at [`divisions`], ignoring the grace/cue zero-time rule. MusicXML
/// cue notes carry this as their `<duration>` (it must be positive); acorde gives them no time,
/// so the writer follows each cue note with a `<backup>` of the same length.
pub(super) fn cue_written_ticks(note: &Note) -> u32 {
    // `to_ticks` counts 480 to a quarter; `divisions` is a multiple of that.
    let base =
        u64::from(note.duration.to_ticks(note.dot_count)) * u64::from(divisions() / BASE_DIVISIONS);
    let adjusted = if let Some(tuplet) = &note.tuplet {
        if tuplet.actual_notes == 0 {
            return 0;
        }
        base.saturating_mul(u64::from(tuplet.normal_notes)) / u64::from(tuplet.actual_notes)
    } else {
        base
    };
    adjusted.min(u64::from(u32::MAX)) as u32
}

pub(super) fn pedal_endpoint_beat(score: &Score, address: &NoteAddr, down: bool) -> Option<f64> {
    let voice = score
        .parts
        .get(address.part)?
        .staves
        .get(address.staff)?
        .measures
        .get(address.measure)?
        .voices
        .get(address.voice)?;
    let note = voice.get(address.note)?;
    Some(
        voice
            .iter()
            .take(address.note)
            .map(Note::beats)
            .sum::<f64>()
            + if down { 0.0 } else { note.beats() },
    )
}

/// Pair a drawn pedal endpoint with its exact-time event by number and order
/// within the measure. Ambiguous groups retain the existing separate exports.
pub(super) fn paired_timed_pedal(
    score: &Score,
    spanner: &NotationSpanner,
    down: bool,
) -> Option<(usize, usize, f64)> {
    if spanner.kind != NotationSpannerKind::Pedal {
        return None;
    }
    let address = if down { &spanner.start } else { &spanner.end };
    let measure = score
        .parts
        .get(address.part)?
        .staves
        .get(address.staff)?
        .measures
        .get(address.measure)?;
    let number = spanner.number.unwrap_or(1);
    let mut events: Vec<_> = measure
        .timed_pedals
        .iter()
        .enumerate()
        .filter(|(_, event)| event.number == number && event.down == down && event.hide_sign)
        // A release on the downbeat ends the previous bar's line.
        .filter(|(_, event)| down || event.position_beats > 1e-9)
        .map(|(index, event)| (index, event.position_beats))
        .collect();
    let mut endpoints: Vec<_> = score
        .spanners
        .iter()
        .filter(|candidate| {
            if candidate.kind != NotationSpannerKind::Pedal
                || candidate.number.unwrap_or(1) != number
            {
                return false;
            }
            let at = if down {
                &candidate.start
            } else {
                &candidate.end
            };
            at.part == address.part && at.staff == address.staff && at.measure == address.measure
        })
        .filter_map(|candidate| {
            Some((
                candidate,
                pedal_endpoint_beat(
                    score,
                    if down {
                        &candidate.start
                    } else {
                        &candidate.end
                    },
                    down,
                )?,
            ))
        })
        .collect();
    if endpoints.len() != events.len() || events.is_empty() {
        if endpoints.len() == 1 && events.is_empty() {
            // A release at a barline belongs to the next physical measure,
            // while its drawn line ends after the preceding measure's note.
            let adjacent = if down {
                address.measure.checked_sub(1)?
            } else {
                address.measure.checked_add(1)?
            };
            let nearby = score
                .parts
                .get(address.part)?
                .staves
                .get(address.staff)?
                .measures
                .get(adjacent)?;
            let candidates: Vec<_> = nearby
                .timed_pedals
                .iter()
                .enumerate()
                .filter(|(_, event)| {
                    event.number == number && event.down == down && event.hide_sign
                })
                .collect();
            if let [(index, event)] = candidates.as_slice() {
                let beat = if down {
                    event.position_beats - score.playback_measure_beats(adjacent)
                } else {
                    score.playback_measure_beats(address.measure) + event.position_beats
                };
                return Some((adjacent, *index, beat));
            }
        }
        return None;
    }
    endpoints.sort_by(|a, b| a.1.total_cmp(&b.1));
    events.sort_by(|a, b| a.1.total_cmp(&b.1));
    let rank = endpoints
        .iter()
        .position(|(candidate, _)| std::ptr::eq(*candidate, spanner))?;
    events
        .get(rank)
        .map(|(index, beat)| (address.measure, *index, *beat))
}

pub(super) fn serialize_typed_direction_spanners(
    xml: &mut String,
    score: &Score,
    spanners: &[&NotationSpanner],
    address: &NoteAddr,
    which: &str,
) {
    for spanner in spanners {
        let endpoint = if which == "start" && spanner.start == *address {
            Some("start")
        } else if which == "stop" && spanner.end == *address {
            Some("stop")
        } else {
            None
        };
        let Some(endpoint) = endpoint else {
            continue;
        };
        let number = spanner.number.unwrap_or(1);
        match spanner.kind {
            NotationSpannerKind::HairpinCrescendo | NotationSpannerKind::HairpinDecrescendo => {
                let wedge_type = if endpoint == "stop" {
                    "stop"
                } else if spanner.kind == NotationSpannerKind::HairpinCrescendo {
                    "crescendo"
                } else {
                    "diminuendo"
                };
                let placement = spanner
                    .placement
                    .as_deref()
                    .map_or_else(String::new, |value| {
                        format!(" placement=\"{}\"", escape_xml(value))
                    });
                xml.push_str(&format!("      <direction{placement}>\n"));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <wedge type=\"{wedge_type}\" number=\"{number}\"/>\n"
                ));
                xml.push_str("        </direction-type>\n");
                let offset = if endpoint == "stop" {
                    spanner.end_offset
                } else {
                    spanner.start_offset
                };
                if let Some(offset) = offset {
                    xml.push_str(&format!("        <offset>{offset}</offset>\n"));
                }
                xml.push_str(&format!("        <staff>{}</staff>\n", address.staff + 1));
                xml.push_str("      </direction>\n");
            }
            NotationSpannerKind::Pedal => {
                // The following pedal's `change` start stands for this stop.
                if endpoint == "stop"
                    && spanner.end_type.as_deref() == Some("change")
                    && score.spanners.iter().any(|next| {
                        next.start_type.as_deref() == Some("change")
                            && next.number == spanner.number
                            && next.start.part == spanner.end.part
                            && (next.start.measure, next.start.note)
                                >= (spanner.end.measure, spanner.end.note)
                    })
                {
                    continue;
                }
                let pedal_type = match spanner.start_type.as_deref() {
                    Some(value) if endpoint == "start" => value,
                    _ => endpoint,
                };
                let paired = paired_timed_pedal(score, spanner, endpoint == "start");
                let placement = spanner.placement.as_deref().map_or_else(
                    || {
                        if paired.is_some() {
                            String::new()
                        } else {
                            " placement=\"below\"".to_string()
                        }
                    },
                    |value| format!(" placement=\"{}\"", escape_xml(value)),
                );
                let line = spanner.line_type.as_deref().unwrap_or("no");
                let sign = if endpoint == "start" && spanner.text.as_deref() == Some("") {
                    " sign=\"no\""
                } else {
                    ""
                };
                xml.push_str(&format!("      <direction{placement}>\n"));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <pedal type=\"{}\" number=\"{number}\" line=\"{}\"{sign}/>\n",
                    escape_xml(pedal_type),
                    escape_xml(line)
                ));
                xml.push_str("        </direction-type>\n");
                if let Some((_, _, beat)) = paired {
                    let cursor =
                        pedal_endpoint_beat(score, address, endpoint == "start").unwrap_or(0.0);
                    let offset = ((beat - cursor) * f64::from(divisions())).round() as i64;
                    xml.push_str(&format!("        <offset>{offset}</offset>\n"));
                }
                xml.push_str(&format!("        <staff>{}</staff>\n", address.staff + 1));
                xml.push_str("      </direction>\n");
            }
            NotationSpannerKind::Dashes => {
                let placement = spanner.placement.as_deref().unwrap_or("below");
                xml.push_str(&format!(
                    "      <direction placement=\"{}\">\n",
                    escape_xml(placement)
                ));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <dashes type=\"{endpoint}\" number=\"{number}\"/>\n"
                ));
                xml.push_str("        </direction-type>\n");
                xml.push_str("      </direction>\n");
            }
            NotationSpannerKind::Ottava => {
                let placement = spanner.placement.as_deref().unwrap_or("above");
                let shift_type = if endpoint == "stop" {
                    "stop"
                } else {
                    spanner.ottava_type.as_deref().unwrap_or("up")
                };
                let size = spanner.ottava_size.unwrap_or(8);
                xml.push_str(&format!(
                    "      <direction placement=\"{}\">\n",
                    escape_xml(placement)
                ));
                xml.push_str("        <direction-type>\n");
                xml.push_str(&format!(
                    "          <octave-shift type=\"{}\" size=\"{size}\" number=\"{number}\"/>\n",
                    escape_xml(shift_type)
                ));
                xml.push_str("        </direction-type>\n");
                xml.push_str("      </direction>\n");
            }
            _ => {}
        }
    }
}

pub(super) fn serialize_notations(
    xml: &mut String,
    note: &Note,
    typed_spanners: &[&NotationSpanner],
    address: &NoteAddr,
    tab_lines: Option<u8>,
    tuplet_marks: (bool, bool),
) {
    if note.hidden_articulations.is_empty() {
        serialize_visible_notations(xml, note, typed_spanners, address, tab_lines, tuplet_marks);
        return;
    }
    let mut visible = note.clone();
    visible.articulations = note.visible_articulations().cloned().collect();
    visible.hidden_articulations.clear();
    serialize_visible_notations(
        xml,
        &visible,
        typed_spanners,
        address,
        tab_lines,
        tuplet_marks,
    );
    let mut hidden = Note::rest(Duration::Quarter);
    hidden.articulations = note
        .articulations
        .iter()
        .enumerate()
        .filter(|(index, _)| note.hidden_articulations.contains(index))
        .map(|(_, mark)| mark.clone())
        .collect();
    hidden.tremolo_pair = note.tremolo_pair.clone();
    let mut contents = String::new();
    serialize_visible_notations(&mut contents, &hidden, &[], address, None, (false, false));
    xml.push_str(&contents.replacen("<notations>", "<notations print-object=\"no\">", 1));
}

pub(super) fn serialize_visible_notations(
    xml: &mut String,
    note: &Note,
    typed_spanners: &[&NotationSpanner],
    address: &NoteAddr,
    tab_lines: Option<u8>,
    tuplet_marks: (bool, bool),
) {
    let typed_has =
        |kind: NotationSpannerKind| typed_spanners.iter().any(|spanner| spanner.kind == kind);
    // The first (written) pitch's own ties; chord members write theirs separately.
    let (first_tie_start, first_tie_end) = (note.pitch_tie_start(0), note.pitch_tie_end(0));
    let has_tie = first_tie_start || first_tie_end;
    let has_glissando =
        note.glissando_start || note.glissando_end || typed_has(NotationSpannerKind::Glissando);
    let has_slur = note.slur_start || note.slur_end || typed_has(NotationSpannerKind::Slur);
    let has_trill_line =
        note.trill_line_start || note.trill_line_end || typed_has(NotationSpannerKind::TrillLine);
    let has_artic = !note.articulations.is_empty();
    let has_arp = note.pitch_arpeggiated(0);
    let has_technical = note
        .articulations
        .iter()
        .any(Articulation::is_technical_mark)
        || note.fingering.is_some()
        || !note.fingerings.is_empty()
        || note.string_number.is_some()
        || note.tab_position.is_some()
        || note.slide_stop
        || note.non_arpeggiate.is_some()
        || note.technique_text.is_some()
        || note.guitar_technique.is_some();
    let has_tuplet = tuplet_marks.0 || tuplet_marks.1;
    if !has_tie
        && !has_tuplet
        && !has_glissando
        && !has_slur
        && !has_trill_line
        && !has_artic
        && !has_arp
        && !has_technical
        && note.extra_notations.is_empty()
    {
        return;
    }

    xml.push_str("        <notations>\n");
    if first_tie_end {
        xml.push_str("          <tied type=\"stop\"/>\n");
    }
    if first_tie_start {
        xml.push_str("          <tied type=\"start\"/>\n");
    }
    if tuplet_marks.0 {
        xml.push_str("          <tuplet type=\"start\"");
        if let Some(display) = &note.tuplet_display {
            if let Some(bracket) = display.bracket {
                xml.push_str(if bracket {
                    " bracket=\"yes\""
                } else {
                    " bracket=\"no\""
                });
            }
            xml.push_str(match display.number {
                acorde_core::TupletNumberDisplay::Actual => " show-number=\"actual\"",
                acorde_core::TupletNumberDisplay::Both => " show-number=\"both\"",
                acorde_core::TupletNumberDisplay::None => " show-number=\"none\"",
                acorde_core::TupletNumberDisplay::Written(_) => " show-number=\"actual\"",
                _ => "",
            });
            if let Some(above) = display.above {
                xml.push_str(if above {
                    " placement=\"above\""
                } else {
                    " placement=\"below\""
                });
            }
        } else {
            xml.push_str(" bracket=\"yes\"");
        }
        match note.tuplet_display.as_ref().map(|display| display.number) {
            Some(acorde_core::TupletNumberDisplay::Written(number)) => {
                xml.push_str(&format!(
                    "><tuplet-actual><tuplet-number>{number}</tuplet-number></tuplet-actual></tuplet>\n"
                ));
            }
            _ => xml.push_str("/>\n"),
        }
    }
    if tuplet_marks.1 {
        xml.push_str("          <tuplet type=\"stop\"/>\n");
    }
    // A span that begins and ends on one note (a trill line under a single note) writes both.
    for (spanner, endpoint) in typed_spanners.iter().flat_map(|spanner| {
        [
            (spanner.start == *address).then_some("start"),
            (spanner.end == *address).then_some("stop"),
        ]
        .into_iter()
        .flatten()
        .map(move |endpoint| (spanner, endpoint))
    }) {
        let number = spanner.number.unwrap_or(1);
        let line_type = spanner
            .line_type
            .as_ref()
            .map(|line_type| format!(" line-type=\"{}\"", escape_xml(line_type)))
            .unwrap_or_default();
        let placement = spanner
            .placement
            .as_ref()
            .map(|placement| format!(" placement=\"{}\"", escape_xml(placement)))
            .unwrap_or_default();
        match spanner.kind {
            NotationSpannerKind::Slur => xml.push_str(&format!(
                "          <slur number=\"{number}\" type=\"{endpoint}\"{line_type}{placement}/>\n"
            )),
            NotationSpannerKind::Glissando => {
                let text = spanner.text.as_deref().unwrap_or("");
                xml.push_str(&format!(
                    "          <glissando number=\"{number}\" type=\"{endpoint}\"{line_type}{placement}>{}</glissando>\n",
                    escape_xml(text)
                ));
            }
            // <wavy-line> is an ornament: it must sit inside <ornaments>.
            NotationSpannerKind::TrillLine => xml.push_str(&format!(
                "          <ornaments><wavy-line number=\"{number}\" type=\"{endpoint}\"{line_type}{placement}/></ornaments>\n"
            )),
            NotationSpannerKind::Pedal
            | NotationSpannerKind::Ottava
            | NotationSpannerKind::HairpinCrescendo
            | NotationSpannerKind::HairpinDecrescendo
            | NotationSpannerKind::Dashes => {}
            _ => {}
        }
    }
    if note.slur_end && !typed_has(NotationSpannerKind::Slur) {
        xml.push_str("          <slur number=\"1\" type=\"stop\"/>\n");
    }
    if note.slur_start && !typed_has(NotationSpannerKind::Slur) {
        xml.push_str("          <slur number=\"1\" type=\"start\"/>\n");
    }
    if note.glissando_end && !typed_has(NotationSpannerKind::Glissando) {
        xml.push_str("          <glissando number=\"1\" type=\"stop\"/>\n");
    }
    if note.glissando_start && !typed_has(NotationSpannerKind::Glissando) {
        xml.push_str("          <glissando number=\"1\" type=\"start\">gliss.</glissando>\n");
    }
    if note.trill_line_end && !typed_has(NotationSpannerKind::TrillLine) {
        xml.push_str("          <ornaments><wavy-line number=\"1\" type=\"stop\"/></ornaments>\n");
    }
    if note.trill_line_start && !typed_has(NotationSpannerKind::TrillLine) {
        xml.push_str("          <ornaments><wavy-line number=\"1\" type=\"start\"/></ornaments>\n");
    }

    if has_artic {
        let mut tags: Vec<&str> = Vec::new();
        let mut fermata = false;
        let mut trill = false;
        let mut mordent = false;
        let mut inverted_mordent = false;
        let mut turn = false;
        let mut inverted_turn = false;
        let mut shake = false;
        let mut tremolo_n: Option<u8> = None;
        for a in &note.articulations {
            match a {
                Articulation::Staccato => tags.push("staccato"),
                Articulation::Staccatissimo => tags.push("staccatissimo"),
                Articulation::Accent => tags.push("accent"),
                Articulation::Tenuto => tags.push("tenuto"),
                Articulation::Marcato => tags.push("strong-accent"),
                Articulation::Fermata => fermata = true,
                Articulation::Trill => trill = true,
                Articulation::Mordent => mordent = true,
                Articulation::InvertedMordent => inverted_mordent = true,
                Articulation::Turn => turn = true,
                Articulation::InvertedTurn => inverted_turn = true,
                Articulation::Shake => shake = true,
                Articulation::Tremolo(n) => tremolo_n = Some(*n),
                Articulation::BreathMark => tags.push("breath-mark"),
                Articulation::Caesura => tags.push("caesura"),
                Articulation::Scoop => tags.push("scoop"),
                Articulation::Plop => tags.push("plop"),
                Articulation::Doit => tags.push("doit"),
                Articulation::Falloff => tags.push("falloff"),
                // Written inside <technical> below.
                Articulation::UpBow
                | Articulation::DownBow
                | Articulation::Harmonic
                | Articulation::OpenString
                | Articulation::Stopped
                | Articulation::SnapPizzicato
                | Articulation::Tap
                | Articulation::LeftHandTap
                | Articulation::Vibrato => {}
                _ => {}
            }
        }
        if note.detached_legato && tags.contains(&"staccato") && tags.contains(&"tenuto") {
            tags.retain(|tag| !matches!(*tag, "staccato" | "tenuto"));
            tags.push("detached-legato");
        }
        if !tags.is_empty() {
            xml.push_str("          <articulations>\n");
            for t in tags {
                let t = match t {
                    "strong-accent" if note.marcato_down => "strong-accent type=\"down\"",
                    other => other,
                };
                xml.push_str(&format!("            <{}/>\n", t));
            }
            xml.push_str("          </articulations>\n");
        }
        let has_ornaments = trill
            || mordent
            || inverted_mordent
            || turn
            || inverted_turn
            || shake
            || tremolo_n.is_some();
        if has_ornaments {
            xml.push_str("          <ornaments>\n");
            if trill {
                xml.push_str("            <trill-mark/>\n");
            }
            if mordent {
                xml.push_str("            <mordent/>\n");
            }
            if inverted_mordent {
                xml.push_str("            <inverted-mordent/>\n");
            }
            if turn {
                xml.push_str("            <turn/>\n");
            }
            if inverted_turn {
                xml.push_str("            <inverted-turn/>\n");
            }
            if shake {
                xml.push_str("            <shake/>\n");
            }
            if let Some(n) = tremolo_n {
                let kind = match note.tremolo_pair.as_deref() {
                    Some("start") => " type=\"start\"",
                    Some("stop") => " type=\"stop\"",
                    _ => "",
                };
                xml.push_str(&format!("            <tremolo{kind}>{n}</tremolo>\n"));
            }
            xml.push_str("          </ornaments>\n");
        }
        if fermata {
            xml.push_str(if note.fermata_inverted {
                "          <fermata type=\"inverted\"/>\n"
            } else {
                "          <fermata/>\n"
            });
        }
    }
    if note.pitch_arpeggiated(0) {
        write_arpeggiate(xml, note);
    }
    for kind in note.non_arpeggiate.iter().flat_map(|ends| ends.split(' ')) {
        xml.push_str(&format!(
            "          <non-arpeggiate type=\"{}\"/>\n",
            escape_xml(kind)
        ));
    }
    if has_technical {
        if note.slide_stop {
            xml.push_str("          <slide type=\"stop\" number=\"1\"/>\n");
        }
        if note.guitar_technique == Some(GuitarTechnique::Slide) {
            xml.push_str("          <slide type=\"start\" number=\"1\"/>\n");
        }
        let technical_start = xml.len();
        xml.push_str("          <technical>\n");
        for articulation in &note.articulations {
            let tag = match articulation {
                Articulation::UpBow => "up-bow",
                Articulation::DownBow => "down-bow",
                Articulation::Harmonic => "harmonic",
                Articulation::OpenString => "open-string",
                Articulation::Stopped => "stopped",
                Articulation::SnapPizzicato => "snap-pizzicato",
                Articulation::Tap => "tap",
                Articulation::LeftHandTap => "tap hand=\"left\"",
                // MusicXML has no vibrato mark; MuseScore shows the words.
                Articulation::Vibrato => {
                    xml.push_str("            <other-technical>vibrato</other-technical>\n");
                    continue;
                }
                _ => continue,
            };
            let children: String = note
                .extra_notations
                .iter()
                .filter(|mark| crate::musicxml::parser::EXTRA_NOTATIONS.contains(&mark.as_str()))
                .filter_map(|mark| mark.strip_prefix("technical/harmonic>"))
                .map(|child| format!("<{child}/>"))
                .collect();
            if tag == "harmonic" && !children.is_empty() {
                xml.push_str(&format!("            <harmonic>{children}</harmonic>\n"));
            } else {
                xml.push_str(&format!("            <{tag}/>\n"));
            }
        }
        if note.pitches.len() > 1 && !note.pitch_fingerings.is_empty() {
            // Per-member fingerings: this note's own; the others go on their chord notes.
            if let Some(f) = note.pitch_fingering(0) {
                xml.push_str(&format!("            <fingering>{}</fingering>\n", f));
            }
        } else if note.fingerings.is_empty() {
            if let Some(f) = note.fingering {
                xml.push_str(&format!("            <fingering>{}</fingering>\n", f));
            }
        } else {
            for f in &note.fingerings {
                xml.push_str(&format!("            <fingering>{}</fingering>\n", f));
            }
        }
        if let Some(s) = note.string_number {
            xml.push_str(&format!(
                "            <string>{}</string>\n",
                musicxml_tab_string_from_internal(s, tab_lines)
            ));
        }
        if let Some(tab) = &note.tab_position {
            if note.string_number.is_none() {
                xml.push_str(&format!(
                    "            <string>{}</string>\n",
                    musicxml_tab_string_from_internal(tab.string, tab_lines)
                ));
            }
            xml.push_str(&format!("            <fret>{}</fret>\n", tab.fret));
        }
        if let Some(ref t) = note.technique_text {
            xml.push_str(&format!(
                "            <other-technical>{}</other-technical>\n",
                escape_xml(t)
            ));
        }
        if let Some(ref gt) = note.guitar_technique {
            match gt {
                GuitarTechnique::Bend => {
                    let bend_alter = note.guitar_bend_alter_cents.map_or_else(
                        || "0".to_string(),
                        |cents| format!("{:.2}", cents as f32 / 100.0),
                    );
                    xml.push_str(&format!(
                        "            <bend><bend-alter>{bend_alter}</bend-alter></bend>\n"
                    ));
                }
                // <slide> is a <notations> child, written before <technical>.
                GuitarTechnique::Slide => {}
                GuitarTechnique::HammerOn => {
                    let (kind, text) = technique_end(note, "H");
                    xml.push_str(&format!(
                        "            <hammer-on type=\"{kind}\" number=\"1\">{text}</hammer-on>\n"
                    ));
                }
                GuitarTechnique::PullOff => {
                    let (kind, text) = technique_end(note, "P");
                    xml.push_str(&format!(
                        "            <pull-off type=\"{kind}\" number=\"1\">{text}</pull-off>\n"
                    ));
                }
                _ => {}
            }
        }
        if xml.len() == technical_start + "          <technical>\n".len() {
            xml.truncate(technical_start);
        } else {
            xml.push_str("          </technical>\n");
        }
    }
    for group in ["ornaments", "technical", "articulations", "notations"] {
        // Only names the reader itself writes reach the file.
        let marks: Vec<String> = note
            .extra_notations
            .iter()
            .filter_map(|mark| {
                use crate::musicxml::parser::{EXTRA_NOTATIONS, VALUED_NOTATIONS};
                let (key, value) = match mark.split_once('=') {
                    Some((key, value)) if VALUED_NOTATIONS.contains(&key) => (key, Some(value)),
                    None if EXTRA_NOTATIONS.contains(&mark.as_str()) => (mark.as_str(), None),
                    _ => return None,
                };
                let name = key.strip_prefix(group)?.strip_prefix('/')?;
                (!name.contains('>')).then(|| match value {
                    Some(value) => format!("<{name}>{}</{name}>", escape_xml(value)),
                    None => format!("<{name}/>"),
                })
            })
            .collect();
        if !marks.is_empty() {
            // `<notations>` children need no wrapper of their own.
            let wrapped = group != "notations";
            if wrapped {
                xml.push_str(&format!("          <{group}>\n"));
            }
            for mark in marks {
                xml.push_str(&format!("            {mark}\n"));
            }
            if wrapped {
                xml.push_str(&format!("          </{group}>\n"));
            }
        }
    }
    xml.push_str("        </notations>\n");
}

pub(super) fn navigation_direction(nav: &str) -> (String, Option<&'static str>) {
    match nav {
        "Segno" => ("<segno/>".into(), Some("segno")),
        "Coda" => ("<coda/>".into(), Some("coda")),
        "Fine" => ("<words>Fine</words>".into(), Some("fine")),
        "DaCapo" => ("<words>D.C.</words>".into(), Some("dacapo")),
        "DaCapoAlFine" => ("<words>D.C. al Fine</words>".into(), None),
        "DaCapoAlCoda" => ("<words>D.C. al Coda</words>".into(), None),
        "DalSegno" => ("<words>D.S.</words>".into(), Some("dalsegno")),
        "DalSegnoAlFine" => ("<words>D.S. al Fine</words>".into(), None),
        "DalSegnoAlCoda" => ("<words>D.S. al Coda</words>".into(), None),
        "ToCoda" => ("<words>To Coda</words>".into(), Some("tocoda")),
        other => (format!("<words>{}</words>", escape_xml(other)), None),
    }
}

pub(super) fn musicxml_tab_string_from_internal(string: u8, tab_lines: Option<u8>) -> u8 {
    match tab_lines {
        Some(lines) if string != 0 && string <= lines => lines + 1 - string,
        _ => string,
    }
}

pub(super) fn midi_to_musicxml_tuning(midi: i16) -> (&'static str, i8, i8) {
    const STEPS: [(&str, i8); 12] = [
        ("C", 0),
        ("C", 1),
        ("D", 0),
        ("D", 1),
        ("E", 0),
        ("F", 0),
        ("F", 1),
        ("G", 0),
        ("G", 1),
        ("A", 0),
        ("A", 1),
        ("B", 0),
    ];
    let midi = midi.clamp(0, 127);
    let octave = (midi / 12 - 1) as i8;
    let (step, alter) = STEPS[(midi % 12) as usize];
    (step, alter, octave)
}

pub(super) fn split_note_name(name: &str) -> (&str, i8) {
    if let Some(s) = name.strip_suffix("##") {
        (s, 2)
    } else if let Some(s) = name.strip_suffix('#') {
        (s, 1)
    } else if let Some(s) = name.strip_suffix("bb") {
        (s, -2)
    } else if name.len() > 1 {
        if let Some(s) = name.strip_suffix('b') {
            (s, -1)
        } else {
            (name, 0)
        }
    } else {
        (name, 0)
    }
}

/// Map a stored harmony kind onto the MusicXML `kind-value` enumeration (case and common aliases
/// such as `minor-major`); values outside it are written as `other`.
pub(super) fn musicxml_harmony_kind(kind: &str) -> String {
    const KINDS: &[&str] = &[
        "major",
        "minor",
        "augmented",
        "diminished",
        "dominant",
        "major-seventh",
        "minor-seventh",
        "diminished-seventh",
        "augmented-seventh",
        "half-diminished",
        "major-minor",
        "major-sixth",
        "minor-sixth",
        "dominant-ninth",
        "major-ninth",
        "minor-ninth",
        "dominant-11th",
        "major-11th",
        "minor-11th",
        "dominant-13th",
        "major-13th",
        "minor-13th",
        "suspended-second",
        "suspended-fourth",
        "Neapolitan",
        "Italian",
        "French",
        "German",
        "pedal",
        "power",
        "Tristan",
        "other",
        "none",
    ];
    let normalized = match kind.trim() {
        "minor-major" | "minor-major-seventh" => "major-minor",
        other => other,
    };
    KINDS
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(normalized))
        .map_or_else(|| "other".to_string(), |candidate| (*candidate).to_string())
}

/// MusicXML part ids are `xs:ID` (an XML name). Generated UUID ids can start with a digit, so
/// those get a letter prefix; ids that are already valid names are written unchanged.
/// The XML id of each part. A part without a source id has a random UUID, which
/// would change the file on every read; such parts are numbered `P1`, `P2`, ….
pub(super) fn musicxml_part_ids(parts: &[acorde_core::Part]) -> Vec<String> {
    let is_uuid = |id: &str| {
        id.len() == 36
            && id.char_indices().all(|(index, c)| match index {
                8 | 13 | 18 | 23 => c == '-',
                _ => c.is_ascii_hexdigit(),
            })
    };
    let kept: std::collections::HashSet<String> = parts
        .iter()
        .filter(|part| !is_uuid(&part.id))
        .map(|part| musicxml_part_id(&part.id))
        .collect();
    let mut next = 0;
    parts
        .iter()
        .map(|part| {
            if !is_uuid(&part.id) {
                return musicxml_part_id(&part.id);
            }
            loop {
                next += 1;
                let id = format!("P{next}");
                if !kept.contains(&id) {
                    break id;
                }
            }
        })
        .collect()
}

pub(super) fn musicxml_part_id(id: &str) -> String {
    let mut chars = id.chars();
    let valid = chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if valid {
        id.to_string()
    } else {
        let cleaned = id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>();
        format!("P-{cleaned}")
    }
}

pub(super) fn push_tempo_direction(
    xml: &mut String,
    bpm: Option<u16>,
    measure: Option<&acorde_core::Measure>,
) {
    let words = measure.and_then(|measure| measure.tempo_text.as_deref());
    let written = measure
        .and_then(|m| m.metronome_mark.as_ref())
        .and_then(|m| m.written.as_ref());
    let attrs = words
        .and_then(|text| {
            measure.map(|measure| measure_text_direction_attrs(measure, TextStyle::Generic, text))
        })
        .unwrap_or_else(|| " placement=\"above\"".to_string());
    xml.push_str(&format!("      <direction{attrs}>\n"));
    if let Some((measure, text)) =
        measure.and_then(|measure| measure.tempo_text.as_deref().map(|text| (measure, text)))
    {
        let before = written.map_or(text, |w| w.before.as_str());
        if !before.is_empty() {
            xml.push_str("        <direction-type>\n");
            xml.push_str(&format!(
                "          <words{}>{}</words>\n",
                styled_text_position_attrs(measure_styled_text(measure, TextStyle::Generic, text)),
                escape_xml(before)
            ));
            xml.push_str("        </direction-type>\n");
        }
    }
    if let Some(mark) = measure.and_then(|measure| measure.metronome_mark.as_ref()) {
        if words.is_none()
            && let Some(written) = written.filter(|w| !w.before.is_empty())
        {
            xml.push_str(&format!(
                "        <direction-type><words>{}</words></direction-type>\n",
                escape_xml(&written.before)
            ));
        }
        push_metronome_type(xml, mark);
        if let Some(written) = written.filter(|w| !w.after.is_empty()) {
            xml.push_str(&format!(
                "        <direction-type><words>{}</words></direction-type>\n",
                escape_xml(&written.after)
            ));
        }
    } else if words.is_none()
        && let Some(bpm) = bpm
    {
        // Keep the established explicit tempo mark for a score-authored tempo
        // without a descriptive word, while a bare opening setting stays silent.
        xml.push_str("        <direction-type>\n");
        xml.push_str(&format!("          <metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome>\n"));
        xml.push_str("        </direction-type>\n");
    }
    if let Some((measure, text)) =
        measure.and_then(|measure| measure.tempo_text.as_deref().map(|text| (measure, text)))
    {
        xml.push_str(&styled_text_offset_xml(measure_styled_text(
            measure,
            TextStyle::Generic,
            text,
        )));
    } else if let Some(beats) = measure
        .and_then(|measure| measure.metronome_mark.as_ref())
        .and_then(|mark| mark.position_beats)
    {
        xml.push_str(&format!(
            "        <offset>{}</offset>\n",
            (beats * f64::from(divisions())).round() as i64
        ));
    }
    if let Some(bpm) = bpm {
        // The source decimal (46.7) while it still matches the bar's rounded tempo.
        let exact = measure
            .into_iter()
            .flat_map(|measure| &measure.tempo_changes)
            .find(|change| {
                change.position_beats.abs() < 1e-9
                    && change.bpm.is_finite()
                    && change.bpm.round().clamp(1.0, 65535.0) as u16 == bpm.max(1)
            })
            .map_or_else(|| bpm.to_string(), |change| format_tempo(change.bpm));
        xml.push_str(&format!("        <sound tempo=\"{exact}\"/>\n"));
    }
    xml.push_str("      </direction>\n");
}

/// A tempo as MusicXML writes it: `60`, or `46.7` for a source decimal.
pub(super) fn format_tempo(bpm: f64) -> String {
    format!("{}", (bpm * 1e6).round() / 1e6)
}

/// Writes the `<sound tempo>` of the later tempo at `styled`'s position, if any, into the
/// direction being written.
pub(super) fn push_later_tempo_sound(
    xml: &mut String,
    later_tempi: &mut Vec<acorde_core::TempoChange>,
    styled: Option<&acorde_core::StyledText>,
) {
    let Some(position) = styled.and_then(|styled| styled.position_beats) else {
        return;
    };
    if let Some(index) = later_tempi
        .iter()
        .position(|change| (change.position_beats - position).abs() < 1e-9)
    {
        let change = later_tempi.remove(index);
        xml.push_str(&format!("<sound tempo=\"{}\"/>", format_tempo(change.bpm)));
    }
}

pub(super) fn push_metronome_type(xml: &mut String, mark: &acorde_core::MetronomeMark) {
    xml.push_str("        <direction-type>\n");
    let parentheses = if mark.parentheses { "yes" } else { "no" };
    xml.push_str(&format!(
        "          <metronome parentheses=\"{parentheses}\">\n"
    ));
    xml.push_str(&format!(
        "            <beat-unit>{}</beat-unit>\n",
        mark.beat_unit.to_musicxml_type()
    ));
    for _ in 0..mark.beat_unit_dots {
        xml.push_str("            <beat-unit-dot/>\n");
    }
    xml.push_str(&format!(
        "            <per-minute>{}</per-minute>\n",
        escape_xml(
            &mark
                .written
                .as_ref()
                .map_or_else(|| mark.per_minute.to_string(), |w| w.per_minute.clone())
        )
    ));
    xml.push_str("          </metronome>\n");
    xml.push_str("        </direction-type>\n");
}

pub(super) fn measure_styled_text<'a>(
    measure: &'a acorde_core::Measure,
    style: TextStyle,
    text: &str,
) -> Option<&'a acorde_core::StyledText> {
    measure
        .texts
        .iter()
        .find(|styled| styled.style == style && styled.text == text)
}

pub(super) fn write_extra_staff_measure_text(
    xml: &mut String,
    measure: &acorde_core::Measure,
    staff: usize,
) {
    let mut expression_emitted = false;
    let mut rehearsal_emitted = false;
    for (style, legacy) in [
        (TextStyle::Expression, measure.expression_text.as_deref()),
        (TextStyle::RehearsalMark, measure.rehearsal.as_deref()),
    ] {
        if let Some(text) = legacy {
            let styled = measure_styled_text(measure, style, text);
            write_staff_text_direction(xml, style, text, styled, staff);
            match style {
                TextStyle::Expression => expression_emitted = true,
                TextStyle::RehearsalMark => rehearsal_emitted = true,
                _ => {}
            }
        }
    }
    for styled in &measure.texts {
        let duplicate = match styled.style {
            TextStyle::Expression
                if expression_emitted
                    && measure.expression_text.as_deref() == Some(styled.text.as_str()) =>
            {
                expression_emitted = false;
                true
            }
            TextStyle::RehearsalMark
                if rehearsal_emitted
                    && measure.rehearsal.as_deref() == Some(styled.text.as_str()) =>
            {
                rehearsal_emitted = false;
                true
            }
            _ => false,
        };
        if !duplicate
            && matches!(
                styled.style,
                TextStyle::Expression | TextStyle::RehearsalMark | TextStyle::Generic
            )
            && styled.metronome.is_none()
        {
            write_staff_text_direction(xml, styled.style, &styled.text, Some(styled), staff);
        }
    }
}

pub(super) fn write_staff_text_direction(
    xml: &mut String,
    style: TextStyle,
    text: &str,
    styled: Option<&acorde_core::StyledText>,
    staff: usize,
) {
    let tag = if style == TextStyle::RehearsalMark {
        "rehearsal"
    } else {
        "words"
    };
    let direction_attrs = styled.map(styled_direction_attrs).unwrap_or_default();
    xml.push_str(&format!("      <direction{direction_attrs}><direction-type><{tag}{}>{}</{tag}></direction-type>{}<staff>{staff}</staff></direction>\n", styled_text_position_attrs(styled), escape_xml(text), styled_text_offset_xml(styled)));
}

pub(super) fn measure_text_direction_attrs(
    measure: &acorde_core::Measure,
    style: TextStyle,
    text: &str,
) -> String {
    measure_styled_text(measure, style, text)
        .map(styled_direction_attrs)
        .unwrap_or_default()
}

pub(super) fn styled_direction_attrs(styled: &acorde_core::StyledText) -> String {
    styled
        .placement
        .as_ref()
        .map(|placement| format!(" placement=\"{}\"", escape_xml(placement)))
        .unwrap_or_default()
}

pub(super) fn styled_text_offset_xml(styled: Option<&acorde_core::StyledText>) -> String {
    styled
        .and_then(|text| text.position_beats)
        .filter(|beats| *beats != 0.0)
        .map(|beats| {
            format!(
                "<offset>{}</offset>",
                (beats * f64::from(divisions())).round() as i64
            )
        })
        .unwrap_or_default()
}

/// Print-style position attributes, which MusicXML allows on `<words>`/`<rehearsal>` but not on
/// `<direction>`.
pub(super) fn styled_text_position_attrs(styled: Option<&acorde_core::StyledText>) -> String {
    let Some(styled) = styled else {
        return String::new();
    };
    let mut attrs = String::new();
    if let Some(enclosure) = &styled.enclosure {
        attrs.push_str(&format!(" enclosure=\"{}\"", escape_xml(enclosure)));
    }
    if let Some(offset_x) = styled.offset_x {
        attrs.push_str(&format!(" default-x=\"{}\"", offset_x));
    }
    if let Some(offset_y) = styled.offset_y {
        attrs.push_str(&format!(" default-y=\"{}\"", offset_y));
    }
    if let Some(relative_x) = styled.relative_x {
        attrs.push_str(&format!(" relative-x=\"{}\"", relative_x));
    }
    if let Some(relative_y) = styled.relative_y {
        attrs.push_str(&format!(" relative-y=\"{}\"", relative_y));
    }
    attrs
}

/// A note's placement nudges. acorde's `offset_*` and `relative_*` both move the note from its
/// computed position, which is MusicXML's `relative-x`/`relative-y`; `default-x`/`default-y`
/// would be read as absolute positions in the reader's own layout.
pub(super) fn note_placement_attrs(note: &Note) -> String {
    let sum = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
    };
    let mut attrs = String::new();
    if note.hidden {
        attrs.push_str(" print-object=\"no\"");
    }
    for (name, value) in [
        ("relative-x", sum(note.offset_x, note.relative_x)),
        ("relative-y", sum(note.offset_y, note.relative_y)),
    ] {
        if let Some(value) = value
            && value.is_finite()
        {
            attrs.push_str(&format!(" {name}=\"{value}\""));
        }
    }
    attrs
}

pub(super) fn validate_figured_group_order(measure: &acorde_core::Measure) -> Result<(), Error> {
    if measure
        .figured_bass_groups
        .iter()
        .any(|group| group.voice >= measure.voices.len())
        || measure.figured_bass_groups.windows(2).any(|pair| {
            pair[0].voice > pair[1].voice
                || (pair[0].voice == pair[1].voice
                    && pair[0].position_beats > pair[1].position_beats)
        })
    {
        return Err(Error::Xml(
            "figured-bass groups must be ordered by voice and position".into(),
        ));
    }
    Ok(())
}

pub(super) fn emit_figured_groups_for_note(
    xml: &mut String,
    groups: &[&acorde_core::FiguredBassGroup],
    next_group: &mut usize,
    note_tick: u32,
    next_tick: u32,
) -> Result<(), Error> {
    let mut figured_tick = note_tick;
    while let Some(group) = groups.get(*next_group) {
        let group_tick = figured_bass_ticks(group.position_beats)?;
        if group_tick >= next_tick {
            break;
        }
        if group_tick != figured_tick {
            return Err(Error::Xml(
                "figured-bass groups do not align with a following note and preceding durations"
                    .into(),
            ));
        }
        xml.push_str("      <figured-bass>\n");
        for (index, figure) in group.figures.iter().enumerate() {
            write_figured_bass_figure(
                xml,
                figure,
                group.extend_types.get(index).and_then(Option::as_deref),
            );
        }
        if let Some(duration) = group.duration_beats {
            let ticks = figured_bass_ticks(duration)?;
            if ticks == 0 {
                return Err(Error::Xml("figured-bass duration must be positive".into()));
            }
            figured_tick = figured_tick
                .checked_add(ticks)
                .ok_or_else(|| Error::Xml("figured-bass duration overflow".into()))?;
            xml.push_str(&format!("        <duration>{ticks}</duration>\n"));
        }
        xml.push_str("      </figured-bass>\n");
        *next_group += 1;
    }
    Ok(())
}

pub(super) fn figured_bass_ticks(beats: f64) -> Result<u32, Error> {
    let ticks = beats * f64::from(divisions());
    if !ticks.is_finite()
        || ticks < 0.0
        || ticks > f64::from(u32::MAX)
        || (ticks - ticks.round()).abs() > 1e-7
    {
        return Err(Error::Xml(
            "figured-bass timing is not representable in MusicXML".into(),
        ));
    }
    Ok(ticks.round() as u32)
}

pub(super) fn write_figured_bass_figure(
    xml: &mut String,
    figure: &acorde_core::FiguredBassFigure,
    extend_type: Option<&str>,
) {
    xml.push_str("        <figure>\n");
    if let Some(prefix) = &figure.prefix {
        xml.push_str(&format!(
            "          <prefix>{}</prefix>\n",
            escape_xml(prefix)
        ));
    }
    if !figure.number.is_empty() {
        xml.push_str(&format!(
            "          <figure-number>{}</figure-number>\n",
            escape_xml(&figure.number)
        ));
    }
    if let Some(alter) = &figure.alter {
        xml.push_str(&format!(
            "          <figure-alter>{}</figure-alter>\n",
            escape_xml(alter)
        ));
    }
    if let Some(suffix) = &figure.suffix {
        xml.push_str(&format!(
            "          <suffix>{}</suffix>\n",
            escape_xml(suffix)
        ));
    }
    if let Some(kind) = extend_type {
        if kind.is_empty() {
            xml.push_str("          <extend/>\n");
        } else {
            xml.push_str(&format!(
                "          <extend type=\"{}\"/>\n",
                escape_xml(kind)
            ));
        }
    } else if figure.extender {
        xml.push_str("          <extend type=\"start\"/>\n");
    }
    xml.push_str("        </figure>\n");
}

pub(super) fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// An `<ending number>`: the passes it is played on, comma-separated (`1, 2`).
pub(super) fn musicxml_ending_number(volta: &acorde_core::VoltaBracket) -> String {
    volta
        .passes()
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A `<clef>` element (numbered for a staff after the first), with `<clef-octave-change>` for
/// octave clefs.
pub(super) fn musicxml_clef(
    number: Option<usize>,
    clef: &acorde_core::Clef,
    display: Option<&acorde_core::ClefDisplay>,
) -> String {
    let mut xml = match number {
        Some(number) => format!("        <clef number=\"{number}\">\n"),
        None => "        <clef>\n".to_string(),
    };
    // A written sign and line hold only while the clef is the one they were read as.
    let display = display.filter(|display| {
        let octave = clef.octave_change();
        let read_as = acorde_core::Clef::from_sign(&display.sign, display.line, octave)
            .or_else(|| acorde_core::Clef::from_sign(&display.sign, None, octave))
            .unwrap_or(acorde_core::Clef::Treble);
        &read_as == clef
    });
    if let Some(display) = display {
        xml.push_str(&format!(
            "          <sign>{}</sign>\n",
            escape_xml(&display.sign)
        ));
        if let Some(line) = display.line {
            xml.push_str(&format!("          <line>{line}</line>\n"));
        }
        if clef.octave_change() != 0 {
            xml.push_str(&format!(
                "          <clef-octave-change>{}</clef-octave-change>\n",
                clef.octave_change()
            ));
        }
        xml.push_str("        </clef>\n");
        return xml;
    }
    xml.push_str(&format!(
        "          <sign>{}</sign>\n",
        clef.to_musicxml_sign()
    ));
    // A percussion clef has no line to sit on.
    if !matches!(clef, acorde_core::Clef::Percussion) {
        xml.push_str(&format!(
            "          <line>{}</line>\n",
            clef.musicxml_line()
        ));
    }
    if clef.octave_change() != 0 {
        xml.push_str(&format!(
            "          <clef-octave-change>{}</clef-octave-change>\n",
            clef.octave_change()
        ));
    }
    xml.push_str("        </clef>\n");
    xml
}

/// An `<accidental>` for a pitch whose accidental the source asked to show: cautionary,
/// parenthesized or editorial. Accidentals left to the notation rules are not written.
pub(super) fn push_accidental(
    xml: &mut String,
    pitch: &acorde_core::Pitch,
    display: AccidentalDisplay,
) {
    let attribute = match display {
        AccidentalDisplay::Auto => return,
        AccidentalDisplay::Explicit => "",
        AccidentalDisplay::Cautionary => "cautionary",
        AccidentalDisplay::Parenthesized => "parentheses",
        AccidentalDisplay::Editorial => "editorial",
        _ => "",
    };
    // Quarter tones have their own names; other microtones keep the semitone's sign.
    let cents = i32::from(pitch.alter) * 100 + i32::from(pitch.microtone_cents);
    let name = match cents {
        -150 => "three-quarters-flat",
        -50 => "quarter-flat",
        50 => "quarter-sharp",
        150 => "three-quarters-sharp",
        _ => match pitch.alter {
            ..=-2 => "flat-flat",
            -1 => "flat",
            0 => "natural",
            1 => "sharp",
            _ => "double-sharp",
        },
    };
    if attribute.is_empty() {
        xml.push_str(&format!("        <accidental>{name}</accidental>\n"));
    } else {
        xml.push_str(&format!(
            "        <accidental {attribute}=\"yes\">{name}</accidental>\n"
        ));
    }
}

/// The `type` and printed text of a hammer-on or pull-off end; a stop carries no text.
fn technique_end(note: &Note, text: &'static str) -> (&'static str, &'static str) {
    if note.technique_stop {
        ("stop", "")
    } else {
        ("start", text)
    }
}

/// The `<arpeggiate/>` notation, written on each chord member that carries it.
pub(super) fn write_arpeggiate(xml: &mut String, note: &Note) {
    let Some(up) = note.arpeggiate else { return };
    let direction = match (note.arpeggio_undirected, up) {
        (true, true) => "",
        (_, true) => " direction=\"up\"",
        (_, false) => " direction=\"down\"",
    };
    let number = note
        .arpeggio_number
        .map_or_else(String::new, |n| format!(" number=\"{n}\""));
    xml.push_str(&format!("          <arpeggiate{direction}{number}/>\n"));
}

/// Write an authored `<time>` the meter fields cannot express.
pub(super) fn push_time_display(
    xml: &mut String,
    display: &acorde_core::TimeDisplay,
    hidden: &str,
) {
    let symbol = display
        .symbol
        .as_deref()
        .map_or_else(String::new, |symbol| {
            format!(" symbol=\"{}\"", escape_xml(symbol))
        });
    xml.push_str(&format!("        <time{symbol}{hidden}>\n"));
    if display.senza_misura {
        xml.push_str("          <senza-misura/>\n");
    } else {
        for (beats, beat_type) in &display.parts {
            xml.push_str(&format!(
                "          <beats>{}</beats>\n          <beat-type>{}</beat-type>\n",
                escape_xml(beats),
                escape_xml(beat_type)
            ));
        }
    }
    xml.push_str("        </time>\n");
}

/// The direction-type content of a text: its `<words>`, one per authored run, or the
/// `<other-dynamics>` it was written as.
pub(super) fn text_element(styled: Option<&acorde_core::StyledText>, text: &str) -> String {
    if styled.is_some_and(|styled| styled.other_dynamics) {
        return format!(
            "<dynamics{}><other-dynamics>{}</other-dynamics></dynamics>",
            styled_text_position_attrs(styled),
            escape_xml(text)
        );
    }
    let attrs = styled_text_position_attrs(styled);
    match styled.filter(|styled| {
        !styled.runs.is_empty() && (styled.runs.join(" ") == text || styled.runs.concat() == text)
    }) {
        Some(styled) => styled
            .runs
            .iter()
            .map(|run| format!("<words{attrs}>{}</words>", escape_xml(run)))
            .collect(),
        None => format!("<words{attrs}>{}</words>", escape_xml(text)),
    }
}

/// The clefs to write inside the bar: its changes, and those that only repeat the clef in effect.
pub(super) fn clef_changes(measure: &acorde_core::Measure) -> Vec<acorde_core::MidMeasureClef> {
    let mut changes = measure.mid_clefs.clone();
    changes.extend(measure.repeated_clefs.iter().filter_map(|repeat| {
        Some(acorde_core::MidMeasureClef {
            offset: acorde_core::MeasureLength::from_beats(repeat.position_beats)?,
            clef: repeat.clef.clone(),
        })
    }));
    changes.sort_by(|a, b| {
        let beats = |change: &acorde_core::MidMeasureClef| change.offset.beats().unwrap_or(0.0);
        beats(a).total_cmp(&beats(b))
    });
    changes
}

/// Write the repeated clefs that stand at the bar's start.
pub(super) fn push_repeated_opening_clefs(
    xml: &mut String,
    measure: &acorde_core::Measure,
    staff_number: usize,
) {
    for repeat in &measure.repeated_clefs {
        if repeat.position_beats == 0.0 {
            xml.push_str("      <attributes>\n");
            xml.push_str(&musicxml_clef(Some(staff_number), &repeat.clef, None));
            xml.push_str("      </attributes>\n");
        }
    }
}
