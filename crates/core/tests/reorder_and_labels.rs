//! Reordering parts is refused when the order would not be a permutation or would break a
//! part group, and chord symbols print their usual compact labels.

use acorde_core::{ChordSymbol, Command, CommandStack, Score};
use serde_json::json;

fn three_parts() -> Score {
    let mut score = Score::new("order", 120, 4, 4, 0, 1);
    let part = score.parts[0].clone();
    score.parts.push(part.clone());
    score.parts.push(part);
    score
}

fn reorder(score: &mut Score, order: &[usize]) -> Result<(), String> {
    let command: Command =
        serde_json::from_value(json!({"type": "reorder_parts", "order": order})).unwrap();
    CommandStack::new(2)
        .execute(command, score)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[test]
fn orders_that_are_not_permutations_or_split_a_group_are_refused() {
    let mut score = three_parts();
    for order in [&[0, 1][..], &[0, 1, 7], &[0, 0, 1]] {
        assert!(reorder(&mut score, order).is_err(), "{order:?}");
    }
    score.part_groups = serde_json::from_value(json!([
        {"first_part": 0, "last_part": 1, "symbol": "Brace", "barlines_connect": true}
    ]))
    .unwrap();
    assert!(
        reorder(&mut score, &[0, 2, 1])
            .unwrap_err()
            .contains("split")
    );
    reorder(&mut score, &[2, 1, 0]).unwrap();
    assert_eq!(score.part_groups[0].first_part, 1);
    assert_eq!(score.part_groups[0].last_part, 2);
}

#[test]
fn chord_symbols_print_compact_labels() {
    let kinds = [
        ("major", "C"),
        ("minor", "Cm"),
        ("augmented", "Caug"),
        ("diminished", "Cdim"),
        ("dominant", "C7"),
        ("major-seventh", "Cmaj7"),
        ("minor-seventh", "Cm7"),
        ("suspended-second", "Csus2"),
        ("suspended-fourth", "Csus4"),
        ("power", "C5"),
        ("major-add9", "Cadd9"),
        ("dominant-flat-five", "C7b5"),
    ];
    for (kind, label) in kinds {
        let chord: ChordSymbol =
            serde_json::from_value(json!({"root": "C", "kind": kind})).unwrap();
        assert_eq!(chord.display_text(), label, "{kind}");
        let suffix = &label[1..];
        if !suffix.is_empty() {
            assert_eq!(ChordSymbol::kind_for_suffix(suffix), Some(kind));
        }
    }
    let slash: ChordSymbol = serde_json::from_value(json!({
        "root": "D", "kind": "dominant", "bass": "F#",
        "degrees": [
            {"value": 9, "alter": -1, "kind": "add"},
            {"value": 5, "alter": 1, "kind": "alter"},
            {"value": 3, "alter": 0, "kind": "subtract"},
            {"value": 11, "alter": 2, "kind": "add"},
            {"value": 13, "alter": -2, "kind": "add"}
        ]
    }))
    .unwrap();
    let text = slash.display_text();
    assert!(text.starts_with("D7") && text.ends_with("/F#"), "{text}");
    assert!(text.contains("no3"), "{text}");
}
