//! Drives `acorde mcp` over real stdio with a licensed fixture and checks each tool against the
//! underlying Acorde APIs, plus rejection of out-of-scope requests.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const FIXTURE: &str = "openscore_lieder_aloha_oe.mxl";
const MSCX_FIXTURE: &str = "openscore_lieder_aloha_oe.mscx";
const READ_ONLY_TOOLS: &[&str] = &[
    "analyze_score",
    "compare_scores",
    "compatibility_report",
    "explain_passage",
    "import_report",
    "open_session",
    "preview_edit",
    "read_measures",
    "render_svg_preview",
    "score_info",
    "session_diff",
    "validate_score",
];
const EDIT_TOOLS: &[&str] = &[
    "apply_edit",
    "close_session",
    "redo_edit",
    "undo_edit",
    "write_score",
];

fn scratch_root(name: &str) -> (PathBuf, PathBuf) {
    let scratch = std::env::temp_dir().join(format!("acorde-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let root = scratch.join("root");
    std::fs::create_dir_all(&root).expect("root");
    std::fs::copy(fixtures().join(FIXTURE), root.join(FIXTURE)).expect("copy fixture");
    (scratch, root)
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Client {
    fn start(root: &std::path::Path) -> Self {
        Self::start_with(root, &[])
    }

    fn start_with(root: &std::path::Path, extra: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_acorde"))
            .arg("mcp")
            .arg("--root")
            .arg(root)
            .args(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn acorde mcp");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        let mut client = Self {
            child,
            stdin: Some(stdin),
            stdout,
            next_id: 0,
        };
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": { "name": "acorde-test", "version": "0" }
            }),
        );
        assert_eq!(init["result"]["serverInfo"]["name"], "acorde", "{init}");
        assert!(
            init["result"]["instructions"]
                .as_str()
                .is_some_and(|text| text.contains("read_measures")),
            "{init}"
        );
        client.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        client
    }

    fn send(&mut self, message: Value) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        writeln!(stdin, "{message}").expect("write request");
        stdin.flush().expect("flush");
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let mut line = String::new();
            assert!(
                self.stdout.read_line(&mut line).expect("read") > 0,
                "server closed stdout"
            );
            let message: Value = serde_json::from_str(&line).expect("stdout is JSON-RPC only");
            if message["id"] == json!(id) {
                return message;
            }
        }
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let response = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        );
        response["result"].clone()
    }
}

impl Drop for Client {
    /// Closes stdin so the server shuts down on end of input, the way a real
    /// MCP client ends a session, and kills it only if it does not exit.
    /// A clean exit also lets coverage builds write the server's profile.
    fn drop(&mut self) {
        drop(self.stdin.take());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn ok(result: &Value) -> &Value {
    assert_eq!(result["isError"], json!(false), "{result}");
    &result["structuredContent"]
}

fn error_text(result: &Value) -> String {
    assert_eq!(result["isError"], json!(true), "{result}");
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn tools_match_underlying_apis() {
    let data = std::fs::read(fixtures().join(FIXTURE)).expect("fixture");
    let import = acorde_io::parse_mxl_with_report(&data).expect("fixture imports");
    let mut client = Client::start(&fixtures());

    let tools = client.request("tools/list", json!({}));
    let mut names: Vec<_> = tools["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| {
            let name = tool["name"].as_str().expect("name").to_string();
            let read_only = READ_ONLY_TOOLS.contains(&name.as_str());
            assert_eq!(
                tool["annotations"]["readOnlyHint"],
                json!(read_only),
                "{tool}"
            );
            name
        })
        .collect();
    names.sort();
    let mut expected: Vec<_> = READ_ONLY_TOOLS.iter().chain(EDIT_TOOLS).copied().collect();
    expected.sort();
    assert_eq!(names, expected);

    let info = client.call("score_info", json!({ "path": FIXTURE }));
    assert_eq!(
        ok(&info)["statistics"],
        serde_json::to_value(import.score.statistics()).expect("stats")
    );
    assert_eq!(ok(&info)["title"], json!(import.score.metadata.title));

    let validation = client.call("validate_score", json!({ "path": FIXTURE }));
    assert_eq!(
        *ok(&validation),
        serde_json::to_value(acorde_core::validate(&import.score)).expect("validation")
    );

    let report = client.call("import_report", json!({ "path": FIXTURE }));
    let report = ok(&report);
    assert_eq!(report["format"], json!(import.format));
    assert_eq!(report["loss_count"], json!(import.loss_count()));
    assert_eq!(
        report["diagnostics"],
        serde_json::to_value(&import.diagnostics).expect("diagnostics")
    );
    assert!(report.get("score").is_none(), "score must not be returned");

    let explained = client.call(
        "explain_passage",
        json!({ "path": FIXTURE, "start_measure": 0, "end_measure": 3 }),
    );
    let claims = ok(&explained)["claims"].as_array().expect("claims").clone();
    let evidence = claims[0]["evidence"].clone();
    assert!(!evidence.as_array().expect("evidence").is_empty());
    let highlighted = client.call(
        "render_svg_preview",
        json!({ "path": FIXTURE, "highlights": evidence }),
    );
    assert!(
        ok(&highlighted)["svg"]
            .as_str()
            .is_some_and(|svg| svg.contains("acorde-highlight-focus"))
    );
    let compared = client.call(
        "compare_scores",
        json!({ "source": FIXTURE, "candidate": FIXTURE }),
    );
    assert_eq!(ok(&compared)["distance"]["similarity"], json!(100.0));

    let compat = client.call(
        "compatibility_report",
        json!({ "source": FIXTURE, "candidate": MSCX_FIXTURE }),
    );
    let cli = Command::new(env!("CARGO_BIN_EXE_acorde"))
        .arg("compatibility-report")
        .arg(fixtures().join(FIXTURE).canonicalize().expect("source"))
        .arg(
            fixtures()
                .join(MSCX_FIXTURE)
                .canonicalize()
                .expect("candidate"),
        )
        .output()
        .expect("run compatibility-report");
    assert!(cli.status.success());
    let mut cli: Value = serde_json::from_slice(&cli.stdout).expect("CLI JSON");
    let mut compat = ok(&compat).clone();
    // Imported note ids are fresh UUIDs per parse, so diff entries differ in ids between any
    // two runs; compare their count and everything else exactly.
    let changes = |report: &mut Value| report["changes"].take().as_array().map(Vec::len);
    assert_eq!(changes(&mut compat), changes(&mut cli));
    assert_eq!(compat, cli);

    let preview = client.call(
        "render_svg_preview",
        json!({ "path": FIXTURE, "width": 1_000_000.0, "measures_per_system": 0 }),
    );
    let preview = ok(&preview);
    let options = acorde_render_svg::SvgRenderOptions {
        width: 4000.0,
        staff_size: 24.0,
        measures_per_system: 1,
        interactive: false,
    };
    let expected = acorde_render_svg::render_svg(&import.score, &options).expect("svg");
    assert_eq!(preview["svg"], json!(expected));
    assert_eq!(preview["width"], json!(4000.0));
}

#[test]
fn rejects_out_of_scope_requests_without_writing() {
    let (scratch, root) = scratch_root("reject");
    std::fs::write(scratch.join("outside.musicxml"), "<score-partwise/>").expect("outside");
    std::fs::write(root.join("notes.txt"), "not a score").expect("txt");
    std::fs::File::create(root.join("huge.musicxml"))
        .and_then(|file| file.set_len(64 * 1024 * 1024 + 1))
        .expect("sparse oversized file");
    #[cfg(unix)]
    std::os::unix::fs::symlink(scratch.join("outside.musicxml"), root.join("link.musicxml"))
        .expect("symlink");
    let before = std::fs::read(root.join(FIXTURE)).expect("fixture");

    let mut client = Client::start(&root);
    let outside = scratch.join("outside.musicxml");
    let cases = [
        ("../outside.musicxml", "outside the configured roots"),
        (
            outside.to_str().expect("utf-8 path"),
            "outside the configured roots",
        ),
        ("link.musicxml", "outside the configured roots"),
        ("missing.musicxml", "does not exist"),
        (".", "not a regular file"),
        ("notes.txt", "unsupported input format"),
        ("huge.musicxml", "the limit is"),
    ];
    for (path, expected) in cases {
        if path == "link.musicxml" && !cfg!(unix) {
            continue;
        }
        let message = error_text(&client.call("validate_score", json!({ "path": path })));
        assert!(message.contains(expected), "{path}: {message}");
    }
    let preview = client.call(
        "render_svg_preview",
        json!({ "path": "../outside.musicxml" }),
    );
    assert!(error_text(&preview).contains("outside the configured roots"));

    let session = client.call("open_session", json!({ "path": FIXTURE }));
    let session_id = ok(&session)["session_id"].clone();
    let write = client.call(
        "write_score",
        json!({ "session_id": session_id, "output": "out.musicxml" }),
    );
    assert!(error_text(&write).contains("--allow-write"));

    drop(client);
    assert_eq!(std::fs::read(root.join(FIXTURE)).expect("fixture"), before);
    let mut entries: Vec<_> = std::fs::read_dir(&root)
        .expect("root listing")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .into_string()
                .expect("name")
        })
        .collect();
    entries.sort();
    let mut expected = vec![FIXTURE, "huge.musicxml", "notes.txt"];
    if cfg!(unix) {
        expected.push("link.musicxml");
    }
    expected.sort();
    assert_eq!(entries, expected, "no files may be created");
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn refuses_to_start_without_a_valid_root() {
    let output = Command::new(env!("CARGO_BIN_EXE_acorde"))
        .args(["mcp", "--root", "/definitely/not/a/real/acorde/root"])
        .stdin(Stdio::null())
        .output()
        .expect("run");
    assert!(!output.status.success());
    assert!(
        output.stdout.is_empty(),
        "stdout is reserved for protocol messages"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot resolve root"));
}

#[test]
fn reviewed_editing_with_undo_redo_and_bounded_writes() {
    let (scratch, root) = scratch_root("edit");
    let before = std::fs::read(root.join(FIXTURE)).expect("fixture");
    let source = acorde_io::parse_mxl(&before).expect("fixture imports");
    let mut client = Client::start_with(&root, &["--allow-write"]);

    let opened = client.call("open_session", json!({ "path": FIXTURE }));
    let session = ok(&opened)["session_id"].clone();
    let tempo = json!({ "type": "set_tempo", "bpm": 97 });
    let mut expected = acorde_core::ScoreEngine::new();
    expected.replace_score(source.clone());
    expected
        .apply(serde_json::from_value(tempo.clone()).expect("command"))
        .expect("apply");
    let expected_changes =
        serde_json::to_value(acorde_core::diff(&source, &expected.score)).expect("diff");
    assert_ne!(expected_changes, json!([]));

    for rejected in [
        json!({ "type": "new_score" }),
        json!({ "type": "paste_voice" }),
        json!({ "type": "batch", "commands": [{ "type": "new_score" }] }),
    ] {
        let message = error_text(&client.call(
            "preview_edit",
            json!({ "session_id": session, "command": rejected }),
        ));
        assert!(message.contains("is not exposed"), "{message}");
    }
    let message = error_text(&client.call(
        "preview_edit",
        json!({ "session_id": session, "command": { "type": "set_tempo" } }),
    ));
    assert!(message.contains("invalid set_tempo"), "{message}");

    // A preview reports the diff but does not change the session.
    let preview = client.call(
        "preview_edit",
        json!({ "session_id": session, "command": tempo }),
    );
    let proposal = ok(&preview)["proposal_id"].clone();
    assert_eq!(ok(&preview)["changes"], expected_changes);
    assert_eq!(ok(&preview)["valid"], json!(true));
    let diff = client.call("session_diff", json!({ "session_id": session }));
    assert_eq!(ok(&diff)["changes"], json!([]));

    let wrong = client.call(
        "apply_edit",
        json!({ "session_id": session, "proposal_id": "p999" }),
    );
    assert!(error_text(&wrong).contains("not the current proposal"));
    let applied = client.call(
        "apply_edit",
        json!({ "session_id": session, "proposal_id": proposal }),
    );
    assert_eq!(ok(&applied)["changes"], expected_changes);
    assert_eq!(ok(&applied)["undo_label"], json!("Set Tempo"));
    let again = client.call(
        "apply_edit",
        json!({ "session_id": session, "proposal_id": proposal }),
    );
    assert!(error_text(&again).contains("not the current proposal"));

    let undone = client.call("undo_edit", json!({ "session_id": session }));
    assert_eq!(ok(&undone)["redo_label"], json!("Set Tempo"));
    let diff = client.call("session_diff", json!({ "session_id": session }));
    assert_eq!(ok(&diff)["changes"], json!([]));
    client.call("redo_edit", json!({ "session_id": session }));
    let diff = client.call("session_diff", json!({ "session_id": session }));
    assert_eq!(ok(&diff)["changes"], expected_changes);

    // A proposal is invalidated by a later undo/redo.
    let stale = client.call(
        "preview_edit",
        json!({ "session_id": session, "command": { "type": "set_tempo", "bpm": 60 } }),
    );
    let stale_id = ok(&stale)["proposal_id"].clone();
    client.call("undo_edit", json!({ "session_id": session }));
    let stale = client.call(
        "apply_edit",
        json!({ "session_id": session, "proposal_id": stale_id }),
    );
    assert!(error_text(&stale).contains("not the current proposal"));
    client.call("redo_edit", json!({ "session_id": session }));

    for (output, expected) in [
        (FIXTURE, "already exists"),
        ("../escape.musicxml", "outside the configured roots"),
        ("missing/out.musicxml", "does not exist"),
        ("out.txt", "unsupported output format"),
    ] {
        let message = error_text(&client.call(
            "write_score",
            json!({ "session_id": session, "output": output }),
        ));
        assert!(message.contains(expected), "{output}: {message}");
    }
    let source_overwrite = client.call(
        "write_score",
        json!({ "session_id": session, "output": FIXTURE, "overwrite": true }),
    );
    assert!(error_text(&source_overwrite).contains("source file"));

    let written = client.call(
        "write_score",
        json!({ "session_id": session, "output": "edited.musicxml" }),
    );
    let reference = acorde_io::serialize_musicxml_with_report(&expected.score).expect("serialize");
    assert_eq!(ok(&written)["format"], json!(reference.format));
    // The fixture opens with a tempo mark, so the edited default tempo is a reported loss.
    assert!(
        ok(&written)["diagnostics"]
            .as_array()
            .expect("diagnostics")
            .iter()
            .any(|d| d["code"] == "musicxml.export-shadowed-default-tempo"
                && d["preserved_value"] == "97"),
        "{written}"
    );
    assert_eq!(
        ok(&written)["diagnostics"],
        serde_json::to_value(&reference.diagnostics).expect("diagnostics")
    );
    // Part/note ids are fresh UUIDs per import, so compare the written file semantically.
    let written_file = std::fs::read_to_string(root.join("edited.musicxml")).expect("written");
    let reopened = acorde_io::parse_musicxml(&written_file).expect("written file parses");
    let reference = acorde_io::parse_musicxml(&reference.output).expect("reference parses");
    assert!(acorde_core::diff(&reference, &reopened).is_empty());

    let again = client.call(
        "write_score",
        json!({ "session_id": session, "output": "edited.musicxml" }),
    );
    assert!(error_text(&again).contains("already exists"));
    let replaced = client.call(
        "write_score",
        json!({ "session_id": session, "output": "edited.musicxml", "overwrite": true }),
    );
    ok(&replaced);

    let closed = client.call("close_session", json!({ "session_id": session }));
    ok(&closed);
    let gone = client.call("session_diff", json!({ "session_id": session }));
    assert!(error_text(&gone).contains("unknown session"));

    drop(client);
    assert_eq!(
        std::fs::read(root.join(FIXTURE)).expect("fixture"),
        before,
        "the source file must never change"
    );
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn documented_edit_command_shapes_are_accepted() {
    let mut client = Client::start(&fixtures());
    let opened = client.call("open_session", json!({ "path": FIXTURE }));
    let session = ok(&opened)["session_id"].clone();
    let measures = ok(&opened)["statistics"]["measure_count"].clone();
    let note = json!({ "part_index": 0, "staff_index": 0, "measure_index": 6, "voice": 0, "note_index": 0 });
    let with_note = |extra: Value| {
        let mut command = note.clone();
        command
            .as_object_mut()
            .expect("object")
            .extend(extra.as_object().expect("object").clone());
        command
    };
    let commands = [
        json!({ "type": "set_metadata", "title": "Edited" }),
        json!({ "type": "set_tempo", "bpm": 90 }),
        json!({ "type": "set_tempo_at_measure", "measure_index": 0, "bpm": 72 }),
        json!({ "type": "set_tempo_at_measure", "measure_index": 0, "bpm": null }),
        json!({ "type": "set_key_signature", "fifths": 2 }),
        json!({ "type": "set_time_signature", "numerator": 3, "denominator": 4 }),
        json!({ "type": "set_part_name", "part_index": 0, "name": "Solo", "short_name": "S." }),
        with_note(json!({ "type": "set_dynamic", "dynamic": "Mf" })),
        with_note(json!({ "type": "set_dynamic", "dynamic": null })),
        json!({ "type": "transpose_staff_region", "part_index": 0, "staff_index": 0,
                "start_measure": 0, "end_measure": 2, "semitones": 2, "target": "written" }),
        json!({ "type": "transpose_staff_region", "part_index": 0, "staff_index": 0,
                "start_measure": 0, "end_measure": measures, "semitones": -1, "target": "concert" }),
        json!({ "type": "add_measure", "after_index": 0 }),
        json!({ "type": "delete_measure", "measure_index": 1 }),
        json!({ "type": "set_voice_notes", "part_index": 0, "staff_index": 0, "measure_index": 6,
                "voice": 1, "notes": ["r/1"] }),
        json!({ "type": "add_note", "part_index": 0, "staff_index": 0, "measure_index": 6,
                "voice": 0, "position": 0, "pitch": "G4", "duration": "8" }),
        json!({ "type": "add_note", "part_index": 0, "staff_index": 0, "measure_index": 6,
                "voice": 0, "position": 0, "duration": "quarter", "dot_count": 1 }),
        with_note(json!({ "type": "add_pitch", "pitch": "Bb4" })),
        with_note(json!({ "type": "set_duration", "duration": "Half" })),
        with_note(json!({ "type": "delete_note" })),
        with_note(json!({ "type": "toggle_tie" })),
        with_note(json!({ "type": "toggle_articulation", "articulation": "Staccato" })),
        json!({ "type": "toggle_slur",
                "start": { "part": 0, "staff": 0, "measure": 6, "voice": 0, "note": 0 },
                "end": { "part": 0, "staff": 0, "measure": 6, "voice": 0, "note": 1 } }),
        with_note(json!({ "type": "set_chord_symbol",
                          "chord": { "root": "F#", "kind": "minor-seventh", "bass": null } })),
        with_note(json!({ "type": "set_chord_symbol", "chord": null })),
        with_note(json!({ "type": "set_lyric", "lyric": { "text": "la", "syllabic": "single" } })),
        json!({ "type": "set_clef", "part_index": 0, "staff_index": 0, "clef": "Bass" }),
        json!({ "type": "set_barline", "measure_index": 3, "side": "right", "barline": "Double" }),
        json!({ "type": "set_rehearsal_mark", "measure_index": 0, "text": "A" }),
        json!({ "type": "batch", "label": "Two edits", "commands": [
            { "type": "set_tempo", "bpm": 80 },
            { "type": "set_rehearsal_mark", "measure_index": 1, "text": "B" },
        ] }),
    ];
    let mut covered: Vec<_> = commands
        .iter()
        .map(|command| command["type"].as_str().expect("type").to_string())
        .collect();
    covered.sort();
    covered.dedup();
    let open_list = ok(&opened)["edit_commands"]
        .as_array()
        .expect("list")
        .clone();
    let mut exposed: Vec<_> = open_list
        .iter()
        .map(|kind| kind.as_str().expect("kind").to_string())
        .collect();
    exposed.sort();
    assert_eq!(
        covered, exposed,
        "every exposed command has a documented example"
    );
    let commands_len = commands.len();
    let mut accepted = 0;
    for command in commands {
        let preview = client.call(
            "preview_edit",
            json!({ "session_id": session, "command": command }),
        );
        // The engine may still reject a well-formed command for this score: here only the 3/4
        // meter, which breaks the existing bars. A shape or allowlist error is always a failure.
        let text = preview["content"][0]["text"].as_str().unwrap_or_default();
        assert!(
            !text.contains("invalid ") && !text.contains("not exposed"),
            "{command}: {text}"
        );
        if preview["isError"] == json!(false) {
            accepted += 1;
        }
    }
    assert!(
        accepted == commands_len - 1,
        "{accepted}/{commands_len} previews succeeded"
    );
}

#[test]
fn llm_reads_and_rewrites_notes_with_tokens() {
    let mut client = Client::start(&fixtures());
    let opened = client.call("open_session", json!({ "path": FIXTURE }));
    let session = ok(&opened)["session_id"].clone();

    let file = client.call(
        "read_measures",
        json!({ "path": FIXTURE, "start_measure": 6, "end_measure": 8 }),
    );
    let read = client.call(
        "read_measures",
        json!({ "session_id": session, "start_measure": 6, "end_measure": 8 }),
    );
    let tokens_of = |value: &Value, measure: usize| -> Vec<String> {
        value["measures"][measure]["staves"][0]["voices"][0]["notes"]
            .as_array()
            .expect("notes")
            .iter()
            .map(|n| n["token"].as_str().expect("token").to_string())
            .collect()
    };
    assert_eq!(tokens_of(ok(&file), 0), tokens_of(ok(&read), 0));
    assert_eq!(ok(&read)["measures"].as_array().map(Vec::len), Some(2));
    assert_eq!(ok(&read)["measures"][0]["measure_index"], json!(6));
    let tokens = tokens_of(ok(&read), 0);
    assert!(tokens.len() > 1, "{tokens:?}");

    for (arguments, expected) in [
        (
            json!({ "session_id": session, "path": FIXTURE }),
            "exactly one",
        ),
        (json!({}), "exactly one"),
        (
            json!({ "session_id": session, "start_measure": 0, "end_measure": 40 }),
            "at most 32",
        ),
        (
            json!({ "session_id": session, "start_measure": 100000 }),
            "empty measure range",
        ),
        (
            json!({ "session_id": session, "part_index": 99 }),
            "out of range",
        ),
    ] {
        let message = error_text(&client.call("read_measures", arguments.clone()));
        assert!(message.contains(expected), "{arguments}: {message}");
    }

    // Reordering a bar's notes keeps its length, so the rewrite is valid and reads back exactly.
    let mut reversed = tokens.clone();
    reversed.reverse();
    let rewrite = json!({ "type": "set_voice_notes", "part_index": 0, "staff_index": 0,
                          "measure_index": 6, "voice": 0, "notes": reversed });
    let preview = client.call(
        "preview_edit",
        json!({ "session_id": session, "command": rewrite }),
    );
    assert_eq!(ok(&preview)["valid"], json!(true), "{preview}");
    let applied = client.call(
        "apply_edit",
        json!({ "session_id": session, "proposal_id": ok(&preview)["proposal_id"] }),
    );
    ok(&applied);
    let after = client.call(
        "read_measures",
        json!({ "session_id": session, "start_measure": 6, "end_measure": 7 }),
    );
    assert_eq!(tokens_of(ok(&after), 0), reversed);

    // An underfull bar is a warning; the engine rejects an overfull bar outright.
    let short = json!({ "type": "set_voice_notes", "part_index": 0, "staff_index": 0,
                        "measure_index": 6, "voice": 0, "notes": ["C4/16"] });
    let preview = client.call(
        "preview_edit",
        json!({ "session_id": session, "command": short }),
    );
    assert_eq!(ok(&preview)["valid"], json!(true), "{preview}");
    assert_ne!(
        ok(&preview)["validation"]["warnings"],
        json!([]),
        "{preview}"
    );
    let long = json!({ "type": "set_voice_notes", "part_index": 0, "staff_index": 0,
                       "measure_index": 6, "voice": 0, "notes": ["C4/1", "D4/4"] });
    let message = error_text(&client.call(
        "preview_edit",
        json!({ "session_id": session, "command": long }),
    ));
    assert!(message.contains("rejected"), "{message}");

    for (notes, expected) in [
        (json!(["C4"]), "invalid note"),
        (json!(["H4/4"]), "invalid pitch"),
    ] {
        let message = error_text(&client.call(
            "preview_edit",
            json!({ "session_id": session, "command": { "type": "set_voice_notes",
                "part_index": 0, "staff_index": 0, "measure_index": 6, "voice": 0, "notes": notes } }),
        ));
        assert!(message.contains(expected), "{message}");
    }

    // A batch is one undo step, and later steps see earlier ones (note indices shift).
    let batch = json!({ "type": "batch", "label": "Trim", "commands": [
        { "type": "delete_note", "part_index": 0, "staff_index": 0, "measure_index": 7, "voice": 0, "note_index": 0 },
        { "type": "set_rehearsal_mark", "measure_index": 7, "text": "B" },
    ] });
    let preview = client.call(
        "preview_edit",
        json!({ "session_id": session, "command": batch }),
    );
    let applied = client.call(
        "apply_edit",
        json!({ "session_id": session, "proposal_id": ok(&preview)["proposal_id"] }),
    );
    assert_eq!(ok(&applied)["undo_label"], json!("Trim"), "{applied}");
    let mark = client.call(
        "read_measures",
        json!({ "session_id": session, "start_measure": 7, "end_measure": 8 }),
    );
    assert_eq!(ok(&mark)["measures"][0]["rehearsal"], json!("B"));
    client.call("undo_edit", json!({ "session_id": session }));
    let mark = client.call(
        "read_measures",
        json!({ "session_id": session, "start_measure": 7, "end_measure": 8 }),
    );
    assert_eq!(ok(&mark)["measures"][0].get("rehearsal"), None);
    assert_eq!(tokens_of(ok(&mark), 0), tokens_of(ok(&file), 1));

    let message = error_text(&client.call(
        "preview_edit",
        json!({ "session_id": session, "command": { "type": "batch", "commands": [
            { "type": "batch", "commands": [] }] } }),
    ));
    assert!(message.contains("cannot be nested"), "{message}");

    // Analysis and preview see the session's edited score.
    let summary = client.call("analyze_score", json!({ "session_id": session }));
    assert!(ok(&summary)["key_estimates"].is_array(), "{summary}");
    let roman = client.call(
        "analyze_score",
        json!({ "path": FIXTURE, "kind": "roman_numerals", "key": "G major" }),
    );
    assert!(ok(&roman)["roman_numerals"].is_array());
    let cadences = client.call(
        "analyze_score",
        json!({ "session_id": session, "kind": "cadences" }),
    );
    assert!(ok(&cadences)["phrase_cadences"].is_array());
    let learned = cfg!(feature = "learned-models").then_some("learned_cadences");
    for kind in learned
        .into_iter()
        .chain(["local_keys", "set_classes", "melody", "voice_leading"])
    {
        let result = client.call(
            "analyze_score",
            json!({ "path": FIXTURE, "kind": kind, "parts": [0], "voices": [0],
                    "start_measure": 0, "end_measure": 1, "chordify": kind == "set_classes" }),
        );
        assert!(ok(&result)[kind].is_array(), "{kind}: {result}");
    }
    let message =
        error_text(&client.call("analyze_score", json!({ "path": FIXTURE, "parts": [9] })));
    assert!(message.contains("no part 9"), "{message}");
    let message =
        error_text(&client.call("analyze_score", json!({ "path": FIXTURE, "kind": "fugue" })));
    assert!(message.contains("unknown analysis kind"));
    let message = error_text(&client.call(
        "analyze_score",
        json!({ "path": FIXTURE, "kind": "roman_numerals", "key": "Q major" }),
    ));
    assert!(message.contains("unrecognized key"));
    let svg = client.call("render_svg_preview", json!({ "session_id": session }));
    assert!(ok(&svg)["svg"].as_str().expect("svg").starts_with("<svg"));
}

#[test]
fn every_analysis_kind_edit_and_refusal_answers() {
    let (scratch, root) = scratch_root("surface");
    let mut client = Client::start_with(&root, &["--allow-write"]);
    for kind in [
        "summary",
        "roman_numerals",
        "cadences",
        "local_keys",
        "set_classes",
        "melody",
        "voice_leading",
        "harmony",
        "learned_cadences",
    ] {
        let result = client.call(
            "analyze_score",
            json!({ "path": FIXTURE, "kind": kind, "start_measure": 0, "end_measure": 3, "chordify": kind == "melody" }),
        );
        assert!(result["isError"].is_boolean(), "{result}");
    }
    let keyed = client.call(
        "analyze_score",
        json!({ "path": FIXTURE, "kind": "roman_numerals", "key": "C major", "parts": [0] }),
    );
    ok(&keyed);
    for bad in [
        json!({ "path": FIXTURE, "kind": "nothing" }),
        json!({ "path": FIXTURE, "kind": "roman_numerals", "key": "H" }),
        json!({ "path": "missing.mxl" }),
    ] {
        error_text(&client.call("analyze_score", bad));
    }
    let session = client.call("open_session", json!({ "path": FIXTURE }));
    let id = ok(&session)["session_id"].as_str().expect("id").to_string();
    let edits = [
        json!({"type": "set_tempo", "bpm": 88}),
        json!({"type": "add_measure"}),
        json!({"type": "set_key_signature", "fifths": 2}),
        json!({"type": "set_voice_notes", "part_index": 0, "staff_index": 0, "measure_index": 1, "voice": 0,
               "notes": ["C#4/8~", "C#4/8", "[E4 G4]/q.", "r/16th", "Bb3/h", "F##5/128", "Gbb2/breve", "A4/longa", "D4/64", "E4/32"]}),
        json!({"type": "batch", "label": "two", "commands": [
            {"type": "set_tempo", "bpm": 70}, {"type": "add_measure"}]}),
        json!({"type": "add_note", "part_index": 0, "staff_index": 0, "measure_index": 0, "voice": 0, "pitch": "D5", "duration": "w"}),
    ];
    for command in edits {
        let preview = client.call(
            "preview_edit",
            json!({ "session_id": id, "command": command }),
        );
        if preview["isError"] == json!(true) {
            continue;
        }
        let proposal = ok(&preview)["proposal_id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        client.call(
            "apply_edit",
            json!({ "session_id": id, "proposal_id": proposal }),
        );
    }
    let measures = client.call(
        "read_measures",
        json!({ "session_id": id, "start_measure": 0, "end_measure": 4, "part_index": 0 }),
    );
    ok(&measures);
    for command in [
        json!({"type": "delete_part", "part_index": 0}),
        json!({"type": "batch"}),
        json!({"type": "batch", "commands": []}),
        json!({"type": "batch", "commands": [{"type": "batch", "commands": []}]}),
        json!({"type": "set_voice_notes"}),
        json!({"type": "set_voice_notes", "part_index": 0, "staff_index": 0, "measure_index": 0, "voice": 9, "notes": []}),
        json!({"type": "set_voice_notes", "part_index": 0, "staff_index": 0, "measure_index": 0, "voice": 0}),
        json!({"type": "set_voice_notes", "part_index": 0, "staff_index": 0, "measure_index": 0, "voice": 0, "notes": [4]}),
        json!({"type": "set_voice_notes", "part_index": 0, "staff_index": 0, "measure_index": 0, "voice": 0, "notes": ["C4"]}),
        json!({"type": "set_voice_notes", "part_index": 0, "staff_index": 0, "measure_index": 0, "voice": 0, "notes": ["H4/4"]}),
        json!({"type": "set_voice_notes", "part_index": 0, "staff_index": 0, "measure_index": 0, "voice": 0, "notes": ["C99/4"]}),
        json!({"type": "set_voice_notes", "part_index": 0, "staff_index": 0, "measure_index": 0, "voice": 0, "notes": ["C4/5"]}),
    ] {
        error_text(&client.call(
            "preview_edit",
            json!({ "session_id": id, "command": command }),
        ));
    }
    error_text(&client.call(
        "apply_edit",
        json!({ "session_id": id, "proposal_id": "none" }),
    ));
    error_text(&client.call(
        "read_measures",
        json!({ "session_id": id, "start_measure": 9000 }),
    ));
    error_text(&client.call(
        "read_measures",
        json!({ "session_id": id, "start_measure": 0, "end_measure": 500 }),
    ));
    error_text(&client.call(
        "read_measures",
        json!({ "session_id": id, "part_index": 40 }),
    ));
    error_text(&client.call("redo_edit", json!({ "session_id": id })));
    client.call("undo_edit", json!({ "session_id": id }));
    client.call("redo_edit", json!({ "session_id": id }));
    ok(&client.call("session_diff", json!({ "session_id": id })));
    client.call(
        "render_svg_preview",
        json!({ "session_id": id, "width": 500.0 }),
    );
    for bad in [
        json!({ "session_id": id, "output": "nowhere/x.musicxml" }),
        json!({ "session_id": id, "output": "../x.musicxml" }),
        json!({ "session_id": id, "output": "." }),
        json!({ "session_id": id, "output": FIXTURE }),
        json!({ "session_id": id, "output": FIXTURE, "overwrite": true }),
    ] {
        error_text(&client.call("write_score", bad));
    }
    ok(&client.call(
        "write_score",
        json!({ "session_id": id, "output": "edited.musicxml" }),
    ));
    ok(&client.call(
        "write_score",
        json!({ "session_id": id, "output": "edited.musicxml", "overwrite": true }),
    ));
    ok(&client.call("close_session", json!({ "session_id": id })));
    error_text(&client.call("session_diff", json!({ "session_id": id })));
    drop(client);
    let _ = std::fs::remove_dir_all(scratch);
}
