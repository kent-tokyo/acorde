//! Runs the analysis and playback subcommands of the `acorde` binary on small scores.

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output};

const TUNE: &str = "X:1\nT:Tune\nM:4/4\nL:1/4\nK:C\n\
C E G c | B G E C | F A c f | [CEG]4 | G B d g | [CEG]4 |]\n";

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("acorde-cli-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("dir");
        std::fs::write(path.join("tune.abc"), TUNE).expect("abc");
        Self(path)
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

#[test]
fn music21_style_commands_print_json() {
    let dir = Dir::new("music21");
    for args in [
        &["search-melody", "tune.abc", "--pattern", "C E"][..],
        &[
            "search-melody",
            "tune.abc",
            "--pattern",
            "quarter quarter",
            "--rhythm",
        ],
        &[
            "search-melody",
            "tune.abc",
            "--pattern",
            "C E",
            "--names",
            "--encodings",
        ],
        &["search-melody", "tune.abc"],
        &[
            "segment-similarity",
            "tune.abc",
            "tune.abc",
            "--length",
            "8",
            "--overlap",
            "4",
            "--minimum-length",
            "2",
        ],
        &[
            "segment-similarity",
            "tune.abc",
            "tune.abc",
            "--diatonic",
            "--length",
            "8",
            "--overlap",
            "4",
        ],
        &["count-pitches", "tune.abc"],
        &[
            "count-pitches",
            "tune.abc",
            "--attribute",
            "name-with-octave",
        ],
        &["count-pitches", "tune.abc", "--attribute", "step"],
        &["count-pitches", "tune.abc", "--attribute", "octave"],
        &["count-pitches", "tune.abc", "--attribute", "pitch-class"],
        &["count-pitches", "tune.abc", "--attribute", "midi"],
        &["count-lengths", "tune.abc"],
        &["most-common-rhythms", "tune.abc"],
        &["similar-melodies", "tune.abc", "tune.abc"],
        &["realize-roman", "V65/V", "--key", "C"],
        &["realize-chord-symbol", "F#m7b5/E"],
        &[
            "realize-figured-bass",
            "C3 F3:6,4 G2:7 C3",
            "--key",
            "C",
            "--limit",
            "2",
        ],
        &["scale", "melodic_minor", "A4", "--direction", "desc"],
        &["scale", "major", "C4", "--min", "C4", "--max", "C5"],
        &["derive-scale", "major", "C", "E", "G"],
        &["analyze-melody", "tune.abc"],
        &["analyze-features", "tune.abc"],
        &["analyze-set-classes", "tune.abc"],
        &["analyze-voice-leading", "tune.abc"],
        &[
            "analyze-vertical",
            "tune.abc",
            "--infer-key",
            "--arpeggiated-bars",
        ],
        &["analyze-cadences", "tune.abc", "--infer-key"],
        &["analyze-roman", "tune.abc", "--secondary"],
        &["analyze-roman", "tune.abc", "--key", "G"],
        &["analyze-roman", "tune.abc", "--local", "1"],
        &[
            "analyze-key-profile",
            "tune.abc",
            "--window",
            "2",
            "--no-overlap",
        ],
        &["analyze-key-profile", "tune.abc", "--floating-radius", "1"],
        &["analyze-local-keys", "tune.abc", "--radius", "1"],
        &[
            "analyze-selection",
            "tune.abc",
            "--chordify",
            "--analyses",
            "summary",
        ],
        &["analyze", "tune.abc", "--rank-tied-keys"],
        &["analyze", "tune.abc", "--coverage-keys"],
        &[
            "playback-report",
            "tune.abc",
            "--bpm",
            "100",
            "--fermata-multiplier",
            "2",
        ],
        &[
            "playback-report",
            "tune.abc",
            "--loop-start",
            "0",
            "--loop-end",
            "2",
        ],
        &["tab-performance-report", "tune.abc", "--bpm", "90"],
        &["compatibility-report", "tune.abc", "tune.abc"],
    ] {
        let value = dir.json(args);
        assert!(value.is_object() || value.is_array(), "{args:?}");
    }
    assert!(
        !dir.run(&[
            "segment-similarity",
            "tune.abc",
            "tune.abc",
            "--length",
            "2",
            "--overlap",
            "4"
        ])
        .status
        .success()
    );
}

#[test]
fn readers_and_writers_of_analysis_files() {
    let dir = Dir::new("readers");
    std::fs::write(
        dir.0.join("a.rntxt"),
        "Composer: x\nTime Signature: 4/4\nm1 C: I b3 V65\nm2 I\nm3 G: IV b3 V7 b4 I\n",
    )
    .expect("rntxt");
    let value = dir.json(&["read-romantext", "a.rntxt"]);
    assert!(value.is_object() || value.is_array());
    let text = dir.ok(&["read-romantext", "a.rntxt", "--rntxt"]);
    assert!(text.contains("Time Signature"));
    assert!(
        !dir.run(&["count-pitches", "tune.abc", "--attribute", "nope"])
            .status
            .success()
    );
    std::fs::write(
        dir.0.join("h.tsv"),
        "mn\tmn_onset\ttimesig\tglobalkey\tlocalkey\tnumeral\tform\tfigbass\trelativeroot\tchord\n\
1\t0\t4/4\tC\tI\tI\t\t\t\tI\n",
    )
    .expect("tsv");
    let _ = dir.json(&["read-dcml-harmonies", "h.tsv"]);
    dir.ok(&["chordify", "tune.abc", "c.musicxml"]);
    assert!(dir.0.join("c.musicxml").exists());
    dir.ok(&[
        "performance-midi",
        "tune.abc",
        "p.mid",
        "--authored-ornaments",
    ]);
    dir.ok(&["transpose", "tune.abc", "t.abc", "--semitones", "2"]);
    dir.ok(&["extract", "tune.abc", "e.abc", "--part", "0"]);
    dir.ok(&["normalize", "tune.abc", "n.abc"]);
    let _ = dir.ok(&["export-report", "tune.abc", "x.musicxml"]);
    dir.ok(&["auto-tab", "tune.abc", "tab.musicxml"]);
    let _ = dir.ok(&["auto-tab-report", "tune.abc", "tab2.musicxml"]);
}
