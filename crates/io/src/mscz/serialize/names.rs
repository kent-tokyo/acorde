//! MuseScore names, pitch classes and escaping.
use super::*;

pub(super) fn duration_name(duration: &Duration) -> &'static str {
    match duration {
        Duration::Longa => "long",
        Duration::Breve => "breve",
        Duration::Whole => "whole",
        Duration::Half => "half",
        Duration::Quarter => "quarter",
        Duration::Eighth => "eighth",
        Duration::Sixteenth => "16th",
        Duration::ThirtySecond => "32nd",
        Duration::SixtyFourth => "64th",
        Duration::HundredTwentyEighth => "128th",
        _ => "quarter",
    }
}

pub(super) fn dots(count: u8) -> String {
    if count == 0 {
        String::new()
    } else {
        format!("<dots>{count}</dots>")
    }
}

pub(super) fn clef_name(clef: &Clef) -> &'static str {
    match clef {
        Clef::Treble => "G",
        Clef::Bass => "F",
        // MuseScore names C clefs by line: C3 alto, C4 tenor.
        Clef::Alto => "C3",
        Clef::Tenor => "C4",
        Clef::Percussion => "PERC",
        Clef::Treble8vb => "G8vb",
        Clef::Treble8va => "G8va",
        Clef::Bass8vb => "F8vb",
        Clef::Bass8va => "F8va",
        Clef::Soprano => "C1",
        Clef::MezzoSoprano => "C2",
        Clef::Baritone => "C5",
        Clef::AbcMiddle { base, .. } => clef_name(base),
        _ => "G",
    }
}

pub(super) fn text_style_name(style: &acorde_core::TextStyle) -> &'static str {
    match style {
        acorde_core::TextStyle::ChordSymbol => "ChordSymbol",
        acorde_core::TextStyle::RehearsalMark => "RehearsalMark",
        acorde_core::TextStyle::Technique => "Technique",
        acorde_core::TextStyle::Expression => "Expression",
        acorde_core::TextStyle::Lyrics => "Lyrics",
        acorde_core::TextStyle::FiguredBass => "FiguredBass",
        acorde_core::TextStyle::Generic => "Expression",
        _ => "Expression",
    }
}

/// Tonal pitch class of a spelled note name ("C", "F#", "Bb").
pub(super) fn spelled_tpc(name: &str) -> Option<i32> {
    let mut chars = name.trim().chars();
    let step = Step::from_char(chars.next()?.to_ascii_uppercase())?;
    let alter: i32 = chars
        .map(|accidental| match accidental {
            '#' | '♯' => Some(1),
            'b' | '♭' => Some(-1),
            _ => None,
        })
        .sum::<Option<i32>>()?;
    Some(pitch_tpc(&Pitch::with_alter(step, 4, alter as i8)))
}

pub(super) fn pitch_tpc(pitch: &Pitch) -> i32 {
    let natural = match pitch.step {
        Step::F => 13,
        Step::C => 14,
        Step::G => 15,
        Step::D => 16,
        Step::A => 17,
        Step::E => 18,
        Step::B => 19,
    };
    natural + i32::from(pitch.alter) * 7
}

/// Letter steps of a transposition of `semitones` (a major second is one step, a perfect fifth
/// four), the usual spelling of each interval class.
pub(super) fn transpose_steps(semitones: i8) -> i32 {
    const STEPS: [i32; 12] = [0, 1, 1, 2, 2, 3, 3, 4, 5, 5, 6, 6];
    let semitones = i32::from(semitones);
    let octaves = semitones / 12;
    let rest = semitones % 12;
    octaves * 7 + rest.signum() * STEPS[rest.unsigned_abs() as usize]
}

/// `pitch` moved by `semitones`, spelled a letter distance of [`transpose_steps`] away.
pub(super) fn transpose_pitch(pitch: &Pitch, semitones: i8) -> Pitch {
    const STEPS: [Step; 7] = [
        Step::C,
        Step::D,
        Step::E,
        Step::F,
        Step::G,
        Step::A,
        Step::B,
    ];
    let index = STEPS
        .iter()
        .position(|step| *step == pitch.step)
        .unwrap_or(0) as i32;
    let target = i32::from(pitch.octave) * 7 + index + transpose_steps(semitones);
    let step = STEPS[target.rem_euclid(7) as usize].clone();
    let octave = target.div_euclid(7) as i8;
    let natural = Pitch::new(step.clone(), octave).to_midi();
    let wanted = pitch.to_midi() + i16::from(semitones);
    let alter = (wanted - natural).clamp(-2, 2) as i8;
    Pitch::with_microtone(step, octave, alter, pitch.microtone_cents)
}

pub(super) fn microtone_subtype(cents: i16) -> Option<&'static str> {
    match cents {
        50 => Some("quarter-sharp"),
        -50 => Some("quarter-flat"),
        _ => None,
    }
}

pub(super) fn articulation_subtype(articulation: &Articulation) -> Option<&'static str> {
    match articulation {
        Articulation::Staccato => Some("articStaccatoAbove"),
        Articulation::Staccatissimo => Some("articStaccatissimoAbove"),
        Articulation::Accent => Some("articAccentAbove"),
        Articulation::Tenuto => Some("articTenutoAbove"),
        Articulation::Marcato => Some("articMarcatoAbove"),
        Articulation::Trill => Some("ornamentTrill"),
        Articulation::Mordent => Some("ornamentMordent"),
        Articulation::InvertedMordent => Some("ornamentShortTrill"),
        Articulation::Turn => Some("ornamentTurn"),
        Articulation::InvertedTurn => Some("ornamentTurnInverted"),
        // MuseScore 3 has no tapping or single-note vibrato articulation.
        // Written as `<ChordLine>` instead.
        Articulation::Tap
        | Articulation::LeftHandTap
        | Articulation::Vibrato
        | Articulation::Scoop
        | Articulation::Plop
        | Articulation::Doit
        | Articulation::Falloff => None,
        Articulation::Tremolo(_)
        | Articulation::Fermata
        | Articulation::Shake
        | Articulation::BreathMark
        | Articulation::Caesura => None,
        Articulation::UpBow => Some("stringsUpBow"),
        Articulation::DownBow => Some("stringsDownBow"),
        Articulation::Harmonic => Some("stringsHarmonic"),
        Articulation::OpenString => Some("brassMuteOpen"),
        Articulation::Stopped => Some("brassMuteClosed"),
        Articulation::SnapPizzicato => Some("pluckedSnapPizzicatoAbove"),
        _ => None,
    }
}

pub(super) fn note_head_name(note_head: &NoteHead) -> &'static str {
    match note_head {
        NoteHead::Normal => "normal",
        NoteHead::Diamond => "diamond",
        NoteHead::X => "cross",
        NoteHead::Slash => "slash",
        NoteHead::Cross => "plus",
        NoteHead::Triangle => "triangle",
        _ => "normal",
    }
}

pub(super) fn beam_mode(beam: BeamState) -> Option<&'static str> {
    match beam {
        BeamState::None => None,
        BeamState::Begin => Some("begin"),
        BeamState::Continue => Some("continue"),
        BeamState::End => Some("end"),
        BeamState::BeginEnd | BeamState::BackwardHook | BeamState::ForwardHook => None,
        _ => None,
    }
}

pub(super) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// MuseScore's accidental role: `<role>1` (placed by the user) for every requested accidental,
/// with `<bracket>1` (parentheses) when it is parenthesized.
pub(super) fn write_accidental_role(
    xml: &mut String,
    display: AccidentalDisplay,
) -> Result<(), Error> {
    match display {
        AccidentalDisplay::Auto => Ok(()),
        AccidentalDisplay::Parenthesized => {
            write!(xml, "<bracket>1</bracket><role>1</role>").map_err(fmt_error)
        }
        AccidentalDisplay::Explicit
        | AccidentalDisplay::Cautionary
        | AccidentalDisplay::Editorial => write!(xml, "<role>1</role>").map_err(fmt_error),
        _ => write!(xml, "<role>1</role>").map_err(fmt_error),
    }
}

/// A navigation mark as MuseScore's `<Marker>` (segno, coda, fine, to coda) or `<Jump>`
/// (D.C./D.S. with where it plays until and continues). Unknown marks write nothing.
pub(super) fn mscx_navigation(mark: &str) -> String {
    let marker = |label: &str, text: &str| {
        format!(
            "<Marker><style>Repeat Text Left</style><text>{text}</text><label>{label}</label></Marker>"
        )
    };
    let jump = |text: &str, to: &str, until: &str, continue_at: &str| {
        format!(
            "<Jump><style>Repeat Text Right</style><text>{text}</text><jumpTo>{to}</jumpTo><playUntil>{until}</playUntil><continueAt>{continue_at}</continueAt></Jump>"
        )
    };
    match mark {
        "Segno" => marker("segno", "<sym>segno</sym>"),
        "Coda" => marker("codab", "<sym>coda</sym>"),
        "Fine" => marker("fine", "Fine"),
        "ToCoda" => marker("coda", "To Coda"),
        "DaCapo" => jump("D.C.", "start", "end", ""),
        "DaCapoAlFine" => jump("D.C. al Fine", "start", "fine", ""),
        "DaCapoAlCoda" => jump("D.C. al Coda", "start", "coda", "codab"),
        "DalSegno" => jump("D.S.", "segno", "end", ""),
        "DalSegnoAlFine" => jump("D.S. al Fine", "segno", "fine", ""),
        "DalSegnoAlCoda" => jump("D.S. al Coda", "segno", "coda", "codab"),
        _ => String::new(),
    }
}

pub(super) fn fmt_error(_: std::fmt::Error) -> Error {
    Error::Xml("MSCX serialization formatting failed".to_string())
}

/// MuseScore moves a rest from the middle line by an offset in staff spaces, downward
/// positive; a staff step is half a space.
pub(super) fn rest_offset(note: &Note, middle_step: i16) -> String {
    let Some(display) = &note.rest_display else {
        return String::new();
    };
    let steps = diatonic_step(display) - middle_step;
    if steps == 0 {
        return String::new();
    }
    format!("<offset x=\"0\" y=\"{}\"/>", -f64::from(steps) / 2.0)
}

pub(super) fn offset_element(offset: Option<(f64, f64)>) -> String {
    offset.map_or_else(String::new, |(x, y)| {
        format!("<offset x=\"{x}\" y=\"{y}\"/>")
    })
}
