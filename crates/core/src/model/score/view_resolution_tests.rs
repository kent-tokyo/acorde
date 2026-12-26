use super::*;

fn three_parts() -> Score {
    let mut score = Score::new("Views", 120, 4, 4, 0, 1);
    for name in ["Second", "Third"] {
        let mut part = score.parts[0].clone();
        part.id = name.into();
        part.name = name.into();
        score.parts.push(part);
    }
    for part in &mut score.parts {
        part.staves[0].measures[0].voices[0] = vec![
            Note::new(Pitch::new(Step::C, 4), Duration::Half),
            Note::new(Pitch::new(Step::D, 4), Duration::Half),
        ];
    }
    score
}

fn view(extra: serde_json::Value) -> ScoreView {
    let mut base = serde_json::json!({"id": "v", "name": "View", "parts": [2, 0]});
    base.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    serde_json::from_value(base).unwrap()
}

#[test]
fn a_view_keeps_only_spanners_and_groups_inside_its_parts_in_view_order() {
    let mut score = three_parts();
    let at = |part, note| NoteAddr {
        part,
        staff: 0,
        measure: 0,
        voice: 0,
        note,
    };
    for (id, part) in [("in", 2), ("out", 1)] {
        score.spanners.push(NotationSpanner {
            id: id.into(),
            kind: NotationSpannerKind::Slur,
            start: at(part, 0),
            end: at(part, 1),
            number: None,
            line_type: None,
            text: None,
            placement: None,
            ottava_size: None,
            ottava_type: None,
            end_offset: None,
            start_offset: None,
            start_type: None,
            end_type: None,
        });
    }
    score.views.push(view(serde_json::json!({
        "layout": {"hidden_staves": [{"part": 0, "staff": 0}]},
        "staff_kind_overrides": [{"staff": {"part": 2, "staff": 0}, "kind": "percussion"}],
    })));
    let resolved = score.resolve_view("v").unwrap();
    assert_eq!(
        resolved
            .parts
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["Third", score.parts[0].name.as_str()]
    );
    assert_eq!(resolved.spanners.len(), 1);
    assert_eq!(resolved.spanners[0].id, "in");
    assert_eq!(resolved.spanners[0].start.part, 0);
    assert_eq!(
        resolved.parts[0].staves[0].presentation.kind,
        StaffKind::Percussion
    );
    let projected = &resolved.views[0];
    assert_eq!(projected.parts, [0, 1]);
    assert_eq!(projected.layout.hidden_staves[0].part, 1);
    assert_eq!(projected.staff_kind_overrides[0].staff.part, 0);
}

#[test]
fn a_view_that_cannot_be_projected_is_refused_with_a_reason() {
    for (extra, reason) in [
        (serde_json::json!({"id": "other"}), "does not exist"),
        (serde_json::json!({"parts": [0, 0]}), "more than once"),
        (
            serde_json::json!({"staff_kind_overrides": [{"staff": {"part": 1, "staff": 0}, "kind": "standard"}]}),
            "outside its selected parts",
        ),
        (
            serde_json::json!({"staff_kind_overrides": [{"staff": {"part": 0, "staff": 3}, "kind": "standard"}]}),
            "outside part 0",
        ),
        (
            serde_json::json!({"staff_kind_overrides": [{"staff": {"part": 0, "staff": 0}, "kind": "tablature"}]}),
            "requires a tablature configuration",
        ),
        (
            serde_json::json!({"layout": {"hidden_staves": [{"part": 1, "staff": 0}]}}),
            "hides a part outside its selection",
        ),
    ] {
        let mut score = three_parts();
        score.views.push(view(extra));
        let error = score.resolve_view("v").expect_err(reason);
        assert!(error.to_string().contains(reason), "{reason}: {error}");
    }
}

#[test]
fn style_overrides_replace_each_default_property() {
    let resolved = view(serde_json::json!({"layout": {"typed_style_overrides": [
        {"property": "staff_space", "value": 1.5},
        {"property": "text_scale", "value": 2.0},
        {"property": "annotation_gap", "value": 3.0},
        {"property": "system_gap", "value": 4.0},
    ]}}))
    .layout
    .resolved_style();
    assert_eq!(
        (
            resolved.staff_space,
            resolved.text_scale,
            resolved.annotation_gap,
            resolved.system_gap
        ),
        (1.5, 2.0, 3.0, 4.0)
    );
}
