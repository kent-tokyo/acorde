use super::*;
use crate::model::notation::{HairpinKind, OttavaKind};

fn spanned(kind: NotationSpannerKind, size: Option<u8>, direction: Option<&str>) -> Score {
    let mut score = Score::new("Spans", 120, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Half),
        Note::new(Pitch::new(Step::D, 4), Duration::Half),
    ];
    let at = |note| NoteAddr {
        part: 0,
        staff: 0,
        measure: 0,
        voice: 0,
        note,
    };
    score.spanners.push(NotationSpanner {
        id: "s".into(),
        kind,
        start: at(0),
        end: at(1),
        number: None,
        line_type: None,
        text: None,
        placement: None,
        ottava_size: size,
        ottava_type: direction.map(str::to_string),
        end_offset: None,
        start_offset: None,
        start_type: None,
        end_type: None,
    });
    score
}

/// Each typed spanner appears in the flags that flag-only readers use, and a score whose
/// flags already agree is borrowed unchanged.
#[test]
fn typed_spanners_set_the_flags_flag_readers_use() {
    type Flags = fn(&Note, &Note) -> bool;
    let cases: [(NotationSpannerKind, Flags); 6] = [
        (NotationSpannerKind::Slur, |a, b| a.slur_start && b.slur_end),
        (NotationSpannerKind::Glissando, |a, b| {
            a.glissando_start && b.glissando_end
        }),
        (NotationSpannerKind::TrillLine, |a, b| {
            a.trill_line_start && b.trill_line_end
        }),
        (NotationSpannerKind::Pedal, |a, b| {
            a.pedal_start && b.pedal_end
        }),
        (NotationSpannerKind::HairpinCrescendo, |a, b| {
            a.hairpin_start == Some(HairpinKind::Crescendo) && b.hairpin_end
        }),
        (NotationSpannerKind::HairpinDecrescendo, |a, b| {
            a.hairpin_start == Some(HairpinKind::Decrescendo) && b.hairpin_end
        }),
    ];
    for (kind, flags) in cases {
        let score = spanned(kind.clone(), None, None);
        let flagged = score.with_legacy_spanner_flags();
        assert!(matches!(flagged, std::borrow::Cow::Owned(_)), "{kind:?}");
        let notes = &flagged.parts[0].staves[0].measures[0].voices[0];
        assert!(flags(&notes[0], &notes[1]), "{kind:?}");
        assert!(
            matches!(
                flagged.with_legacy_spanner_flags(),
                std::borrow::Cow::Borrowed(_)
            ),
            "{kind:?} is not stable"
        );
    }
    let dashes = spanned(NotationSpannerKind::Dashes, None, None);
    assert!(matches!(
        dashes.with_legacy_spanner_flags(),
        std::borrow::Cow::Borrowed(_)
    ));
}

#[test]
fn ottava_spanners_keep_size_and_direction() {
    for (size, direction, kind) in [
        (Some(8), None, OttavaKind::Va8),
        (Some(15), Some("down"), OttavaKind::Ma15),
        (None, Some("up"), OttavaKind::Vb8),
        (Some(15), Some("up"), OttavaKind::Mb15),
    ] {
        let score = spanned(NotationSpannerKind::Ottava, size, direction);
        let flagged = score.with_legacy_spanner_flags();
        let notes = &flagged.parts[0].staves[0].measures[0].voices[0];
        assert_eq!(notes[0].ottava_start, Some(kind), "{size:?} {direction:?}");
        assert!(notes[1].ottava_end);
    }
}
