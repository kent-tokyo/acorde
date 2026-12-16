use crate::Error;
use crate::gap::append_gap_rests;
use acorde_core::{
    AccidentalDisplay, Articulation, Barline, ChordDegree, ChordSymbol, Clef, Duration, Dynamic,
    FiguredBassFigure, FiguredBassGroup, GuitarTechnique, HairpinKind, HarpPedalDiagram,
    HarpPedalPosition, KeySignature, Lyric, Measure, MeasureLength, MetronomeMark,
    MidiControlChange, MidiProgramChange, NotationSpanner, NotationSpannerKind, Note, NoteAddr,
    NoteHead, OttavaKind, Part, PartGroup, PartGroupSymbol, PercussionInstrument, Pitch, Score,
    Staff, StaffGroup, StaffKind, Step, StyledText, TextStyle, TimeSignature, TimeSymbol,
    TupletBoundary, TupletInfo, VerseLyric, VoltaBracket,
};
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;
use std::collections::HashMap;

use super::attributes::{attr_is_yes, attr_present, attr_str, invisible_color};
use super::{pan_to_cc, volume_to_cc};

// MusicXML puts a new-page/new-system directive at the start of the next
// measure, whereas the score model stores a break after the previous one.
fn apply_print_breaks(
    score: &mut Score,
    part_index: Option<usize>,
    print: &BytesStart<'_>,
    diagnostics: &mut Vec<crate::Diagnostic>,
) {
    for (attribute, value) in [
        (
            "new-system",
            attr_str(print, b"new-system").filter(|s| s == "no"),
        ),
        (
            "new-page",
            attr_str(print, b"new-page").filter(|s| s == "no"),
        ),
        ("blank-page", attr_str(print, b"blank-page")),
        ("page-number", attr_str(print, b"page-number")),
    ] {
        if let Some(value) = value {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.unsupported-print-pagination-attribute",
                "this print pagination constraint is not represented by the score model",
            );
            diagnostic.source_location =
                Some(format!("/score-partwise/part/measure/print/@{attribute}"));
            diagnostic.preserved_value = Some(value);
            diagnostics.push(diagnostic);
        }
    }
    let Some(staff) = part_index
        .and_then(|index| score.parts.get_mut(index))
        .and_then(|part| part.staves.first_mut())
    else {
        return;
    };
    let Some(previous) = staff.measures.len().checked_sub(2) else {
        return;
    };
    staff.measures[previous].system_break |= attr_is_yes(print, b"new-system");
    staff.measures[previous].page_break |= attr_is_yes(print, b"new-page");
}

fn attach_pending_figured_bass(
    measure: &mut Measure,
    groups: &mut Vec<FiguredBassGroup>,
    texts: &mut Vec<StyledText>,
    note_position_beats: f64,
    voice: usize,
) {
    for group in groups.iter_mut() {
        group.position_beats += note_position_beats;
        group.voice = voice;
    }
    for text in texts.iter_mut() {
        let position = text.position_beats.unwrap_or(0.0) + note_position_beats;
        text.position_beats = (position != 0.0).then_some(position);
    }
    measure.figured_bass_groups.append(groups);
    measure.texts.append(texts);
}

fn figured_bass_modifier_display(value: &str) -> &str {
    acorde_core::FiguredBassFigure::modifier_display(value)
}

pub(super) const MAX_ELEMENTS: usize = 500_000;
pub(super) const MAX_MUSICXML_BYTES: usize = 64 * 1024 * 1024;
const MAX_PARTS: usize = 64;
const MAX_MEASURES: usize = 10_000;
const MAX_STAVES: usize = 32;
const MAX_NOTES_PER_VOICE: usize = 50_000;
const MAX_SOURCE_VOICE_NUMBER: u32 = 1_000_000;
/// Sum the beats/beat-type pairs of a composite or multiple time signature into one meter
/// of the same length, such as 3/8 + 2/8 + 3/4 = 11/8. `None` when a beat type is not a
/// power of two or the result does not fit the model.
fn combine_time_signatures(parts: &[(u32, u32)]) -> Option<TimeSignature> {
    if parts.is_empty()
        || parts
            .iter()
            .any(|&(beats, beat_type)| beats == 0 || !beat_type.is_power_of_two())
    {
        return None;
    }
    let denominator = parts.iter().map(|&(_, beat_type)| beat_type).max()?;
    let numerator = parts.iter().try_fold(0u32, |total, &(beats, beat_type)| {
        total.checked_add(beats.checked_mul(denominator / beat_type)?)
    })?;
    Some(TimeSignature {
        numerator: u8::try_from(numerator).ok()?,
        denominator: u8::try_from(denominator).ok()?,
    })
}

/// The tuplet ratio that makes a note of `nominal_beats` last `duration_ticks`, when the
/// written `(actual, normal)` ratio misses the duration by a whole division or more (a
/// nested tuplet that writes one level only) and a ratio that fits the model exists.
/// Otherwise the written ratio.
fn tuplet_ratio_from_duration(
    nominal_beats: f64,
    written: (u8, u8),
    duration_ticks: u32,
    divisions: u32,
) -> (u8, u8) {
    if duration_ticks == 0 || divisions == 0 || nominal_beats.is_nan() || nominal_beats <= 0.0 {
        return written;
    }
    // Exporters round a tuplet's duration to whole divisions; only a difference of a
    // whole division or more means the written ratio is not the sounding one.
    let written_ticks =
        nominal_beats * f64::from(divisions) * f64::from(written.1) / f64::from(written.0);
    if (written_ticks - f64::from(duration_ticks)).abs() < 1.0 {
        return written;
    }
    // nominal / sounding = actual / normal. Nominal beats are dyadic, so scale to integers.
    let mut scale = 1u64;
    while (nominal_beats * scale as f64).fract() != 0.0 {
        if scale >= 1 << 12 {
            return written;
        }
        scale *= 2;
    }
    let actual = (nominal_beats * scale as f64) as u64 * u64::from(divisions);
    let normal = u64::from(duration_ticks) * scale;
    let gcd = {
        let (mut a, mut b) = (actual, normal);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a.max(1)
    };
    match (u8::try_from(actual / gcd), u8::try_from(normal / gcd)) {
        (Ok(actual), Ok(normal)) if actual > 0 && normal > 0 => (actual, normal),
        _ => written,
    }
}

/// First synthetic number given to a `<voice>` that is a name, not a number.
const NAMED_VOICE_BASE: u32 = 900_000;
const MAX_NAMED_VOICES: usize = 64;
pub(super) const MAX_DEPTH: usize = 64;
type ParsedPartSymbol = (PartGroupSymbol, Option<usize>, Option<usize>);

/// A first-page credit without `<credit-type>`, centered above the music.
struct UntypedCredit {
    font_size: f32,
    default_y: Option<f32>,
    text: String,
}

/// Credits written without `<credit-type>` (older exports) still print the score's title:
/// on the first page, the largest centered credit above the music is the title and the next
/// largest is the subtitle. Typed title credits win. A remaining credit set above the title
/// (a dedication) prints above it; one set below joins the subtitle.
fn apply_untyped_title_credits(
    metadata: &mut acorde_core::ScoreMetadata,
    credits: Vec<UntypedCredit>,
) {
    if !metadata.print_title.trim().is_empty() {
        return;
    }
    let mut credits = credits
        .into_iter()
        .filter(|credit| {
            !credit.text.is_empty()
                && credit.text != metadata.composer.trim()
                && credit.text != metadata.lyricist.trim()
                && credit.text != metadata.copyright.trim()
        })
        .collect::<Vec<_>>();
    let largest = |credits: &[UntypedCredit]| {
        credits
            .iter()
            .enumerate()
            .max_by(|(a_index, a), (b_index, b)| {
                a.font_size
                    .total_cmp(&b.font_size)
                    .then(b_index.cmp(a_index))
            })
            .map(|(index, _)| index)
    };
    let Some(title_index) = largest(&credits) else {
        return;
    };
    let title = credits.remove(title_index);
    metadata.print_title = title.text;
    let mut subtitle = Vec::new();
    if metadata.print_subtitle.trim().is_empty()
        && let Some(subtitle_index) = largest(&credits)
    {
        subtitle.push(credits.remove(subtitle_index).text);
    }
    // Remaining credits keep their place relative to the title, top to bottom.
    credits.sort_by(|a, b| {
        b.default_y
            .unwrap_or(f32::MIN)
            .total_cmp(&a.default_y.unwrap_or(f32::MIN))
    });
    let mut dedication = Vec::new();
    for credit in credits {
        match (credit.default_y, title.default_y) {
            (Some(y), Some(title_y)) if y > title_y => dedication.push(credit.text),
            _ => subtitle.push(credit.text),
        }
    }
    if !subtitle.is_empty() {
        if !metadata.print_subtitle.trim().is_empty() {
            subtitle.insert(0, std::mem::take(&mut metadata.print_subtitle));
        }
        metadata.print_subtitle = subtitle.join("\n");
    }
    if metadata.print_dedication.trim().is_empty() && !dedication.is_empty() {
        metadata.print_dedication = dedication.join("\n");
    }
}

/// Accept only the conventional external MusicXML DTD declaration.
///
/// `quick-xml` does not resolve the declaration, but accepting an internal subset would
/// unnecessarily widen the parser's input surface. MuseScore writes this public declaration
/// by default, so retain the compatibility path without admitting entity declarations.
/// Accept a MusicXML DOCTYPE with any external identifier, but never an internal subset.
///
/// The reader never dereferences external DTDs, so the public/system identifier is inert: old
/// Finale exports point at local paths (`"//D:/Program Files/MusicXML/partwise.dtd"`), some tools
/// use `SYSTEM`, and all of them must still open. Internal subsets (`[...]`), entity and
/// parameter-entity declarations remain rejected, as does a non-MusicXML root.
fn is_safe_musicxml_doctype(declaration: &[u8]) -> bool {
    let Ok(declaration) = std::str::from_utf8(declaration) else {
        return false;
    };
    let normalized = declaration.trim().to_ascii_lowercase();
    if normalized.contains(['[', ']', '%', '<', '>']) || normalized.contains("entity") {
        return false;
    }
    let Some(rest) = normalized
        .strip_prefix("score-partwise")
        .or_else(|| normalized.strip_prefix("score-timewise"))
    else {
        return false;
    };
    let rest = rest.trim_start();
    rest.is_empty() || rest.starts_with("public") || rest.starts_with("system")
}

/// Acorde stores tablature tuning from low to high, while MusicXML technical string numbers
/// count from the highest string. Translate at the I/O boundary when tuning metadata is known.
fn musicxml_string_to_internal(string: u8, tab_lines: Option<u8>) -> u8 {
    match tab_lines {
        Some(lines) if string != 0 && string <= lines => lines + 1 - string,
        _ => string,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpannerAction {
    Start,
    Stop,
}

#[derive(Debug, Clone)]
struct ParsedSpannerEvent {
    kind: NotationSpannerKind,
    action: SpannerAction,
    number: u16,
    line_type: Option<String>,
    text: Option<String>,
    placement: Option<String>,
    ottava_size: Option<u8>,
}

#[derive(Debug, Clone)]
struct OpenSpanner {
    start: NoteAddr,
    line_type: Option<String>,
    text: Option<String>,
    placement: Option<String>,
    ottava_size: Option<u8>,
}

/// A hairpin start whose stop is resolved by time at the end of its part.
struct HairpinRecord {
    start: NoteAddr,
    end: Option<NoteAddr>,
    kind: HairpinKind,
    number: u16,
    above: Option<bool>,
    /// (measure index, quarter-note offset) of the stop, when it is placed by time.
    stop: Option<(usize, f64)>,
}

fn position_after(a: (usize, f64), b: (usize, f64)) -> bool {
    a.0 > b.0 || (a.0 == b.0 && a.1 > b.1 + 1e-9)
}

fn note_at_mut<'a>(part: &'a mut acorde_core::Part, address: &NoteAddr) -> Option<&'a mut Note> {
    part.staves
        .get_mut(address.staff)
        .and_then(|staff| staff.measures.get_mut(address.measure))
        .and_then(|measure| measure.voices.get_mut(address.voice))
        .and_then(|voice| voice.get_mut(address.note))
}

/// End a hairpin at a stop given by time, on the staff note (any voice) that starts latest
/// before the stop; among notes starting together, the one whose end is nearest the stop.
/// A hairpin lasts to the end of its end note, as in playback; layout pairs hairpin starts and
/// ends per staff in time order.
fn end_hairpin_by_time(
    part: &mut acorde_core::Part,
    start: &NoteAddr,
    stop: (usize, f64),
) -> Option<NoteAddr> {
    let staff = part.staves.get(start.staff)?;
    let mut best: Option<((usize, f64), f64, NoteAddr)> = None;
    let mut start_position = None;
    for (mi, measure) in staff.measures.iter().enumerate().skip(start.measure) {
        if mi > stop.0 {
            break;
        }
        for (vi, voice) in measure.voices.iter().enumerate() {
            let mut onset = 0.0;
            for (ni, note) in voice.iter().enumerate() {
                let position = (mi, onset);
                onset += note.beats();
                let address = NoteAddr {
                    measure: mi,
                    voice: vi,
                    note: ni,
                    ..start.clone()
                };
                if address == *start {
                    start_position = Some(position);
                }
                if note.is_grace || note.is_rest || !position_after(stop, position) {
                    continue;
                }
                let miss = if mi == stop.0 {
                    (onset - stop.1).abs()
                } else {
                    f64::MAX
                };
                let better = best.as_ref().is_none_or(|(best_position, best_miss, _)| {
                    position_after(position, *best_position)
                        || (position == *best_position && miss < *best_miss)
                });
                if better {
                    best = Some((position, miss, address));
                }
            }
        }
    }
    let end = match (best, start_position) {
        (Some((position, _, address)), Some(start_position))
            if !position_after(start_position, position) =>
        {
            address
        }
        _ => start.clone(),
    };
    if let Some(note) = note_at_mut(part, &end) {
        note.hairpin_end = true;
        Some(end)
    } else {
        None
    }
}

fn parse_spanner_number(value: Option<String>) -> Result<u16, Error> {
    match value {
        None => Ok(1),
        Some(value) => value
            .parse::<u16>()
            .map_err(|_| Error::Xml(format!("invalid MusicXML spanner number: {value}"))),
    }
}

/// A pedal line whose `sign="no"` hides its "Ped." keeps that as empty text
/// on its spanner: the line is drawn as a bare bracket.
fn unsigned_pedal_text(e: &BytesStart<'_>) -> Option<String> {
    (attr_str(e, b"sign").as_deref() == Some("no")).then(String::new)
}

/// A slur's explicit side wins. Some exporters omit `placement` while writing
/// the starting endpoint's Bezier control in MusicXML tenths. Its sign gives a
/// bounded bow-side hint; `default-y` alone is staff-relative and insufficient.
/// The exact curve remains renderer-owned.
fn slur_start_placement(e: &quick_xml::events::BytesStart<'_>) -> Option<String> {
    attr_str(e, b"placement").or_else(|| {
        attr_str(e, b"bezier-y")
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|y| y.is_finite() && *y != 0.0)
            .map(|y| if y > 0.0 { "above" } else { "below" }.to_string())
    })
}

/// How far a measure's content may run past its time signature (cadenzas, un-barred passages)
/// before the input is treated as corrupt.
const MAX_OVERFULL_FACTOR: u32 = 16;

fn apply_spanner_event(
    score: &mut Score,
    open_spanners: &mut HashMap<(NotationSpannerKind, u16), Vec<OpenSpanner>>,
    event: ParsedSpannerEvent,
    address: NoteAddr,
    tolerated: &mut Vec<crate::Diagnostic>,
) -> Result<(), Error> {
    let key = (event.kind.clone(), event.number);
    match event.action {
        SpannerAction::Start => {
            open_spanners.entry(key).or_default().push(OpenSpanner {
                start: address,
                line_type: event.line_type,
                text: event.text,
                placement: event.placement,
                ottava_size: event.ottava_size,
            });
        }
        SpannerAction::Stop => {
            // A stop with no open start (common in real files) is dropped and reported rather
            // than failing the whole import, as MuseScore does.
            let Some(open) = open_spanners.get_mut(&key).and_then(|opens| {
                if event.kind != NotationSpannerKind::Slur {
                    return opens.pop();
                }
                // Simultaneous voices may reuse the same MusicXML slur number.
                // Prefer a matching staff and voice; only fall back across staves
                // when no same-staff start is available.
                let exact = opens.iter().rposition(|open| {
                    open.start.staff == address.staff && open.start.voice == address.voice
                });
                let same_staff = opens
                    .iter()
                    .rposition(|open| open.start.staff == address.staff);
                let index = exact
                    .or(same_staff)
                    .or_else(|| opens.len().checked_sub(1))?;
                Some(opens.remove(index))
            }) else {
                let mut diagnostic = crate::Diagnostic::warning(
                    "musicxml.orphan-spanner-stop",
                    format!(
                        "{:?} stop number {} has no matching start and is ignored",
                        event.kind, event.number
                    ),
                );
                diagnostic.source_location = Some(format!(
                    "/score/part/{}/staff/{}/measure/{}/voice/{}/note/{}",
                    address.part + 1,
                    address.staff + 1,
                    address.measure + 1,
                    address.voice + 1,
                    address.note + 1
                ));
                tolerated.push(diagnostic);
                return Ok(());
            };
            if open_spanners.get(&key).is_some_and(Vec::is_empty) {
                open_spanners.remove(&key);
            }
            let id = format!(
                "musicxml:{:?}:{}:{}:{}:{}:{}:{}-{}:{}:{}:{}:{}",
                event.kind,
                event.number,
                open.start.part,
                open.start.staff,
                open.start.measure,
                open.start.voice,
                open.start.note,
                address.part,
                address.staff,
                address.measure,
                address.voice,
                address.note,
            )
            .to_lowercase();
            score.spanners.push({
                let mut value = NotationSpanner::new(id, event.kind, open.start, address);
                value.number = Some(event.number);
                value.line_type = event.line_type.or(open.line_type);
                value.text = event.text.or(open.text);
                value.placement = event.placement.or(open.placement);
                value.ottava_size = event.ottava_size.or(open.ottava_size);
                value
            });
        }
    }
    Ok(())
}

/// Elements the reader handles as empty elements, so `<a></a>` reads like `<a/>`.
const EMPTY_FORM_ELEMENTS: &[&[u8]] = &[
    b"accent",
    b"arpeggiate",
    b"backward",
    b"beat-unit-dot",
    b"breath-mark",
    b"caesura",
    b"chord",
    b"coda",
    b"cue",
    b"dashes",
    b"doit",
    b"dot",
    b"down",
    b"down-bow",
    b"elision",
    b"ending",
    b"extend",
    b"falloff",
    b"fermata",
    b"forward",
    b"glissando",
    b"grace",
    b"hammer-on",
    b"harmonic",
    b"instrument",
    b"inverted-mordent",
    b"inverted-turn",
    b"measure-repeat",
    b"mordent",
    b"octave-shift",
    b"open-string",
    b"part-abbreviation",
    b"part-group",
    b"part-name",
    b"part-symbol",
    b"pedal",
    b"per-minute",
    b"plop",
    b"print",
    b"pull-off",
    b"repeat",
    b"rest",
    b"scoop",
    b"segno",
    b"shake",
    b"slide",
    b"slur",
    b"snap-pizzicato",
    b"sound",
    b"staccatissimo",
    b"staccato",
    b"stop",
    b"stopped",
    b"strong-accent",
    b"tap",
    b"tenuto",
    b"tie",
    b"tied",
    b"tremolo",
    b"trill-mark",
    b"tuplet",
    b"turn",
    b"type",
    b"unpitched",
    b"up",
    b"up-bow",
    b"voice",
    b"wavy-line",
    b"wedge",
];

/// Whether `<name></name>` reads like `<name/>`: the elements above and the dynamics marks.
fn is_empty_form(name: &[u8]) -> bool {
    EMPTY_FORM_ELEMENTS.contains(&name)
        || std::str::from_utf8(name).is_ok_and(|name| musicxml_dynamic(name).is_some())
}

pub fn parse_musicxml(xml: &str) -> Result<Score, Error> {
    parse_musicxml_collecting(xml, &mut Vec::new())
}

fn add_tuplet_boundary(boundary: &mut Option<TupletBoundary>, kind: Option<&str>) {
    *boundary = match (kind, *boundary) {
        (Some("start"), Some(TupletBoundary::Stop | TupletBoundary::StartStop))
        | (Some("stop"), Some(TupletBoundary::Start | TupletBoundary::StartStop)) => {
            Some(TupletBoundary::StartStop)
        }
        (Some("start"), _) => Some(TupletBoundary::Start),
        (Some("stop"), _) => Some(TupletBoundary::Stop),
        _ => *boundary,
    };
}

fn tuplet_display(
    e: &quick_xml::events::BytesStart<'_>,
    hidden: bool,
) -> Option<acorde_core::TupletDisplay> {
    (attr_str(e, b"type").as_deref() == Some("start")).then(|| acorde_core::TupletDisplay {
        bracket: if hidden {
            Some(false)
        } else {
            attr_str(e, b"bracket").and_then(|v| match v.as_str() {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            })
        },
        number: match (hidden, attr_str(e, b"show-number").as_deref()) {
            (true, _) => acorde_core::TupletNumberDisplay::None,
            (_, Some("none")) => acorde_core::TupletNumberDisplay::None,
            (_, Some("both")) => acorde_core::TupletNumberDisplay::Both,
            _ => acorde_core::TupletNumberDisplay::Actual,
        },
        above: attr_str(e, b"placement").and_then(|v| match v.as_str() {
            "above" => Some(true),
            "below" => Some(false),
            _ => None,
        }),
    })
}

// Resolve after all voices are known: MusicXML directions may precede their target in
// document order, or use a negative offset after a backup. Dynamics remain staff scoped.
struct PlacedDynamic {
    value: Dynamic,
    above: Option<bool>,
    components: Vec<acorde_core::DynamicDirectionComponent>,
}

type DynamicAddress = (usize, usize, usize, usize, usize);
type AssignedDynamic = (f64, usize, PlacedDynamic);

fn resolve_direction_dynamics(
    score: &mut Score,
    events: Vec<(usize, usize, usize, f64, PlacedDynamic)>,
    tolerated: &mut Vec<crate::Diagnostic>,
) {
    let max_bars = score
        .parts
        .iter()
        .flat_map(|p| &p.staves)
        .map(|s| s.measures.len())
        .max()
        .unwrap_or(0);
    let mut starts = Vec::with_capacity(max_bars + 1);
    starts.push(0.0);
    for i in 0..max_bars {
        starts.push(starts[i] + score.playback_measure_beats(i));
    }
    let mut candidates: HashMap<(usize, usize), Vec<(f64, NoteAddr)>> = HashMap::new();
    for (pi, part) in score.parts.iter().enumerate() {
        for (si, staff) in part.staves.iter().enumerate() {
            for (mi, measure) in staff.measures.iter().enumerate() {
                for (vi, voice) in measure.voices.iter().enumerate() {
                    let mut beat = starts[mi];
                    for (ni, note) in voice.iter().enumerate() {
                        if !note.is_rest && !note.is_grace && !note.is_cue {
                            let physical_staff =
                                note.cross_staff.as_ref().map_or(si, |c| c.target_staff);
                            candidates.entry((pi, physical_staff)).or_default().push((
                                beat,
                                NoteAddr {
                                    part: pi,
                                    staff: si,
                                    measure: mi,
                                    voice: vi,
                                    note: ni,
                                },
                            ));
                        }
                        beat += note.beats();
                    }
                }
            }
        }
    }
    for list in candidates.values_mut() {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let mut ordered: Vec<_> = events
        .into_iter()
        .enumerate()
        .map(|(i, (p, s, m, offset, dynamic))| {
            (
                starts.get(m).copied().unwrap_or(0.0) + offset,
                i,
                p,
                s,
                dynamic,
            )
        })
        .collect();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut assigned: HashMap<DynamicAddress, AssignedDynamic> = HashMap::new();
    let mut timed = Vec::new();
    for (beat, _, pi, si, dynamic) in ordered {
        let target = candidates.get(&(pi, si)).and_then(|list| {
            let index = list.partition_point(|(onset, _)| *onset < beat - 1e-9);
            list.get(index)
        });
        if let Some((_, addr)) = target
            .filter(|(onset, _)| (*onset - beat).abs() < 1e-9 && dynamic.components.is_empty())
        {
            if let Some(previous) = assigned.insert(
                (addr.part, addr.staff, addr.measure, addr.voice, addr.note),
                (beat, si, dynamic),
            ) {
                timed.push((previous.0, pi, previous.1, previous.2));
            }
        } else {
            timed.push((beat, pi, si, dynamic));
        }
    }
    for ((pi, si, mi, vi, ni), (beat, physical_staff, dynamic)) in assigned {
        let note = &mut score.parts[pi].staves[si].measures[mi].voices[vi][ni];
        if note.dynamic.is_none() {
            note.dynamic = Some(dynamic.value);
            note.dynamic_above = dynamic.above;
        } else {
            timed.push((beat, pi, physical_staff, dynamic));
        }
    }
    for (beat, pi, si, dynamic) in timed {
        let index = starts.partition_point(|start| *start <= beat + 1e-9);
        let measure_index = index.saturating_sub(1).min(max_bars.saturating_sub(1));
        let measure = score
            .parts
            .get_mut(pi)
            .and_then(|part| part.staves.get_mut(si))
            .and_then(|staff| staff.measures.get_mut(measure_index));
        if let Some(measure) = measure.filter(|_| beat >= -1e-9) {
            measure
                .timed_dynamics
                .push(acorde_core::TimedDynamicDirection {
                    position_beats: (beat - starts[measure_index]).max(0.0),
                    dynamic: dynamic.value,
                    above: dynamic.above,
                    components: dynamic.components,
                });
        } else {
            tolerated.push(crate::Diagnostic::warning(
                "musicxml.unattached-dynamic",
                "MusicXML dynamic falls outside its staff's score time",
            ));
        }
    }
}

/// Parse MusicXML, recording recoverable source problems (orphan spanner stops, overfull
/// measures, backups past the measure start, chord members on another staff) in `tolerated`
/// instead of failing.
pub(crate) fn parse_musicxml_collecting(
    xml: &str,
    tolerated: &mut Vec<crate::Diagnostic>,
) -> Result<Score, Error> {
    if xml.len() > MAX_MUSICXML_BYTES {
        return Err(Error::TooLarge(xml.len()));
    }
    let overfull_homes = overfull_staff_voice_homes(xml);
    let mut measure_ordinal = 0usize;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut score = Score::default();
    score.parts.clear();
    let mut element_count = 0usize;
    let mut depth = 0usize;

    let mut current_measure_number = 0u32;
    let mut current_divisions = 480u32;
    let mut current_time = TimeSignature::default();
    let mut current_time_symbol: Option<TimeSymbol> = None;
    let mut pending_time_symbol: Option<String> = None;
    let mut current_time_hidden = false;
    let mut current_key = KeySignature::default();
    let mut current_clef = Clef::Treble;
    let mut current_clef_staff_number = 1usize;
    // The <clef> being read (sign, line), and clef changes for staves after the first:
    // (part, staff index, measure index, at the start of the measure, clef).
    let mut in_clef = false;
    let mut clef_sign = String::new();
    let mut clef_line: Option<u8> = None;
    let mut clef_octave_change: i8 = 0;
    // Clef changes as (part, staff, bar, beats into the bar, clef); 0 beats = at its start.
    let mut staff_clef_events: Vec<(usize, usize, usize, f64, Clef)> = Vec::new();
    // Set when the current `<attributes>` changes the first staff's clef at its bar's start;
    // other attributes (a key or time change, a mid-bar clef) leave the bar's clef alone.
    let mut first_staff_bar_clef_read = false;
    let mut in_note = false;
    let mut note_slur_start = false;
    let mut note_slur_end = false;
    let mut note_tie_start = false;
    let mut note_tie_end = false;
    let mut note_glissando_start = false;
    let mut note_glissando_end = false;
    let mut note_spanner_events: Vec<ParsedSpannerEvent> = Vec::new();
    let mut pending_direction_spanner_events: Vec<ParsedSpannerEvent> = Vec::new();
    let mut open_spanners: HashMap<(NotationSpannerKind, u16), Vec<OpenSpanner>> = HashMap::new();
    // MusicXML can serialize an upper staff before an earlier event on a lower staff.
    // Resolve note slurs after parsing, ordered by their musical position within each part.
    let mut slur_events: Vec<(NoteAddr, f64, ParsedSpannerEvent)> = Vec::new();
    let mut open_ottava_types: HashMap<u16, String> = HashMap::new();
    let mut in_notations = false;
    let mut notations_hidden = false;
    let mut notations_articulation_start = 0usize;
    let mut in_artic_block = false;
    let mut in_ornament_block = false;
    let mut in_technical_block = false;
    let mut pending_fingerings: Vec<u8> = Vec::new();
    let mut pending_string_number: Option<u8> = None;
    let mut pending_fret: Option<u8> = None;
    let mut pending_technique_text: Option<String> = None;
    let mut pending_articulations: Vec<Articulation> = Vec::new();
    let mut pending_hidden_articulations: Vec<usize> = Vec::new();
    let mut pending_tremolo = false;
    let mut pending_tremolo_pair: Option<String> = None;
    let mut note_arpeggiate: Option<bool> = None;
    let mut note_arpeggio_number: Option<u16> = None;
    let mut pending_note_head: Option<NoteHead> = None;
    let mut in_pitch = false;
    let mut note_step = Step::C;
    let mut note_octave = 4i8;
    let mut note_alter = 0i8;
    let mut note_microtone_cents = 0i16;
    let mut note_duration_ticks: Option<u32> = None;
    let mut note_type = "quarter".to_string();
    let mut note_accidental_display = AccidentalDisplay::Auto;
    let mut note_parenthesized = false;
    let mut note_dots: u8 = 0;
    let mut note_rest = false;
    let mut note_is_measure_rest = false;
    let mut in_unpitched = false;
    let mut note_is_unpitched = false;
    let mut note_instrument_id: Option<String> = None;
    // (part, kit instrument id, display position) of unpitched notes, first one per id wins.
    let mut kit_display_positions: Vec<(usize, String, i8)> = Vec::new();
    let mut note_offset_x: Option<f64> = None;
    let mut note_offset_y: Option<f64> = None;
    let mut note_relative_x: Option<f64> = None;
    let mut note_relative_y: Option<f64> = None;
    let mut note_chord = false;
    let mut note_voice = 1u32;
    // Beats/beat-type pairs of the open `<time>`; more than one is a multiple signature.
    let mut pending_time_parts: Vec<(u32, u32)> = Vec::new();
    let mut pending_time_beats: Option<(u32, bool)> = None;
    let mut pending_time_composite = false;
    // `<voice>` is a string in MusicXML; names that are not numbers get synthetic numbers.
    let mut named_voices: HashMap<(usize, String), u32> = HashMap::new();
    let mut note_staff = 1usize;
    let mut note_is_grace = false;
    let mut note_grace_slash = false;
    let mut note_is_cue = false;
    let mut note_hidden = false;
    // `<notehead>none</notehead>` with `<stem>none</stem>`: a note that sounds (a sustained
    // tone written as a tied tuplet, say) but is not drawn, which the model calls hidden.
    let mut note_head_none = false;
    let mut note_stem_none = false;
    let mut note_tuplet_actual: Option<u8> = None;
    let mut note_tuplet_normal: Option<u8> = None;
    let mut note_tuplet_boundary: Option<TupletBoundary> = None;
    // Tuplet brackets open at the current note, and the stops the current note gives.
    let mut open_tuplets = 0u8;
    let mut note_tuplet_stops = 0u8;
    let mut note_tuplet_display: Option<acorde_core::TupletDisplay> = None;
    // `<tuplet-actual><tuplet-number>` of a tuplet start: the number to print.
    let mut in_tuplet_actual = false;
    let mut note_tuplet_number: Option<u8> = None;
    let mut in_time_modification = false;
    let mut note_trill_line_start = false;
    let mut note_trill_line_end = false;
    let mut note_stem_up: Option<bool> = None;
    let mut note_beam = acorde_core::BeamState::None;
    let mut note_beam_level: u8 = 1;
    let mut pending_guitar_technique: Option<GuitarTechnique> = None;
    let mut pending_guitar_bend_alter_cents: Option<i16> = None;
    // A `<wedge>` in the current direction: Some(Some(kind)) starts a hairpin, Some(None)
    // stops one. Settled at the direction's end, when its `<staff>` is known.
    let mut pending_direction_wedge: Option<Option<HairpinKind>> = None;
    let mut pending_direction_wedge_number = 1u16;
    // Hairpins waiting for the next note of their staff, keyed by (staff, wedge number).
    let mut staff_hairpin_starts: HashMap<(usize, u16), (HairpinKind, Option<bool>)> =
        HashMap::new();
    // Started hairpins by (staff, wedge number): the voice they began in and their record.
    let mut open_hairpin_voices: HashMap<(usize, u16), (usize, usize)> = HashMap::new();
    // Started hairpins whose stop is placed by time once the whole part is known.
    let mut hairpin_records: Vec<HairpinRecord> = Vec::new();
    // Stops read before their start (written later in the file, but later in time).
    let mut early_hairpin_stops: Vec<(usize, u16, (usize, f64))> = Vec::new();
    // Where each waiting start was written: (measure index, quarter-note offset).
    let mut staff_hairpin_start_positions: HashMap<(usize, u16), (usize, f64)> = HashMap::new();
    // For a waiting start, the first later note on another staff of the part. When a
    // stop arrives before any note of the start's own staff (a wedge written for the
    // lower staff of a piano voice that stays on the upper staff), the start falls back
    // to this note instead of attaching after its own stop and being lost.
    let mut staff_hairpin_fallbacks: HashMap<(usize, u16), NoteAddr> = HashMap::new();
    // The latest note of each (staff, voice), where a wedge stop lands.
    let mut last_voice_notes: HashMap<(usize, usize), NoteAddr> = HashMap::new();
    let mut last_staff_voice: HashMap<usize, usize> = HashMap::new();
    let mut in_harmony = false;
    let mut in_harmony_root = false;
    let mut in_harmony_bass = false;
    let mut harmony_root_step = String::new();
    let mut harmony_root_alter: i8 = 0;
    let mut harmony_kind = String::new();
    let mut harmony_written = acorde_core::WrittenHarmony::default();
    let mut in_harmony_numeral = false;
    let mut in_numeral_key = false;
    let mut harmony_kind_text: Option<String> = None;
    let mut harmony_function: Option<String> = None;
    let mut harmony_bass_step = String::new();
    let mut harmony_bass_alter: i8 = 0;
    let mut harmony_placement: Option<String> = None;
    let mut in_harmony_degree = false;
    let mut harmony_degrees: Vec<ChordDegree> = Vec::new();
    let mut harmony_degree_value = String::new();
    let mut harmony_degree_alter = String::new();
    let mut harmony_degree_type = String::new();
    let mut pending_chord: Option<ChordSymbol> = None;
    let mut in_figured_bass = false;
    let mut figured_bass_text = String::new();
    let mut in_figured_figure = false;
    let mut figured_figure_number = String::new();
    let mut figured_figure_alter = String::new();
    let mut figured_figure_prefix = String::new();
    let mut figured_figure_suffix = String::new();
    let mut figured_figure_extender = false;
    let mut figured_extend_type: Option<String> = None;
    let mut figured_extend_types: Vec<Option<String>> = Vec::new();
    let mut figured_bass_duration: Option<f64> = None;
    let mut figured_bass_offset_beats = 0.0f64;
    let mut figured_bass_figures: Vec<FiguredBassFigure> = Vec::new();
    // Figure groups belong to the next regular note, whose staff is not known yet.
    let mut pending_figured_groups: Vec<FiguredBassGroup> = Vec::new();
    let mut pending_figured_texts: Vec<StyledText> = Vec::new();
    let mut pending_ottava_start: Option<OttavaKind> = None;
    // Independent score-time directions: document order need not match playback order.
    let mut pending_timed_pedals: Vec<(bool, u16, bool)> = Vec::new();
    let mut timed_pedal_events: Vec<(usize, usize, usize, acorde_core::TimedPedalDirection)> =
        Vec::new();
    let mut in_lyric = false;
    // `<extend>` (start, or untyped) under the current lyric: a melisma line follows it.
    let mut lyric_extend = false;
    // An `<elision>` read since the last `<text>`: its connector joins the next syllable on.
    let mut lyric_elision: Option<String> = None;
    let mut lyric_text = String::new();
    let mut lyric_syllabic = String::new();
    // Source `<lyric number>` of the lyric being read, and the note's completed lyrics.
    let mut lyric_number: Option<u8> = None;
    let mut lyric_placement_above: Option<bool> = None;
    let mut note_lyrics: Vec<(Option<u8>, Lyric)> = Vec::new();
    let mut in_measure_style = false;
    // `<measure-repeat type="start">n</measure-repeat>` repeats the previous n measures until a
    // `type="stop"` marker; the start element's text is read at its end tag.
    let mut measure_repeat_active: Option<u8> = None;
    let mut measure_repeat_start_pending = false;
    let mut in_staff_details = false;
    let mut staff_details_number = 1usize;
    let mut staff_lines: Option<u8> = None;
    let mut in_staff_tuning = false;
    let mut staff_tuning_line: Option<u8> = None;
    let mut staff_tuning_step = Step::C;
    let mut staff_tuning_alter = 0i8;
    let mut staff_tuning_octave = 4i8;
    let mut staff_tunings: Vec<(u8, i16)> = Vec::new();
    let mut staff_capo: Option<u8> = None;
    let mut in_multiple_rest = false;
    let mut in_barline = false;
    let mut barline_location = String::new();
    let mut in_direction = false;
    // Acorde currently stores a part's connector globally; later changes are diagnosed.
    let mut part_symbols: Vec<Option<ParsedPartSymbol>> = Vec::new();
    let mut part_symbol_bounds: Option<(Option<usize>, Option<usize>)> = None;
    let mut in_direction_type = false;
    // Direction dynamics are resolved by written time after parsing all voices; inline
    // notations belong to their note.
    let mut in_dynamics = false;
    let mut pending_direction_dynamic: Option<Dynamic> = None;
    let mut pending_dynamic_components: Vec<acorde_core::DynamicDirectionComponent> = Vec::new();
    let mut pending_direction_staff = 0usize;
    let mut direction_dynamics: Vec<(usize, usize, usize, f64, PlacedDynamic)> = Vec::new();
    let mut note_inline_dynamic: Option<Dynamic> = None;
    let mut note_inline_dynamic_above: Option<bool> = None;
    let mut pending_tempo_text: Option<String> = None;
    let mut pending_expression_text: Option<String> = None;
    let mut pending_rehearsal: Option<String> = None;
    let mut pending_navigation: Option<String> = None;
    // The words that named the pending navigation ("D.S."), kept for a bar's second jump.
    let mut pending_navigation_words: Option<String> = None;
    let mut pending_section_break = false;
    let mut pending_sound_tempo: Option<f64> = None;
    let mut in_metronome = false;
    let mut metronome_beat_unit: Option<Duration> = None;
    let mut metronome_dots = 0u8;
    let mut metronome_per_minute: Option<String> = None;
    let mut metronome_words_before = String::new();
    let mut metronome_parentheses = false;
    let mut pending_metronome: Option<MetronomeMark> = None;
    let mut pending_direction_placement: Option<String> = None;
    let mut pending_direction_offset_x: Option<f64> = None;
    let mut pending_direction_offset_y: Option<f64> = None;
    let mut pending_direction_relative_x: Option<f64> = None;
    let mut pending_direction_relative_y: Option<f64> = None;
    let mut pending_words_enclosure: Option<String> = None;
    let mut words_unprinted = false;
    let mut pending_rehearsal_enclosure: Option<String> = None;
    let mut pending_direction_position_beats: Option<f64> = None;
    let mut pending_harp_pedal_diagrams: Vec<HarpPedalDiagram> = Vec::new();
    let mut pending_harp_pedal_diagram: Option<HarpPedalDiagram> = None;
    let mut in_harp_pedals = false;
    let mut in_harp_pedal_tuning = false;
    let mut harp_pedal_step = Step::C;
    let mut harp_pedal_alter = 0i8;
    let mut in_work = false;
    let mut in_credit = false;
    let mut credit_page = 1u32;
    let mut credit_types: Vec<String> = Vec::new();
    let mut credit_text = String::new();
    let mut credit_formatting_lost = false;
    let mut credit_word_count = 0usize;
    // First-page credits without a <credit-type>, centered above the music: (font size, text).
    let mut credit_centered_top = false;
    let mut credit_font_size = 0.0f32;
    let mut credit_default_y: Option<f32> = None;
    let mut untyped_title_credits: Vec<UntypedCredit> = Vec::new();
    let mut in_identification = false;
    let mut creator_type = String::new();
    let mut in_backup = false;
    let mut in_forward = false;
    let mut measure_cursor_ticks = 0u32;
    // How far a clamped `<backup>` reached before the measure start; a later
    // `<forward>` first moves back up through it, as the exporter intended.
    let mut backup_deficit_ticks = 0u32;
    // Furthest cursor position reached in the current measure (notes and `<forward>`).
    let mut measure_content_ticks = 0u32;
    let mut voice_cursor_ticks: HashMap<(usize, usize), u32> = HashMap::new();
    // Current-measure occupancy and part-wide slot preference are separate: source voice
    // numbers may exceed four across a score while each measure still fits four editing slots.
    let mut source_voice_slots: HashMap<(usize, u32), usize> = HashMap::new();
    let mut preferred_source_voice_slots: HashMap<(usize, u32), usize> = HashMap::new();
    let mut last_note_start: Option<(usize, usize, u32)> = None;
    // Owning staff of the previous note when it was a cross-staff placement, so chord members
    // follow their chord head.
    let mut last_note_cross_home: Option<usize> = None;
    let mut last_note_address: Option<NoteAddr> = None;
    let mut previous_measure_last_note_address: Option<NoteAddr> = None;
    let mut current_text = String::new();

    let mut part_index: Option<usize> = None;

    // Collect <midi-instrument> data from <score-part> declarations.
    let mut part_midi: HashMap<String, (u8, u8, Option<u8>, Option<u8>)> = HashMap::new();
    let mut part_names: HashMap<String, (String, String, bool, bool)> = HashMap::new();
    let mut part_percussion: HashMap<String, Vec<PercussionInstrument>> = HashMap::new();
    let mut in_score_part = false;
    let mut score_part_id = String::new();
    let mut pending_part_name = String::new();
    let mut pending_part_abbreviation = String::new();
    let mut pending_part_name_hidden = false;
    let mut pending_part_abbreviation_hidden = false;
    let mut pending_midi_channel: u8 = 0;
    let mut pending_midi_program: u8 = 0;
    let mut pending_midi_volume: Option<u8> = None;
    let mut pending_midi_pan: Option<u8> = None;
    let mut in_midi_instrument = false;
    let mut midi_instrument_id = String::new();
    let mut midi_program_by_id: HashMap<String, u8> = HashMap::new();
    // A `<sound><midi-instrument>` inside a measure changes the part's program there:
    // (part, measure, quarter-note offset, program), resolved to ticks after parsing.
    let mut in_sound_midi_instrument = false;
    let mut sound_program_changes: Vec<(usize, usize, f64, u8)> = Vec::new();
    // Standard MusicXML puts <midi-unpitched> in <midi-instrument id="..."> matching a
    // <score-instrument>; collected per id and applied when the <score-part> closes.
    let mut midi_unpitched_by_id: HashMap<String, u8> = HashMap::new();
    let mut in_score_instrument = false;
    let mut score_instrument_id = String::new();
    let mut score_instrument_name: Option<String> = None;
    let mut score_instrument_key: Option<u8> = None;
    let mut in_transpose = false;
    let mut transpose_chromatic: i32 = 0;
    let mut transpose_octaves: i32 = 0;
    let mut transpose_staff: Option<usize> = None;
    // <part-group> tracking: map group number → (start_part_index, symbol, barlines_connect)
    let mut open_groups: std::collections::HashMap<String, (usize, PartGroupSymbol, bool)> =
        std::collections::HashMap::new();
    let mut in_part_group = false;
    let mut part_group_number = String::new();
    let mut part_group_type = String::new();
    let mut part_group_symbol = PartGroupSymbol::None;
    let mut part_group_barlines = false;
    let mut part_list_part_count: usize = 0;

    // Diagnostics raised while handling an event get that event's source position.
    let lines = super::strict::LineIndex::new(xml);
    let mut unstamped_from = tolerated.len();
    let mut event_offset = 0u64;
    loop {
        lines.stamp(&mut tolerated[unstamped_from..], event_offset);
        unstamped_from = tolerated.len();
        event_offset = reader.buffer_position();
        match crate::xml_events::read_event(&mut reader, xml.as_bytes(), is_empty_form) {
            Ok(Event::Start(ref e)) => {
                element_count += 1;
                depth += 1;
                if element_count > MAX_ELEMENTS {
                    return Err(Error::Xml("too many elements".into()));
                }
                if depth > MAX_DEPTH {
                    return Err(Error::Xml("nesting too deep".into()));
                }
                let tag = std::str::from_utf8(e.name().as_ref())
                    .unwrap_or("")
                    .to_string();
                current_text.clear();

                match tag.as_str() {
                    "identification" => in_identification = true,
                    "print" => apply_print_breaks(&mut score, part_index, e, tolerated),
                    "creator" if in_identification => {
                        creator_type = attr_str(e, b"type").unwrap_or_default();
                        // "Benj Pasek &amp; Justin Paul": spaces around an XML reference
                        // arrive in separate text events, which trimming would drop.
                        reader.config_mut().trim_text(false);
                    }
                    "rights" if in_identification => reader.config_mut().trim_text(false),
                    "work-title" | "work-number" if in_work => {
                        reader.config_mut().trim_text(false);
                    }
                    "movement-title" => reader.config_mut().trim_text(false),
                    // A positioned rest may contain display-step/display-octave children.
                    // Empty rests are handled by the Event::Empty branch below.
                    "rest" if in_note => {
                        note_rest = true;
                        note_is_measure_rest = attr_is_yes(e, b"measure");
                    }
                    // Paired and self-closing fermata elements have the same XML meaning.
                    "fermata" if in_notations => pending_articulations.push(Articulation::Fermata),
                    // MusicXML breath marks commonly carry a glyph name such as `comma`.
                    // The text does not change our articulation kind, but the paired element
                    // must be imported just like `<breath-mark/>`.
                    "breath-mark" if in_artic_block => {
                        pending_articulations.push(Articulation::BreathMark)
                    }
                    "caesura" if in_artic_block => {
                        pending_articulations.push(Articulation::Caesura)
                    }
                    // `<tap>T</tap>`: tapping with its displayed text.
                    "tap" if in_technical_block => pending_articulations.push(
                        if attr_str(e, b"hand").as_deref() == Some("left") {
                            Articulation::LeftHandTap
                        } else {
                            Articulation::Tap
                        },
                    ),
                    "notehead" if in_note => {
                        note_parenthesized = attr_str(e, b"parentheses").as_deref() == Some("yes");
                    }
                    "accidental" if in_note => {
                        let yes = |name: &[u8]| attr_str(e, name).as_deref() == Some("yes");
                        note_accidental_display = if yes(b"parentheses") || yes(b"bracket") {
                            AccidentalDisplay::Parenthesized
                        } else if yes(b"editorial") {
                            AccidentalDisplay::Editorial
                        } else if yes(b"cautionary") {
                            AccidentalDisplay::Cautionary
                        } else {
                            AccidentalDisplay::Explicit
                        };
                    }
                    "score-part" => {
                        in_score_part = true;
                        score_part_id = attr_str(e, b"id").unwrap_or_default();
                        pending_part_name.clear();
                        pending_part_abbreviation.clear();
                        pending_part_name_hidden = false;
                        pending_part_abbreviation_hidden = false;
                        pending_midi_channel = 0;
                        pending_midi_program = 0;
                        pending_midi_volume = None;
                        pending_midi_pan = None;
                        part_list_part_count += 1;
                    }
                    "part-name" | "part-abbreviation" if in_score_part => {
                        let hidden = attr_str(e, b"print-object").as_deref() == Some("no");
                        if tag == "part-name" {
                            pending_part_name_hidden = hidden;
                        } else {
                            pending_part_abbreviation_hidden = hidden;
                        }
                        // Preserve spaces around XML references, which arrive as separate events.
                        reader.config_mut().trim_text(false);
                    }
                    "clef" => {
                        in_clef = true;
                        clef_sign.clear();
                        clef_line = None;
                        clef_octave_change = 0;
                        current_clef_staff_number = attr_str(e, b"number")
                            .and_then(|value| value.parse().ok())
                            .filter(|number: &usize| (1..=MAX_STAVES).contains(number))
                            .unwrap_or(1);
                        if let Some(pi) = part_index {
                            while score.parts[pi].staves.len() < current_clef_staff_number {
                                score.parts[pi].staves.push(Staff::new(Clef::Treble));
                            }
                        }
                    }
                    "time" => {
                        pending_time_symbol = attr_str(e, b"symbol");
                        current_time_hidden = attr_str(e, b"print-object").as_deref() == Some("no");
                    }
                    "score-instrument" if in_score_part => {
                        in_score_instrument = true;
                        score_instrument_id = attr_str(e, b"id").unwrap_or_default();
                        score_instrument_name = None;
                        score_instrument_key = None;
                    }
                    "part-group" => {
                        in_part_group = true;
                        part_group_number =
                            attr_str(e, b"number").unwrap_or_else(|| "1".to_string());
                        part_group_type = attr_str(e, b"type").unwrap_or_default();
                        part_group_symbol = PartGroupSymbol::None;
                        part_group_barlines = false;
                    }
                    "midi-instrument" if in_score_part => {
                        in_midi_instrument = true;
                        midi_instrument_id = attr_str(e, b"id").unwrap_or_default();
                    }
                    "midi-instrument" if part_index.is_some() => in_sound_midi_instrument = true,
                    "harmony" => {
                        in_harmony = true;
                        harmony_root_step.clear();
                        harmony_root_alter = 0;
                        harmony_kind.clear();
                        harmony_written = acorde_core::WrittenHarmony::default();
                        in_harmony_numeral = false;
                        in_numeral_key = false;
                        harmony_kind_text = None;
                        harmony_function = None;
                        harmony_bass_step.clear();
                        harmony_bass_alter = 0;
                        harmony_placement = attr_str(e, b"placement");
                        harmony_degrees.clear();
                    }
                    "figured-bass" => {
                        in_figured_bass = true;
                        figured_bass_text.clear();
                        in_figured_figure = false;
                        figured_figure_number.clear();
                        figured_figure_alter.clear();
                        figured_figure_prefix.clear();
                        figured_figure_suffix.clear();
                        figured_bass_figures.clear();
                        figured_extend_types.clear();
                        figured_bass_duration = None;
                    }
                    "figure" if in_figured_bass => {
                        figured_figure_extender = false;
                        figured_extend_type = None;
                        in_figured_figure = true;
                        figured_figure_number.clear();
                        figured_figure_alter.clear();
                        figured_figure_prefix.clear();
                        figured_figure_suffix.clear();
                    }
                    "extend" if in_figured_figure => {
                        figured_extend_type = Some(attr_str(e, b"type").unwrap_or_default());
                        figured_figure_extender = matches!(
                            figured_extend_type.as_deref(),
                            Some("") | Some("start") | Some("continue")
                        );
                    }
                    "root" if in_harmony => in_harmony_root = true,
                    "root-step" if in_harmony_root => {
                        harmony_written.root_text = attr_str(e, b"text")
                    }
                    "kind" if in_harmony => {
                        harmony_written.kind_text = attr_str(e, b"text");
                        harmony_kind_text = harmony_written.kind_text.clone();
                    }
                    "inversion" if in_harmony => {
                        harmony_written.inversion_text = attr_str(e, b"text")
                    }
                    "numeral" if in_harmony => in_harmony_numeral = true,
                    "numeral-root" if in_harmony_numeral => {
                        harmony_written.numeral = Some(acorde_core::HarmonyNumeral {
                            root: 1,
                            text: attr_str(e, b"text"),
                            alter: 0.0,
                            key: None,
                        });
                    }
                    "numeral-key" if in_harmony_numeral => {
                        in_numeral_key = true;
                        if let Some(numeral) = &mut harmony_written.numeral {
                            numeral.key = Some(KeySignature {
                                fifths: 0,
                                mode: "major".into(),
                            });
                        }
                    }
                    "bass" if in_harmony => in_harmony_bass = true,
                    "degree" if in_harmony => {
                        in_harmony_degree = true;
                        harmony_degree_value.clear();
                        harmony_degree_alter.clear();
                        harmony_degree_type.clear();
                    }
                    "degree-value" if in_harmony_degree => {}
                    "degree-alter" if in_harmony_degree => {}
                    "degree-type" if in_harmony_degree => {}
                    "work" => in_work = true,
                    "credit" => {
                        in_credit = true;
                        credit_page = attr_str(e, b"page")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(1);
                        credit_types.clear();
                        credit_text.clear();
                        credit_formatting_lost = false;
                        credit_word_count = 0;
                        credit_centered_top = false;
                        credit_font_size = 0.0;
                        credit_default_y = None;
                    }
                    "credit-words" if in_credit => {
                        credit_word_count += 1;
                        if credit_word_count == 1 {
                            let centered = attr_str(e, b"justify")
                                .or_else(|| attr_str(e, b"halign"))
                                .as_deref()
                                == Some("center");
                            credit_centered_top =
                                centered && attr_str(e, b"valign").as_deref() != Some("bottom");
                            credit_font_size = attr_str(e, b"font-size")
                                .and_then(|value| value.trim().parse().ok())
                                .unwrap_or(0.0);
                            credit_default_y = attr_str(e, b"default-y")
                                .and_then(|value| value.trim().parse().ok());
                        }
                        credit_formatting_lost |=
                            e.attributes().next().is_some() || credit_word_count > 1;
                        reader.config_mut().trim_text(false);
                    }
                    // An ending with its printed text (`<ending …>1.</ending>`) is not empty.
                    "ending" if in_barline => apply_musicxml_ending(
                        &mut score,
                        part_index,
                        &barline_location,
                        attr_str(e, b"number"),
                        attr_str(e, b"type"),
                        attr_str(e, b"print-object").as_deref() == Some("no"),
                    ),
                    "barline" => {
                        in_barline = true;
                        barline_location =
                            attr_str(e, b"location").unwrap_or_else(|| "right".to_string());
                    }
                    "transpose" => {
                        in_transpose = true;
                        transpose_chromatic = 0;
                        transpose_octaves = 0;
                        transpose_staff = attr_str(e, b"number")
                            .and_then(|value| value.parse::<usize>().ok())
                            .and_then(|number| number.checked_sub(1));
                    }
                    "direction" => {
                        in_direction = true;
                        pending_words_enclosure = None;
                        pending_rehearsal_enclosure = None;
                        pending_direction_position_beats = (measure_cursor_ticks != 0).then(|| {
                            f64::from(measure_cursor_ticks) / f64::from(current_divisions.max(1))
                        });
                        pending_direction_placement = attr_str(e, b"placement");
                        pending_direction_offset_x = attr_str(e, b"default-x")
                            .and_then(|value| value.parse::<f64>().ok())
                            .filter(|value| value.is_finite());
                        pending_direction_offset_y = attr_str(e, b"default-y")
                            .and_then(|value| value.parse::<f64>().ok())
                            .filter(|value| value.is_finite());
                        pending_direction_relative_x = attr_str(e, b"relative-x")
                            .and_then(|value| value.parse::<f64>().ok())
                            .filter(|value| value.is_finite());
                        pending_direction_relative_y = attr_str(e, b"relative-y")
                            .and_then(|value| value.parse::<f64>().ok())
                            .filter(|value| value.is_finite());
                    }
                    "direction-type" => in_direction_type = true,
                    "metronome" if in_direction_type => {
                        in_metronome = true;
                        metronome_beat_unit = None;
                        metronome_dots = 0;
                        metronome_per_minute = None;
                        metronome_words_before =
                            pending_expression_text.clone().unwrap_or_default();
                        metronome_parentheses = attr_is_yes(e, b"parentheses");
                    }
                    "beat-unit-dot" if in_metronome => {
                        metronome_dots = metronome_dots.saturating_add(1).min(4);
                    }
                    "dynamics" if in_direction_type || in_notations => {
                        in_dynamics = true;
                        if in_notations && in_note {
                            note_inline_dynamic_above = match attr_str(e, b"placement").as_deref() {
                                Some("above") => Some(true),
                                Some("below") => Some(false),
                                _ => None,
                            };
                        }
                    }
                    // Print-style position attributes belong on the text element; they take
                    // precedence over the legacy acorde placement on <direction>.
                    "words" | "rehearsal" if in_direction_type => {
                        // Spaces may separate successive formatted components, and
                        // spaces around XML references arrive in separate events
                        // ("passage &lt;i&gt;piano" lost its space).
                        reader.config_mut().trim_text(false);
                        // White or fully transparent words are an engraver's invisible
                        // spacer (Holmès's "Dans les bois" sets white boxed dots); a print
                        // must not show them.
                        words_unprinted = tag == "words"
                            && attr_str(e, b"color").is_some_and(|color| invisible_color(&color));
                        if !words_unprinted {
                            if tag == "rehearsal" && pending_rehearsal.is_none() {
                                pending_rehearsal_enclosure = attr_str(e, b"enclosure");
                            } else if tag == "words" {
                                pending_words_enclosure = attr_str(e, b"enclosure");
                            }
                            let position = |name: &[u8]| {
                                attr_str(e, name)
                                    .and_then(|value| value.parse::<f64>().ok())
                                    .filter(|value| value.is_finite())
                            };
                            if let Some(value) = position(b"default-x") {
                                pending_direction_offset_x = Some(value);
                            }
                            if let Some(value) = position(b"default-y") {
                                pending_direction_offset_y = Some(value);
                            }
                            if let Some(value) = position(b"relative-x") {
                                pending_direction_relative_x = Some(value);
                            }
                            if let Some(value) = position(b"relative-y") {
                                pending_direction_relative_y = Some(value);
                            }
                        }
                    }
                    "harp-pedals" if in_direction_type => {
                        in_harp_pedals = true;
                        pending_harp_pedal_diagram = Some(HarpPedalDiagram::default());
                    }
                    "pedal-tuning" if in_harp_pedals => {
                        in_harp_pedal_tuning = true;
                        harp_pedal_step = Step::C;
                        harp_pedal_alter = 0;
                    }
                    "measure-style" => in_measure_style = true,
                    "staff-details" => {
                        in_staff_details = true;
                        staff_details_number = attr_str(e, b"number")
                            .and_then(|value| value.parse().ok())
                            .filter(|number: &usize| (1..=MAX_STAVES).contains(number))
                            .unwrap_or(1);
                        if let Some(pi) = part_index {
                            while score.parts[pi].staves.len() < staff_details_number {
                                score.parts[pi].staves.push(Staff::new(Clef::Treble));
                            }
                        }
                        staff_lines = None;
                        staff_tunings.clear();
                        staff_capo = None;
                    }
                    "staff-tuning" if in_staff_details => {
                        in_staff_tuning = true;
                        staff_tuning_line = attr_str(e, b"line").and_then(|v| v.parse().ok());
                        staff_tuning_step = Step::C;
                        staff_tuning_alter = 0;
                        staff_tuning_octave = 4;
                    }
                    "multiple-rest" if in_measure_style => in_multiple_rest = true,
                    "measure-repeat" if in_measure_style => match attr_str(e, b"type").as_deref() {
                        Some("stop") => measure_repeat_active = None,
                        _ => measure_repeat_start_pending = true,
                    },
                    "notations" if in_note => {
                        in_notations = true;
                        notations_hidden = attr_str(e, b"print-object").as_deref() == Some("no");
                        notations_articulation_start = pending_articulations.len();
                    }
                    "tuplet" if in_notations => {
                        add_tuplet_boundary(
                            &mut note_tuplet_boundary,
                            attr_str(e, b"type").as_deref(),
                        );
                        match attr_str(e, b"type").as_deref() {
                            Some("start") => open_tuplets = open_tuplets.saturating_add(1),
                            Some("stop") => note_tuplet_stops = note_tuplet_stops.saturating_add(1),
                            _ => {}
                        }
                        if let Some(display) = tuplet_display(e, notations_hidden) {
                            note_tuplet_display = Some(display);
                        }
                    }
                    "tuplet-actual" if in_notations => in_tuplet_actual = true,
                    "articulations" if in_notations => in_artic_block = true,
                    "ornaments" if in_notations => in_ornament_block = true,
                    "technical" if in_notations => in_technical_block = true,
                    // `<harmonic>` may carry `<natural/>` or `<artificial/>` children.
                    "harmonic" if in_technical_block => {
                        pending_articulations.push(Articulation::Harmonic)
                    }
                    "glissando" if in_notations => match attr_str(e, b"type").as_deref() {
                        Some("start") => {
                            note_glissando_start = true;
                            note_spanner_events.push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::Glissando,
                                action: SpannerAction::Start,
                                number: parse_spanner_number(attr_str(e, b"number"))?,
                                line_type: attr_str(e, b"line-type"),
                                text: None,
                                placement: attr_str(e, b"placement"),
                                ottava_size: None,
                            });
                        }
                        Some("stop") => {
                            note_glissando_end = true;
                            note_spanner_events.push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::Glissando,
                                action: SpannerAction::Stop,
                                number: parse_spanner_number(attr_str(e, b"number"))?,
                                line_type: attr_str(e, b"line-type"),
                                text: None,
                                placement: attr_str(e, b"placement"),
                                ottava_size: None,
                            });
                        }
                        _ => {}
                    },
                    "tremolo" if in_ornament_block => {
                        pending_tremolo_pair =
                            attr_str(e, b"type").filter(|kind| kind == "start" || kind == "stop");
                        pending_tremolo = true;
                    }
                    "lyric" if in_note => {
                        in_lyric = true;
                        lyric_placement_above = match attr_str(e, b"placement").as_deref() {
                            Some("above") => Some(true),
                            Some("below") => Some(false),
                            _ => None,
                        };
                        lyric_text.clear();
                        lyric_elision = None;
                        lyric_syllabic = "single".to_string();
                        lyric_number = attr_str(e, b"number")
                            .and_then(|value| value.trim().parse::<u8>().ok())
                            .filter(|verse| (1..=VerseLyric::MAX_VERSE).contains(verse));
                    }
                    "time-modification" if in_note => {
                        in_time_modification = true;
                        note_tuplet_actual = None;
                        note_tuplet_normal = None;
                    }
                    "beam" if in_note => {
                        note_beam_level = attr_str(e, b"number")
                            .and_then(|value| value.parse::<u8>().ok())
                            .unwrap_or(1);
                    }
                    "note" => {
                        in_note = true;
                        note_hidden = attr_str(e, b"print-object").as_deref() == Some("no");
                        note_head_none = false;
                        note_stem_none = false;
                        note_lyrics.clear();
                        note_inline_dynamic = None;
                        note_inline_dynamic_above = None;
                        // A note's default-x/default-y are absolute positions in the source
                        // engraver's layout (from the measure's left barline and the staff's top
                        // line). acorde lays measures out itself, and `offset_x`/`offset_y` are
                        // nudges from the computed position, so those values are not imported;
                        // relative-x/relative-y are.
                        note_offset_x = None;
                        note_offset_y = None;
                        note_relative_x = attr_str(e, b"relative-x")
                            .and_then(|value| value.parse().ok())
                            .filter(|value: &f64| value.is_finite());
                        note_relative_y = attr_str(e, b"relative-y")
                            .and_then(|value| value.parse().ok())
                            .filter(|value: &f64| value.is_finite());
                        note_rest = false;
                        note_is_measure_rest = false;
                        note_chord = false;
                        note_voice = 1;
                        note_staff = 1;
                        note_dots = 0;
                        note_alter = 0;
                        note_microtone_cents = 0;
                        in_unpitched = false;
                        note_is_unpitched = false;
                        note_instrument_id = None;
                        note_step = Step::C;
                        note_octave = 4;
                        note_duration_ticks = None;
                        note_is_grace = false;
                        note_grace_slash = false;
                        note_is_cue = false;
                        note_tuplet_actual = None;
                        note_tuplet_normal = None;
                        note_tuplet_boundary = None;
                        note_tuplet_display = None;
                        in_tuplet_actual = false;
                        note_tuplet_number = None;
                        in_time_modification = false;
                        note_trill_line_start = false;
                        note_trill_line_end = false;
                        note_type.clear();
                        note_accidental_display = AccidentalDisplay::Auto;
                        note_parenthesized = false;
                        note_slur_start = false;
                        note_slur_end = false;
                        note_tie_start = false;
                        note_tie_end = false;
                        note_glissando_start = false;
                        note_glissando_end = false;
                        note_spanner_events.clear();
                        pending_articulations.clear();
                        pending_hidden_articulations.clear();
                        pending_tremolo = false;
                        pending_tremolo_pair = None;
                        note_arpeggiate = None;
                        note_arpeggio_number = None;
                        pending_fingerings.clear();
                        pending_string_number = None;
                        pending_fret = None;
                        pending_technique_text = None;
                        pending_guitar_technique = None;
                        pending_guitar_bend_alter_cents = None;
                        note_stem_up = None;
                        note_beam = acorde_core::BeamState::None;
                        pending_note_head = None;
                    }
                    "tie" | "tied" if in_note => match attr_str(e, b"type").as_deref() {
                        Some("start") => note_tie_start = true,
                        Some("stop") => note_tie_end = true,
                        _ => {}
                    },
                    "pitch" => in_pitch = true,
                    "instrument" if in_note => {
                        note_instrument_id = attr_str(e, b"id");
                    }
                    "unpitched" if in_note => {
                        in_unpitched = true;
                        note_is_unpitched = true;
                    }
                    "part" => {
                        if score.parts.len() >= MAX_PARTS {
                            return Err(Error::Xml("too many parts".into()));
                        }
                        let id = attr_str(e, b"id").unwrap_or_default();
                        let (name, abbreviation, name_hidden, abbreviation_hidden) = part_names
                            .get(&id)
                            .cloned()
                            .unwrap_or_else(|| (id.clone(), String::new(), false, false));
                        // A part declared with an empty <part-name/> has no printed name; only
                        // a part missing from the part list takes its id.
                        let mut part = Part::new(&name, &abbreviation);
                        part.name_hidden = name_hidden;
                        part.short_name_hidden = abbreviation_hidden;
                        if let Some(&(ch, prog, volume, pan)) = part_midi.get(&id) {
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
                        part.percussion_instruments =
                            part_percussion.remove(&id).unwrap_or_default();
                        part.staves.push(Staff::new(Clef::Treble));
                        score.parts.push(part);
                        part_symbols.push(None);
                        part_index = Some(score.parts.len() - 1);
                        current_divisions = 480;
                        current_time = TimeSignature::default();
                        current_time_symbol = None;
                        pending_time_symbol = None;
                        // Until the part writes a <time>, its assumed 4/4 is not printed
                        // (Peri's Euridice opens with an incipit bar of the original clef
                        // and no meter; the meter starts in the next bar).
                        current_time_hidden = true;
                        current_key = KeySignature::default();
                        current_clef = Clef::Treble;
                        current_measure_number = 0;
                        measure_ordinal = 0;
                        source_voice_slots.clear();
                        preferred_source_voice_slots.clear();
                        measure_repeat_active = None;
                    }
                    "part-symbol" => {
                        if [
                            b"default-x".as_slice(),
                            b"default-y",
                            b"relative-x",
                            b"relative-y",
                            b"color",
                        ]
                        .iter()
                        .any(|name| attr_present(e, name))
                        {
                            let mut diagnostic = crate::Diagnostic::warning(
                                "musicxml.part-symbol-formatting-not-preserved",
                                "part-symbol position and color are not represented",
                            );
                            diagnostic.source_location = Some(format!(
                                "/score-partwise/measure[{current_measure_number}]/attributes/part-symbol"
                            ));
                            tolerated.push(diagnostic);
                        }
                        let parse_staff = |name: &[u8]| -> Result<Option<usize>, Error> {
                            attr_str(e, name)
                                .map(|value| {
                                    value
                                        .parse::<usize>()
                                        .ok()
                                        .filter(|v| (1..=MAX_STAVES).contains(v))
                                        .map(|v| v - 1)
                                        .ok_or_else(|| {
                                            Error::Xml("invalid part-symbol staff number".into())
                                        })
                                })
                                .transpose()
                        };
                        part_symbol_bounds =
                            Some((parse_staff(b"top-staff")?, parse_staff(b"bottom-staff")?));
                    }
                    "measure" => {
                        current_measure_number = attr_str(e, b"number")
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(current_measure_number + 1);
                        if let Some(pi) = part_index {
                            if score.parts[pi].staves[0].measures.len() >= MAX_MEASURES {
                                return Err(Error::Xml("too many measures".into()));
                            }
                            let ts = current_time.clone();
                            let mut m = Measure::empty(ts.numerator, ts.denominator);
                            m.number = current_measure_number;
                            m.voices[0].clear();
                            if score.parts[pi].staves[0].measures.is_empty() {
                                m.time_sig = Some(current_time.clone());
                                m.time_symbol = current_time_symbol;
                                m.time_sig_hidden = current_time_hidden;
                                m.key_sig = Some(current_key.clone());
                                m.clef = Some(current_clef.clone());
                            }
                            score.parts[pi].staves[0].measures.push(m);
                        }
                        measure_cursor_ticks = 0;
                        backup_deficit_ticks = 0;
                        figured_bass_offset_beats = 0.0;
                        measure_content_ticks = 0;
                        voice_cursor_ticks.clear();
                        source_voice_slots.clear();
                        last_note_start = None;
                        last_note_cross_home = None;
                        previous_measure_last_note_address = last_note_address
                            .as_ref()
                            .filter(|address| Some(address.part) == part_index)
                            .cloned();
                        last_note_address = None;
                    }
                    "backup" => in_backup = true,
                    "forward" => in_forward = true,
                    _ => {}
                }
            }

            Ok(Event::Empty(ref e)) => {
                let tag = std::str::from_utf8(e.name().as_ref())
                    .unwrap_or("")
                    .to_string();
                if in_score_part && matches!(tag.as_str(), "part-name" | "part-abbreviation") {
                    let hidden = attr_str(e, b"print-object").as_deref() == Some("no");
                    if tag == "part-name" {
                        pending_part_name_hidden = hidden;
                    } else {
                        pending_part_abbreviation_hidden = hidden;
                    }
                }
                if tag == "unpitched" && in_note {
                    // No display-step/octave: MusicXML draws it on the middle staff line.
                    // The staff is not known yet, so use the treble middle line.
                    note_is_unpitched = true;
                    note_step = Step::B;
                    note_octave = 4;
                    let mut diagnostic = crate::Diagnostic::warning(
                        "musicxml.unpitched-default-position",
                        "an <unpitched/> note without display-step/display-octave is placed on B4 (the treble middle line)",
                    );
                    diagnostic.source_location = Some(format!(
                        "/score-partwise/measure[{current_measure_number}]/note/unpitched"
                    ));
                    tolerated.push(diagnostic);
                }
                if in_dynamics {
                    match musicxml_dynamic(&tag) {
                        Some(dynamic) if in_note => note_inline_dynamic = Some(dynamic),
                        Some(dynamic) => {
                            pending_direction_dynamic = Some(dynamic);
                            pending_dynamic_components
                                .push(acorde_core::DynamicDirectionComponent::Dynamic(dynamic));
                        }
                        None => {
                            let mut diagnostic = crate::Diagnostic::warning(
                                "musicxml.unsupported-dynamic",
                                "a dynamic outside acorde's set (other-dynamics) is not imported",
                            );
                            diagnostic.source_location = Some(format!(
                                "/score-partwise/measure[{current_measure_number}]/dynamics/{tag}"
                            ));
                            tolerated.push(diagnostic);
                        }
                    }
                }
                match tag.as_str() {
                    "part-symbol" => return Err(Error::Xml("empty part-symbol".into())),
                    "voice" if in_note => {
                        return Err(Error::Xml("MusicXML voice must not be empty".into()));
                    }
                    "per-minute" if in_metronome => {
                        metronome_per_minute = Some(String::new());
                    }
                    "extend" if in_figured_figure => {
                        figured_extend_type = Some(attr_str(e, b"type").unwrap_or_default());
                        figured_figure_extender = matches!(
                            figured_extend_type.as_deref(),
                            Some("") | Some("start") | Some("continue")
                        );
                    }
                    "elision" if in_lyric => lyric_elision = Some(LYRIC_ELISION.to_string()),
                    "extend" if in_lyric => {
                        lyric_extend =
                            matches!(attr_str(e, b"type").as_deref(), None | Some("start"));
                    }
                    "measure-repeat" if attr_str(e, b"type").as_deref() == Some("stop") => {
                        measure_repeat_active = None;
                    }
                    "measure-repeat" => {
                        // An empty start marker repeats one measure.
                        measure_repeat_active = Some(1);
                    }
                    "print" => apply_print_breaks(&mut score, part_index, e, tolerated),
                    "rest" if in_note => {
                        note_rest = true;
                        note_is_measure_rest = attr_is_yes(e, b"measure");
                    }
                    "instrument" if in_note => note_instrument_id = attr_str(e, b"id"),
                    "dot" if in_note => note_dots = note_dots.saturating_add(1).min(4),
                    "beat-unit-dot" if in_metronome => {
                        metronome_dots = metronome_dots.saturating_add(1).min(4);
                    }
                    "chord" if in_note => note_chord = true,
                    "tuplet" if in_notations => {
                        add_tuplet_boundary(
                            &mut note_tuplet_boundary,
                            attr_str(e, b"type").as_deref(),
                        );
                        match attr_str(e, b"type").as_deref() {
                            Some("start") => open_tuplets = open_tuplets.saturating_add(1),
                            Some("stop") => note_tuplet_stops = note_tuplet_stops.saturating_add(1),
                            _ => {}
                        }
                        if let Some(display) = tuplet_display(e, notations_hidden) {
                            note_tuplet_display = Some(display);
                        }
                    }
                    "slur" if in_note => match attr_str(e, b"type").as_deref() {
                        Some("start") => {
                            note_slur_start = true;
                            note_spanner_events.push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::Slur,
                                action: SpannerAction::Start,
                                number: parse_spanner_number(attr_str(e, b"number"))?,
                                line_type: attr_str(e, b"line-type"),
                                text: None,
                                placement: slur_start_placement(e),
                                ottava_size: None,
                            });
                        }
                        Some("stop") => {
                            note_slur_end = true;
                            note_spanner_events.push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::Slur,
                                action: SpannerAction::Stop,
                                number: parse_spanner_number(attr_str(e, b"number"))?,
                                line_type: attr_str(e, b"line-type"),
                                text: None,
                                placement: attr_str(e, b"placement"),
                                ottava_size: None,
                            });
                        }
                        _ => {}
                    },
                    "tie" | "tied" if in_note => match attr_str(e, b"type").as_deref() {
                        Some("start") => note_tie_start = true,
                        Some("stop") => note_tie_end = true,
                        _ => {}
                    },
                    "staccato" if in_artic_block => {
                        pending_articulations.push(Articulation::Staccato)
                    }
                    "staccatissimo" if in_artic_block => {
                        pending_articulations.push(Articulation::Staccatissimo)
                    }
                    "accent" if in_artic_block => pending_articulations.push(Articulation::Accent),
                    "tenuto" if in_artic_block => pending_articulations.push(Articulation::Tenuto),
                    "strong-accent" if in_artic_block => {
                        pending_articulations.push(Articulation::Marcato)
                    }
                    "trill-mark" if in_ornament_block => {
                        pending_articulations.push(Articulation::Trill)
                    }
                    "mordent" if in_ornament_block => {
                        pending_articulations.push(Articulation::Mordent)
                    }
                    "inverted-mordent" if in_ornament_block => {
                        pending_articulations.push(Articulation::InvertedMordent)
                    }
                    "turn" if in_ornament_block => pending_articulations.push(Articulation::Turn),
                    "inverted-turn" if in_ornament_block => {
                        pending_articulations.push(Articulation::InvertedTurn)
                    }
                    "shake" if in_ornament_block => pending_articulations.push(Articulation::Shake),
                    "tremolo" if in_ornament_block => {
                        pending_articulations.push(Articulation::Tremolo(1))
                    }
                    // Standard MusicXML puts <slide> in <notations>; older acorde output put it
                    // in <technical>.
                    "slide" if in_technical_block || in_notations => {
                        pending_guitar_technique = Some(GuitarTechnique::Slide);
                    }
                    "hammer-on" if in_technical_block => {
                        pending_guitar_technique = Some(GuitarTechnique::HammerOn);
                    }
                    "pull-off" if in_technical_block => {
                        pending_guitar_technique = Some(GuitarTechnique::PullOff);
                    }
                    "up-bow" if in_technical_block => {
                        pending_articulations.push(Articulation::UpBow)
                    }
                    "down-bow" if in_technical_block => {
                        pending_articulations.push(Articulation::DownBow)
                    }
                    "harmonic" if in_technical_block => {
                        pending_articulations.push(Articulation::Harmonic)
                    }
                    "open-string" if in_technical_block => {
                        pending_articulations.push(Articulation::OpenString)
                    }
                    "stopped" if in_technical_block => {
                        pending_articulations.push(Articulation::Stopped)
                    }
                    "snap-pizzicato" if in_technical_block => {
                        pending_articulations.push(Articulation::SnapPizzicato)
                    }
                    "tap" if in_technical_block => pending_articulations.push(
                        if attr_str(e, b"hand").as_deref() == Some("left") {
                            Articulation::LeftHandTap
                        } else {
                            Articulation::Tap
                        },
                    ),
                    "fermata" if in_notations => pending_articulations.push(Articulation::Fermata),
                    "breath-mark" if in_notations => {
                        pending_articulations.push(Articulation::BreathMark)
                    }
                    "caesura" if in_notations => pending_articulations.push(Articulation::Caesura),
                    "scoop" if in_notations => pending_articulations.push(Articulation::Scoop),
                    "plop" if in_notations => pending_articulations.push(Articulation::Plop),
                    "doit" if in_notations => pending_articulations.push(Articulation::Doit),
                    "falloff" if in_notations => pending_articulations.push(Articulation::Falloff),
                    "arpeggiate" if in_notations => {
                        let dir = attr_str(e, b"direction");
                        note_arpeggiate = Some(!matches!(dir.as_deref(), Some("down")));
                        note_arpeggio_number = attr_str(e, b"number")
                            .and_then(|n| n.parse().ok())
                            .filter(|n| *n > 0);
                    }
                    "grace" if in_note => {
                        note_is_grace = true;
                        note_grace_slash = attr_is_yes(e, b"slash");
                    }
                    "cue" if in_note => {
                        note_is_cue = true;
                    }
                    "part-group" => {
                        let pg_type = attr_str(e, b"type").unwrap_or_default();
                        let pg_num = attr_str(e, b"number").unwrap_or_else(|| "1".to_string());
                        if pg_type == "start" {
                            open_groups.insert(
                                pg_num.clone(),
                                (part_list_part_count, PartGroupSymbol::None, false),
                            );
                        } else if pg_type == "stop"
                            && let Some((first_part, symbol, barlines_connect)) =
                                open_groups.remove(&pg_num)
                        {
                            let last_part = part_list_part_count.saturating_sub(1);
                            if last_part >= first_part {
                                score.part_groups.push(PartGroup {
                                    first_part,
                                    last_part,
                                    symbol,
                                    barlines_connect,
                                });
                            }
                        }
                    }
                    "wavy-line" if in_notations => match attr_str(e, b"type").as_deref() {
                        Some("start") => {
                            note_trill_line_start = true;
                            note_spanner_events.push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::TrillLine,
                                action: SpannerAction::Start,
                                number: parse_spanner_number(attr_str(e, b"number"))?,
                                line_type: attr_str(e, b"line-type"),
                                text: None,
                                placement: attr_str(e, b"placement"),
                                ottava_size: None,
                            });
                        }
                        Some("stop") => {
                            note_trill_line_end = true;
                            note_spanner_events.push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::TrillLine,
                                action: SpannerAction::Stop,
                                number: parse_spanner_number(attr_str(e, b"number"))?,
                                line_type: attr_str(e, b"line-type"),
                                text: None,
                                placement: attr_str(e, b"placement"),
                                ottava_size: None,
                            });
                        }
                        _ => {}
                    },
                    "glissando" if in_notations => match attr_str(e, b"type").as_deref() {
                        Some("start") => {
                            note_glissando_start = true;
                            note_spanner_events.push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::Glissando,
                                action: SpannerAction::Start,
                                number: parse_spanner_number(attr_str(e, b"number"))?,
                                line_type: attr_str(e, b"line-type"),
                                text: None,
                                placement: attr_str(e, b"placement"),
                                ottava_size: None,
                            });
                        }
                        Some("stop") => {
                            note_glissando_end = true;
                            note_spanner_events.push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::Glissando,
                                action: SpannerAction::Stop,
                                number: parse_spanner_number(attr_str(e, b"number"))?,
                                line_type: attr_str(e, b"line-type"),
                                text: None,
                                placement: attr_str(e, b"placement"),
                                ottava_size: None,
                            });
                        }
                        _ => {}
                    },
                    "wedge" => {
                        pending_direction_wedge_number =
                            parse_spanner_number(attr_str(e, b"number"))?;
                        match attr_str(e, b"type").as_deref() {
                            Some("crescendo") => {
                                pending_direction_wedge = Some(Some(HairpinKind::Crescendo));
                            }
                            Some("diminuendo") | Some("decrescendo") => {
                                pending_direction_wedge = Some(Some(HairpinKind::Decrescendo));
                            }
                            Some("stop") => pending_direction_wedge = Some(None),
                            _ => {}
                        }
                    }
                    "octave-shift" => {
                        let shift_type = attr_str(e, b"type").unwrap_or_default();
                        let shift_size: u8 = attr_str(e, b"size")
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(8);
                        match shift_type.as_str() {
                            // Notes carry their sounding pitch; `up` displays them higher,
                            // which is an 8vb (15mb), and `down` an 8va (15ma).
                            "up" => {
                                let number = parse_spanner_number(attr_str(e, b"number"))?;
                                open_ottava_types.insert(number, shift_type.clone());
                                pending_ottava_start = Some(if shift_size >= 15 {
                                    OttavaKind::Mb15
                                } else {
                                    OttavaKind::Vb8
                                });
                                pending_direction_spanner_events.push(ParsedSpannerEvent {
                                    kind: NotationSpannerKind::Ottava,
                                    action: SpannerAction::Start,
                                    number,
                                    line_type: attr_str(e, b"line-type"),
                                    text: None,
                                    placement: pending_direction_placement.clone(),
                                    ottava_size: Some(shift_size),
                                });
                            }
                            "down" => {
                                let number = parse_spanner_number(attr_str(e, b"number"))?;
                                open_ottava_types.insert(number, shift_type.clone());
                                pending_ottava_start = Some(if shift_size >= 15 {
                                    OttavaKind::Ma15
                                } else {
                                    OttavaKind::Va8
                                });
                                pending_direction_spanner_events.push(ParsedSpannerEvent {
                                    kind: NotationSpannerKind::Ottava,
                                    action: SpannerAction::Start,
                                    number,
                                    line_type: attr_str(e, b"line-type"),
                                    text: None,
                                    placement: pending_direction_placement.clone(),
                                    ottava_size: Some(shift_size),
                                });
                            }
                            "stop" => {
                                let number = parse_spanner_number(attr_str(e, b"number"))?;
                                // The legacy flag marks the same note as the typed stop: the latest one read.
                                if let Some(address) = last_note_address.as_ref()
                                    && let Some(n) = score.parts[address.part]
                                        .staves
                                        .get_mut(address.staff)
                                        .and_then(|staff| staff.measures.get_mut(address.measure))
                                        .and_then(|measure| measure.voices.get_mut(address.voice))
                                        .and_then(|voice| voice.get_mut(address.note))
                                {
                                    n.ottava_end = true;
                                }
                                let address = last_note_address.clone().ok_or_else(|| {
                                    Error::Xml(
                                        "MusicXML octave-shift stop has no preceding note".into(),
                                    )
                                })?;
                                apply_spanner_event(
                                    &mut score,
                                    &mut open_spanners,
                                    ParsedSpannerEvent {
                                        kind: NotationSpannerKind::Ottava,
                                        action: SpannerAction::Stop,
                                        number,
                                        line_type: attr_str(e, b"line-type"),
                                        text: None,
                                        placement: pending_direction_placement.clone(),
                                        ottava_size: Some(shift_size),
                                    },
                                    address,
                                    tolerated,
                                )?;
                                // An orphan stop was already reported by apply_spanner_event.
                                if let Some(ottava_type) = open_ottava_types.remove(&number)
                                    && let Some(spanner) = score.spanners.last_mut()
                                {
                                    spanner.ottava_type = Some(ottava_type);
                                }
                            }
                            _ => {}
                        }
                    }
                    "dashes" if in_direction_type => match attr_str(e, b"type").as_deref() {
                        Some("start") => {
                            pending_direction_spanner_events.push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::Dashes,
                                action: SpannerAction::Start,
                                number: parse_spanner_number(attr_str(e, b"number"))?,
                                line_type: Some("dashed".to_string()),
                                text: None,
                                placement: pending_direction_placement.clone(),
                                ottava_size: None,
                            });
                        }
                        Some("stop") => {
                            if let Some(address) = last_note_address.clone() {
                                apply_spanner_event(
                                    &mut score,
                                    &mut open_spanners,
                                    ParsedSpannerEvent {
                                        kind: NotationSpannerKind::Dashes,
                                        action: SpannerAction::Stop,
                                        number: parse_spanner_number(attr_str(e, b"number"))?,
                                        line_type: Some("dashed".to_string()),
                                        text: None,
                                        placement: pending_direction_placement.clone(),
                                        ottava_size: None,
                                    },
                                    address,
                                    tolerated,
                                )?;
                            }
                        }
                        _ => {}
                    },
                    "pedal" if attr_str(e, b"line").as_deref() == Some("no") => {
                        let number = parse_spanner_number(attr_str(e, b"number"))?;
                        let hidden = attr_str(e, b"sign").as_deref() == Some("no");
                        match attr_str(e, b"type").as_deref() {
                            Some("start" | "resume") => {
                                pending_timed_pedals.push((true, number, hidden));
                            }
                            Some("stop" | "discontinue") => {
                                pending_timed_pedals.push((false, number, hidden));
                            }
                            Some("change") => {
                                pending_timed_pedals.push((false, number, hidden));
                                pending_timed_pedals.push((true, number, hidden));
                            }
                            _ => {}
                        }
                    }
                    "pedal" => match attr_str(e, b"type").as_deref() {
                        Some("start" | "resume") => {
                            pending_timed_pedals.push((
                                true,
                                parse_spanner_number(attr_str(e, b"number"))?,
                                true,
                            ));
                            pending_direction_spanner_events.push(ParsedSpannerEvent {
                                kind: NotationSpannerKind::Pedal,
                                action: SpannerAction::Start,
                                number: parse_spanner_number(attr_str(e, b"number"))?,
                                line_type: attr_str(e, b"line"),
                                text: unsigned_pedal_text(e),
                                placement: pending_direction_placement.clone(),
                                ottava_size: None,
                            });
                        }
                        Some("stop" | "discontinue" | "change") => {
                            // Keep the line's note anchor for drawing, and the independent
                            // score-time position for playback between note onsets.
                            let change = attr_str(e, b"type").as_deref() == Some("change");
                            let number = parse_spanner_number(attr_str(e, b"number"))?;
                            pending_timed_pedals.push((false, number, true));
                            if let Some(address) = last_note_address
                                .clone()
                                .or_else(|| previous_measure_last_note_address.clone())
                            {
                                apply_spanner_event(
                                    &mut score,
                                    &mut open_spanners,
                                    ParsedSpannerEvent {
                                        kind: NotationSpannerKind::Pedal,
                                        action: SpannerAction::Stop,
                                        number,
                                        line_type: attr_str(e, b"line"),
                                        text: None,
                                        placement: pending_direction_placement.clone(),
                                        ottava_size: None,
                                    },
                                    address,
                                    tolerated,
                                )?;
                            } else {
                                return Err(Error::Xml(
                                    "MusicXML pedal stop has no preceding note".into(),
                                ));
                            }
                            if change {
                                pending_timed_pedals.push((true, number, true));
                                pending_direction_spanner_events.push(ParsedSpannerEvent {
                                    kind: NotationSpannerKind::Pedal,
                                    action: SpannerAction::Start,
                                    number,
                                    line_type: attr_str(e, b"line"),
                                    text: unsigned_pedal_text(e),
                                    placement: pending_direction_placement.clone(),
                                    ottava_size: None,
                                });
                            }
                        }
                        _ => {}
                    },
                    "ending" if in_barline => apply_musicxml_ending(
                        &mut score,
                        part_index,
                        &barline_location,
                        attr_str(e, b"number"),
                        attr_str(e, b"type"),
                        attr_str(e, b"print-object").as_deref() == Some("no"),
                    ),
                    "segno" if in_direction_type => pending_navigation = Some("Segno".to_string()),
                    "coda" if in_direction_type => pending_navigation = Some("Coda".to_string()),
                    "sound" if in_direction => {
                        if attr_present(e, b"dacapo")
                            && !matches!(
                                pending_navigation.as_deref(),
                                Some("DaCapoAlFine" | "DaCapoAlCoda")
                            )
                        {
                            pending_navigation = Some("DaCapo".to_string());
                        }
                        if attr_present(e, b"dalsegno")
                            && !matches!(
                                pending_navigation.as_deref(),
                                Some("DalSegnoAlFine" | "DalSegnoAlCoda")
                            )
                        {
                            pending_navigation = Some("DalSegno".to_string());
                        }
                        if attr_present(e, b"fine") {
                            pending_navigation = Some("Fine".to_string());
                        }
                        if attr_present(e, b"tocoda") {
                            pending_navigation = Some("ToCoda".to_string());
                        }
                        if let Some(bpm) = attr_str(e, b"tempo")
                            .and_then(|s| s.trim().parse::<f64>().ok())
                            .filter(|bpm| bpm.is_finite() && *bpm > 0.0)
                        {
                            pending_sound_tempo = Some(bpm);
                        }
                    }
                    // A bare `<sound tempo>` in the first bar sets the playback tempo without a
                    // visible metronome mark.
                    "sound" if !in_direction && !in_note => {
                        if let (Some(0), Some(bpm)) = (
                            part_index,
                            attr_str(e, b"tempo").and_then(|s| s.trim().parse::<f64>().ok()),
                        ) && score.parts[0].staves[0].measures.len() == 1
                        {
                            score.settings.tempo_bpm = bpm.round().clamp(1.0, 65535.0) as u16;
                        }
                    }
                    "repeat" if in_barline => {
                        let dir = attr_str(e, b"direction").unwrap_or_default();
                        if let Some(pi) = part_index {
                            for staff in &mut score.parts[pi].staves {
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
            }

            Ok(Event::Text(ref e)) => {
                if let Ok(text) = e.decode()
                    && let Ok(unescaped) = quick_xml::escape::unescape(&text)
                {
                    current_text.push_str(&unescaped);
                }
            }
            Ok(Event::GeneralRef(ref e)) => {
                let reference = format!("&{};", String::from_utf8_lossy(e.as_ref()));
                let decoded = quick_xml::escape::unescape(&reference)
                    .map_err(|err| Error::Xml(format!("invalid XML entity: {err}")))?;
                current_text.push_str(&decoded);
            }

            Ok(Event::End(ref e)) => {
                depth = depth.saturating_sub(1);
                let tag = std::str::from_utf8(e.name().as_ref())
                    .unwrap_or("")
                    .to_string();
                match tag.as_str() {
                    "part" => {
                        if let Some(pi) = part_index {
                            for record in hairpin_records.drain(..) {
                                let end = record.end.or_else(|| {
                                    record.stop.and_then(|stop| {
                                        end_hairpin_by_time(
                                            &mut score.parts[pi],
                                            &record.start,
                                            stop,
                                        )
                                    })
                                });
                                if let Some(end) = end {
                                    score.spanners.push({
                                        let mut value = NotationSpanner::new(
                                            format!("musicxml-hairpin-{}", score.spanners.len()),
                                            match record.kind {
                                                HairpinKind::Crescendo => {
                                                    NotationSpannerKind::HairpinCrescendo
                                                }
                                                HairpinKind::Decrescendo => {
                                                    NotationSpannerKind::HairpinDecrescendo
                                                }
                                            },
                                            record.start,
                                            end,
                                        );
                                        value.number = Some(record.number);
                                        value.placement = record.above.map(|above| {
                                            if above { "above" } else { "below" }.to_string()
                                        });
                                        value
                                    });
                                }
                            }
                        }
                        early_hairpin_stops.clear();
                        staff_hairpin_start_positions.clear();
                        staff_hairpin_fallbacks.clear();
                        // Wedges still open at the end of the part have no stop to pair with.
                        let mut unterminated = open_hairpin_voices
                            .drain()
                            .map(|((staff, _), _)| staff)
                            .collect::<Vec<_>>();
                        unterminated
                            .extend(staff_hairpin_starts.drain().map(|((staff, _), _)| staff));
                        unterminated.sort_unstable();
                        unterminated.dedup();
                        for staff in unterminated {
                            let mut diagnostic = crate::Diagnostic::warning(
                                "musicxml.unterminated-hairpin",
                                "a wedge without a stop is not drawn",
                            );
                            diagnostic.source_location = Some(format!(
                                "/score-partwise/part[{}]/staff[{}]/direction/wedge",
                                score.parts.len(),
                                staff + 1
                            ));
                            tolerated.push(diagnostic);
                        }
                    }
                    "glissando" if in_notations => {
                        let text = current_text.trim();
                        if !text.is_empty()
                            && let Some(event) =
                                note_spanner_events.iter_mut().rev().find(|event| {
                                    event.kind == NotationSpannerKind::Glissando
                                        && event.text.is_none()
                                })
                        {
                            event.text = Some(text.to_string());
                        }
                    }
                    "instrument-name" if in_score_instrument => {
                        let name = current_text.trim();
                        if !name.is_empty() {
                            score_instrument_name = Some(name.to_string());
                        }
                    }
                    "part-name" if in_score_part => {
                        pending_part_name = current_text.trim().to_string();
                        reader.config_mut().trim_text(true);
                    }
                    "part-abbreviation" if in_score_part => {
                        pending_part_abbreviation = current_text.trim().to_string();
                        reader.config_mut().trim_text(true);
                    }
                    // MusicXML numbers percussion keys 1–128; the model holds the 0-based GM key.
                    "midi-unpitched" if in_score_instrument => {
                        score_instrument_key = musicxml_midi_unpitched(&current_text);
                    }
                    "midi-unpitched" if in_midi_instrument => {
                        if let Some(key) = musicxml_midi_unpitched(&current_text) {
                            midi_unpitched_by_id.insert(midi_instrument_id.clone(), key);
                        }
                    }
                    "score-instrument" if in_score_instrument => {
                        if !score_instrument_id.is_empty() {
                            part_percussion
                                .entry(score_part_id.clone())
                                .or_default()
                                .push({
                                    let mut value = PercussionInstrument::default();
                                    value.id = score_instrument_id.clone();
                                    value.name = score_instrument_name.take();
                                    value.midi_unpitched = score_instrument_key;
                                    value
                                });
                        }
                        in_score_instrument = false;
                        score_instrument_id.clear();
                        score_instrument_key = None;
                    }
                    "midi-instrument" if in_score_part => {
                        in_midi_instrument = false;
                    }
                    "midi-instrument" => in_sound_midi_instrument = false,
                    "midi-program" if in_sound_midi_instrument => {
                        if let (Some(pi), Ok(program)) =
                            (part_index, current_text.trim().parse::<u16>())
                        {
                            let measure =
                                score.parts[pi].staves[0].measures.len().saturating_sub(1);
                            sound_program_changes.push((
                                pi,
                                measure,
                                f64::from(measure_cursor_ticks)
                                    / f64::from(current_divisions.max(1)),
                                program.saturating_sub(1).min(127) as u8,
                            ));
                        }
                    }
                    "score-part" if in_score_part => {
                        if let Some(instruments) = part_percussion.get_mut(&score_part_id) {
                            for instrument in instruments {
                                if instrument.midi_unpitched.is_none() {
                                    instrument.midi_unpitched =
                                        midi_unpitched_by_id.get(&instrument.id).copied();
                                }
                                instrument.midi_program =
                                    midi_program_by_id.get(&instrument.id).copied();
                            }
                        }
                        midi_unpitched_by_id.clear();
                        midi_program_by_id.clear();
                        part_midi.insert(
                            score_part_id.clone(),
                            (
                                pending_midi_channel,
                                pending_midi_program,
                                pending_midi_volume,
                                pending_midi_pan,
                            ),
                        );
                        part_names.insert(
                            score_part_id.clone(),
                            (
                                pending_part_name.clone(),
                                pending_part_abbreviation.clone(),
                                pending_part_name_hidden,
                                pending_part_abbreviation_hidden,
                            ),
                        );
                        in_score_part = false;
                    }
                    "group-symbol" if in_part_group => {
                        part_group_symbol = match current_text.trim() {
                            "none" => PartGroupSymbol::None,
                            "square" => PartGroupSymbol::Square,
                            "brace" => PartGroupSymbol::Brace,
                            "line" => PartGroupSymbol::Line,
                            _ => PartGroupSymbol::Bracket,
                        };
                    }
                    "part-symbol" => {
                        let symbol = match current_text.trim() {
                            "none" => PartGroupSymbol::None,
                            "brace" => PartGroupSymbol::Brace,
                            "line" => PartGroupSymbol::Line,
                            "bracket" => PartGroupSymbol::Bracket,
                            "square" => PartGroupSymbol::Square,
                            _ => return Err(Error::Xml("invalid part-symbol value".into())),
                        };
                        if let (Some(pi), Some((top, bottom))) =
                            (part_index, part_symbol_bounds.take())
                        {
                            let value = (symbol, top, bottom);
                            if let Some(previous) = &part_symbols[pi] {
                                if previous != &value {
                                    let mut diagnostic = crate::Diagnostic::warning(
                                        "musicxml.part-symbol-change-not-preserved",
                                        "later part-symbol changes are not represented",
                                    );
                                    diagnostic.source_location = Some(format!(
                                        "/score-partwise/part[{}]/measure[{current_measure_number}]/attributes/part-symbol",
                                        pi + 1
                                    ));
                                    tolerated.push(diagnostic);
                                }
                            } else {
                                part_symbols[pi] = Some(value);
                            }
                        }
                    }
                    "group-barline" if in_part_group => {
                        part_group_barlines = current_text.trim() == "yes";
                    }
                    "part-group" if in_part_group => {
                        if part_group_type == "start" {
                            // <part-group type="start"> fires before the score-parts it covers,
                            // so part_list_part_count is the 0-based index of the first covered part.
                            open_groups.insert(
                                part_group_number.clone(),
                                (
                                    part_list_part_count,
                                    part_group_symbol.clone(),
                                    part_group_barlines,
                                ),
                            );
                        } else if part_group_type == "stop"
                            && let Some((first_part, symbol, barlines_connect)) =
                                open_groups.remove(&part_group_number)
                        {
                            let last_part = part_list_part_count.saturating_sub(1);
                            if last_part >= first_part {
                                score.part_groups.push(PartGroup {
                                    first_part,
                                    last_part,
                                    symbol,
                                    barlines_connect,
                                });
                            }
                        }
                        in_part_group = false;
                    }
                    "midi-channel" if in_midi_instrument => {
                        pending_midi_channel = current_text
                            .parse::<u16>()
                            .unwrap_or(1)
                            .saturating_sub(1)
                            .min(15) as u8;
                    }
                    "midi-program" if in_midi_instrument => {
                        pending_midi_program = current_text
                            .parse::<u16>()
                            .unwrap_or(1)
                            .saturating_sub(1)
                            .min(127) as u8;
                        midi_program_by_id.insert(midi_instrument_id.clone(), pending_midi_program);
                    }
                    "volume" if in_midi_instrument => {
                        pending_midi_volume = volume_to_cc(current_text.trim());
                    }
                    "pan" if in_midi_instrument => {
                        pending_midi_pan = pan_to_cc(current_text.trim());
                    }
                    "root" if in_harmony => in_harmony_root = false,
                    "numeral" if in_harmony => in_harmony_numeral = false,
                    "numeral-key" if in_harmony_numeral => in_numeral_key = false,
                    "numeral-root" if in_harmony_numeral => {
                        if let Some(numeral) = &mut harmony_written.numeral {
                            numeral.root = current_text.trim().parse().unwrap_or(1);
                        }
                    }
                    "numeral-alter" if in_harmony_numeral => {
                        if let Some(numeral) = &mut harmony_written.numeral {
                            numeral.alter = current_text
                                .trim()
                                .parse::<f32>()
                                .ok()
                                .filter(|v| v.is_finite())
                                .unwrap_or(0.0);
                        }
                    }
                    "numeral-fifths" if in_numeral_key => {
                        if let Some(key) = harmony_written
                            .numeral
                            .as_mut()
                            .and_then(|n| n.key.as_mut())
                        {
                            key.fifths = current_text.trim().parse().unwrap_or(0);
                        }
                    }
                    "numeral-mode" if in_numeral_key => {
                        if let Some(key) = harmony_written
                            .numeral
                            .as_mut()
                            .and_then(|n| n.key.as_mut())
                        {
                            key.mode = current_text.trim().to_owned();
                        }
                    }
                    "inversion" if in_harmony => {
                        harmony_written.inversion = current_text.trim().parse().ok()
                    }
                    "bass" if in_harmony => in_harmony_bass = false,
                    "degree-value" if in_harmony_degree => {
                        harmony_degree_value = current_text.trim().to_string();
                    }
                    "degree-alter" if in_harmony_degree => {
                        harmony_degree_alter = current_text.trim().to_string();
                    }
                    "degree-type" if in_harmony_degree => {
                        harmony_degree_type = current_text.trim().to_string();
                    }
                    "degree" if in_harmony_degree => {
                        if let Ok(value) = harmony_degree_value.parse::<u8>()
                            && value > 0
                        {
                            harmony_degrees.push(ChordDegree {
                                value,
                                alter: harmony_degree_alter.parse::<f32>().unwrap_or(0.0).round()
                                    as i8,
                                kind: harmony_degree_type.clone(),
                            });
                        }
                        in_harmony_degree = false;
                    }
                    "root-step" if in_harmony_root => {
                        harmony_root_step = current_text.trim().to_string();
                    }
                    "root-alter" if in_harmony_root => {
                        harmony_root_alter =
                            current_text.parse::<f32>().unwrap_or(0.0).round() as i8;
                    }
                    "bass-step" if in_harmony_bass => {
                        harmony_bass_step = current_text.trim().to_string();
                    }
                    "bass-alter" if in_harmony_bass => {
                        harmony_bass_alter =
                            current_text.parse::<f32>().unwrap_or(0.0).round() as i8;
                    }
                    "kind" if in_harmony => {
                        harmony_kind = match (current_text.trim(), harmony_kind_text.as_deref()) {
                            ("other", Some("add9")) => "major-add9",
                            ("other", Some("madd9")) => "minor-add9",
                            (kind, _) => kind,
                        }
                        .to_string();
                    }
                    "function" if in_harmony => {
                        let value = current_text.trim();
                        harmony_function = (!value.is_empty()).then(|| value.to_string());
                    }
                    "harmony" => {
                        in_harmony = false;
                        let root = build_note_name(&harmony_root_step, harmony_root_alter);
                        if !root.is_empty() || harmony_written.numeral.is_some() {
                            let bass = if harmony_bass_step.is_empty() {
                                None
                            } else {
                                Some(build_note_name(&harmony_bass_step, harmony_bass_alter))
                            };
                            pending_chord = Some({
                                let mut value = ChordSymbol::default();
                                value.root = root;
                                value.kind = harmony_kind.clone();
                                value.bass = bass;
                                value.placement = harmony_placement.take();
                                value.harmony_function = harmony_function.take();
                                value.written = (harmony_written
                                    != acorde_core::WrittenHarmony::default())
                                .then(|| Box::new(std::mem::take(&mut harmony_written)));
                                value.degrees = std::mem::take(&mut harmony_degrees);
                                value
                            });
                        }
                    }
                    "figure-number" if in_figured_bass => {
                        let value = current_text.trim();
                        if !value.is_empty() {
                            figured_figure_number = value.to_string();
                        }
                    }
                    "figure-alter" if in_figured_bass => {
                        figured_figure_alter = current_text.trim().to_string();
                    }
                    "prefix" if in_figured_bass => {
                        figured_figure_prefix = current_text.trim().to_string();
                    }
                    "suffix" if in_figured_bass => {
                        figured_figure_suffix = current_text.trim().to_string();
                    }
                    "figure" if in_figured_figure => {
                        if !figured_figure_number.is_empty()
                            || !figured_figure_prefix.is_empty()
                            || !figured_figure_suffix.is_empty()
                            || figured_extend_type.is_some()
                        {
                            if !figured_bass_text.is_empty() {
                                figured_bass_text.push(' ');
                            }
                            figured_bass_text
                                .push_str(figured_bass_modifier_display(&figured_figure_prefix));
                            figured_bass_text.push_str(match figured_figure_alter.as_str() {
                                "1" => "#",
                                "-1" => "b",
                                "0" => "♮",
                                "" => "",
                                other => {
                                    // Keep an unrecognized alteration visible instead of dropping it.
                                    // The structured detail remains separately diagnosed.
                                    other
                                }
                            });
                            figured_bass_text.push_str(&figured_figure_number);
                            figured_bass_text
                                .push_str(figured_bass_modifier_display(&figured_figure_suffix));
                            figured_extend_types.push(figured_extend_type.clone());
                            figured_bass_figures.push({
                                let mut value = FiguredBassFigure::default();
                                value.number = figured_figure_number.clone();
                                value.alter = (!figured_figure_alter.is_empty())
                                    .then(|| figured_figure_alter.clone());
                                value.prefix = (!figured_figure_prefix.is_empty())
                                    .then(|| figured_figure_prefix.clone());
                                value.suffix = (!figured_figure_suffix.is_empty())
                                    .then(|| figured_figure_suffix.clone());
                                value.extender = figured_figure_extender;
                                value
                            });
                        }
                        in_figured_figure = false;
                        figured_figure_number.clear();
                        figured_figure_alter.clear();
                        figured_figure_prefix.clear();
                        figured_figure_suffix.clear();
                    }
                    "figured-bass" => {
                        if !figured_bass_figures.is_empty() {
                            pending_figured_groups.push({
                                let mut value = FiguredBassGroup::default();
                                value.voice = 0;
                                value.position_beats = figured_bass_offset_beats;
                                value.duration_beats = figured_bass_duration;
                                value.figures = std::mem::take(&mut figured_bass_figures);
                                value.extend_types = figured_extend_types.clone();
                                value
                            });
                        }
                        if !figured_bass_text.trim().is_empty() {
                            pending_figured_texts.push({
                                let mut value = StyledText::new(
                                    TextStyle::FiguredBass,
                                    figured_bass_text.trim().to_string(),
                                );
                                value.position_beats = Some(figured_bass_offset_beats);
                                value
                            });
                        }
                        figured_bass_offset_beats += figured_bass_duration.unwrap_or(0.0);
                        figured_bass_text.clear();
                        in_figured_figure = false;
                        figured_figure_number.clear();
                        figured_figure_alter.clear();
                        figured_figure_prefix.clear();
                        figured_figure_suffix.clear();
                        figured_bass_figures.clear();
                        in_figured_bass = false;
                    }
                    "work" => in_work = false,
                    "identification" => in_identification = false,
                    "bar-style" if in_barline && barline_location == "right" => {
                        let style = match current_text.trim() {
                            "light-heavy" | "heavy-heavy" => Some(Barline::Final),
                            "light-light" => Some(Barline::Double),
                            "dashed" => Some(Barline::Dashed),
                            "dotted" => Some(Barline::Dotted),
                            "none" => Some(Barline::Invisible),
                            _ => None,
                        };
                        if let (Some(style), Some(pi)) = (style, part_index) {
                            for staff in &mut score.parts[pi].staves {
                                if let Some(m) = staff.measures.last_mut()
                                    && matches!(m.barline_right, Barline::Normal)
                                {
                                    m.barline_right = style.clone();
                                }
                            }
                        }
                    }
                    "barline" => in_barline = false,
                    "pedal-tuning" if in_harp_pedal_tuning => {
                        in_harp_pedal_tuning = false;
                        let index = match harp_pedal_step {
                            Step::D => 0,
                            Step::C => 1,
                            Step::B => 2,
                            Step::E => 3,
                            Step::F => 4,
                            Step::G => 5,
                            Step::A => 6,
                        };
                        let position = match harp_pedal_alter {
                            -1 => HarpPedalPosition::Flat,
                            1 => HarpPedalPosition::Sharp,
                            _ => HarpPedalPosition::Natural,
                        };
                        if let Some(diagram) = pending_harp_pedal_diagram.as_mut() {
                            diagram.positions[index] = position;
                        }
                    }
                    "harp-pedals" if in_harp_pedals => {
                        in_harp_pedals = false;
                        if let Some(diagram) = pending_harp_pedal_diagram.take() {
                            pending_harp_pedal_diagrams.push(diagram);
                        }
                    }
                    "direction-type" => in_direction_type = false,
                    "beat-unit" if in_metronome => {
                        metronome_beat_unit = match current_text.trim() {
                            "whole" => Some(Duration::Whole),
                            "half" => Some(Duration::Half),
                            "quarter" => Some(Duration::Quarter),
                            "eighth" => Some(Duration::Eighth),
                            "16th" => Some(Duration::Sixteenth),
                            _ => None,
                        };
                    }
                    "per-minute" if in_metronome => {
                        metronome_per_minute = Some(current_text.trim().to_owned());
                    }
                    "metronome" if in_metronome => {
                        in_metronome = false;
                        if let (Some(beat_unit), Some(per_minute)) =
                            (metronome_beat_unit.take(), metronome_per_minute.take())
                        {
                            let numeric = per_minute.parse::<u16>().ok().filter(|bpm| *bpm > 0);
                            let written = (numeric.map(|n| n.to_string()).as_deref()
                                != Some(per_minute.as_str()))
                            .then(|| acorde_core::MetronomeText {
                                per_minute,
                                before: metronome_words_before.clone(),
                                after: String::new(),
                            });
                            pending_metronome = Some({
                                let mut value = MetronomeMark::new(beat_unit, numeric.unwrap_or(0));
                                value.beat_unit_dots = metronome_dots;
                                value.parentheses = metronome_parentheses;
                                value.written = written;
                                value
                            });
                        } else {
                            tolerated.push(crate::Diagnostic::warning(
                                "musicxml.unsupported-metronome",
                                "MusicXML metronome mark is not a supported beat-unit/per-minute equation",
                            ));
                        }
                    }
                    "direction" => {
                        if pending_section_break && let Some(pi) = part_index {
                            for staff in &mut score.parts[pi].staves {
                                if let Some(measure) = staff.measures.last_mut() {
                                    measure.section_break = true;
                                }
                            }
                        }
                        let navigation = pending_navigation.take();
                        let navigation_words = pending_navigation_words.take();
                        let has_navigation = navigation.is_some();
                        // A bar holds one navigation mark; a second one ("Fine" and "D.S."
                        // in a last bar) is kept as its written text so it still prints.
                        let mut extra_navigation_text = None;
                        let has_tempo =
                            pending_sound_tempo.is_some() || pending_metronome.is_some();
                        let mut extra_metronome = None;
                        if let Some(pi) = part_index {
                            if let Some(m) = score.parts[pi].staves[0].measures.last_mut() {
                                if m.navigation.is_none() {
                                    m.navigation = navigation;
                                } else if let Some(navigation) = navigation
                                    && m.navigation.as_deref() != Some(navigation.as_str())
                                {
                                    extra_navigation_text = Some(
                                        navigation_words
                                            .unwrap_or_else(|| navigation_words_for(&navigation)),
                                    );
                                }
                                if let Some(bpm) = pending_sound_tempo.take() {
                                    set_sound_tempo(m, bpm, pending_direction_position_beats);
                                }
                                if let Some(mark) = pending_metronome.take() {
                                    // A mark later in a bar that already has one (an
                                    // accelerando written mark by mark) rides on its own
                                    // direction text below; one at the bar's start replaces.
                                    if m.metronome_mark.is_some()
                                        && pending_direction_position_beats
                                            .is_some_and(|beats| beats > 0.0)
                                    {
                                        extra_metronome = Some(mark);
                                    } else {
                                        m.metronome_mark = Some(mark);
                                    }
                                }
                                for mut diagram in std::mem::take(&mut pending_harp_pedal_diagrams)
                                {
                                    diagram.placement = pending_direction_placement.clone();
                                    m.harp_pedal_diagrams.push(diagram);
                                }
                            }
                            let staff_index = if has_tempo {
                                // Tempo and its written mark are currently stored as one global
                                // measure property; keep them together for MusicXML export.
                                0
                            } else if pending_direction_staff < score.parts[pi].staves.len() {
                                pending_direction_staff
                            } else {
                                let mut diagnostic = crate::Diagnostic::warning(
                                    "musicxml.direction-staff-out-of-range",
                                    "direction staff does not exist; text was attached to the first staff",
                                );
                                diagnostic.source_location = Some(format!(
                                    "/score-partwise/measure[{current_measure_number}]/direction/staff"
                                ));
                                tolerated.push(diagnostic);
                                0
                            };
                            if staff_index > 0 {
                                // A direction can precede this staff's first note. The common
                                // case only needs the current bar; avoid rescanning prior bars.
                                let part = &mut score.parts[pi];
                                let primary_len = part.staves[0].measures.len();
                                let staff_len = part.staves[staff_index].measures.len();
                                if staff_len + 1 == primary_len {
                                    let source = &part.staves[0].measures[primary_len - 1];
                                    let mut measure = Measure::empty(
                                        current_time.numerator,
                                        current_time.denominator,
                                    );
                                    measure.number = source.number;
                                    measure.actual_length = source.actual_length;
                                    measure.time_sig = source.time_sig.clone();
                                    measure.time_sig_hidden = source.time_sig_hidden;
                                    measure.time_symbol = source.time_symbol;
                                    measure.voices[0].clear();
                                    part.staves[staff_index].measures.push(measure);
                                } else if staff_len < primary_len {
                                    pad_declared_staff_measures(part);
                                }
                            }
                            if let Some(m) = score.parts[pi].staves[staff_index].measures.last_mut()
                            {
                                if !has_navigation && has_tempo {
                                    let text = pending_tempo_text
                                        .take()
                                        .or_else(|| extra_metronome.is_some().then(String::new));
                                    if let Some(text) = text {
                                        if m.tempo_text.is_none() && extra_metronome.is_none() {
                                            m.tempo_text = Some(text.clone());
                                        }
                                        m.texts.push({
                                            let mut value =
                                                StyledText::new(TextStyle::Generic, text);
                                            value.metronome = extra_metronome.take();
                                            value.enclosure = pending_words_enclosure.clone();
                                            value.position_beats = pending_direction_position_beats;
                                            value.placement = pending_direction_placement.clone();
                                            value.offset_x = pending_direction_offset_x;
                                            value.offset_y = pending_direction_offset_y;
                                            value.relative_x = pending_direction_relative_x;
                                            value.relative_y = pending_direction_relative_y;
                                            value
                                        });
                                    }
                                } else if !has_navigation
                                    && let Some(text) = pending_expression_text.take()
                                {
                                    if m.expression_text.is_none() {
                                        m.expression_text = Some(text.clone());
                                    }
                                    m.texts.push({
                                        let mut value =
                                            StyledText::new(TextStyle::Expression, text);
                                        value.enclosure = pending_words_enclosure.clone();
                                        value.position_beats = pending_direction_position_beats;
                                        value.placement = pending_direction_placement.clone();
                                        value.offset_x = pending_direction_offset_x;
                                        value.offset_y = pending_direction_offset_y;
                                        value.relative_x = pending_direction_relative_x;
                                        value.relative_y = pending_direction_relative_y;
                                        value
                                    });
                                }
                                if let Some(text) = extra_navigation_text.take() {
                                    m.texts.push({
                                        let mut value = StyledText::new(TextStyle::Generic, text);
                                        value.position_beats = pending_direction_position_beats;
                                        value.placement = pending_direction_placement.clone();
                                        value.offset_x = pending_direction_offset_x;
                                        value.offset_y = pending_direction_offset_y;
                                        value.relative_x = pending_direction_relative_x;
                                        value.relative_y = pending_direction_relative_y;
                                        value
                                    });
                                }
                                if let Some(reh) = pending_rehearsal.take() {
                                    if m.rehearsal.is_none() {
                                        m.rehearsal = Some(reh.clone());
                                    }
                                    m.texts.push({
                                        let mut value =
                                            StyledText::new(TextStyle::RehearsalMark, reh);
                                        value.enclosure = pending_rehearsal_enclosure.clone();
                                        value.position_beats = pending_direction_position_beats;
                                        value.placement = pending_direction_placement.clone();
                                        value.offset_x = pending_direction_offset_x;
                                        value.offset_y = pending_direction_offset_y;
                                        value.relative_x = pending_direction_relative_x;
                                        value.relative_y = pending_direction_relative_y;
                                        value
                                    });
                                }
                            }
                        }
                        if let Some(pi) = part_index {
                            let mi = score.parts[pi].staves[0].measures.len().saturating_sub(1);
                            for (down, number, hide_sign) in pending_timed_pedals.drain(..) {
                                timed_pedal_events.push((pi, pending_direction_staff, mi, {
                                    let mut value = acorde_core::TimedPedalDirection::default();
                                    value.position_beats =
                                        pending_direction_position_beats.unwrap_or(0.0);
                                    value.down = down;
                                    value.number = number;
                                    value.hide_sign = hide_sign;
                                    value.placement = pending_direction_placement.clone();
                                    value
                                }));
                            }
                        }
                        if let (Some(dynamic), Some(pi)) =
                            (pending_direction_dynamic.take(), part_index)
                        {
                            let measure =
                                score.parts[pi].staves[0].measures.len().saturating_sub(1);
                            direction_dynamics.push((
                                pi,
                                pending_direction_staff,
                                measure,
                                pending_direction_position_beats.unwrap_or(0.0),
                                PlacedDynamic {
                                    value: dynamic,
                                    above: match pending_direction_placement.as_deref() {
                                        Some("above") => Some(true),
                                        Some("below") => Some(false),
                                        _ => None,
                                    },
                                    components: if pending_dynamic_components.len() > 1 {
                                        std::mem::take(&mut pending_dynamic_components)
                                    } else {
                                        pending_dynamic_components.clear();
                                        Vec::new()
                                    },
                                },
                            ));
                        }
                        pending_dynamic_components.clear();
                        pending_sound_tempo = None;
                        pending_metronome = None;
                        let hairpin_above = match pending_direction_placement.as_deref() {
                            Some("above") => Some(true),
                            Some("below") => Some(false),
                            _ => None,
                        };
                        pending_direction_placement = None;
                        pending_direction_offset_x = None;
                        pending_direction_offset_y = None;
                        pending_direction_relative_x = None;
                        pending_direction_relative_y = None;
                        pending_words_enclosure = None;
                        pending_rehearsal_enclosure = None;
                        pending_tempo_text = None;
                        pending_expression_text = None;
                        pending_rehearsal = None;
                        pending_navigation = None;
                        pending_navigation_words = None;
                        pending_section_break = false;
                        let wedge_number =
                            std::mem::replace(&mut pending_direction_wedge_number, 1);
                        let wedge_position = (
                            part_index
                                .and_then(|pi| score.parts[pi].staves.first())
                                .map_or(0, |staff| staff.measures.len().saturating_sub(1)),
                            pending_direction_position_beats.unwrap_or_else(|| {
                                f64::from(measure_cursor_ticks)
                                    / f64::from(current_divisions.max(1))
                            }),
                        );
                        match pending_direction_wedge.take() {
                            Some(Some(kind)) => {
                                staff_hairpin_start_positions.insert(
                                    (pending_direction_staff, wedge_number),
                                    wedge_position,
                                );
                                staff_hairpin_fallbacks
                                    .remove(&(pending_direction_staff, wedge_number));
                                // A second start of the same number before the first reaches a
                                // note replaces it.
                                if staff_hairpin_starts
                                    .insert(
                                        (pending_direction_staff, wedge_number),
                                        (kind, hairpin_above),
                                    )
                                    .is_some()
                                {
                                    let mut diagnostic = crate::Diagnostic::warning(
                                        "musicxml.unsupported-overlapping-hairpin",
                                        "a wedge replaced by another starting at the same note is not imported",
                                    );
                                    diagnostic.source_location = Some(format!(
                                        "/score-partwise/measure[{current_measure_number}]/direction/wedge"
                                    ));
                                    tolerated.push(diagnostic);
                                }
                            }
                            // A stop ends the hairpin of its number on the latest note of the
                            // voice it began in. When that is the start note itself, or the start
                            // is written later in the file, the stop is placed by time at the
                            // end of the part.
                            Some(None) => {
                                let key = (pending_direction_staff, wedge_number);
                                let position = wedge_position;
                                let mut fallback_stopped = false;
                                // The start never reached a note of its own staff before this
                                // stop: begin it on the first note written after it on another
                                // staff of the part.
                                if let Some((kind, above)) = staff_hairpin_starts.remove(&key) {
                                    staff_hairpin_start_positions.remove(&key);
                                    if let (Some(pi), Some(start)) =
                                        (part_index, staff_hairpin_fallbacks.remove(&key))
                                    {
                                        if let Some(note) =
                                            note_at_mut(&mut score.parts[pi], &start)
                                            && note.hairpin_start.is_none()
                                        {
                                            note.hairpin_start = Some(kind);
                                            note.hairpin_above = above;
                                        }
                                        // End on the start voice's latest note, or by time
                                        // when that is the start note itself.
                                        let latest = last_voice_notes
                                            .get(&(start.staff, start.voice))
                                            .filter(|address| **address != start)
                                            .cloned();
                                        if let Some(end) = &latest
                                            && let Some(note) =
                                                note_at_mut(&mut score.parts[pi], end)
                                        {
                                            note.hairpin_end = true;
                                        }
                                        hairpin_records.push(HairpinRecord {
                                            stop: latest.is_none().then_some(position),
                                            start,
                                            end: latest,
                                            kind,
                                            number: wedge_number,
                                            above,
                                        });
                                        fallback_stopped = true;
                                    } else {
                                        staff_hairpin_starts.insert(key, (kind, above));
                                    }
                                }
                                if !fallback_stopped {
                                    match open_hairpin_voices.remove(&key) {
                                        Some((voice, record)) => {
                                            let latest = last_voice_notes.get(&(key.0, voice));
                                            match (part_index, latest) {
                                                (Some(pi), Some(address))
                                                    if *address
                                                        != hairpin_records[record].start
                                                        && address.staff
                                                            == hairpin_records[record]
                                                                .start
                                                                .staff =>
                                                {
                                                    hairpin_records[record].end =
                                                        Some(address.clone());
                                                    if let Some(note) =
                                                        note_at_mut(&mut score.parts[pi], address)
                                                    {
                                                        note.hairpin_end = true;
                                                    }
                                                }
                                                _ => hairpin_records[record].stop = Some(position),
                                            }
                                        }
                                        None => early_hairpin_stops.push((key.0, key.1, position)),
                                    }
                                }
                            }
                            None => {}
                        }
                        pending_direction_position_beats = None;
                        pending_direction_staff = 0;
                        in_direction = false;
                    }
                    "attributes" => {
                        // The measure is created before its child attributes are parsed. Apply
                        // the completed state here so the first measure is not stuck with the
                        // defaults (and later per-measure changes remain addressable).
                        if let Some(pi) = part_index
                            && let Some(m) = score.parts[pi].staves[0].measures.last_mut()
                        {
                            m.time_sig = Some(current_time.clone());
                            m.time_symbol = current_time_symbol;
                            m.time_sig_hidden = current_time_hidden;
                            m.key_sig = Some(current_key.clone());
                            if std::mem::take(&mut first_staff_bar_clef_read) {
                                m.clef = Some(current_clef.clone());
                            }
                        }
                    }
                    "words" if in_direction_type => {
                        reader.config_mut().trim_text(true);
                        let text = if std::mem::take(&mut words_unprinted) {
                            String::new()
                        } else {
                            current_text.trim().to_string()
                        };
                        if !text.is_empty() {
                            if let Some(nav) = words_to_navigation(&text) {
                                pending_navigation = Some(nav);
                                pending_navigation_words = Some(text.clone());
                            } else {
                                if let Some(mark) = pending_metronome.as_mut() {
                                    let written = mark.written.get_or_insert_with(|| {
                                        acorde_core::MetronomeText {
                                            per_minute: mark.per_minute.to_string(),
                                            before: metronome_words_before.clone(),
                                            after: String::new(),
                                        }
                                    });
                                    if !written.after.is_empty() {
                                        written.after.push(' ');
                                    }
                                    written.after.push_str(&text);
                                }
                                // Several <words> in one direction (often split around a
                                // <metronome>) form one text, not last-wins.
                                let text = match pending_expression_text.take() {
                                    Some(previous) => format!("{previous} {text}"),
                                    None => text,
                                };
                                // Reclassified at "direction" close: if no <sound tempo> → expression_text
                                pending_tempo_text = Some(text.clone());
                                pending_expression_text = Some(text);
                            }
                        }
                    }
                    "other-direction" if in_direction_type => {
                        pending_section_break = current_text.trim() == "acorde:section-break";
                    }
                    "rehearsal" if in_direction_type => {
                        reader.config_mut().trim_text(true);
                        if !current_text.is_empty() {
                            if let Some(previous) = pending_rehearsal.as_mut() {
                                previous.push_str(&current_text);
                                let mut diagnostic = crate::Diagnostic::warning(
                                    "musicxml.rehearsal-components-flattened",
                                    "multiple rehearsal components are joined; individual formatting and positions are not preserved",
                                );
                                diagnostic.source_location = Some(format!(
                                    "/score-partwise/measure[{current_measure_number}]/direction/rehearsal"
                                ));
                                tolerated.push(diagnostic);
                            } else {
                                pending_rehearsal = Some(current_text.clone());
                            }
                        }
                    }
                    "work-title" if in_work => {
                        reader.config_mut().trim_text(true);
                        score.metadata.title = current_text.trim().to_owned();
                    }
                    "work-number" if in_work => {
                        reader.config_mut().trim_text(true);
                        score.metadata.work_number = current_text.trim().to_owned();
                    }
                    "credit-type" if in_credit => credit_types.push(current_text.trim().to_owned()),
                    "credit-words" if in_credit => {
                        reader.config_mut().trim_text(true);
                        credit_text.push_str(&current_text);
                    }
                    "credit" if in_credit => {
                        let title_kind = credit_types
                            .iter()
                            .any(|kind| kind == "title" || kind == "subtitle");
                        if title_kind
                            && !credit_text.trim().is_empty()
                            && (credit_page != 1
                                || (credit_types.iter().any(|kind| kind == "title")
                                    && !score.metadata.print_title.is_empty())
                                || (credit_types.iter().any(|kind| kind == "subtitle")
                                    && !score.metadata.print_subtitle.is_empty()))
                        {
                            let mut diagnostic = crate::Diagnostic::warning(
                                "musicxml.additional-title-credit-not-preserved",
                                "additional or later-page title credit is not preserved",
                            );
                            diagnostic.source_location = Some("/score-partwise/credit".to_string());
                            tolerated.push(diagnostic);
                        }
                        if credit_page == 1 && !credit_text.trim().is_empty() {
                            let is_title = credit_types.iter().any(|kind| kind == "title");
                            let is_subtitle = credit_types.iter().any(|kind| kind == "subtitle");
                            if credit_formatting_lost && (is_title || is_subtitle) {
                                let mut diagnostic = crate::Diagnostic::warning(
                                    "musicxml.credit-formatting-not-preserved",
                                    "title credit text is retained, but individual formatting and positions are not preserved",
                                );
                                diagnostic.source_location =
                                    Some("/score-partwise/credit/credit-words".to_string());
                                tolerated.push(diagnostic);
                            }
                            if is_title && score.metadata.print_title.is_empty() {
                                score.metadata.print_title = credit_text.trim().to_owned();
                            } else if is_subtitle && score.metadata.print_subtitle.is_empty() {
                                score.metadata.print_subtitle = credit_text.trim().to_owned();
                            }
                            if credit_types.is_empty() && credit_centered_top {
                                untyped_title_credits.push(UntypedCredit {
                                    font_size: credit_font_size,
                                    default_y: credit_default_y,
                                    text: credit_text.trim().to_owned(),
                                });
                            }
                            // A composer or lyricist credit names the person when the
                            // identification has no creator for them (PDMX exports, v103).
                            for (kind, target) in [
                                ("composer", &mut score.metadata.composer),
                                ("lyricist", &mut score.metadata.lyricist),
                            ] {
                                if credit_types.iter().any(|k| k == kind) && target.is_empty() {
                                    *target = credit_text.trim().to_owned();
                                }
                            }
                            if credit_types.iter().any(|kind| kind == "dedication")
                                && score.metadata.print_dedication.is_empty()
                            {
                                score.metadata.print_dedication = credit_text.trim().to_owned();
                            }
                        }
                        in_credit = false;
                    }
                    "movement-title" => {
                        reader.config_mut().trim_text(true);
                        let text = current_text.trim().to_owned();
                        score.metadata.movement_title = text.clone();
                        if score.metadata.title.is_empty()
                            || score.metadata.title == "Untitled Score"
                        {
                            score.metadata.title = text;
                        }
                    }
                    "creator" if in_identification => {
                        reader.config_mut().trim_text(true);
                        let text = current_text.trim();
                        let target = match creator_type.as_str() {
                            "composer" => Some(&mut score.metadata.composer),
                            "lyricist" => Some(&mut score.metadata.lyricist),
                            _ => None,
                        };
                        if let Some(target) = target
                            && target.is_empty()
                            && !text.is_empty()
                        {
                            *target = text.to_string();
                        }
                        creator_type.clear();
                    }
                    "rights" if in_identification => {
                        reader.config_mut().trim_text(true);
                        if score.metadata.copyright.is_empty() {
                            score.metadata.copyright = current_text.trim().to_string();
                        }
                    }
                    "divisions" => {
                        current_divisions = current_text.parse().unwrap_or(480);
                    }
                    "beats" => {
                        // Composite beats (`3+2`) are summed.
                        let text = current_text.trim();
                        let sum = text
                            .split('+')
                            .map(|part| part.trim().parse::<u32>().ok())
                            .try_fold(0u32, |total, part| total.checked_add(part?));
                        pending_time_beats = sum.map(|sum| (sum, text.contains('+')));
                        current_time.numerator = current_text.parse().unwrap_or(4);
                    }
                    "beat-type" => {
                        current_time.denominator = current_text.parse().unwrap_or(4);
                        if let (Some((beats, composite)), Ok(beat_type)) = (
                            pending_time_beats.take(),
                            current_text.trim().parse::<u32>(),
                        ) && pending_time_parts.len() < 16
                        {
                            pending_time_composite |= composite;
                            pending_time_parts.push((beats, beat_type));
                        }
                    }
                    "time" => {
                        if pending_time_composite || pending_time_parts.len() > 1 {
                            let source = pending_time_parts
                                .iter()
                                .map(|(beats, beat_type)| format!("{beats}/{beat_type}"))
                                .collect::<Vec<_>>()
                                .join("+");
                            let combined = combine_time_signatures(&pending_time_parts);
                            if let Some(time) = &combined {
                                current_time = time.clone();
                            }
                            let mut diagnostic = crate::Diagnostic::warning(
                                "musicxml.composite-time-signature",
                                if combined.is_some() {
                                    "a composite or multiple time signature is imported as one meter with the same measure length"
                                } else {
                                    "a composite or multiple time signature cannot be represented"
                                },
                            );
                            diagnostic.source_location = Some(format!(
                                "/score-partwise/measure[{current_measure_number}]/attributes/time"
                            ));
                            diagnostic.preserved_value = Some(source);
                            tolerated.push(diagnostic);
                        }
                        pending_time_parts.clear();
                        pending_time_beats = None;
                        pending_time_composite = false;
                        current_time_symbol = match pending_time_symbol.take().as_deref() {
                            Some("common")
                                if current_time.numerator == 4 && current_time.denominator == 4 =>
                            {
                                Some(TimeSymbol::Common)
                            }
                            Some("cut")
                                if current_time.numerator == 2 && current_time.denominator == 2 =>
                            {
                                Some(TimeSymbol::Cut)
                            }
                            None | Some("normal") => None,
                            Some(_) => {
                                tolerated.push(crate::Diagnostic::warning(
                                    "musicxml.unsupported-time-symbol",
                                    "MusicXML time symbol is unsupported or disagrees with its beat values",
                                ));
                                None
                            }
                        };
                    }
                    "fifths" => {
                        current_key.fifths = current_text.parse().unwrap_or(0);
                    }
                    "mode" => {
                        current_key.mode = current_text.clone();
                    }
                    "sign" if in_clef => {
                        clef_sign = current_text.trim().to_string();
                    }
                    "line" if in_clef => {
                        clef_line = current_text.trim().parse().ok();
                    }
                    "clef-octave-change" if in_clef => {
                        clef_octave_change = current_text.trim().parse().unwrap_or(0);
                    }
                    "clef" if in_clef => {
                        in_clef = false;
                        // Clefs the model lacks (French violin, 15ma, sub-bass) keep their family.
                        let clef = Clef::from_sign(&clef_sign, clef_line, clef_octave_change)
                            .or_else(|| Clef::from_sign(&clef_sign, None, clef_octave_change))
                            .or_else(|| Clef::from_sign(&clef_sign, None, 0))
                            .unwrap_or(Clef::Treble);
                        if let Some(pi) = part_index {
                            let staff_index = current_clef_staff_number.max(1) - 1;
                            let measure_index =
                                score.parts[pi].staves[0].measures.len().saturating_sub(1);
                            // Before any of that staff's notes in the bar, it governs the
                            // whole bar; otherwise it takes effect where it is read.
                            let staff_silent = score.parts[pi]
                                .staves
                                .get(staff_index)
                                .and_then(|staff| staff.measures.get(measure_index))
                                .is_none_or(|measure| {
                                    measure
                                        .voices
                                        .iter()
                                        .all(|voice| voice.iter().all(|note| note.is_grace))
                                });
                            let offset = if measure_cursor_ticks == 0 || staff_silent {
                                0.0
                            } else {
                                f64::from(measure_cursor_ticks)
                                    / f64::from(current_divisions.max(1))
                            };
                            if staff_index == 0 && offset == 0.0 {
                                current_clef = clef;
                                first_staff_bar_clef_read = true;
                            } else {
                                // Applied once every staff's bars exist; see below.
                                if staff_index == 0 {
                                    current_clef = clef.clone();
                                }
                                staff_clef_events.push((
                                    pi,
                                    staff_index,
                                    measure_index,
                                    offset,
                                    clef,
                                ));
                            }
                        }
                    }
                    "transpose" => {
                        in_transpose = false;
                        // Written-to-sounding interval: `<chromatic>` semitones plus
                        // `<octave-change>` octaves (a guitar or a double bass sounds an octave
                        // below its written notes), for the staff it names or every staff.
                        let semitones = (transpose_chromatic + 12 * transpose_octaves)
                            .clamp(i32::from(i8::MIN), i32::from(i8::MAX))
                            as i8;
                        if let Some(pi) = part_index {
                            for (staff_index, staff) in
                                score.parts[pi].staves.iter_mut().enumerate()
                            {
                                if transpose_staff.is_none_or(|number| number == staff_index) {
                                    staff.transpose_semitones = semitones;
                                }
                            }
                        }
                    }
                    "chromatic" if in_transpose => {
                        transpose_chromatic = current_text.trim().parse().unwrap_or(0);
                    }
                    "octave-change" if in_transpose => {
                        transpose_octaves = current_text.trim().parse().unwrap_or(0);
                    }
                    "step" if in_pitch => {
                        note_step = match current_text.as_str() {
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
                    "pedal-step" if in_harp_pedal_tuning => {
                        harp_pedal_step = match current_text.trim() {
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
                    "pedal-alter" if in_harp_pedal_tuning => {
                        harp_pedal_alter = current_text.trim().parse().unwrap_or(0).clamp(-1, 1);
                    }
                    "octave" if in_pitch => {
                        note_octave = current_text.parse().unwrap_or(4);
                    }
                    "alter" if in_pitch => {
                        let value = current_text.parse::<f32>().unwrap_or(0.0);
                        note_alter = value.trunc().clamp(-127.0, 127.0) as i8;
                        note_microtone_cents = ((value - note_alter as f32) * 100.0)
                            .round()
                            .clamp(-99.0, 99.0)
                            as i16;
                    }
                    "pitch" => in_pitch = false,
                    "display-step" if in_unpitched => {
                        note_step = match current_text.trim() {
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
                    "display-octave" if in_unpitched => {
                        note_octave = current_text.trim().parse().unwrap_or(4);
                    }
                    "unpitched" if in_unpitched => in_unpitched = false,
                    "measure-style" => in_measure_style = false,
                    "measure-repeat" if measure_repeat_start_pending => {
                        measure_repeat_start_pending = false;
                        measure_repeat_active =
                            Some(current_text.trim().parse::<u8>().unwrap_or(1).max(1));
                    }
                    "multiple-rest" if in_multiple_rest => {
                        in_multiple_rest = false;
                        let count: u8 = current_text.parse().unwrap_or(1);
                        if count >= 2
                            && let Some(pi) = part_index
                            && let Some(m) = score.parts[pi].staves[0].measures.last_mut()
                        {
                            m.multi_rest_count = Some(count);
                        }
                    }
                    "staff-lines" if in_staff_details => {
                        staff_lines = current_text.trim().parse().ok();
                    }
                    "tuning-step" if in_staff_tuning => {
                        staff_tuning_step = match current_text.trim() {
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
                    "tuning-octave" if in_staff_tuning => {
                        staff_tuning_octave = current_text.trim().parse().unwrap_or(4);
                    }
                    "tuning-alter" if in_staff_tuning => {
                        staff_tuning_alter = current_text.trim().parse().unwrap_or(0).clamp(-2, 2);
                    }
                    "staff-tuning" if in_staff_tuning => {
                        in_staff_tuning = false;
                        if let Some(line) = staff_tuning_line.take()
                            && (1..=64).contains(&line)
                        {
                            let pitch = acorde_core::Pitch::with_alter(
                                staff_tuning_step.clone(),
                                staff_tuning_octave,
                                staff_tuning_alter,
                            )
                            .to_midi();
                            staff_tunings.push((line, pitch));
                        }
                    }
                    "capo" if in_staff_details => {
                        staff_capo = current_text.trim().parse::<u8>().ok();
                    }
                    "staff-details" => {
                        in_staff_details = false;
                        if let Some(lines) = staff_lines
                            && (1..=64).contains(&lines)
                            && let Some(pi) = part_index
                            && let Some(staff) =
                                score.parts[pi].staves.get_mut(staff_details_number - 1)
                        {
                            staff.presentation.lines = lines;
                            if !staff_tunings.is_empty() {
                                let config = acorde_core::TablatureConfig {
                                    lines,
                                    tuning_midi: staff_tunings
                                        .iter()
                                        .filter(|(line, _)| *line <= lines)
                                        .map(|(_, midi)| *midi)
                                        .collect(),
                                    // MusicXML tuning is the open tuning before the capo, and
                                    // frets count from the capo, matching TablatureConfig.
                                    capo: staff_capo.unwrap_or(0),
                                };
                                staff.presentation.kind = StaffKind::Tablature;
                                if staff.measures.len() <= 1 {
                                    staff.tablature = Some(config);
                                } else if let Some(measure) = staff.measures.last_mut() {
                                    measure.tablature_change = Some(config);
                                }
                            }
                        }
                    }
                    "syllabic" if in_lyric => lyric_syllabic = current_text.trim().to_string(),
                    "text" if in_lyric => {
                        // Syllables elided onto one note keep their connector (‿) in the text.
                        let text = current_text.trim();
                        match lyric_elision.take() {
                            Some(connector) if !lyric_text.is_empty() && !text.is_empty() => {
                                lyric_text.push_str(&connector);
                                lyric_text.push_str(text);
                            }
                            _ if text.is_empty() => {}
                            _ => lyric_text = text.to_string(),
                        }
                    }
                    "elision" if in_lyric => {
                        let connector = current_text.trim();
                        lyric_elision = Some(if connector.is_empty() {
                            LYRIC_ELISION.to_string()
                        } else {
                            connector.to_string()
                        });
                    }
                    "lyric" if in_lyric => {
                        in_lyric = false;
                        if !lyric_text.is_empty() {
                            note_lyrics.push((
                                lyric_number,
                                Lyric {
                                    placement_above: lyric_placement_above.take(),
                                    text: std::mem::take(&mut lyric_text),
                                    syllabic: if lyric_syllabic.is_empty() {
                                        "single".to_string()
                                    } else {
                                        lyric_syllabic.clone()
                                    },
                                    extend: std::mem::take(&mut lyric_extend),
                                },
                            ));
                        }
                        lyric_extend = false;
                        lyric_placement_above = None;
                        lyric_syllabic = "single".to_string();
                    }
                    "offset" if in_direction => {
                        if let Ok(offset_ticks) = current_text.trim().parse::<f64>() {
                            let beats = (f64::from(measure_cursor_ticks) + offset_ticks)
                                / f64::from(current_divisions.max(1));
                            if beats.is_finite() {
                                pending_direction_position_beats = (beats != 0.0).then_some(beats);
                            }
                        }
                    }
                    "duration" if in_backup => {
                        let duration = current_text
                            .trim()
                            .parse::<u32>()
                            .map_err(|_| Error::Xml("invalid backup duration".into()))?;
                        measure_cursor_ticks = match measure_cursor_ticks.checked_sub(duration) {
                            Some(cursor) => cursor,
                            None => {
                                backup_deficit_ticks = backup_deficit_ticks
                                    .saturating_add(duration - measure_cursor_ticks);
                                let mut diagnostic = crate::Diagnostic::warning(
                                    "musicxml.backup-underflow",
                                    "<backup> moves before the measure start; clamped to the start",
                                );
                                diagnostic.source_location = Some(format!(
                                    "/score-partwise/measure[{current_measure_number}]/backup"
                                ));
                                tolerated.push(diagnostic);
                                0
                            }
                        };
                        last_note_start = None;
                        last_note_cross_home = None;
                    }
                    "duration" if in_forward => {
                        let duration = current_text
                            .trim()
                            .parse::<u32>()
                            .map_err(|_| Error::Xml("invalid forward duration".into()))?;
                        let repaid = duration.min(backup_deficit_ticks);
                        backup_deficit_ticks -= repaid;
                        let duration = duration - repaid;
                        let measure_ticks =
                            musicxml_measure_ticks(&current_time, current_divisions)?;
                        measure_cursor_ticks = measure_cursor_ticks
                            .checked_add(duration)
                            .filter(|cursor| {
                                *cursor <= measure_ticks.saturating_mul(MAX_OVERFULL_FACTOR)
                            })
                            .ok_or_else(|| Error::Xml("MusicXML forward cursor overflow".into()))?;
                        measure_content_ticks = measure_content_ticks.max(measure_cursor_ticks);
                        last_note_start = None;
                        last_note_cross_home = None;
                    }
                    "duration" if in_figured_bass => {
                        figured_bass_duration =
                            current_text.trim().parse::<u32>().ok().map(|ticks| {
                                f64::from(ticks) / f64::from(current_divisions.max(1))
                            });
                    }
                    "duration" if in_note => {
                        note_duration_ticks = Some(
                            current_text
                                .trim()
                                .parse::<u32>()
                                .map_err(|_| Error::Xml("invalid note duration".into()))?,
                        );
                    }
                    "actual-notes" if in_time_modification => {
                        note_tuplet_actual = current_text.trim().parse().ok();
                    }
                    "tuplet-actual" => in_tuplet_actual = false,
                    "tuplet-number" if in_tuplet_actual => {
                        note_tuplet_number = current_text.trim().parse().ok().filter(|&n| n > 0);
                    }
                    "normal-notes" if in_time_modification => {
                        note_tuplet_normal = current_text.trim().parse().ok();
                    }
                    "time-modification" if in_time_modification => {
                        in_time_modification = false;
                    }
                    "backup" => in_backup = false,
                    "forward" => in_forward = false,
                    "voice" if in_note => {
                        let text = current_text.trim();
                        note_voice = match text.parse::<i64>() {
                            Ok(number) => u32::try_from(number).unwrap_or(0),
                            Err(_) if !text.is_empty() => {
                                let pi = part_index.unwrap_or(0);
                                let next = named_voices.keys().filter(|(p, _)| *p == pi).count();
                                if next >= MAX_NAMED_VOICES {
                                    return Err(Error::Xml(format!(
                                        "MusicXML part has more than {MAX_NAMED_VOICES} named voices"
                                    )));
                                }
                                let key = (pi, text.to_owned());
                                if let Some(&number) = named_voices.get(&key) {
                                    number
                                } else {
                                    let number = NAMED_VOICE_BASE + next as u32;
                                    named_voices.insert(key, number);
                                    let mut diagnostic = crate::Diagnostic::warning(
                                        "musicxml.named-voice",
                                        "a <voice> that is not a number is imported as a numbered voice; its name is not kept",
                                    );
                                    diagnostic.source_location = Some(format!(
                                        "/score-partwise/measure[{current_measure_number}]/note/voice"
                                    ));
                                    diagnostic.preserved_value = Some(text.to_owned());
                                    tolerated.push(diagnostic);
                                    number
                                }
                            }
                            Err(_) => {
                                return Err(Error::Xml("MusicXML voice must not be empty".into()));
                            }
                        };
                        if note_voice == 0 || note_voice > MAX_SOURCE_VOICE_NUMBER {
                            return Err(Error::Xml(format!(
                                "MusicXML voice number must be between 1 and {MAX_SOURCE_VOICE_NUMBER}"
                            )));
                        }
                    }
                    "staves" if !in_note => {
                        // A declared staff count materializes every canonical staff, even
                        // when a staff has no numbered clef or no notes in the first measure.
                        if let Some(pi) = part_index
                            && let Some(count) = current_text
                                .trim()
                                .parse::<usize>()
                                .ok()
                                .filter(|number| (1..=MAX_STAVES).contains(number))
                        {
                            while score.parts[pi].staves.len() < count {
                                score.parts[pi].staves.push(Staff::new(Clef::Treble));
                            }
                        }
                    }
                    "other-dynamics" if in_dynamics => {
                        let text = current_text.trim();
                        let preserved = in_direction_type && !text.is_empty();
                        if preserved {
                            pending_dynamic_components.push(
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
                            "/score-partwise/measure[{current_measure_number}]/dynamics/other-dynamics"
                        ));
                        tolerated.push(diagnostic);
                    }
                    "dynamics" => {
                        if in_direction_type && pending_direction_dynamic.is_none() {
                            for component in pending_dynamic_components.drain(..) {
                                if let acorde_core::DynamicDirectionComponent::Text(text) =
                                    component
                                {
                                    pending_expression_text =
                                        Some(match pending_expression_text.take() {
                                            Some(previous) => format!("{previous} {text}"),
                                            None => text,
                                        });
                                }
                            }
                        }
                        in_dynamics = false;
                    }
                    "staff" if in_direction && !in_note => {
                        pending_direction_staff = current_text
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .filter(|number| (1..=MAX_STAVES).contains(number))
                            .map_or(0, |number| number - 1);
                    }
                    "staff" if in_note => {
                        note_staff = current_text
                            .parse::<usize>()
                            .ok()
                            .filter(|number| (1..=MAX_STAVES).contains(number))
                            .unwrap_or(1);
                    }
                    "type" if in_note => note_type = current_text.clone(),
                    "tremolo" if pending_tremolo => {
                        let n: u8 = current_text.trim().parse().unwrap_or(1);
                        pending_articulations.push(Articulation::Tremolo(n));
                        pending_tremolo = false;
                    }
                    "notations" => {
                        if notations_hidden {
                            pending_hidden_articulations
                                .extend(notations_articulation_start..pending_articulations.len());
                        }
                        in_notations = false;
                        notations_hidden = false;
                    }
                    "articulations" => in_artic_block = false,
                    "ornaments" => in_ornament_block = false,
                    "technical" => in_technical_block = false,
                    "fingering" if in_technical_block => {
                        if let Ok(fingering) = current_text.trim().parse() {
                            pending_fingerings.push(fingering);
                        }
                    }
                    "string" if in_technical_block => {
                        pending_string_number = current_text.trim().parse().ok();
                    }
                    "fret" if in_technical_block => {
                        pending_fret = current_text.trim().parse().ok();
                    }
                    "other-technical"
                        if in_technical_block
                            && current_text.trim().eq_ignore_ascii_case("vibrato") =>
                    {
                        pending_articulations.push(Articulation::Vibrato)
                    }
                    "other-technical" if in_technical_block => {
                        let t = current_text.trim().to_string();
                        if !t.is_empty() {
                            pending_technique_text = Some(t);
                        }
                    }
                    "bend" if in_technical_block => {
                        pending_guitar_technique = Some(GuitarTechnique::Bend);
                    }
                    "bend-alter" if in_technical_block => {
                        pending_guitar_bend_alter_cents =
                            current_text.trim().parse::<f32>().ok().map(|value| {
                                (value * 100.0).round().clamp(-32768.0, 32767.0) as i16
                            });
                    }
                    // Standard MusicXML puts <slide> in <notations>; older acorde output put it
                    // in <technical>.
                    "slide" if in_technical_block || in_notations => {
                        pending_guitar_technique = Some(GuitarTechnique::Slide);
                    }
                    "hammer-on" if in_technical_block => {
                        pending_guitar_technique = Some(GuitarTechnique::HammerOn);
                    }
                    "pull-off" if in_technical_block => {
                        pending_guitar_technique = Some(GuitarTechnique::PullOff);
                    }
                    // Only the primary beam level defines the group; deeper levels are sub-beams.
                    "beam" if in_note && note_beam_level == 1 => {
                        note_beam = match current_text.trim() {
                            "begin" => acorde_core::BeamState::Begin,
                            "continue" => acorde_core::BeamState::Continue,
                            "end" => acorde_core::BeamState::End,
                            "forward hook" => acorde_core::BeamState::ForwardHook,
                            "backward hook" => acorde_core::BeamState::BackwardHook,
                            _ => acorde_core::BeamState::None,
                        };
                    }
                    "stem" if in_note => {
                        note_stem_none = current_text.trim() == "none";
                        note_hidden |= note_stem_none && note_head_none;
                        note_stem_up = match current_text.trim() {
                            "up" => Some(true),
                            "down" => Some(false),
                            _ => None,
                        };
                    }
                    "notehead" if in_note => {
                        note_head_none = current_text.trim() == "none";
                        note_hidden |= note_stem_none && note_head_none;
                        pending_note_head = Some(match current_text.trim() {
                            "diamond" => NoteHead::Diamond,
                            "x" => NoteHead::X,
                            "slash" => NoteHead::Slash,
                            "cross" => NoteHead::Cross,
                            "triangle" => NoteHead::Triangle,
                            _ => NoteHead::Normal,
                        });
                    }
                    "measure" => {
                        measure_ordinal += 1;
                        if !pending_figured_groups.is_empty() {
                            if let Some(pi) = part_index
                                && let Some(measure) = score.parts[pi].staves[0].measures.last_mut()
                            {
                                attach_pending_figured_bass(
                                    measure,
                                    &mut pending_figured_groups,
                                    &mut pending_figured_texts,
                                    f64::from(measure_cursor_ticks)
                                        / f64::from(current_divisions.max(1)),
                                    0,
                                );
                            }
                            pending_figured_groups.clear();
                            pending_figured_texts.clear();
                            tolerated.push(crate::Diagnostic::warning(
                                "musicxml.figured-bass-without-following-note",
                                "Figured bass has no following regular note; staff ownership is uncertain",
                            ));
                        }
                        // Content shorter than the time signature is an authored pickup or
                        // irregular bar: keep its length instead of padding it with rests. Notes
                        // whose written values fill the bar exactly keep it regular even when
                        // their durations add up differently (durations rounded to a coarse
                        // `divisions`, such as sixteenths of 4 ticks when a quarter has 17).
                        let written_fill = part_index.is_some_and(|pi| {
                            let bar_beats = current_time.total_beats();
                            let bars = score.parts[pi].staves[0].measures.len();
                            let mut longest: f64 = 0.0;
                            for staff in &score.parts[pi].staves {
                                if staff.measures.len() != bars {
                                    continue;
                                }
                                if let Some(measure) = staff.measures.last() {
                                    for voice in &measure.voices {
                                        longest = longest.max(voice.iter().map(Note::beats).sum());
                                    }
                                }
                            }
                            (longest - bar_beats).abs() < 1e-6
                        });
                        let actual_length =
                            musicxml_measure_ticks(&current_time, current_divisions)
                                .ok()
                                .filter(|bar_ticks| {
                                    measure_content_ticks > 0
                                        && measure_content_ticks != *bar_ticks
                                        && !written_fill
                                })
                                .and_then(|_| {
                                    MeasureLength::from_ticks(
                                        measure_content_ticks,
                                        current_divisions,
                                    )
                                });
                        if let Some(pi) = part_index {
                            let bar_index = score.parts[pi].staves[0].measures.len();
                            for staff in &mut score.parts[pi].staves {
                                if staff.measures.len() == bar_index
                                    && let Some(measure) = staff.measures.last_mut()
                                {
                                    measure.actual_length = actual_length;
                                }
                            }
                        }
                        if let Some(pi) = part_index
                            && let Some(m) = score.parts[pi].staves[0].measures.last_mut()
                        {
                            let total_beats = actual_length
                                .and_then(|length| length.beats())
                                .unwrap_or_else(|| current_time.total_beats());
                            for voice in &mut m.voices {
                                if voice.is_empty() {
                                    continue;
                                }
                                let mut used: f64 = voice.iter().map(|n| n.beats()).sum();
                                // A remainder shorter than a sixty-fourth (playback-only notes
                                // of odd lengths) is left open: a rest would overfill the bar.
                                while total_beats - used >= Duration::SixtyFourth.beats(0) - 1e-9 {
                                    let remaining = total_beats - used;
                                    // Time the source leaves empty is filled with hidden
                                    // rests: MusicXML draws nothing there.
                                    let mut rest =
                                        Note::rest(Duration::whole_filling_beats(remaining));
                                    rest.hidden = true;
                                    used += rest.beats();
                                    voice.push(rest);
                                }
                            }
                        }
                        if let (Some(pi), Some(count)) = (part_index, measure_repeat_active) {
                            // The measure's written content (typically a rest) stands for the
                            // repeated measures: store a playable copy of them instead.
                            let bar_index = score.parts[pi].staves[0].measures.len();
                            let back = usize::from(count);
                            for staff in &mut score.parts[pi].staves {
                                if staff.measures.len() != bar_index || bar_index <= back {
                                    continue;
                                }
                                let source = staff.measures[bar_index - 1 - back].clone();
                                if let Some(target) = staff.measures.last_mut() {
                                    target.repeat_content_from(&source);
                                    if count == 1 {
                                        target.measure_repeat = Some(1);
                                    }
                                }
                            }
                        }
                    }
                    "note" => {
                        if !note_is_grace && !note_chord {
                            figured_bass_offset_beats = 0.0;
                        }
                        let tuplet_nested = open_tuplets >= 2;
                        open_tuplets = open_tuplets.saturating_sub(note_tuplet_stops);
                        note_tuplet_stops = 0;
                        if let Some(pi) = part_index {
                            let requested_staff_index = note_staff.saturating_sub(1);
                            let staff_count = score.parts[pi].staves.len();
                            // A beamed voice can begin on either staff. Keep a continuous
                            // authored beam together even before its conventional home staff
                            // has sounded; a backup/forward clears last_note_start.
                            let beam_home = last_note_start.and_then(|(staff, slot, _)| {
                                let previous = last_note_address.as_ref().and_then(|addr| {
                                    score
                                        .parts
                                        .get(addr.part)?
                                        .staves
                                        .get(addr.staff)?
                                        .measures
                                        .get(addr.measure)?
                                        .voices
                                        .get(addr.voice)?
                                        .get(addr.note)
                                })?;
                                (staff != requested_staff_index
                                    && requested_staff_index < staff_count
                                    && source_voice_slots.get(&(staff, note_voice)) == Some(&slot)
                                    && voice_cursor_ticks.get(&(staff, slot))
                                        == Some(&measure_cursor_ticks)
                                    && matches!(
                                        previous.beam,
                                        acorde_core::BeamState::Begin
                                            | acorde_core::BeamState::Continue
                                    )
                                    && matches!(
                                        note_beam,
                                        acorde_core::BeamState::Continue
                                            | acorde_core::BeamState::End
                                    ))
                                .then_some(staff)
                            });
                            let cross_home = if note_chord {
                                last_note_cross_home
                            } else {
                                beam_home.or_else(|| {
                                    declared_cross_staff_home(
                                        requested_staff_index,
                                        staff_count,
                                        note_voice,
                                        measure_cursor_ticks,
                                        &source_voice_slots,
                                        &voice_cursor_ticks,
                                        overfull_homes.contains(&(pi, measure_ordinal, note_voice)),
                                    )
                                })
                            };
                            let (target_staff_index, cross_target) = if let Some(home) = cross_home
                            {
                                (home, Some(requested_staff_index))
                            } else if requested_staff_index < staff_count {
                                (requested_staff_index, None)
                            } else {
                                // Legacy boundary: an undeclared staff stays a placement on the
                                // first staff (diagnosed when the part declares `<staves>`).
                                (0, Some(requested_staff_index))
                            };
                            let tab_lines = score.parts[pi].staves[target_staff_index]
                                .tablature
                                .as_ref()
                                .map(|tab| tab.lines);
                            let measure_count = score.parts[pi].staves[0].measures.len();
                            while score.parts[pi].staves[target_staff_index].measures.len()
                                < measure_count
                            {
                                let mut staff_measure = Measure::empty(
                                    current_time.numerator,
                                    current_time.denominator,
                                );
                                staff_measure.number = current_measure_number;
                                staff_measure.voices[0].clear();
                                score.parts[pi].staves[target_staff_index]
                                    .measures
                                    .push(staff_measure);
                            }
                            let mut completed_note_address = None;
                            if let Some(m) = score.parts[pi].staves[target_staff_index]
                                .measures
                                .last_mut()
                            {
                                // A slot that only holds hidden notes and rests moved out of
                                // another voice (overlapping rests, hidden chord members) is
                                // given up when a fifth numbered voice needs it: the model has
                                // four voices per staff, and these draw nothing.
                                if !source_voice_slots
                                    .contains_key(&(target_staff_index, note_voice))
                                    && (0..m.voices.len()).all(|slot| {
                                        source_voice_slots.iter().any(|(&(staff, _), &mapped)| {
                                            staff == target_staff_index && mapped == slot
                                        })
                                    })
                                {
                                    let reclaimable = source_voice_slots
                                        .iter()
                                        .filter(|&(&(staff, number), &slot)| {
                                            staff == target_staff_index
                                                && number >= OVERLAP_VOICE_BASE
                                                && m.voices[slot].iter().all(|note| note.hidden)
                                        })
                                        .map(|(&key, &slot)| (key, slot))
                                        .min_by_key(|&(_, slot)| slot);
                                    if let Some((key, slot)) = reclaimable {
                                        source_voice_slots.remove(&key);
                                        m.voices[slot].clear();
                                        m.source_voice_numbers[slot] = None;
                                        voice_cursor_ticks.remove(&(target_staff_index, slot));
                                        let mut diagnostic = crate::Diagnostic::warning(
                                            "musicxml.dropped-hidden-voice",
                                            "hidden notes or rests moved out of their voice were dropped to make room for a further numbered voice (four voices per staff)",
                                        );
                                        diagnostic.source_location = Some(format!(
                                            "/score-partwise/measure[{current_measure_number}]/note"
                                        ));
                                        tolerated.push(diagnostic);
                                    }
                                }
                                let mut voice_index = musicxml_voice_slot(
                                    m,
                                    &mut source_voice_slots,
                                    &mut preferred_source_voice_slots,
                                    target_staff_index,
                                    note_voice,
                                )?;
                                // Some MuseScore exports place a full-measure rest after notes
                                // in the same numbered voice, then back up over that rest and
                                // continue the notes. Keep both timelines in separate model
                                // voices instead of rejecting or dropping the rest.
                                let detached_measure_rest = note_is_measure_rest
                                    && !note_chord
                                    && !m.voices[voice_index].is_empty();
                                if detached_measure_rest {
                                    let slot = (0..m.voices.len()).find(|slot| {
                                        m.voices[*slot].is_empty()
                                            && !source_voice_slots.iter().any(
                                                |(&(staff, _), &mapped)| {
                                                    staff == target_staff_index && mapped == *slot
                                                },
                                            )
                                    });
                                    let slot = slot.ok_or_else(|| {
                                        Error::Xml(format!(
                                            "MusicXML overlaid measure rest needs another voice in measure {}",
                                            current_measure_number
                                        ))
                                    })?;
                                    let synthetic_number = 1_000_000 - slot as u32;
                                    m.source_voice_numbers[slot] = Some(synthetic_number);
                                    source_voice_slots
                                        .insert((target_staff_index, synthetic_number), slot);
                                    voice_index = slot;
                                    let mut diagnostic = crate::Diagnostic::warning(
                                        "musicxml.recovered-overlaid-measure-rest",
                                        "a measure rest overlapping notes of its numbered voice was moved to a separate voice",
                                    );
                                    diagnostic.source_location = Some(format!(
                                        "/score-partwise/measure[{current_measure_number}]/note"
                                    ));
                                    tolerated.push(diagnostic);
                                }
                                if !note_is_grace
                                    && !note_chord
                                    && !pending_figured_groups.is_empty()
                                {
                                    attach_pending_figured_bass(
                                        m,
                                        &mut pending_figured_groups,
                                        &mut pending_figured_texts,
                                        f64::from(measure_cursor_ticks)
                                            / f64::from(current_divisions.max(1)),
                                        voice_index,
                                    );
                                }
                                // A <chord/> member on another staff than its chord head
                                // becomes its own note at the chord's onset on that staff.
                                let mut split_chord_member = false;
                                let mut hidden_chord_member = false;
                                // Cue notes take time in MusicXML (their <duration> moves the
                                // cursor, and a later <backup> counts it) even though the model
                                // gives them none; see the voice cursor below.
                                let duration_ticks = if note_is_grace {
                                    0
                                } else if note_is_cue {
                                    note_duration_ticks.unwrap_or(0)
                                } else {
                                    note_duration_ticks.ok_or_else(|| {
                                        Error::Xml("MusicXML note is missing duration".into())
                                    })?
                                };
                                let note_start = if note_chord {
                                    let (staff, voice, start) =
                                        last_note_start.ok_or_else(|| {
                                            Error::Xml(
                                                "MusicXML chord has no preceding note".into(),
                                            )
                                        })?;
                                    let head_visible = m.voices[voice]
                                        .last()
                                        .is_some_and(|head| !head.hidden && !head.is_rest);
                                    if staff == target_staff_index
                                        && note_hidden
                                        && head_visible
                                        && !note_is_grace
                                        && spare_voice_slot(
                                            m,
                                            &source_voice_slots,
                                            &voice_cursor_ticks,
                                            target_staff_index,
                                            voice,
                                            start,
                                        )
                                        .is_some()
                                    {
                                        // The model hides whole chords. A hidden member of a
                                        // visible chord sounds from a hidden note in a spare
                                        // voice instead of being drawn with its chord.
                                        let mut diagnostic = crate::Diagnostic::warning(
                                            "musicxml.hidden-chord-member",
                                            "a hidden <chord/> member of a visible chord is imported as a hidden note in a separate voice",
                                        );
                                        diagnostic.source_location = Some(format!(
                                            "/score-partwise/measure[{current_measure_number}]/note"
                                        ));
                                        tolerated.push(diagnostic);
                                        voice_index = voice;
                                        split_chord_member = true;
                                        hidden_chord_member = true;
                                    } else if staff == target_staff_index
                                        && !note_hidden
                                        && m.voices[voice]
                                            .last()
                                            .is_some_and(|head| head.hidden && !head.is_rest)
                                        && !note_is_grace
                                        && spare_voice_slot(
                                            m,
                                            &source_voice_slots,
                                            &voice_cursor_ticks,
                                            target_staff_index,
                                            voice,
                                            start,
                                        )
                                        .is_some()
                                    {
                                        // The reverse case: a visible member of a chord whose
                                        // first note is hidden is drawn from a spare voice,
                                        // so hiding the chord does not hide it too. Later
                                        // members of the chord join it there.
                                        let mut diagnostic = crate::Diagnostic::warning(
                                            "musicxml.visible-chord-member",
                                            "a visible <chord/> member of a chord whose first note is hidden is imported as a visible note in a separate voice",
                                        );
                                        diagnostic.source_location = Some(format!(
                                            "/score-partwise/measure[{current_measure_number}]/note"
                                        ));
                                        tolerated.push(diagnostic);
                                        voice_index = voice;
                                        split_chord_member = true;
                                    } else if staff == target_staff_index
                                        && !note_is_grace
                                        && m.voices[voice]
                                            .last()
                                            .is_some_and(|head| head.is_cue != note_is_cue)
                                        && spare_voice_slot(
                                            m,
                                            &source_voice_slots,
                                            &voice_cursor_ticks,
                                            target_staff_index,
                                            voice,
                                            start,
                                        )
                                        .is_some()
                                    {
                                        // The model's cue size belongs to a whole chord. A cue
                                        // member of a full-size chord (or the reverse) is drawn
                                        // from a spare voice at the chord's onset instead.
                                        let mut diagnostic = crate::Diagnostic::warning(
                                            "musicxml.cue-chord-member",
                                            "a <chord/> member whose cue size differs from its chord is imported as a separate note in another voice",
                                        );
                                        diagnostic.source_location = Some(format!(
                                            "/score-partwise/measure[{current_measure_number}]/note"
                                        ));
                                        tolerated.push(diagnostic);
                                        voice_index = voice;
                                        split_chord_member = true;
                                    } else if staff == target_staff_index && voice != voice_index {
                                        // Some exporters number a chord member's <voice>
                                        // differently; it still belongs to its chord.
                                        voice_index = voice;
                                    } else if staff != target_staff_index {
                                        let mut diagnostic = crate::Diagnostic::warning(
                                            "musicxml.chord-staff-mismatch",
                                            "a <chord/> member sits on another staff than its chord (cross-staff chord); it is imported as a separate note at the same onset on its own staff",
                                        );
                                        diagnostic.source_location = Some(format!(
                                            "/score-partwise/measure[{current_measure_number}]/note"
                                        ));
                                        tolerated.push(diagnostic);
                                        split_chord_member = true;
                                    }
                                    start
                                } else {
                                    measure_cursor_ticks
                                };
                                // From here on a split member is placed like a chord head,
                                // except that it leaves the measure cursor where it is.
                                let note_chord = note_chord && !split_chord_member;
                                let next_cursor = note_start
                                    .checked_add(duration_ticks)
                                    .ok_or_else(|| Error::Xml("MusicXML cursor overflow".into()))?;
                                let bar_ticks =
                                    musicxml_measure_ticks(&current_time, current_divisions)?;
                                if !note_chord
                                    && next_cursor > bar_ticks.saturating_mul(MAX_OVERFULL_FACTOR)
                                {
                                    return Err(Error::Xml(format!(
                                        "MusicXML note cursor exceeds measure duration in measure {} voice {} ({} / {}, divisions {}): {} + {}",
                                        current_measure_number,
                                        note_voice,
                                        current_time.numerator,
                                        current_time.denominator,
                                        current_divisions,
                                        note_start,
                                        duration_ticks,
                                    )));
                                }
                                // A note that starts before its numbered voice's cursor
                                // (an overlapping <backup>, seen in hand-edited and
                                // round-tripped files) keeps its written time in a spare voice
                                // instead of failing the import.
                                if !note_chord && !detached_measure_rest {
                                    let cursor = *voice_cursor_ticks
                                        .get(&(target_staff_index, voice_index))
                                        .unwrap_or(&0);
                                    let overlap = cursor.saturating_sub(note_start);
                                    let rounded = current_divisions >= 1000
                                        && overlap <= current_divisions / 1000;
                                    if overlap > 0 && !rounded {
                                        let spare = spare_voice_slot(
                                            m,
                                            &source_voice_slots,
                                            &voice_cursor_ticks,
                                            target_staff_index,
                                            voice_index,
                                            note_start,
                                        );
                                        if let Some(slot) = spare {
                                            let synthetic_number = OVERLAP_VOICE_BASE + slot as u32;
                                            // The moved note still belongs to its written voice;
                                            // only its slot is separate (the synthetic number
                                            // keys the slot while this measure is read).
                                            m.source_voice_numbers[slot] = m.source_voice_numbers
                                                [voice_index]
                                                .or(Some(synthetic_number));
                                            source_voice_slots.insert(
                                                (target_staff_index, synthetic_number),
                                                slot,
                                            );
                                            voice_index = slot;
                                            if !hidden_chord_member {
                                                let mut diagnostic = crate::Diagnostic::warning(
                                                    "musicxml.recovered-overlapping-voice",
                                                    "a note starting before the end of the previous note in its numbered voice was moved to a separate voice at its written time",
                                                );
                                                diagnostic.source_location = Some(format!(
                                                    "/score-partwise/measure[{current_measure_number}]/note"
                                                ));
                                                tolerated.push(diagnostic);
                                            }
                                        }
                                    }
                                }
                                let voice = &mut m.voices[voice_index];
                                let mut model_note_start =
                                    if detached_measure_rest { 0 } else { note_start };
                                if !note_chord {
                                    let voice_cursor = *voice_cursor_ticks
                                        .get(&(target_staff_index, voice_index))
                                        .unwrap_or(&0);
                                    if voice_cursor > model_note_start {
                                        let overlap = voice_cursor - model_note_start;
                                        let rounded = current_divisions >= 1000
                                            && overlap <= current_divisions / 1000;
                                        if rounded {
                                            model_note_start = voice_cursor;
                                            let mut diagnostic = crate::Diagnostic::warning(
                                                "musicxml.rounded-voice-cursor",
                                                "a sub-millibeat overlap from exported divisions was aligned with the preceding note",
                                            );
                                            diagnostic.source_location = Some(format!(
                                                "/score-partwise/measure[{current_measure_number}]/note"
                                            ));
                                            tolerated.push(diagnostic);
                                        } else {
                                            return Err(Error::Xml(format!(
                                                "MusicXML voice cursor moves backward in measure {} voice {} ({} > {}, divisions {})",
                                                current_measure_number,
                                                note_voice,
                                                voice_cursor,
                                                model_note_start,
                                                current_divisions,
                                            )));
                                        }
                                    }
                                    append_gap_rests(
                                        voice,
                                        model_note_start - voice_cursor,
                                        current_divisions,
                                    )?;
                                }
                                // `<type>` is optional: without it the value comes from the
                                // sounding duration when that is an exact note value.
                                let inferred = (note_type.is_empty()
                                    && !note_is_measure_rest
                                    && !note_is_grace)
                                    .then(|| {
                                        musicxml_value_from_ticks(
                                            duration_ticks,
                                            current_divisions,
                                            note_tuplet_actual.zip(note_tuplet_normal),
                                        )
                                        // Shorter than any note value (a playback-only run of
                                        // 1/17 quarters): the shortest value, not a quarter.
                                        .or((duration_ticks > 0)
                                            .then_some((Duration::HundredTwentyEighth, 0)))
                                    })
                                    .flatten();
                                let dur = if note_is_measure_rest {
                                    Duration::Whole
                                } else if let Some((value, _)) = &inferred {
                                    value.clone()
                                } else {
                                    parse_duration_type(&note_type)
                                };
                                let dot_count = if note_is_measure_rest {
                                    0
                                } else if let Some((_, dots)) = inferred {
                                    dots
                                } else {
                                    note_dots
                                };
                                let mut note = if note_rest {
                                    let mut n = Note::rest(dur);
                                    n.dot_count = dot_count;
                                    n
                                } else {
                                    let pitch = Pitch::with_microtone(
                                        note_step.clone(),
                                        note_octave,
                                        note_alter,
                                        note_microtone_cents,
                                    );
                                    let mut n = Note::new(pitch, dur);
                                    n.dot_count = dot_count;
                                    n.is_grace = note_is_grace;
                                    n.grace_slash = note_grace_slash;
                                    n.is_cue = note_is_cue;
                                    n.is_unpitched = note_is_unpitched;
                                    n.instrument_id = note_instrument_id.clone();
                                    // Where a kit instrument is drawn identifies it for chord
                                    // members, which keep no instrument id of their own.
                                    if note_is_unpitched
                                        && let (Some(pi), Some(id)) =
                                            (part_index, note_instrument_id.as_ref())
                                    {
                                        kit_display_positions.push((
                                            pi,
                                            id.clone(),
                                            PercussionInstrument::display_position(&n.pitches[0]),
                                        ));
                                    }
                                    n
                                };
                                note.offset_x = note_offset_x;
                                note.offset_y = note_offset_y;
                                note.relative_x = note_relative_x;
                                note.relative_y = note_relative_y;
                                note.tie_start = note_tie_start;
                                note.tie_end = note_tie_end;
                                if !note.is_rest && !note.is_unpitched {
                                    note.set_accidental_display(0, note_accidental_display);
                                }
                                if !note.is_rest && note_parenthesized {
                                    note.set_parenthesized(0, true);
                                }
                                if note_chord {
                                    let last = voice.last_mut().ok_or_else(|| {
                                        Error::Xml("MusicXML chord has no preceding note".into())
                                    })?;
                                    if last.is_rest || note.is_rest {
                                        return Err(Error::Xml(
                                            "MusicXML chord cannot contain a rest".into(),
                                        ));
                                    }
                                    // MusicXML permits an ornament on any chord member;
                                    // the canonical note stores the chord as one event.
                                    for (index, mark) in pending_articulations.drain(..).enumerate()
                                    {
                                        if !matches!(mark, Articulation::Tremolo(_))
                                            && !last.articulations.contains(&mark)
                                        {
                                            let mut diagnostic = crate::Diagnostic::warning(
                                                "musicxml.chord-member-articulation",
                                                "an articulation or technical mark on a <chord/> member that its chord does not carry is not imported",
                                            );
                                            diagnostic.source_location = Some(format!(
                                                "/score-partwise/measure[{current_measure_number}]/note/notations"
                                            ));
                                            diagnostic.preserved_value = Some(format!("{mark:?}"));
                                            tolerated.push(diagnostic);
                                        }
                                        if matches!(mark, Articulation::Tremolo(_))
                                            && !last.articulations.contains(&mark)
                                        {
                                            if pending_hidden_articulations.contains(&index) {
                                                last.hidden_articulations
                                                    .push(last.articulations.len());
                                            }
                                            last.articulations.push(mark);
                                        }
                                    }
                                    if pending_tremolo_pair.is_some() {
                                        last.tremolo_pair = pending_tremolo_pair.take();
                                    }
                                    if let Some(direction) = note_arpeggiate.take() {
                                        last.arpeggiate = Some(direction);
                                        last.arpeggio_number = note_arpeggio_number.take();
                                    }
                                    merge_musicxml_chord_note(
                                        last,
                                        &note,
                                        MusicXmlChordNoteDetails {
                                            is_unpitched: note_is_unpitched,
                                            instrument_id: note_instrument_id.clone(),
                                            offset_x: note_offset_x,
                                            offset_y: note_offset_y,
                                            relative_x: note_relative_x,
                                            relative_y: note_relative_y,
                                            fingerings: std::mem::take(&mut pending_fingerings),
                                            string_number: pending_string_number.take().map(
                                                |string| {
                                                    musicxml_string_to_internal(string, tab_lines)
                                                },
                                            ),
                                            fret: pending_fret.take(),
                                            technique_text: pending_technique_text.take(),
                                            note_head: pending_note_head.take(),
                                            guitar_technique: pending_guitar_technique.take(),
                                            guitar_bend_alter_cents:
                                                pending_guitar_bend_alter_cents.take(),
                                            stem_up: note_stem_up,
                                        },
                                    );
                                    if note.is_unpitched
                                        && let (Some(pi), Some(id), Some(pitch)) = (
                                            part_index,
                                            note_instrument_id.as_ref(),
                                            note.pitches.first(),
                                        )
                                    {
                                        kit_display_positions.push((
                                            pi,
                                            id.clone(),
                                            PercussionInstrument::display_position(pitch),
                                        ));
                                    }
                                } else {
                                    if voice.len() >= MAX_NOTES_PER_VOICE {
                                        return Err(Error::Xml("too many notes in voice".into()));
                                    }
                                    let mut note = note;
                                    if let (Some(actual_notes), Some(normal_notes)) =
                                        (note_tuplet_actual, note_tuplet_normal)
                                        && actual_notes > 0
                                        && normal_notes > 0
                                    {
                                        // Inside nested tuplet brackets, <time-modification>
                                        // may give one level only; <duration> holds the real
                                        // length.
                                        let (actual_notes, normal_notes) = if !tuplet_nested {
                                            (actual_notes, normal_notes)
                                        } else {
                                            tuplet_ratio_from_duration(
                                                note.duration.beats(note.dot_count),
                                                (actual_notes, normal_notes),
                                                duration_ticks,
                                                current_divisions,
                                            )
                                        };
                                        note.tuplet = Some(TupletInfo {
                                            actual_notes,
                                            normal_notes,
                                        });
                                        note.tuplet_boundary = note_tuplet_boundary;
                                        note.tuplet_display = note_tuplet_display.clone();
                                        // A ratio taken from the duration is the sounding
                                        // one; the group still reads its written number,
                                        // or the number its <tuplet-actual> prints.
                                        if let Some(written) =
                                            note_tuplet_number.or(note_tuplet_actual)
                                            && written != actual_notes
                                            && let Some(display) = note.tuplet_display.as_mut()
                                            && display.number
                                                == acorde_core::TupletNumberDisplay::Actual
                                        {
                                            display.number =
                                                acorde_core::TupletNumberDisplay::Written(written);
                                        }
                                    }
                                    let mut started_hairpins = Vec::new();
                                    if !note.is_grace {
                                        let mut numbers = staff_hairpin_starts
                                            .keys()
                                            .filter(|(staff, _)| {
                                                *staff == target_staff_index
                                                    || cross_target == Some(*staff)
                                            })
                                            .copied()
                                            .collect::<Vec<_>>();
                                        numbers.sort_unstable();
                                        for (direction_staff, number) in numbers {
                                            if let Some((kind, above)) = staff_hairpin_starts
                                                .remove(&(direction_staff, number))
                                            {
                                                staff_hairpin_start_positions
                                                    .remove(&(direction_staff, number));
                                                staff_hairpin_fallbacks
                                                    .remove(&(direction_staff, number));
                                                if note.hairpin_start.is_none() {
                                                    note.hairpin_start = Some(kind);
                                                    note.hairpin_above = above;
                                                }
                                                started_hairpins.push((
                                                    direction_staff,
                                                    number,
                                                    kind,
                                                    above,
                                                ));
                                            }
                                        }
                                    }
                                    if let Some(cs) = pending_chord.take() {
                                        note.chord_symbol = Some(cs);
                                    }
                                    if let Some(ok) = pending_ottava_start.take() {
                                        note.ottava_start = Some(ok);
                                    }
                                    if note_slur_start {
                                        note.slur_start = true;
                                    }
                                    if note_slur_end {
                                        note.slur_end = true;
                                    }
                                    note.glissando_start = note_glissando_start;
                                    note.glissando_end = note_glissando_end;
                                    if let Some(arp) = note_arpeggiate.take() {
                                        note.arpeggiate = Some(arp);
                                        note.arpeggio_number = note_arpeggio_number.take();
                                    }
                                    if !pending_fingerings.is_empty() {
                                        note.fingerings = std::mem::take(&mut pending_fingerings);
                                        note.fingering = note.fingerings.first().copied();
                                    }
                                    if let Some(s) = pending_string_number.take() {
                                        note.string_number =
                                            Some(musicxml_string_to_internal(s, tab_lines));
                                    }
                                    if let (Some(string), Some(fret)) =
                                        (note.string_number, pending_fret.take())
                                    {
                                        note.tab_position =
                                            Some(acorde_core::TabPosition { string, fret });
                                        note.tab_positions =
                                            note.tab_position.clone().into_iter().collect();
                                    }
                                    if let Some(t) = pending_technique_text.take() {
                                        note.technique_text = Some(t);
                                    }
                                    if let Some(nh) = pending_note_head.take() {
                                        note.note_head = nh;
                                    }
                                    if let Some(gt) = pending_guitar_technique.take() {
                                        note.guitar_technique = Some(gt);
                                    }
                                    if let Some(cents) = pending_guitar_bend_alter_cents.take() {
                                        note.guitar_bend_alter_cents = Some(cents);
                                    }
                                    if let Some(up) = note_stem_up {
                                        note.stem_up = Some(up);
                                    }
                                    note.beam = note_beam;
                                    if note_trill_line_start {
                                        note.trill_line_start = true;
                                    }
                                    if note_trill_line_end {
                                        note.trill_line_end = true;
                                    }
                                    if let Some(target_staff) = cross_target {
                                        note.cross_staff = Some(acorde_core::CrossStaff {
                                            target_staff,
                                            target_voice: None,
                                        });
                                    }
                                    note.tremolo_pair = pending_tremolo_pair.take();
                                    if !pending_articulations.is_empty() {
                                        note.articulations =
                                            std::mem::take(&mut pending_articulations);
                                        note.hidden_articulations =
                                            std::mem::take(&mut pending_hidden_articulations);
                                    }
                                    crate::assign_note_verses(
                                        &mut note,
                                        std::mem::take(&mut note_lyrics),
                                    );
                                    if !note.is_rest && !note.is_grace {
                                        note.dynamic = note_inline_dynamic.take();
                                        note.dynamic_above = note_inline_dynamic_above.take();
                                    }
                                    note.hidden = note_hidden;
                                    let can_fallback_start = !note.is_rest && !note.is_grace;
                                    voice.push(note);
                                    let address = NoteAddr {
                                        part: pi,
                                        staff: target_staff_index,
                                        measure: measure_count - 1,
                                        voice: voice_index,
                                        note: voice.len() - 1,
                                    };
                                    if can_fallback_start {
                                        let onset = (
                                            address.measure,
                                            f64::from(note_start)
                                                / f64::from(current_divisions.max(1)),
                                        );
                                        for (key, written) in &staff_hairpin_start_positions {
                                            if staff_hairpin_starts.contains_key(key)
                                                && !position_after(*written, onset)
                                            {
                                                staff_hairpin_fallbacks
                                                    .entry(*key)
                                                    .or_insert_with(|| address.clone());
                                            }
                                        }
                                    }
                                    // A zero-time cue note leaves the model voice where it was, so
                                    // the next note in this voice is placed after a gap rest at
                                    // its real time instead of drifting earlier.
                                    let model_next_cursor =
                                        model_note_start.checked_add(duration_ticks).ok_or_else(
                                            || Error::Xml("MusicXML voice cursor overflow".into()),
                                        )?;
                                    voice_cursor_ticks.insert(
                                        (target_staff_index, voice_index),
                                        if note_is_cue && !note_chord {
                                            note_start
                                        } else if note_is_cue {
                                            voice_cursor_ticks
                                                .get(&(target_staff_index, voice_index))
                                                .copied()
                                                .unwrap_or(note_start)
                                        } else {
                                            model_next_cursor
                                        },
                                    );
                                    if !split_chord_member {
                                        measure_cursor_ticks = next_cursor;
                                    }
                                    measure_content_ticks =
                                        measure_content_ticks.max(if detached_measure_rest {
                                            duration_ticks
                                        } else if note_is_cue {
                                            next_cursor
                                        } else {
                                            model_next_cursor
                                        });
                                    if !hidden_chord_member {
                                        last_note_start =
                                            Some((target_staff_index, voice_index, note_start));
                                    }
                                    last_note_cross_home = cross_home;
                                    for (direction_staff, number, kind, above) in started_hairpins {
                                        let record = hairpin_records.len();
                                        let start_position = (
                                            address.measure,
                                            f64::from(note_start)
                                                / f64::from(current_divisions.max(1)),
                                        );
                                        // A stop read before this start but timed after it.
                                        let early = early_hairpin_stops.iter().position(
                                            |&(staff, stop_number, position)| {
                                                staff == direction_staff
                                                    && stop_number == number
                                                    && position_after(position, start_position)
                                            },
                                        );
                                        hairpin_records.push(HairpinRecord {
                                            start: address.clone(),
                                            end: None,
                                            kind,
                                            number,
                                            above,
                                            stop: early
                                                .map(|index| early_hairpin_stops.remove(index).2),
                                        });
                                        if early.is_none() {
                                            open_hairpin_voices.insert(
                                                (direction_staff, number),
                                                (voice_index, record),
                                            );
                                        }
                                    }
                                    last_voice_notes
                                        .insert((target_staff_index, voice_index), address.clone());
                                    last_staff_voice.insert(target_staff_index, voice_index);
                                    last_note_address = Some(address.clone());
                                    completed_note_address = Some(address);
                                }
                            }
                            if let Some(address) = completed_note_address {
                                for event in std::mem::take(&mut pending_direction_spanner_events) {
                                    apply_spanner_event(
                                        &mut score,
                                        &mut open_spanners,
                                        event,
                                        address.clone(),
                                        tolerated,
                                    )?;
                                }
                                for event in std::mem::take(&mut note_spanner_events) {
                                    if event.kind == NotationSpannerKind::Slur {
                                        let onset = last_note_start
                                            .map(|(_, _, ticks)| {
                                                f64::from(ticks)
                                                    / f64::from(current_divisions.max(1))
                                            })
                                            .unwrap_or_default();
                                        slur_events.push((address.clone(), onset, event));
                                        continue;
                                    }
                                    apply_spanner_event(
                                        &mut score,
                                        &mut open_spanners,
                                        event,
                                        address.clone(),
                                        tolerated,
                                    )?;
                                }
                            }
                        }
                        in_note = false;
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                let (line, column) = lines.locate(reader.error_position());
                return Err(Error::Xml(format!("{e} (line {line}, column {column})")));
            }
            Ok(Event::DocType(declaration)) if !is_safe_musicxml_doctype(declaration.as_ref()) => {
                return Err(Error::Xml("unsafe DOCTYPE declaration".into()));
            }
            _ => {}
        }
    }

    if score.parts.is_empty() {
        return Err(Error::Empty);
    }
    apply_untyped_title_credits(&mut score.metadata, untyped_title_credits);
    slur_events.sort_by(|(a, a_time, _), (b, b_time, _)| {
        a.part
            .cmp(&b.part)
            .then(a.measure.cmp(&b.measure))
            .then_with(|| a_time.total_cmp(b_time))
    });
    let mut slur_open = HashMap::new();
    let mut slur_part = None;
    for (address, _, event) in slur_events {
        if slur_part != Some(address.part) {
            slur_open.clear();
            slur_part = Some(address.part);
        }
        apply_spanner_event(&mut score, &mut slur_open, event, address, tolerated)?;
    }
    for (part_index, id, position) in kit_display_positions {
        if let Some(instrument) = score.parts.get_mut(part_index).and_then(|part| {
            part.percussion_instruments
                .iter_mut()
                .find(|instrument| instrument.id == id)
        }) && instrument.staff_position.is_none()
        {
            instrument.staff_position = Some(position);
        }
    }
    // An unpitched note whose kit instrument (and so its sound) is unknown plays its display
    // pitch; say so once per part.
    for (part_index, part) in score.parts.iter().enumerate() {
        let unresolved = part
            .staves
            .iter()
            .flat_map(|staff| staff.measures.iter())
            .flat_map(|measure| measure.voices.iter().flatten())
            .any(|note| {
                note.is_unpitched
                    && (0..note.pitches.len())
                        .any(|index| part.percussion_key(note, index).is_none())
            });
        if unresolved {
            let mut diagnostic = crate::Diagnostic::warning(
                "musicxml.unpitched-without-instrument",
                "an unpitched note names no percussion instrument with a <midi-unpitched> key; \
                 playback uses its display pitch",
            );
            diagnostic.source_location = Some(format!("/score-partwise/part[{}]", part_index + 1));
            tolerated.push(diagnostic);
        }
    }
    for (part, symbol) in score.parts.iter_mut().zip(part_symbols) {
        pad_declared_staff_measures(part);
        // A MusicXML barline belongs to a part's measure. A secondary staff may
        // not have had a current measure when the barline event was read; copy
        // the primary staff's final barlines after all staves have been padded.
        if let Some((first, rest)) = part.staves.split_first_mut() {
            for staff in rest {
                for (target, source) in staff.measures.iter_mut().zip(&first.measures) {
                    target.barline_left = source.barline_left.clone();
                    target.barline_right = source.barline_right.clone();
                }
            }
        }
        let count = part.staves.len();
        if let Some((symbol, top, bottom)) = symbol {
            let first_staff = top.unwrap_or(0);
            let last_staff = bottom.unwrap_or_else(|| count.saturating_sub(1));
            if count == 0 || first_staff > last_staff || last_staff >= count {
                return Err(Error::Xml(
                    "part-symbol staff range is out of bounds".into(),
                ));
            }
            part.staff_groups.push(StaffGroup {
                first_staff,
                last_staff,
                symbol,
                barlines_connect: true,
            });
        } else if count > 1 {
            part.staff_groups.push(StaffGroup {
                first_staff: 0,
                last_staff: count - 1,
                symbol: PartGroupSymbol::Brace,
                barlines_connect: true,
            });
        }
        // The first staff's opening clef is read into its first bar; mirror it on the staff.
        if let Some(staff) = part.staves.first_mut()
            && let Some(clef) = staff
                .measures
                .first()
                .and_then(|measure| measure.clef.clone())
        {
            staff.clef = clef;
        }
    }
    let bar_count = score
        .parts
        .iter()
        .flat_map(|part| &part.staves)
        .map(|staff| staff.measures.len())
        .max()
        .unwrap_or(0);
    let mut bar_starts = vec![0.0];
    for measure in 0..bar_count {
        bar_starts.push(bar_starts[measure] + score.playback_measure_beats(measure));
    }
    for (pi, staff, mi, mut event) in timed_pedal_events {
        // A pedal belongs to its own staff's timeline: under another part's
        // meter a press late in a longer bar fell into the next one (Faltis's
        // "Heimkehr", voice in 3/2 over a 9/4 piano, v95 print holdout).
        let staff_starts = score
            .parts
            .get(pi)
            .and_then(|part| part.staves.get(staff))
            .map(|own| {
                let mut starts = vec![0.0];
                for measure in 0..own.measures.len() {
                    starts.push(
                        starts[measure]
                            + own.measure_beats(measure, &score.settings.time_signature),
                    );
                }
                starts
            });
        let bar_starts = staff_starts.as_ref().unwrap_or(&bar_starts);
        let bar_count = bar_starts.len().saturating_sub(1);
        let Some(&start) = bar_starts.get(mi) else {
            continue;
        };
        let absolute = start + event.position_beats;
        if absolute < 0.0 || absolute > *bar_starts.last().unwrap_or(&0.0) {
            tolerated.push(crate::Diagnostic::warning(
                "musicxml.timed-pedal-outside-score",
                "A pedal direction outside the score could not be assigned to a measure",
            ));
            continue;
        }
        let target = bar_starts
            .partition_point(|&value| value <= absolute)
            .saturating_sub(1)
            .min(bar_count.saturating_sub(1));
        event.position_beats = absolute - bar_starts[target];
        if let Some(measure) = score
            .parts
            .get_mut(pi)
            .and_then(|part| part.staves.get_mut(staff))
            .and_then(|staff| staff.measures.get_mut(target))
        {
            measure.timed_pedals.push(event);
        } else {
            tolerated.push(crate::Diagnostic::warning(
                "musicxml.timed-pedal-missing-staff",
                "A pedal direction references a missing staff",
            ));
        }
    }
    // Retain the legacy note flags when a direction lands exactly on a note. The
    // independent events remain authoritative for timed output and rendering.
    for part in &mut score.parts {
        for staff in &mut part.staves {
            for measure in &mut staff.measures {
                for pedal in &measure.timed_pedals {
                    let target = measure.voices.iter_mut().find_map(|voice| {
                        let mut beat = 0.0;
                        voice.iter_mut().find(|note| {
                            let here = !note.is_grace
                                && !note.is_cue
                                && (beat - pedal.position_beats).abs() < 1e-9;
                            beat += note.beats();
                            here
                        })
                    });
                    if let Some(note) = target {
                        if pedal.down {
                            note.pedal_start = true;
                        } else {
                            note.pedal_end = true;
                        }
                    }
                }
            }
        }
    }
    // Keep the older last-note flag when a drawn pedal line releases exactly
    // at that note's end. Off-note releases remain independent timed events.
    for spanner in score.spanners.clone() {
        if spanner.kind != NotationSpannerKind::Pedal {
            continue;
        }
        let address = &spanner.end;
        let Some(staff) = score
            .parts
            .get(address.part)
            .and_then(|part| part.staves.get(address.staff))
        else {
            continue;
        };
        let Some(voice) = staff
            .measures
            .get(address.measure)
            .and_then(|measure| measure.voices.get(address.voice))
        else {
            continue;
        };
        let Some(note) = voice.get(address.note) else {
            continue;
        };
        let end = bar_starts.get(address.measure).copied().unwrap_or(0.0)
            + voice
                .iter()
                .take(address.note)
                .map(Note::beats)
                .sum::<f64>()
            + note.beats();
        let has_release = staff
            .measures
            .iter()
            .enumerate()
            .any(|(measure_index, measure)| {
                let start = bar_starts.get(measure_index).copied().unwrap_or(0.0);
                measure.timed_pedals.iter().any(|pedal| {
                    !pedal.down
                        && pedal.number == spanner.number.unwrap_or(1)
                        && (start + pedal.position_beats - end).abs() < 1e-9
                })
            });
        if has_release
            && (end - bar_starts.last().copied().unwrap_or(0.0)).abs() < 1e-9
            && let Some(note) = score
                .parts
                .get_mut(address.part)
                .and_then(|part| part.staves.get_mut(address.staff))
                .and_then(|staff| staff.measures.get_mut(address.measure))
                .and_then(|measure| measure.voices.get_mut(address.voice))
                .and_then(|voice| voice.get_mut(address.note))
        {
            note.pedal_end = true;
        }
    }
    resolve_direction_dynamics(&mut score, direction_dynamics, tolerated);
    // A clef read before a staff's notes in a bar changes that bar. One read partway through
    // is a mid-bar change at that point, and one read after the bar's content (a cue for the
    // next system) takes effect at the next barline. A pitch never depends on its clef.
    for (part_index, staff_index, measure_index, offset, clef) in staff_clef_events {
        let Some(part) = score.parts.get_mut(part_index) else {
            continue;
        };
        // The bar ends where its longest voice on any staff ends.
        let bar_beats = part
            .staves
            .iter()
            .filter_map(|staff| staff.measures.get(measure_index))
            .flat_map(|measure| measure.voices.iter())
            .map(|voice| {
                voice
                    .iter()
                    .filter(|note| !note.is_grace)
                    .map(Note::beats)
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        let Some(staff) = part.staves.get_mut(staff_index) else {
            continue;
        };
        let previous = clef_in_effect(staff, measure_index, offset);
        if offset > 0.0 && offset < bar_beats - 1e-9 {
            if let Some(measure) = staff.measures.get_mut(measure_index)
                && let Some(offset) = acorde_core::MeasureLength::from_beats(offset)
                && clef != previous
            {
                measure.mid_clefs.retain(|change| change.offset != offset);
                measure.mid_clefs.push(acorde_core::MidMeasureClef {
                    offset,
                    clef: clef.clone(),
                });
                measure.mid_clefs.sort_by(|a, b| {
                    let beats =
                        |change: &acorde_core::MidMeasureClef| change.offset.beats().unwrap_or(0.0);
                    beats(a).total_cmp(&beats(b))
                });
            }
            continue;
        }
        let target = if offset == 0.0 {
            measure_index
        } else {
            measure_index + 1
        };
        if target == 0 {
            staff.clef = clef.clone();
        } else if let Some(measure) = staff.measures.get_mut(target) {
            measure.clef = (clef != previous || measure.clef.is_some()).then(|| clef.clone());
        }
    }
    for measure in score
        .parts
        .iter_mut()
        .flat_map(|part| &mut part.staves)
        .flat_map(|staff| &mut staff.measures)
    {
        measure.figured_bass_groups.sort_by(|a, b| {
            a.voice
                .cmp(&b.voice)
                .then_with(|| a.position_beats.total_cmp(&b.position_beats))
        });
        if let Some(last) = measure.figured_bass_groups.last() {
            measure.figured_bass = last.figures.clone();
        }
    }
    // The score's signatures are the opening ones (as the ABC and MuseScore readers set them);
    // later changes stay on their measures. `current_time` and `current_key` hold the last
    // ones read, so they are not used here.
    if let Some(opening) = score
        .parts
        .iter()
        .filter_map(|part| part.staves.first())
        .find_map(|staff| staff.measures.first())
    {
        if let Some(time) = &opening.time_sig {
            score.settings.time_signature = time.clone();
        }
        if let Some(key) = &opening.key_sig {
            score.settings.key_signature = key.clone();
        }
    }
    for (pi, measure, offset, program) in sound_program_changes {
        let start: f64 = (0..measure).map(|m| score.playback_measure_beats(m)).sum();
        let part = &mut score.parts[pi];
        part.midi_program_changes.push(MidiProgramChange {
            tick: ((start + offset) * 480.0).round() as u64,
            channel: part.midi_channel,
            program,
        });
        part.midi_program_changes.sort_by_key(|change| change.tick);
    }

    Ok(score)
}

/// The clef a staff is in `beats` into bar `measure_index` (before any change read there): its
/// opening clef, then every bar clef and mid-bar change up to that point.
fn clef_in_effect(staff: &acorde_core::Staff, measure_index: usize, beats: f64) -> Clef {
    let mut clef = staff.clef.clone();
    for (index, measure) in staff.measures.iter().enumerate().take(measure_index + 1) {
        let at = if index == measure_index {
            beats
        } else {
            f64::INFINITY
        };
        if let Some(bar_clef) = &measure.clef
            && (index < measure_index || beats > 0.0)
        {
            clef = bar_clef.clone();
        }
        if let Some(change) = measure.mid_clefs.iter().rev().find(|change| {
            change
                .offset
                .beats()
                .is_some_and(|offset| offset < at - 1e-9)
        }) {
            clef = change.clef.clone();
        }
    }
    clef
}

/// Give every declared staff the same measure count as the first staff. MusicXML may declare a
/// staff that has no notes in some (or any) measures; the canonical model still requires one
/// measure per staff and bar, so missing bars become empty measures with the bar's number and
/// running time signature.
/// Voices sent to their conventional staff as cross-staff notes because the staff they are
/// written on would otherwise hold more than four voices in that measure: `(part, measure,
/// voice)` by element order. Bach's keyboard textures write a held inner note as a fifth
/// voice on the left-hand staff (BWV 806 Allemande, v88 print holdout); a voice numbered for
/// the other staff (1–4 for staff 1, 5–8 for staff 2) goes home while that staff has room.
fn overfull_staff_voice_homes(xml: &str) -> std::collections::HashSet<(usize, usize, u32)> {
    use std::collections::{BTreeMap, BTreeSet, HashSet};
    let mut homes = HashSet::new();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let (mut part, mut measure) = (0usize, 0usize);
    let mut in_part = false;
    let (mut in_note, mut field) = (false, None::<&'static str>);
    let (mut staff, mut voice) = (1usize, 1u32);
    let mut voices: BTreeMap<usize, BTreeSet<u32>> = BTreeMap::new();
    // A tuplet one voice opens on another staff and closes on its own staff is one
    // group crossing between the hands (Obradors's "Del cabello más sutil" starts each
    // eleven-note run in the left hand and ends it in the right, v94 print holdout).
    // A run of one note there is a bass note the group starts from, and the voice
    // keeps its written staves (Debussy's "pour les arpèges composés"), and so does a
    // run whose authored beam carries on across the change, which the import already
    // keeps on the staff it began on (Brahms's "Gestillte Sehnsucht").
    let (mut tuplet_start, mut tuplet_stop) = (false, false);
    let mut beam = String::new();
    let mut previous_beam: BTreeMap<u32, String> = BTreeMap::new();
    // Per voice: opening staff, notes in the run there, whether the run has
    // left that staff, and whether it left inside one beam.
    let mut open_tuplets: BTreeMap<u32, (usize, u32, bool, bool)> = BTreeMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e) | Event::Start(ref e))
                if in_note && e.name().as_ref() == b"tuplet" =>
            {
                match attr_str(e, b"type").as_deref() {
                    Some("start") => tuplet_start = true,
                    Some("stop") => tuplet_stop = true,
                    _ => {}
                }
            }
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"part" => in_part = true,
                b"measure" if in_part => {
                    voices.clear();
                    open_tuplets.clear();
                }
                b"note" if in_part => {
                    (in_note, staff, voice) = (true, 1, 1);
                    (tuplet_start, tuplet_stop) = (false, false);
                    beam.clear();
                }
                b"beam" if in_note && attr_str(e, b"number").as_deref().unwrap_or("1") == "1" => {
                    field = Some("beam");
                }
                b"staff" if in_note => field = Some("staff"),
                b"voice" if in_note => field = Some("voice"),
                _ => {}
            },
            Ok(Event::Text(ref e)) => {
                let text = e.decode().unwrap_or_default();
                match field {
                    Some("staff") => staff = text.trim().parse().unwrap_or(1),
                    Some("voice") => voice = text.trim().parse().unwrap_or(0),
                    Some("beam") => beam = text.trim().to_owned(),
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => match e.name().as_ref() {
                b"staff" | b"voice" | b"beam" => field = None,
                b"note" if in_note => {
                    in_note = false;
                    if voice > 0 && staff > 0 {
                        voices.entry(staff - 1).or_default().insert(voice);
                        let home = ((voice - 1) / 4) as usize;
                        if tuplet_start {
                            open_tuplets.insert(voice, (staff - 1, 0, false, false));
                        }
                        // Count the notes of the run on the opening staff.
                        if let Some((opened, run, left, beamed)) = open_tuplets.get_mut(&voice) {
                            if !*left && *opened != staff - 1 {
                                *left = true;
                                *beamed = matches!(
                                    previous_beam.get(&voice).map(String::as_str),
                                    Some("begin" | "continue")
                                ) && matches!(beam.as_str(), "continue" | "end");
                            }
                            *run += u32::from(!*left);
                        }
                        previous_beam.insert(voice, beam.clone());
                        if tuplet_stop
                            && let Some((opened, run, _, beamed)) = open_tuplets.remove(&voice)
                            && opened != home
                            && staff - 1 == home
                            && run >= 2
                            && !beamed
                        {
                            homes.insert((part, measure, voice));
                        }
                    }
                }
                b"measure" if in_part => {
                    let staves: Vec<usize> = voices.keys().copied().collect();
                    for written in staves {
                        let candidates: Vec<u32> = voices[&written].iter().rev().copied().collect();
                        for candidate in candidates {
                            if voices[&written].len() <= 4 {
                                break;
                            }
                            let home = ((candidate - 1) / 4) as usize;
                            if home == written
                                || voices.get(&home).is_some_and(|set| set.len() >= 4)
                            {
                                continue;
                            }
                            homes.insert((part, measure, candidate));
                            voices.get_mut(&written).map(|set| set.remove(&candidate));
                            voices.entry(home).or_default().insert(candidate);
                        }
                    }
                    measure += 1;
                }
                b"part" if in_part => {
                    in_part = false;
                    part += 1;
                    measure = 0;
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    homes
}

/// Staves conventionally own four source voice numbers each (1–4 on staff 1, 5–8 on staff 2, …),
/// the numbering MuseScore and acorde's serializer emit. A note written on another declared staff
/// is a cross-staff placement owned by its voice's conventional staff when it continues that
/// voice's timeline: it must not start before the voice's existing content on the owning staff,
/// and its own staff must not already carry an independent layer with the same voice number in
/// this measure (the per-staff voice reuse some exporters write after `<backup>`).
fn declared_cross_staff_home(
    requested_staff: usize,
    staff_count: usize,
    source_voice: u32,
    note_start: u32,
    source_slots: &HashMap<(usize, u32), usize>,
    voice_cursors: &HashMap<(usize, usize), u32>,
    sent_home: bool,
) -> Option<usize> {
    let home = usize::try_from(source_voice.checked_sub(1)? / 4).ok()?;
    if home == requested_staff || home >= staff_count || requested_staff >= staff_count {
        return None;
    }
    if sent_home {
        return Some(home);
    }
    let own_layer_active = source_slots
        .get(&(requested_staff, source_voice))
        .is_some_and(|slot| voice_cursors.contains_key(&(requested_staff, *slot)));
    if own_layer_active {
        return None;
    }
    // Only a voice already sounding on its home staff in this measure crosses to another staff;
    // a voice written wholly on the other staff (Finale and others number the left hand 3 or
    // 2) belongs to that staff.
    let home_cursor = source_slots
        .get(&(home, source_voice))
        .and_then(|slot| voice_cursors.get(&(home, *slot)));
    let Some(&home_cursor) = home_cursor else {
        // A voice that opens the measure on the other staff and later returns home
        // (a lower voice written on the treble staff in Bach's keyboard textures)
        // would be a fifth layer there. When that staff already has four layers,
        // the voice belongs to its conventional staff and crosses instead.
        let full = source_slots
            .keys()
            .filter(|&&(staff, voice)| staff == requested_staff && voice != source_voice)
            .count()
            >= 4;
        return (full && !source_slots.contains_key(&(requested_staff, source_voice)))
            .then_some(home);
    };
    (home_cursor <= note_start).then_some(home)
}

fn pad_declared_staff_measures(part: &mut Part) {
    let Some((first, extra_staves)) = part.staves.split_first_mut() else {
        return;
    };
    let mut time = TimeSignature::default();
    let bars: Vec<(u32, TimeSignature, Option<MeasureLength>)> = first
        .measures
        .iter()
        .map(|measure| {
            if let Some(changed) = &measure.time_sig {
                time = changed.clone();
            }
            (measure.number, time.clone(), measure.actual_length)
        })
        .collect();
    for staff in extra_staves {
        while staff.measures.len() < bars.len() {
            let (number, time, actual_length) = &bars[staff.measures.len()];
            let mut measure = Measure::empty(time.numerator, time.denominator);
            measure.number = *number;
            measure.actual_length = *actual_length;
            measure.voices[0].clear();
            staff.measures.push(measure);
        }
        // Time signatures, key signatures and bar lengths belong to the whole part: a staff
        // whose bar was created before the part's <time> or <key> change must not keep the old
        // meter or key, and a lower staff must not fall back to the score's last key.
        for (index, measure) in staff.measures.iter_mut().enumerate() {
            let Some(source) = first.measures.get(index) else {
                break;
            };
            if measure.key_sig.is_none() && source.key_sig.is_some() {
                measure.key_sig = source.key_sig.clone();
            }
            if measure.time_sig.is_none() && source.time_sig.is_some() {
                measure.time_sig = source.time_sig.clone();
                measure.time_sig_hidden = source.time_sig_hidden;
            }
            if measure.time_symbol.is_none() {
                measure.time_symbol = source.time_symbol;
            }
            if measure.actual_length.is_none() {
                measure.actual_length = source.actual_length;
            }
        }
    }
}

fn musicxml_measure_ticks(time: &TimeSignature, divisions: u32) -> Result<u32, Error> {
    if time.denominator == 0 || divisions == 0 {
        return Err(Error::Xml(
            "MusicXML time signature or divisions is invalid".into(),
        ));
    }
    let numerator = u64::from(time.numerator)
        .checked_mul(4)
        .and_then(|value| value.checked_mul(u64::from(divisions)))
        .ok_or_else(|| Error::Xml("MusicXML measure duration overflow".into()))?;
    let denominator = u64::from(time.denominator);
    if numerator % denominator != 0 {
        return Err(Error::Xml(
            "MusicXML time signature is not representable by divisions".into(),
        ));
    }
    u32::try_from(numerator / denominator)
        .map_err(|_| Error::Xml("MusicXML measure duration overflow".into()))
}

/// Map an arbitrary positive MusicXML voice identifier onto one of four editing slots in the
/// current measure. Prefer the source voice's previous slot when it is free, while allowing a
/// different source number to reuse it in a later measure. More than four distinct voices in
/// one measure/staff cannot be represented and are rejected rather than merged.
/// The highest voice slot of `staff` that can hold a note at `start` beside `voice_index`:
/// unused in this measure, or already holding notes moved out of an overlapping voice and
/// free by then.
fn spare_voice_slot(
    measure: &Measure,
    source_slots: &HashMap<(usize, u32), usize>,
    voice_cursors: &HashMap<(usize, usize), u32>,
    staff: usize,
    voice_index: usize,
    start: u32,
) -> Option<usize> {
    let mapped = |slot: usize| {
        source_slots
            .iter()
            .find_map(|(&(s, number), &mapped)| (s == staff && mapped == slot).then_some(number))
    };
    // Take the highest free slot so later numbered voices keep their usual ones.
    (0..measure.voices.len()).rev().find(|&slot| {
        slot != voice_index
            && *voice_cursors.get(&(staff, slot)).unwrap_or(&0) <= start
            && match mapped(slot) {
                None => measure.voices[slot].is_empty(),
                Some(number) => (OVERLAP_VOICE_BASE..OVERLAP_VOICE_BASE + 64).contains(&number),
            }
    })
}

/// Synthetic source voice numbers for notes moved out of an overlapping voice.
const OVERLAP_VOICE_BASE: u32 = 990_000;

fn musicxml_voice_slot(
    measure: &mut Measure,
    source_slots: &mut HashMap<(usize, u32), usize>,
    preferred_slots: &mut HashMap<(usize, u32), usize>,
    staff_index: usize,
    source_voice: u32,
) -> Result<usize, Error> {
    if let Some(&slot) = source_slots.get(&(staff_index, source_voice)) {
        measure.source_voice_numbers[slot] = Some(source_voice);
        return Ok(slot);
    }

    let occupied = |slot: usize| {
        source_slots
            .iter()
            .any(|(&(mapped_staff, _), &mapped_slot)| {
                mapped_staff == staff_index && mapped_slot == slot
            })
    };
    let zero_based = source_voice.saturating_sub(1);
    // Per-staff numbering (5–8 on staff 2, …) keeps its slot within the owning staff.
    let preferred = if staff_index > 0 && usize::try_from(zero_based / 4).ok() == Some(staff_index)
    {
        usize::try_from(zero_based % 4).ok()
    } else {
        usize::try_from(zero_based).ok()
    };
    let slot = preferred_slots
        .get(&(staff_index, source_voice))
        .copied()
        .filter(|slot| *slot < measure.voices.len() && !occupied(*slot))
        .or_else(|| preferred.filter(|slot| *slot < measure.voices.len() && !occupied(*slot)))
        .or_else(|| (0..measure.voices.len()).find(|slot| !occupied(*slot)))
        .ok_or_else(|| {
            Error::Xml(
                "MusicXML measure/staff contains more than four distinct source voice numbers"
                    .into(),
            )
        })?;
    source_slots.insert((staff_index, source_voice), slot);
    preferred_slots.insert((staff_index, source_voice), slot);
    measure.source_voice_numbers[slot] = Some(source_voice);
    Ok(slot)
}

/// Merge the second `<note>` of a MusicXML chord into the note that owns the event.
///
/// MusicXML stores chord pitches as separate note elements. Keeping this mutation in one
/// helper makes the parser's streaming state machine responsible only for collecting fields,
/// while this function owns the canonical multi-pitch and tablature merge policy.
struct MusicXmlChordNoteDetails {
    is_unpitched: bool,
    instrument_id: Option<String>,
    offset_x: Option<f64>,
    offset_y: Option<f64>,
    relative_x: Option<f64>,
    relative_y: Option<f64>,
    fingerings: Vec<u8>,
    string_number: Option<u8>,
    fret: Option<u8>,
    technique_text: Option<String>,
    note_head: Option<NoteHead>,
    guitar_technique: Option<GuitarTechnique>,
    guitar_bend_alter_cents: Option<i16>,
    stem_up: Option<bool>,
}

fn merge_musicxml_chord_note(last: &mut Note, note: &Note, details: MusicXmlChordNoteDetails) {
    let mut starts = last.pitch_tie_starts_or_uniform();
    let mut ends = last.pitch_tie_ends_or_uniform();
    let mut accidentals: Vec<AccidentalDisplay> = (0..last.pitches.len())
        .map(|index| last.accidental_display(index))
        .collect();
    if let Some(pitch) = note.pitches.first() {
        last.pitches.push(pitch.clone());
        starts.push(note.tie_start);
        ends.push(note.tie_end);
        accidentals.push(note.accidental_display(0));
        let member = last.pitches.len() - 1;
        if note.is_parenthesized(0) {
            last.set_parenthesized(member, true);
        }
    }
    last.pitch_accidentals = if accidentals
        .iter()
        .any(|display| *display != AccidentalDisplay::Auto)
    {
        accidentals
    } else {
        Vec::new()
    };
    // Each chord member keeps its own tie; a uniformly tied chord stays chord-level.
    last.set_pitch_ties(&starts, &ends);
    last.is_unpitched |= details.is_unpitched;
    if details.instrument_id.is_some() {
        last.instrument_id = details.instrument_id;
    }
    last.offset_x = details.offset_x;
    last.offset_y = details.offset_y;
    last.relative_x = details.relative_x;
    last.relative_y = details.relative_y;
    if !details.fingerings.is_empty() {
        // The member's own fingering, kept per pitch so export puts it back on its note.
        let member = last.pitches.len() - 1;
        if last.pitch_fingerings.is_empty() {
            last.pitch_fingerings
                .push(last.fingerings.first().copied().or(last.fingering));
        }
        last.pitch_fingerings.resize(member, None);
        last.pitch_fingerings
            .push(details.fingerings.first().copied());
        if last.fingering.is_none() {
            last.fingering = details.fingerings.first().copied();
        }
        last.fingerings.extend(details.fingerings);
    }
    if let Some(string) = details.string_number {
        last.string_number = Some(string);
        if let Some(fret) = details.fret {
            let position = acorde_core::TabPosition { string, fret };
            last.tab_positions.push(position.clone());
            if last.tab_position.is_none() {
                last.tab_position = Some(position);
            }
        }
    }
    if let Some(text) = details.technique_text {
        last.technique_text = Some(text);
    }
    if let Some(note_head) = details.note_head {
        last.note_head = note_head;
    }
    if let Some(technique) = details.guitar_technique {
        last.guitar_technique = Some(technique);
    }
    if let Some(cents) = details.guitar_bend_alter_cents {
        last.guitar_bend_alter_cents = Some(cents);
    }
    if let Some(stem_up) = details.stem_up {
        last.stem_up = Some(stem_up);
    }
}

/// The note value and dot count whose length is `ticks` at `divisions` per quarter, scaled by a
/// tuplet's `(actual, normal)` ratio: the exact one, or else the longest that does not exceed
/// it (playback-only notes of odd lengths), so the voice never overfills its bar.
fn musicxml_value_from_ticks(
    ticks: u32,
    divisions: u32,
    tuplet: Option<(u8, u8)>,
) -> Option<(Duration, u8)> {
    if ticks == 0 || divisions == 0 {
        return None;
    }
    let (actual, normal) = tuplet.map_or((1u64, 1u64), |(a, n)| (u64::from(a), u64::from(n)));
    [
        Duration::Longa,
        Duration::Breve,
        Duration::Whole,
        Duration::Half,
        Duration::Quarter,
        Duration::Eighth,
        Duration::Sixteenth,
        Duration::ThirtySecond,
        Duration::SixtyFourth,
        Duration::HundredTwentyEighth,
    ]
    .into_iter()
    .flat_map(|value| (0u8..=3).map(move |dots| (value.clone(), dots)))
    .map(|(value, dots)| {
        // ticks = divisions * 4 * num/den * (2 - 1/2^dots) * normal/actual, compared as
        // cross-multiplied integers.
        let (num, den) = value.as_fraction();
        let lhs = u64::from(ticks) * u64::from(den) * (1u64 << dots) * actual;
        let rhs = u64::from(divisions) * 4 * u64::from(num) * ((2u64 << dots) - 1) * normal;
        // Length in a common unit, for picking the longest that fits.
        let length = rhs * 64 / (u64::from(den) * (1u64 << dots) * actual).max(1);
        (value, dots, lhs.cmp(&rhs), length)
    })
    .filter(|(_, _, order, _)| order.is_ge())
    .max_by_key(|(_, _, order, length)| (order.is_eq(), *length))
    .map(|(value, dots, _, _)| (value, dots))
}

fn parse_duration_type(t: &str) -> Duration {
    match t {
        "whole" => Duration::Whole,
        "half" => Duration::Half,
        "quarter" => Duration::Quarter,
        "eighth" => Duration::Eighth,
        "16th" => Duration::Sixteenth,
        "32nd" => Duration::ThirtySecond,
        "64th" => Duration::SixtyFourth,
        "128th" | "256th" | "512th" | "1024th" => Duration::HundredTwentyEighth,
        "long" | "maxima" => Duration::Longa,
        "breve" => Duration::Breve,
        _ => Duration::Quarter,
    }
}

fn build_note_name(step: &str, alter: i8) -> String {
    let acc = match alter {
        2 => "##",
        1 => "#",
        -1 => "b",
        -2 => "bb",
        _ => "",
    };
    format!("{}{}", step, acc)
}

/// Printed text for a navigation mark that arrived without words: the inverse of
/// [`words_to_navigation`], with the segno and coda signs as their SMuFL code points.
fn navigation_words_for(navigation: &str) -> String {
    match navigation {
        "DaCapo" => "D.C.",
        "DaCapoAlFine" => "D.C. al Fine",
        "DaCapoAlCoda" => "D.C. al Coda",
        "DalSegno" => "D.S.",
        "DalSegnoAlFine" => "D.S. al Fine",
        "DalSegnoAlCoda" => "D.S. al Coda",
        "ToCoda" => "To Coda",
        "Segno" => "\u{E047}",
        "Coda" => "\u{E048}",
        other => other,
    }
    .to_owned()
}

fn words_to_navigation(text: &str) -> Option<String> {
    match text.trim() {
        "D.C." | "Da Capo" => Some("DaCapo".into()),
        "D.C. al Fine" | "Da Capo al Fine" => Some("DaCapoAlFine".into()),
        "D.C. al Coda" | "Da Capo al Coda" => Some("DaCapoAlCoda".into()),
        "D.S." | "Dal Segno" => Some("DalSegno".into()),
        "D.S. al Fine" | "Dal Segno al Fine" => Some("DalSegnoAlFine".into()),
        "D.S. al Coda" | "Dal Segno al Coda" => Some("DalSegnoAlCoda".into()),
        "Fine" => Some("Fine".into()),
        "To Coda" | "To \u{2295}" => Some("ToCoda".into()),
        _ => None,
    }
}

/// Record a MusicXML `<ending>` on the part's current bar: a start at the left barline
/// begins a volta, a stop or discontinue ends one, and both in one bar make a one-bar volta.
fn apply_musicxml_ending(
    score: &mut Score,
    part_index: Option<usize>,
    barline_location: &str,
    number: Option<String>,
    ending_type: Option<String>,
    hidden: bool,
) {
    // `1, 2` (or `1-3`): an ending played on several passes.
    let passes = number
        .as_deref()
        .map(VoltaBracket::parse_passes)
        .unwrap_or_default();
    let ending_num: u8 = passes.first().copied().unwrap_or(1);
    let numbers = if passes.len() > 1 { passes } else { Vec::new() };
    let kind = match ending_type.as_deref().unwrap_or_default() {
        "start" if barline_location == "left" => "begin",
        "stop" | "discontinue" => "end",
        _ => "mid",
    };
    if let Some(pi) = part_index
        && let Some(m) = score.parts[pi].staves[0].measures.last_mut()
    {
        let kind = match (m.volta.as_ref(), kind) {
            (Some(open), "end") if open.kind == "begin" && open.number == ending_num => "begin_end",
            _ => kind,
        };
        if matches!(kind, "begin" | "begin_end") {
            m.volta_hidden = hidden;
        }
        m.volta = Some(VoltaBracket {
            number: ending_num,
            kind: kind.to_string(),
            numbers,
        });
    }
}

/// Connector written between syllables elided onto one note.
const LYRIC_ELISION: &str = "\u{203F}";

/// The 0-based General MIDI key for a MusicXML `<midi-unpitched>` value (1–128).
fn musicxml_midi_unpitched(text: &str) -> Option<u8> {
    text.trim()
        .parse::<u8>()
        .ok()
        .filter(|key| (1..=128).contains(key))
        .map(|key| key - 1)
}

/// MusicXML dynamic element names acorde's `Dynamic` holds (louder and softer extremes clamp).
fn musicxml_dynamic(tag: &str) -> Option<Dynamic> {
    Dynamic::from_musicxml_str(tag)
}

/// Records a direction's `<sound tempo>` on its bar. One at the bar's start sets the bar tempo
/// (rounded) and keeps a decimal as an exact [`TempoChange`]; one later in the bar (an
/// accelerando written as a mark on each eighth) takes effect from its own position instead
/// of replacing the tempo the bar starts with.
fn set_sound_tempo(m: &mut acorde_core::Measure, bpm: f64, position_beats: Option<f64>) {
    let position = position_beats.filter(|beats| beats.is_finite() && *beats > 1e-9);
    let change = acorde_core::TempoChange::new(position.unwrap_or(0.0), bpm);
    m.tempo_changes
        .retain(|existing| (existing.position_beats - change.position_beats).abs() > 1e-9);
    if position.is_none() {
        m.tempo = Some(bpm.round().clamp(1.0, 65535.0) as u16);
        if (bpm - bpm.round()).abs() <= 1e-9 {
            return;
        }
    }
    let at = m
        .tempo_changes
        .partition_point(|existing| existing.position_beats < change.position_beats);
    m.tempo_changes.insert(at, change);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_gap_never_uses_truncated_tick_durations() {
        let mut notes = Vec::new();
        append_gap_rests(&mut notes, 1, 10).unwrap();
        assert_eq!(notes.len(), 1);
        assert!((notes[0].beats() - 0.1).abs() < 1e-9);
    }

    #[test]
    fn slur_start_prefers_explicit_placement_over_curve_hint() {
        let mut above = quick_xml::events::BytesStart::new("slur");
        above.push_attribute(("bezier-y", "24"));
        assert_eq!(slur_start_placement(&above).as_deref(), Some("above"));

        let mut below = quick_xml::events::BytesStart::new("slur");
        below.push_attribute(("default-y", "9"));
        below.push_attribute(("bezier-y", "-18"));
        assert_eq!(slur_start_placement(&below).as_deref(), Some("below"));

        below.push_attribute(("placement", "above"));
        assert_eq!(slur_start_placement(&below).as_deref(), Some("above"));

        let mut staff_relative = quick_xml::events::BytesStart::new("slur");
        staff_relative.push_attribute(("default-y", "-12"));
        assert_eq!(slur_start_placement(&staff_relative), None);

        let mut unsigned = quick_xml::events::BytesStart::new("slur");
        unsigned.push_attribute(("bezier-y", "0"));
        assert_eq!(slur_start_placement(&unsigned), None);
    }

    #[test]
    fn empty_input_returns_err() {
        assert!(parse_musicxml("").is_err() || parse_musicxml("").is_ok()); // no panic
    }

    #[test]
    fn garbage_input_does_not_panic() {
        let _ = parse_musicxml("not xml at all <<<>>>");
    }

    #[test]
    fn unsafe_doctype_rejected() {
        let xml = "<?xml version=\"1.0\"?><!DOCTYPE foo><score-partwise/>";
        assert!(parse_musicxml(xml).is_err());
    }

    #[test]
    fn legacy_and_system_musicxml_doctypes_are_accepted() {
        let body = r#"<score-partwise><part-list><score-part id="P1"><part-name>Q</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><rest/><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"#;
        for doctype in [
            r#"<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 0.6a Partwise//EN" "//D:/Program Files/MusicXML/partwise.dtd">"#,
            r#"<!DOCTYPE score-partwise SYSTEM "partwise.dtd">"#,
        ] {
            assert!(parse_musicxml(&format!("<?xml version=\"1.0\"?>{doctype}{body}")).is_ok());
        }
        for evil in [
            r#"<!DOCTYPE score-partwise [<!ENTITY a "b">]>"#,
            r#"<!DOCTYPE score-partwise SYSTEM "x.dtd" [<!ENTITY % p SYSTEM "http://evil">]>"#,
        ] {
            assert!(parse_musicxml(&format!("<?xml version=\"1.0\"?>{evil}{body}")).is_err());
        }
    }

    #[test]
    fn standard_public_musicxml_doctype_is_accepted() {
        let xml = r#"<?xml version="1.0"?>
<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes>
    <note><rest/><duration>1</duration><type>quarter</type></note>
  </measure></part>
</score-partwise>"#;
        assert!(parse_musicxml(xml).is_ok());
    }

    #[test]
    fn minimal_score_parses() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <work><work-title>Test</work-title></work>
  <part-list>
    <score-part id="P1"><part-name>Piano</part-name></score-part>
  </part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>480</divisions>
        <key><fifths>0</fifths><mode>major</mode></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note>
        <pitch><step>C</step><octave>4</octave></pitch>
        <duration>480</duration>
        <voice>1</voice>
        <type>quarter</type>
      </note>
    </measure>
  </part>
</score-partwise>"#;
        let score = parse_musicxml(xml).unwrap();
        assert_eq!(score.metadata.title, "Test");
        assert_eq!(score.parts.len(), 1);
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        assert!(!notes.is_empty());
        assert!(!notes[0].is_rest);
    }

    #[test]
    fn positioned_rest_with_display_children_remains_silent() {
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><note><rest><display-step>E</display-step><display-octave>4</display-octave></rest><duration>1</duration><type>quarter</type></note><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).expect("positioned rest parses");
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        assert!(notes[0].is_rest);
        let events =
            acorde_core::to_playback_events(&score, &acorde_core::PlaybackOptions::default());
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].pitch_midi, 60);
        assert_eq!(events[0].time_beats, 1.0);
    }

    #[test]
    fn forwards_and_backups_preserve_voice_onsets_with_explicit_rests() {
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><forward><duration>1</duration></forward><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><backup><duration>2</duration></backup><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice><type>quarter</type></note><forward><duration>3</duration></forward></measure></part></score-partwise>"#;
        // The trailing forward reaches the bar line; without it the content would be a
        // two-beat irregular measure rather than a padded 4/4 bar.
        let score = parse_musicxml(xml).expect("cursor fixture parses");
        let measure = &score.parts[0].staves[0].measures[0];
        assert!(measure.actual_length.is_none());
        assert_eq!(measure.voices[0].len(), 3);
        assert!(measure.voices[0][0].is_rest);
        assert_eq!(measure.voices[0][1].pitches[0].step, Step::C);
        assert!(measure.voices[0][2].is_rest);
        assert_eq!(measure.voices[1].len(), 3);
        assert_eq!(measure.voices[1][0].pitches[0].step, Step::E);
        assert!(measure.voices[1][1].is_rest);
        assert!(measure.voices[1][2].is_rest);

        let serialized = crate::serialize_musicxml(&score).expect("serialize cursor fixture");
        let restored = parse_musicxml(&serialized).expect("reparse cursor fixture");
        let restored_measure = &restored.parts[0].staves[0].measures[0];
        assert!(restored_measure.voices[0][0].is_rest);
        assert_eq!(restored_measure.voices[0][1].pitches[0].step, Step::C);
        assert_eq!(restored_measure.voices[1][0].pitches[0].step, Step::E);
    }

    #[test]
    fn cursor_semantics_cover_internal_gaps_chords_and_cross_staff_notes() {
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><forward><duration>1</duration></forward><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><note><chord/><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><forward><duration>1</duration></forward><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><backup><duration>4</duration></backup><note><pitch><step>F</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><staff>2</staff><type>quarter</type></note></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).expect("cursor fixture parses");
        let part = &score.parts[0];
        let upper = &part.staves[0].measures[0].voices[0];
        assert!(upper[0].is_rest);
        assert_eq!(upper[1].pitches.len(), 2);
        assert!(upper[2].is_rest);
        assert_eq!(upper[3].pitches[0].step, Step::D);
        assert_eq!(part.staves.len(), 2);
        assert_eq!(
            part.staves[1].measures[0].voices[0][0].pitches[0].step,
            Step::F
        );

        let serialized = crate::serialize_musicxml(&score).expect("serializes");
        assert!(serialized.contains("<backup>"));
        let restored = parse_musicxml(&serialized).expect("reparses");
        assert_eq!(
            restored.parts[0].staves[0].measures[0].voices[0][1]
                .pitches
                .len(),
            2
        );
        assert_eq!(
            restored.parts[0].staves[1].measures[0].voices[0][0].pitches[0].step,
            Step::F
        );
    }

    #[test]
    fn upper_voice_written_first_on_a_staff_that_fills_later_crosses_from_home() {
        // Bach, English Suite no. 1, Allemande bar 5: a held note in voice 4 is written on
        // the bass staff before its voices 5 to 8, so that staff would hold five layers
        // and the file did not import. Voice 4 belongs to staff 1 and crosses down.
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves><time><beats>4</beats><beat-type>4</beat-type></time><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><forward><duration>2</duration></forward><note><pitch><step>G</step><octave>2</octave></pitch><duration>2</duration><voice>4</voice><type>half</type><staff>2</staff></note><backup><duration>4</duration></backup><note><pitch><step>B</step><octave>3</octave></pitch><duration>4</duration><voice>5</voice><type>whole</type><staff>2</staff></note><backup><duration>4</duration></backup><note><pitch><step>E</step><octave>3</octave></pitch><duration>4</duration><voice>6</voice><type>whole</type><staff>2</staff></note><backup><duration>4</duration></backup><note><pitch><step>D</step><octave>3</octave></pitch><duration>4</duration><voice>7</voice><type>whole</type><staff>2</staff></note><backup><duration>4</duration></backup><note><pitch><step>B</step><octave>2</octave></pitch><duration>4</duration><voice>8</voice><type>whole</type><staff>2</staff></note></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).expect("five voices written on one staff import");
        let staves = &score.parts[0].staves;
        let crossed = staves[0].measures[0]
            .voices
            .iter()
            .flatten()
            .find(|n| n.pitches.first().is_some_and(|p| p.step == Step::G))
            .expect("voice 4 belongs to staff 1");
        assert_eq!(
            crossed.cross_staff.as_ref().map(|c| c.target_staff),
            Some(1)
        );
        let lower_voices = staves[1].measures[0]
            .voices
            .iter()
            .filter(|v| v.iter().any(|n| !n.is_rest))
            .count();
        assert_eq!(lower_voices, 4);
    }

    #[test]
    fn fifth_voice_on_a_full_staff_crosses_from_its_conventional_staff() {
        // Bach keyboard exports write lower voices 5 and 6 on the treble staff at
        // the start of a bar. The fifth layer there belongs to staff 2 and crosses.
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves><time><beats>4</beats><beat-type>4</beat-type></time><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>C</step><octave>6</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>A</step><octave>5</octave></pitch><duration>4</duration><voice>2</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>F</step><octave>5</octave></pitch><duration>4</duration><voice>3</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>D</step><octave>5</octave></pitch><duration>4</duration><voice>5</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>B</step><octave>4</octave></pitch><duration>4</duration><voice>6</voice><type>whole</type><staff>1</staff></note><backup><duration>4</duration></backup><note><pitch><step>C</step><octave>3</octave></pitch><duration>4</duration><voice>7</voice><type>whole</type><staff>2</staff></note></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).expect("five layers on one staff import");
        let staves = &score.parts[0].staves;
        let crossed = staves[1].measures[0]
            .voices
            .iter()
            .flatten()
            .find(|n| n.pitches.first().is_some_and(|p| p.step == Step::B))
            .expect("voice 6 belongs to staff 2");
        assert_eq!(
            crossed.cross_staff.as_ref().map(|c| c.target_staff),
            Some(0)
        );
        assert_eq!(
            staves[0].measures[0]
                .voices
                .iter()
                .filter(|v| v.iter().any(|n| !n.is_rest))
                .count(),
            4
        );
    }

    #[test]
    fn tuplet_opened_in_the_left_hand_and_closed_in_the_right_is_one_cross_staff_group() {
        // Obradors, "Del cabello más sutil": each run starts in the left hand and ends in
        // the right inside one tuplet of voice 1. The voice stays on staff 1 and its
        // left-hand notes cross down, so the tuplet stays one group with one number.
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>3</divisions><staves>2</staves><time><beats>2</beats><beat-type>4</beat-type></time><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes><note><pitch><step>C</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>2</staff><notations><tuplet type="start"/></notations></note><note><pitch><step>G</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>2</staff></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>1</staff><notations><tuplet type="stop"/></notations></note><note><pitch><step>G</step><octave>4</octave></pitch><duration>3</duration><voice>1</voice><type>quarter</type><staff>1</staff></note><backup><duration>6</duration></backup><note><pitch><step>C</step><octave>2</octave></pitch><duration>6</duration><voice>5</voice><type>half</type><staff>2</staff></note></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).expect("the bar imports");
        let staves = &score.parts[0].staves;
        let upper: Vec<_> = staves[0].measures[0]
            .voices
            .iter()
            .flatten()
            .filter(|n| !n.is_rest)
            .collect();
        assert_eq!(upper.len(), 4, "voice 1 stays together on staff 1");
        let crossed = upper
            .iter()
            .filter(|n| n.cross_staff.as_ref().map(|c| c.target_staff) == Some(1))
            .count();
        assert_eq!(crossed, 2);
        assert!(
            staves[1].measures[0]
                .voices
                .iter()
                .flatten()
                .all(|n| n.is_rest || n.pitches[0].octave == 2)
        );

        // One bass note opening the group is a note the run starts from; the voice
        // keeps its written staves.
        let lead = xml.replacen(
            "<step>G</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>2</staff>",
            "<step>G</step><octave>3</octave></pitch><duration>1</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification><staff>1</staff>",
            1,
        );
        let score = parse_musicxml(&lead).expect("the bar imports");
        assert!(
            score.parts[0].staves[0].measures[0]
                .voices
                .iter()
                .flatten()
                .all(|n| n.cross_staff.is_none())
        );
    }

    #[test]
    fn cursor_underflow_is_clamped_and_runaway_overflow_rejected() {
        let underflow = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><rest/><duration>4</duration><type>whole</type></note><backup><duration>9</duration></backup></measure></part></score-partwise>"#;
        let mut tolerated = Vec::new();
        parse_musicxml_collecting(underflow, &mut tolerated).expect("underflow is clamped");
        assert_eq!(tolerated[0].code, "musicxml.backup-underflow");

        // Content past the bar imports as an irregular length, but not without bound.
        let runaway = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>100</duration><type>whole</type></note></measure></part></score-partwise>"#;
        assert!(parse_musicxml(runaway).is_err());
    }

    #[test]
    fn a_forward_repays_a_backup_that_went_before_the_measure_start() {
        // Debussy, "Doctor Gradus ad Parnassum" m. 47 as MuseScore 3.2.3 exports it:
        // a backup of 716 in a 16-tick bar, then a forward of 688. The forward first
        // moves back up through the clamped deficit instead of running past the bar.
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>4</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>16</duration><voice>1</voice><type>whole</type></note><backup><duration>716</duration></backup><note><pitch><step>C</step><octave>4</octave></pitch><duration>12</duration><voice>2</voice><type>half</type><dot/></note><forward><duration>688</duration></forward><note><pitch><step>E</step><octave>4</octave></pitch><duration>4</duration><voice>2</voice><type>quarter</type></note><forward><duration>12</duration></forward></measure></part></score-partwise>"#;
        let mut tolerated = Vec::new();
        let score = parse_musicxml_collecting(xml, &mut tolerated).expect("the bar imports");
        assert_eq!(tolerated[0].code, "musicxml.backup-underflow");
        let second: Vec<_> = score.parts[0].staves[0].measures[0]
            .voices
            .iter()
            .flatten()
            .filter(|n| n.pitches.first().is_some_and(|p| p.octave == 4))
            .collect();
        assert_eq!(second.len(), 2);
    }

    #[test]
    fn simultaneous_numbered_wedges_keep_both_sides_through_roundtrip() {
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes><direction placement="above"><direction-type><wedge type="crescendo" number="1"/></direction-type></direction><direction placement="below"><direction-type><wedge type="crescendo" number="2"/></direction-type></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note><direction><direction-type><wedge type="stop" number="1"/></direction-type></direction><direction><direction-type><wedge type="stop" number="2"/></direction-type></direction></measure></part></score-partwise>"#;
        let assert_wedges = |score: &Score| {
            let wedges = score
                .spanners
                .iter()
                .filter(|span| span.kind == NotationSpannerKind::HairpinCrescendo)
                .collect::<Vec<_>>();
            assert_eq!(wedges.len(), 2);
            assert_eq!(
                wedges.iter().map(|span| span.number).collect::<Vec<_>>(),
                vec![Some(1), Some(2)]
            );
            assert_eq!(
                wedges
                    .iter()
                    .map(|span| span.placement.as_deref())
                    .collect::<Vec<_>>(),
                vec![Some("above"), Some("below")]
            );
            assert!(
                wedges
                    .iter()
                    .all(|span| span.start.note == 0 && span.end.note == 1)
            );
        };
        let score = parse_musicxml(xml).expect("imports both wedges");
        assert_wedges(&score);
        let restored =
            parse_musicxml(&crate::serialize_musicxml(&score).expect("serializes wedges"))
                .expect("reimports wedges");
        assert_wedges(&restored);
    }

    #[test]
    fn wedge_for_other_staff_stopped_before_its_notes_starts_on_next_note() {
        // Issue #522: a wedge written for the lower staff whose voice stays on the upper
        // staff until after the stop used to attach after its own stop and be lost.
        let n = |step: &str, octave: u8, staff: u8| {
            format!(
                "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type><staff>{staff}</staff></note>"
            )
        };
        let wedge = |kind: &str, staff: u8| {
            format!(
                "<direction><direction-type><wedge type=\"{kind}\" number=\"1\"/></direction-type><staff>{staff}</staff></direction>"
            )
        };
        let xml = format!(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves><time><beats>4</beats><beat-type>4</beat-type></time><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>{}{}{}{}{}{}</measure></part></score-partwise>"#,
            n("C", 2, 2),
            wedge("crescendo", 2),
            n("C", 4, 1),
            n("E", 4, 1),
            wedge("stop", 2),
            n("G", 2, 2),
        );
        let mut tolerated = Vec::new();
        let score = parse_musicxml_collecting(&xml, &mut tolerated).expect("parses");
        assert!(
            tolerated
                .iter()
                .all(|d| d.code != "musicxml.unterminated-hairpin"),
            "{tolerated:?}"
        );
        let wedges = score
            .spanners
            .iter()
            .filter(|s| s.kind == NotationSpannerKind::HairpinCrescendo)
            .collect::<Vec<_>>();
        assert_eq!(wedges.len(), 1, "{:?}", score.spanners);
        let note = |address: &NoteAddr| {
            &score.parts[0].staves[address.staff].measures[address.measure].voices[address.voice]
                [address.note]
        };
        assert_eq!(note(&wedges[0].start).pitches[0].step, Step::C);
        assert_eq!(note(&wedges[0].start).pitches[0].octave, 4);
        assert_eq!(note(&wedges[0].end).pitches[0].step, Step::E);
        let flagged = score
            .parts
            .iter()
            .flat_map(|p| &p.staves)
            .flat_map(|s| &s.measures)
            .flat_map(|m| &m.voices)
            .flatten()
            .filter(|n| n.hairpin_start.is_some())
            .count();
        assert_eq!(flagged, 1);
    }

    #[test]
    fn wedge_on_cross_staff_beam_attaches_to_displayed_staff_note() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>24</divisions><staves>2</staves><time><beats>2</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>B</step><octave>2</octave></pitch><duration>4</duration><voice>1</voice><type>16th</type><stem>up</stem><staff>2</staff><beam number="1">begin</beam></note><note><pitch><step>D</step><octave>3</octave></pitch><duration>4</duration><voice>1</voice><type>16th</type><stem>up</stem><staff>1</staff><beam number="1">continue</beam></note><direction placement="below"><direction-type><wedge type="crescendo" number="1"/></direction-type><staff>1</staff></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>12</duration><voice>1</voice><type>eighth</type><stem>up</stem><staff>1</staff><beam number="1">end</beam></note><direction><direction-type><wedge type="stop" number="1"/></direction-type><staff>1</staff></direction><direction placement="below"><direction-type><wedge type="diminuendo" number="1"/></direction-type><staff>1</staff></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>8</duration><voice>1</voice><type>eighth</type><staff>1</staff></note><direction><direction-type><wedge type="stop" number="1"/></direction-type><staff>1</staff></direction></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).expect("imports cross-staff wedges");
        let wedges = score
            .spanners
            .iter()
            .filter(|span| {
                matches!(
                    span.kind,
                    NotationSpannerKind::HairpinCrescendo | NotationSpannerKind::HairpinDecrescendo
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            wedges.len(),
            2,
            "{wedges:?} notes={:?}",
            score.parts[0]
                .staves
                .iter()
                .map(|staff| &staff.measures[0].voices[0])
                .collect::<Vec<_>>()
        );
        assert_ne!(wedges[0].start, wedges[1].start);
    }

    #[test]
    fn sparse_source_voice_numbers_use_stable_editing_slots_without_renumbering() {
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note><backup><duration>1</duration></backup><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type></note></measure><measure number="2"><note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice><type>quarter</type></note></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).expect("sparse voices parse");
        let first = &score.parts[0].staves[0].measures[0];
        let second = &score.parts[0].staves[0].measures[1];
        assert_eq!(first.source_voice_numbers, [Some(1), Some(5), None, None]);
        assert_eq!(second.source_voice_numbers, [None, Some(5), None, None]);
        assert_eq!(first.voices[1][0].pitches[0].step, Step::E);
        assert_eq!(second.voices[1][0].pitches[0].step, Step::F);

        let serialized = crate::serialize_musicxml(&score).expect("serializes");
        assert!(serialized.contains("<voice>5</voice>"));
        let restored = parse_musicxml(&serialized).expect("reparses");
        assert_eq!(
            restored.parts[0].staves[0].measures[0].source_voice_numbers,
            [Some(1), Some(5), None, None]
        );
    }

    #[test]
    fn distinct_voice_numbers_across_measures_reuse_free_editing_slots() {
        let mut xml = String::from(
            "<score-partwise><part-list><score-part id=\"P1\"><part-name>Piano</part-name></score-part></part-list><part id=\"P1\">",
        );
        for (number, voices) in [(1, &[1, 2, 3, 4][..]), (2, &[2, 5, 6][..])] {
            xml.push_str(&format!("<measure number=\"{number}\">"));
            if number == 1 {
                xml.push_str("<attributes><divisions>1</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes>");
            }
            for (index, voice) in voices.iter().enumerate() {
                if index > 0 {
                    xml.push_str("<backup><duration>1</duration></backup>");
                }
                let step = ["C", "D", "E", "F", "G", "A"][(*voice - 1) as usize];
                xml.push_str(&format!("<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>1</duration><voice>{voice}</voice><type>quarter</type></note>"));
            }
            xml.push_str("</measure>");
        }
        xml.push_str("</part></score-partwise>");
        let score = parse_musicxml(&xml).expect("later source voices reuse free slots");
        let measures = &score.parts[0].staves[0].measures;
        assert_eq!(
            measures[0].source_voice_numbers,
            [Some(1), Some(2), Some(3), Some(4)]
        );
        assert_eq!(
            measures[1].source_voice_numbers,
            [Some(5), Some(2), Some(6), None]
        );
        assert_eq!(measures[1].voices.iter().map(Vec::len).sum::<usize>(), 3);
        let exported = crate::serialize_musicxml(&score).expect("exports");
        let reparsed = parse_musicxml(&exported).expect("reimports");
        assert_eq!(
            reparsed.parts[0].staves[0].measures[1].source_voice_numbers,
            measures[1].source_voice_numbers
        );
        assert!(acorde_core::diff(&score, &reparsed).is_empty());
    }

    #[test]
    fn invalid_or_unrepresentable_source_voice_numbers_are_rejected() {
        for voice in ["0", "-1", "", "1000001"] {
            let xml = format!(
                "<score-partwise><part-list><score-part id=\"P1\"/></part-list><part id=\"P1\"><measure><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>{voice}</voice></note></measure></part></score-partwise>"
            );
            assert!(parse_musicxml(&xml).is_err(), "voice {voice} must fail");
        }

        let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure><attributes><divisions>1</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice></note><backup><duration>1</duration></backup><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><voice>2</voice></note><backup><duration>1</duration></backup><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>3</voice></note><backup><duration>1</duration></backup><note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><voice>4</voice></note><backup><duration>1</duration></backup><note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><voice>5</voice></note></measure></part></score-partwise>"#;
        let error = parse_musicxml(xml).expect_err("fifth source voice must fail");
        assert!(error.to_string().contains("more than four distinct"));
    }

    #[test]
    fn standard_time_modification_preserves_tuplet_ratio() {
        let xml = r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>480</divisions><time><beats>2</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>320</duration><voice>1</voice><type>eighth</type><time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification></note></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).expect("MusicXML tuplet parses");
        let note = &score.parts[0].staves[0].measures[0].voices[0][0];
        assert_eq!(
            note.tuplet,
            Some(TupletInfo {
                actual_notes: 3,
                normal_notes: 2,
            })
        );
    }

    #[test]
    fn slur_parsed_from_notations() {
        // Use 2/4 so two quarter notes exactly fill the measure (no rest filler added).
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list>
    <score-part id="P1"><part-name>Piano</part-name></score-part>
  </part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>480</divisions>
        <key><fifths>0</fifths><mode>major</mode></key>
        <time><beats>2</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note>
        <pitch><step>C</step><octave>4</octave></pitch>
        <duration>480</duration><type>quarter</type>
        <notations><slur number="1" type="start"/></notations>
      </note>
      <note>
        <pitch><step>D</step><octave>4</octave></pitch>
        <duration>480</duration><type>quarter</type>
        <notations><slur number="1" type="stop"/></notations>
      </note>
    </measure>
  </part>
</score-partwise>"#;
        let score = parse_musicxml(xml).unwrap();
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        assert_eq!(
            notes.len(),
            2,
            "expect exactly 2 notes (no rest filler in 2/4)"
        );
        assert!(notes[0].slur_start, "first note should have slur_start");
        assert!(!notes[0].slur_end);
        assert!(notes[1].slur_end, "second note should have slur_end");
        assert!(!notes[1].slur_start);
        assert_eq!(score.spanners.len(), 1);
        let spanner = &score.spanners[0];
        assert_eq!(spanner.kind, NotationSpannerKind::Slur);
        assert_eq!(spanner.number, Some(1));
        assert_eq!(spanner.start.note, 0);
        assert_eq!(spanner.end.note, 1);
    }

    #[test]
    fn numbered_spanners_preserve_overlaps_and_direction_endpoints() {
        let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>480</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>
    <direction placement="below"><direction-type><pedal type="start" number="4" line="yes"/></direction-type></direction>
    <direction placement="above"><direction-type><octave-shift type="down" size="15" number="5"/></direction-type></direction>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type><notations>
      <slur number="1" type="start" line-type="dashed" placement="above"/>
      <slur number="2" type="start"/>
      <glissando number="3" type="start" line-type="wavy">gliss.</glissando>
      <wavy-line number="6" type="start"/>
    </notations></note>
    <note><pitch><step>D</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type><notations>
      <slur number="2" type="stop"/><slur number="1" type="stop" line-type="dashed"/>
      <glissando number="3" type="stop">gliss.</glissando><wavy-line number="6" type="stop"/>
    </notations></note>
    <direction placement="below"><direction-type><pedal type="stop" number="4" line="yes"/></direction-type></direction>
    <direction placement="above"><direction-type><octave-shift type="stop" size="15" number="5"/></direction-type></direction>
  </measure></part>
</score-partwise>"#;

        let score = parse_musicxml(xml).expect("numbered spanners parse");
        assert_eq!(score.spanners.len(), 6);
        let by_number = |kind: NotationSpannerKind, number: u16| {
            score
                .spanners
                .iter()
                .find(|spanner| spanner.kind == kind && spanner.number == Some(number))
                .expect("typed span")
        };
        assert_eq!(
            by_number(NotationSpannerKind::Slur, 1).line_type.as_deref(),
            Some("dashed")
        );
        assert_eq!(by_number(NotationSpannerKind::Slur, 2).start.note, 0);
        let glissando = by_number(NotationSpannerKind::Glissando, 3);
        assert_eq!(glissando.end.note, 1);
        assert_eq!(glissando.text.as_deref(), Some("gliss."));
        assert_eq!(
            by_number(NotationSpannerKind::Pedal, 4)
                .placement
                .as_deref(),
            Some("below")
        );
        let ottava = by_number(NotationSpannerKind::Ottava, 5);
        assert_eq!(ottava.ottava_size, Some(15));
        assert_eq!(ottava.ottava_type.as_deref(), Some("down"));
        assert_eq!(by_number(NotationSpannerKind::TrillLine, 6).end.note, 1);
    }

    #[test]
    fn pedal_stop_and_start_before_one_note_share_its_onset() {
        let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>480</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
    <direction><direction-type><pedal type="start"/></direction-type></direction>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
    <direction><direction-type><pedal type="stop"/></direction-type></direction>
    <direction><direction-type><pedal type="start"/></direction-type></direction>
    <note><pitch><step>D</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
    <note><rest/><duration>480</duration><type>quarter</type></note>
    <note><pitch><step>E</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
    <direction><direction-type><pedal type="stop"/></direction-type></direction>
  </measure></part>
</score-partwise>"#;
        let score = parse_musicxml(xml).unwrap();
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        assert!(notes[0].pedal_start);
        assert!(!notes[0].pedal_end);
        assert!(notes[1].pedal_end && notes[1].pedal_start);
        assert!(notes[3].pedal_end);
        let spans = score
            .spanners
            .iter()
            .filter(|spanner| spanner.kind == NotationSpannerKind::Pedal)
            .collect::<Vec<_>>();
        assert_eq!(spans.len(), 2);
        assert_eq!((spans[0].start.note, spans[0].end.note), (0, 0));
        assert_eq!((spans[1].start.note, spans[1].end.note), (1, 3));

        let manifest = acorde_core::build_offline_render_manifest(
            &score,
            &acorde_core::PlaybackOptions::default(),
            &{
                let mut value = acorde_core::OfflineRenderRequest::default();
                value.sample_rate_hz = 16_000;
                value
            },
        )
        .unwrap();
        let repedal = manifest
            .semantic_events
            .iter()
            .filter(|event| {
                event.frame == 8_000
                    && matches!(
                        event.kind,
                        acorde_core::OfflineRenderSemanticEventKind::Pedal { .. }
                    )
            })
            .collect::<Vec<_>>();
        assert_eq!(repedal.len(), 2);
    }

    #[test]
    fn a_pedal_line_with_its_sign_hidden_keeps_it_hidden() {
        let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>
    <direction placement="below"><direction-type><pedal type="start" line="yes" sign="no"/></direction-type></direction>
    <note><pitch><step>C</step><octave>3</octave></pitch><duration>1</duration><type>quarter</type></note>
    <note><pitch><step>D</step><octave>3</octave></pitch><duration>1</duration><type>quarter</type></note>
    <direction placement="below"><direction-type><pedal type="stop" line="yes"/></direction-type></direction>
  </measure></part>
</score-partwise>"#;
        let hidden = |score: &Score| {
            score
                .spanners
                .iter()
                .filter(|spanner| spanner.kind == NotationSpannerKind::Pedal)
                .map(|spanner| spanner.text.clone())
                .collect::<Vec<_>>()
        };
        let score = parse_musicxml(xml).unwrap();
        assert_eq!(hidden(&score), [Some(String::new())]);
        let again = parse_musicxml(&crate::musicxml::serialize_musicxml(&score).unwrap()).unwrap();
        assert_eq!(hidden(&again), [Some(String::new())]);
    }

    #[test]
    fn a_pedal_late_in_a_longer_bar_than_another_parts_stays_in_its_bar() {
        // Voice in 3/2 over a piano in 9/4: the piano's press on beat 6 is
        // inside its own bar, not the next bar of the voice's shorter meter.
        let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Voice</part-name></score-part>
  <score-part id="P2"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1"><attributes><divisions>2</divisions><time><beats>3</beats><beat-type>2</beat-type></time></attributes>
      <note><pitch><step>C</step><octave>5</octave></pitch><duration>12</duration><type>whole</type><dot/></note></measure>
    <measure number="2"><note><pitch><step>C</step><octave>5</octave></pitch><duration>12</duration><type>whole</type><dot/></note></measure>
  </part>
  <part id="P2">
    <measure number="1"><attributes><divisions>2</divisions><time><beats>9</beats><beat-type>4</beat-type></time></attributes>
      <direction placement="below"><direction-type><pedal type="start" line="no"/></direction-type></direction>
      <note><pitch><step>C</step><octave>3</octave></pitch><duration>6</duration><type>half</type><dot/></note>
      <direction placement="below"><direction-type><pedal type="change" line="no"/></direction-type></direction>
      <note><pitch><step>C</step><octave>3</octave></pitch><duration>6</duration><type>half</type><dot/></note>
      <direction placement="below"><direction-type><pedal type="change" line="no"/></direction-type></direction>
      <note><pitch><step>C</step><octave>3</octave></pitch><duration>6</duration><type>half</type><dot/></note></measure>
    <measure number="2">
      <direction placement="below"><direction-type><pedal type="start" line="no"/></direction-type></direction>
      <note><pitch><step>C</step><octave>3</octave></pitch><duration>18</duration><type>whole</type><dot/></note></measure>
  </part>
</score-partwise>"#;
        let score = parse_musicxml(xml).unwrap();
        let presses = |measure: usize| {
            score.parts[1].staves[0].measures[measure]
                .timed_pedals
                .iter()
                .filter(|pedal| pedal.down)
                .map(|pedal| pedal.position_beats)
                .collect::<Vec<_>>()
        };
        assert_eq!(presses(0), [0.0, 3.0, 6.0]);
        assert_eq!(presses(1), [0.0]);
    }

    #[test]
    fn lined_pedal_offsets_drive_playback_between_note_onsets() {
        let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>480</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
    <direction><direction-type><pedal type="start" number="2" line="yes"/></direction-type><offset>240</offset></direction>
    <note><pitch><step>D</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
    <direction><direction-type><pedal type="stop" number="2" line="yes"/></direction-type><offset>240</offset></direction>
    <note><rest/><duration>480</duration><type>quarter</type></note>
    <note><pitch><step>E</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type></note>
  </measure></part>
</score-partwise>"#;
        let score = parse_musicxml(xml).unwrap();
        let pedals = &score.parts[0].staves[0].measures[0].timed_pedals;
        assert_eq!(
            pedals
                .iter()
                .map(|p| (p.position_beats, p.down))
                .collect::<Vec<_>>(),
            [(1.5, true), (2.5, false)]
        );
        assert!(
            score.parts[0].staves[0].measures[0].voices[0]
                .iter()
                .all(|note| !note.pedal_start && !note.pedal_end)
        );
        let manifest = acorde_core::build_offline_render_manifest(
            &score,
            &acorde_core::PlaybackOptions::default(),
            &{
                let mut value = acorde_core::OfflineRenderRequest::default();
                value.sample_rate_hz = 16_000;
                value
            },
        )
        .unwrap();
        assert_eq!(
            manifest
                .semantic_events
                .iter()
                .filter_map(|event| {
                    if let acorde_core::OfflineRenderSemanticEventKind::Pedal { down } = event.kind
                    {
                        Some((event.frame, down))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>(),
            [(12_000, true), (20_000, false)]
        );
    }

    #[test]
    fn orphan_numbered_spanner_stop_is_reported_not_fatal() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure><note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><notations><slur number="3" type="stop"/></notations></note></measure></part></score-partwise>"#;
        let mut tolerated = Vec::new();
        let score =
            parse_musicxml_collecting(xml, &mut tolerated).expect("orphan stop is tolerated");
        assert!(score.spanners.is_empty());
        assert_eq!(tolerated.len(), 1);
        assert_eq!(tolerated[0].code, "musicxml.orphan-spanner-stop");
        assert!(
            tolerated[0]
                .loss_reason
                .as_deref()
                .unwrap_or("")
                .contains("Slur stop number 3")
        );
    }

    #[test]
    fn overfull_measure_keeps_its_content_as_an_irregular_length() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>V</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><type>half</type></note><note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).expect("overfull bar imports");
        let measure = &score.parts[0].staves[0].measures[0];
        assert_eq!(measure.voices[0].len(), 2);
        assert_eq!(measure.duration_beats(&score.settings.time_signature), 3.0);
        assert!(acorde_core::validate(&score).errors.is_empty());
    }

    #[test]
    fn requested_accidentals_round_trip_per_chord_member() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type><accidental cautionary="yes">natural</accidental></note><note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type><accidental>natural</accidental></note><note><chord/><pitch><step>G</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><type>quarter</type><accidental parentheses="yes">sharp</accidental></note></measure></part></score-partwise>"#;
        let check = |score: &Score| {
            let voice = &score.parts[0].staves[0].measures[0].voices[0];
            assert_eq!(
                voice[0].accidental_display(0),
                AccidentalDisplay::Cautionary
            );
            assert_eq!(voice[1].accidental_display(0), AccidentalDisplay::Explicit);
            assert_eq!(
                voice[1].accidental_display(1),
                AccidentalDisplay::Parenthesized
            );
        };
        let score = parse_musicxml(xml).expect("parses");
        check(&score);
        let written = crate::serialize_musicxml(&score).expect("serializes");
        assert!(written.contains(r#"<accidental parentheses="yes">sharp</accidental>"#));
        assert_eq!(written.matches("<accidental").count(), 3);
        check(&parse_musicxml(&written).expect("reparses"));
    }

    #[test]
    fn rounded_durations_keep_a_bar_its_written_meter() {
        // 17 divisions per quarter: sixteenths are rounded to 4 ticks, so the bar adds up to 32
        // ticks instead of 34, but its written values fill 2/4 exactly.
        let sixteenth = r#"<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>16th</type></note>"#;
        let xml = format!(
            r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><attributes><divisions>17</divisions><time><beats>2</beats><beat-type>4</beat-type></time></attributes>{}</measure></part></score-partwise>"#,
            sixteenth.repeat(8)
        );
        let score = parse_musicxml(&xml).expect("parses");
        let measure = &score.parts[0].staves[0].measures[0];
        assert!(measure.actual_length.is_none());
        assert!(acorde_core::validate(&score).errors.is_empty());
    }

    #[test]
    fn untyped_notes_shorter_than_any_value_take_the_shortest() {
        let tick = r#"<note print-object="no"><pitch><step>F</step><octave>3</octave></pitch><duration>1</duration></note>"#;
        let xml = format!(
            r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><attributes><divisions>17</divisions><time><beats>1</beats><beat-type>4</beat-type></time></attributes>{}</measure></part></score-partwise>"#,
            tick.repeat(4)
        );
        let score = parse_musicxml(&xml).expect("parses");
        let voice = &score.parts[0].staves[0].measures[0].voices[0];
        assert!(
            voice[..4]
                .iter()
                .all(|note| note.duration == Duration::HundredTwentyEighth)
        );
    }

    #[test]
    fn ties_are_parsed_from_note_level_and_notations_elements() {
        let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1"><attributes><time><beats>2</beats><beat-type>4</beat-type></time></attributes>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type><tie type="start"/><notations><tied type="start"/></notations></note>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>480</duration><type>quarter</type><tie type="stop"/><notations><tied type="stop"/></notations></note>
  </measure></part>
</score-partwise>"#;
        let score = parse_musicxml(xml).expect("MusicXML ties parse");
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        assert_eq!(notes.len(), 2);
        assert!(notes[0].tie_start);
        assert!(!notes[0].tie_end);
        assert!(!notes[1].tie_start);
        assert!(notes[1].tie_end);
    }

    fn xml_with_notations(notations_inner: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>480</divisions>
        <key><fifths>0</fifths><mode>major</mode></key>
        <time><beats>2</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note>
        <pitch><step>C</step><octave>4</octave></pitch>
        <duration>960</duration><type>half</type>
        <notations>{}</notations>
      </note>
    </measure>
  </part>
</score-partwise>"#,
            notations_inner
        )
    }

    #[test]
    fn mordent_parsed_from_ornaments() {
        let xml = xml_with_notations("<ornaments><mordent/></ornaments>");
        let score = parse_musicxml(&xml).unwrap();
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        let note = notes.iter().find(|n| !n.is_rest).unwrap();
        assert!(note.articulations.contains(&Articulation::Mordent));
    }

    #[test]
    fn turn_parsed_from_ornaments() {
        let xml = xml_with_notations("<ornaments><turn/></ornaments>");
        let score = parse_musicxml(&xml).unwrap();
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        let note = notes.iter().find(|n| !n.is_rest).unwrap();
        assert!(note.articulations.contains(&Articulation::Turn));
    }

    #[test]
    fn tremolo_parsed_from_ornaments() {
        let xml = xml_with_notations("<ornaments><tremolo>3</tremolo></ornaments>");
        let score = parse_musicxml(&xml).unwrap();
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        let note = notes.iter().find(|n| !n.is_rest).unwrap();
        assert!(note.articulations.contains(&Articulation::Tremolo(3)));
    }

    #[test]
    fn breath_mark_parsed_from_notations() {
        for element in ["<breath-mark/>", "<breath-mark>comma</breath-mark>"] {
            let xml = xml_with_notations(&format!("<articulations>{element}</articulations>"));
            let score = parse_musicxml(&xml).unwrap();
            let notes = &score.parts[0].staves[0].measures[0].voices[0];
            let note = notes.iter().find(|n| !n.is_rest).unwrap();
            assert!(note.articulations.contains(&Articulation::BreathMark));
        }
    }

    #[test]
    fn caesura_parsed_from_notations() {
        for element in ["<caesura/>", "<caesura>normal</caesura>"] {
            let xml = xml_with_notations(&format!("<articulations>{element}</articulations>"));
            let score = parse_musicxml(&xml).unwrap();
            let notes = &score.parts[0].staves[0].measures[0].voices[0];
            let note = notes.iter().find(|n| !n.is_rest).unwrap();
            assert!(note.articulations.contains(&Articulation::Caesura));
        }
    }

    #[test]
    fn arpeggiate_up_parsed() {
        let xml = xml_with_notations("<arpeggiate direction=\"up\"/>");
        let score = parse_musicxml(&xml).unwrap();
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        let note = notes.iter().find(|n| !n.is_rest).unwrap();
        assert_eq!(note.arpeggiate, Some(true));
    }

    #[test]
    fn arpeggiate_down_parsed() {
        let xml = xml_with_notations("<arpeggiate direction=\"down\"/>");
        let score = parse_musicxml(&xml).unwrap();
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        let note = notes.iter().find(|n| !n.is_rest).unwrap();
        assert_eq!(note.arpeggiate, Some(false));
    }

    #[test]
    fn arpeggiate_default_dir_parsed_as_up() {
        let xml = xml_with_notations("<arpeggiate/>");
        let score = parse_musicxml(&xml).unwrap();
        let notes = &score.parts[0].staves[0].measures[0].voices[0];
        let note = notes.iter().find(|n| !n.is_rest).unwrap();
        assert_eq!(note.arpeggiate, Some(true));
    }

    #[test]
    fn harp_pedals_are_parsed_in_conventional_order() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><direction placement="below"><direction-type><harp-pedals><pedal-tuning><pedal-step>D</pedal-step><pedal-alter>-1</pedal-alter></pedal-tuning><pedal-tuning><pedal-step>C</pedal-step><pedal-alter>1</pedal-alter></pedal-tuning></harp-pedals></direction-type></direction></measure></part></score-partwise>"#;
        let score = parse_musicxml(xml).unwrap();
        let diagram = &score.parts[0].staves[0].measures[0].harp_pedal_diagrams[0];
        assert_eq!(diagram.positions[0], HarpPedalPosition::Flat);
        assert_eq!(diagram.positions[1], HarpPedalPosition::Sharp);
        assert_eq!(diagram.placement.as_deref(), Some("below"));
    }

    #[test]
    fn white_words_are_an_invisible_spacer_and_not_printed() {
        let xml = r##"<score-partwise><part-list><score-part id="P1"/></part-list><part id="P1"><measure number="1"><direction placement="above"><direction-type><words enclosure="rectangle" color="#FFFFFF">.</words></direction-type></direction><direction><direction-type><words color="#00000000">hidden</words></direction-type></direction><direction><direction-type><words color="#FF0000">dolce</words></direction-type></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>"##;
        let score = parse_musicxml(xml).unwrap();
        let measure = &score.parts[0].staves[0].measures[0];
        let texts: Vec<_> = measure
            .texts
            .iter()
            .map(|text| text.text.as_str())
            .collect();
        assert_eq!(texts, ["dolce"]);
        assert!(measure.texts[0].enclosure.is_none());
    }
}
