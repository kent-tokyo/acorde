use super::*;

/// A free-reed instrument a host can synthesize with its own reed model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum FreeReedKind {
    Accordion,
    Bandoneon,
    Concertina,
}

/// The reeds that sound one note of a free-reed instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FreeReedVoice {
    /// Index of the note in the events the voices were computed for.
    pub event_index: usize,
    pub kind: FreeReedKind,
    /// A 16' reed, an octave below the written pitch.
    pub low: bool,
    /// Number of 8' reeds, 0–3; two or three beat against each other.
    pub middle: u8,
    /// A 4' reed, an octave above the written pitch.
    pub high: bool,
}

impl FreeReedVoice {
    /// The reeds `low`, `middle` (0–3) and `high` of `kind` on the event at `event_index`.
    pub fn new(event_index: usize, kind: FreeReedKind, low: bool, middle: u8, high: bool) -> Self {
        Self {
            event_index,
            kind,
            low,
            middle: middle.min(3),
            high,
        }
    }
}

/// The reeds of every accordion, bandoneon and concertina note in `events`.
///
/// Instruments are recognized by part or instrument name (several languages) and by General
/// MIDI programs 21 (accordion) and 23 (tango accordion, played as bandoneon). A name only
/// overrides programs 0 and 20–23, so a part named after a player but set to another sound
/// keeps it. Accordion notes follow the register switch written on their staff; without one
/// the right hand plays two 8' reeds and the other staves add the 4' reed to a single 8'.
pub fn free_reed_voices(score: &crate::Score, events: &[PlaybackEvent]) -> Vec<FreeReedVoice> {
    events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| {
            let source = event.source.as_ref()?;
            let part = score.parts.get(source.part)?;
            let kind = recognize(part, event.program)?;
            let (low, middle, high) = match kind {
                FreeReedKind::Bandoneon => (false, 1, true),
                FreeReedKind::Concertina => (false, 1, false),
                FreeReedKind::Accordion => {
                    let written = register(part, source);
                    match written {
                        Some(mark) if mark.middle > 0 || mark.low || mark.high => {
                            (mark.low, mark.middle, mark.high)
                        }
                        _ if source.staff == 0 => (false, 2, false),
                        _ => (false, 1, true),
                    }
                }
            };
            Some(FreeReedVoice::new(index, kind, low, middle, high))
        })
        .collect()
}

fn recognize(part: &crate::Part, program: u8) -> Option<FreeReedKind> {
    let overridable = program == 0 || (20..=23).contains(&program);
    let names = [
        Some(part.name.as_str()),
        part.instrument.as_ref().map(|i| i.name.as_str()),
        part.instrument.as_ref().map(|i| i.id.as_str()),
    ];
    let has = |words: &[&str]| {
        overridable
            && names.iter().flatten().any(|name| {
                let name = name.to_lowercase();
                words.iter().any(|word| name.contains(word))
            })
    };
    if has(&[
        "bandoneon",
        "bandonéon",
        "bandoneón",
        "bandonion",
        "バンドネオン",
    ]) {
        Some(FreeReedKind::Bandoneon)
    } else if has(&[
        "concertina",
        "konzertina",
        "コンサーティーナ",
        "コンサーティナ",
        "コンサルティーナ",
        "コンチェルティーナ",
    ]) {
        Some(FreeReedKind::Concertina)
    } else if program == 23 {
        Some(FreeReedKind::Bandoneon)
    } else if program == 21
        || has(&[
            "accordion",
            "accordéon",
            "akkordeon",
            "fisarmonica",
            "acordeón",
            "acordeon",
            "アコーディオン",
        ])
    {
        Some(FreeReedKind::Accordion)
    } else {
        None
    }
}

/// The register in force at a note: the latest mark at or before it on its staff.
fn register<'a>(
    part: &'a crate::Part,
    source: &crate::NoteAddr,
) -> Option<&'a crate::AccordionRegistration> {
    let measures = &part.staves.get(source.staff)?.measures;
    let beats: f64 = measures
        .get(source.measure)?
        .voices
        .get(source.voice)?
        .iter()
        .take(source.note)
        .filter(|n| !n.is_grace && !n.is_cue)
        .map(|n| n.beats())
        .sum();
    (0..=source.measure).rev().find_map(|index| {
        measures[index]
            .accordion_registrations
            .iter()
            .filter(|m| index < source.measure || m.position_beats <= beats + 1e-9)
            .max_by(|a, b| a.position_beats.total_cmp(&b.position_beats))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Duration, Note, Pitch, PlaybackOptions, Score, Step};

    fn voices(name: &str, program: u8) -> Vec<FreeReedVoice> {
        let mut score = Score::new("reeds", 120, 4, 4, 0, 1);
        score.parts[0].name = name.to_string();
        score.parts[0].midi_program = program;
        score.parts[0].staves[0].measures[0].voices[0] =
            vec![Note::new(Pitch::new(Step::A, 4), Duration::Whole)];
        let events = crate::to_playback_events(&score, &PlaybackOptions::default());
        free_reed_voices(&score, &events)
    }

    fn reeds(name: &str, program: u8) -> Option<(FreeReedKind, bool, u8, bool)> {
        voices(name, program)
            .first()
            .map(|v| (v.kind, v.low, v.middle, v.high))
    }

    #[test]
    fn instruments_are_recognized_by_name_and_program() {
        use FreeReedKind::{Accordion, Bandoneon, Concertina};
        assert_eq!(reeds("Fisarmonica", 0), Some((Accordion, false, 2, false)));
        assert_eq!(reeds("", 21), Some((Accordion, false, 2, false)));
        assert_eq!(reeds("Tango", 23), Some((Bandoneon, false, 1, true)));
        assert_eq!(reeds("バンドネオン", 21), Some((Bandoneon, false, 1, true)));
        assert_eq!(
            reeds("Anglo Concertina", 22),
            Some((Concertina, false, 1, false))
        );
        assert_eq!(reeds("Piano", 0), None);
        // A part named after the instrument but set to another sound keeps that sound.
        assert_eq!(reeds("Accordion", 73), None);
    }

    #[test]
    fn a_register_switch_chooses_the_accordion_reeds() {
        let mut score = Score::new("reeds", 120, 4, 4, 0, 1);
        score.parts[0].midi_program = 21;
        let measure = &mut score.parts[0].staves[0].measures[0];
        measure.voices[0] = vec![
            Note::new(Pitch::new(Step::A, 4), Duration::Half),
            Note::new(Pitch::new(Step::B, 4), Duration::Half),
        ];
        measure.accordion_registrations = vec![crate::AccordionRegistration {
            position_beats: 2.0,
            high: false,
            middle: 0,
            low: true,
            above: None,
        }];
        let events = crate::to_playback_events(&score, &PlaybackOptions::default());
        let reeds: Vec<_> = free_reed_voices(&score, &events)
            .iter()
            .map(|v| (v.low, v.middle, v.high))
            .collect();
        assert_eq!(reeds, [(false, 2, false), (true, 0, false)]);
    }
}
