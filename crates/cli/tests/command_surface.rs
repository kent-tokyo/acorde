//! Runs the conversion, rendering, inspection and playback subcommands of the `acorde` binary,
//! including the requests each one must refuse.

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output};

const TUNE: &str = "X:1\nT:Tune\nC:Anon\nM:4/4\nL:1/4\nQ:1/4=96\nK:C\n\
C E G c | !trill!B G E C | F A c f | [CEG]4 | G B d g | [CEG]4 |]\n";

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("acorde-surface-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("dir");
        std::fs::write(path.join("tune.abc"), TUNE).expect("abc");
        Self(path)
    }

    fn write(&self, name: &str, data: impl AsRef<[u8]>) {
        std::fs::write(self.0.join(name), data).expect("write");
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_acorde"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .expect("runs")
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).expect("utf-8")
    }

    fn fails(&self, args: &[&str], message: &str) {
        let out = self.run(args);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{args:?} succeeded");
        assert!(error.contains(message), "{args:?}: {error}");
    }

    fn json(&self, args: &[&str]) -> Value {
        let text = self.ok(args);
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?}: {e}\n{text}"))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture(name: &str) -> String {
    format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn every_output_format_is_written_and_read_back() {
    let dir = Dir::new("convert");
    for ext in [
        "musicxml", "mxl", "mid", "abc", "mei", "mscx", "mscz", "mnx", "krn",
    ] {
        let out = format!("out.{ext}");
        dir.ok(&["convert", "tune.abc", &out]);
        let report = dir.json(&["report", &out]);
        assert!(report["score"]["parts"].is_array(), "{ext}");
        dir.ok(&["info", &out]);
        dir.ok(&["validate", &out]);
    }
    dir.ok(&["convert", "tune.abc", "out.ly"]);
    dir.ok(&["performance-midi", "tune.abc", "performed.mid"]);
    dir.ok(&[
        "performance-midi",
        "tune.abc",
        "authored.mid",
        "--authored-ornaments",
    ]);
    dir.fails(
        &["convert", "tune.abc", "out.pdf"],
        "unsupported output format",
    );
    dir.write("tune.zzz", TUNE);
    dir.fails(&["report", "tune.zzz"], "unsupported input format");
    dir.fails(&["info", "tune.zzz"], "unsupported input format");
    dir.fails(&["info", "missing.abc"], "cannot read");
}

#[test]
fn score_edits_write_the_edited_score() {
    let dir = Dir::new("edit");
    assert!(
        dir.ok(&["extract", "tune.abc", "part.musicxml", "-p", "0"])
            .contains("extracted")
    );
    dir.fails(
        &["extract", "tune.abc", "none.musicxml", "-p", "4"],
        "out of range",
    );
    assert!(
        dir.ok(&["transpose", "tune.abc", "up.musicxml", "-s", "2"])
            .contains("transposed")
    );
    assert!(
        dir.ok(&["normalize", "tune.abc", "same.musicxml"])
            .contains("normalized")
    );
    dir.ok(&["engrave-rhythm", "tune.abc", "engraved.musicxml"]);
    dir.ok(&[
        "engrave-rhythm",
        "tune.abc",
        "grouped.musicxml",
        "--three-two",
    ]);
    dir.ok(&["auto-tab", "tune.abc", "tab.musicxml"]);
    dir.ok(&["auto-tab-report", "tune.abc", "tab-report.musicxml"]);
    let position = [
        "tab-position",
        "tune.abc",
        "set.musicxml",
        "--part",
        "0",
        "--measure",
        "0",
        "--note",
        "0",
    ];
    let with = |extra: &[&'static str]| [&position[..], extra].concat();
    dir.ok(&with(&["--string", "2", "--fret", "1"]));
    dir.ok(&with(&["--clear"]));
    dir.fails(&with(&["--fret", "1"]), "--string is required");
    dir.fails(&with(&["--string", "1"]), "--fret is required");
    dir.fails(&with(&["--string", "0", "--fret", "1"]), "one-based");
    let tab = dir.json(&["tab-performance-report", "tab.musicxml", "--bpm", "90"]);
    assert!(tab.is_object() || tab.is_array());
    dir.ok(&["fingering-report", "tune.abc"]);
    dir.ok(&["fingering-report", "tune.abc", "--policy", "lowest"]);
    dir.ok(&["fingering-report", "tune.abc", "--policy", "highest"]);
    dir.fails(
        &["fingering-report", "tune.abc", "--policy", "random"],
        "unknown fingering policy",
    );
}

#[test]
fn strict_validation_accepts_only_musicxml() {
    let dir = Dir::new("strict");
    dir.ok(&["convert", "tune.abc", "ok.musicxml"]);
    dir.ok(&["convert", "tune.abc", "ok.mxl"]);
    dir.ok(&["validate", "ok.musicxml", "--strict"]);
    dir.ok(&["validate", "ok.mxl", "--strict"]);
    dir.fails(
        &["validate", "tune.abc", "--strict"],
        "--strict supports MusicXML",
    );
    let extra = std::fs::read_to_string(dir.0.join("ok.musicxml"))
        .expect("xml")
        .replacen("<part-list>", "<unheard-of/><part-list>", 1);
    dir.write("extra.musicxml", extra);
    dir.fails(
        &["validate", "extra.musicxml", "--strict"],
        "extra.musicxml",
    );
}

#[test]
fn rendering_commands_write_svg_and_reports() {
    let dir = Dir::new("render");
    let svg = |name: &str| std::fs::read_to_string(dir.0.join(name)).expect("svg");
    dir.ok(&["render", "tune.abc", "a.svg"]);
    assert!(svg("a.svg").starts_with("<svg") || svg("a.svg").contains("<svg"));
    dir.ok(&[
        "render",
        "tune.abc",
        "b.svg",
        "--width",
        "600",
        "--staff-size",
        "10",
        "--measures-per-system",
        "2",
        "--no-interactive",
        "--auto-beams",
    ]);
    dir.ok(&["preview", "tune.abc", "c.svg"]);
    dir.ok(&[
        "preview",
        "tune.abc",
        "d.svg",
        "--measures",
        "2",
        "--measures-per-system",
        "1",
        "--title",
        "--interactive",
    ]);
    assert!(svg("d.svg").contains("data-"));
    dir.fails(
        &["preview", "tune.abc", "e.svg", "--measures", "0"],
        "measures",
    );
    dir.ok(&["render-report", "tune.abc", "f.svg"]);
    dir.ok(&["render-report", "tune.abc", "g.svg", "--no-interactive"]);
    dir.ok(&["preflight", "tune.abc"]);
    dir.fails(
        &[
            "preflight",
            &fixture("render_preflight_unsupported.musicxml"),
            "--fail-on-issues",
        ],
        "preflight",
    );
    let report = dir.json(&["print-report", "tune.abc"]);
    assert!(report["layout"].is_object());
    for preset in ["letter-score", "a4-part", "letter-part"] {
        let mut args = vec!["print-report", "tune.abc", "--preset", preset];
        if preset.ends_with("part") {
            args.extend(["--part", "0"]);
        }
        dir.json(&args);
    }
    dir.json(&[
        "print-report",
        "tune.abc",
        "--title-page",
        "--running-title",
        "R",
        "--header-text",
        "H",
        "--footer-text",
        "F",
        "--page-number-in-footer",
        "--no-part-names",
        "--systems-per-page",
        "2",
        "--first-system-measures",
        "2",
        "--scale",
        "0.9",
        "--system-height-policy",
        "fixed",
        "--final-page-policy",
        "allow-single-system",
        "--notation-break-policy",
        "keep-volta-together",
        "--pickup-policy",
        "preserve",
    ]);
    dir.json(&[
        "print-report",
        "tune.abc",
        "--notation-break-policy",
        "keep-repeats-together",
        "--pickup-policy",
        "detect-first-measure",
    ]);
}

#[test]
fn playback_commands_report_and_compare_events() {
    let dir = Dir::new("playback");
    let events = dir.ok(&["playback-report", "tune.abc", "--bpm", "120"]);
    dir.write("events.json", &events);
    dir.json(&[
        "playback-report",
        "tune.abc",
        "--loop-start",
        "1",
        "--loop-end",
        "2",
        "--fermata-multiplier",
        "1.0",
    ]);
    dir.fails(
        &[
            "playback-report",
            "tune.abc",
            "--loop-start",
            "2",
            "--loop-end",
            "1",
        ],
        "must not exceed",
    );
    dir.fails(
        &["playback-report", "tune.abc", "--fermata-multiplier", "99"],
        "--fermata-multiplier",
    );
    dir.ok(&[
        "playback-compare",
        "events.json",
        "events.json",
        "--fail-on-mismatch",
    ]);
    let slow = dir.ok(&["playback-report", "tune.abc", "--bpm", "60"]);
    dir.write("slow.json", slow);
    dir.fails(
        &[
            "playback-compare",
            "events.json",
            "slow.json",
            "--fail-on-mismatch",
        ],
        "mismatch",
    );
    dir.write("bad.json", "{");
    dir.fails(
        &["playback-compare", "bad.json", "events.json"],
        "invalid playback event JSON",
    );
    dir.write("binary.json", [0xff, 0xfe, 0xfd]);
    dir.fails(&["playback-compare", "binary.json", "events.json"], "UTF-8");
    dir.fails(
        &["playback-compare", "no.json", "events.json"],
        "cannot inspect",
    );
}

#[test]
fn audio_render_writes_wav_with_each_synthesizer() {
    let dir = Dir::new("audio");
    // The basic sampler refuses ornaments it cannot play.
    dir.write("tune.abc", TUNE.replace("!trill!", ""));
    let font = fixture("UprightPianoKW-small-20190703.sf2");
    let render = |extra: &[&str]| {
        let mut args = vec!["audio-render", "tune.abc", font.as_str(), "out.wav"];
        args.extend(["--sample-rate", "22050"]);
        args.extend(extra);
        dir.ok(&args);
        assert!(
            std::fs::read(dir.0.join("out.wav"))
                .expect("wav")
                .starts_with(b"RIFF")
        );
    };
    render(&[]);
    render(&["--basic", "--channels", "1"]);
    render(&["--full-sf2"]);
    render(&[
        "--reverb",
        "0.2",
        "--realize-ornaments",
        "--normalize-peak-dbfs=-3",
    ]);
    let font = font.as_str();
    dir.fails(
        &["audio-render", "tune.abc", font, "out.mp3"],
        ".wav extension",
    );
    dir.fails(
        &[
            "audio-render",
            "tune.abc",
            font,
            "o.wav",
            "--normalize-peak-dbfs",
            "3",
        ],
        "normalize peak",
    );
    dir.fails(
        &["audio-render", "tune.abc", font, "o.wav", "--reverb", "2"],
        "reverb level",
    );
    dir.fails(
        &["audio-render", "tune.abc", "no.sf2", "o.wav"],
        "cannot inspect",
    );
    dir.write("broken.sf2", "not a soundfont");
    dir.fails(
        &["audio-render", "tune.abc", "broken.sf2", "o.wav"],
        "cannot render",
    );
}

#[test]
fn omr_commands_refuse_input_they_cannot_read() {
    let dir = Dir::new("omr");
    dir.write("page.png", "not an image");
    dir.write("report.json", "{");
    dir.fails(&["omr", "page.png", "out.xml"], ".mscz extension");
    dir.fails(
        &["omr", "page.png", "out.xml", "--draft"],
        ".mscz extension",
    );
    dir.fails(&["omr", "no.png", "out.mscz"], "cannot inspect");
    dir.fails(&["omr", "no.png", "out.mscz", "--draft"], "cannot inspect");
    dir.fails(
        &["omr", "page.png", "out.mscz", "--report", "r.json"],
        "cannot recognize",
    );
    dir.fails(
        &["omr", "page.png", "out.mscz", "--draft"],
        "cannot read the score",
    );
    dir.fails(
        &["omr-evaluate", "page.png", "tune.abc", "--report", "e.json"],
        "cannot recognize",
    );
    dir.fails(
        &["omr-apply-report", "report.json", "out.xml"],
        ".mscz extension",
    );
    dir.fails(
        &[
            "omr-apply-report",
            "report.json",
            "out.mscz",
            "--report",
            "a.json",
        ],
        "cannot parse OMR report",
    );
    for report in ["r.json", "e.json", "a.json"] {
        let text = std::fs::read_to_string(dir.0.join(report)).expect("report");
        assert!(text.contains("recognition_error"), "{report}: {text}");
    }
    assert!(!dir.0.join("out.mscz").exists());
}

/// Two measures with one whole note each, which the recognizer reads without doubts.
fn whole_note_png() -> Vec<u8> {
    let (width, height) = (240usize, 100usize);
    let mut pixels = vec![255u8; width * height];
    for y in [30, 40, 50, 60, 70] {
        pixels[y * width + 10..=y * width + 230].fill(0);
    }
    for x in [10, 120, 230] {
        for y in 30..=70 {
            pixels[y * width + x] = 0;
        }
    }
    for center in [65usize, 175] {
        for y in 52..=58usize {
            for x in center - 5..=center + 5 {
                let (dx, dy) = (x as i32 - center as i32, y as i32 - 55);
                if dx * dx * 2 + dy * dy * 5 <= 45 {
                    pixels[y * width + x] = 0;
                }
            }
        }
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width as u32, height as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("header");
    writer.write_image_data(&pixels).expect("pixels");
    drop(writer);
    bytes
}

#[test]
fn omr_commands_write_a_draft_for_a_clean_page() {
    let dir = Dir::new("omr-ok");
    dir.write("page.png", whole_note_png());
    dir.ok(&["omr", "page.png", "out.mscz", "--report", "r.json"]);
    assert!(dir.0.join("out.mscz").exists());
    dir.ok(&["omr-evaluate", "page.png", "out.mscz", "--report", "e.json"]);
    dir.fails(&["omr-evaluate", "page.png", "tune.abc"], "differs");
    dir.run(&[
        "omr",
        "page.png",
        "draft.mscz",
        "--draft",
        "--next-page",
        "page.png",
        "--report",
        "d.json",
    ]);
    let report = acorde_omr::recognize_png(&whole_note_png(), &Default::default()).expect("report");
    dir.write(
        "recognized.json",
        serde_json::to_string(&report).expect("json"),
    );
    dir.ok(&[
        "omr-apply-report",
        "recognized.json",
        "applied.mscz",
        "--report",
        "a.json",
    ]);
    dir.fails(
        &[
            "omr-apply-report",
            "recognized.json",
            "strict.mscz",
            "--minimum-confidence",
            "1.0",
        ],
        "requires review",
    );
    dir.fails(
        &[
            "omr",
            "page.png",
            "strict.mscz",
            "--minimum-confidence",
            "1.0",
        ],
        "requires review",
    );
    dir.fails(
        &[
            "omr-evaluate",
            "page.png",
            "tune.abc",
            "--minimum-confidence",
            "1.0",
        ],
        "requires review",
    );
}

#[test]
fn figured_bass_scales_and_counts_read_their_options() {
    let dir = Dir::new("music21-options");
    let line = "C3 F3:6,4 G2:7 C3";
    let mut args = vec!["realize-figured-bass", line, "--key", "C", "--limit", "2"];
    for rule in [
        "forbidIncompletePossibilities=true",
        "forbidVoiceCrossing=1",
        "forbidParallelFifths=false",
        "forbidParallelOctaves=0",
        "forbidHiddenFifths=true",
        "forbidHiddenOctaves=true",
        "forbidVoiceOverlap=true",
        "upperPartsRemainSame=false",
        "resolveDominantSeventhProperly=true",
        "resolveDiminishedSeventhProperly=true",
        "resolveAugmentedSixthProperly=true",
        "doubledRootInDim7=false",
        "applySinglePossibRulesToResolution=false",
        "restrictDoublingsInItalianA6Resolution=true",
        "upperPartsMaxSemitoneSeparation=none",
        "upperPartsMaxSemitoneSeparation=12",
        "partMovementLimits=1:4,2:5",
    ] {
        args.extend(["--rule", rule]);
    }
    dir.json(&args);
    for (rule, message) in [
        ("noEquals", "name=value"),
        ("forbidVoiceCrossing=maybe", "true or false"),
        ("upperPartsMaxSemitoneSeparation=wide", "number or none"),
        ("partMovementLimits=1", "part:semitones"),
        ("somethingElse=1", "unknown figured-bass rule"),
    ] {
        dir.fails(&["realize-figured-bass", line, "--rule", rule], message);
    }
    for attribute in [
        "name",
        "name-with-octave",
        "step",
        "octave",
        "pitch-class",
        "midi",
    ] {
        dir.json(&["count-pitches", "tune.abc", "--attribute", attribute]);
    }
    dir.fails(
        &["count-pitches", "tune.abc", "--attribute", "colour"],
        "unknown pitch attribute",
    );
    dir.json(&["count-lengths", "tune.abc"]);
    dir.json(&["most-common-rhythms", "tune.abc"]);
    dir.json(&[
        "search-melody",
        "tune.abc",
        "--pattern",
        "C E",
        "--names",
        "--encodings",
    ]);
    for direction in ["asc", "desc", "bi"] {
        dir.ok(&[
            "scale",
            "major",
            "C4",
            "--min",
            "C3",
            "--max",
            "C6",
            "--direction",
            direction,
        ]);
    }
    dir.fails(&["scale", "nope", "C4"], "unknown scale kind");
    dir.fails(&["scale", "major", "H"], "unrecognized pitch name");
    dir.json(&["derive-scale", "major", "C4", "E4", "G4"]);
    dir.json(&["realize-roman", "V65/V", "--key", "C major"]);
    dir.fails(&["realize-roman", "V", "--key", "H"], "unrecognized key");
    dir.json(&["realize-chord-symbol", "Cmaj7/E"]);
    for method in ["notes", "no-rhythm", "only-rhythm", "weighted"] {
        dir.json(&[
            "similar-melodies",
            "tune.abc",
            "tune.abc",
            "--method",
            method,
        ]);
    }
    dir.json(&[
        "segment-similarity",
        "tune.abc",
        "tune.abc",
        "--diatonic",
        "--minimum-length",
        "4",
        "--length",
        "8",
        "--overlap",
        "2",
    ]);
}

#[test]
fn quality_report_and_score_diff_answer() {
    let dir = Dir::new("quality");
    let same = dir.json(&["quality-report", "tune.abc", "tune.abc"]);
    assert_eq!(same["quality"]["score_similarity"], 100.0);
    assert_eq!(same["quality"]["playback"]["f1"], 1.0);
    let via = dir.json(&["quality-report", "tune.abc", "--via", "musicxml"]);
    assert_eq!(via["via"], "musicxml");
    assert!(via["candidate_path"].is_null());
    dir.fails(
        &["quality-report", "tune.abc"],
        "exactly one of a candidate file or --via",
    );
    dir.fails(
        &["quality-report", "tune.abc", "--via", "pdf"],
        "unsupported output format",
    );
    dir.fails(
        &[
            "quality-report",
            "tune.abc",
            "tune.abc",
            "--min-playback",
            "2",
        ],
        "between 0 and 1",
    );
    dir.write("other.abc", TUNE.replace("C E G c |", "D E G c |"));
    dir.fails(
        &[
            "quality-report",
            "tune.abc",
            "other.abc",
            "--min-notation",
            "1",
        ],
        "below the minimum: pitch",
    );
    let diff = dir.json(&["score-diff", "tune.abc", "other.abc", "--svg", "diff.svg"]);
    assert_eq!(diff["changes"].as_array().expect("changes").len(), 1);
    let svg = std::fs::read_to_string(dir.0.join("diff.svg")).expect("svg");
    assert!(svg.contains("acorde-highlight-modified"));
}
