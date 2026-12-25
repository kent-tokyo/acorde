# Acorde scorecard

The machine-readable scorecard is [`scorecard.json`](scorecard.json). Its `release` field names
the current release, and `base_release` names the previous published version. It is a conservative
inventory of the current contracts, not a claim of parity with MuseScore, music21, OSMD, or
Verovio. Capability labels must remain aligned with the [notation coverage matrix](notation-coverage.md)
and backed by a fixture or focused test.

Current contracts are SVG metadata 22, analysis result 14, print layout 34, glyph-resource
metadata 1, and tablature performance 4. `scorecard.json`, its contract documentation, and their
regression tests must change together.

- Print layout is available through WASM and the browser adapter. `acorde-render-svg` renders
  physical page SVGs from validated layout breaks, and `acorde-pdf` joins them into vector PDF.
  Text-font supply, broader publication resources, and printer APIs remain host work.
- The browser adapter transactionally loads MusicXML, MXL, MEI, ABC, MIDI, MSCX, and MSCZ; it
  exports MusicXML, MEI, ABC, MIDI, and bounded MSCX/MSCZ. This is not a losslessness or parity claim.
- `acorde mcp` is a local stdio MCP adapter over the CLI paths: inspection tools (including
  note reading as compact tokens and score analysis), reviewed in-memory editing of 22
  `Command` types plus `set_voice_notes` and `batch` with undo/redo, and opt-in
  (`--allow-write`) export to a destination other than the source. It has no network transport and is not a
  hosted service.
- Analysis evidence is scored on frozen holdouts, each once. The default harmony model reads
  the chord root at 74.3 % of 41,838 expert labels on 155 pieces (music21 10.5.2: 63 %); the
  opt-in `learned-models` build reaches 80.9 % on 180 other pieces (71.2 %). Local keys match
  76.4 % of 10,480 DCML positions (65.5 %), and cadence F1 is 0.318 by rule or 0.393 learned
  against music21's recipe at about 0.04–0.05. The global-key superiority gate failed (10/11
  each), and no final multi-style suite has run. Voice-leading rules agree with music21 on
  30,837 of 30,861 chorale quartets, which is agreement, not accuracy. Numbers and sources are
  in the [benchmark summary](benchmarks/README.md).
- `evidence.security_checks` mirrors local release gates. Browser E2E, raster fidelity, latency,
  publication, and downstream adoption need their own evidence.
