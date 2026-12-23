//! Built-in Stradella (standard-bass) button layouts, conventional button notation and a
//! left-hand fingering proposal.
//!
//! Layouts and fingering follow common published conventions. Instruments differ, so
//! results are proposals that still need performer review.
use serde::{Deserialize, Serialize};

use super::{
    notation::Articulation,
    score::Score,
    standard_bass::{StandardBassChordButton, StandardBassNoteButton, StandardBassProfile},
    standard_bass_button_layout::{
        LocatedStandardBassProfile, StandardBassButtonLocation, StandardBassButtonRow,
    },
    standard_bass_patterns::ProfiledAccompanimentAction,
    standard_bass_preset::ProfiledBassPulseActionKind,
};

/// Lowest MIDI note of the single-note bass octave (C2).
const BASS_LOW: u8 = 36;
/// Lowest MIDI note of the chord octave (C3).
const CHORD_LOW: u8 = 48;
/// Widest gap, in columns, between simultaneously pressed bass and chord buttons.
const DEFAULT_REACH: u16 = 5;
const MAX_COLUMNS: u8 = 24;

/// Button counts with a built-in layout.
pub const STRADELLA_SIZES: [u16; 10] = [8, 12, 24, 32, 48, 60, 72, 80, 96, 120];

/// Line-of-fifths name of a column (`0` = C, `1` = G, `-1` = F).
pub fn stradella_column_name(column: i8) -> String {
    const LETTERS: [char; 7] = ['F', 'C', 'G', 'D', 'A', 'E', 'B'];
    let index = i32::from(column) + 1;
    let accidentals = index.div_euclid(7);
    let mut name = String::from(LETTERS[index.rem_euclid(7) as usize]);
    let mark = if accidentals < 0 { "b" } else { "#" };
    for _ in 0..accidentals.unsigned_abs() {
        name.push_str(mark);
    }
    name
}

fn pitch_class(column: i8) -> u8 {
    (i32::from(column) * 7).rem_euclid(12) as u8
}

fn row_prefix(row: StandardBassButtonRow) -> &'static str {
    use StandardBassButtonRow as Row;
    match row {
        Row::Fundamental => "bass",
        Row::CounterBass => "counter",
        Row::Major => "major",
        Row::Minor => "minor",
        Row::Seventh => "seventh",
        Row::Diminished => "dim",
        Row::OtherBass => "other-bass",
        Row::OtherChord => "other-chord",
    }
}

/// Build a layout from the column of its first (flattest) button, its column count and the
/// rows it carries. Button IDs are `<row>:<column name>`, for example `major:C`; button
/// positions are column numbers on the line of fifths.
///
/// Chord buttons sound three notes: the seventh and diminished rows leave out the fifth,
/// as current instruments do.
pub fn build_stradella_profile(
    first_column: i8,
    columns: u8,
    rows: &[StandardBassButtonRow],
) -> Result<LocatedStandardBassProfile, String> {
    use StandardBassButtonRow as Row;
    if columns == 0 || columns > MAX_COLUMNS {
        return Err(format!("a layout needs 1 to {MAX_COLUMNS} columns"));
    }
    if !(-15..=15).contains(&first_column) {
        return Err("the first column must be within 15 fifths of C".into());
    }
    let mut profile = StandardBassProfile {
        bass_buttons: Vec::new(),
        chord_buttons: Vec::new(),
        max_distance: DEFAULT_REACH,
    };
    let mut locations = Vec::new();
    for (index, &row) in rows.iter().enumerate() {
        if rows[..index].contains(&row) || matches!(row, Row::OtherBass | Row::OtherChord) {
            return Err("rows must be distinct standard rows".into());
        }
        for offset in 0..columns {
            let column = first_column + offset as i8;
            let root = pitch_class(column);
            let id = format!("{}:{}", row_prefix(row), stradella_column_name(column));
            let position = i16::from(column);
            let chord = |intervals: [u8; 3]| {
                let mut midi: Vec<u8> = intervals
                    .iter()
                    .map(|i| CHORD_LOW + (root + i) % 12)
                    .collect();
                midi.sort_unstable();
                midi
            };
            match row {
                Row::Fundamental => profile.bass_buttons.push(StandardBassNoteButton {
                    id: id.clone(),
                    position,
                    midi: BASS_LOW + root,
                }),
                Row::CounterBass => profile.bass_buttons.push(StandardBassNoteButton {
                    id: id.clone(),
                    position,
                    midi: BASS_LOW + (root + 4) % 12,
                }),
                _ => profile.chord_buttons.push(StandardBassChordButton {
                    id: id.clone(),
                    position,
                    midi: chord(match row {
                        Row::Major => [0, 4, 7],
                        Row::Minor => [0, 3, 7],
                        Row::Seventh => [0, 4, 10],
                        _ => [0, 3, 9],
                    }),
                }),
            }
            locations.push(StandardBassButtonLocation {
                id,
                row,
                column: i16::from(column),
            });
        }
    }
    if profile.bass_buttons.is_empty() {
        return Err("a layout needs a bass row".into());
    }
    Ok(LocatedStandardBassProfile { profile, locations })
}

/// The usual layout for an instrument with `buttons` bass buttons (see [`STRADELLA_SIZES`]).
/// Some instruments of the same size differ; use [`build_stradella_profile`] for those.
pub fn stradella_profile(buttons: u16) -> Result<LocatedStandardBassProfile, String> {
    use StandardBassButtonRow as Row;
    let two = [Row::Fundamental, Row::Major];
    let three = [Row::Fundamental, Row::Major, Row::Minor];
    let four = [Row::Fundamental, Row::Major, Row::Minor, Row::Seventh];
    let five = [
        Row::CounterBass,
        Row::Fundamental,
        Row::Major,
        Row::Minor,
        Row::Seventh,
    ];
    let six = [
        Row::CounterBass,
        Row::Fundamental,
        Row::Major,
        Row::Minor,
        Row::Seventh,
        Row::Diminished,
    ];
    let (first, columns, rows): (i8, u8, &[Row]) = match buttons {
        8 => (-1, 4, &two),
        12 => (-2, 6, &two),
        24 => (-3, 8, &three),
        32 => (-3, 8, &four),
        48 => (-3, 8, &six),
        60 => (-5, 12, &five),
        72 => (-5, 12, &six),
        80 => (-7, 16, &five),
        96 => (-7, 16, &six),
        120 => (-9, 20, &six),
        _ => return Err(format!("no built-in layout with {buttons} bass buttons")),
    };
    build_stradella_profile(first, columns, rows)
}

fn location<'a>(
    instrument: &'a LocatedStandardBassProfile,
    id: &str,
) -> Option<&'a StandardBassButtonLocation> {
    instrument.locations.iter().find(|l| l.id == id)
}

fn chord_sign(row: StandardBassButtonRow) -> Option<&'static str> {
    use StandardBassButtonRow as Row;
    match row {
        Row::Major => Some("M"),
        Row::Minor => Some("m"),
        Row::Seventh => Some("7"),
        Row::Diminished => Some("d"),
        _ => None,
    }
}

/// Write the conventional button notation onto the accompaniment notes named by `actions`:
/// `M`, `m`, `7` or `d` on the first chord button and on each change of chord type, and a
/// tenuto mark on counter-bass notes. Existing technique text is never overwritten; if a
/// chord note already has some, nothing is changed and an error is returned.
pub fn annotate_stradella_notation(
    score: &mut Score,
    actions: &[ProfiledAccompanimentAction],
    instrument: &LocatedStandardBassProfile,
) -> Result<(), String> {
    let mut output = score.clone();
    let mut last_sign = None;
    for action in actions {
        let row = location(instrument, &action.button_id)
            .ok_or_else(|| format!("unknown button {}", action.button_id))?
            .row;
        let note = note_mut(&mut output, action).ok_or("an action does not address a note")?;
        if action.kind == ProfiledBassPulseActionKind::Chord {
            let sign = chord_sign(row).ok_or("a chord action uses a bass row")?;
            if last_sign != Some(sign) {
                if note.technique_text.is_some() {
                    return Err("a chord note already has technique text".into());
                }
                note.technique_text = Some(sign.into());
                last_sign = Some(sign);
            }
        } else if row == StandardBassButtonRow::CounterBass
            && !note.articulations.contains(&Articulation::Tenuto)
        {
            note.articulations.push(Articulation::Tenuto);
        }
    }
    *score = output;
    Ok(())
}

fn note_mut<'a>(
    score: &'a mut Score,
    action: &ProfiledAccompanimentAction,
) -> Option<&'a mut super::score::Note> {
    let a = &action.target;
    score
        .parts
        .get_mut(a.part)?
        .staves
        .get_mut(a.staff)?
        .measures
        .get_mut(a.measure)?
        .voices
        .get_mut(a.voice)?
        .get_mut(a.note)
}

/// Which fingers carry the fundamental bass and its major chord.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum StradellaFingeringSystem {
    /// Ring finger (4) on the bass, middle (3) on the major chord.
    #[default]
    FourThree,
    /// Middle finger (3) on the bass, index (2) on the major chord.
    ThreeTwo,
}

#[derive(Clone, Copy)]
struct Button {
    row: StandardBassButtonRow,
    column: i16,
    alternate: bool,
}

/// The finger the chosen convention puts on a button, given the last chord row.
fn preferred(system: StradellaFingeringSystem, button: Button, chord: StandardBassButtonRow) -> u8 {
    use StandardBassButtonRow as Row;
    let major_context = chord == Row::Major;
    let four_three = system == StradellaFingeringSystem::FourThree;
    match button.row {
        Row::Major if four_three => 3,
        Row::Major | Row::Minor | Row::Seventh | Row::Diminished | Row::OtherChord => 2,
        // The alternate bass of a bass/chord/fifth/chord figure.
        _ if button.alternate && four_three && major_context => 2,
        _ if button.alternate => 3,
        _ if four_three => 4,
        _ => 3,
    }
}

/// Propose a finger (2 to 5) for every action, in written order.
///
/// The cheapest sequence keeps each button on the finger the chosen convention gives it,
/// keeps a repeated button on the same finger, and avoids moving one finger between two
/// buttons or crossing fingers. The thumb is never used.
pub fn propose_stradella_fingering(
    actions: &[ProfiledAccompanimentAction],
    instrument: &LocatedStandardBassProfile,
    system: StradellaFingeringSystem,
) -> Result<Vec<u8>, String> {
    const FINGERS: [u8; 4] = [2, 3, 4, 5];
    if actions.is_empty() {
        return Ok(Vec::new());
    }
    let buttons = actions
        .iter()
        .map(|action| {
            location(instrument, &action.button_id)
                .map(|l| Button {
                    row: l.row,
                    column: l.column,
                    alternate: action.alternate_bass,
                })
                .ok_or_else(|| format!("unknown button {}", action.button_id))
        })
        .collect::<Result<Vec<_>, _>>()?;
    // The chord row that belongs to each attack: the next chord, else the previous one.
    let mut chord_rows = vec![StandardBassButtonRow::Major; actions.len()];
    let mut next = None;
    for (index, action) in actions.iter().enumerate().rev() {
        if action.kind == ProfiledBassPulseActionKind::Chord {
            next = Some(buttons[index].row);
        }
        if let Some(row) = next {
            chord_rows[index] = row;
        }
    }
    let unary = |index: usize, finger: u8| -> u32 {
        let want = preferred(system, buttons[index], chord_rows[index]);
        u32::from(finger.abs_diff(want)) * 10 + u32::from(finger == 5) * 5
    };
    let transition = |a: usize, fa: u8, b: usize, fb: u8| -> u32 {
        let (x, y) = (buttons[a], buttons[b]);
        if x.row == y.row && x.column == y.column {
            return u32::from(fa != fb) * 8;
        }
        if fa == fb {
            return 8;
        }
        // Higher columns are reached by the index side of the hand.
        let columns = (y.column - x.column).signum();
        let fingers = (i16::from(fb) - i16::from(fa)).signum();
        u32::from(columns != 0 && columns == fingers) * 4
    };
    let mut cost: [u32; 4] = std::array::from_fn(|i| unary(0, FINGERS[i]));
    let mut back = vec![[0usize; 4]; actions.len()];
    for (index, row) in back.iter_mut().enumerate().skip(1) {
        let mut next_cost = [u32::MAX; 4];
        for (j, &finger) in FINGERS.iter().enumerate() {
            for (i, &previous) in FINGERS.iter().enumerate() {
                let total = cost[i]
                    .saturating_add(transition(index - 1, previous, index, finger))
                    .saturating_add(unary(index, finger));
                if total < next_cost[j] {
                    next_cost[j] = total;
                    row[j] = i;
                }
            }
        }
        cost = next_cost;
    }
    let mut state = (0..4).min_by_key(|&i| cost[i]).unwrap_or(0);
    let mut fingers = vec![0; actions.len()];
    for index in (0..actions.len()).rev() {
        fingers[index] = FINGERS[state];
        state = back[index][state];
    }
    Ok(fingers)
}

/// Write proposed fingers onto the accompaniment notes named by `actions`. Fails without
/// changing the score if a length differs, an address is wrong or a note is already fingered.
pub fn apply_stradella_fingering(
    score: &mut Score,
    actions: &[ProfiledAccompanimentAction],
    fingers: &[u8],
) -> Result<(), String> {
    if actions.len() != fingers.len() {
        return Err("one finger is needed for each action".into());
    }
    let mut output = score.clone();
    for (action, &finger) in actions.iter().zip(fingers) {
        let note = note_mut(&mut output, action).ok_or("an action does not address a note")?;
        if note.fingering.is_some() || !note.fingerings.is_empty() {
            return Err("an accompaniment note is already fingered".into());
        }
        note.fingering = Some(finger);
        note.fingerings = vec![finger];
    }
    *score = output;
    Ok(())
}
