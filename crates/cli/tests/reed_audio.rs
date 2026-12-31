//! Renders free-reed instruments and crowded unisons through the SF2 synthesizer.

use acorde_core::{OfflineRenderRequest, PlaybackOptions, Score};
use acorde_soundfont::SynthOptions;

fn font() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/UprightPianoKW-small-20190703.sf2"
    ))
    .expect("font")
}

fn render(score: &Score, sound: &SynthOptions, font: &[u8]) -> Vec<u8> {
    let mut request = OfflineRenderRequest::default();
    request.sample_rate_hz = 22_050;
    request.channels = 2;
    request.release_tail_millis = 50;
    request.provider_identity = Some("acorde-rustysynth-sf2-v1".into());
    let manifest =
        acorde_core::build_offline_render_manifest(score, &PlaybackOptions::default(), &request)
            .expect("manifest");
    let mut sound = sound.clone();
    sound.swells = acorde_core::note_swells(score, &manifest.events);
    sound.free_reeds = acorde_core::free_reed_voices(score, &manifest.events);
    let (wav, _) = acorde_soundfont::render_offline_wav_with_options(&manifest, font, &sound)
        .expect("wav");
    wav
}

#[test]
fn accordions_bandoneons_and_concertinas_sound_their_reeds() {
    let font = font();
    for name in ["Accordion", "Bandoneon", "Concertina"] {
        let mut score =
            acorde_io::parse_abc("X:1\nM:4/4\nL:1/4\nQ:1/4=240\nK:C\nC,, C G c' | e'' !>!c2 G |\n")
                .expect("abc");
        score.parts[0].name = name.into();
        for high_quality in [true, false] {
            let mut sound = SynthOptions::default();
            sound.high_quality = high_quality;
            sound.unlimited_voices = high_quality;
            assert!(render(&score, &sound, &font).starts_with(b"RIFF"));
        }
    }
}

#[test]
fn many_parts_in_unison_take_spare_channels() {
    let font = font();
    let voices: String = (1..=10)
        .map(|voice| format!("V:{voice}\nC2 C2 |\n"))
        .collect();
    let score = acorde_io::parse_abc(&format!("X:1\nM:4/4\nL:1/4\nQ:1/4=240\nK:C\n{voices}"))
        .expect("abc");
    assert!(render(&score, &SynthOptions::default(), &font).starts_with(b"RIFF"));
    assert!(render(&score, &SynthOptions::dry(), &font).starts_with(b"RIFF"));
}
