use super::*;
use std::collections::BTreeMap;

use super::note_body::NoteParts;
use super::note_directions::*;

#[derive(Clone, Copy)]
pub(super) struct NoteExportOptions<'a> {
    pub(super) measure_ticks: u32,
    pub(super) auto_beam_unmarked_voices: bool,
    pub(super) spanner_index: &'a SpannerIndex<'a>,
}

pub(super) fn serialize_note(
    xml: &mut String,
    note: &Note,
    voice_number: u32,
    staff_number: usize,
    options: NoteExportOptions<'_>,
    score: &Score,
    address: &NoteAddr,
) {
    let NoteExportOptions {
        measure_ticks,
        auto_beam_unmarked_voices,
        spanner_index,
    } = options;
    let tab_lines = score
        .parts
        .get(address.part)
        .and_then(|part| part.staves.get(address.staff))
        .and_then(|staff| staff.tablature.as_ref())
        .map(|tab| tab.lines);
    let musicxml_tab_string = |string: u8| {
        score
            .parts
            .get(address.part)
            .and_then(|part| part.staves.get(address.staff))
            .and_then(|staff| staff.tablature.as_ref())
            .and_then(|tab| (string != 0 && string <= tab.lines).then_some(tab.lines + 1 - string))
            .unwrap_or(string)
    };
    let typed_spanners = spanner_index.at(address);
    // Direction spanners start before their first note and stop after their last one (after
    // its chord members), where MusicXML import reads them back.
    serialize_typed_direction_spanners(xml, score, typed_spanners, address, "start");
    let timed_pedal_here = |down| {
        score
            .parts
            .get(address.part)
            .and_then(|part| part.staves.get(address.staff))
            .and_then(|staff| staff.measures.get(address.measure))
            .and_then(|measure| {
                measure
                    .voices
                    .get(address.voice)
                    .map(|voice| (measure, voice))
            })
            .is_some_and(|(measure, voice)| {
                let onset: f64 = voice.iter().take(address.note).map(Note::beats).sum();
                measure
                    .timed_pedals
                    .iter()
                    .any(|pedal| pedal.down == down && (pedal.position_beats - onset).abs() < 1e-9)
            })
    };

    push_note_starts(
        xml,
        note,
        staff_number,
        timed_pedal_here(true),
        typed_spanners,
    );

    let lone = score
        .parts
        .get(address.part)
        .and_then(|part| part.staves.get(address.staff))
        .and_then(|staff| staff.measures.get(address.measure))
        .and_then(|measure| measure.voices.get(address.voice))
        .is_some_and(|voice| voice.len() == 1);
    let (dur_ticks, duration_type, dot_count, is_measure_rest) =
        serialized_note_timing(note, measure_ticks, lone);

    let voice_notes = score
        .parts
        .get(address.part)
        .and_then(|part| part.staves.get(address.staff))
        .and_then(|staff| staff.measures.get(address.measure))
        .map(|measure| {
            (
                measure.voices.get(address.voice).map(Vec::as_slice),
                measure
                    .time_sig
                    .clone()
                    .unwrap_or_else(|| score.settings.time_signature.clone()),
            )
        });
    // Preserve authored beam states by default. Display exports may add beat grouping when
    // the whole voice is unmarked, for readers that do not auto-beam.
    let beam = voice_notes.as_ref().and_then(|(voice, time)| {
        let voice = (*voice)?;
        let state = if auto_beam_unmarked_voices
            && voice
                .iter()
                .all(|note| note.beam == BeamState::None && !note.explicit_unbeamed)
        {
            compute_beams(voice, time).get(address.note).copied()?
        } else {
            voice.get(address.note)?.beam
        };
        beam_value(state)
    });
    let tuplet_marks =
        voice_notes
            .as_ref()
            .and_then(|(voice, _)| *voice)
            .map_or((false, false), |voice| {
                crate::tuplet_groups(voice).iter().fold(
                    (false, false),
                    |(start, stop), &(first, last)| {
                        (start || first == address.note, stop || last == address.note)
                    },
                )
            });

    let staff_element = match &note.cross_staff {
        Some(cross) => format!(
            "        <staff>{}</staff>\n",
            cross.target_staff.saturating_add(1)
        ),
        None => format!("        <staff>{staff_number}</staff>\n"),
    };

    let parts = NoteParts {
        note,
        voice_number,
        staff_element,
        dur_ticks,
        duration_type,
        dot_count,
        is_measure_rest,
        beam,
        tuplet_marks,
        typed_spanners,
        address,
        tab_lines,
    };
    if note.is_rest {
        parts.push_rest(xml);
    } else if let Some(pitch) = note.pitches.first() {
        parts.push_pitched(xml, pitch, musicxml_tab_string);
    }

    serialize_typed_direction_spanners(xml, score, typed_spanners, address, "stop");
    push_note_stops(
        xml,
        note,
        staff_number,
        timed_pedal_here(false),
        typed_spanners,
    );
}

pub(super) fn beam_value(state: BeamState) -> Option<&'static str> {
    match state {
        BeamState::Begin => Some("begin"),
        BeamState::Continue => Some("continue"),
        BeamState::End => Some("end"),
        BeamState::ForwardHook => Some("forward hook"),
        BeamState::BackwardHook => Some("backward hook"),
        _ => None,
    }
}

/// The typed spanners that start or end on each note, in score order, built once
/// so that writing a note does not search every spanner of the score.
pub(super) struct SpannerIndex<'a>(BTreeMap<[usize; 5], Vec<&'a NotationSpanner>>);

impl<'a> SpannerIndex<'a> {
    pub(super) fn new(score: &'a Score) -> Self {
        let key = |a: &NoteAddr| [a.part, a.staff, a.measure, a.voice, a.note];
        let mut map: BTreeMap<[usize; 5], Vec<&NotationSpanner>> = BTreeMap::new();
        for spanner in &score.spanners {
            map.entry(key(&spanner.start)).or_default().push(spanner);
            if spanner.end != spanner.start {
                map.entry(key(&spanner.end)).or_default().push(spanner);
            }
        }
        Self(map)
    }

    fn at(&self, a: &NoteAddr) -> &[&'a NotationSpanner] {
        self.0
            .get(&[a.part, a.staff, a.measure, a.voice, a.note])
            .map_or(&[], Vec::as_slice)
    }
}
