//! Slurs, hairpins and other marks spanning several notes.
use super::*;

/// MuseScore spanner markup to write around one note: voice-level line starts before it,
/// chord-level slur ends and starts inside its `<Chord>`, voice-level line ends after it.
#[derive(Default)]
pub(super) struct SpanMarks {
    pub(super) before: String,
    pub(super) inside: String,
    pub(super) after: String,
    /// Note-level spanners (glissandos), written in the chord's first `<Note>`.
    pub(super) note: String,
    /// A trill line starts here: its spanner draws the "tr", so the ornament is not repeated.
    pub(super) trill_line: bool,
}

/// A note of a staff by (measure, voice, note index), and a point by (measure, beats in it).
pub(super) type NoteKey = (usize, usize, usize);
pub(super) type StaffPoint = (usize, f64);
/// A line waiting for its end: where it starts and its opening markup.
pub(super) type OpenLine = (NoteKey, StaffPoint, String);

/// A MuseScore `<location>` from one point of a staff to another: the change in measure
/// index and in position within the measure (whole-note fractions, possibly negative).
pub(super) fn mscx_location(from: (usize, f64), to: (usize, f64)) -> String {
    let mut location = String::from("<location>");
    let measures = to.0 as i64 - from.0 as i64;
    if measures != 0 {
        let _ = write!(location, "<measures>{measures}</measures>");
    }
    let beats = to.1 - from.1;
    if let Some(length) = acorde_core::MeasureLength::from_beats(beats.abs()) {
        let sign = if beats < 0.0 { "-" } else { "" };
        let _ = write!(
            location,
            "<fractions>{sign}{}/{}</fractions>",
            length.numerator, length.denominator
        );
    }
    location.push_str("</location>");
    location
}

/// Pair each voice's slur, hairpin, pedal and ottava flags (as layout does) and place their
/// MuseScore spanner markup. Slurs are chord-level from the first to the last chord; lines
/// run from their first note's start to their last note's end, at voice level.
pub(super) fn staff_span_marks(
    staff: &Staff,
    score: &Score,
    slur_index: &SlurEmissionIndex,
    part: usize,
    staff_index: usize,
) -> std::collections::HashMap<NoteKey, SpanMarks> {
    use std::collections::{HashMap, HashSet};
    let mut marks: HashMap<NoteKey, SpanMarks> = HashMap::new();
    let mut typed_starts = HashSet::new();
    let mut typed_ends = HashSet::new();
    for span in score.spanners.iter().filter(|s| {
        s.kind == acorde_core::NotationSpannerKind::Slur
            && s.start.part == part
            && s.end.part == part
            && (s.start.staff == staff_index || s.end.staff == staff_index)
            && (s.start.staff != s.end.staff || s.start.voice != s.end.voice)
            && can_emit_cross_staff_or_voice_slur(score, s, slur_index)
    }) {
        let (Some(start_time), Some(end_time)) =
            (slur_index.onset(&span.start), slur_index.onset(&span.end))
        else {
            continue;
        };
        let start = (span.start.measure, start_time);
        let end = (span.end.measure, end_time);
        let start_key = (span.start.measure, span.start.voice, span.start.note);
        let end_key = (span.end.measure, span.end.voice, span.end.note);
        let voice_delta = span.end.voice as i64 - span.start.voice as i64;
        let staff_delta = span.end.staff as i64 - span.start.staff as i64;
        // MuseScore Location::toRelative computes staff and voice deltas independently.
        let location = |from, to, voices, staves| {
            let mut delta = String::new();
            if staves != 0 {
                let _ = write!(delta, "<staves>{staves}</staves>");
            }
            if voices != 0 {
                let _ = write!(delta, "<voices>{voices}</voices>");
            }
            mscx_location(from, to).replace("</location>", &format!("{delta}</location>"))
        };
        if span.start.staff == staff_index {
            let _ = write!(
                marks.entry(start_key).or_default().inside,
                "<Spanner type=\"Slur\"><Slur>{}</Slur><next>{}</next></Spanner>",
                match span.placement.as_deref() {
                    Some("above") => "<up>up</up>",
                    Some("below") => "<up>down</up>",
                    _ => "",
                },
                location(start, end, voice_delta, staff_delta)
            );
            typed_starts.insert(start_key);
        }
        if span.end.staff == staff_index {
            let _ = write!(
                marks.entry(end_key).or_default().inside,
                "<Spanner type=\"Slur\"><prev>{}</prev></Spanner>",
                location(end, start, -voice_delta, -staff_delta)
            );
            typed_ends.insert(end_key);
        }
    }
    // The length of each bar: its longest voice.
    let bar_beats: Vec<f64> = staff
        .measures
        .iter()
        .map(|measure| {
            measure
                .voices
                .iter()
                .map(|voice| voice.iter().map(Note::beats).sum::<f64>())
                .fold(0.0, f64::max)
        })
        .collect();
    // A point at a bar's end is the next bar's start.
    let normalize = |(measure, beats): (usize, f64)| {
        if bar_beats
            .get(measure)
            .is_some_and(|&length| beats >= length - 1e-9)
            && measure + 1 < bar_beats.len()
        {
            (measure + 1, 0.0)
        } else {
            (measure, beats)
        }
    };
    for voice_index in 0..4 {
        // (note key, start point) of the open span of each kind.
        let mut open_slur: Option<(NoteKey, StaffPoint)> = None;
        let mut open_glissando: Option<(NoteKey, StaffPoint)> = None;
        let mut open_lines: [Option<OpenLine>; 4] = [None, None, None, None];
        for (measure_index, measure) in staff.measures.iter().enumerate() {
            let mut beats = 0.0;
            for (note_index, note) in measure.voices[voice_index].iter().enumerate() {
                let key = (measure_index, voice_index, note_index);
                let onset = (measure_index, beats);
                let end = normalize((measure_index, beats + note.beats()));
                if note.slur_end
                    && !typed_ends.contains(&key)
                    && let Some((start_key, start)) = open_slur.take()
                {
                    let location = mscx_location(start, onset);
                    let back = mscx_location(onset, start);
                    let _ = write!(
                        marks.entry(start_key).or_default().inside,
                        "<Spanner type=\"Slur\"><Slur></Slur><next>{location}</next></Spanner>"
                    );
                    let _ = write!(
                        marks.entry(key).or_default().inside,
                        "<Spanner type=\"Slur\"><prev>{back}</prev></Spanner>"
                    );
                }
                if note.slur_start && !note.is_rest && !typed_starts.contains(&key) {
                    open_slur = Some((key, onset));
                }
                // Glissandos run from one note to another, held in their `<Note>`s.
                if note.glissando_end
                    && !note.is_rest
                    && let Some((start_key, start)) = open_glissando.take()
                {
                    let location = mscx_location(start, onset);
                    let back = mscx_location(onset, start);
                    let _ = write!(
                        marks.entry(start_key).or_default().note,
                        "<Spanner type=\"Glissando\"><Glissando><subtype>0</subtype></Glissando><next>{location}</next></Spanner>"
                    );
                    let _ = write!(
                        marks.entry(key).or_default().note,
                        "<Spanner type=\"Glissando\"><prev>{back}</prev></Spanner>"
                    );
                }
                if note.glissando_start && !note.is_rest {
                    open_glissando = Some((key, onset));
                }
                let lines: [(bool, Option<String>, bool); 4] = [
                    (
                        true,
                        note.hairpin_start.map(|kind| {
                            let subtype = match kind {
                                acorde_core::HairpinKind::Crescendo => 0,
                                acorde_core::HairpinKind::Decrescendo => 1,
                            };
                            let placement = match note.hairpin_above {
                                Some(true) => "<placement>above</placement>",
                                Some(false) => "<placement>below</placement>",
                                None => "",
                            };
                            format!("<HairPin><subtype>{subtype}</subtype>{placement}</HairPin>")
                        }),
                        note.hairpin_end,
                    ),
                    (
                        true,
                        note.pedal_start.then(|| "<Pedal></Pedal>".to_string()),
                        note.pedal_end,
                    ),
                    (
                        true,
                        note.ottava_start.map(|kind| {
                            let subtype = match kind {
                                acorde_core::OttavaKind::Va8 => "8va",
                                acorde_core::OttavaKind::Vb8 => "8vb",
                                acorde_core::OttavaKind::Ma15 => "15ma",
                                acorde_core::OttavaKind::Mb15 => "15mb",
                                _ => "8va",
                            };
                            format!("<Ottava><subtype>{subtype}</subtype></Ottava>")
                        }),
                        note.ottava_end,
                    ),
                    (
                        true,
                        note.trill_line_start
                            .then(|| "<Trill><subtype>trill</subtype></Trill>".to_string()),
                        note.trill_line_end,
                    ),
                ];
                for (slot, (_, start_body, ends)) in lines.into_iter().enumerate() {
                    let kind = ["HairPin", "Pedal", "Ottava", "Trill"][slot];
                    // A note can end one line and start the next: close the earlier first.
                    let closes_earlier = ends && open_lines[slot].is_some();
                    let close =
                        |open: Option<OpenLine>, marks: &mut HashMap<NoteKey, SpanMarks>| {
                            if let Some((start_key, start, body)) = open {
                                let location = mscx_location(start, end);
                                let back = mscx_location(end, start);
                                let start_marks = marks.entry(start_key).or_default();
                                let _ = write!(
                                    start_marks.before,
                                    "<Spanner type=\"{kind}\">{body}<next>{location}</next></Spanner>"
                                );
                                start_marks.trill_line |= kind == "Trill";
                                let _ = write!(
                                    marks.entry(key).or_default().after,
                                    "<Spanner type=\"{kind}\"><prev>{back}</prev></Spanner>"
                                );
                            }
                        };
                    if closes_earlier {
                        close(open_lines[slot].take(), &mut marks);
                    }
                    if let Some(body) = start_body {
                        open_lines[slot] = Some((key, onset, body));
                    }
                    if ends && !closes_earlier {
                        close(open_lines[slot].take(), &mut marks);
                    }
                }
                beats += note.beats();
            }
        }
    }
    marks
}
