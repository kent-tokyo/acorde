# acorde-cli

The `acorde` command converts, draws, checks and analyzes sheet music files, including
MuseScore files when MuseScore isn't installed. `acorde mcp` lets an AI assistant do the same. Part of [acorde](https://github.com/kent-tokyo/acorde).

Guides: [MuseScore conversion](https://github.com/kent-tokyo/acorde/blob/main/docs/guides/convert-musescore-without-musescore.md) ·
[MCP server](https://github.com/kent-tokyo/acorde/blob/main/docs/guides/sheet-music-mcp-server.md).

Prebuilt executables for macOS, Linux, and Windows are attached to
[GitHub Releases](https://github.com/kent-tokyo/acorde/releases); see
[Using acorde without writing Rust](../../docs/without-rust.md). To build from source:

~~~bash
cargo install acorde-cli
acorde --help
acorde convert input.mid output.musicxml
acorde validate input.musicxml
acorde validate input.musicxml --strict
acorde render input.musicxml output.svg
acorde render input.mscz output.svg --auto-beams
acorde preview input.abc preview.svg --measures 4 --width 320
acorde print-report input.musicxml --preset a4-score --fail-on-issues
acorde compatibility-report source.musicxml candidate.musicxml --fail-on-differences
acorde quality-report source.musicxml --via mei
acorde score-diff original.musicxml arranged.musicxml --svg changes.svg
acorde mcp --root ./scores
acorde analyze-vertical score.krn --infer-key
acorde analyze-voice-leading score.musicxml
acorde analyze-roman score.musicxml --key "f# minor"
~~~

Use `acorde <command> --help` for the full surface. Commands are grouped as conversion and
inspection (`convert`, `info`, `validate`, `report`, `preflight`), SVG/print rendering, analysis,
score edits (`extract`, `transpose`, `normalize`), tablature, playback, and machine-readable
export/compatibility reports.

Input accepts MusicXML/MXL, MIDI, ABC, MEI, MSCX/MSCZ, Guitar Pro 3–8, Humdrum `**kern` (`.krn`),
MNX (`.mnx`, experimental) Plaine & Easie (`.pae`),
Capella (`.capx`), NoteWorthy Composer text (`.nwctxt`) and MuseData (`.md`, `.musedata`) and bagpipe tunes (`.bww`). Conversion writes
MusicXML (also compressed `.mxl`), MIDI, ABC, MEI, the documented canonical MSCX/MSCZ subset,
LilyPond (`.ly`), Humdrum `**kern` (`.krn`) and MNX (`.mnx`); it does not promise full
MuseScore parity. `render` writes deterministic SVG with optional interactive score-address hooks.
`render --auto-beams` adds meter-aware display beams for unmarked short notes without editing
the input score. The default render keeps authored beam state.
`preview` renders only the first measures (4 by default) on one small system without the title,
for song lists and file pickers.
`print-report` returns host-neutral page and system layout JSON, not a PDF or printer job.

Report commands are intended for automation: `render-report` and `preflight` expose renderer
issues; `export-report` exposes typed conversion losses; `compatibility-report` compares two
scores; and `benchmark` checks a local manifest. Their `fnv1a64-*` values identify local input
bytes and are not publication hashes or compatibility scores. `--fail-on-*` keeps JSON output while
making the selected condition a non-zero exit.

`analyze-vertical` emits opt-in simultaneous-note chord candidates with written
measure/beat positions and source addresses. `--infer-key` uses the first
Aarden-Essen global-key candidate; otherwise written key changes apply.
`analyze-voice-leading` emits opt-in, located four-note comparisons across
monophonic voice pairs, including nonadjacent voices and bar lines. Its JSON
contains source addresses, written pitches, absolute quarter-beat positions,
durations, keyless motion/interval/resolution flags with music21's
`VoiceLeadingQuartet` tests (hidden fifths and octaves, crossing, overlap,
motion type), and a score fingerprint.
`analyze-roman` reads every sounding slice as a Roman numeral in the
Aarden-Essen key of the score, a `--key` such as `f# minor`, or a key per
measure (`--local RADIUS`); `--secondary` prefers secondary dominants.
`analyze-melody` gives each staff's nPVI, melodic interval variability,
Thomassen accents, ambitus and rest-separated segments. On 60 Bach chorales
both agree with music21 10.5.2 on every slice and part.
`realize-roman FIGURE --key K` gives the pitches of a figure such as `V65/V`,
as music21 does ([parity notes](../../docs/music21-analysis-parity.md)).
`scale KIND TONIC` lists a scale's pitches (for example
`scale melodic_minor A4 --direction desc`), and `derive-scale KIND PITCH...`
names the scales of a kind that hold the given pitches, both as music21's
`scale` module does.

`auto-tab-report`, `tab-performance-report`, and `fingering-report` provide deterministic
tablature and fingering diagnostics. `playback-report` produces the expected event schedule, while
`playback-compare` checks a host-observed schedule with explicit tolerances.

`omr` is a review-first, high-contrast PNG subset. It writes MSCZ only for a complete,
high-confidence, diagnostic-free proposal; callers supply the meter and retain source, provider,
consent, and review UI. `omr-evaluate` is a per-pair observation gate, and `omr-apply-report`
revalidates an untrusted report before writing. See the [proposal contract](../../docs/omr-proposal-contract.md)
and [validation boundary](../../docs/omr-validation.md).

`mcp` serves score tools to a local MCP client over stdio. Inspection tools are `score_info`,
`validate_score`, `import_report` (diagnostics and renderer issues, not the score),
`compatibility_report`, `compare_scores`, `render_svg_preview` (SVG returned inline, optionally
with highlighted notes), `read_measures`, `analyze_score` and `explain_passage`. `read_measures` lists up to 32 measures per call, measure by measure and voice by
voice, as compact note tokens with note indices and ids, plus dynamics, articulations, lyrics,
chord symbols and slurs. A token is `pitch/duration`, with dots and an optional `~` tie:
`C4/4`, `F#5/8.`, `[C4 E4 G4]/2~` (a chord), `r/4` (a rest); durations are `1 2 4 8 16 32 64
128 breve longa` and middle C is `C4`. `analyze_score` returns the analysis summary (key
estimates, chords, intervals), roman numerals (estimated or fixed key), or phrase cadences.
`read_measures`, `analyze_score` and `render_svg_preview` take either a file `path` or an editing
`session_id`, so a client can inspect its unsaved edits. Each `--root` is a
directory the tools may use; paths are resolved relative to the first root, symlinks are followed
before the root check, and inputs over 64 MiB or results over 8 MiB are rejected. Domain failures
return MCP tool errors. Stdout carries only protocol messages.

Editing is reviewed and in memory. `open_session` imports a file into an undoable session;
`preview_edit` returns the semantic diff and validation of one command and a `proposal_id`
without changing the session; `apply_edit` commits only that latest, still-current, valid
proposal; `undo_edit`, `redo_edit`, and `session_diff` (cumulative diff from the opened file)
follow the engine history. Exposed commands are `set_metadata`, `set_tempo`, `set_tempo_at_measure`, `set_key_signature`,
`set_time_signature`, `set_part_name`, `set_dynamic`, `transpose_staff_region`, `add_measure`,
`delete_measure`, `add_note`, `add_pitch`, `set_duration`, `delete_note`, `toggle_tie`,
`toggle_slur`, `toggle_articulation`, `set_chord_symbol`, `set_lyric`, `set_clef`, `set_barline`,
and `set_rehearsal_mark`, in the serde shape of `acorde_core::Command`; a `pitch` may also be
written as `"C#4"`, a `duration` as `"8"` or `"eighth"`, and `delete_note` may name its note by
`note_index`. `set_voice_notes` replaces one voice of one measure with a list of note tokens (the
same tokens `read_measures` returns), which is the easiest way for a language model to rewrite
music; replaced notes lose their articulations, lyrics and dynamics, an underfull bar is a
validation warning and an overfull bar is rejected. `batch` previews and applies up to 256 of
these commands as one undoable step, each resolved against the score the earlier ones left. `write_score` exports to an
explicit destination and returns the same loss report as `export-report`; it is disabled unless
the server is started with `--allow-write`, never writes over the session's source, replaces
another existing file only with `overwrite: true`, and refuses scores with validation errors.
`set_tempo` changes the default tempo, which a first-measure tempo mark overrides; MusicXML export
then writes only that mark and reports `musicxml.export-shadowed-default-tempo`, so use
`set_tempo_at_measure` to change a marked tempo. Check the returned loss report for other limits. A client configuration looks like:

~~~json
{ "mcpServers": { "acorde": { "command": "acorde", "args": ["mcp", "--root", "/path/to/scores", "--allow-write"] } } }
~~~

The server does not listen on a network port.

[Repository](https://github.com/kent-tokyo/acorde)

`validate` also checks tablature tuning, string/fret positions, and microtone values.
`validate --strict` (MusicXML/MXL only) fails instead of importing what it can: it prints every
element acorde does not import, every value outside MusicXML's value space, and every lossy
construct as `file:line:column: code: reason [path]`, and exits 1. CLI input and
output rules are documented in the [security contract](../../docs/security/threat-model.md).
