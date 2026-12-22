use super::*;
use acorde_core::{
    Clef, Duration, Measure, Note, Part, PartGroup, PartGroupSymbol, Pitch, Score, ScoreTemplate,
    ScoreView, Staff, Step, ViewStaffRef,
};

fn score_with_measures(count: usize) -> Score {
    let mut score = Score::default();
    let mut part = Part::new("Piano", "Pno.");
    let mut staff = Staff::new(Clef::Treble);
    staff.measures = (0..count).map(|_| Measure::empty(4, 4)).collect();
    part.staves = vec![staff];
    score.parts = vec![part];
    score
}

#[test]
fn measured_capacity_keeps_multirests_whole_and_applies_first_limit_only_once() {
    let mut score = score_with_measures(5);
    let measurements = PrintMeasurements {
        measures: vec![
            crate::MeasuredSpacing {
                minimum_mm: 10.0,
                preferred_mm: 15.0
            };
            5
        ],
        headers_mm: vec![10.0; 5],
        system_height_mm: 400.0,
    };
    let mut config = PrintConfig {
        measures_per_system: 4,
        first_system_measures: Some(3),
        ..Default::default()
    };
    score.parts[0].staves[0].measures[0].system_break = true;
    let rows = break_measured_print_systems(&score, &config, &measurements).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r.measure_indices.clone())
            .collect::<Vec<_>>(),
        [vec![0], vec![1, 2, 3, 4]]
    );
    // The provisional whole-score height must not reject feasible individual systems.
    paginate_measured_systems(&score, &config, &rows, &[80.0, 100.0])
        .unwrap()
        .validate()
        .unwrap();
    score.parts[0].staves[0].measures[0].system_break = false;
    score.parts[0].staves[0].measures[1].multi_rest_count = Some(3);
    config.measures_per_system = 2;
    config.first_system_measures = None;
    let rows = break_measured_print_systems(&score, &config, &measurements).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r.measure_indices.clone())
            .collect::<Vec<_>>(),
        [vec![0], vec![1], vec![2, 3], vec![4]]
    );
    paginate_measured_systems(&score, &config, &rows, &[40.0; 4]).unwrap();
    let bad = [
        crate::RowLayout {
            measure_indices: vec![0, 1],
        },
        crate::RowLayout {
            measure_indices: vec![2, 3],
        },
        crate::RowLayout {
            measure_indices: vec![4],
        },
    ];
    assert!(paginate_measured_systems(&score, &config, &bad, &[40.0; 3]).is_err());
}

#[test]
fn measured_balance_moves_systems_across_pages_to_avoid_a_lone_final_system() {
    let score = score_with_measures(6);
    let rows = (0..6)
        .map(|i| crate::RowLayout {
            measure_indices: vec![i],
        })
        .collect::<Vec<_>>();
    let config = PrintConfig {
        final_page_policy: FinalPagePolicy::Balance,
        system_spacing: SystemSpacing::Packed,
        ..Default::default()
    };
    let result = paginate_measured_systems(
        &score,
        &config,
        &rows,
        &[80.0, 80.0, 80.0, 120.0, 120.0, 120.0],
    )
    .unwrap();
    assert_eq!(
        result
            .pages
            .iter()
            .map(|p| p.systems.len())
            .collect::<Vec<_>>(),
        [2, 2, 2]
    );
    assert_eq!(
        result
            .pages
            .iter()
            .flat_map(|p| &p.systems)
            .flat_map(|s| s.measure_indices.iter().copied())
            .collect::<Vec<_>>(),
        (0..6).collect::<Vec<_>>()
    );
    result.validate().unwrap();
}

#[test]
fn measured_balance_keeps_single_final_system_when_it_cannot_fit_another() {
    let score = score_with_measures(3);
    let rows = (0..3)
        .map(|i| crate::RowLayout {
            measure_indices: vec![i],
        })
        .collect::<Vec<_>>();
    let config = PrintConfig {
        final_page_policy: FinalPagePolicy::Balance,
        system_spacing: SystemSpacing::Packed,
        ..Default::default()
    };
    let result = paginate_measured_systems(&score, &config, &rows, &[90.0, 90.0, 180.0]).unwrap();
    assert_eq!(
        result
            .pages
            .iter()
            .map(|p| p.systems.len())
            .collect::<Vec<_>>(),
        [2, 1]
    );
    result.validate().unwrap();
}

#[test]
fn measured_balance_uses_real_heights_and_repeat_groups_cannot_overflow() {
    let mut score = score_with_measures(3);
    let rows = (0..3)
        .map(|i| crate::RowLayout {
            measure_indices: vec![i],
        })
        .collect::<Vec<_>>();
    let config = PrintConfig {
        final_page_policy: FinalPagePolicy::Balance,
        ..Default::default()
    };
    let result = paginate_measured_systems(&score, &config, &rows, &[150.0, 110.0, 10.0]).unwrap();
    assert_eq!(
        result
            .pages
            .iter()
            .map(|p| p.systems.len())
            .collect::<Vec<_>>(),
        [1, 2]
    );
    assert_eq!(result.pages[1].systems[0].height_mm, 110.0);
    result.validate().unwrap();
    score.parts[0].staves[0].measures[0].barline_left = acorde_core::Barline::RepeatStart;
    score.parts[0].staves[0].measures[2].barline_right = acorde_core::Barline::RepeatEnd;
    let config = PrintConfig {
        notation_break_policy: NotationBreakPolicy::KeepRepeatsTogether,
        ..Default::default()
    };
    assert!(matches!(
        paginate_measured_systems(&score, &config, &rows, &[150.0, 110.0, 10.0]),
        Err(MeasuredPrintError::Layout(
            PrintLayoutError::RepeatRangeExceedsPageCapacity
        ))
    ));
}

#[test]
fn measured_print_breaks_keep_minimum_widths_and_explicit_boundaries() {
    let mut score = score_with_measures(5);
    score.parts[0].staves[0].measures[1].system_break = true;
    let config = PrintConfig {
        measures_per_system: 8,
        keep_together: vec![KeepTogetherRange {
            first_measure: 3,
            last_measure: 4,
        }],
        ..PrintConfig::default()
    };
    let measurements = PrintMeasurements {
        measures: vec![
            crate::MeasuredSpacing {
                minimum_mm: 70.0,
                preferred_mm: 75.0
            };
            5
        ],
        headers_mm: vec![10.0; 5],
        system_height_mm: 40.0,
    };
    let result = compute_measured_print_layout(&score, &config, &measurements).unwrap();
    let rows = result
        .pages
        .iter()
        .flat_map(|p| &p.systems)
        .map(|s| s.measure_indices.clone())
        .collect::<Vec<_>>();
    assert_eq!(rows, [vec![0, 1], vec![2], vec![3, 4]]);
    result.validate().unwrap();
    let too_wide = PrintMeasurements {
        measures: vec![
            crate::MeasuredSpacing {
                minimum_mm: 200.0,
                preferred_mm: 200.0,
            };
            5
        ],
        ..measurements
    };
    assert!(matches!(
        compute_measured_print_layout(&score, &config, &too_wide),
        Err(MeasuredPrintError::Spacing(
            crate::SpacingError::InfeasibleBreaks
        ))
    ));
}

#[test]
fn measured_breaks_relax_squeezed_lines_when_the_page_has_room() {
    // Twelve measures whose minimums fit six to a line but whose preferred widths
    // fit three: two squeezed systems would leave the page almost empty.
    let score = score_with_measures(12);
    let config = PrintConfig {
        measures_per_system: 8,
        ..PrintConfig::default()
    };
    let measurements = PrintMeasurements {
        measures: vec![
            crate::MeasuredSpacing {
                minimum_mm: 25.0,
                preferred_mm: 55.0,
            };
            12
        ],
        headers_mm: vec![10.0; 12],
        system_height_mm: 20.0,
    };
    let fewest = break_measured_print_systems(&score, &config, &measurements).unwrap();
    assert_eq!(fewest.len(), 2, "{fewest:?}");
    let rows = break_measured_print_systems_relaxed(&score, &config, &measurements).unwrap();
    assert!(rows.len() > 2, "{rows:?}");
    assert!(
        rows.iter().all(|row| row.measure_indices.len() <= 4),
        "{rows:?}"
    );
    // A page-filling score keeps its fewest systems: relaxing must not add a page.
    let tall = PrintMeasurements {
        system_height_mm: 120.0,
        ..measurements
    };
    let rows = break_measured_print_systems_relaxed(&score, &config, &tall).unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
}

#[test]
fn measured_pagination_uses_each_system_height_without_shrinking() {
    let score = score_with_measures(3);
    let rows = (0..3)
        .map(|i| crate::RowLayout {
            measure_indices: vec![i],
        })
        .collect::<Vec<_>>();
    // Fill pages to capacity; balancing is covered separately.
    let config = PrintConfig {
        final_page_policy: FinalPagePolicy::AllowSingleSystem,
        ..PrintConfig::default()
    };
    let result = paginate_measured_systems(&score, &config, &rows, &[100.0, 150.0, 80.0]).unwrap();
    assert_eq!(result.pages.len(), 2);
    assert_eq!(result.pages[0].systems.len(), 2);
    assert_eq!(result.pages[0].systems[1].top_mm, 116.0);
    assert_eq!(result.pages[0].systems[1].height_mm, 150.0);
    assert_eq!(result.pages[1].systems[0].top_mm, 16.0);
    result.validate().unwrap();
    assert!(paginate_measured_systems(&score, &config, &rows, &[100.0, f32::NAN, 80.0]).is_err());
    assert!(paginate_measured_systems(&score, &config, &rows, &[100.0, 270.0, 80.0]).is_err());
    assert!(paginate_measured_systems(&score, &config, &rows, &[100.0]).is_err());
}

#[test]
fn fractional_measured_heights_never_overlap_after_rounding() {
    let score = score_with_measures(20);
    let rows = (0..20)
        .map(|i| crate::RowLayout {
            measure_indices: vec![i],
        })
        .collect::<Vec<_>>();
    for height in [24.301, 35.101, 39.123, 45.871] {
        let result =
            paginate_measured_systems(&score, &PrintConfig::default(), &rows, &[height; 20])
                .unwrap();
        result.validate().unwrap();
    }
}

#[test]
fn measured_pagination_rejects_missing_measures_and_erased_authored_breaks() {
    let mut score = score_with_measures(3);
    score.parts[0].staves[0].measures[0].page_break = true;
    let config = PrintConfig::default();
    let rows = [crate::RowLayout {
        measure_indices: vec![0, 1, 2],
    }];
    assert!(matches!(
        paginate_measured_systems(&score, &config, &rows, &[80.0]),
        Err(MeasuredPrintError::SystemMeasurements)
    ));
    let rows = [crate::RowLayout {
        measure_indices: vec![1, 2],
    }];
    assert!(paginate_measured_systems(&score, &config, &rows, &[80.0]).is_err());
}

#[test]
fn opening_credits_reserve_first_page_space_without_overflowing_systems() {
    let mut score = score_with_measures(8);
    score.metadata.title = "Suite".into();
    score.metadata.movement_title = "Prelude".into();
    score.metadata.composer = "Composer".into();
    let layout = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 1,
            system_height_mm: 50.0,
            system_height_policy: SystemHeightPolicy::Fixed,
            ..PrintConfig::default()
        },
    )
    .unwrap();
    assert_eq!(layout.pages.len(), 2);
    assert_eq!(layout.pages[0].systems.len(), 4);
    assert_eq!(layout.pages[0].systems[0].top_mm, 32.0);
    assert_eq!(layout.pages[1].systems[0].top_mm, 16.0);
    for page in &layout.pages {
        assert!(page.systems.last().unwrap().top_mm + 50.0 <= 281.0);
    }
}

#[test]
fn density_breaks_use_more_space_for_sparse_bars_and_isolate_busy_bars() {
    let mut score = score_with_measures(16);
    score.parts[0].staves[0].measures[8].voices[0] = (0..16)
        .map(|_| Note::new(Pitch::new(Step::C, 4), Duration::Sixteenth))
        .collect();
    let config = PrintConfig {
        measures_per_system: 7,
        system_break_strategy: PrintSystemBreakStrategy::NotationDensity,
        ..PrintConfig::default()
    };
    let layout = compute_print_layout(&score, &config).unwrap();
    let rows = layout
        .pages
        .iter()
        .flat_map(|page| page.systems.iter())
        .map(|system| system.measure_indices.clone())
        .collect::<Vec<_>>();
    assert_eq!(rows[0], vec![0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(
        rows.iter().flatten().copied().collect::<Vec<_>>(),
        (0..16).collect::<Vec<_>>()
    );
    assert!(rows.iter().find(|row| row.contains(&8)).unwrap().len() < 7);
}

#[test]
fn density_breaks_preserve_authored_system_breaks_and_first_system_capacity() {
    let mut score = score_with_measures(8);
    score.parts[0].staves[0].measures[3].system_break = true;
    let layout = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 7,
            first_system_measures: Some(2),
            system_break_strategy: PrintSystemBreakStrategy::NotationDensity,
            ..PrintConfig::default()
        },
    )
    .unwrap();
    let rows = layout
        .pages
        .iter()
        .flat_map(|page| page.systems.iter())
        .map(|system| system.measure_indices.clone())
        .collect::<Vec<_>>();
    assert_eq!(rows[0], vec![0, 1]);
    assert_eq!(rows[1], vec![2, 3]);
    assert_eq!(
        rows.iter().flatten().copied().collect::<Vec<_>>(),
        (0..8).collect::<Vec<_>>()
    );
}

#[test]
fn legacy_print_config_json_defaults_to_fixed_breaks() {
    let mut value = serde_json::to_value(PrintConfig::default()).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .remove("system_break_strategy");
    let restored: PrintConfig = serde_json::from_value(value).unwrap();
    assert_eq!(
        restored.system_break_strategy,
        PrintSystemBreakStrategy::FixedMeasureCount
    );
}

#[test]
fn publication_metadata_accepts_legacy_partial_json() {
    let publication: PagePublication =
        serde_json::from_str(r#"{"is_title_page":true,"title":"Legacy score"}"#)
            .expect("legacy publication metadata should deserialize");

    assert!(publication.is_title_page);
    assert_eq!(publication.title, "Legacy score");
    assert!(publication.movement_title.is_empty());
    assert!(publication.part_labels.is_empty());
    assert!(publication.part_groups.is_empty());
    assert!(publication.text_blocks.is_empty());
}

#[test]
fn layout_validation_rejects_unsupported_contract_version() {
    let score = score_with_measures(1);
    let mut result =
        compute_print_layout(&score, &PrintConfig::default()).expect("valid print config");
    result.contract_version = PRINT_LAYOUT_CONTRACT_VERSION - 1;

    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::UnsupportedContractVersion {
            found: PRINT_LAYOUT_CONTRACT_VERSION - 1,
        })
    );
}

#[test]
fn paginates_rows_and_preserves_measure_indices() {
    let score = score_with_measures(5);
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            systems_per_page: Some(2),
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");
    assert_eq!(result.pages.len(), 2);
    assert_eq!(
        result.pages[0]
            .systems
            .iter()
            .map(|s| s.measure_indices.clone())
            .collect::<Vec<_>>(),
        vec![vec![0, 1], vec![2, 3]]
    );
    assert_eq!(result.pages[1].systems[0].measure_indices, vec![4]);
    assert_eq!(result.pages[1].systems[0].page_index, 1);
    assert_eq!(result.pages[1].systems[0].address.index_on_page, 0);
    assert_eq!(
        result.pages[1].systems[0].break_reason,
        BreakReason::EndOfScore
    );
    assert_eq!(result.pages[0].break_reason, BreakReason::PageCapacity);
}

#[test]
fn forced_page_break_starts_next_system_on_next_page() {
    let mut score = score_with_measures(3);
    score.parts[0].staves[0].measures[0].page_break = true;
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 3,
            systems_per_page: Some(8),
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");
    assert_eq!(result.pages.len(), 2);
    assert_eq!(result.pages[0].systems[0].measure_indices, vec![0]);
    assert_eq!(result.pages[1].systems[0].measure_indices, vec![1, 2]);
    assert_eq!(result.pages[0].break_reason, BreakReason::ExplicitPageBreak);
    assert_eq!(
        result.pages[0].systems[0].break_reason,
        BreakReason::ExplicitPageBreak
    );
}

#[test]
fn keep_together_range_is_not_split_across_systems() {
    let score = score_with_measures(5);
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 3,
            systems_per_page: Some(8),
            keep_together: vec![KeepTogetherRange {
                first_measure: 1,
                last_measure: 2,
            }],
            ..PrintConfig::default()
        },
    )
    .expect("valid keep-together range");
    assert_eq!(result.pages[0].systems[0].measure_indices, vec![0]);
    assert_eq!(result.pages[0].systems[1].measure_indices, vec![1, 2]);
    assert_eq!(result.pages[0].systems[2].measure_indices, vec![3, 4]);
}

#[test]
fn first_system_measure_capacity_is_preserved_in_print_layout() {
    let score = score_with_measures(5);
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 3,
            first_system_measures: Some(1),
            systems_per_page: Some(8),
            ..PrintConfig::default()
        },
    )
    .expect("valid first-system capacity");
    assert_eq!(result.pages[0].systems[0].measure_indices, vec![0]);
    assert_eq!(result.pages[0].systems[1].measure_indices, vec![1, 2, 3]);
    assert_eq!(result.pages[0].systems[2].measure_indices, vec![4]);
}

#[test]
fn pickup_policy_isolates_a_partial_first_measure() {
    let mut score = score_with_measures(4);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![acorde_core::Note::rest(acorde_core::Duration::Quarter)];
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 3,
            pickup_policy: PickupPolicy::DetectFirstMeasure,
            systems_per_page: Some(8),
            ..PrintConfig::default()
        },
    )
    .expect("valid pickup policy");
    assert_eq!(result.pages[0].systems[0].measure_indices, vec![0]);
    assert_eq!(result.pages[0].systems[1].measure_indices, vec![1, 2, 3]);
}

#[test]
fn pickup_policy_auto_keeps_a_partial_first_measure_with_following_music() {
    let mut score = score_with_measures(4);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![acorde_core::Note::rest(acorde_core::Duration::Quarter)];
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 3,
            systems_per_page: Some(8),
            ..PrintConfig::default()
        },
    )
    .expect("valid automatic pickup policy");
    assert_eq!(result.pages[0].systems[0].measure_indices, vec![0, 1, 2]);
    assert_eq!(result.pages[0].systems[1].measure_indices, vec![3]);
}

#[test]
fn page_validation_rejects_content_origin_past_paper_edge() {
    let score = score_with_measures(1);
    let mut result = compute_print_layout(&score, &PrintConfig::default()).unwrap();
    result.pages[0].content_left_mm = result.pages[0].width_mm;
    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidPageGeometry { page_index: 0 })
    );
}

#[test]
fn system_exposes_physical_span_for_multi_rest_slot() {
    let mut score = score_with_measures(6);
    score.parts[0].staves[0].measures[1].multi_rest_count = Some(3);
    let result = compute_print_layout(&score, &PrintConfig::default())
        .expect("valid multi-rest print layout");
    assert_eq!(
        result.pages[0].systems[0].measure_spans[1],
        MeasureSpan {
            first_measure: 1,
            last_measure: 3,
        }
    );
}

#[test]
fn multirest_width_drives_system_breaking_without_splitting() {
    let mut score = score_with_measures(5);
    score.parts[0].staves[0].measures[1].multi_rest_count = Some(3);
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            pickup_policy: PickupPolicy::Preserve,
            systems_per_page: Some(8),
            ..PrintConfig::default()
        },
    )
    .expect("valid multi-rest pagination");
    assert_eq!(
        result.pages[0]
            .systems
            .iter()
            .map(|system| system.measure_indices.clone())
            .collect::<Vec<_>>(),
        vec![vec![0], vec![1], vec![2, 3], vec![4]]
    );
    assert_eq!(
        result.pages[0].systems[1].measure_spans[0],
        MeasureSpan {
            first_measure: 1,
            last_measure: 3,
        }
    );
}

#[test]
fn system_exposes_cross_system_span_segments() {
    let mut score = score_with_measures(4);
    let mut start = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    start.slur_start = true;
    let mut end = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    end.slur_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![start];
    score.parts[0].staves[0].measures[3].voices[0] = vec![end];
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            pickup_policy: PickupPolicy::Preserve,
            systems_per_page: Some(8),
            ..PrintConfig::default()
        },
    )
    .expect("valid cross-system span layout");
    assert_eq!(
        result.pages[0].systems[0].span_segments,
        vec![SpanSegment {
            span_index: 0,
            starts_here: true,
            ends_here: false,
        }]
    );
    assert_eq!(
        result.pages[0].systems[1].span_segments,
        vec![SpanSegment {
            span_index: 0,
            starts_here: false,
            ends_here: true,
        }]
    );
}

#[test]
fn system_exposes_repeat_volta_navigation_and_rehearsal_marks() {
    let mut score = score_with_measures(4);
    let measures = &mut score.parts[0].staves[0].measures;
    measures[0].barline_right = Barline::RepeatEnd;
    measures[1].barline_left = Barline::RepeatStart;
    measures[2].volta = Some(acorde_core::VoltaBracket {
        number: 1,
        kind: "begin".to_string(),
        numbers: Vec::new(),
    });
    measures[2].navigation = Some("ToCoda".to_string());
    measures[2].rehearsal = Some("B".to_string());
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            systems_per_page: Some(8),
            ..PrintConfig::default()
        },
    )
    .expect("valid measure mark layout");
    assert_eq!(
        result.pages[0].systems[0].measure_marks,
        vec![
            MeasureMark {
                measure_index: 0,
                repeat_start: false,
                repeat_end: true,
                volta_number: None,
                volta_kind: None,
                navigation: None,
                rehearsal: None,
                text_annotations: vec![],
            },
            MeasureMark {
                measure_index: 1,
                repeat_start: true,
                repeat_end: false,
                volta_number: None,
                volta_kind: None,
                navigation: None,
                rehearsal: None,
                text_annotations: vec![],
            },
        ]
    );
    assert_eq!(
        result.pages[0].systems[1].measure_marks,
        vec![MeasureMark {
            measure_index: 2,
            repeat_start: false,
            repeat_end: false,
            volta_number: Some(1),
            volta_kind: Some("begin".to_string()),
            navigation: Some("ToCoda".to_string()),
            rehearsal: Some("B".to_string()),
            text_annotations: vec![
                acorde_core::StyledText::new(
                    acorde_core::TextStyle::RehearsalMark,
                    "B".to_string(),
                ),
                acorde_core::StyledText::new(acorde_core::TextStyle::Generic, "ToCoda".to_string(),),
            ],
        }]
    );
}

#[test]
fn system_exposes_explicit_measure_text_without_legacy_fields() {
    let mut score = score_with_measures(1);
    score.parts[0].staves[0].measures[0].texts.push({
        let mut value =
            acorde_core::StyledText::new(acorde_core::TextStyle::Expression, "dolce".to_string());
        value.placement = Some("above".to_string());
        value.offset_x = Some(2.0);
        value.offset_y = Some(-1.0);
        value
    });
    let result = compute_print_layout(&score, &PrintConfig::default())
        .expect("valid explicit measure text layout");
    let annotations = &result.pages[0].systems[0].measure_marks[0].text_annotations;
    assert_eq!(annotations.len(), 1);
    assert_eq!(annotations[0].style, acorde_core::TextStyle::Expression);
    assert_eq!(annotations[0].text, "dolce");
    assert_eq!(annotations[0].placement.as_deref(), Some("above"));
    assert_eq!(annotations[0].offset_x, Some(2.0));
    assert_eq!(annotations[0].offset_y, Some(-1.0));
}

#[test]
fn page_aggregates_cross_system_span_ownership() {
    let mut score = score_with_measures(4);
    let mut start = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    start.slur_start = true;
    let mut end = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    end.slur_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![start];
    score.parts[0].staves[0].measures[3].voices[0] = vec![end];
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            pickup_policy: PickupPolicy::Preserve,
            systems_per_page: Some(1),
            ..PrintConfig::default()
        },
    )
    .expect("valid page span layout");
    assert_eq!(
        result.pages[0].span_segments,
        vec![PageSpanSegment {
            span_index: 0,
            starts_here: true,
            ends_here: false,
        }]
    );
    assert_eq!(
        result.pages[1].span_segments,
        vec![PageSpanSegment {
            span_index: 0,
            starts_here: false,
            ends_here: true,
        }]
    );
}

#[test]
fn page_artifact_measure_span_borrows_system_spans() {
    let mut score = score_with_measures(4);
    let mut start = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    start.slur_start = true;
    let mut end = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    end.slur_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![start];
    score.parts[0].staves[0].measures[3].voices[0] = vec![end];
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            pickup_policy: PickupPolicy::Preserve,
            systems_per_page: Some(1),
            ..PrintConfig::default()
        },
    )
    .expect("valid page artifact");
    let first = result
        .page(PageAddress { page_index: 0 })
        .expect("first page");
    assert_eq!(
        first.measure_span(),
        Some(MeasureSpan {
            first_measure: 0,
            last_measure: 1,
        })
    );
    assert!(first.has_span_continuation());
    assert!(result.page(PageAddress { page_index: 99 }).is_none());
    assert!(result.validate().is_ok());
}

#[test]
fn export_page_artifacts_reports_host_glyph_resource_requirement() {
    let result = compute_print_layout(
        &score_with_measures(1),
        &PrintConfig {
            glyph_resources: GlyphResourcePolicy::HostProvided("licensed-font-v1".into()),
            ..PrintConfig::default()
        },
    )
    .expect("valid host resource policy");

    let artifacts = result
        .export_page_artifacts()
        .expect("host resource requirement is a diagnostic");
    assert_eq!(
        artifacts[0].diagnostics,
        vec![PageArtifactDiagnostic::GlyphResourceRequired]
    );
    assert_eq!(
        artifacts[0].layout.glyph_resources,
        GlyphResourcePolicy::HostProvided("licensed-font-v1".into())
    );
}

#[test]
fn page_artifact_diagnostics_report_glyph_overflow_sides() {
    let result = compute_print_layout(&score_with_measures(1), &PrintConfig::default())
        .expect("valid print layout");
    let page = &result.pages[0];
    assert_eq!(
        page.artifact_diagnostics(Some(GlyphExtents {
            left_mm: -1.0,
            top_mm: -2.0,
            right_mm: page.content_width_mm + 3.0,
            bottom_mm: page.content_height_mm + 4.0,
        })),
        vec![PageArtifactDiagnostic::GlyphOverflow {
            left: true,
            top: true,
            right: true,
            bottom: true,
        }]
    );
    assert!(page.artifact_diagnostics(None).is_empty());
}

#[test]
fn export_page_artifacts_preserves_order_dimensions_and_continuation_diagnostics() {
    let mut score = score_with_measures(4);
    let mut start = Note::new(Pitch::new(Step::C, 4), Duration::Quarter);
    start.slur_start = true;
    let mut end = Note::new(Pitch::new(Step::D, 4), Duration::Quarter);
    end.slur_end = true;
    score.parts[0].staves[0].measures[0].voices[0] = vec![start];
    score.parts[0].staves[0].measures[3].voices[0] = vec![end];
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            pickup_policy: PickupPolicy::Preserve,
            systems_per_page: Some(1),
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");

    let artifacts = result
        .export_page_artifacts()
        .expect("valid page artifacts");
    assert_eq!(artifacts.len(), 2);
    assert_eq!(artifacts[0].address, PageAddress { page_index: 0 });
    assert_eq!(artifacts[1].page_index, 1);
    assert_eq!(artifacts[0].width_mm, result.pages[0].width_mm);
    assert_eq!(artifacts[0].height_mm, result.pages[0].height_mm);
    assert_eq!(
        artifacts[0].measure_span,
        Some(MeasureSpan {
            first_measure: 0,
            last_measure: 1,
        })
    );
    assert_eq!(
        artifacts[0].diagnostics,
        vec![PageArtifactDiagnostic::SpanContinuation {
            span_index: 0,
            starts_here: true,
            ends_here: false,
        }]
    );
    assert_eq!(
        artifacts[1].diagnostics,
        vec![PageArtifactDiagnostic::SpanContinuation {
            span_index: 0,
            starts_here: false,
            ends_here: true,
        }]
    );
}

#[test]
fn export_page_artifacts_rejects_invalid_serialized_layout() {
    let score = score_with_measures(1);
    let mut result =
        compute_print_layout(&score, &PrintConfig::default()).expect("valid print config");
    result.pages[0].width_mm = f32::NAN;

    assert!(matches!(
        result.export_page_artifacts(),
        Err(PrintLayoutError::InvalidPageGeometry { page_index: 0 })
    ));
}

#[test]
fn page_lookup_rejects_mismatched_serialized_address() {
    let score = score_with_measures(1);
    let mut result =
        compute_print_layout(&score, &PrintConfig::default()).expect("valid print config");
    result.pages[0].address = PageAddress { page_index: 7 };

    assert!(result.page(PageAddress { page_index: 0 }).is_none());
    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidPageAddress { page_index: 0 })
    );
}

#[test]
fn layout_validation_rejects_mismatched_system_address() {
    let score = score_with_measures(2);
    let mut result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 1,
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");
    result.pages[0].systems[0].address.index_on_page = 4;

    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidSystemAddress {
            page_index: 0,
            index_on_page: 0,
            system_index: 0,
        })
    );
}

#[test]
fn layout_validation_rejects_non_monotonic_page_number() {
    let score = score_with_measures(2);
    let mut result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 1,
            page_numbering: PageNumbering::OneBased,
            systems_per_page: Some(1),
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");
    result.pages[1].page_number = Some(1);

    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidPageNumber { page_index: 1 })
    );
}

#[test]
fn layout_validation_rejects_inconsistent_title_page_metadata() {
    let score = score_with_measures(1);
    let mut result =
        compute_print_layout(&score, &PrintConfig::default()).expect("valid print config");
    result.pages[0].publication.is_title_page = true;

    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidTitlePage { page_index: 0 })
    );
}

#[test]
fn layout_validation_rejects_non_finite_page_geometry() {
    let score = score_with_measures(1);
    let mut result =
        compute_print_layout(&score, &PrintConfig::default()).expect("valid print config");
    result.pages[0].width_mm = f32::NAN;

    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidPageGeometry { page_index: 0 })
    );
}

#[test]
fn layout_validation_rejects_non_positive_system_geometry() {
    let score = score_with_measures(1);
    let mut result =
        compute_print_layout(&score, &PrintConfig::default()).expect("valid print config");
    result.pages[0].systems[0].height_mm = 0.0;

    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidSystemGeometry {
            page_index: 0,
            index_on_page: 0,
        })
    );
}

#[test]
fn layout_validation_rejects_systems_past_the_page_or_on_top_of_each_other() {
    let score = score_with_measures(2);
    let config = PrintConfig {
        measures_per_system: 1,
        ..PrintConfig::default()
    };
    let mut result = compute_print_layout(&score, &config).expect("two valid systems");
    result.pages[0].systems[1].top_mm = 290.0;
    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidSystemGeometry {
            page_index: 0,
            index_on_page: 1,
        })
    );

    result.pages[0].systems[1].top_mm = result.pages[0].systems[0].top_mm + 1.0;
    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidSystemGeometry {
            page_index: 0,
            index_on_page: 1,
        })
    );
}

#[test]
fn layout_validation_rejects_content_larger_than_page() {
    let score = score_with_measures(1);
    let mut result =
        compute_print_layout(&score, &PrintConfig::default()).expect("valid print config");
    result.pages[0].content_width_mm = result.pages[0].width_mm + 1.0;

    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidPageGeometry { page_index: 0 })
    );
}

#[test]
fn layout_validation_rejects_invalid_persisted_publication_metadata() {
    let score = score_with_measures(1);
    let mut result =
        compute_print_layout(&score, &PrintConfig::default()).expect("valid print config");
    result.pages[0]
        .publication
        .image_resources
        .push(PublicationImageResource {
            resource_key: "../unsafe".into(),
            alt_text: "Unsafe resource".into(),
            placement: PublicationImagePlacement::EveryPage,
            x_mm: 0.0,
            y_mm: 0.0,
            width_mm: 1.0,
            height_mm: 1.0,
        });

    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidPublicationMetadata { page_index: 0 })
    );

    result.pages[0].publication.image_resources.clear();
    result.pages[0].publication.frames.push(PublicationFrame {
        placement: PublicationFramePlacement::EveryPage,
        x_mm: 0.0,
        y_mm: 0.0,
        width_mm: 1.0,
        height_mm: 1.0,
        stroke_width_mm: f32::NAN,
    });
    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidPublicationMetadata { page_index: 0 })
    );

    result.pages[0].publication.frames.clear();
    result.pages[0]
        .publication
        .sections
        .push(PublicationSection {
            first_measure: 0,
            title: " ".into(),
            start_on_new_page: false,
        });
    assert_eq!(
        result.validate(),
        Err(PrintLayoutError::InvalidPublicationMetadata { page_index: 0 })
    );
}

#[test]
fn notation_policy_keeps_volta_range_in_one_system() {
    let mut score = score_with_measures(4);
    score.parts[0].staves[0].measures[1].volta = Some(acorde_core::VoltaBracket {
        number: 1,
        kind: "begin".to_string(),
        numbers: Vec::new(),
    });
    score.parts[0].staves[0].measures[2].volta = Some(acorde_core::VoltaBracket {
        number: 1,
        kind: "end".to_string(),
        numbers: Vec::new(),
    });
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            systems_per_page: Some(8),
            notation_break_policy: NotationBreakPolicy::KeepVoltaTogether,
            ..PrintConfig::default()
        },
    )
    .expect("valid volta-preserving layout");
    assert_eq!(result.pages[0].systems[0].measure_indices, vec![0]);
    assert_eq!(result.pages[0].systems[1].measure_indices, vec![1, 2]);
    assert_eq!(result.pages[0].systems[2].measure_indices, vec![3]);
}

#[test]
fn notation_policy_keeps_repeat_section_on_one_page() {
    let mut score = score_with_measures(5);
    score.parts[0].staves[0].measures[2].barline_left = Barline::RepeatStart;
    score.parts[0].staves[0].measures[4].barline_right = Barline::RepeatEnd;
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            systems_per_page: Some(2),
            notation_break_policy: NotationBreakPolicy::KeepRepeatsTogether,
            ..PrintConfig::default()
        },
    )
    .expect("valid repeat-preserving layout");
    assert_eq!(result.pages[0].systems.len(), 1);
    assert_eq!(result.pages[1].systems.len(), 2);
    assert_eq!(
        result.pages[1]
            .systems
            .iter()
            .flat_map(|system| system.measure_indices.iter().copied())
            .collect::<Vec<_>>(),
        vec![2, 3, 4]
    );
}

#[test]
fn balance_policy_avoids_single_system_final_page() {
    let score = score_with_measures(5);
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 1,
            systems_per_page: Some(4),
            final_page_policy: FinalPagePolicy::Balance,
            ..PrintConfig::default()
        },
    )
    .expect("valid balanced print config");
    assert_eq!(result.pages.len(), 2);
    assert_eq!(result.pages[0].systems.len(), 3);
    assert_eq!(result.pages[1].systems.len(), 2);
}

#[test]
fn balance_policy_preserves_explicit_page_breaks() {
    let mut score = score_with_measures(5);
    score.parts[0].staves[0].measures[1].page_break = true;
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 1,
            systems_per_page: Some(4),
            final_page_policy: FinalPagePolicy::Balance,
            ..PrintConfig::default()
        },
    )
    .expect("valid explicit-break print config");
    assert_eq!(result.pages[0].systems.len(), 2);
    assert_eq!(result.pages[1].systems.len(), 3);
}

#[test]
fn balance_policy_balances_after_an_explicit_page_break() {
    let mut score = score_with_measures(9);
    score.parts[0].staves[0].measures[1].page_break = true;
    let config = PrintConfig {
        measures_per_system: 1,
        systems_per_page: Some(3),
        final_page_policy: FinalPagePolicy::Balance,
        system_spacing: SystemSpacing::Packed,
        ..PrintConfig::default()
    };
    let rows = (0..9)
        .map(|i| crate::RowLayout {
            measure_indices: vec![i],
        })
        .collect::<Vec<_>>();
    for result in [
        compute_print_layout(&score, &config).unwrap(),
        paginate_measured_systems(&score, &config, &rows, &[70.0; 9]).unwrap(),
    ] {
        assert_eq!(
            result
                .pages
                .iter()
                .map(|p| p.systems.len())
                .collect::<Vec<_>>(),
            [2, 3, 2, 2]
        );
        assert_eq!(result.pages[0].break_reason, BreakReason::ExplicitPageBreak);
        result.validate().unwrap();
    }
}

#[test]
fn keep_together_rejects_ranges_larger_than_system_capacity() {
    let score = score_with_measures(4);
    let error = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            keep_together: vec![KeepTogetherRange {
                first_measure: 0,
                last_measure: 2,
            }],
            ..PrintConfig::default()
        },
    )
    .expect_err("range must fit in one system");
    assert_eq!(error, PrintLayoutError::KeepTogetherExceedsSystemCapacity);
}

#[test]
fn keep_together_rejects_explicit_break_inside_range() {
    let mut score = score_with_measures(4);
    score.parts[0].staves[0].measures[1].system_break = true;
    let error = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 3,
            keep_together: vec![KeepTogetherRange {
                first_measure: 0,
                last_measure: 2,
            }],
            ..PrintConfig::default()
        },
    )
    .expect_err("explicit break must win");
    assert_eq!(
        error,
        PrintLayoutError::KeepTogetherConflictsWithExplicitBreak
    );
}

#[test]
fn rejects_margins_that_leave_no_page_area() {
    let score = score_with_measures(1);
    let error = compute_print_layout(
        &score,
        &PrintConfig {
            margin_left_mm: 200.0,
            ..PrintConfig::default()
        },
    )
    .expect_err("invalid page area");
    assert_eq!(error, PrintLayoutError::NoUsablePageArea);
}

#[test]
fn rejects_system_height_or_requested_capacity_that_clips_the_page() {
    let score = score_with_measures(2);
    for config in [
        PrintConfig {
            system_height_mm: 266.0,
            ..PrintConfig::default()
        },
        PrintConfig {
            system_height_mm: 140.0,
            systems_per_page: Some(2),
            ..PrintConfig::default()
        },
    ] {
        assert_eq!(
            compute_print_layout(&score, &config),
            Err(PrintLayoutError::InvalidSystemHeight)
        );
    }
}

fn packed() -> PrintConfig {
    PrintConfig {
        system_spacing: SystemSpacing::Packed,
        ..PrintConfig::default()
    }
}

#[test]
fn multi_staff_systems_reserve_clearance_before_paginating() {
    let mut score = score_with_measures(10);
    let mut lower = Staff::new(Clef::Bass);
    lower.measures = vec![Measure::empty(4, 4); 10];
    score.parts[0].staves.push(lower);
    let config = PrintConfig {
        measures_per_system: 1,
        ..packed()
    };
    let layout = compute_print_layout(&score, &config).expect("piano print layout");
    assert_eq!(layout.pages[0].systems[0].height_mm, 50.0);
    assert_eq!(layout.pages[0].systems.len(), 5);
    assert_eq!(layout.pages[1].systems.len(), 5);
    assert_eq!(layout.pages[0].systems[1].top_mm, 66.0);

    let fixed = compute_print_layout(
        &score,
        &PrintConfig {
            system_height_policy: SystemHeightPolicy::Fixed,
            ..config.clone()
        },
    )
    .expect("caller-measured fixed-height layout");
    assert_eq!(fixed.pages[0].systems[0].height_mm, 24.0);
    assert_eq!(fixed.pages.len(), 1);

    assert_eq!(
        compute_print_layout(
            &score,
            &PrintConfig {
                systems_per_page: Some(7),
                ..config
            }
        ),
        Err(PrintLayoutError::InvalidSystemHeight)
    );
}

#[test]
fn grand_staff_with_below_direction_reserves_text_lane() {
    let mut score = score_with_measures(1);
    let mut lower = Staff::new(Clef::Bass);
    lower.measures = vec![Measure::empty(4, 4)];
    score.parts[0].staves.push(lower);
    score.parts[0].staves[0].measures[0].texts.push({
        let mut value = acorde_core::StyledText::new(
            acorde_core::TextStyle::Expression,
            "poco cresc.".to_owned(),
        );
        value.placement = Some("below".to_owned());
        value
    });
    let layout = compute_print_layout(&score, &packed()).unwrap();
    assert_eq!(layout.pages[0].systems[0].height_mm, 60.0);
}

#[test]
fn extracted_single_staff_uses_its_own_system_clearance() {
    let mut score = score_with_measures(2);
    let mut second = Part::new("Violin", "Vln.");
    let mut staff = Staff::new(Clef::Treble);
    staff.measures = vec![Measure::empty(4, 4); 2];
    second.staves.push(staff);
    score.parts.push(second);
    let full = compute_print_layout(&score, &packed()).unwrap();
    assert_eq!(full.pages[0].systems[0].height_mm, 50.0);
    let part = compute_print_layout(
        &score,
        &PrintConfig {
            part_layout: PartLayoutPolicy::ExtractedPart { part_index: 1 },
            ..packed()
        },
    )
    .unwrap();
    assert_eq!(part.pages[0].systems[0].height_mm, 24.0);
}

#[test]
fn safe_area_reduces_content_and_bleed_is_exposed() {
    let score = score_with_measures(1);
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            bleed_top_mm: 3.0,
            bleed_right_mm: 3.0,
            bleed_bottom_mm: 3.0,
            bleed_left_mm: 3.0,
            safe_top_mm: 5.0,
            safe_right_mm: 6.0,
            safe_bottom_mm: 7.0,
            safe_left_mm: 8.0,
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");
    let page = &result.pages[0];
    assert_eq!(result.contract_version, PRINT_LAYOUT_CONTRACT_VERSION);
    assert_eq!(page.bleed_left_mm, 3.0);
    assert_eq!(page.content_width_mm, 210.0 - 14.0 - 14.0 - 8.0 - 6.0);
    assert_eq!(page.content_height_mm, 297.0 - 16.0 - 16.0 - 5.0 - 7.0);
    assert_eq!(page.systems[0].top_mm, 21.0);
}

#[test]
fn scale_changes_system_height_and_page_capacity() {
    let score = score_with_measures(10);
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            scale: 2.0,
            measures_per_system: 1,
            systems_per_page: None,
            ..packed()
        },
    )
    .expect("valid print config");
    assert_eq!(result.pages[0].systems[0].height_mm, 48.0);
    assert_eq!(result.pages[0].systems[1].top_mm, 64.0);
    assert_eq!(result.pages.len(), 2);
}

#[test]
fn rejects_non_positive_scale() {
    let score = score_with_measures(1);
    let error = compute_print_layout(
        &score,
        &PrintConfig {
            scale: 0.0,
            ..PrintConfig::default()
        },
    )
    .expect_err("invalid scale");
    assert_eq!(error, PrintLayoutError::InvalidScale);
}

#[test]
fn page_numbering_is_configurable() {
    let score = score_with_measures(5);
    let numbered = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 1,
            systems_per_page: Some(2),
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");
    assert_eq!(numbered.pages[0].page_number, Some(1));
    assert_eq!(numbered.pages[1].page_number, Some(2));

    let unnumbered = compute_print_layout(
        &score,
        &PrintConfig {
            page_numbering: PageNumbering::None,
            measures_per_system: 1,
            systems_per_page: Some(2),
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");
    assert!(
        unnumbered
            .pages
            .iter()
            .all(|page| page.page_number.is_none())
    );
}

#[test]
fn rejects_invalid_publication_line_height() {
    let score = score_with_measures(1);
    let error = compute_print_layout(
        &score,
        &PrintConfig {
            publication: PublicationConfig {
                line_height_mm: 0.0,
                ..PublicationConfig::default()
            },
            ..PrintConfig::default()
        },
    )
    .expect_err("invalid publication line height");
    assert_eq!(error, PrintLayoutError::InvalidPublicationLineHeight);
}

#[test]
fn publication_image_resources_are_safe_and_page_scoped() {
    let score = score_with_measures(1);
    let config = PrintConfig {
        publication: PublicationConfig {
            title_page: true,
            image_resources: vec![
                PublicationImageResource {
                    resource_key: "cover-art-v1".into(),
                    alt_text: "Cover art".into(),
                    placement: PublicationImagePlacement::TitlePage,
                    x_mm: 10.0,
                    y_mm: 10.0,
                    width_mm: 30.0,
                    height_mm: 20.0,
                },
                PublicationImageResource {
                    resource_key: "publisher-mark".into(),
                    alt_text: "Publisher mark".into(),
                    placement: PublicationImagePlacement::MusicPages,
                    x_mm: 160.0,
                    y_mm: 10.0,
                    width_mm: 20.0,
                    height_mm: 10.0,
                },
            ],
            ..PublicationConfig::default()
        },
        ..PrintConfig::default()
    };
    let result = compute_print_layout(&score, &config).expect("valid image resources");
    assert_eq!(result.pages[0].publication.image_resources.len(), 1);
    assert_eq!(
        result.pages[0].publication.image_resources[0].resource_key,
        "cover-art-v1"
    );
    assert_eq!(result.pages[1].publication.image_resources.len(), 1);
    assert_eq!(
        result.pages[1].publication.image_resources[0].resource_key,
        "publisher-mark"
    );

    let invalid = PrintConfig {
        publication: PublicationConfig {
            image_resources: vec![PublicationImageResource {
                resource_key: "../secret.png".into(),
                alt_text: "Unsafe path".into(),
                placement: PublicationImagePlacement::EveryPage,
                x_mm: 0.0,
                y_mm: 0.0,
                width_mm: 1.0,
                height_mm: 1.0,
            }],
            ..PublicationConfig::default()
        },
        ..PrintConfig::default()
    };
    assert_eq!(
        compute_print_layout(&score, &invalid),
        Err(PrintLayoutError::InvalidPublicationImageResource { index: 0 })
    );
}

#[test]
fn publication_frames_are_validated_and_page_scoped() {
    let score = score_with_measures(1);
    let config = PrintConfig {
        publication: PublicationConfig {
            title_page: true,
            frames: vec![
                PublicationFrame {
                    placement: PublicationFramePlacement::TitlePage,
                    x_mm: 8.0,
                    y_mm: 8.0,
                    width_mm: 194.0,
                    height_mm: 281.0,
                    stroke_width_mm: 0.4,
                },
                PublicationFrame {
                    placement: PublicationFramePlacement::MusicPages,
                    x_mm: 12.0,
                    y_mm: 12.0,
                    width_mm: 186.0,
                    height_mm: 273.0,
                    stroke_width_mm: 0.3,
                },
            ],
            ..PublicationConfig::default()
        },
        ..PrintConfig::default()
    };
    let result = compute_print_layout(&score, &config).expect("valid frames");
    assert_eq!(result.pages[0].publication.frames.len(), 1);
    assert_eq!(result.pages[1].publication.frames.len(), 1);
    assert_eq!(result.pages[0].publication.frames[0].stroke_width_mm, 0.4);

    let invalid = PrintConfig {
        publication: PublicationConfig {
            frames: vec![PublicationFrame {
                placement: PublicationFramePlacement::EveryPage,
                x_mm: 0.0,
                y_mm: 0.0,
                width_mm: 211.0,
                height_mm: 297.0,
                stroke_width_mm: 0.0,
            }],
            ..PublicationConfig::default()
        },
        ..PrintConfig::default()
    };
    assert_eq!(
        compute_print_layout(&score, &invalid),
        Err(PrintLayoutError::InvalidPublicationFrame { index: 0 })
    );
}

#[test]
fn publication_spacers_consume_page_height_and_follow_systems() {
    let score = score_with_measures(4);
    let config = PrintConfig {
        measures_per_system: 4,
        systems_per_page: Some(2),
        system_height_mm: 130.0,
        publication: PublicationConfig {
            spacers: vec![PublicationSpacer {
                before_measure: 2,
                height_mm: 20.0,
            }],
            ..PublicationConfig::default()
        },
        ..PrintConfig::default()
    };
    let result = compute_print_layout(&score, &config).expect("valid publication spacer");
    assert_eq!(result.pages.len(), 2);
    assert_eq!(result.pages[0].systems[0].measure_indices, vec![0, 1]);
    assert_eq!(result.pages[1].systems[0].measure_indices, vec![2, 3]);
    assert_eq!(result.pages[1].systems[0].top_mm, 36.0);
    assert_eq!(result.pages[1].publication.spacers.len(), 1);
    assert_eq!(result.pages[1].publication.spacers[0].before_measure, 2);
    result
        .validate()
        .expect("persisted spacer metadata is valid");

    let invalid = PrintConfig {
        system_height_mm: 260.0,
        publication: PublicationConfig {
            spacers: vec![PublicationSpacer {
                before_measure: 0,
                height_mm: 10.0,
            }],
            ..PublicationConfig::default()
        },
        ..PrintConfig::default()
    };
    assert_eq!(
        compute_print_layout(&score, &invalid),
        Err(PrintLayoutError::InvalidPublicationSpacer { index: 0 })
    );
}

#[test]
fn publication_sections_split_systems_and_can_start_a_page() {
    let score = score_with_measures(5);
    let config = PrintConfig {
        measures_per_system: 4,
        systems_per_page: Some(2),
        publication: PublicationConfig {
            sections: vec![PublicationSection {
                first_measure: 2,
                title: "Second movement".into(),
                start_on_new_page: true,
            }],
            ..PublicationConfig::default()
        },
        ..PrintConfig::default()
    };
    let result = compute_print_layout(&score, &config).expect("valid publication section");
    assert_eq!(result.pages.len(), 2);
    assert_eq!(result.pages[0].break_reason, BreakReason::SectionBreak);
    assert_eq!(result.pages[0].systems[0].measure_indices, vec![0, 1]);
    assert_eq!(result.pages[1].systems[0].measure_indices, vec![2, 3]);
    assert_eq!(result.pages[1].publication.sections.len(), 1);
    assert_eq!(
        result.pages[1].publication.sections[0].title,
        "Second movement"
    );

    let invalid = PrintConfig {
        publication: PublicationConfig {
            sections: vec![PublicationSection {
                first_measure: 5,
                title: "Outside score".into(),
                start_on_new_page: false,
            }],
            ..PublicationConfig::default()
        },
        ..PrintConfig::default()
    };
    assert_eq!(
        compute_print_layout(&score, &invalid),
        Err(PrintLayoutError::InvalidPublicationSection { index: 0 })
    );
}

#[test]
fn rejects_empty_host_glyph_resource_key() {
    let score = score_with_measures(1);
    let error = compute_print_layout(
        &score,
        &PrintConfig {
            glyph_resources: GlyphResourcePolicy::HostProvided("  ".into()),
            ..PrintConfig::default()
        },
    )
    .expect_err("empty host resource key");
    assert_eq!(error, PrintLayoutError::InvalidGlyphResourceKey);
}

#[test]
fn glyph_resource_descriptor_requires_reproducible_metadata() {
    let descriptor = GlyphResourceDescriptor {
        contract_version: GLYPH_RESOURCE_CONTRACT_VERSION,
        resource_key: "publisher-font-v2".into(),
        metrics_contract_version: 1,
        license_notice: "licensed by publisher".into(),
        fallback: GlyphFallbackPolicy::UseResource("acorde-vector-glyphs-v1".into()),
    };
    assert_eq!(descriptor.validate(), Ok(()));
}

#[test]
fn glyph_resource_descriptor_rejects_missing_license_and_self_fallback() {
    let missing_license = GlyphResourceDescriptor {
        contract_version: GLYPH_RESOURCE_CONTRACT_VERSION,
        resource_key: "font".into(),
        metrics_contract_version: 1,
        license_notice: " ".into(),
        fallback: GlyphFallbackPolicy::Reject,
    };
    assert_eq!(
        missing_license.validate(),
        Err(GlyphResourceDescriptorError::EmptyLicenseNotice)
    );

    let self_fallback = GlyphResourceDescriptor {
        contract_version: GLYPH_RESOURCE_CONTRACT_VERSION,
        resource_key: "font".into(),
        metrics_contract_version: 1,
        license_notice: "licensed".into(),
        fallback: GlyphFallbackPolicy::UseResource("font".into()),
    };
    assert_eq!(
        self_fallback.validate(),
        Err(GlyphResourceDescriptorError::FallbackMatchesPrimary)
    );
}

#[test]
fn print_color_and_crop_policies_are_exposed_per_page() {
    let score = score_with_measures(1);
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            color_policy: PrintColorPolicy::Preserve,
            crop_mark_policy: CropMarkPolicy::BleedEdges,
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");
    let page = &result.pages[0];
    assert_eq!(result.contract_version, PRINT_LAYOUT_CONTRACT_VERSION);
    assert_eq!(page.color_policy, PrintColorPolicy::Preserve);
    assert_eq!(page.crop_mark_policy, CropMarkPolicy::BleedEdges);
}

#[test]
fn glyph_resource_policy_is_exposed_per_page() {
    let score = score_with_measures(1);
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            glyph_resources: GlyphResourcePolicy::HostProvided("music-font-v1".into()),
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");
    assert_eq!(
        result.pages[0].glyph_resources,
        GlyphResourcePolicy::HostProvided("music-font-v1".into())
    );
}

#[test]
fn publication_metadata_is_deterministic_and_page_scoped() {
    let mut score = score_with_measures(3);
    score.metadata.title = "Suite".into();
    score.metadata.movement_title = "I. Prelude".into();
    score.metadata.composer = "Composer".into();
    score.metadata.copyright = "© 2026 Composer".into();
    score.metadata.lyricist = "Lyricist".into();
    score.metadata.copyright = "Copyright".into();
    score.parts.push(Part::new("Strings", "Str."));
    score.part_groups.push(PartGroup {
        first_part: 0,
        last_part: 1,
        symbol: PartGroupSymbol::Bracket,
        barlines_connect: true,
    });
    for (index, measure) in score.parts[0].staves[0].measures.iter_mut().enumerate() {
        measure.number = (index + 1) as u32;
    }
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 2,
            systems_per_page: Some(1),
            publication: PublicationConfig {
                running_title: Some("Suite — Composer".into()),
                header_text: Some("Suite".into()),
                footer_text: Some("Copyright".into()),
                page_number_in_footer: true,
                header_alignment: PublicationTextAlignment::Center,
                footer_alignment: PublicationTextAlignment::Right,
                ..PublicationConfig::default()
            },
            ..PrintConfig::default()
        },
    )
    .expect("valid print config");
    assert_eq!(result.pages[0].publication.title, "Suite");
    assert_eq!(
        result.pages[0].publication.running_title.as_deref(),
        Some("Suite — Composer")
    );
    assert_eq!(result.pages[0].publication.measure_numbers, vec![1, 2]);
    assert_eq!(result.pages[1].publication.measure_numbers, vec![3]);
    assert_eq!(result.pages[0].publication.part_labels[0].name, "Piano");
    assert_eq!(result.pages[0].publication.part_groups.len(), 1);
    assert_eq!(
        result.pages[0].publication.part_groups[0].symbol,
        PartGroupSymbol::Bracket
    );
    assert_eq!(result.pages[0].publication.text_blocks.len(), 3);
    assert_eq!(
        result.pages[0].publication.text_blocks[0].role,
        PublicationTextRole::Header
    );
    assert_eq!(result.pages[0].publication.text_blocks[0].x_mm, 14.0);
    assert_eq!(result.pages[0].publication.text_blocks[0].width_mm, 182.0);
    assert_eq!(
        result.pages[0].publication.text_blocks[1].role,
        PublicationTextRole::Footer
    );
    assert_eq!(result.pages[0].publication.text_blocks[2].text, "1");
    assert_eq!(result.pages[0].publication.text_blocks[0].height_mm, 4.0);
    assert_eq!(
        result.pages[0].publication.text_blocks[0].alignment,
        PublicationTextAlignment::Center
    );
    assert_eq!(
        result.pages[0].publication.text_blocks[1].alignment,
        PublicationTextAlignment::Right
    );
    let artifacts = result
        .export_page_artifacts()
        .expect("publication pages export without host resources");
    assert_eq!(artifacts.len(), result.pages.len());
    assert_eq!(artifacts[0].layout.publication, result.pages[0].publication);
    assert!(
        artifacts
            .iter()
            .all(|artifact| artifact.diagnostics.is_empty())
    );
}

#[test]
fn publication_templates_select_odd_even_text_and_can_omit_a_side() {
    let score = score_with_measures(3);
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            measures_per_system: 1,
            systems_per_page: Some(1),
            publication: PublicationConfig {
                header_text: Some("legacy header".into()),
                footer_text: Some("legacy footer".into()),
                header_template: PublicationPageTemplate {
                    odd: Some("Odd header".into()),
                    even: Some("Even header".into()),
                },
                footer_template: PublicationPageTemplate {
                    odd: Some("Odd footer".into()),
                    even: None,
                },
                ..PublicationConfig::default()
            },
            ..PrintConfig::default()
        },
    )
    .expect("valid print layout");
    let first_texts: Vec<_> = result.pages[0]
        .publication
        .text_blocks
        .iter()
        .map(|block| block.text.as_str())
        .collect();
    let second_texts: Vec<_> = result.pages[1]
        .publication
        .text_blocks
        .iter()
        .map(|block| block.text.as_str())
        .collect();
    assert_eq!(first_texts, vec!["Odd header", "Odd footer"]);
    assert_eq!(second_texts, vec!["Even header"]);
}

#[test]
fn extracted_part_policy_scopes_layout_and_rejects_missing_part() {
    let mut score = score_with_measures(2);
    let mut part = Part::new("Flute", "Fl.");
    let mut staff = Staff::new(Clef::Treble);
    staff.measures = vec![Measure::empty(4, 4); 5];
    part.staves = vec![staff];
    score.parts.push(part);

    let extracted = compute_print_layout(
        &score,
        &PrintConfig {
            part_layout: PartLayoutPolicy::ExtractedPart { part_index: 1 },
            measures_per_system: 2,
            systems_per_page: Some(1),
            ..PrintConfig::default()
        },
    )
    .expect("valid extracted part");
    assert_eq!(extracted.pages[0].systems[0].measure_indices, vec![0, 1]);
    assert_eq!(extracted.pages.len(), 3);
    assert_eq!(extracted.pages[0].publication.part_labels[0].name, "Flute");

    let error = compute_print_layout(
        &score,
        &PrintConfig {
            part_layout: PartLayoutPolicy::ExtractedPart { part_index: 2 },
            ..PrintConfig::default()
        },
    )
    .expect_err("missing extracted part");
    assert_eq!(error, PrintLayoutError::InvalidPartIndex);
}

#[test]
fn title_page_is_inserted_without_consuming_music_page_capacity() {
    let mut score = score_with_measures(3);
    score
        .texts
        .push(StyledText::new(TextStyle::Expression, "Dedication"));
    score.metadata.title = "Suite".into();
    score.metadata.movement_title = "I. Prelude".into();
    score.metadata.composer = "Composer".into();
    score.metadata.copyright = "© 2026 Composer".into();
    let result = compute_print_layout(
        &score,
        &PrintConfig {
            systems_per_page: Some(1),
            measures_per_system: 2,
            publication: PublicationConfig {
                title_page: true,
                ..PublicationConfig::default()
            },
            ..PrintConfig::default()
        },
    )
    .expect("valid title page config");
    assert_eq!(result.pages.len(), 3);
    assert!(result.pages[0].systems.is_empty());
    assert!(result.pages[0].publication.is_title_page);
    assert_eq!(result.pages[0].break_reason, BreakReason::TitlePage);
    assert_eq!(result.pages[0].page_number, Some(1));
    assert_eq!(result.pages[1].page_number, Some(2));
    assert_eq!(result.pages[1].systems[0].page_index, 1);
    assert!(!result.pages[1].publication.is_title_page);
    assert_eq!(result.pages[0].publication.score_texts, score.texts);
    assert!(result.validate().is_ok());
    assert_eq!(
        result.pages[0]
            .publication
            .text_blocks
            .iter()
            .map(|block| block.role)
            .collect::<Vec<_>>(),
        vec![
            PublicationTextRole::Title,
            PublicationTextRole::Subtitle,
            PublicationTextRole::Credit,
            PublicationTextRole::Copyright
        ]
    );
}

#[test]
fn pages_take_the_paper_size_and_orientation_and_refuse_unusable_paper() {
    let score = Score::new("Paper", 120, 4, 4, 0, 4);
    let page = |paper_size, orientation| {
        let config = PrintConfig {
            paper_size,
            orientation,
            ..PrintConfig::default()
        };
        compute_print_layout(&score, &config).map(|layout| {
            let page = &layout.pages[0];
            (page.width_mm, page.height_mm)
        })
    };
    let custom = PaperSize::Custom {
        width_mm: 230.0,
        height_mm: 305.0,
    };
    for (paper, portrait) in [
        (PaperSize::A4, (210.0, 297.0)),
        (PaperSize::Letter, (215.9, 279.4)),
        (PaperSize::Legal, (215.9, 355.6)),
        (custom, (230.0, 305.0)),
    ] {
        assert_eq!(page(paper, PageOrientation::Portrait), Ok(portrait));
        assert_eq!(
            page(paper, PageOrientation::Landscape),
            Ok((portrait.1, portrait.0))
        );
    }
    for (width_mm, height_mm) in [(0.0, 297.0), (210.0, f32::NAN), (-1.0, 297.0)] {
        assert_eq!(
            page(
                PaperSize::Custom {
                    width_mm,
                    height_mm
                },
                PageOrientation::Portrait
            ),
            Err(PrintLayoutError::InvalidPaperDimensions)
        );
    }
}

#[test]
fn print_presets_are_versioned_and_select_the_expected_scope() {
    assert_eq!(PrintPreset::A4Score.schema_version(), 2);
    assert_eq!(
        PrintPreset::A4Score.config().part_layout,
        PartLayoutPolicy::FullScore
    );
    assert_eq!(
        PrintPreset::LetterPart { part_index: 2 }
            .config()
            .part_layout,
        PartLayoutPolicy::ExtractedPart { part_index: 2 }
    );
    assert_eq!(
        PrintPreset::LetterScore.config().paper_size,
        PaperSize::Letter
    );
    assert!(
        PrintPreset::A4Score
            .config_with_title_page(true)
            .publication
            .title_page
    );
    assert!(!PrintPreset::A4Score.config().publication.title_page);
    assert_eq!(PRINT_PRESET_SCHEMA_VERSION, 2);
}

#[test]
fn glyph_collision_resolution_is_deterministic_and_priority_aware() {
    let metrics = GlyphMetrics {
        advance_mm: 4.0,
        left_mm: -1.0,
        top_mm: -2.0,
        width_mm: 2.0,
        height_mm: 4.0,
    };
    let mut placements = vec![
        GlyphPlacement {
            resource_key: "high".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 10,
        },
        GlyphPlacement {
            resource_key: "low".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 1,
        },
    ];
    let moved = resolve_glyph_collisions(&mut placements, 1.0);
    assert_eq!(moved, 1);
    assert_eq!(placements[0].y_mm, 20.0);
    assert_eq!(placements[1].y_mm, 25.0);
}

#[test]
fn class_aware_collision_resolution_uses_stable_semantic_tie_breakers() {
    let metrics = GlyphMetrics {
        advance_mm: 4.0,
        left_mm: -1.0,
        top_mm: -2.0,
        width_mm: 2.0,
        height_mm: 4.0,
    };
    let mut placements = vec![
        GlyphPlacement {
            resource_key: "annotation".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 1,
        },
        GlyphPlacement {
            resource_key: "critical".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 1,
        },
    ];
    let classes = [
        GlyphCollisionClass::Annotation,
        GlyphCollisionClass::Critical,
    ];
    assert_eq!(
        resolve_glyph_collisions_with_classes(&mut placements, &classes, 1.0),
        Ok(1)
    );
    assert_eq!(placements[0].y_mm, 25.0);
    assert_eq!(placements[1].y_mm, 20.0);
    assert_eq!(
        resolve_glyph_horizontal_collisions_with_classes(
            &mut placements,
            &[GlyphCollisionClass::Annotation],
            1.0,
        ),
        Err(GlyphPlacementError::CollisionClassCount {
            placements: 2,
            classes: 1,
        })
    );
}

#[test]
fn constrained_collision_pass_honors_annotation_escape_lanes() {
    let metrics = GlyphMetrics {
        advance_mm: 4.0,
        left_mm: -1.0,
        top_mm: -2.0,
        width_mm: 2.0,
        height_mm: 4.0,
    };
    let mut placements = vec![
        GlyphPlacement {
            resource_key: "notation".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 1,
        },
        GlyphPlacement {
            resource_key: "lyric".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 1,
        },
        GlyphPlacement {
            resource_key: "rehearsal".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 1,
        },
        GlyphPlacement {
            resource_key: "tab".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 1,
        },
    ];
    let classes = [
        GlyphCollisionClass::Critical,
        GlyphCollisionClass::Annotation,
        GlyphCollisionClass::Annotation,
        GlyphCollisionClass::Annotation,
    ];
    let directions = [
        GlyphCollisionDirection::Down,
        GlyphCollisionDirection::Down,
        GlyphCollisionDirection::Up,
        GlyphCollisionDirection::Right,
    ];

    assert_eq!(
        resolve_glyph_collisions_constrained(&mut placements, &classes, &directions, 1.0),
        Ok(3)
    );
    assert_eq!((placements[0].x_mm, placements[0].y_mm), (10.0, 20.0));
    assert_eq!((placements[1].x_mm, placements[1].y_mm), (10.0, 25.0));
    assert_eq!((placements[2].x_mm, placements[2].y_mm), (10.0, 15.0));
    assert_eq!((placements[3].x_mm, placements[3].y_mm), (13.0, 20.0));

    let before = placements.clone();
    assert_eq!(
        resolve_glyph_collisions_constrained(
            &mut placements,
            &classes,
            &[GlyphCollisionDirection::Down],
            1.0
        ),
        Err(GlyphPlacementError::CollisionDirectionCount {
            placements: 4,
            directions: 1,
        })
    );
    assert_eq!(placements, before);
}

#[test]
fn constrained_collision_pass_keeps_fixed_obstacles_in_place() {
    let metrics = GlyphMetrics {
        advance_mm: 4.0,
        left_mm: -1.0,
        top_mm: -2.0,
        width_mm: 2.0,
        height_mm: 4.0,
    };
    let mut placements = vec![
        GlyphPlacement {
            resource_key: "resolved-annotation".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 2,
        },
        GlyphPlacement {
            resource_key: "measure-text".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 1,
        },
    ];
    let classes = [
        GlyphCollisionClass::Critical,
        GlyphCollisionClass::Annotation,
    ];
    let directions = [
        GlyphCollisionDirection::Fixed,
        GlyphCollisionDirection::Down,
    ];

    assert_eq!(
        resolve_glyph_collisions_constrained(&mut placements, &classes, &directions, 1.0),
        Ok(1)
    );
    assert_eq!((placements[0].x_mm, placements[0].y_mm), (10.0, 20.0));
    assert_eq!((placements[1].x_mm, placements[1].y_mm), (10.0, 25.0));
}

#[test]
fn vertical_collision_resolution_does_not_move_non_overlapping_glyphs() {
    let metrics = GlyphMetrics {
        advance_mm: 4.0,
        left_mm: -1.0,
        top_mm: -1.0,
        width_mm: 2.0,
        height_mm: 2.0,
    };
    let mut placements = vec![
        GlyphPlacement {
            resource_key: "high".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 10,
        },
        GlyphPlacement {
            resource_key: "low".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 0.0,
            priority: 1,
        },
    ];
    assert_eq!(resolve_glyph_collisions(&mut placements, 1.0), 0);
    assert_eq!(placements[1].y_mm, 0.0);
}

#[test]
fn glyph_placement_validation_rejects_non_finite_and_negative_geometry() {
    let mut placements = vec![GlyphPlacement {
        resource_key: "test".into(),
        metrics: GlyphMetrics {
            advance_mm: 1.0,
            left_mm: 0.0,
            top_mm: 0.0,
            width_mm: 1.0,
            height_mm: 1.0,
        },
        x_mm: 0.0,
        y_mm: 0.0,
        priority: 0,
    }];
    assert_eq!(validate_glyph_placements(&placements), Ok(()));
    placements[0].x_mm = f32::NAN;
    assert_eq!(
        validate_glyph_placements(&placements),
        Err(GlyphPlacementError::NonFinite { index: 0 })
    );
    placements[0].x_mm = 0.0;
    placements[0].metrics.width_mm = -1.0;
    assert_eq!(
        validate_glyph_placements(&placements),
        Err(GlyphPlacementError::NegativeExtent { index: 0 })
    );
}

#[test]
fn horizontal_glyph_collision_resolution_is_priority_aware_and_skips_vertical_gaps() {
    let metrics = GlyphMetrics {
        advance_mm: 4.0,
        left_mm: -1.0,
        top_mm: -1.0,
        width_mm: 2.0,
        height_mm: 2.0,
    };
    let mut placements = vec![
        GlyphPlacement {
            resource_key: "high".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 10,
        },
        GlyphPlacement {
            resource_key: "low".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 1,
        },
        GlyphPlacement {
            resource_key: "far".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 30.0,
            priority: 1,
        },
    ];
    assert_eq!(resolve_glyph_horizontal_collisions(&mut placements, 1.0), 1);
    assert_eq!(placements[0].x_mm, 10.0);
    assert_eq!(placements[1].x_mm, 13.0);
    assert_eq!(placements[2].x_mm, 10.0);
}

#[test]
fn glyph_spacing_distribution_is_stable_and_rejects_non_finite_spacing() {
    let metrics = GlyphMetrics {
        advance_mm: 1.0,
        left_mm: 0.0,
        top_mm: 0.0,
        width_mm: 1.0,
        height_mm: 1.0,
    };
    let mut placements = vec![
        GlyphPlacement {
            resource_key: "second".into(),
            metrics,
            x_mm: 20.0,
            y_mm: 0.0,
            priority: 0,
        },
        GlyphPlacement {
            resource_key: "first".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 0.0,
            priority: 0,
        },
        GlyphPlacement {
            resource_key: "third".into(),
            metrics,
            x_mm: 30.0,
            y_mm: 0.0,
            priority: 0,
        },
    ];
    assert_eq!(distribute_glyph_spacing(&mut placements, 6.0), Ok(2));
    assert_eq!(placements[0].x_mm, 23.0);
    assert_eq!(placements[1].x_mm, 10.0);
    assert_eq!(placements[2].x_mm, 36.0);
    assert_eq!(
        distribute_glyph_spacing(&mut placements, f32::NAN),
        Err(GlyphPlacementError::NonFiniteSpacing)
    );
    let before = placements.clone();
    assert_eq!(
        distribute_glyph_spacing(&mut placements, f32::MAX),
        Err(GlyphPlacementError::NonFiniteSpacing)
    );
    assert_eq!(placements, before);
}

#[test]
fn glyph_placement_validation_rejects_missing_resource_and_negative_advance() {
    let mut placement = GlyphPlacement {
        resource_key: " ".into(),
        metrics: GlyphMetrics {
            advance_mm: 1.0,
            left_mm: 0.0,
            top_mm: 0.0,
            width_mm: 1.0,
            height_mm: 1.0,
        },
        x_mm: 0.0,
        y_mm: 0.0,
        priority: 0,
    };
    assert_eq!(
        validate_glyph_placements(&[placement.clone()]),
        Err(GlyphPlacementError::EmptyResourceKey { index: 0 })
    );
    placement.resource_key = "glyph".into();
    placement.metrics.advance_mm = -1.0;
    assert_eq!(
        validate_glyph_placements(&[placement]),
        Err(GlyphPlacementError::NegativeAdvance { index: 0 })
    );
}

#[test]
fn checked_collision_resolvers_reject_invalid_geometry_before_mutation() {
    let mut placements = vec![GlyphPlacement {
        resource_key: String::new(),
        metrics: GlyphMetrics {
            advance_mm: 1.0,
            left_mm: 0.0,
            top_mm: 0.0,
            width_mm: 1.0,
            height_mm: 1.0,
        },
        x_mm: 0.0,
        y_mm: 0.0,
        priority: 0,
    }];
    assert_eq!(
        resolve_glyph_collisions_checked(&mut placements, 1.0),
        Err(GlyphPlacementError::EmptyResourceKey { index: 0 })
    );
    assert_eq!(
        resolve_glyph_horizontal_collisions_checked(&mut placements, 1.0),
        Err(GlyphPlacementError::EmptyResourceKey { index: 0 })
    );
    assert_eq!(placements[0].x_mm, 0.0);
    assert_eq!(placements[0].y_mm, 0.0);
}

#[test]
fn checked_collision_resolvers_reject_non_finite_gap() {
    let metrics = GlyphMetrics {
        advance_mm: 1.0,
        left_mm: 0.0,
        top_mm: 0.0,
        width_mm: 1.0,
        height_mm: 1.0,
    };
    let original = vec![GlyphPlacement {
        resource_key: "glyph".into(),
        metrics,
        x_mm: 0.0,
        y_mm: 0.0,
        priority: 0,
    }];
    let mut vertical = original.clone();
    assert_eq!(
        resolve_glyph_collisions_checked(&mut vertical, f32::NAN),
        Err(GlyphPlacementError::NonFiniteSpacing)
    );
    assert_eq!(vertical, original);

    let mut horizontal = original.clone();
    assert_eq!(
        resolve_glyph_horizontal_collisions_checked(&mut horizontal, f32::INFINITY),
        Err(GlyphPlacementError::NonFiniteSpacing)
    );
    assert_eq!(horizontal, original);

    let classes = [GlyphCollisionClass::Annotation];
    assert_eq!(
        resolve_glyph_horizontal_collisions_with_classes(&mut horizontal, &classes, f32::NAN),
        Err(GlyphPlacementError::NonFiniteSpacing)
    );
    assert_eq!(horizontal, original);
    assert_eq!(
        resolve_glyph_horizontal_collisions_with_classes(&mut horizontal, &classes, 1.0),
        Ok(0)
    );
    assert_eq!(horizontal, original);
}

#[test]
fn checked_collision_resolvers_reject_arithmetic_overflow_without_mutation() {
    let metrics = GlyphMetrics {
        advance_mm: 1.0,
        left_mm: 0.0,
        top_mm: 0.0,
        width_mm: f32::MAX / 2.0,
        height_mm: f32::MAX / 2.0,
    };
    let original = vec![
        GlyphPlacement {
            resource_key: "high".into(),
            metrics,
            x_mm: 0.0,
            y_mm: 0.0,
            priority: 1,
        },
        GlyphPlacement {
            resource_key: "low".into(),
            metrics,
            x_mm: 0.0,
            y_mm: 0.0,
            priority: 0,
        },
    ];
    let mut vertical = original.clone();
    assert_eq!(
        resolve_glyph_collisions_checked(&mut vertical, f32::MAX),
        Err(GlyphPlacementError::NonFinite { index: 1 })
    );
    assert_eq!(vertical, original);

    let mut horizontal = original.clone();
    assert_eq!(
        resolve_glyph_horizontal_collisions_checked(&mut horizontal, f32::MAX),
        Err(GlyphPlacementError::NonFinite { index: 1 })
    );
    assert_eq!(horizontal, original);
}

#[test]
fn glyph_extents_are_content_aware_and_empty_collections_are_explicit() {
    let metrics = GlyphMetrics {
        advance_mm: 1.0,
        left_mm: -1.0,
        top_mm: -2.0,
        width_mm: 3.0,
        height_mm: 4.0,
    };
    let placements = vec![
        GlyphPlacement {
            resource_key: "a".into(),
            metrics,
            x_mm: 10.0,
            y_mm: 20.0,
            priority: 0,
        },
        GlyphPlacement {
            resource_key: "b".into(),
            metrics,
            x_mm: 30.0,
            y_mm: 5.0,
            priority: 0,
        },
    ];
    assert_eq!(
        glyph_extents(&placements),
        Ok(Some(GlyphExtents {
            left_mm: 9.0,
            top_mm: 3.0,
            right_mm: 32.0,
            bottom_mm: 22.0,
        }))
    );
    let extents = glyph_extents(&placements).unwrap().unwrap();
    assert_eq!(extents.width_mm(), 23.0);
    assert_eq!(extents.height_mm(), 19.0);
    assert_eq!(glyph_extents(&[]), Ok(None));
}

#[test]
fn glyph_extents_reject_derived_bound_overflow() {
    let placements = [GlyphPlacement {
        resource_key: "edge".into(),
        metrics: GlyphMetrics {
            advance_mm: 1.0,
            left_mm: 0.0,
            top_mm: 0.0,
            width_mm: f32::MAX,
            height_mm: 1.0,
        },
        x_mm: f32::MAX,
        y_mm: 0.0,
        priority: 0,
    }];
    assert_eq!(
        glyph_extents(&placements),
        Err(GlyphPlacementError::NonFinite { index: 0 })
    );
}

#[test]
fn page_render_tree_preserves_canonical_note_and_rest_addresses() {
    let mut score = score_with_measures(1);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Quarter),
        Note::rest(Duration::Quarter),
    ];
    let layout = compute_print_layout(&score, &PrintConfig::default()).expect("layout");
    let trees = layout
        .export_page_render_trees(&score)
        .expect("render trees");
    assert_eq!(trees.len(), 1);
    assert_eq!(trees[0].contract_version, PAGE_RENDER_TREE_CONTRACT_VERSION);
    assert_eq!(trees[0].validate(&score), Ok(()));
    assert!(trees[0].nodes.iter().any(|node| matches!(
        (&node.address, &node.kind),
        (PageRenderAddress::Note(address), PageRenderNodeKind::Note)
            if address.part == 0 && address.staff == 0 && address.measure == 0 && address.note == 0
    )));
    assert!(trees[0].nodes.iter().any(|node| matches!(
        (&node.address, &node.kind),
        (PageRenderAddress::Note(address), PageRenderNodeKind::Rest)
            if address.part == 0 && address.staff == 0 && address.measure == 0 && address.note == 1
    )));
    let restored: Vec<PageRenderTree> =
        serde_json::from_str(&serde_json::to_string(&trees).expect("trees serialize"))
            .expect("trees deserialize");
    assert_eq!(restored, trees);
    let mut invalid = restored[0].clone();
    invalid.nodes[0]
        .system
        .as_mut()
        .expect("system node")
        .page_index = 99;
    assert!(matches!(
        invalid.validate(&score),
        Err(PrintLayoutError::InvalidRenderTreeNode { node_index: 0 })
    ));

    let mut wrong_note_kind = restored[0].clone();
    wrong_note_kind.nodes[0].kind = PageRenderNodeKind::Rest;
    assert!(matches!(
        wrong_note_kind.validate(&score),
        Err(PrintLayoutError::InvalidRenderTreeNode { node_index: 0 })
    ));

    let mut missing_system = restored[0].clone();
    missing_system.nodes[0].system = None;
    assert!(matches!(
        missing_system.validate(&score),
        Err(PrintLayoutError::InvalidRenderTreeNode { node_index: 0 })
    ));
}

#[test]
fn page_render_tree_for_linked_view_keeps_source_part_addresses() {
    let mut score = score_with_measures(1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    score
        .views
        .push(ScoreView::linked_part("piano", "Piano", 0));
    let layout = compute_print_layout(&score, &PrintConfig::default()).expect("layout");
    let trees = layout
        .export_page_render_trees_for_view(&score, "piano")
        .expect("view trees");
    assert_eq!(trees[0].view_id.as_deref(), Some("piano"));
    assert!(trees[0].nodes.iter().all(|node| match &node.address {
        PageRenderAddress::Note(address) => address.part == 0,
        _ => true,
    }));
    assert!(
        layout
            .export_page_render_trees_for_view(&score, "missing")
            .is_err()
    );
}

#[test]
fn page_render_tree_for_linked_view_omits_hidden_staff_nodes() {
    let mut score = Score::template(ScoreTemplate::Piano);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    score.parts[0].staves[1].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 3), Duration::Quarter)];
    let mut view = ScoreView::linked_part("piano", "Piano", 0);
    view.layout
        .hidden_staves
        .push(ViewStaffRef { part: 0, staff: 1 });
    score.views.push(view);

    let layout = compute_print_layout(&score, &PrintConfig::default()).expect("layout");
    let trees = layout
        .export_page_render_trees_for_view(&score, "piano")
        .expect("view trees");

    let note_staves = trees
        .iter()
        .flat_map(|tree| tree.nodes.iter())
        .filter_map(|node| match &node.address {
            PageRenderAddress::Note(address) => Some(address.staff),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!note_staves.is_empty());
    assert!(note_staves.iter().all(|&staff| staff == 0));
    assert!(trees.iter().all(|tree| tree.validate(&score).is_ok()));

    let mut invalid = trees[0].clone();
    invalid.nodes.push(PageRenderNode {
        address: PageRenderAddress::Note(NoteAddr {
            part: 0,
            staff: 1,
            measure: 0,
            voice: 0,
            note: 0,
        }),
        kind: PageRenderNodeKind::Note,
        system: None,
    });
    assert!(matches!(
        invalid.validate(&score),
        Err(PrintLayoutError::InvalidRenderTreeNode { .. })
    ));
}

#[test]
fn print_layout_for_linked_view_applies_local_breaks_without_mutating_score() {
    let mut score = score_with_measures(4);
    let mut view = ScoreView::linked_part("part", "Part", 0);
    view.layout.measures_per_row = Some(3);
    view.layout.system_breaks.push(1);
    score.views.push(view);

    let layout = compute_print_layout_for_view(&score, &PrintConfig::default(), "part")
        .expect("view layout");
    let systems = layout
        .pages
        .iter()
        .flat_map(|page| page.systems.iter())
        .collect::<Vec<_>>();
    assert_eq!(
        systems
            .iter()
            .map(|system| system.measure_indices.clone())
            .collect::<Vec<_>>(),
        vec![vec![0, 1], vec![2, 3]]
    );
    assert!(!score.parts[0].staves[0].measures[1].system_break);
}

#[test]
fn page_render_tree_keeps_page_scoped_resource_addresses() {
    let score = score_with_measures(1);
    let config = PrintConfig {
        publication: PublicationConfig {
            title_page: true,
            image_resources: vec![
                PublicationImageResource {
                    resource_key: "cover-art-v1".into(),
                    alt_text: "Cover".into(),
                    placement: PublicationImagePlacement::TitlePage,
                    x_mm: 10.0,
                    y_mm: 10.0,
                    width_mm: 30.0,
                    height_mm: 20.0,
                },
                PublicationImageResource {
                    resource_key: "publisher-mark".into(),
                    alt_text: "Mark".into(),
                    placement: PublicationImagePlacement::MusicPages,
                    x_mm: 160.0,
                    y_mm: 10.0,
                    width_mm: 20.0,
                    height_mm: 10.0,
                },
            ],
            frames: vec![PublicationFrame {
                placement: PublicationFramePlacement::EveryPage,
                x_mm: 5.0,
                y_mm: 5.0,
                width_mm: 200.0,
                height_mm: 287.0,
                stroke_width_mm: 0.5,
            }],
            ..PublicationConfig::default()
        },
        ..PrintConfig::default()
    };
    let layout = compute_print_layout(&score, &config).expect("layout");
    let trees = layout
        .export_page_render_trees(&score)
        .expect("render trees");
    assert!(trees[0].nodes.iter().any(|node| matches!(
        (&node.address, &node.kind),
        (
            PageRenderAddress::Resource { page_index: 0, resource_key },
            PageRenderNodeKind::Resource,
        ) if resource_key == "cover-art-v1"
    )));
    assert!(trees[1].nodes.iter().any(|node| matches!(
        (&node.address, &node.kind),
        (
            PageRenderAddress::Resource { page_index: 1, resource_key },
            PageRenderNodeKind::Resource,
        ) if resource_key == "publisher-mark"
    )));
    assert!(
        trees
            .iter()
            .enumerate()
            .all(|(page_index, tree)| tree.nodes.iter().any(|node| matches!(
                (&node.address, &node.kind),
                (
                    PageRenderAddress::Frame { page_index: address_page, frame_index: 0 },
                    PageRenderNodeKind::Frame,
                ) if *address_page == page_index
            )))
    );
}

/// Every node a page render tree exports names something that exists on its page; a node
/// whose page, block, resource, frame or spanner does not exist is refused by index.
#[test]
fn page_render_tree_refuses_nodes_that_name_nothing_on_the_page() {
    let mut score = score_with_measures(2);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Whole)];
    score.parts[0].staves[0].measures[1].voices[0] =
        vec![Note::new(Pitch::new(Step::D, 4), Duration::Whole)];
    let spanner = serde_json::json!({
        "id": "slur-1",
        "kind": "Slur",
        "start": {"part": 0, "staff": 0, "measure": 0, "voice": 0, "note": 0},
        "end": {"part": 0, "staff": 0, "measure": 1, "voice": 0, "note": 0},
    });
    score
        .spanners
        .push(serde_json::from_value(spanner).expect("spanner deserializes"));
    let config = PrintConfig {
        publication: PublicationConfig {
            header_text: Some("Header".into()),
            image_resources: vec![PublicationImageResource {
                resource_key: "mark".into(),
                alt_text: "Mark".into(),
                placement: PublicationImagePlacement::MusicPages,
                x_mm: 160.0,
                y_mm: 10.0,
                width_mm: 20.0,
                height_mm: 10.0,
            }],
            frames: vec![PublicationFrame {
                placement: PublicationFramePlacement::EveryPage,
                x_mm: 5.0,
                y_mm: 5.0,
                width_mm: 200.0,
                height_mm: 287.0,
                stroke_width_mm: 0.5,
            }],
            ..PublicationConfig::default()
        },
        ..PrintConfig::default()
    };
    let layout = compute_print_layout(&score, &config).expect("layout");
    let tree = layout
        .export_page_render_trees(&score)
        .expect("render trees")
        .remove(0);
    assert_eq!(tree.validate(&score), Ok(()));
    let find = |kind: fn(&PageRenderAddress) -> bool| {
        tree.nodes
            .iter()
            .position(|node| kind(&node.address))
            .expect("node is exported")
    };
    let spanner = find(|a| matches!(a, PageRenderAddress::Spanner { .. }));
    let block = find(|a| matches!(a, PageRenderAddress::Publication { .. }));
    let resource = find(|a| matches!(a, PageRenderAddress::Resource { .. }));
    let frame = find(|a| matches!(a, PageRenderAddress::Frame { .. }));
    let tamper: [(usize, PageRenderAddress); 6] = [
        (
            spanner,
            PageRenderAddress::Spanner {
                id: "missing".into(),
            },
        ),
        (
            block,
            PageRenderAddress::Publication {
                page_index: 0,
                block_index: 9,
            },
        ),
        (
            block,
            PageRenderAddress::Publication {
                page_index: 3,
                block_index: 0,
            },
        ),
        (
            resource,
            PageRenderAddress::Resource {
                page_index: 0,
                resource_key: "other".into(),
            },
        ),
        (
            frame,
            PageRenderAddress::Frame {
                page_index: 0,
                frame_index: 9,
            },
        ),
        (
            frame,
            PageRenderAddress::Frame {
                page_index: 3,
                frame_index: 0,
            },
        ),
    ];
    for (node_index, address) in tamper {
        let mut invalid = tree.clone();
        invalid.nodes[node_index].address = address.clone();
        assert_eq!(
            invalid.validate(&score),
            Err(PrintLayoutError::InvalidRenderTreeNode { node_index }),
            "{address:?}"
        );
    }

    // A linked view omits a spanner with an endpoint on a hidden staff.
    let mut second = score.parts[0].staves[0].clone();
    second.clef = Clef::Bass;
    score.parts[0].staves.push(second);
    score.spanners[0].end.staff = 1;
    let mut view = ScoreView::linked_part("upper", "Upper", 0);
    view.layout
        .hidden_staves
        .push(ViewStaffRef { part: 0, staff: 1 });
    score.views.push(view);
    let layout = compute_print_layout(&score, &config).expect("layout");
    let all = layout.export_page_render_trees(&score).expect("trees");
    let upper = layout
        .export_page_render_trees_for_view(&score, "upper")
        .expect("view trees");
    let spanners = |trees: &[PageRenderTree]| {
        trees
            .iter()
            .flat_map(|tree| &tree.nodes)
            .filter(|node| matches!(node.address, PageRenderAddress::Spanner { .. }))
            .count()
    };
    assert!(spanners(&all) > 0);
    assert_eq!(spanners(&upper), 0);
    assert!(upper.iter().all(|tree| tree.validate(&score).is_ok()));
}
