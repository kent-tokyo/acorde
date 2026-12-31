//! Commands run end to end through the argument parser, on files in a scratch directory.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "acorde-cli-cmd-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("scratch");
        Self(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().expect("UTF-8 path").to_string()
    }

    fn write(&self, name: &str, text: &str) -> String {
        std::fs::write(self.0.join(name), text).expect("write");
        self.path(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_cli(args: &[&str]) -> Result<(), String> {
    super::tests::invoke(args)
}

fn simple() -> String {
    super::tests::fixture("simple.musicxml")
        .to_str()
        .expect("path")
        .to_string()
}

#[test]
fn a_score_survives_conversion_to_and_from_every_format() {
    let dir = Scratch::new();
    for extension in [
        "musicxml", "mxl", "mid", "abc", "mei", "mscz", "mscx", "krn", "mnx",
    ] {
        let output = dir.path(&format!("out.{extension}"));
        run_cli(&["convert", &simple(), &output]).expect(extension);
        let score = parse_score(Path::new(&output)).expect(extension);
        assert!(!score.parts.is_empty(), "{extension}");
        run_cli(&["report", &output]).expect(extension);
    }
    let lily = dir.path("out.ly");
    run_cli(&["convert", &simple(), &lily]).expect("ly");
    assert!(
        std::fs::read_to_string(&lily)
            .expect("ly")
            .contains("\\relative")
            || std::fs::read_to_string(&lily)
                .expect("ly")
                .contains("\\new")
    );
    let error = run_cli(&["convert", &simple(), &dir.path("out.zzz")]).unwrap_err();
    assert!(error.contains("zzz"), "{error}");
    let missing = run_cli(&["convert", &simple(), &dir.path("no/dir.mid")]).unwrap_err();
    assert!(missing.contains("cannot write"), "{missing}");
    let unknown = dir.write("in.zzz", "x");
    let error = run_cli(&["report", &unknown]).unwrap_err();
    assert!(error.contains("unsupported input format"), "{error}");
}

#[test]
fn text_inputs_that_are_not_utf8_are_reported_as_undecodable() {
    let dir = Scratch::new();
    for extension in ["musicxml", "abc", "mei", "mscx", "krn", "pae", "mnx"] {
        let path = dir.path(&format!("bad.{extension}"));
        std::fs::write(&path, [0xC3_u8, 0x28, 0xA0]).expect("write");
        let error = run_cli(&["info", &path]).unwrap_err();
        assert!(
            error.contains("cannot decode") || error.contains("UTF"),
            "{extension}: {error}"
        );
    }
    for extension in ["md", "bww", "capx", "nwctxt", "gp", "mscz"] {
        let path = dir.write(&format!("garbage.{extension}"), "not a score");
        assert!(run_cli(&["info", &path]).is_err(), "{extension}");
        assert!(run_cli(&["report", &path]).is_err(), "{extension}");
    }
}

#[test]
fn playback_commands_check_their_arguments() {
    let dir = Scratch::new();
    let report = |extra: &[&str]| {
        let mut args = vec!["audio-render"];
        let input = simple();
        let font = dir.path("font.sf2");
        let out = dir.path("out.wav");
        args.extend([input.as_str(), font.as_str(), out.as_str()]);
        args.extend(extra);
        run_cli(&args)
    };
    assert!(
        report(&["--reverb", "3"])
            .unwrap_err()
            .contains("reverb level")
    );
    assert!(
        report(&["--normalize-peak-dbfs=1"])
            .unwrap_err()
            .contains("normalize peak")
    );
    assert!(report(&[]).unwrap_err().contains("cannot inspect"));
    dir.write("font.sf2", "not a soundfont");
    for extra in [&[][..], &["--basic"][..], &["--full-sf2"][..]] {
        assert!(report(extra).unwrap_err().contains("cannot render WAV"));
    }
    let error = run_cli(&["audio-render", &simple(), "f.sf2", &dir.path("x.mp3")]).unwrap_err();
    assert!(error.contains(".wav"), "{error}");

    let error = run_cli(&[
        "playback-report",
        &simple(),
        "--loop-start",
        "2",
        "--loop-end",
        "1",
    ])
    .unwrap_err();
    assert!(error.contains("--loop-start"), "{error}");
    let bad = dir.write("events.json", "{");
    let error = run_cli(&["playback-compare", &bad, &bad]).unwrap_err();
    assert!(error.contains("invalid playback event JSON"), "{error}");
    let binary = dir.path("binary.json");
    std::fs::write(&binary, [0xFF_u8, 0xFE]).expect("write");
    let error = run_cli(&["playback-compare", &binary, &binary]).unwrap_err();
    assert!(error.contains("UTF-8"), "{error}");
    let one = dir.write("one.json", "[]");
    let score = parse_score(Path::new(&simple())).expect("score");
    let events = playback_report_events(&score, None, None, None, None).expect("events");
    let two = dir.write("two.json", &serde_json::to_string(&events).expect("json"));
    run_cli(&["playback-compare", &two, &two, "--fail-on-mismatch"]).expect("same");
    let error = run_cli(&["playback-compare", &two, &one, "--fail-on-mismatch"]).unwrap_err();
    assert!(error.contains("mismatch"), "{error}");
}

#[test]
fn arranging_commands_write_a_score_or_say_why_not() {
    let dir = Scratch::new();
    let out = dir.path("out.musicxml");
    let error = run_cli(&["accordion-solo", &simple(), &out, "--level", "hard"]).unwrap_err();
    assert!(error.contains("unknown level"), "{error}");
    run_cli(&[
        "accordion-solo",
        &simple(),
        &out,
        "--bass",
        "8",
        "--fingering",
    ])
    .expect("solo");
    assert!(parse_score(Path::new(&out)).is_ok());
    for command in ["performer-edition", "accordion-edition"] {
        let missing = run_cli(&[command, &simple(), &dir.path("none.json"), &out]).unwrap_err();
        assert!(missing.contains("cannot read"), "{missing}");
        let bad = dir.write("bad.json", "[1]");
        let error = run_cli(&[command, &simple(), &bad, &out]).unwrap_err();
        assert!(error.contains("request"), "{error}");
    }
    let error = run_cli(&["extract", &simple(), &out, "--part", "9"]).unwrap_err();
    assert!(error.contains("out of range"), "{error}");
}

#[test]
fn omr_inputs_are_bounded_and_need_review() {
    let dir = Scratch::new();
    let png = dir.path("page.png");
    super::tests::write_synthetic_omr_png(Path::new(&png));
    let output = dir.path("out.mscz");
    let report = dir.path("report.json");
    let error = run_cli(&["omr", &png, &dir.path("out.xml")]).unwrap_err();
    assert!(error.contains(".mscz"), "{error}");
    assert!(run_cli(&["omr", &dir.path("none.png"), &output]).is_err());
    let text = dir.write("not.png", "no");
    assert!(run_cli(&["omr", &text, &output, "--report", &report]).is_err());
    assert!(run_cli(&["omr", &text, &output, "--draft"]).is_err());
    let error = run_cli(&[
        "omr",
        &png,
        &output,
        "--beats-per-measure",
        "3",
        "--report",
        &report,
    ])
    .unwrap_err();
    assert!(error.contains("requires review"), "{error}");
    let mut config = acorde_omr::RecognitionConfig::default();
    config.time_signature.numerator = 3;
    let recognized =
        acorde_omr::recognize_png(&std::fs::read(&png).expect("png"), &config).expect("recognized");
    let report = dir.write(
        "recognized.json",
        &serde_json::to_string(&recognized).expect("json"),
    );
    let error = run_cli(&[
        "omr-apply-report",
        &report,
        &output,
        "--report",
        &dir.path("a.json"),
    ])
    .unwrap_err();
    assert!(error.contains("requires review"), "{error}");
    let bad = dir.write("bad.json", "{}");
    assert!(run_cli(&["omr-apply-report", &bad, &output]).is_err());
    assert!(run_cli(&["omr-apply-report", &dir.path("none.json"), &output]).is_err());
    let evaluation = run_cli(&[
        "omr-evaluate",
        &png,
        &simple(),
        "--report",
        &dir.path("eval.json"),
    ]);
    assert!(evaluation.is_err());
    assert!(run_cli(&["omr-evaluate", &dir.path("none.png"), &simple()]).is_err());
}

#[test]
fn music21_style_commands_reject_bad_input_by_name() {
    let line = ["realize-figured-bass", "C3 F3:6,4 G2:7 C3"];
    let rules = [
        "forbidIncompletePossibilities",
        "forbidVoiceCrossing",
        "forbidParallelFifths",
        "forbidParallelOctaves",
        "forbidHiddenFifths",
        "forbidHiddenOctaves",
        "forbidVoiceOverlap",
        "upperPartsRemainSame",
        "resolveDominantSeventhProperly",
        "resolveDiminishedSeventhProperly",
        "resolveAugmentedSixthProperly",
        "doubledRootInDim7",
        "applySinglePossibRulesToResolution",
        "restrictDoublingsInItalianA6Resolution",
    ];
    for rule in rules {
        let setting = format!("{rule}=true");
        run_cli(&[line[0], line[1], "--rule", &setting, "--limit", "1"]).expect(rule);
    }
    let error = run_cli(&[line[0], line[1], "--rule", "forbidParallelFifths"]).unwrap_err();
    assert!(error.contains("name=value"), "{error}");
    let error = run_cli(&[
        line[0],
        line[1],
        "--rule",
        "upperPartsMaxSemitoneSeparation=x",
    ])
    .unwrap_err();
    assert!(error.contains("number or none"), "{error}");
    let error = run_cli(&["realize-roman", "V", "--key", "H"]).unwrap_err();
    assert!(error.contains("unrecognized key"), "{error}");
    let error = run_cli(&["realize-roman", "??", "--key", "C"]).unwrap_err();
    assert!(error.contains("cannot read"), "{error}");
    for direction in ["asc", "desc", "bi"] {
        run_cli(&["scale", "major", "C4", "--direction", direction]).expect(direction);
    }
    let error = run_cli(&["scale", "major", "C4", "--direction", "up"]).unwrap_err();
    assert!(error.contains("asc, desc or bi"), "{error}");
    let error = run_cli(&["scale", "major", "H4"]).unwrap_err();
    assert!(error.contains("unrecognized pitch"), "{error}");
    run_cli(&["derive-scale", "major", "C4", "E4", "G4"]).expect("derive");
    assert!(run_cli(&["derive-scale", "major", "H4"]).is_err());
    let features = Scratch::new();
    let out = features.path("features.bin");
    run_cli(&["analyze-harmony", &simple(), "--features-out", &out]).expect("features");
    assert!(std::fs::read(&out).expect("features").len() > 4);
}

#[test]
fn print_and_strict_options_are_accepted_end_to_end() {
    let dir = Scratch::new();
    for preset in ["a4-score", "letter-score"] {
        run_cli(&["print-report", &simple(), "--preset", preset]).expect(preset);
    }
    for preset in ["a4-part", "letter-part"] {
        let error = run_cli(&["print-report", &simple(), "--preset", preset]).unwrap_err();
        assert!(error.contains("--part is required"), "{error}");
        run_cli(&["print-report", &simple(), "--preset", preset, "--part", "0"]).expect(preset);
    }
    run_cli(&[
        "print-report",
        &simple(),
        "--system-height-policy",
        "fixed",
        "--final-page-policy",
        "allow-single-system",
        "--notation-break-policy",
        "keep-volta-together",
        "--pickup-policy",
        "preserve",
        "--header-text",
        "H",
        "--footer-text",
        "F",
        "--running-title",
        "R",
        "--page-number-in-footer",
        "--no-part-names",
        "--title-page",
    ])
    .expect("options");
    run_cli(&[
        "print-report",
        &simple(),
        "--notation-break-policy",
        "keep-repeats-together",
        "--pickup-policy",
        "detect-first-measure",
    ])
    .expect("options");
    run_cli(&["validate", &simple(), "--strict"]).expect("strict");
    let mxl = dir.path("s.mxl");
    run_cli(&["convert", &simple(), &mxl]).expect("mxl");
    run_cli(&["validate", &mxl, "--strict"]).expect("strict mxl");
    let abc = dir.write("s.abc", "X:1\nK:C\nCDEF|\n");
    let error = run_cli(&["validate", &abc, "--strict"]).unwrap_err();
    assert!(error.contains("--strict supports"), "{error}");
    let error = run_cli(&["validate", &dir.path("none.xml"), "--strict"]).unwrap_err();
    assert!(error.contains("cannot read"), "{error}");
}

#[test]
fn audio_render_writes_wav_with_every_backend_option() {
    let dir = Scratch::new();
    let font = super::tests::fixture("UprightPianoKW-small-20190703.sf2")
        .to_string_lossy()
        .into_owned();
    let input = simple();
    let out = dir.path("out.wav");
    for extra in [
        &["--basic", "--normalize-peak-dbfs=-6"][..],
        &["--full-sf2"][..],
        &["--reverb", "0.5", "--sample-rate", "22050"][..],
        &["--sample-rate", "8000", "--realize-ornaments"][..],
    ] {
        let mut args = vec!["audio-render", input.as_str(), font.as_str(), out.as_str()];
        args.extend(extra);
        run_cli(&args).unwrap_or_else(|error| panic!("{extra:?}: {error}"));
        assert_eq!(
            &std::fs::read(&out).expect("wav")[..4],
            b"RIFF",
            "{extra:?}"
        );
    }
}
