#![no_main]

use std::sync::LazyLock;

use acorde_core::{
    Duration, Note, OfflineRenderManifest, OfflineRenderRequest, Pitch, PlaybackOptions, Score,
    Step, build_offline_render_manifest,
};
use acorde_soundfont::{SynthOptions, load_materialized, render_offline_wav_with_options};
use libfuzzer_sys::fuzz_target;

static SCHEDULE: LazyLock<OfflineRenderManifest> = LazyLock::new(|| {
    let mut score = Score::new("fuzz", 240, 4, 4, 0, 1);
    score.parts[0].staves[0].measures[0].voices[0] =
        vec![Note::new(Pitch::new(Step::C, 4), Duration::Quarter)];
    let mut request = OfflineRenderRequest::default();
    request.sample_rate_hz = 16_000;
    build_offline_render_manifest(&score, &PlaybackOptions::default(), &request)
        .expect("fixed schedule")
});

fuzz_target!(|input: &[u8]| {
    let _ = load_materialized(input, "fuzz");
    let _ = render_offline_wav_with_options(&SCHEDULE, input, &SynthOptions::default());
    let mut reeds = SynthOptions::default();
    reeds.free_reeds = vec![acorde_core::FreeReedVoice::new(0, acorde_core::FreeReedKind::Accordion, true, 3, true)];
    let _ = render_offline_wav_with_options(&SCHEDULE, input, &reeds);
});
