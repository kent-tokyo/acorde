use super::initial_mix_controller;
use crate::Error;
use acorde_core::{
    AccidentalDisplay, Articulation, Barline, BeamState, BellowsDirection, Duration,
    GuitarTechnique, HairpinKind, HarpPedalPosition, NotationSpanner, NotationSpannerKind, Note,
    NoteAddr, NoteHead, PartGroup, PartGroupSymbol, Score, TextStyle, TimeSignature, compute_beams,
};

mod notes;
use notes::*;
mod harmony;
mod helpers;
mod note_body;
mod note_directions;
use helpers::*;
mod header;
use header::*;
mod attributes;
use attributes::*;
mod directions;
use directions::*;
mod measures;
use measures::*;

/// Ticks per quarter note, unless a tuplet needs more to be written exactly.
const BASE_DIVISIONS: u32 = 480;
/// The largest number of ticks a quarter is split into for unusual tuplets.
const MAX_DIVISIONS: u32 = BASE_DIVISIONS * 7 * 9 * 11 * 13;

thread_local! {
    static DIVISIONS: std::cell::Cell<u32> = const { std::cell::Cell::new(BASE_DIVISIONS) };
}

/// The ticks per quarter note of the export in progress.
fn divisions() -> u32 {
    DIVISIONS.get()
}

/// The ticks per quarter note that write every tuplet of `score` exactly: a septuplet or a
/// nonuplet does not divide 480.
fn divisions_for(score: &Score) -> u32 {
    fn gcd(a: u32, b: u32) -> u32 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .flat_map(|staff| &staff.measures)
        .flat_map(|measure| &measure.voices)
        .flatten()
        .filter_map(|note| note.tuplet.as_ref())
        .map(|tuplet| u32::from(tuplet.actual_notes))
        .filter(|&actual| actual > 0 && !BASE_DIVISIONS.is_multiple_of(actual))
        .fold(BASE_DIVISIONS, |ticks, actual| {
            let needed = ticks / gcd(ticks, actual) * actual;
            if needed > MAX_DIVISIONS {
                ticks
            } else {
                needed
            }
        })
}

/// Export authored beam states without adding default visual grouping.
pub fn serialize_musicxml(score: &Score) -> Result<String, Error> {
    serialize_musicxml_inner(score, false)
}

/// Add beat-based beams to voices without authored beams for readers that do not auto-beam.
/// This changes the MusicXML's explicit beam state and should be used only for display exports.
pub fn serialize_musicxml_with_auto_beams(score: &Score) -> Result<String, Error> {
    serialize_musicxml_inner(score, true)
}

/// One bar of one part, described by its first staff.
#[derive(Clone, Copy)]
struct Bar<'a> {
    score: &'a Score,
    pi: usize,
    part: &'a acorde_core::Part,
    staff: &'a acorde_core::Staff,
    i: usize,
    measure: &'a acorde_core::Measure,
}

/// The first part with a marked tempo in its opening bar, with that tempo and bar.
type OpeningMark<'a> = Option<(usize, Option<u16>, &'a acorde_core::Measure)>;

fn serialize_musicxml_inner(
    score: &Score,
    auto_beam_unmarked_voices: bool,
) -> Result<String, Error> {
    DIVISIONS.set(divisions_for(score));
    let spanner_index = SpannerIndex::new(score);
    check_exportable(score)?;
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<score-partwise version=\"4.0\">\n");
    push_header(&mut xml, score);
    let part_ids = musicxml_part_ids(&score.parts);
    push_part_list(&mut xml, score, &part_ids);

    let opening_mark = score
        .parts
        .iter()
        .enumerate()
        .find_map(|(part_index, part)| {
            let measure = part.staves.first()?.measures.first()?;
            (measure.tempo.is_some() || measure.metronome_mark.is_some()).then_some((
                part_index,
                measure.tempo,
                measure,
            ))
        });

    for (pi, part) in score.parts.iter().enumerate() {
        xml.push_str(&format!("  <part id=\"{}\">\n", escape_xml(&part_ids[pi])));
        let staff = match part.staves.first() {
            Some(s) => s,
            None => {
                xml.push_str("  </part>\n");
                continue;
            }
        };
        let mut serial_time = score.settings.time_signature.clone();
        for (i, measure) in staff.measures.iter().enumerate() {
            if let Some(time) = &measure.time_sig {
                serial_time = time.clone();
            }
            let measure_time = &serial_time;
            let bar_ticks = time_signature_ticks(measure_time).unwrap_or(divisions() * 4);
            let measure_ticks = measure
                .actual_length
                .and_then(measure_length_ticks)
                .unwrap_or(bar_ticks);
            // A shortened first bar is a pickup: MusicXML marks it as not counted.
            let implicit = if i == 0 && measure_ticks < bar_ticks {
                " implicit=\"yes\""
            } else {
                ""
            };
            xml.push_str(&format!(
                "    <measure number=\"{}\"{implicit}>\n",
                measure.number
            ));

            let bar = Bar {
                score,
                pi,
                part,
                staff,
                i,
                measure,
            };
            push_measure_start(&mut xml, &bar);
            push_attributes(&mut xml, &bar, measure_time, opening_mark);
            push_directions(&mut xml, &bar, opening_mark)?;
            let options = NoteExportOptions {
                measure_ticks,
                auto_beam_unmarked_voices,
                spanner_index: &spanner_index,
            };
            push_staves(&mut xml, &bar, options)?;
            push_right_barline(&mut xml, measure);
            xml.push_str("    </measure>\n");
        }
        xml.push_str("  </part>\n");
    }
    xml.push_str("</score-partwise>\n");
    Ok(xml)
}

#[cfg(test)]
mod tests;

/// Register symbols and bellows marks, each as a direction offset to its beat.
fn serialize_accordion_directions(xml: &mut String, measure: &acorde_core::Measure, staff: usize) {
    let direction = |xml: &mut String, beats: f64, above: Option<bool>, body: &str| {
        if !beats.is_finite() || beats < 0.0 {
            return;
        }
        let placement = match above {
            Some(true) => " placement=\"above\"",
            Some(false) => " placement=\"below\"",
            None => "",
        };
        let offset = (beats * f64::from(divisions())).round() as u64;
        xml.push_str(&format!(
            "      <direction{placement}><direction-type>{body}</direction-type><offset>{offset}</offset><staff>{staff}</staff></direction>\n"
        ));
    };
    for registration in &measure.accordion_registrations {
        let mut body = String::from("<accordion-registration>");
        if registration.high {
            body.push_str("<accordion-high/>");
        }
        if registration.middle > 0 {
            let dots = registration.middle.min(3);
            body.push_str(&format!("<accordion-middle>{dots}</accordion-middle>"));
        }
        if registration.low {
            body.push_str("<accordion-low/>");
        }
        body.push_str("</accordion-registration>");
        direction(xml, registration.position_beats, registration.above, &body);
    }
    for mark in &measure.bellows_marks {
        let body = match mark.direction {
            BellowsDirection::Open => "<other-direction smufl=\"accdnPull\"/>".to_string(),
            BellowsDirection::Close => "<other-direction smufl=\"accdnPush\"/>".to_string(),
            _ => format!(
                "<other-direction>{}</other-direction>",
                crate::musicxml::parser::BELLOWS_CHANGE_TEXT
            ),
        };
        direction(xml, mark.position_beats, mark.above, &body);
    }
}
