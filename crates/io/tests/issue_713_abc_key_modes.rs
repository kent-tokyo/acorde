#![cfg(feature = "abc")]

//! ABC 2.1 §3.1.14 (#713): a `K:` field may name a mode after its tonic. Only the first three
//! letters of the mode are read, case is ignored, the space may be left out, and `m` stands for
//! minor. Each mode's signature is the major key a fixed number of fifths away from the tonic's.

use acorde_core::{KeySignature, Score, Step};
use acorde_io::{parse_abc, serialize_abc};

fn tune(key: &str) -> String {
    format!("X:1\nM:4/4\nL:1/4\nK:{key}\nCDEF|GABc|\n")
}

fn key_of(key: &str) -> KeySignature {
    parse_abc(&tune(key))
        .unwrap_or_else(|error| panic!("K:{key} parses: {error}"))
        .settings
        .key_signature
}

/// (`K:` value, expected fifths, expected mode), taken from the table in ABC 2.1 §3.1.14.
const MODAL_KEYS: &[(&str, i8, &str)] = &[
    // Ionian: the major key.
    ("C ionian", 0, "ionian"),
    ("EbIon", -3, "ionian"),
    // Aeolian: the natural minor key.
    ("A aeolian", 0, "aeolian"),
    ("E aeo", 1, "aeolian"),
    ("A#Aeo", 7, "aeolian"),
    // Mixolydian: one fifth flatwards.
    ("G mixolydian", 0, "mixolydian"),
    ("A mix", 2, "mixolydian"),
    ("F#MIX", 5, "mixolydian"),
    ("GbMix", -7, "mixolydian"),
    // Dorian: two fifths flatwards.
    ("D dorian", 0, "dorian"),
    ("E dor", 2, "dorian"),
    ("Edor", 2, "dorian"),
    ("D Dorian", 0, "dorian"),
    ("BbDor", -4, "dorian"),
    // Phrygian: four fifths flatwards.
    ("E phrygian", 0, "phrygian"),
    ("B phr", 1, "phrygian"),
    ("E#Phr", 7, "phrygian"),
    // Lydian: one fifth sharpwards.
    ("F lydian", 0, "lydian"),
    ("Bb lyd", -1, "lydian"),
    ("FbLyd", -7, "lydian"),
    // Locrian: five fifths flatwards.
    ("B locrian", 0, "locrian"),
    ("F# loc", 1, "locrian"),
    ("B#Loc", 7, "locrian"),
    ("BbLoc", -7, "locrian"),
];

#[test]
fn header_key_with_a_mode_gets_the_mode_and_its_signature() {
    for &(key, fifths, mode) in MODAL_KEYS {
        let got = key_of(key);
        assert_eq!((got.fifths, got.mode.as_str()), (fifths, mode), "K:{key}");
    }
}

#[test]
fn major_and_minor_spellings_keep_their_signatures() {
    for (key, fifths, mode) in [
        ("G", 1, "major"),
        ("C major", 0, "major"),
        ("Gmaj", 1, "major"),
        ("Dm", -1, "minor"),
        ("Bbm", -5, "minor"),
        ("A m", 0, "minor"),
        ("D min", -1, "minor"),
        ("A minor", 0, "minor"),
        ("F#Minor", 3, "minor"),
        ("A#m", 7, "minor"),
        ("Abm", -7, "minor"),
        ("D maj =c", 2, "major"),
    ] {
        let got = key_of(key);
        assert_eq!((got.fifths, got.mode.as_str()), (fifths, mode), "K:{key}");
    }
}

#[test]
fn mode_is_read_before_modifying_accidentals() {
    // The `^f` that modifies the signature is not applied, but the tonic and mode before it are
    // read, as `K:D maj =c` is.
    let got = key_of("D Phr ^f");
    assert_eq!((got.fifths, got.mode.as_str()), (-2, "phrygian"));
}

fn alters(score: &Score, measure: usize) -> Vec<(Step, i8)> {
    score.parts[0].staves[0].measures[measure].voices[0]
        .iter()
        .filter(|note| !note.is_rest)
        .map(|note| {
            let pitch = note.pitches.first().expect("pitched note");
            (pitch.step.clone(), pitch.alter)
        })
        .collect()
}

#[test]
fn notes_take_the_modal_signature() {
    // E dorian has the signature of D major: F and C are sharp.
    let score = parse_abc(&tune("E dor")).expect("parses");
    assert_eq!(
        alters(&score, 0),
        [(Step::C, 1), (Step::D, 0), (Step::E, 0), (Step::F, 1)]
    );
}

#[test]
fn inline_key_with_a_mode_applies_from_its_measure() {
    let abc = "X:1\nM:4/4\nL:1/4\nK:C\nCDEF|[K:A mix]CDEF|\n";
    let score = parse_abc(abc).expect("parses");
    let staff = &score.parts[0].staves[0];
    let key = staff.measures[1].key_sig.as_ref().expect("key change");
    assert_eq!((key.fifths, key.mode.as_str()), (2, "mixolydian"));
    assert_eq!(
        alters(&score, 1),
        [(Step::C, 1), (Step::D, 0), (Step::E, 0), (Step::F, 1)]
    );
}

#[test]
fn modal_key_round_trips_through_abc() {
    for &(key, fifths, mode) in MODAL_KEYS {
        let abc = serialize_abc(&parse_abc(&tune(key)).expect("parses")).expect("serializes");
        let again = parse_abc(&abc)
            .expect("exported ABC parses")
            .settings
            .key_signature;
        assert_eq!(
            (again.fifths, again.mode.as_str()),
            (fifths, mode),
            "K:{key} exported as:\n{abc}"
        );
    }
}

#[test]
fn modal_key_is_written_with_its_tonic_and_mode() {
    let abc = serialize_abc(&parse_abc(&tune("E dorian")).expect("parses")).expect("serializes");
    assert!(abc.contains("\nK:EDor\n"), "{abc}");
}
