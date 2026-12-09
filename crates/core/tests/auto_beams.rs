//! `Score::apply_auto_beams` and `auto_beam_groups`: meter-aware beams for newly composed
//! notes that never overwrite authored groupings (#648).

use BeamState::{Begin as B, Continue as C, End as E, None as N};
use acorde_core::{
    BeamState, Duration, Note, Pitch, Score, Step, TimeSignature, TupletBoundary, TupletInfo,
    auto_beam_groups,
};

fn note(duration: Duration) -> Note {
    Note::new(Pitch::new(Step::G, 4), duration)
}

fn eighths(count: usize) -> Vec<Note> {
    (0..count).map(|_| note(Duration::Eighth)).collect()
}

fn meter(numerator: u8, denominator: u8) -> TimeSignature {
    TimeSignature {
        numerator,
        denominator,
    }
}

fn score_with(numerator: u8, denominator: u8, voice: Vec<Note>) -> Score {
    let mut score = Score::new("auto beams", 120, numerator, denominator, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = voice;
    score
}

fn states(score: &Score, measure: usize) -> Vec<BeamState> {
    score.parts[0].staves[0].measures[measure].voices[0]
        .iter()
        .map(|note| note.beam)
        .collect()
}

#[test]
fn six_eighths_in_three_four_become_three_pairs() {
    let mut score = score_with(3, 4, eighths(6));
    assert_eq!(score.apply_auto_beams(), 3);
    assert_eq!(states(&score, 0), [B, E, B, E, B, E]);
}

#[test]
fn compound_meter_groups_by_dotted_quarter() {
    let mut score = score_with(6, 8, eighths(6));
    assert_eq!(score.apply_auto_beams(), 2);
    assert_eq!(states(&score, 0), [B, C, E, B, C, E]);
}

#[test]
fn rests_and_longer_notes_split_groups() {
    // 4/4: e e | e r | q | s s s s
    let voice = vec![
        note(Duration::Eighth),
        note(Duration::Eighth),
        note(Duration::Eighth),
        Note::rest(Duration::Eighth),
        note(Duration::Quarter),
        note(Duration::Sixteenth),
        note(Duration::Sixteenth),
        note(Duration::Sixteenth),
        note(Duration::Sixteenth),
    ];
    let mut score = score_with(4, 4, voice);
    assert_eq!(score.apply_auto_beams(), 2);
    assert_eq!(states(&score, 0), [B, E, N, N, N, B, C, C, E]);
}

#[test]
fn partially_authored_voice_is_left_untouched() {
    let mut voice = eighths(4);
    voice[0].beam = B;
    voice[1].beam = E;
    let mut score = score_with(2, 4, voice);
    assert_eq!(score.apply_auto_beams(), 0);
    assert_eq!(states(&score, 0), [B, E, N, N]);
}

#[test]
fn explicitly_unbeamed_notes_stay_flagged() {
    let mut voice = eighths(4);
    voice[1].explicit_unbeamed = true;
    let mut score = score_with(2, 4, voice);
    assert_eq!(score.apply_auto_beams(), 1);
    assert_eq!(states(&score, 0), [N, N, B, E]);
}

#[test]
fn meter_changes_carry_forward_per_staff() {
    let mut score = Score::new("meters", 120, 2, 4, 0, 3);
    let staff = &mut score.parts[0].staves[0];
    staff.measures[0].voices[0] = eighths(4);
    staff.measures[1].time_sig = Some(meter(6, 8));
    staff.measures[1].voices[0] = eighths(6);
    staff.measures[2].voices[0] = eighths(6);
    assert_eq!(score.apply_auto_beams(), 6);
    assert_eq!(states(&score, 0), [B, E, B, E]);
    assert_eq!(states(&score, 1), [B, C, E, B, C, E]);
    assert_eq!(states(&score, 2), [B, C, E, B, C, E]);
}

#[test]
fn triplets_beam_within_their_beat() {
    let mut voice: Vec<Note> = eighths(3)
        .into_iter()
        .map(|mut note| {
            note.tuplet = Some(TupletInfo {
                actual_notes: 3,
                normal_notes: 2,
            });
            note
        })
        .collect();
    voice[0].tuplet_boundary = Some(TupletBoundary::Start);
    voice[2].tuplet_boundary = Some(TupletBoundary::Stop);
    voice.extend(eighths(2));
    let mut score = score_with(2, 4, voice);
    assert_eq!(score.apply_auto_beams(), 2);
    assert_eq!(states(&score, 0), [B, C, E, B, E]);
}

#[test]
fn applying_twice_is_idempotent_and_matches_display_groups() {
    let voice = eighths(6);
    assert_eq!(
        auto_beam_groups(&voice, &meter(3, 4)),
        vec![vec![0, 1], vec![2, 3], vec![4, 5]]
    );
    let mut score = score_with(3, 4, voice);
    score.apply_auto_beams();
    let once = score.clone();
    assert_eq!(score.apply_auto_beams(), 0);
    assert_eq!(states(&score, 0), states(&once, 0));
}
