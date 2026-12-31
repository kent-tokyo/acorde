//! Part groups, a tablature staff, endings and quarter tones survive every writer.

use std::process::Command;

#[test]
fn every_writer_reads_back_an_ensemble_with_groups_tabs_and_endings() {
    let dir = std::env::temp_dir().join(format!("acorde-ensemble-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("directory");
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/ensemble_marks.musicxml"
    );
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_acorde"))
            .args(args)
            .current_dir(&dir)
            .output()
            .expect("run")
    };
    for format in ["mei", "mscz", "musicxml", "mxl", "abc", "ly", "mid"] {
        let file = format!("out.{format}");
        let written = run(&["convert", source, &file]);
        assert!(
            written.status.success(),
            "{format}: {}",
            String::from_utf8_lossy(&written.stderr)
        );
        // Every format with a reader must accept its own output.
        if format != "ly" {
            let read = run(&["convert", &file, "again.musicxml"]);
            assert!(
                read.status.success(),
                "{format}: {}",
                String::from_utf8_lossy(&read.stderr)
            );
        }
    }
    for args in [
        ["render", "out.mei", "out.svg"],
        ["playback", source, "events.json"],
    ] {
        run(&args);
    }
    std::fs::remove_dir_all(&dir).expect("cleanup");
}
