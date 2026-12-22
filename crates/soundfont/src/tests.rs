use super::*;
fn event(address: &str, velocity: u8) -> PlaybackEvent {
    {
        let mut value = PlaybackEvent::default();
        value.address = Some(address.into());
        value.time_beats = 0.0;
        value.time_secs = 0.0;
        value.pitch_midi = 60;
        value.pitch_midi_cents = 6000;
        value.post_note_pause_beats = 0.0;
        value.velocity = velocity;
        value.duration_beats = 1.0;
        value.duration_secs = 1.0;
        value.part_index = 0;
        value.channel = 0;
        value.program = 0;
        value
    }
}

fn region(sample_id: u64, key_min: u8, key_max: u8) -> SampleRegion {
    SampleRegion {
        sample_id,
        start_frame: 0,
        end_frame: 1_000,
        key_min,
        key_max,
        velocity_min: 1,
        velocity_max: 127,
        root_key: 60,
        fine_tune_cents: 0,
        attenuation_db: 0.0,
        sample_rate: 44_100,
        compression: SampleCompression::Pcm16,
        loop_points: Some(SampleLoop {
            start_frame: 10,
            end_frame: 100,
        }),
        attack_secs: 0.01,
        decay_secs: 0.2,
        sustain_level: 0.8,
        release_secs: 0.3,
    }
}

#[test]
fn region_selection_prefers_narrowest_matching_zone() {
    let regions = [region(20, 0, 127), region(10, 60, 60)];
    assert_eq!(
        select_sample_region(&regions, 60, 100).map(|r| r.sample_id),
        Some(10)
    );
    assert_eq!(
        select_sample_region(&regions, 61, 100).map(|r| r.sample_id),
        Some(20)
    );
}

#[test]
fn preset_zone_selection_preserves_bank_program_and_bounds() {
    let zones = vec![
        SoundFontPresetZone::new(0, 0, region(20, 0, 127)).expect("wide zone"),
        SoundFontPresetZone::new(0, 0, region(10, 60, 60)).expect("narrow zone"),
        SoundFontPresetZone::new(1, 0, region(30, 60, 60)).expect("other bank"),
    ];
    let selected = select_preset_zone(&zones, 0, 0, 60, 100).expect("matching zone");
    assert_eq!(selected.region.sample_id, 10);
    assert_eq!(selected.region.start_frame, 0);
    assert!(select_preset_zone(&zones, 1, 0, 60, 100).is_some());
    assert!(select_preset_zone(&zones, 2, 0, 60, 100).is_none());
}

#[test]
fn sample_schedule_contains_tuning_gain_and_envelope() {
    let action = schedule_sample_note_on(7, event("n", 127), &region(3, 0, 127), 1.0)
        .expect("sample action");
    assert!(matches!(action, SampleAction::Start {
            voice_id: 7,
            sample_id: 3,
            parameters: SampleVoiceParameters { gain, playback_rate_ratio, .. },
            ..
        } if (gain - 1.0).abs() < f32::EPSILON && (playback_rate_ratio - 1.0).abs() < f32::EPSILON));
}

#[test]
fn preset_note_plan_selects_bank_program_and_key_velocity_zone() {
    let zones = vec![
        SoundFontPresetZone::new(2, 10, region(1, 0, 127)).expect("zone"),
        SoundFontPresetZone::new(2, 10, region(2, 60, 60)).expect("narrow zone"),
    ];
    let action =
        schedule_preset_note_on(9, event("preset", 100), &zones, 2, 10, 1.0).expect("preset plan");
    assert!(matches!(action, SampleAction::Start { sample_id: 2, .. }));
}

#[test]
fn layered_preset_selection_and_schedule_are_stable() {
    let zones = vec![
        SoundFontPresetZone::new(2, 10, region(20, 0, 127)).expect("wide layer"),
        SoundFontPresetZone::new(2, 10, region(10, 60, 60)).expect("narrow layer"),
    ];
    let selected = select_preset_zones(&zones, 2, 10, 60, 100);
    assert_eq!(
        selected
            .iter()
            .map(|zone| zone.region.sample_id)
            .collect::<Vec<_>>(),
        vec![10, 20]
    );
    let actions = schedule_preset_note_ons(9, event("layered", 100), &zones, 2, 10, 1.0)
        .expect("layered plan");
    assert_eq!(actions.len(), 2);
    assert!(matches!(
        actions[0],
        SampleAction::Start {
            voice_id: 9,
            sample_id: 10,
            ..
        }
    ));
    assert!(matches!(
        actions[1],
        SampleAction::Start {
            voice_id: 10,
            sample_id: 20,
            ..
        }
    ));
}

#[test]
fn materialization_inherits_preset_and_instrument_global_generators() {
    let key_range = i16::from_le_bytes([50, 70]);
    let mut tables = SfTables {
        presets: vec![SfPresetHeader {
            bank: 0,
            program: 0,
            bag_index: 0,
        }],
        preset_bags: vec![SfBag { generator_index: 0 }, SfBag { generator_index: 1 }],
        preset_generators: vec![
            SfGenerator {
                operator: 43,
                amount: key_range,
            },
            SfGenerator {
                operator: 41,
                amount: 0,
            },
        ],
        instruments: vec![SfInstrumentHeader { bag_index: 0 }],
        instrument_bags: vec![SfBag { generator_index: 0 }, SfBag { generator_index: 1 }],
        instrument_generators: vec![
            SfGenerator {
                operator: 52,
                amount: 12,
            },
            SfGenerator {
                operator: 53,
                amount: 0,
            },
        ],
        samples: vec![SfSampleHeader {
            start: 0,
            end: 1_000,
            start_loop: 10,
            end_loop: 100,
            sample_rate: 44_100,
            root_key: 60,
            sample_link: 0,
            sample_type: 1,
        }],
    };
    let (zones, diagnostics) =
        materialize_tables(&tables, SoundFontFormat::Sf2).expect("tables materialize");
    assert!(diagnostics.is_empty());
    assert_eq!(zones.len(), 1);
    assert_eq!(zones[0].region.key_min, 50);
    assert_eq!(zones[0].region.key_max, 70);
    assert_eq!(zones[0].region.fine_tune_cents, 12);
    tables.samples[0].sample_type = 8;
    let (zones, diagnostics) =
        materialize_tables(&tables, SoundFontFormat::Sf2).expect("tables materialize");
    assert!(zones.is_empty());
    assert!(matches!(
        diagnostics.as_slice(),
        [SoundFontZoneDiagnostic::UnsupportedSampleTypeAt {
            sample_id: 0,
            sample_type: 8,
            ..
        }]
    ));
}

#[test]
fn malformed_generator_tables_report_precise_nonfatal_diagnostics() {
    fn tables() -> SfTables {
        SfTables {
            presets: vec![SfPresetHeader {
                bank: 0,
                program: 3,
                bag_index: 0,
            }],
            preset_bags: vec![SfBag { generator_index: 0 }],
            preset_generators: vec![SfGenerator {
                operator: 41,
                amount: 0,
            }],
            instruments: vec![SfInstrumentHeader { bag_index: 0 }],
            instrument_bags: vec![SfBag { generator_index: 0 }],
            instrument_generators: vec![SfGenerator {
                operator: 53,
                amount: 0,
            }],
            samples: vec![SfSampleHeader {
                start: 0,
                end: 1_000,
                start_loop: 10,
                end_loop: 100,
                sample_rate: 44_100,
                root_key: 60,
                sample_link: 0,
                sample_type: 1,
            }],
        }
    }

    fn diagnosed(mut change: impl FnMut(&mut SfTables)) -> SoundFontZoneDiagnostic {
        let mut source = tables();
        change(&mut source);
        let (zones, diagnostics) =
            materialize_tables(&source, SoundFontFormat::Sf2).expect("malformed tables");
        assert!(zones.is_empty());
        let [diagnostic] = diagnostics.as_slice() else {
            panic!("expected exactly one diagnostic, got {diagnostics:?}");
        };
        diagnostic.clone()
    }

    assert!(matches!(
        diagnosed(|t| t.presets[0].bag_index = 1),
        SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "preset bag range"
    ));
    assert!(matches!(
        diagnosed(|t| t.preset_bags[0].generator_index = 2),
        SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "preset generator range"
    ));
    assert!(matches!(
        diagnosed(|t| t.preset_generators[0].amount = 9),
        SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "instrument index"
    ));
    assert!(matches!(
        diagnosed(|t| t.instruments[0].bag_index = 1),
        SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "instrument bag range"
    ));
    assert!(matches!(
        diagnosed(|t| t.instrument_bags[0].generator_index = 2),
        SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "instrument generator range"
    ));
    assert!(matches!(
        diagnosed(|t| t.instrument_generators[0].amount = 9),
        SoundFontZoneDiagnostic::MissingSampleAt { sample_id: 9, .. }
    ));
    assert!(matches!(
        diagnosed(|t| t.instrument_generators.push(SfGenerator {
            operator: 60,
            amount: 0
        })),
        SoundFontZoneDiagnostic::UnsupportedGeneratorAt { .. }
    ));
    assert!(matches!(
        diagnosed(|t| t.samples[0].end = 0),
        SoundFontZoneDiagnostic::InvalidZoneAt { ref reason, .. } if reason == "sample frame range"
    ));
}

#[test]
fn provider_diagnostics_have_stable_snapshot_order_across_legacy_and_located_forms() {
    let location = SoundFontZoneLocation {
        bank: 0,
        program: 3,
        preset_index: 0,
        preset_bag_index: Some(1),
        instrument_index: Some(0),
        instrument_bag_index: Some(1),
        generator_index: None,
    };
    let diagnostics = vec![
        SoundFontZoneDiagnostic::InvalidSampleLinkAt {
            location,
            sample_id: 1,
            linked_sample_id: 2,
            reason: "broken link".into(),
        },
        SoundFontZoneDiagnostic::UnsupportedSampleTypeAt {
            location,
            sample_id: 1,
            sample_type: 8,
        },
        SoundFontZoneDiagnostic::InvalidZoneAt {
            location,
            reason: "bad range".into(),
        },
        SoundFontZoneDiagnostic::UnsupportedGeneratorAt {
            location,
            generator: "unknown".into(),
        },
        SoundFontZoneDiagnostic::MissingSampleAt {
            location,
            sample_id: 1,
        },
        SoundFontZoneDiagnostic::InvalidZone {
            bank: 0,
            program: 3,
            reason: "legacy zone".into(),
        },
        SoundFontZoneDiagnostic::UnsupportedGenerator {
            bank: 0,
            program: 3,
            generator: "legacy generator".into(),
        },
        SoundFontZoneDiagnostic::MissingSample {
            bank: 0,
            program: 3,
            sample_id: 1,
        },
    ];
    let asset = SoundFontAsset {
        format: SoundFontFormat::Sf2,
        checksum: 42,
        provider_version: "test".into(),
        presets: vec![SoundFontPreset {
            bank: 0,
            program: 3,
            name: "Piano".into(),
        }],
    };
    let loaded = asset
        .materialize_zones([], diagnostics)
        .expect("diagnostics accepted");
    let snapshot = loaded.snapshot_for_preset(0, 3).expect("preset snapshot");
    assert!(matches!(
        snapshot.diagnostics[0],
        SoundFontZoneDiagnostic::MissingSample { .. }
    ));
    assert!(matches!(
        snapshot.diagnostics[1],
        SoundFontZoneDiagnostic::UnsupportedGenerator { .. }
    ));
    assert!(matches!(
        snapshot.diagnostics[2],
        SoundFontZoneDiagnostic::InvalidZone { .. }
    ));
    assert!(matches!(
        snapshot.diagnostics[3],
        SoundFontZoneDiagnostic::MissingSampleAt { .. }
    ));
    assert!(matches!(
        snapshot.diagnostics[4],
        SoundFontZoneDiagnostic::UnsupportedGeneratorAt { .. }
    ));
    assert!(matches!(
        snapshot.diagnostics[5],
        SoundFontZoneDiagnostic::InvalidZoneAt { .. }
    ));
    assert!(matches!(
        snapshot.diagnostics[6],
        SoundFontZoneDiagnostic::UnsupportedSampleTypeAt { .. }
    ));
    assert!(matches!(
        snapshot.diagnostics[7],
        SoundFontZoneDiagnostic::InvalidSampleLinkAt { .. }
    ));
}

#[test]
fn sample_channel_layout_resolves_mono_linked_stereo_and_sf3_single_payloads() {
    let header = |sample_type, sample_link, start| SfSampleHeader {
        start,
        end: start + 1_000,
        start_loop: start + 10,
        end_loop: start + 100,
        sample_rate: 44_100,
        root_key: 60,
        sample_link,
        sample_type,
    };
    let samples = [header(4, 1, 100), header(2, 0, 8_000)];
    assert_eq!(
        sample_channel_layout(&samples, 0, SoundFontFormat::Sf2),
        Ok(SampleChannelLayout::LinkedStereo {
            channel: StereoChannel::Left,
            linked_sample_id: 1,
        })
    );
    assert_eq!(
        sample_channel_layout(&samples, 1, SoundFontFormat::Sf2),
        Ok(SampleChannelLayout::LinkedStereo {
            channel: StereoChannel::Right,
            linked_sample_id: 0,
        })
    );
    assert_eq!(
        sample_channel_layout(&[header(0x14, 0, 100)], 0, SoundFontFormat::Sf3),
        Ok(SampleChannelLayout::Mono)
    );
}

#[test]
fn malformed_sample_layouts_return_typed_errors() {
    let header = |sample_type, sample_link| SfSampleHeader {
        start: 100,
        end: 1_100,
        start_loop: 110,
        end_loop: 200,
        sample_rate: 44_100,
        root_key: 60,
        sample_link,
        sample_type,
    };
    assert_eq!(
        sample_channel_layout(&[header(2, 9)], 0, SoundFontFormat::Sf2),
        Err(SampleLayoutError::InvalidLink {
            linked_sample_id: 9,
            reason: "linked sample index",
        })
    );
    assert_eq!(
        sample_channel_layout(&[header(8, 0)], 0, SoundFontFormat::Sf2),
        Err(SampleLayoutError::UnsupportedType { sample_type: 8 })
    );
}

#[test]
fn resolved_zone_metadata_is_owned_and_round_trips_to_region() {
    let zone = SoundFontPresetZone::with_channel_layout(
        2,
        10,
        region(7, 48, 72),
        SampleChannelLayout::LinkedStereo {
            channel: StereoChannel::Left,
            linked_sample_id: 8,
        },
    )
    .expect("zone");
    let metadata = zone.resolved_metadata();
    assert_eq!(metadata.bank, 2);
    assert_eq!(metadata.program, 10);
    assert_eq!(metadata.sample_id, 7);
    assert_eq!(metadata.key_min, 48);
    assert_eq!(metadata.key_max, 72);
    assert_eq!(metadata.decode_channels, 1);
    assert_eq!(
        metadata.channel_layout,
        SampleChannelLayout::LinkedStereo {
            channel: StereoChannel::Left,
            linked_sample_id: 8,
        }
    );
    assert_eq!(
        metadata.loop_points,
        Some(SampleLoop {
            start_frame: 10,
            end_frame: 100
        })
    );
    assert_eq!(
        metadata.sample_region().expect("validated region"),
        zone.region
    );
}

#[test]
fn resolved_zone_metadata_uses_the_same_deterministic_selection() {
    let zones = vec![
        SoundFontPresetZone::new(2, 10, region(20, 0, 127)).expect("wide zone"),
        SoundFontPresetZone::new(2, 10, region(10, 60, 60)).expect("narrow zone"),
    ];
    let metadata = resolve_preset_zone_metadata(&zones, 2, 10, 60, 100).expect("resolved metadata");
    assert_eq!(metadata.sample_id, 10);
    assert_eq!(
        metadata
            .sample_region()
            .expect("validated region")
            .sample_id,
        10
    );
    assert_eq!(
        resolve_preset_zone_metadata(&zones, 3, 10, 60, 100),
        Err(Error::InvalidSample)
    );
}

#[test]
fn decoded_sample_and_cache_are_bounded() {
    assert_eq!(
        DecodedSample::new(44_100, 2, vec![]),
        Err(Error::InvalidSample)
    );
    let mut cache = SampleCache::new(2).expect("cache");
    cache.touch(1);
    cache.touch(2);
    cache.touch(3);
    assert!(!cache.contains(1));
    assert!(cache.contains(2));
    assert_eq!(cache.len(), 2);
    // Touching a cached id moves it to the back instead of evicting another.
    cache.touch(2);
    cache.touch(4);
    assert!(cache.contains(2) && cache.contains(4) && !cache.contains(3));
    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(SampleCache::new(0).unwrap_err(), Error::InvalidConfig);
}

#[test]
fn provider_capabilities_reject_unsupported_paths_explicitly() {
    let pcm = region(1, 0, 127);
    assert_eq!(
        validate_provider_capabilities(&pcm, ProviderCapabilities::metadata_only()),
        Err(Error::UnsupportedCompression(SampleCompression::Pcm16))
    );

    let capabilities = ProviderCapabilities {
        sf2_pcm16: true,
        sf3_vorbis: false,
        synthesis: false,
    };
    assert_eq!(
        validate_provider_capabilities(&pcm, capabilities),
        Err(Error::UnsupportedProviderCapability("synthesis"))
    );

    let mut vorbis = pcm;
    vorbis.compression = SampleCompression::Vorbis;
    assert_eq!(
        validate_provider_capabilities(
            &vorbis,
            ProviderCapabilities {
                sf2_pcm16: true,
                sf3_vorbis: false,
                synthesis: true,
            }
        ),
        Err(Error::UnsupportedCompression(SampleCompression::Vorbis))
    );
}

#[test]
fn malformed_zone_data_is_rejected_with_a_typed_diagnostic() {
    let mut invalid = region(1, 60, 59);
    assert_eq!(
        validate_sample_region(&invalid),
        Err(Error::InvalidZone("key range"))
    );
    invalid = region(1, 0, 127);
    invalid.loop_points = Some(SampleLoop {
        start_frame: 20,
        end_frame: 10,
    });
    assert_eq!(
        validate_sample_region(&invalid),
        Err(Error::InvalidZone("loop points"))
    );
    assert!(validate_generator_name("keyRange").is_ok());
    assert_eq!(
        validate_generator_name("unsupportedFilterCutoff"),
        Err(Error::UnsupportedGenerator(
            "unsupportedFilterCutoff".to_string()
        ))
    );
}

#[test]
fn decodes_sf2_pcm_and_renders_a_deterministic_note() {
    let mut sf2 = b"RIFFxxxxsfbk".to_vec();
    sf2.extend(b"LIST".as_slice());
    sf2.extend(20u32.to_le_bytes());
    sf2.extend(b"sdta".as_slice());
    sf2.extend(b"smpl".as_slice());
    sf2.extend(8u32.to_le_bytes());
    for value in [1000i16, -1000, 2000, -2000] {
        sf2.extend(value.to_le_bytes());
    }
    let sample = decode_sf2_pcm16(&sf2, 1, 3, 2, 1).expect("PCM16 sample");
    assert_eq!(sample.pcm_i16, vec![-1000, 2000]);
    let mut playback_region = region(1, 0, 127);
    playback_region.attack_secs = 0.0;
    playback_region.sustain_level = 1.0;
    let action = schedule_sample_note_on(1, event("render", 127), &playback_region, 1.0)
        .expect("sample action");
    let rendered = render_sample_action(&sample, &action, 2).expect("rendered sample");
    assert_eq!(rendered, vec![-1000, 2000]);
}

#[test]
fn sample_resampling_interpolates_and_unlooped_tail_falls_silent() {
    let sample = DecodedSample {
        sample_rate: 1,
        channels: 1,
        pcm_i16: vec![1000, 3000],
    };
    let mut note = event("resample", 127);
    note.duration_secs = 3.0;
    let action = SampleAction::Start {
        voice_id: 1,
        sample_id: 1,
        event: Box::new(note),
        parameters: SampleVoiceParameters {
            playback_rate_ratio: 1.0,
            gain: 1.0,
            loop_points: None,
            attack_secs: 0.0,
            decay_secs: 0.0,
            sustain_level: 1.0,
            release_secs: 0.0,
        },
    };
    assert_eq!(
        render_sample_action(&sample, &action, 2).unwrap(),
        vec![1000, 2000, 3000, 1500, 0, 0]
    );
}

#[test]
fn sample_resampling_interpolates_across_loop_boundary() {
    let sample = DecodedSample {
        sample_rate: 1,
        channels: 1,
        pcm_i16: vec![1000, 3000],
    };
    let mut note = event("loop", 127);
    note.duration_secs = 1.5;
    let action = SampleAction::Start {
        voice_id: 1,
        sample_id: 1,
        event: Box::new(note),
        parameters: SampleVoiceParameters {
            playback_rate_ratio: 1.0,
            gain: 1.0,
            loop_points: Some(SampleLoop {
                start_frame: 0,
                end_frame: 2,
            }),
            attack_secs: 0.0,
            decay_secs: 0.0,
            sustain_level: 1.0,
            release_secs: 0.0,
        },
    };
    assert_eq!(
        render_sample_action(&sample, &action, 4).unwrap(),
        vec![1000, 1500, 2000, 2500, 3000, 2500]
    );
}

#[test]
fn region_decode_normalizes_nonzero_source_loops_before_rendering() {
    let mut sf2 = b"RIFFxxxxsfbk".to_vec();
    sf2.extend(b"LIST".as_slice());
    sf2.extend(24u32.to_le_bytes());
    sf2.extend(b"sdta");
    sf2.extend(b"smpl");
    sf2.extend(12u32.to_le_bytes());
    for value in [10i16, 20, 30, 40, 50, 60] {
        sf2.extend(value.to_le_bytes());
    }
    let mut playback_region = region(7, 0, 127);
    playback_region.start_frame = 2;
    playback_region.end_frame = 6;
    playback_region.loop_points = Some(SampleLoop {
        start_frame: 3,
        end_frame: 5,
    });
    playback_region.sample_rate = 2;
    playback_region.attack_secs = 0.0;
    playback_region.sustain_level = 1.0;

    let decoded = decode_sample_region(&sf2, playback_region.clone(), 1).expect("region decode");
    assert_eq!(decoded.sample.pcm_i16, vec![30, 40, 50, 60]);
    assert_eq!(
        decoded.loop_points,
        Some(SampleLoop {
            start_frame: 1,
            end_frame: 3,
        })
    );

    let mut scheduled = event("nonzero-region", 127);
    scheduled.duration_secs = 3.0;
    let action =
        schedule_sample_note_on(1, scheduled, &playback_region, 1.0).expect("sample action");
    let rendered = render_sample_region_action(&decoded, &action, 2).expect("region render");
    assert_eq!(rendered, vec![30, 40, 50, 40, 50, 40]);
}

#[test]
fn region_loop_must_be_inside_the_asset_frame_range() {
    let mut invalid = region(1, 0, 127);
    invalid.start_frame = 10;
    invalid.end_frame = 20;
    invalid.loop_points = Some(SampleLoop {
        start_frame: 9,
        end_frame: 15,
    });
    assert_eq!(
        validate_sample_region(&invalid),
        Err(Error::InvalidZone("loop points"))
    );
}

#[cfg(feature = "sf3-vorbis")]
#[test]
fn sf3_region_decode_uses_the_same_buffer_relative_contract() {
    let data = include_bytes!("../../../tests/fixtures/synthetic.sf3");
    let full = decode_sf3_vorbis(data, 8_000, 2).expect("SF3 fixture");
    assert!(full.frame_count() >= 3, "fixture must have three frames");
    let mut playback_region = region(8, 0, 127);
    playback_region.start_frame = 1;
    playback_region.end_frame = 3;
    playback_region.sample_rate = 8_000;
    playback_region.compression = SampleCompression::Vorbis;
    playback_region.loop_points = Some(SampleLoop {
        start_frame: 2,
        end_frame: 3,
    });

    let decoded = decode_sample_region(data, playback_region, 2).expect("SF3 region decode");
    assert_eq!(decoded.sample.frame_count(), 2);
    assert_eq!(
        decoded.loop_points,
        Some(SampleLoop {
            start_frame: 1,
            end_frame: 2,
        })
    );
}

#[test]
fn decodes_real_cc0_sf2_and_renders_non_silent_audio() {
    let data = include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2");
    let sample = decode_sf2_pcm16(data, 0, 1024, 44_100, 1).expect("CC0 SF2 fixture");
    assert_eq!(sample.sample_rate, 44_100);
    assert_eq!(sample.channels, 1);
    assert!(sample.pcm_i16.iter().any(|value| *value != 0));

    let mut playback_region = region(42, 0, 127);
    playback_region.attack_secs = 0.0;
    playback_region.sustain_level = 1.0;
    let action = schedule_sample_note_on(42, event("cc0-sf2", 127), &playback_region, 1.0)
        .expect("SF2 sample action");
    let rendered = render_sample_action(&sample, &action, 44_100).expect("SF2 render");
    assert!(!rendered.is_empty());
    assert!(rendered.iter().any(|value| *value != 0));
}

#[cfg(feature = "sf3-vorbis")]
#[test]
fn decodes_permitted_synthetic_sf3_vorbis_fixture() {
    assert_eq!(
        sf3_ogg_channels(include_bytes!("../../../tests/fixtures/synthetic.sf3"), 0),
        Some(2)
    );
    let sample = decode_sf3_vorbis(
        include_bytes!("../../../tests/fixtures/synthetic.sf3"),
        8000,
        2,
    )
    .expect("SF3 Vorbis fixture");
    assert_eq!(sample.sample_rate, 8000);
    assert_eq!(sample.channels, 2);
    assert!(!sample.pcm_i16.is_empty());
    assert!(sample.pcm_i16.iter().any(|value| *value != 0));
}

#[cfg(feature = "sf3-vorbis")]
#[test]
fn decodes_real_mit_sf3_vorbis_and_renders_non_silent_audio() {
    let data = include_bytes!("../../../tests/fixtures/FluidR3Mono_GM.sf3");
    let sample = decode_sf3_vorbis(data, 11_025, 1).expect("MIT SF3 fixture");
    assert_eq!(sample.sample_rate, 11_025);
    assert_eq!(sample.channels, 1);
    assert!(sample.pcm_i16.iter().any(|value| *value != 0));

    let mut playback_region = region(43, 0, 127);
    playback_region.attack_secs = 0.0;
    playback_region.sustain_level = 1.0;
    let action = schedule_sample_note_on(43, event("mit-sf3", 127), &playback_region, 1.0)
        .expect("SF3 sample action");
    let rendered = render_sample_action(&sample, &action, 11_025).expect("SF3 render");
    assert!(!rendered.is_empty());
    assert!(rendered.iter().any(|value| *value != 0));
}
fn sf(ogg: bool) -> Vec<u8> {
    let mut p = vec![0u8; 38 * 2];
    p[..6].copy_from_slice(b"Piano\0");
    p[20..22].copy_from_slice(&0u16.to_le_bytes());
    p[22..24].copy_from_slice(&0u16.to_le_bytes());
    p[38..42].copy_from_slice(b"EOP\0");
    let mut ph = b"phdr".to_vec();
    ph.extend((p.len() as u32).to_le_bytes());
    ph.extend(p);
    let mut list = b"LIST".to_vec();
    list.extend(((ph.len() + 4) as u32).to_le_bytes());
    list.extend(b"pdta");
    list.extend(ph);
    let mut out = b"RIFFxxxxsfbk".to_vec();
    out.extend(list);
    if ogg {
        out.extend(b"data");
        out.extend(4u32.to_le_bytes());
        out.extend(b"OggS");
    }
    out
}
#[test]
fn loads_sf2_and_preset() {
    let asset = load(&sf(false), "test").expect("fixture");
    assert_eq!(asset.format, SoundFontFormat::Sf2);
    assert_eq!(asset.preset(0, 0).expect("preset").name, "Piano");
}
#[test]
fn loads_sf3_marker() {
    assert_eq!(
        load(&sf(true), "test").expect("fixture").format,
        SoundFontFormat::Sf3
    );
}

#[test]
fn materialized_asset_returns_deterministic_bounded_preset_snapshot() {
    let asset = load(&sf(false), "provider-1").expect("fixture");
    let wide = SoundFontPresetZone::new(0, 0, region(20, 0, 127)).expect("wide zone");
    let narrow = SoundFontPresetZone::new(0, 0, region(10, 60, 60)).expect("narrow zone");
    let materialized = asset
        .materialize_zones(
            [wide, narrow],
            [SoundFontZoneDiagnostic::MissingSample {
                bank: 0,
                program: 0,
                sample_id: 99,
            }],
        )
        .expect("materialized asset");

    let snapshot = materialized.snapshot_for_preset(0, 0).expect("snapshot");
    assert_eq!(snapshot.format, SoundFontFormat::Sf2);
    assert_eq!(snapshot.provider_version, "provider-1");
    assert_eq!(snapshot.zones.len(), 2);
    assert_eq!(snapshot.zones[0].sample_id, 10);
    assert_eq!(snapshot.zones[1].sample_id, 20);
    assert_eq!(snapshot.diagnostics.len(), 1);
    assert!(matches!(
        snapshot.diagnostics[0],
        SoundFontZoneDiagnostic::MissingSample { sample_id: 99, .. }
    ));
}

#[test]
fn materialized_asset_rejects_unbounded_zone_input() {
    let asset = load(&sf(false), "test").expect("fixture");
    let zones =
        std::iter::repeat_with(|| SoundFontPresetZone::new(0, 0, region(1, 0, 127)).expect("zone"))
            .take(MAX_MATERIALIZED_ZONES + 1);
    assert_eq!(
        asset.materialize_zones(zones, []),
        Err(Error::TooManyZones(MAX_MATERIALIZED_ZONES + 1))
    );
}

#[test]
fn materialized_sf3_snapshot_preserves_provider_format_and_diagnostics() {
    let asset = load(&sf(true), "sf3-provider").expect("fixture");
    let mut sf3_region = region(44, 0, 127);
    sf3_region.compression = SampleCompression::Vorbis;
    let zone = SoundFontPresetZone::new(0, 0, sf3_region).expect("SF3 zone");
    let materialized = asset
        .materialize_zones(
            [zone],
            [SoundFontZoneDiagnostic::UnsupportedGenerator {
                bank: 0,
                program: 0,
                generator: "exclusiveClass".into(),
            }],
        )
        .expect("SF3 materialized asset");
    let snapshot = materialized.snapshot_for_preset(0, 0).expect("snapshot");
    assert_eq!(snapshot.format, SoundFontFormat::Sf3);
    assert_eq!(snapshot.provider_version, "sf3-provider");
    assert_eq!(snapshot.zones[0].compression, SampleCompression::Vorbis);
    assert!(matches!(
        snapshot.diagnostics[0],
        SoundFontZoneDiagnostic::UnsupportedGenerator { ref generator, .. }
            if generator == "exclusiveClass"
    ));
}

#[test]
fn load_materialized_reads_real_sf2_generator_tables() {
    let materialized = load_materialized(
        include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2"),
        "fixture-provider",
    )
    .expect("real SF2 materialization");
    assert_eq!(materialized.asset.format, SoundFontFormat::Sf2);
    assert!(!materialized.zones().is_empty());
    let preset = materialized.zones().first().expect("materialized zone");
    let snapshot = materialized
        .snapshot_for_preset(preset.bank, preset.program)
        .expect("preset snapshot");
    assert!(!snapshot.zones.is_empty());
    assert_eq!(snapshot.zones[0].compression, SampleCompression::Pcm16);
}

#[test]
fn load_materialized_reads_real_sf3_generator_tables() {
    let data = include_bytes!("../../../tests/fixtures/FluidR3Mono_GM.sf3");
    let materialized =
        load_materialized(data, "fixture-sf3-provider").expect("real SF3 materialization");
    assert_eq!(materialized.asset.format, SoundFontFormat::Sf3);
    assert!(!materialized.zones().is_empty());
    assert!(
        materialized
            .zones()
            .iter()
            .all(|zone| zone.region.compression == SampleCompression::Vorbis)
    );
    let zone = materialized.zones().first().expect("materialized zone");
    let snapshot = materialized
        .snapshot_for_preset(zone.bank, zone.program)
        .expect("snapshot");
    let metadata = snapshot.zones.first().expect("materialized zone");
    assert!(
        metadata.sample_id > 0,
        "fixture must exercise a non-first Ogg stream"
    );
    assert_eq!(metadata.start_frame, 0);
    #[cfg(feature = "sf3-vorbis")]
    let decoded = metadata
        .decode_sample_region(data)
        .expect("materialized SF3 decode");
    #[cfg(feature = "sf3-vorbis")]
    assert_eq!(decoded.sample.channels, metadata.decode_channels);
    #[cfg(feature = "sf3-vorbis")]
    assert!(!decoded.sample.pcm_i16.is_empty());
    #[cfg(not(feature = "sf3-vorbis"))]
    assert_eq!(
        metadata.decode_sample_region(data),
        Err(Error::UnsupportedCompression(SampleCompression::Vorbis))
    );
}

fn padded_upright_piano(total_at_least: usize) -> Vec<u8> {
    let mut data =
        include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2").to_vec();
    let pad = total_at_least.saturating_sub(data.len() + 8) + 1;
    let pad = pad + (pad & 1);
    data.extend(b"JUNK");
    data.extend((pad as u32).to_le_bytes());
    data.resize(data.len() + pad, 0);
    let riff_len = (data.len() - 8) as u32;
    data[4..8].copy_from_slice(&riff_len.to_le_bytes());
    data
}

#[test]
fn host_limit_admits_assets_above_the_default_limit() {
    let data = padded_upright_piano(MAX_ASSET_BYTES + 1);
    assert!(data.len() > MAX_ASSET_BYTES);
    assert_eq!(load(&data, "p"), Err(Error::TooLarge(data.len())));
    assert!(matches!(
        load_materialized(&data, "p"),
        Err(Error::TooLarge(n)) if n == data.len()
    ));
    let limit = 128 * 1024 * 1024;
    let asset = load_with_limit(&data, "p", limit).expect("host limit");
    assert_eq!(asset.format, SoundFontFormat::Sf2);
    let materialized =
        load_materialized_with_limit(&data, "p", limit).expect("host limit materialized");
    assert!(!materialized.zones().is_empty());
}

#[test]
fn host_limit_is_enforced_and_clamped_to_the_hard_cap() {
    let small = include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2");
    assert_eq!(
        load_with_limit(small, "p", small.len() - 1),
        Err(Error::TooLarge(small.len()))
    );
    assert!(matches!(
        load_materialized_with_limit(small, "p", small.len() - 1),
        Err(Error::TooLarge(_))
    ));
    assert!(load_with_limit(small, "p", usize::MAX).is_ok());
    // The hard cap applies even when the host asks for more.
    assert_eq!(effective_asset_limit(usize::MAX), MAX_ASSET_BYTES_HARD_CAP);
    assert_eq!(
        effective_asset_limit(MAX_ASSET_BYTES_HARD_CAP + 1),
        MAX_ASSET_BYTES_HARD_CAP
    );
    assert_eq!(effective_asset_limit(MAX_ASSET_BYTES), MAX_ASSET_BYTES);
}

#[test]
fn malformed_generator_table_reports_source_location() {
    let mut data =
        include_bytes!("../../../tests/fixtures/UprightPianoKW-small-20190703.sf2").to_vec();
    let pbag_offset = data
        .windows(4)
        .position(|chunk| chunk == b"pbag")
        .expect("pbag chunk")
        + 8;
    data[pbag_offset..pbag_offset + 2].copy_from_slice(&u16::MAX.to_le_bytes());
    let materialized = load_materialized(&data, "malformed-fixture").expect("diagnostics");
    let located = materialized
        .diagnostics()
        .iter()
        .find_map(|diagnostic| match diagnostic {
            SoundFontZoneDiagnostic::InvalidZoneAt { location, reason }
                if reason == "preset generator range" =>
            {
                Some(*location)
            }
            _ => None,
        })
        .expect("located malformed-zone diagnostic");
    assert_eq!(located.preset_index, 0);
    assert!(located.preset_bag_index.is_some());
    assert_eq!(located.bank, 0);
    assert_eq!(located.program, 0);
}

#[test]
fn lifecycle_preserves_velocity_and_sustain() {
    let mut b = PlaybackBoundary::new(PlaybackConfig {
        max_polyphony: 1,
        ..Default::default()
    })
    .expect("config");
    let actions = b.note_on(event("n", 100)).expect("note");
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::NoteOn { event, .. } if event.velocity == 100))
    );
    assert!(b.set_sustain(true, 0.1).expect("sustain").is_empty());
    assert!(b.note_off(Some("n"), 0.2).expect("off").is_empty());
    assert_eq!(b.set_sustain(false, 0.3).expect("release").len(), 1);
    // A note-on past the polyphony limit steals the oldest voice; without sustain a
    // note-off releases its voice at once.
    b.note_on(event("a", 90)).expect("note");
    let stolen = b.note_on(event("b", 90)).expect("note");
    assert!(matches!(stolen[0], Action::VoiceStolen { .. }));
    let off = b.note_off(Some("b"), 0.25).expect("off");
    assert!(matches!(off[..], [Action::NoteOff { release_secs, .. }] if release_secs == 0.25));
    assert_eq!(b.active_voice_count(), 0);
    b.cleanup();
    assert_eq!(b.active_voice_count(), 0);
}

#[test]
fn the_sample_cache_stays_within_its_limit_and_events_are_validated() {
    let mut b = PlaybackBoundary::new(PlaybackConfig {
        max_cached_samples: 2,
        ..Default::default()
    })
    .expect("config");
    for sample in [1, 2, 2, 3] {
        b.cache_sample(sample);
    }
    // Caching a sample again does not count twice, and the cache never exceeds its limit.
    assert_eq!(b.cached_sample_count(), 2);
    b.cache_sample(1);
    assert_eq!(b.cached_sample_count(), 2);
    b.cleanup();
    assert_eq!(b.cached_sample_count(), 0);
    assert!(
        PlaybackBoundary::new(PlaybackConfig {
            max_cached_samples: 0,
            ..Default::default()
        })
        .is_err()
    );
    let mut b = PlaybackBoundary::new(PlaybackConfig::default()).expect("config");
    assert!(b.note_off(Some("n"), f64::NAN).is_err());
    assert!(b.set_sustain(true, -1.0).is_err());
    assert!(b.note_on(event("n", 0)).is_err());
    assert!(b.note_off(Some("missing"), 0.1).expect("off").is_empty());
}
