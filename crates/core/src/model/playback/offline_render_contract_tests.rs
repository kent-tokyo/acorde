use super::*;
use crate::{Duration, Note, Pitch, Step};

fn score() -> Score {
    let mut score = Score::new("Render", 120, 4, 4, 0, 2);
    score.parts[0].staves[0].measures[0].voices[0] = vec![
        Note::new(Pitch::new(Step::C, 4), Duration::Half),
        Note::new(Pitch::new(Step::D, 4), Duration::Half),
    ];
    score
}

fn manifest() -> OfflineRenderManifest {
    build_offline_render_manifest(
        &score(),
        &PlaybackOptions::default(),
        &OfflineRenderRequest {
            release_tail_millis: 250,
            ..Default::default()
        },
    )
    .unwrap()
}

/// A built manifest validates, and each inconsistency a host could persist is refused.
#[test]
fn manifest_validation_refuses_each_inconsistent_schedule() {
    manifest().validate().unwrap();
    type Edit = fn(&mut OfflineRenderManifest);
    let edits: [(&str, Edit); 8] = [
        ("future contract", |m| {
            m.contract_version = OFFLINE_RENDER_CONTRACT_VERSION + 1
        }),
        ("sample rate", |m| m.sample_rate_hz = 4_000),
        ("channels", |m| m.channels = 9),
        ("tail longer than render", |m| {
            m.release_tail_frames = m.duration_frames + 1
        }),
        ("missing frame event", |m| {
            m.frame_events.pop();
        }),
        ("frame end disagrees", |m| m.frame_events[0].end_frame += 1),
        ("frame event for another note", |m| {
            m.frame_events.swap(0, 1);
        }),
        ("duration disagrees with tail", |m| m.duration_frames += 1),
    ];
    for (label, edit) in edits {
        let mut edited = manifest();
        edit(&mut edited);
        assert!(
            matches!(
                edited.validate(),
                Err(crate::Error::InvalidOfflineRenderRequest)
            ),
            "{label}"
        );
    }
}

#[test]
fn render_requests_outside_the_contract_are_refused() {
    let options = PlaybackOptions::default();
    for (label, request) in [
        (
            "sample rate",
            OfflineRenderRequest {
                sample_rate_hz: 500_000,
                ..Default::default()
            },
        ),
        (
            "channels",
            OfflineRenderRequest {
                channels: 0,
                ..Default::default()
            },
        ),
        (
            "reversed range",
            OfflineRenderRequest {
                scope: OfflineRenderScope::MeasureRange { start: 1, end: 0 },
                ..Default::default()
            },
        ),
        (
            "empty selection",
            OfflineRenderRequest {
                scope: OfflineRenderScope::Selection {
                    addresses: Vec::new(),
                },
                ..Default::default()
            },
        ),
    ] {
        assert!(
            matches!(
                build_offline_render_manifest(&score(), &options, &request),
                Err(crate::Error::InvalidOfflineRenderRequest)
            ),
            "{label}"
        );
    }
    let missing_view = OfflineRenderRequest {
        view_id: Some("absent".into()),
        ..Default::default()
    };
    assert!(build_offline_render_manifest(&score(), &options, &missing_view).is_err());
}

#[test]
fn a_selection_renders_from_its_first_note_and_reports_unknown_addresses() {
    let at = |measure, note| NoteAddr {
        part: 0,
        staff: 0,
        measure,
        voice: 0,
        note,
    };
    let request = OfflineRenderRequest {
        scope: OfflineRenderScope::Selection {
            addresses: vec![at(0, 1), at(1, 5)],
        },
        ..Default::default()
    };
    let manifest =
        build_offline_render_manifest(&score(), &PlaybackOptions::default(), &request).unwrap();
    assert_eq!(manifest.events.len(), 1);
    assert_eq!(manifest.events[0].time_secs, 0.0);
    assert_eq!(manifest.frame_events[0].start_frame, 0);
    assert!(manifest.diagnostics.iter().any(|d| {
        d.kind == OfflineRenderDiagnosticKind::UnresolvedSelectionAddress
            && d.source == Some(at(1, 5))
    }));
    manifest.validate().unwrap();
}
