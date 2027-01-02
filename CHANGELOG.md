# Changelog

## [Unreleased]

### Changed

- The `acorde-wasm` npm package is built with link-time optimization, which makes the `.wasm` file
  about 5% smaller with the same output.

### Fixed

- `propose_bellows_marks` no longer reports that no reversal fits after a slur that ends on a grace
  note or that has no end before a rest.
- Accompaniment patterns put the second bass of a five-beat bar on the third beat when the melody
  is grouped 2+3.

## 3.8.0 - 2027-01-01

No source-breaking change in the stable Rust API. Export MEI files with pickups or other irregular
bars again from their source, and see the
[migration notes](docs/migrations.md#v380-irregular-mei-bars-and-a-separate-reed-file) for the
smaller WebAssembly build.

### Added

- `acorde_core::score_distance` compares two scores after aligning their bars, with a time distance,
  an edit distance and a similarity; `assess_quality` reports what a conversion kept, separately for
  notation and for symbolic playback. CLI: `score-diff` and `quality-report`.
- `acorde_analysis::explain_passage` returns claims about a range of bars, each with its method,
  certainty and source notes. The MCP server adds `explain_passage` and `compare_scores`.
- `acorde_render_svg::render_svg_with_highlights` boxes chosen notes, such as evidence or changes;
  MCP `render_svg_preview` takes `highlights`. See [score comparison](docs/score-comparison.md).
- `acorde_analysis::find_repeated_motifs` finds repeated melodic passages of any length, by
  interval, rhythm or both, within a voice or across voices and parts. `analyze_score` and its
  three-note motifs are unchanged.
- Releases carry an MCP bundle, `acorde-<version>.mcpb`, which installs the read-only MCP server on
  macOS, Linux and Windows without a Rust toolchain, and are listed in the MCP Registry as
  `io.github.kent-tokyo/acorde`.
- `acorde_analysis::classify_non_chord_tones` names the melody notes outside the written chord
  symbol as passing, neighbor, suspension, anticipation, appoggiatura, escape or other. It
  follows rules, not a trained model, and has not been measured against annotated scores.
- `acorde_omr::page::read_pages_with_confidence` gives the symbol detector's score for every
  note and rest of a draft, to show the least certain ones first. It is not a probability that
  the note is right.
- Accompaniment patterns with a steady pulse (`bass-pulse`, `alternating-bass`,
  `offbeat-chords`, `bass-line`, and so `arrange_accordion_solo`) also play 1/4, 7/4, 1/8,
  2/8, 4/8, 5/8, 7/8, 8/8 and the sixteenth meters. A bass starts each group: 5 is 3+2,
  7 is 2+2+3 and 8 is 3+3+2.
- `acorde_io::split_abc_tunes` splits an ABC tunebook into tunes that `parse_abc` can read one by
  one. `parse_abc` still returns the last tune of a tunebook, and `parse_abc_with_report` now
  warns about it (`abc.multiple-tunes`).

### Changed

- Searches for arrangements no longer work out the same chords again for every candidate, with
  identical results. On 32-bar excerpts of scores from the music21 corpus, harmony and groove
  proposals are about 10 times faster, modulating phrase harmony 7 times, full-form proposals
  2.6 times, and `arrange_accordion_solo` for 12 to 48 basses 3 times (whole scores).
- Several paths are faster with identical output. On 91 scores from the music21 corpus: reading
  a score image about 2.5 times, texture features 5 times, MNX export 2 times, accordion solo
  arranging 1.7 times, preparing SoundFont synthesis 1.8 times, harmony analysis 1.3 times and
  measured print 1.2 times.
- Measured print bundles a subset of Bravura Text, renamed "Acorde Music Text", instead of the
  whole font: the WebAssembly build with `measured-print` is about 2.4 MB smaller. The
  staff-position characters U+EB90–EB9F are no longer set.
- The recorded accordion reeds are no longer compiled into the WebAssembly build (1.1 MB). The
  npm package ships them as `reeds.bin` and `AcordePlayer` loads them when a score has a
  free-reed part, so playback sounds the same. If you create a `ScoreSynth` yourself, call
  `load_reed_recordings` first. Rust, Python and the CLI are unchanged.
- Glyph outlines in rendered SVG are written as relative path commands, which makes files about
  7-10% smaller. The geometry is the same; code that reads the coordinates of `d` attributes must
  handle `c` and `l`.
- Faster, with unchanged output (measured on a string quartet): `analyze-voice-leading` by about 50%,
  `score_distance` (`score-diff`) by 25%, `quality-report` by 18% and MusicXML `convert` by 10%.

### Fixed

- Pickups and other bars shorter or longer than the meter keep their length through MEI, so
  later bars no longer play late or early. Export marks them `metcon="false"`, and import takes
  the length of such a bar from its content.
- ABC import reads endings written without the bracket (`|1 ... :|2 ...`), which used to play the
  first ending on every pass, and inline voice fields (`[V:1] C D E F`), whose notes were lost or
  went to another voice. A tie held while another voice is written is kept, and a line opening
  with `|:` is no longer reported as an unknown header.
- MIDI import rounds the tempo to the nearest BPM instead of down, so a 121 BPM file written as
  495,868 microseconds per beat no longer reads as 120.
- `Pitch::respell` (and so MIDI-style respelling of a score) no longer moves a pitch with a
  microtone of 50 cents or more by a semitone.
- Repeats with endings for many passes (such as `1-40`) are played to the end instead of being
  cut off after 16 times the number of bars.
- LilyPond, Humdrum, MNX, Capella, NoteWorthy and MuseData handling no longer overflows on a bar
  holding many unrelated tuplets.
- `AcordePlayer` calls after `dispose()` do nothing instead of using the freed synthesizer.

## 3.7.0 - 2026-12-29

No source-breaking change in the stable Rust API. The sound of `acorde audio-render` and the
markup of rendered SVG change by default; see the
[migration notes](docs/migrations.md#v370-richer-default-sound-and-new-svg-markup).

### Added

- Accordion, bandoneon and concertina parts play with their own free reeds in `AcordePlayer`
  and `acorde audio-render`, whatever the SoundFont holds: the accordion's register switches and
  tremolo, the bandoneon's octave reeds without beating, and a single reed for the concertina
  (`acorde_core::free_reed_voices`, `SynthOptions::free_reeds`). The reeds are recordings of a
  concert accordion from TinySOL (CC BY 4.0, keep the credit in `crates/soundfont/assets/`
  when you distribute them), behind the `recorded-reeds` feature of `acorde-soundfont`; without
  it they are synthesized. `--full-sf2` and `sound: "dry"` keep the SoundFont's own samples.
- `acorde_omr::page::analyze_page`: page layout analysis of PNG or JPEG scans. It removes skew,
  copes with stains, shadows and pale lines, and returns the staves, systems and barlines of a
  page. `recognize_png` is unchanged.
- `acorde_omr::page::read_pages` and `acorde omr <page> draft.mscz --draft`: a draft score
  (clefs, key and time signatures, notes, chords, rests) read from page images, with a list of
  the measures whose lengths did not fit the meter. It uses a small symbol detector trained only
  on synthetic images. On 40 held-out benchmark scores the note F1 was 0.71 (pitch only 0.80),
  so a draft needs to be checked against the page.
- New `SynthOptions`, `PresetSubstitution`, `render_offline_wav_with_options` and
  `ScheduledSynth::with_options` in `acorde-soundfont`; `NoteSwell` and `note_swells` in
  `acorde-core`. Existing functions produce the same audio as before.
- `engrave_print_preview_pages` (Rust, and `acorde-wasm` with `measured-print`): measured print
  for an editing view. It engraves once, without the search for better breaks, and is about 2.5
  to 4 times faster on long scores (#769).
- Import of MuseData (`.md`/`.musedata`, the `musedata` feature, `parse_musedata`) and bagpipe
  tunes (`.bww`, the `bww` feature, `parse_bww`), with the same CLI, Python and opt-in
  `acorde-wasm` support.
- Import of Capella (`.capx`, the `capella` feature, `parse_capx`) and NoteWorthy Composer text
  (`.nwctxt`, the `nwc` feature, `parse_nwctxt`). `acorde convert`, Python and `acorde-wasm`
  (opt-in features of the same names) read them. The binary `.nwc` and `.cap` formats are not read.
- MNX (`.mnx`) import and export behind the new `mnx` feature. MNX is the JSON format the W3C
  Music Notation Community Group is drafting as a successor to MusicXML, so support is
  experimental and may change with the draft. `acorde convert`, Python (`from_mnx`, `to_mnx`)
  and `acorde-wasm` (opt-in `mnx` feature) read and write it.
- Export to LilyPond (`.ly`, the new `lilypond` feature, `serialize_lilypond`), Humdrum
  `**kern` (`serialize_kern`, the `humdrum` feature) and compressed MusicXML (`.mxl`,
  `serialize_mxl`). `acorde convert` writes all three by file extension, Python has
  `to_lilypond`, `to_kern` and `to_mxl`, and `acorde-wasm` has them behind the opt-in
  `export-formats` feature.

### Changed

- Engraving closer to MuseScore: runs of grace
  notes are beamed, rests move away from notes of another voice, unison heads of two voices are
  shared on screen too, and hairpin lines are heavier.
- Dynamics no longer push the voices of a chord apart, rolled-chord lines are heavier, and tempo
  words with a low source position stay above the staff on screen.
- Playback sounds richer. `AcordePlayer` and `acorde audio-render` now add a room reverb,
  oversample the SoundFont's samples, limit peaks, swell held notes under hairpins on
  sustaining instruments, apply the SoundFont's velocity and key modulators, substitute
  missing instruments and accept SF3 SoundFonts such as
  MuseScore's MS Basic. The new default changes the audio of `acorde audio-render`; use
  `--full-sf2` for the earlier full synthesis, `--basic` for the earlier default sampler, or
  `options.sound: "dry"` in the player.
- MusicXML parsing is faster, mostly on piano scores: 13 to 29% less time on the test scores
  (#744). Only the bars that can hold a voice written off its own staff are read a second time.
- Scores look much closer to MuseScore. Clefs, accidentals, flags, rests, open noteheads, time
  signatures, dynamics, tuplet numbers, fermatas, turns, mordents and braces are now drawn with
  the outlines of Leland, MuseScore's music font, instead of simple strokes; staff lines,
  barlines, ledger lines, ties, slurs and dots are heavier to match. Output stays plain SVG paths
  and needs no font. The start of a system is about one staff space wider, and SVG files are about
  30% larger. The outlines are under the SIL Open Font License 1.1, included with every package.
- Accents, marcatos, tenutos, staccatissimos, trills, shakes, breath marks, caesuras, bowing and
  other playing signs, segnos and codas use the Leland outlines too. A trill's extension is a
  level wavy line after its "tr", over the staff and the notes it covers; it was a thin curve
  from notehead to notehead. An accent and a trill on one note no longer overlap on screen.
- SVG markup: a drawn trill is a `<g class="acorde-articulation acorde-trill">` with
  `data-x`/`data-baseline` instead of a `<text>`, tenuto and the marks above are filled paths,
  and `acorde-trill-line` is a filled outline.
- SVG markup: open noteheads are `<path>` elements that keep the `cx`, `cy`, `rx` and `ry`
  attributes of the black ones, all flags of a note are one `acorde-flag` path, and a short rest
  is one `acorde-rest-short` path (`acorde-rest-flag` is gone).
- Screen rendering (`render_svg`) builds note groups and rest glyphs with fewer temporary
  strings: about 16% fewer instructions to render a 1,000-measure score. Output is unchanged.
- Measured print is about 5% faster: coordinates are formatted without a heap allocation, flags and noteheads build fewer temporary strings, and page edits after layout are applied in one pass. Output is unchanged.
- Measured print reuses a reflow pass it has already drawn and checked, with byte-identical
  pages: a dense four-staff song engraves in about half the time (native release build).

### Fixed

- A MusicXML round trip keeps key signatures written inside a bar, several `<rehearsal>`
  components and dynamics beyond the supported range (`ppppp`, `rf`); the latter are now printed
  as written. New: `Measure::mid_keys`, `Measure::rehearsal_parts`,
  `DynamicDirectionComponent::Written` (#834).
- A MusicXML round trip keeps `<accidental-mark>` and the letter of `<pluck>` (#834).
- MSCX import keeps fingerings and dynamics moved by hand (`Note::fingering_offsets`,
  `Note::dynamic_offset`), MSCX export writes them back, and rendering applies them (#841).
- A MusicXML round trip also keeps keys that differ between the staves of a part,
  non-traditional keys, note-value equations in metronome marks, the children of `<harmonic>`,
  and the double-tongue, triple-tongue and haydn marks. New fields: `Measure::key_steps` and
  `Measure::metronome_equation` (#834).
- Measured print shows a courtesy key signature at the end of a system before a key change (#841).
- MSCX/MSCZ import matches more of MuseScore's default layout: locked systems keep their line
  breaks, bracket types are read correctly (0 bracket, 1 brace, 2 square), a lone instrument's
  name is hidden, plain eighths in 4/4 are beamed by the half bar, and a last bar without a
  written barline ends with a final barline (#841).
- A MusicXML round trip keeps several chord symbols on one note, different noteheads within a
  chord, unnumbered endings, and the spiccato, stress, unstress, soft-accent, delayed and vertical
  turn, schleifer and thumb-position marks. New fields: `Note::additional_chord_symbols`,
  `Note::pitch_note_heads`, `Note::extra_notations` and `Measure::volta_unnumbered` (#834).
- MSCX/MSCZ import beams notes by the metre, as MuseScore does, and keeps authored beams and
  `BeamMode` `no`. `Score::apply_auto_beams_to_unmarked` does the same for any score (#838).
- MSCX import reads the title frame's title, subtitle, composer and lyricist into the score
  metadata, and export writes a printed title back to the frame. Other frame texts are reported
  as `mscx.unplaced-frame-text`, and print pages no longer fail on a score with text in
  `Score::texts` (#836).
- MSCX import reports a hand-moved or restyled chord symbol as `mscx.harmony-position` (Info)
  instead of a lost element (#837).
- A quoted NoteWorthy Composer field that ends in an escaped quote (a title or lyric such as
  `"say \"hi\""`) no longer keeps a stray backslash.
- A MusicXML round trip keeps quarter-tone accidental names (they were written as natural or
  flat), and `long`, `breve`, `32nd` and `64th` beat units in metronome marks (#768).
- MusicXML export writes septuplets, nonuplets and other tuplets that do not divide 480 with
  exact durations, by using a finer `<divisions>` for that file. Their notes used to drift off
  their beats (#768).
- A dynamic that stands on a rest now takes effect in playback from the rest's onset, for every
  voice of the staff and for `shared_dynamics`, and MSCX/MSCZ export keeps it (#812).
- Where two voices share a staff, ties curve to the stem side of their own voice, for every note
  of a chord, instead of towards the other voice.
- Measured print no longer fails with `InvalidGeneratedGeometry` when a gap between staves stops
  growing at its limit.
- Engraving, screen and measured print:
  - Fingerings stack over the staff (under it for a lower voice or a keyboard part's last staff)
    and clear stems, beams, tuplet numbers and staccato dots.
  - A string number is drawn in a circle, and MuseScore's `string_number` fingerings are read
    and written as `Note::string_number`.
  - Chord symbols are upright, start at their note, use ♭ and ♯, and stay by their own staff.
  - Rehearsal marks and tempo marks are bold, and larger on screen.
  - A key or time signature after a forward repeat clears the repeat dots, and an ending bracket
    stands over the fingerings under it.
- MuseScore files with multi-measure rests no longer gain an extra long bar (which made a MusicXML
  export that could not be read back), and Guitar Pro 6 notes written as a tone and octave
  (instruments without strings) are no longer dropped.
- A rest without a written type that fills the bar reads as a full-measure rest, and an untyped
  right-aligned first-page credit is read as the composer.
- A MusicXML round trip keeps a dynamic written at the end of a bar in that bar, lyrics on rests,
  the printed form of a navigation mark ("Da Capo", "D.S. al Fine."; the new
  `Measure::navigation_text`), the opening clef of a staff that changes clef later in the same bar,
  and a full-measure rest without a written value in 9/8 and similar meters.
- Screen rendering (`render_svg`) keeps lyric verses on their own lines: a system holds fewer
  bars than requested when the syllables would not fit side by side, further verses add room
  between systems, and CJK syllables are measured as full width.
- A MusicXML round trip keeps a hairpin that starts between two notes (the new
  `NotationSpanner::start_offset`), and no longer moves the stop of a hairpin over a
  full-measure rest into an earlier beat. A gap of one and a half note values is filled with
  a hidden dotted rest instead of a hidden tuplet, so it adds no tuplet mark.
- Accordion accompaniment presets play a diminished seventh chord (the diminished button in
  standard bass); they rejected it as a chord that could not be realized.

## 3.6.0 - 2026-12-26

**One source-breaking change, an exception to the minor-release policy:** `acorde-analysis` no
longer has `analyze_learned_cadences`, `learned_cadence_probabilities`, `LearnedCadence` and
`LEARNED_CADENCE_THRESHOLD` in its default build, because of the licence of the models' training
data (see Changed below). Enable the `learned-models` feature to keep them
([migration notes](docs/migrations.md#v360-learned-models-are-optional)).

- Accordion solo output is easier to read: notes are beamed, song words are left out and
  finger numbers are written only on request (`--fingering`). A small instrument now plays
  every piece, using a near chord where it has no button (`substitutions`). The `bass-line`
  pattern strikes a repeated bass once a bar, so the chord button is heard.

- Engraving print pages is faster with byte-identical pages, about 20% on the longest
  scores and less on short ones: a system that comes out the same as in an earlier reflow
  pass is not drawn or split into pages again, and a bar's columns are planned once per
  drawing instead of once per staff.

- MuseScore import reads voice offsets written as whole numbers (`<fractions>-2</fractions>`,
  whole notes without a denominator); files using them failed with "invalid MSCX voice
  location fraction".

- `analyze_harmony` (default model) names chords by three more conventions of harmonic
  analysis: a seventh chord needs its seventh to sound, a second-inversion triad before the
  chord on its bass is read as that dominant's six-four, and a dominant seventh whose root
  sounds neither there nor next to it is the diminished chord on its third. On a holdout of
  145 pieces (protocol v4) root and quality rise from 59.3% to 63.7% of labels and roots from
  70.6% to 72.4% (short of the 2-point gate set beforehand). Baroque pieces gain most; Liszt,
  Mahler, Medtner and Rachmaninoff lose about one point on root and quality.

- Byte-identical output, less time: SVG-to-PDF export is about 17% faster (harumi 1.34.0,
  and outlined text formats each shared point once), SF2 WAV rendering and engraving the
  longest print pages are somewhat faster.

- MusicXML import now reads the tempo of a `<sound>` element that has child elements
  (such as `<swing>`); it was ignored.

- A MusicXML round trip no longer adds `<sound tempo="120"/>` to a score that has no
  tempo, and no longer moves a dynamic into the previous bar when another part has a longer
  bar.

- Engraving print pages of long scores is a further 10 to 20% faster with byte-identical
  pages: the ink of a page is gathered once, slur sides are looked up in an index, and
  pagination no longer lays out the whole score to count its columns.

- Accordion solo in one call: `acorde accordion-solo <input> <output>` (also
  `arrange_accordion_solo` in Rust and WASM) needs no request file. It picks the melody,
  the accompaniment pattern for the level (`easy`, `standard`, `full`) and, for a small
  instrument, a playable key. A bar whose length is off the 64th-note grid no longer stops
  an accordion accompaniment.

- Accordion solo: rests inside a melody bar are filled from other parts, a line moving
  under a held note becomes a second right-hand voice, and the new `bass-line` pattern
  follows the source's own bass.

- Engraving print pages of long scores with many hairpins and slurs is about a quarter
  faster with byte-identical pages: hairpin placement and end points, slur sides and bar
  signatures no longer search the whole score each time.

### Changed

- **The models trained on DCML data are now optional** (`learned-models` feature of
  `acorde-analysis`, `acorde-cli`, `acorde-wasm` and the Python crate, off by default): the
  data is CC BY-NC-SA 4.0, which is not MIT/Apache
  ([MODELS.md](crates/analysis/MODELS.md)). Versions 3.3.0 to 3.5.0 included them without
  saying so. Without the feature, `analyze_learned_cadences` is absent in Rust, and the WASM
  and Python functions report that the build has no models.
- `analyze_harmony` stays in every build, with a new default model (`free-harmony-v1`)
  trained on public domain and CC0 scores and generated progressions, and local keys from the
  key profiles. On 155 held-out pieces of the DCML corpora it reads the root of 74% of chord
  labels (root and quality 67%), against 51% (42%) for `analyze_vertical_sonorities` and 63%
  (42%) for music21 10.5.2. It is less accurate than the DCML model, which the feature still
  selects.

### Fixed

- The browser player (`acorde-wasm/player`) no longer starts after `pause`, `stop` or
  `dispose` was called while `play` was still waiting for the audio context, no longer keeps
  an extra timer when `onposition` halts or seeks during playback, and no longer restarts
  after `onposition` stops it in the middle of a `seek`.

- MusicXML export no longer adds a key, time signature or clef that the source never wrote.
- MusicXML, MSCX and MEI keep a cut-time sign on 4/2.
- MSCX import reads tempo wording, transposed spellings, formatted and multi-line texts, drum
  notes, TAB clefs, rehearsal marks inside a bar and several dynamics at one place.
- MSCX import keeps chord names and slurs on rests, MuseScore's chord shorthands, dashed text
  lines, formatted lyrics, longas, clefs placed by a location, parenthesised tempo marks and a
  jump beside a segno or coda. A longa is written as `long`, as MuseScore spells it.
- MEI keeps a percussion clef's line, inverted fermatas and endings without a closing jog, and
  no longer writes an expression text twice.
- MusicXML import keeps a key and time signature only where one is written; an `<attributes>`
  with only a clef no longer makes export print them again.
- MSCX keeps a sound-only tempo silent and a dynamic that stands on a rest.
- MEI export writes percussion notes and notehead shapes, so they read back unpitched.
- The round-trip comparison script also counts added elements and reports precision and F1.
- Updated quick-xml to 0.43.

## 3.5.0 - 2026-12-24

- Harmony analysis: `analyze_harmony` (CLI `analyze-harmony`, MCP kind `harmony`, WASM and
  Python) reads chords, inversions, local keys and Roman numerals with a 58 KB learned model.
  On 180 held-out pieces it names the chord root at 80.9% of expert label positions, against
  46.7% for `analyze-vertical` and 71.2% for music21 10.5.2.

- Faster with unchanged output over the same 102 corpus scores and the test fixtures:
  MusicXML export (1.6x, no longer searching every spanner for every note), learned cadence
  detection (1.25x) and performance MIDI export (1.07x, no longer quadratic in the number
  of notes of a voice).

- Engraving print pages shapes each distinct run of text once instead of on every
  layout pass: byte-identical pages, about a fifth faster on dense scores.

- PDF export of large pages is faster with byte-identical output: harumi 1.33.1 writes
  shape coordinates without the general float formatter (1.6 to 1.8x faster over 102
  engraved corpus scores).

- Accordion solo from several instruments: the melody passes to another part while its own
  rests, the right hand adds harmony notes within an octave (`right_hand_harmony`), and
  inversions keep their bass. Irregular bar lengths no longer make these scores fail.

- MuseScore import reads more of what MuseScore itself writes: printed accidentals, tempo
  wording, formatted text, repeat barlines and endings on every staff (with open-ended
  `discontinue` endings), rest positions, percussion clefs, one-line percussion staves and
  cross noteheads, jumps at the end of their bar, and the mordent names of MuseScore 3.5 and
  earlier.
- MEI import reads more of what Verovio writes: unpitched percussion notes (previously a
  parse error) with their `head.shape`, tuplets without `num`/`numbase` (previously a parse
  error), metronome marks written as SMuFL text, and unnamed instruments with their own
  `<instrDef>` as separate parts.
- SVG rendering of long scores grows linearly with the measure count: 20,000 measures render
  in 0.35 s instead of 6 s, with unchanged output (#767).
- MusicXML import reads most documents once instead of twice and indexes lines only when a
  diagnostic needs them: about 24% fewer instructions on a 3,000-measure score (#744).
- Updated `quick-xml` to 0.42.
- MusicXML export writes plain text on the second and later staves of a part instead of
  dropping it.
- Accordion edition: piano, song and ensemble scores are arranged: the melody staff is kept
  (`melody` selects it) and chords are read from all the notes. `right_hand_range` fits the
  melody to the keyboard and reports the bars moved.
- Accordion edition: chord symbols written after a pickup or introduction are now used (the
  left hand rests until the first one) instead of being replaced by a proposed
  progression; melodies with double stops or modal keys get proposals; a failure names the
  reason.

- Accordion: right-hand fingering also covers C-system and B-system chromatic button
  keyboards (`right_hand_keyboard`), and an edition that needs a missing bass button lists
  playable `transpositions`.
- Accordion: presets in standard-bass mode accept diminished, diminished-seventh, minor- and
  major-seventh chords, play them with the buttons a player has, and report each in
  `diagnostics` with code `standard-bass-voicing` (#743).

- Accordion: generated standard-bass accompaniment covers 5/4, 6/4, 2/2, 3/2, 3/8, 6/8 and
  12/8, chord changes off the beat and right-hand chords, adds `march`, `tango` and
  `habanera` patterns, and can play augmented and suspended chords on the bass alone.

- Optional `parallel` feature of `acorde-render-svg`: measured print tries its closer
  line settings on separate threads. Output is unchanged; some long scores print up to
  about 1.5x faster, at the cost of more peak memory (245 to 356 MiB over 103 corpus
  scores). Off by default, and without effect on wasm32. Measured print also derives
  the score-wide measure widths once per engraving instead of once per reflow pass.

- MusicXML round trips also keep French violin, baritone and other clefs as written, notehead
  shapes (`Note::notehead_name`), `non-arpeggiate` (`Note::non_arpeggiate`), the stop of a
  hammer-on or pull-off (`Note::technique_stop`), empty accordion registrations, and slurs and
  lyrics written on `<chord/>` members.

- MSCX round trips keep the position of a tempo mark, text, navigation mark or timed dynamic
  inside a bar, the metronome equation a tempo prints, separate words, inverted fermatas,
  downward marcato and `detached-legato`.

- MEI round trips keep common and cut time signs, the key's mode, a rest's staff position,
  the position of words, navigation and dynamics, printed metronome equations and later tempos
  inside a bar, and clefs that repeat the one in effect.

- MusicXML round trips also keep a slide's stop, `detached-legato`, a downward marcato, a trill
  line on a single note, separate `<words>` in one direction, `<other-dynamics>` as dynamics,
  TAB clefs, a percussion clef's line and clefs that repeat the one in effect
  (`Measure::repeated_clefs`, written back but not drawn). A slide's stop note is no longer
  read as starting another slide, and `detached-legato` is now drawn as staccato and tenuto.

- Measured print accepts `PrintConfig::scale` from 0.25 to 1.0 (before, only 1.0), so a
  score of 22 or more staves that does not fit A4 at full size can be engraved reduced.

- WASM accepts score JSON up to 64 MiB (16 MiB before), so a 10,000-measure score that
  loads can also be exported and rendered (#745).

- PDF export of measured pages lays invisible text over outlined titles and lyrics, so they can
  be searched and copied (#747). Characters the supplied font has no glyph for are not in the
  text layer.

- MusicXML round trips keep more of the source: the position of a metronome mark, D.C. or
  D.S. written inside a bar; the line of a pedal release on the downbeat; clef changes where
  no voice has a note onset; a hidden full-measure rest in a bar longer than four beats; the
  staff position of a rest (`Note::rest_display`) and inverted fermatas
  (`Note::fermata_inverted`). Export numbers generated part ids `P1`, `P2`, …, so converting
  one file twice writes the same bytes. Also kept: authored time signatures
  (`Measure::time_display`: `3+2`, several beat pairs, senza misura, symbols on any meter),
  discontinued endings, heavy/tick/short barlines, percussion clefs without a line, and a
  `<key>` without `<mode>` no longer inherits the previous one. A part without
  `<divisions>` takes them from its first typed note. `scripts/compare_musicxml_roundtrip.py` counts what
  survives: 276 of 300 PDMX scores now keep every compared element (238 before), and 125 of the 167 LilyPond MusicXML test files (97 before).

- Faster, with identical output (checked byte for byte on 103 music21 corpus scores):
  analysis score fingerprints (`analyze_score` about 3x), performance MIDI export (about
  3x), `chordify` and phrase cadences (4-7x), `ScoreEngine` edit and undo (about 1.8x),
  which copy the score once instead of twice, and slur and hairpin placement, which make
  screen SVG and measured print about 1.4x faster on large scores.
- A further 1.3x for measured print and 1.5x for screen SVG, output unchanged: coordinates
  are written without the general float formatter, and measured print's text placement
  looks only at the ink of the word's own system.

- Fix: generated standard-bass accompaniment voices a dominant seventh with the seventh
  button instead of a diminished one, alternates to the chord's own fifth instead of a fifth
  above a slash or diminished bass, and spells notes from the chord (B flat in G minor, not
  A sharp).
- Accordion: the profiled accompaniment and `arrange_accordion_edition` accept
  diminished-seventh, half-diminished, sixth, add9 and ninth chords, and the edition lists
  combined or incomplete voicings in `voicings`.
- Accordion: `arrange_accordion_edition` can take its chords from the score or propose them,
  and can fill right-hand chords and write a piano-keyboard fingering.

- Security: hand-written or crafted input no longer panics on key signatures beyond
  seven accidentals (layout and rendering), non-ASCII MEI key signatures, oversized
  MIDI time-signature denominators, extreme measure numbers, ABC octaves, or
  out-of-range part channel, program and staff values on export. MusicXML export now
  escapes the key `<mode>`. `NewScore` is limited to 10,000 measures.
- Release workflows give publishing tokens only to the publishing step or job, and the
  fuzz smoke covers Guitar Pro, Humdrum, PAE, SoundFont and parse-then-render.

- Measured print engraves a one-page score once instead of twice. The PDFs of
  500 PDMX scores are byte-identical; 117 of the 484 that print became more
  than 15% faster.

- Analysis: music21's `search.segment` as `search_segments` and
  `segment_similarity`, and CLI `segment-similarity` to compare the melodies
  of two or more scores. All 17,262 pair ratios on seven music21 corpus scores
  match music21 10.5.2 (both encodings).

- Fix: a MusicXML file whose figured bass has `<duration>0</duration>` (as
  MuseScore writes) could be read but not written back.

- CLI `analyze`, `analyze-selection` summaries and the MCP `analyze_score`
  summary now list the best three keys of the Aarden-Essen tonal profile. On
  64 When-in-Rome scores the first key matches the annotated opening key in 62,
  up from 44 with diatonic coverage (music21: 60). `analyze --coverage-keys`
  keeps the old list. Library functions are unchanged.

- WASM builds are optimized for speed (`wasm-opt -O3` instead of `-Oz`). Over
  24 print inputs in Node, measured print peaked at a median 143 MiB instead of
  240 MiB and was faster, with identical pages. The download grows by under 1%
  gzipped (12-19% raw).

- Accordion (`unstable-arrangement`): built-in Stradella layouts for 8 to 120 bass
  buttons (`stradella_profile`), conventional `M` / `m` / `7` / `d` and counter-bass
  notation, left-hand fingering proposals, bellows-reversal proposals and named treble
  registers with opt-in playback. `arrange_accordion_edition`, its WASM export and `acorde accordion-edition` do all of
  it in one call. See `docs/accordion-performance.md`.

- Fix: a short bar holding only a full-measure rest keeps its length through
  MusicXML import and export. In a 4/4 pickup-completion bar of three beats the
  rest stretched to a whole bar and shifted everything after it.

- Analysis: `acorde analyze-local-keys` now uses the `regions` method by
  default; pass `--method window` (or `--radius N`) for the earlier behaviour.
  On 64 When in Rome works it gives the labelled local key at 76.0% of
  positions, against 68.9% for `window` and 68.3% for music21 10.5.2.

## 3.4.0 - 2026-12-22

- Accordion: `Measure::accordion_registrations` and `Measure::bellows_marks`, set by
  the `set_accordion_registrations` and `set_bellows_marks` commands and drawn in
  SVG and print (register circles above the staff, bellows arrows below: left opens,
  right closes, both ways changes). MusicXML keeps `<accordion-registration>`;
  bellows marks are written as `<other-direction smufl="accdnPull|accdnPush">`, and
  a change as the words "bellows change" (#737).
- Python: `Score.notes()` gives a note table ready for pandas, scores draw themselves
  in Jupyter, and `docs/python.md` adds a guide for music21 users.
- MusicXML round trips keep more of the source: a hidden gap left by a
  cross-staff voice no longer stretches to a whole bar (which shifted the
  following note by a beat), a hairpin that stops between notes keeps its stop
  time (`NotationSpanner::end_offset`), and pedal `resume` and `change` are no
  longer written back as `start` and a stop/start pair
  (`NotationSpanner::start_type` / `end_type`).
- Fix: MusicXML round-trips keep secondary beams and hooks (`<beam number="2">`
  and up), in the new `Note::secondary_beams`; editing a note's beam or duration
  clears it (#733). Engraving still derives sub-beams from the durations.
- Fix: MusicXML export writes `<arpeggiate>` on every chord note that had it
  (`Note::pitch_arpeggios`) and no `direction` when the source had none
  (`Note::arpeggio_undirected`) (#734). A chord marked through the API now gets
  the mark on all its notes.
- Fix: MusicXML import keeps a no-break space at the end of lyric text (#735).
- WASM builds use much less memory and print faster: `wasm-opt` no longer inlines
  whole functions into their single callers. On four lieder, measured print in
  Node went from 450–760 MiB to 215–255 MiB peak and about halved its time, with
  identical pages; the module grew by 0.2%.
- Playback: `PlaybackOptions::trill_unit` plays trills in a written note value
  (alphaTab plays sixteenths); `to_tone_midi_json` (core and WASM) gives playback
  as the JSON `@tonejs/midi` reads.
- Browser player controls: `AcordePlayer` gains `playbackRate`, `playbackRange`,
  `loop`, `countIn`, `setPartVolume`, `setPartMuted`, `setPartSolo` and
  `metronomeVolume`; `ScoreSynth` and `ScheduledSynth` gain the matching methods.
- Faster measured print with the same output: the preflight parses each page
  once, and print rendering computes the logical layout once. Over 30 repository
  scores the total native time fell from 5.9 s to 4.9 s with identical pages.
- Analysis: figured-bass realization, as music21's `figuredBass` realizer.
  `realize_figured_bass` takes a key (major, minor, dorian or phrygian), bass
  notes with figures (`6`, `6,4`, `#6,5`, `b7`), the number of parts, the
  highest pitch and `FiguredBassRules` (complete chords, spacing, voice
  crossing and overlap, parallel and hidden fifths and octaves, part
  movement limits, resolution of dominant sevenths, diminished sevenths and
  augmented sixths), and gives each segment's pitch names, the number of
  solutions and every realization in music21's order; CLI `acorde
  realize-figured-bass "C3 A2:6 G2:7 C3" --key C`. It agrees with music21
  10.5.2 on 1,500 / 1,500 generated lines in the committed test, refusals
  included, and on 6,000 more checked once.

## 3.3.1 - 2026-12-17

- Faster measured print with less memory, with the same output: over 27 real
  scores (OpenScore, DCMLab and PDMX inputs from the print holdouts) the measured
  print (`engrave_print_pages`) takes 3.7 times less time in total (the longest,
  76 pages, from 98 s to 16 s) and its extra peak memory falls by about a fifth,
  and screen SVG renders 1.9 times faster; every page and SVG is byte-identical
  to 3.3.0. Slur placement looks up only the notes of the measures and system it
  spans instead of every placed note, row measurement no longer copies the whole
  score per system, print layout no longer copies the score for a full-score
  layout, and print pages are cut from the notation without building the render
  metadata they discard.
- Analysis: melodic and rhythmic search, as music21's `search.base`.
  `rhythmic_search`, `note_name_search` and `note_name_rhythmic_search` find
  runs of durations and note names (with wildcards) in a staff's notes and
  rests (`staff_search_events`); `approximate_note_search` ranks melodies by
  similarity through a port of Python's `difflib.SequenceMatcher` on
  music21's encodings (`translate_stream_to_string` and its no-rhythm,
  only-rhythm, diatonic and interval-and-speed forms);
  `most_common_measure_rhythms` groups bars by rhythm. CLI `acorde
  search-melody`, `acorde most-common-rhythms`, `acorde similar-melodies`.
  On 60 Bach chorales every part's encodings and bar rhythms agree with
  music21 10.5.2 (266 / 266) and so do all four similarity rankings; the
  test checks 1,500 generated cases, similarity ratios to the last bit.
  Also music21's counters: `pitch_attribute_count` (`pitchAttributeCount`
  by name, name with octave, step, octave, pitch class or MIDI) and
  `quarter_length_count` (`attributeCount(..., 'quarterLength')`); CLI
  `acorde count-pitches`, `acorde count-lengths`. 626 / 626 counts agree on
  the same chorales.

- Analysis: chord-symbol figures realize as pitches, as music21's
  `harmony.ChordSymbol(figure)` realizes them. `realize_chord_symbol` reads
  `Cmaj7`, `F#m7b5/E`, `B-13#11`, `G7 add 9 omit 3` and gives the pitches in
  music21's order and octaves, the root, bass, chord kind and step
  modifications; CLI `acorde realize-chord-symbol FIGURE`. It agrees with
  music21 10.5.2 on 16,337 figures in the committed test (every root
  spelling with every abbreviation, slash basses, figured alterations,
  `add`/`omit`/`alter` steps, and the 3,000 figures music21 refuses), and on
  a further 70,000 random figures checked once.

- Python bindings: new `crates/python` (PyO3 + maturin), published on PyPI as
  `acorde-py` (`import acorde`). `acorde.load`/`acorde.save` choose the format
  from the file extension; `Score.from_*`/`to_*` read and write MusicXML/MXL,
  MIDI, ABC, MuseScore, MEI, Guitar Pro (read), `**kern` and PAE (read) and
  the JSON score model; `render_svg`, `render_preview_svg`, `transpose`,
  `validate`, `statistics`, `analyze`, `analyze_roman_numerals`,
  `analyze_melody`, `analyze_cadences`, `estimate_keys`, `chordify`,
  `realize_roman_numeral` and `scale_pitches`. One abi3 wheel per platform
  (CPython 3.10+) is built and published by `.github/workflows/pypi.yml` when
  a GitHub Release is published (PyPI trusted publishing). Guide:
  `docs/python.md`.
- MusicXML import sets the score's time and key signatures to the opening ones,
  from the first bar of the first part (#711). Before, they were the last ones
  read, so a score that changes meter was exported to ABC with its last meter
  in the `M:` header from bar 1.
- ABC import reads a mode in a `K:` field (ABC 2.1 §3.1.14): ionian, aeolian,
  mixolydian, dorian, phrygian, lydian and locrian, by their first three
  letters, in any case and with or without a space (`K:E dor`, `K:F#Mix`)
  (#713). The key signature is the mode's, and the mode is kept in
  `KeySignature::mode` with MusicXML's names. Before, every such key was read
  as C major. ABC export writes these modes back with their tonic (`K:EDor`).

- Print parity: the v114 holdout cohort (24 inputs) passed gates 1-3: 88
  pages against Verovio's 119, none over, with no clipping, text overlap,
  wrong or omitted mark; gate 4 is still open.
- Measured print starts a hairpin that begins on a note with a dynamic on
  the same side after the dynamic, level with it ("pp <"), instead of under
  the letters with the dynamic pushed below it (v113 print holdout).
- Print parity: the v113 holdout cohort (24 inputs) failed gate 3: 95 pages
  against Verovio's 119, none over, but a "pp" was pushed below its hairpin.
- Measured print sets a styled mathematical letter or digit (U+1D400-U+1D7FF)
  in directions and lyrics that no face has as its plain form: "𝒇" typed as a
  dynamic prints as "f" (v112 print holdout).
- Print parity: the v112 holdout cohort (24 inputs) failed: one chorus did not
  render; the other 23 took 101 pages against Verovio's 127, none over.
- Measured print accepts text and fallback fonts up to 32 MiB (was 16 MiB),
  so CJK font collections such as WenQuanYi Zen Hei load (v111 print holdout).
- Print parity: the v111 holdout cohort (24 inputs) failed: a simplified
  Chinese song did not render with the frozen fonts; the other 23 took 48
  pages against Verovio's 64, none over.
- A dashed line continuing a word ("dim. - - -") follows the word when it is
  set under the next staff of its instrument, on later systems too, instead of
  staying between the staves (v110 print holdout).
- Print parity: the v110 holdout cohort (24 inputs) failed gate 3: 73 pages
  against Verovio's 95, none over, but a dashed "dim." line touched a stem.
- Measured print draws a composer credit written over several lines line by
  line; the line break no longer stops the score with a missing glyph.
- A slur or span continuing through a system that leaves out other staves
  keeps its own staff's height instead of floating in a gap that grew on
  every layout pass (v109 print holdout).
- Print parity: the v109 holdout cohort (24 inputs) failed: four inputs did
  not render; the other 20 took 63 pages against Verovio's 93, none over.
- MusicXML import keeps the spaces around an XML reference in creators,
  rights, work and movement titles: "Benj Pasek &amp; Justin Paul" no longer
  reads as "Benj Pasek&Justin Paul".
- Print parity: the v108 holdout cohort (24 inputs) failed gate 1: 85 pages
  against Verovio's 110, none over, but a lyricist credit lost the spaces
  around "&" (v108 print holdout).
- Print parity: the v107 holdout cohort (24 inputs) failed gate 1: 118 pages
  against Verovio's 149, none over, but a choir-and-organ score drew the brace
  of organ staves its choir-only systems left out. A brace or bracket now joins
  only the staves a system keeps (v107 print holdout).
- Measured print takes fallback text fonts:
  `engrave_print_pages_with_fallback_fonts` sets each character the main font
  lacks from the first fallback font that has it, such as a Japanese font for
  Japanese titles, credits, lyrics and instrument names. The `print_mxl` and
  `measured_print` examples read them from `ACORDE_PRINT_FALLBACK_FONTS`.
- Print parity: the v106 holdout cohort (24 inputs) failed: three inputs did
  not render. Two needed Japanese glyphs the text font lacks; in the third, a
  seventeen-line text block over one bar and a text nudged seventy spaces down
  made a system taller than the page. A text of more than six lines now runs
  on across the system, and a measure text nudged more than eight spaces down keeps
  its place by its staff (v106 print holdout).
- Print parity: the v105 holdout cohort (24 inputs) failed gate 3: 79 pages
  against Verovio's 100 and no input over Verovio's count, but an unbeamed
  up-stem sixteenth's flag touched the rest after it. A flagged note now keeps
  its flag clear of a rest in the next column (v105 print holdout).

## 3.3.0 - 2026-12-12

- Guitar techniques in playback: `OrnamentArpeggioV2` (performance MIDI,
  full-SF2 WAV and the browser player) plays dead notes as short clicks,
  shortens and softens palm-muted notes, lets "let ring" notes sound until their
  string is played again, softens ghost notes and the note after a hammer-on or
  pull-off, and sounds natural harmonics at the string's harmonic pitch.
- Guitar Pro: a trill's auxiliary fret is kept (`Note::trill_interval_semitones`)
  and played, and harmonics written as `HarmonicType` (as alphaTab and current
  Guitar Pro write them) import as harmonics.

- Analysis: DCML harmony tables (`harmonies/*.tsv`, standard v2) read as
  Roman numerals, as music21's `romanText.tsvConverter.TsvHandler` reads
  them. `read_dcml_harmonies` gives each row's measure, ending, beat, label
  and reading (figure, local key and realized chord, or no chord); CLI
  `acorde read-dcml-harmonies FILE`. On 608 tables of 19 DCML corpora
  (112,478 rows) every row agrees with music21 10.5.2.

- Analysis: analyses combine on a selection, as music21's do on a `Stream`.
  `select_score` with `ScoreSelection` keeps chosen parts, staves, voice
  slots and bars (note addresses stay those of the original score), and
  `chordify_score` writes the sounding slices as tied chords on a grand
  staff (music21 `Score.chordify()`) that can be rendered, exported or
  analyzed again. CLI: `acorde analyze-selection` (`--parts`, `--staves`,
  `--voices`, `--measures`, `--chordify`, `--analyses` with summary, slices,
  set-classes, key, local-keys, roman, cadences, learned-cadences, melody,
  voice-leading, features) and `acorde chordify`. WASM: `select_score`,
  `chordify_score`, `analyze_learned_cadences`. MCP `analyze_score` takes a
  selection, `chordify`, and the kinds `learned_cadences`, `local_keys`,
  `set_classes`, `melody` and `voice_leading`.

- Analysis: a learned cadence detector. `analyze_learned_cadences`
  (`analyze-cadences --method learned`) scores every sounding slice with
  gradient-boosted trees trained on ten DCML corpora and reports authentic
  and half cadence arrivals with their probability. On a new, frozen holdout
  (Medtner, W. F. Bach, Clara Schumann, Couperin, Rachmaninoff; 512 labels)
  it scores F1 0.3933 with recall 0.32, against 0.2344 and 0.15 for the
  phrase rule and 0.0377 for the music21 recipe.

- MuseScore: a chord or rest written after a backward cursor step, so that it
  overlaps what its voice already holds, is read at its onset in a free voice
  of the bar instead of failing with "MSCX backward voice location before a
  chord/rest is unsupported". Steps of 1/960 of a whole note or less are
  tuplet rounding and are ignored. The three Liszt movements in the DCML
  holdout now read; with them, the re-measured holdout gives the labelled
  local key at 8,010 of 10,480 positions (music21 6,862) and phrase cadences
  F1 0.318 (music21 recipe 0.048).

- Built-in browser synthesizer: the WASM `ScoreSynth` class plays a score with
  a caller-supplied SF2 SoundFont, block by block, with seeking and the note
  addresses sounding at any time. The npm package adds `acorde-wasm/player`
  (`AcordePlayer`: play, pause, stop, seek, volume, position callbacks) on Web
  Audio. `acorde_soundfont::ScheduledSynth` is the streaming engine behind
  full-SF2 WAV rendering. The full WASM build grows by about 228 KB.

- Performance MIDI: `serialize_performance_midi` (WASM
  `serialize_performance_midi`, CLI `acorde performance-midi`) writes what
  playback plays rather than the notation. Ornaments, grace notes, tremolo and
  arpeggios are played out; bends, slides, glissandi, vibrato, scoops, plops,
  doits, falls and microtones become pitch-bend messages (RPN range 24
  semitones). A note that bends while another sounds on its channel moves to a
  free channel. The tempo map keeps fermata holds, tempo ramps and swing.
- `realize_pitch_expressions` turns those marks into one pitch curve per
  playback event; offline render manifests carry it as `pitch_expressions`.
  Full-SF2 WAV rendering (`--full-sf2`) now plays bends, slides, glissandi,
  vibrato, jazz articulations and microtones instead of rejecting them, and
  accepts technical marks such as bowings.
- `PlaybackRealizationProfile::OrnamentArpeggioV2` plays ornaments in the key:
  the auxiliary note is the next scale step in the key signature (an earlier
  accidental in the bar is kept), trills alternate at about 14 notes per second,
  and mordents and turns are quick figures followed by the held main note.
  `audio-render --realize-ornaments` uses it.

## 3.2.0 - 2026-12-11

- Score previews: `render_preview_svg` with `PreviewOptions` renders the first
  measures of a score (4 by default, up to 64) on one small system without
  score-level text, for song lists and file pickers. WASM:
  `render_score_preview_svg` and `parse_{abc,musicxml,mxl,midi,mscz}_preview_svg`.
  CLI: `acorde preview`.
- npm: the WASM bindings are packaged as `acorde-wasm`, with an ES module entry
  for browsers and bundlers and an `acorde-wasm/node` entry for Node.js. The
  `npm package` workflow builds, smoke-tests and publishes it when a GitHub
  Release is published. `docs/without-rust.md` describes both.
- Beams for newly composed notes (#648): `Score::apply_auto_beams` (WASM
  `apply_auto_beams`) writes meter-aware beam states into voices that have no
  authored beams, so SVG rendering and plain MusicXML export show the same
  groups. Partially authored voices and `explicit_unbeamed` notes are kept.
  `auto_beam_groups` exposes the grouping the renderer's `auto_beam_unmarked`
  option uses.
- CLI `mcp`: tools for a language model to read and rewrite notes. `read_measures`
  returns a measure range as compact note tokens (`C4/4`, `[C4 E4 G4]/2~`, `r/8`)
  with note indices and ids, and `analyze_score` returns the analysis summary,
  roman numerals or phrase cadences. Both, and `render_svg_preview`, accept an
  editing `session_id` instead of a path. `preview_edit` adds `set_voice_notes`
  (replace a voice of a measure with tokens), `batch` (several commands as one
  reviewed, undoable step), and `add_note`, `add_pitch`, `set_duration`,
  `delete_note`, `toggle_tie`, `toggle_slur`, `toggle_articulation`,
  `set_chord_symbol`, `set_lyric`, `set_clef`, `set_barline` and
  `set_rehearsal_mark`; pitches and durations may be written as `"C#4"` and `"8"`.
- MusicXML: opt-in strict import. `musicxml::parse_musicxml_with_options` and
  `parse_mxl_with_options` with `MusicXmlParseOptions::new().with_strict(true)`
  fail with the new `Error::Strict` instead of importing what they can. It
  lists every element acorde does not import (including a `score-timewise`
  root), every enumerated or bounded value outside MusicXML's value space
  (`<step>H</step>`, `<octave>12</octave>`, an unknown `<type>`), every lossy
  construct that `parse_musicxml_with_report` reports about the music, and
  malformed XML. Layout, font, colour, and encoding metadata is accepted.
  Default options keep the lenient behaviour. CLI: `acorde validate --strict`
  prints each problem as `file:line:column: code: reason [path]`.
- Import diagnostics carry 1-based `line` and `column` fields (omitted from
  JSON when unknown), and MusicXML XML syntax errors name their line and
  column.

## 3.1.0 - 2026-12-06

- Analysis: `estimate_local_key_regions` (`analyze-local-keys --method
  regions`) finds key regions with Bellman-Budge profiles and one-measure
  windows. On the DCML holdout (J. C. Bach, Handel, Liszt) it gives the
  labelled local key at 7,545 of 10,480 positions, against 6,546 for music21's
  floating-key analysis. The phrase cadence rule scores F1 0.309 on the same
  holdout against 0.048 for the music21 recipe.
- Analysis: `chord_symbol_figure_from_chord` names a chord symbol for a
  spelled chord as music21's `chordSymbolFigureFromChord` does (5,011 of
  5,011 chords), `ThreeNoteLinearSegment` tells passing and neighbour tones
  as music21's `voiceLeading.ThreeNoteLinearSegment` does (8,264 of 8,264
  runs of three notes), and `beat_depth` gives music21's metrical beat depth
  (`labelBeatDepth`; 53,853 of 53,853 offsets). `contiguous_segments` and
  `find_segments` port music21's `search.serial` segment searcher and its six
  row matchers (5,280 of 5,280 searches).
- Print parity: the v80 holdout cohort is reserved. The Bach chorales run
  out, so chamber and part groups short of six take unused OpenScore string
  quartet movements and then unused Lieder songs (the voice part for the part
  group), by kent's choice on 2026-12-10.
- Print parity: the v80 holdout cohort (24 inputs) failed gate 3: 59 pages
  against Verovio's 68, but a short slur pushed aside by the dynamics under
  its notes hung below them, and a movement title overprinted a long composer
  credit. In measured print a slur now stays on its notes, moving out only
  past their articulations, and the dynamics are set outside it; the header
  measures the lyricist credit, so a centered title that would reach the
  credits moves above them (v80 print holdout).
- Print parity: the v81 holdout cohort (24 inputs) failed gate 1: 88 pages
  against Verovio's 111, but accents were drawn as upright carets that read
  as marcato marks. The vector accent (used when no SMuFL font is loaded, as
  in print) is now the horizontal ">" wedge (v81 print holdout).
- Print parity: the v82 holdout cohort (24 inputs) failed gate 3: 81 pages
  against Verovio's 95, but a bass dynamic set in the gap under a resting
  treble staff was lifted through that staff. A dynamic between two staves of
  its instrument now stays in the gap, which opens for it (v82 print holdout).
- Print parity: the v83 holdout cohort (24 inputs) failed gate 3: 55 pages
  against Verovio's 60, but two inputs took more pages than Verovio. A slur
  continued on the next system no longer bows over its own first note's stem,
  which had raised it up to fourteen spaces (v83 print holdout).
- Print parity: the v84 holdout cohort (24 inputs) failed gate 3: 80 pages
  against Verovio's 85, but a staccato under a low note was pushed beneath its
  syllable. A mark under a note now stays at the note and the lyric line moves
  down past it (v84 print holdout).
- Print parity: the v85 holdout cohort (24 inputs) failed gate 3: 73 pages
  against Verovio's 87, but a first ending with no stop ran to the end of the
  song and an unprinted ending was printed. An ending left open now closes at
  the repeat that sends the music back, and MusicXML endings marked
  `print-object="no"` are kept unprinted (`Measure::volta_hidden`) through
  import and export (v85 print holdout).
- Print parity: the v86 holdout cohort (24 inputs) failed gate 3: 71 pages
  against Verovio's 86, but a two-verse song took 3 pages against 2. Lyric
  lines in measured print now clear stems and marks from their tallest letters
  (0.75 em) instead of a whole font size, and verses sit 2.5 spaces apart
  instead of 2.9 (v86 print holdout).
- Print parity: the v87 holdout cohort (24 inputs) failed gate 1: 78 pages
  against Verovio's 95, but breath marks were drawn as a thin slanting stroke
  over the note. A breath mark is now a filled comma above the staff after its
  note (v87 print holdout).
- Print parity: the v88 holdout cohort (24 inputs) failed: 23 inputs took 67
  pages against Verovio's 78, but a Bach Allemande did not import because a
  staff carried five voices in one bar. MusicXML import now sends a voice
  numbered for another staff (1-4 for staff 1, 5-8 for staff 2) back to that
  staff as cross-staff notes when the staff it is written on would otherwise
  hold more than four voices (v88 print holdout).
- Print parity: the v89 holdout cohort (24 inputs) failed gate 3: 99 pages
  against Verovio's 107, but a song for solo, choir and piano took 22 pages
  against 15. In measured print a score of five or more staves now leaves out,
  after its first system, the staves a system has nothing for (v89 print
  holdout).
- Print parity: the v90 holdout cohort (24 inputs) failed gate 3: 78 pages
  against Verovio's 90, but a song whose piano bass changes clef in every bar
  took 6 pages against 5. In measured print a clef change at a barline inside
  a system is now drawn before the barline, in the room the bar reserves for a
  courtesy clef, instead of again after it; a small clef inside a bar clears
  the roll of the chord after it; a pedal release and press on one beat print
  as one "* Ped." sign; and when squeezing lines by two per cent saves no page,
  four per cent is tried (v90 print holdout).
- Print parity: the v91 holdout cohort (24 inputs) failed gate 3: 59 pages
  against Verovio's 66, but a four-verse song took 3 pages against 2. In
  measured print a second voice in unison with a sung note now shares its
  notehead instead of standing beside it (v91 print holdout).
- Print parity: the v92 holdout cohort (24 inputs) failed gate 1: 88 pages
  against Verovio's 104 and no input over Verovio's count, but a song's white
  words, written as invisible spacers, were printed in black. MusicXML words
  colored white or fully transparent are now left out (v92 print holdout).
- Print parity: the v93 holdout cohort (24 inputs) failed gate 3: 71 pages
  against Verovio's 85 and no input over Verovio's count, but a piano
  triplet's digit stood in the voice's line of words above it. In measured
  print a mark from another part's staff below now keeps about a staff space
  clear of the syllables, hyphens and extenders of a sung line above (v93
  print holdout).
- Print parity: the v94 holdout cohort (24 inputs) failed gate 3: 75 pages
  against Verovio's 87, but a song took 4 pages against 3. A tuplet that one
  voice opens on the other hand's staff and closes on its own staff now imports
  as one group on the voice's staff, its other-staff notes crossing, so it is
  drawn once with one number (v94 print holdout).
- Print parity: the v95 holdout cohort (24 inputs) failed gate 3: 76 pages
  against Verovio's 100, but in a song with the voice in 3/2 over a piano in
  9/4 a pedal press late in a piano bar was drawn in the next bar. A MusicXML
  pedal direction is now placed by its own staff's bar lengths, not by another
  part's (v95 print holdout).
- Print parity: the v96 holdout cohort (24 inputs) failed gate 1: 79 pages
  against Verovio's 99 and no input over Verovio's count, but pedal lines
  written with `sign="no"` were printed with a "Ped.". Such a line now keeps
  its hidden sign through MusicXML import and export and is drawn as a bracket
  with a starting hook (v96 print holdout).
- Print parity: the v104 holdout cohort (24 inputs) failed gate 1: 88 pages
  against Verovio's 122 and no input over Verovio's count, but a bar that
  repeats its tempo words beside one metronome mark printed the mark twice.
  The mark now prints once, with the first of those words (v104 print holdout).
- Print parity: the v103 holdout cohort (24 inputs) failed gate 3: 112 pages
  against Verovio's 158 and no input over Verovio's count, but a score that
  names its composer and lyricist only in typed credits printed neither.
  MusicXML import now takes them from those credits when the identification
  has no creator (v103 print holdout).
- Print parity: the v103 holdout cohort is reserved with vocal, chamber and
  part inputs from PDMX (public-domain MuseScore scores on Zenodo); the
  holdout fetch reads them from the pinned archive.
- Print parity: the v102 holdout cohort (12 inputs) failed gate 3: 36 pages
  against Verovio's 47 and no input over Verovio's count, but steep slurs, from
  a bass note up to the next treble note of its voice, were drawn as hairlines.
  A slur's thickness is now measured across its chord (v102 print holdout).
- Print parity: the v101 holdout cohort (24 inputs) failed gate 3: 90 pages
  against Verovio's 112 and no input over Verovio's count, but the sharp of a
  low note with its stem up touched the syllable under it. The lyric line now
  also clears an accidental hanging below a staff's lowest notes (v101 print
  holdout).
- Print parity: the v100 holdout cohort (24 inputs) failed gate 3: 72 pages
  against Verovio's 80, but one song took 5 pages against 4. A sung bar that
  changes meter reserved its new time signature and then half its first
  syllable after it. The syllable now reaches back under an inline key or
  time signature, and under the system header when its bar opens a system
  (v100 print holdout).
- Print parity: the v99 holdout cohort (24 inputs) failed gate 3: 83 pages
  against Verovio's 100, but one song took 3 pages against 2. A dynamic
  between the staves of a piano at a stem beamed across the gap was cleared
  past the stem onto the other staff's note, and its reservation grew the gap
  between the staves on every pass. Such a dynamic now stays in the gap and
  moves sideways past the stem (v99 print holdout).
- Print parity: the v98 holdout cohort (24 inputs) failed gate 1: 70 pages
  against Verovio's 87 and no input over Verovio's count, but a "Ped." whose
  lane a beam closed was carried two beats on, past the release, under the
  next press. Pedal signs in measured print now keep their written order
  and stay near their beat: a sign is no longer moved past its neighbours to
  find room, and clears the ink below instead (v98 print holdout).
- Print parity: the v97 holdout cohort (24 inputs) failed gate 3: 71 pages
  against Verovio's 89 and no input over Verovio's count, but a long lyricist
  credit ran over the composer's name and off the page. In measured print a
  lyricist credit too wide to stand beside the composer is now set smaller,
  down to half size, and broken between words if need be (v97 print holdout).
- Print parity: the v79 holdout cohort (24 inputs) failed gate 1: 68 pages
  against Verovio's 81, but notes crossing to a staff whose clef changes at
  that bar were placed in the staff's previous clef. Cross-staff notes now
  read the target staff's clef at their own beat, mid-bar changes included,
  and a mid-bar clef stands before the first note drawn on its staff after
  the change, including notes another staff writes across to it (v79 print
  holdout).
- Print parity: the v78 holdout cohort (24 inputs) failed gate 3: 100 pages
  against Verovio's 118, but a tie from a cross-staff note to the next staff
  widened the gap between the two staves it spans. Such a tie no longer
  reserves room on either staff (v78 print holdout). The v79 cohort is
  reserved.
- Print parity: the v77 holdout cohort (24 inputs) failed gate 3: 59 pages
  against Verovio 6.4.1's 73 with no input over Verovio, but a song lost its
  dedication.
- MusicXML import keeps every untyped first-page title credit: one set above
  the title becomes a dedication (`ScoreMetadata::print_dedication`, printed
  small and italic above the title and written back as a `dedication`
  credit), and the rest join the subtitle (v77 print holdout).
- Print parity: the v76 holdout selection was void (OpenScore Lieder had no
  unused collection left, so it held 2 of 6 vocal inputs) and was never run.
  From v77 each unused Lieder song is its own work.
- Print parity: the v75 holdout cohort (24 inputs) failed gate 3: 74 pages
  against Verovio 6.4.1's 88 with no input over Verovio, but first-page text
  was missing.
- MusicXML import takes the title and subtitle from first-page credits
  without a `<credit-type>` (the largest centred credit is the title, the
  next the subtitle) when no typed title credit exists, and keeps an empty
  `<part-name/>` empty instead of printing the part id (v75 print holdout).
- Print headers draw the lyricist at the left margin on the composer's line
  (v75 print holdout).
- Analysis: RomanText (`.rntxt`) import and export. `parse_romantext`
  builds the measures and chords music21 10.5.2 builds from a RomanText
  file, and `write_romantext` writes them back; `acorde read-romantext FILE
  [--rntxt]` prints JSON or RomanText. All 1,633 When-in-Rome files music21
  reads agree with it (263,354 chords: offset, length, figure, key, pitches,
  pivot), and Acorde refuses the 29 files music21 rejects.
  `roman_numeral_chord_with` and `Minor67Default` read the minor sixth and
  seventh degrees with music21's four rules.
- `[addN]` in a Roman numeral figure no longer adds a pitch twice when the
  same step is added again (`iv[add9][add2]`), as music21 does.
- Analysis: `extract_native_features` ports music21's own feature
  extractors (`features.native`: key quality, tonal certainty, note quarter
  lengths, chordify simultaneity statistics, chord-symbol bass motion,
  Landini cadence; all but `LanguageFeature`), and `extract_features` adds
  the jSymbolic instrument features (I1, I3, I6, I8, I11–I20) and P22. On
  60 Bach chorales all 34 new features agree with music21 10.5.2 (2,040 of
  2,040 values). `acorde analyze-features` prints them under
  `native_features`.
- MusicXML import and export keep each `<score-instrument>`'s `<midi-program>`
  (`PercussionInstrument::midi_program`).
- Print parity: the v74 holdout cohort (24 inputs) failed gate 3: 62 pages
  against Verovio 6.4.1's 69, but one song took 4 pages against 3, which
  Verovio reached only by overlapping lyric syllables. From v75 a page that
  Verovio saves only through its own collisions does not count against
  Acorde.
- Measured print keeps tempo words that surround a metronome mark on one
  line. Breaking a long tempo direction into lines lost the mark, which was
  then drawn again with the same words (v73 print holdout).
- Print parity: the v73 holdout cohort (24 inputs) failed gate 3: 54 pages
  against Verovio 6.4.1's 67 with no input over Verovio, but one song printed
  its tempo direction twice.
- Print parity: from the v73 holdout, Acorde chooses the measures of each
  system from the paper width as Verovio does, instead of being held to 8
  measures per system (Verovio had no cap). Over the 1,170 development
  inputs this takes 4,350 pages instead of 4,486.
- Measured print ends a lyric extender before the voice's next syllable of
  the verse even when a rest ends the melisma: a wide word centred on the
  note after the rest reached back over the line (v72 print holdout).
- Print parity: the v72 holdout cohort (24 inputs) failed gate 3: 60 pages
  against Verovio 6.4.1's 63, but one song took 8 pages against 7 because
  Acorde was held to 8 measures per system while Verovio set up to 10.
- Measured print keeps text over or under a staff clear of that staff's drawn
  rests: in Grieg's Lyric Pieces op. 57 no. 2 a Roman-numeral label moved over
  the upper staff was set on a quarter rest raised over it (v71 print holdout
  failure).
- Print parity: the v71 holdout cohort (24 inputs) failed gate 3: 71 pages
  against Verovio 6.4.1's 81 and no score took more pages, but one label was
  set on a rest.
- Measured print spaces a verse line across every voice of its staff, so a
  cue note's syllable stays on its verse line instead of dropping below the
  last verse; a voice of hidden rests no longer pushes the sung voice aside;
  and verse lines stand 2.9 staff spaces apart (was 3.1). Greger's "Min
  Schatz is en Jäger" took two pages where Verovio sets one (v70 print
  holdout failure).
- Print parity: the v70 holdout cohort (24 inputs) failed gate 3: 63 pages
  against Verovio 6.4.1's 78, but two songs took more pages than Verovio.
- Measured print spaces each lyric verse by its own syllables, across the
  melisma notes between them, and lets a word direction wider than a sung bar
  run on over the next bars: "Rule, Britannia!" (six verses) took a fourth
  page where Verovio sets three (v69 print holdout failure).
- Print parity: the v69 holdout cohort (24 inputs) failed gate 3: 72 pages
  against Verovio 6.4.1's 82, but one song took more pages than Verovio.
- Measured print keeps a fermata off a tuplet digit and an ottava off a
  digit lifted over a slur, and a pedal or ottava continuing on a later
  system now clears its staff's notes there and keeps clear of the key
  signature of the staff below: an "8vb" was drawn through that staff
  (Liszt, Sonetto 123; Medtner, op. 35 no. 4; v68 print holdout failures).
- Print parity: the v68 holdout cohort (24 inputs) failed gate 3: 87 pages
  against Verovio 6.4.1's 106, but two piano pieces set marks on one another.
- Measured print sets words written below a sung staff under its last lyric
  line: "a tempo" and "cresc." were placed in a gap between two syllables,
  where they read as part of the lyrics (Chaminade, "L'absente", a v67 print
  holdout failure).
- Print parity: the v67 holdout cohort (24 inputs) failed gate 3: 60 pages
  against Verovio 6.4.1's 70, but one song set directions among its lyrics.
- Measured print closes lines up to 98 per cent of their measured minimum
  white when that alone saves a page: Chaminade's "Colette" took a sixth
  page, one third empty, because its last five bars overran one system by
  about one per cent (a v66 print holdout failure). Across earlier cohorts 27
  scores lose a page and none gains one.
- Print parity: the v66 holdout cohort (24 inputs) failed gate 3: 77 pages
  against Verovio 6.4.1's 81, every pitch matched, but one song took a page
  more than Verovio.
- Measured print keeps directions and analysis labels off the clef and key
  signature at a system start: a label with no room between the staves was
  moved left onto the treble clef (Mozart, K. 533, bar 81, a v65 print
  holdout failure).
- Print parity: the v65 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 58 pages against Verovio 6.4.1's
  66, and every pitch matched.
- Measured print starts a long slur over a high note just beside its low end
  instead of spiking over it: a slur from an inner voice of the upper staff to
  the bass, set above a melody climbing just after its start, bowed some
  twenty spaces over its system (Schumann, "Bittendes Kind", bar 11, a v64
  print holdout failure).
- Directions keep a word's gap beside pedal and ottava labels and lines, so
  "tenuto" no longer runs into a "Ped." starting with it (Medtner, op. 35
  no. 3, bar 65).
- Print parity: the v64 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 68 pages against Verovio 6.4.1's
  71, and every pitch matched apart from one source's tuplet rounding.
- Measured print keeps text clear of ledger lines as well as noteheads, so an
  analysis label no longer touches a high note's ledger line (Bach, English
  Suite no. 1, Courante II, a v63 print holdout failure).
- A text ornament ("tr") stays with its note: in a gap too narrow for it the
  gap opens instead of the mark moving past the next staff (Bach, French
  Suite no. 1, Gigue, bar 2).
- Measured print keeps a word written without a placement and nudged up
  from its staff over that staff (Grieg, op. 12 no. 2, "Allegro moderato").
- A pedal line is drawn although its stop also arrives as a hidden timed
  pedal event (the same piece lost its closing "Ped.___"). Lines whose
  signs are hidden were dropped the same way: Grieg's "Bryllupsdag på
  Troldhaugen" (op. 65 no. 6) and other pieces printed no pedal lines.
- Measured print sets the rests of two voices that begin together on one
  staff above and below each other instead of overprinting them
  (Tchaikovsky, op. 62 no. 4).
- A hairpin ending on a chord that another voice's chord is set beside runs
  to the next onset instead of stopping at the displaced chord as a tick
  (Faisst, "Viel tausend Blümlein", bar 25).
- Measured print sets pedal signs written for a piano's upper staff under
  its lowest staff, on their beats (Ferrari, "Lontan dagli occhi").
- Print parity: the v63 holdout cohort (24 inputs) failed gates 1 and 3 in
  the per-page review. All 24 inputs rendered in 45 pages against Verovio
  6.4.1's 52, and every pitch matched. The Tchaikovsky analysis label moved
  past its barline and the steep closing slurs remain open: confining them
  cost pages across earlier cohorts.

- Measured print keeps a staccato, tenuto or accent at the notehead above
  its note and moves a chord symbol or dynamic clear of it, instead of
  pushing the mark over the text (Kozeluch, Sonata op. 30 no. 2, bar 130, a
  v62 print holdout failure).
- Measured print draws a beamed group on one staff whose authored stems
  point both ways in the first note's direction when its up- and down-stem
  heads leave no room for a knee, so the beam no longer runs through the
  noteheads (Mozart, K. 457/i, bars 177-181, under one-note 8vb lines).
- An octave line no longer than its label draws only the label, instead of
  dashes running back through it.
- Print parity: the v62 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 73 pages against Verovio
  6.4.1's 82, and every pitch matched.

- Measured print starts an inner voice's slur over the stem of another
  voice's chord that surrounds its first or last note when the curve would
  otherwise rise over that stem in a narrow spike (Grieg, "Valse
  melancolique", bar 16, a v61 print holdout failure).
- Measured print moves an analysis label past a word of the neighbouring
  staff that it would sit beside on one line in the gap between two staves,
  so "V/VII" and "cresc." no longer read as one word (same bar).
- Print parity: the v61 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 74 pages against Verovio
  6.4.1's 80; the one pitch audit difference is a septuplet rounding in the
  source export.

- Measured print ends a lyric hyphen before a syllable of the same verse
  sung by another voice of the staff, instead of drawing it through that
  syllable on the way to the voice's own next syllable (Louisa Gray, "Sleep
  on, and dream of me", a v60 print holdout failure).
- Print parity: the v60 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 66 pages against Verovio
  6.4.1's 77, with every pitch matching.
- Measured print starts a word written above a staff ("cresc.") on its
  default lane just over the staff instead of a fixed lane above the
  dynamics, leaving its clearance to the final ink pass; choral systems no
  longer widen every staff gap for it (Sullivan, "The Long Day Closes", a
  v59 print holdout finding).
- A beam over two stems at nearly the same x stays flat instead of taking a
  near-vertical slope across the page (Debussy, Masques).
- Print holdout preparation also drops MuseScore 3.2.3's nameless bracket
  element when the source moved the bracket by hand (a v59 print holdout
  failure).
- Print parity: the v59 holdout cohort (24 inputs) failed gate 1: one input
  could not be prepared. The other 23 rendered in 63 pages against Verovio
  6.4.1's 66, with every pitch matching.
- Measured print shows a courtesy clef before the last barline of a system
  that ends before a clef change, and spaces the bar before a clef change to
  hold it (Rachmaninoff, Variations on a Theme of Corelli, a v58 print
  holdout finding).
- Layout keeps an authored beam over a rest inside it instead of ending the
  beam at the rest, which printed the notes around it with flags
  (Rachmaninoff, Variations on a Theme of Corelli, a v58 print holdout
  failure).
- Print parity: the v58 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 56 pages against Verovio
  6.4.1's 65, with every pitch matching.
- MusicXML import and measured print show a segno and a coda as their signs,
  not as the words "Segno" and "Coda", and keep a second jump instruction of
  a bar ("Fine" and "D.S." in one bar) instead of dropping one (a v57 print
  holdout failure).
- Print parity: the v57 holdout cohort (24 inputs) failed gate 1 in the
  per-page review. All 24 inputs rendered in 68 pages against Verovio
  6.4.1's 79, with every pitch matching.
- Playback follows every tempo of a bar from its own position and with its
  decimal: a bar's later `<sound tempo>` no longer replaces the tempo the bar
  starts with, and 46.7 no longer plays as 47 (Debussy, Les collines
  d'Anacapri: bar 2 now starts at 2.155 s, not 1.791 s). `Measure` gains
  `tempo_changes`, MusicXML export writes each of them back as a
  `<sound tempo>` at its position, and score diffs and patches carry them.
- Measured print keeps harmony and analysis labels off the line of tuplet
  digits beside them, on their own staff or the neighbouring one, and widens
  the gap between the staves to stack the two ("viio6 3" no longer reads as
  "viio63"; J. C. Bach, Keyboard Sonata W.A 11, a v56 print holdout failure).
- Print parity: the v56 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 57 pages against Verovio
  6.4.1's 61, with every pitch matching.
- Measured print draws the dashed line after a word ("cresc. - - -") level
  with a word on its own side of the staff, not with one on the other side
  of the bar, interrupts it at beams and tuplet brackets, and on a later
  system runs it clear of them (Liszt, Les cloches de Genève, a v55 print
  holdout failure).
- Print parity: the v55 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 87 pages against Verovio
  6.4.1's 97, with matching pitches apart from source defects.
- MusicXML import keeps every metronome mark of a bar, not only its last;
  print shows a bar's successive marks of one beat unit as one range from the
  first to the last ("♩=46.7–66.7"), and a decimal written as words after a
  mark (".7") completes its number instead of printing on its own (Debussy,
  Les collines d'Anacapri, a v54 print holdout failure).
- Print parity: the v54 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 62 pages against Verovio
  6.4.1's 67, with matching pitches apart from a source defect.
- Measured print lets a word direction more than twice as wide as its bar's
  notes (and at least 20 staff spaces) run on over up to four following bars,
  whose own words stack clear of it, instead of widening its bar; at the end of
  a system such words move left to end at the staff (Liszt, Gondoliera, a v53
  print holdout failure).
- Print parity: the v53 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 109 pages against Verovio
  6.4.1's 126, with matching pitches apart from source defects.
- MusicXML import no longer prints an assumed 4/4 before a part's first
  `<time>`, and the C clef's bars span four spaces centred on its reference
  line, so soprano and tenor clefs reach below or above the staff as engraved
  (Peri, Euridice, a v52 print holdout failure).
- Print parity: the v52 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 71 pages against Verovio
  6.4.1's 80, with matching pitches apart from source defects.
- Measured print lets a heading written above the first bar's top staff (a
  chorale's number and title) span later bars instead of widening that bar,
  no longer prints the placeholder title "Untitled Score", and keeps a
  composer credit without a title inside the top margin (Bach chorales, a v51
  print holdout failure). A row whose minimum widths fill the line to within
  rounding no longer fails to fit.
- Print parity: the v51 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 83 pages against Verovio
  6.4.1's 142, with matching pitches.
- Measured print condenses a score whose full system is taller than the page
  (an opera scene of many roles): each system leaves out the staves it has
  nothing for and names the parts it shows, instead of failing with
  InvalidSystemHeight (Peri, Euridice, a v50 print holdout failure).
  `PaperSize::dimensions_mm` is now public.
- Print parity: the v50 holdout cohort (24 inputs) failed gate 1. Acorde
  could not print scene 5 of Peri's Euridice, whose 17 parts make one system
  taller than the page. The other 23 rendered in 92 pages against Verovio
  6.4.1's 105, with matching pitches. Its chamber and part pool adds DCMLab's
  Peri Euridice and Bach chorales.
- Measured print draws a superscript letter or digit that the text font has
  no glyph for, such as the "t" of "Mouvᵗ", as its plain form instead of
  failing the score (Debussy, "Minstrels", a v49 print holdout failure).
- Print parity: the v49 holdout cohort (24 inputs) failed gate 1, because one
  input could not be rendered. The other 23 rendered in 178 pages against
  Verovio 6.4.1's 214, with matching pitches.
- Measured print sets grace notes that end a measure after its last note,
  reserving their width and that of their written accidentals, instead of
  drawing them on top of that note (Bishop, "Home, Sweet Home", a v48 print
  holdout failure). Grace runs before a note also reserve their accidentals.
- Print parity: the v48 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 162 pages against Verovio
  6.4.1's 188, with matching pitches.
- Measured print keeps an ottava line clear of tuplet digits and brackets on
  its side, also when the tuplet belongs to another voice than the notes the
  ottava starts on (Faltis, "Zeig mir dein wahres Bild", a v47 print holdout
  failure).
- Print parity: the v47 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 172 pages against Verovio
  6.4.1's 213, with matching pitches.
- Measured print counts ties over notes outside their staff in the gap to the
  neighbouring staff, so lyrics above clear them instead of running through
  them (Berlioz, "Absence", a v46 print holdout failure).
- Print parity: the v46 holdout cohort (24 inputs) failed gate 3. All 24
  inputs rendered in 147 pages against Verovio 6.4.1's 177, with matching
  pitches apart from rounded tuplet durations in a Grieg lyric piece.
- Measured print arches a slur climbing from a lower staff to a higher one over
  the climb also when both ends are the first voice of their staff, instead of
  hooking under the bass and up through the marks between the staves
  (Horrocks, "The Bird and the Rose", a v45 print holdout failure).
- Print parity: the v45 holdout cohort (22 inputs) failed gate 3 in the
  per-page review. All 22 inputs rendered in 87 pages against Verovio
  6.4.1's 109, with matching pitches apart from rounded tuplet durations in
  two Debussy preludes.
- Measured print starts and ends a slur over another voice's stems when both
  of its ends stand under stems pointing to its side, instead of rising from
  beside its noteheads over them in a spike (W. F. Bach, Keyboard Sonata in D
  major, a v44 print holdout failure).
- Measured print keeps the start of a line clear of the previous system's
  figures and lyrics right of a system's bar number, which read as one of
  them (Schütz, "Ich beuge meine Knie", a v44 print holdout failure).
- Print parity: the v44 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 91 pages against Verovio
  6.4.1's 108, with matching pitches in every input.
- Measured print keeps a bar number set in the margin beside a system's first
  staff in the margin, instead of pulling it in to the indent for part
  abbreviations onto the clef (Schütz, "Das Blut Jesu Christi", a v43 print
  holdout failure).
- Print parity: the v43 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 102 pages against Verovio
  6.4.1's 121; every pitch matched apart from one septuplet with rounded
  source durations.
- Measured print shrinks a movement title wider than the content area to the
  content width, as it already did for a long work title, instead of running
  it from one edge of the paper to the other (Couperin, "Le Parnasse", a v42
  print holdout failure).
- Print parity: the v42 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 98 pages against Verovio
  6.4.1's 123, with matching pitches in every input.
- Measured print starts a slur that runs on from a grace note past its
  principal note below the principal's stem tip when that stem points toward
  the slur, instead of diving several spaces to clear it from the grace head
  (Couperin, Concert Royal no. 4, Sarabande, a v41 print holdout failure).
- Print parity: the v41 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 124 pages against Verovio
  6.4.1's 140, with matching pitches in every input.
- MusicXML import keeps the spaces around escaped characters in direction
  words: "passage &lt;i&gt;piano" no longer reads "passage<i>piano", and
  "Instruments &amp; voices" no longer "Instruments&voices" (Kinkel,
  "Rette Vater", a v40 print holdout failure).
- Print parity: the v40 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 131 pages against Verovio
  6.4.1's 162, with matching pitches in every input.
- Measured print keeps a direction written between the staves of an
  instrument in its own bar: crowded out after its beat, it clears
  vertically instead of moving over the barline into the next bar
  (Lehmann, "When Love is Kind", a v39 print holdout failure).
- Print parity: the v39 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 85 pages against Verovio
  6.4.1's 97, with matching pitches in every input.
- Measured print keeps directions such as "cresc." off lyric hyphens and
  melisma lines as well as syllables, moving such a mark above its staff
  (Franz, "Frage nicht", a v38 print holdout failure).
- Print parity: the v38 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 82 pages against Verovio
  6.4.1's 94, with matching pitched events in every input.
- Measured print places pedal marks like ottava marks, after the slurs on
  their side are known, moving a "Ped." label and line beyond a long slur
  under the staff instead of letting the slur run through them (Debussy,
  "Ondine", a v37 print holdout failure).
- Print parity: the v37 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 87 pages against Verovio
  6.4.1's 105, with matching pitches in every input.
- Measured print keeps a dynamic or label between two staves of an instrument
  clear of the marks placed in that gap for the neighbouring staff, instead of
  drawing a lower staff's "p" over an upper staff's harmony label (Pergolesi,
  "Eja mater fons amoris", a v36 print holdout failure).
- A slur or tie carried over a system break resumes after the new system's
  clef and key signature instead of starting at the staff's edge and crossing
  them; the curve keeps its shape and does not rise higher (Schütz, "Eins
  bitte ich vom Herren", a v36 print holdout failure).
- Print parity: the v36 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 94 pages against Verovio
  6.4.1's 115, with matching pitches in every input.
- Measured print keeps a chord symbol between the staves clear of a slur on
  the neighbouring staff, moving it within the gap or widening the gap,
  instead of letting the slur run through it (Tchaikovsky, The Seasons no. 6,
  a v35 print holdout failure).
- Measured print ends a melisma line before another voice's syllable of the
  same verse on the staff (a v35 print holdout failure).
- Print parity: the v35 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 84 pages against Verovio
  6.4.1's 99, with clean pitched-event audits.
- Measured print ends a dashed continuation ("cresc. - - -") before a lyric
  syllable, hyphen or melisma line at its height, instead of running over an
  upper staff's lyrics (Pergolesi, "Quando corpus morietur", a v34 print
  holdout failure).
- Print parity: the v34 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 82 pages against Verovio
  6.4.1's 95, with clean pitched-event audits.
- Measured print keeps a short slur that climbs from a left-hand chord to a
  right-hand note past a cross-staff note gently bowed, letting its inner
  end rise with the climb, instead of a narrow spike far above the staff
  (Debussy, "Pour les notes répétées", a v33 print holdout failure).
- Print parity: the v33 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 125 pages against Verovio
  6.4.1's 145, with clean pitched-event audits.
- Print parity: the v32 holdout cohort (24 inputs) failed gate 1. MuseScore
  3.2.3 wrote a nameless element on the middle notes of a bracketed chord in
  Debussy's "La sérénade interrompue", so the shared input was not
  well-formed. The other 23 inputs rendered in 85 pages against Verovio
  6.4.1's 92. Holdout preparation now drops that element.
- Measured print draws a slur that ends (or starts) on an unprinted rest
  level with its printed end, instead of from the rest's nominal height,
  which made it sag far below the staff (Pergolesi, "Quis est homo", a v31
  print holdout failure).
- Print parity: the v31 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 103 pages against Verovio
  6.4.1's 123, with no text-collision candidates. Chamber scores and parts
  now come from DCMLab's Couperin concerts, Pergolesi Stabat Mater and
  Schütz Kleine geistliche Konzerte.
- Measured print places the dynamics and words of a staff with no notes of
  its own in a bar (its music written from the other staff) at their beats
  on the bar's shared spacing, instead of a downbeat forte at the end of the
  bar and a late "dim." at its start. A dashed continuation of such a word
  follows the word rather than the far staff (Debussy, "Poissons d'or", a
  v30 print holdout failure).
- Print parity: the v30 holdout cohort (24 inputs) failed gate 1 in the
  per-page review. All 24 inputs rendered in 77 pages against Verovio
  6.4.1's 88.
- Measured print arches a slur over a rising cross-staff line when it runs
  from a note on the lower staff to a higher note on the upper staff, and
  lifts its lower end along the climb so the curve clears the notes inside
  it, instead of hanging below the system (Chaminade, "Les Rêves", a v29
  print holdout failure).
- Print parity: the v29 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 74 pages against Verovio
  6.4.1's 92, with no text-collision candidates.
- MusicXML figured-bass prefixes and suffixes print as signs: `backslash`
  and `slash` as the raised-figure strokes, `cross` and `plus` as `+`, and
  the slashed and doubled accidentals as accidentals, instead of their
  words (Corelli, a v28 print holdout failure).
- Print parity: the v28 holdout cohort (24 inputs) failed gate 1 in the
  per-page review. All 24 inputs rendered in 100 pages against Verovio
  6.4.1's 114, with no text-collision candidates.
- Measured print treats only a cross-staff slur's own two voices, each on
  its own staff, as the slur's notes. The other staff's voice with the same
  number no longer lifts the slur far over its chords (Guy d'Hardelot,
  "In 1822", a v27 print holdout failure).
- Print parity: the v27 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 89 pages against Verovio
  6.4.1's 107, with no text-collision candidates.
- Measured print lets a long slur bow with its length only when its own
  line crosses the staves. A slur joining a right-hand note to a left-hand
  note keeps the usual limit instead of hanging far below the lower staff to
  clear the bass (Satie, "Tendrement", a v26 print holdout failure).
- Print parity: the v26 holdout cohort (24 inputs) failed gate 3 in the
  per-page review. All 24 inputs rendered in 69 pages against Verovio
  6.4.1's 89, with no text-collision candidates.

- Analysis: music21's concrete scales. `ConcreteScale::new(kind, tonic)`
  covers the seven diatonic modes, the six hypo modes, harmonic and melodic
  minor (different ascending and descending), both octatonic modes,
  whole-tone and chromatic, ported from music21's interval networks with
  their spelling rules. It answers `pitches` over a range and direction,
  `pitch_from_degree`, `scale_degree_from_pitch`, `next_pitch`,
  `derive_ranked` and `derive_all`. New CLI commands `scale` and
  `derive-scale` and WASM export `scale_pitches`. A committed music21 10.5.2
  oracle of 19,959 queries agrees on every row.

- Analysis: `roman_numeral_chord(figure, key)` realizes a Roman numeral
  figure as pitches the way music21's `RomanNumeral(figure, key)` does:
  inversions, chord qualities (`viio7`, `iiø65`, `V+`, `Vd7`), front
  alterations (`bVI`), secondary numerals (`V65/V`, `viio7/V/V`), augmented
  sixths, the Neapolitan, `Cad64`, figured-bass alterations (`V7b9`),
  `[addN]`, `[noN]` and bracketed alterations, with music21's raised sixth
  and seventh degrees in minor. New CLI command `realize-roman` and WASM
  export `realize_roman_numeral`. A committed music21 10.5.2 oracle of 17,099
  figure–key pairs agrees on every row, including the 1,542 figures music21
  refuses.

- Measured print continues a dashed "cresc. - - -" on later systems at its
  word's side of the staff, clear of noteheads and of staccato dots and other
  marks under or over them, instead of at the depth of its end note. Words
  beside a volta bracket no longer sit on its line (Beethoven, Sonata no. 13,
  a v25 print holdout failure).
- Print parity: the v25 holdout cohort (24 inputs) failed gate 1 in the
  per-page review. All 24 inputs rendered in 81 pages against Verovio
  6.4.1's 96, with no pitched-event differences or text-collision candidates.

- Analysis: music21's Roman numeral and melodic analysis now run on whole
  scores. `analyze_roman_numerals` reads every `chordify` slice in the
  estimated key, a given key (`SpelledKey::parse("f# minor")`) or a key per
  measure; `analyze_melody` gives each staff's nPVI, melodic interval
  variability, Thomassen accents, ambitus and rest-separated segments; and
  `VoiceLeadingQuartet` adds music21's parallel-unison, hidden-interval,
  crossing, overlap, leap and motion-type tests. New CLI commands
  `analyze-roman` and `analyze-melody` and WASM exports `analyze_roman_numerals`
  and `analyze_melody`. `SoundingSlice` now carries spelled `pitches`. On 60
  Bach chorales they agree with music21 10.5.2 on all 4,980 slices (with and
  without secondary dominants) and all 266 parts.

- MusicXML import treats a note written with `notehead="none"` and
  `stem="none"` as hidden, and measured print draws no tie to or from a hidden
  note. Such notes that only carry a sounding `<tie>` were printed as visible
  tied notes (a v24 print holdout failure).
- Notes moved to a spare voice slot to resolve an overlap keep their written
  voice number instead of a synthetic one.
- Print parity: the v24 holdout cohort (24 inputs) failed gate 1 on the
  pitched-event audit. All 24 inputs rendered in 88 pages against Verovio
  6.4.1's 102, with no text-collision candidates.

- MusicXML import no longer fails when a fifth numbered voice on a staff
  needs the slot that hidden notes or rests moved out of an overlapping voice
  had taken. Those hidden events are dropped with a
  `musicxml.dropped-hidden-voice` diagnostic, since the model holds four
  voices per staff (Debussy, "Danseuses de Delphes", a v23 print holdout
  failure).
- Measured print leaves out an overtie or other double diacritic (U+035D to
  U+0362) entered alone as direction words when the print font has no glyph
  for it, as it already did for the undertie, instead of failing the score.
- Measured print keeps a word that sits inside its own bar from being moved
  sideways into an earlier bar to find room. Key signatures now count as
  occupied when a word looks for a free place beside notes.
- Print parity: the v23 holdout cohort (24 inputs) failed gate 1. Two
  Debussy preludes did not render. The other 22 inputs used 60 pages against
  Verovio 6.4.1's 69, with no text-collision candidates.

- A cue note written as a member of a full-size chord (`<cue/>` with
  `<chord/>`) keeps its cue size: it is imported as a cue note of the same
  written voice at the chord's onset, stands in the chord's column and keeps
  its tie. It was printed at full size as part of the chord (Chaminade,
  "Fleur jetée", a v22 print holdout failure).
- Measured print no longer indents a whole system for a word drawn far left
  of its measure, since the word is kept inside its measure anyway (Handel,
  "The Harmonious Blacksmith" Aria, where the tempo words indented the first
  system by about 26 mm).
- A dashed "cresc. - - -" stays level with its word and breaks around the
  stems and flags of another voice instead of running through them.
- Print parity: the v22 holdout cohort (24 inputs) rendered every input in
  82 pages against Verovio 6.4.1's 95, with no text-collision candidates, but
  failed gate 1 on the Chaminade cue note above.

- Figured bass prints the figures of one group as a column, read top to
  bottom. They were joined into one row, so a 4/2 followed by a 6 read as
  three figures on successive notes (Corelli op. 3 no. 3, a v21 print
  holdout failure).
- Every system of more than one staff opens with a line joining all its
  staves, also when the parts form no group, as in a trio sonata exported as
  four separate parts.
- Measured print no longer squeezes every system to its ink minimum when the
  page has room. It estimates how many systems the same number of pages
  holds and lets the lines relax into them, so a 12/8 giga that filled a
  quarter of its page with six crowded bars per line now uses eight systems
  on the same page (Corelli op. 4 no. 4, a v21 failure).
- Print parity: the v21 holdout cohort (24 inputs) rendered every input in
  79 pages against Verovio 6.4.1's 95, with no text-collision candidates or
  pitched-event differences, but failed gates 1 and 3 on the two Corelli
  findings above.
- `FinalPagePolicy::Balance` is now the default (also for the CLI's
  `--final-page-policy`): automatic pagination redistributes systems so the
  final page does not hold a single system, as in Grieg's "Salon" (a v20
  print holdout failure). Set `FinalPagePolicy::AllowSingleSystem` to fill
  every page to capacity as before.
- Measured print continues a dashed "cresc. - - -" from the word's placed
  position, below any noteheads it passes and before the next word, instead
  of at the start note's depth through notes and slurs (Handel, "The
  Harmonious Blacksmith" variations 1 and 5, a v20 failure).

- MusicXML import applies a key change to every staff of a part. Only the
  first staff took the new key, so a piano's lower staff kept the old key
  signature after a modulation and opened with the score's last key (Grieg,
  Lyric Pieces op. 12 no. 6, a v20 print holdout failure).
- Print parity: the v20 holdout cohort (24 inputs) rendered every input in
  79 pages against Verovio 6.4.1's 92, with no text-collision candidates, but
  failed gates 1 and 2: the key-signature import above, dashed "dim." and
  "cresc." extensions drawn through noteheads and slurs in two Handel
  variations (open), and a one-system final page in Grieg's "Salon" (open).
- Measured print sizes the gap between a piano's staves by the beams and
  stems that join them, so an ottava or hairpin hung between the staves
  clears both the staff lines and the beams, and draws long slurs over runs
  that climb from the lower staff above the upper one clear of the high
  noteheads (Debussy, Étude "pour les huit doigts", bar 34, a v19 failure).

## 3.0.0 - 2026-12-02

Breaking changes; see the [3.0.0 migration notes](docs/migrations.md#v300-extensible-public-types-and-experimental-arrangement-apis).

- Analysis: music21's melodic measures on note sequences: `npvi` and
  `melodic_interval_variability` (Patel), `thomassen_melodic_accents`,
  `pitch_span` (ambitus) and `simplify_enharmonics` (music21's enharmonic
  simplifier, melodic and chord rules), plus
  `PitchClassSet::distinct_transpositions`. A committed music21 10.5.2 oracle
  built from every part of 60 Bach chorales and random sequences agrees on
  all 7,088 rows.

- Analysis: `roman_numeral_from_chord` reads any spelled chord as a Roman
  numeral the way music21's `romanNumeralFromChord` does (inversion figures,
  altered and borrowed degrees, augmented sixths, minor-key sixth and seventh
  degrees, optional secondary dominants), with music21's functionality score
  and Riemannian harmonic function (`T`, `Sp`, `dP`, …). `SpelledQuartet`
  adds `opens_incorrectly` and `closes_incorrectly`. A committed music21
  10.5.2 oracle (8,304 chords, 6,521 quartets) agrees on every row.

- Analysis: `SpelledChord` names and classifies spelled chords the way
  music21's `Chord` does (root, bass, inversion, quality, common name, triad,
  seventh and augmented-sixth tests), `SpelledInterval` gives music21 interval
  names, and `SpelledQuartet` runs music21's full `VoiceLeadingQuartet` test
  set (hidden fifths and octaves, voice overlap and crossing, resolution of
  P4/A4/d5/m7 with an optional key, motion type). Committed music21 10.5.2
  oracles cover 5,237 chords, 1,999 intervals and 8,521 quartets, and all
  agree.

- Security: the ABC reader no longer hangs on a zero meter or unit-length
  denominator. `M:4/0` or an inline `[M:3/0]` made `parse_abc` loop forever
  while growing memory, so one untrusted ABC text could stall a native, CLI
  or WASM host. A zero meter numerator or denominator and a zero `L:`
  denominator now return `Error::Abc`, and `Measure::empty` no longer loops on
  an infinite measure length. Reported by antocreadev.
- Print parity: the v19 holdout cohort (24 inputs) rendered every input in
  112 pages against Verovio 6.4.1's 134 but failed gate 2. In a cross-staff
  passage of Debussy's "Pour les huit doigts" an "8va" mark sat on a staff
  line, a slur crossed noteheads and a diminuendo crossed stems; these stay
  open.
- Measured print sets words held over a piano's lower staff (such as
  "dolce" between the staves) above that staff's slurs as well as its notes.
  A short slur rising over the top line touched "dolce" in Brahms's "Heimweh
  III", a v18 print holdout failure. The v18 cohort (24 inputs, chamber
  scores and parts from DCMLab's Corelli, Pleyel and Mendelssohn corpora)
  rendered every input in 83 pages against Verovio 6.4.1's 96 but failed
  gate 2; a crescendo crossing the stem of a cross-staff chord in Schulhoff's
  "Stomp" remains open. The v18, v17, v16, v10 and v11 development screens
  are otherwise unchanged.
- Measured print no longer fails a score as too wide when a direction finds
  no free lane in a row that a cross-staff slur closes elsewhere but no curve
  stands in its own way (a v17 print holdout failure: the three-line footnote
  of Debussy's "Serenade for the Doll"). It keeps its authored position and
  the vertical passes clear the ink around it. On the v17 development inputs
  all 21 scores render with no text collision candidates and Acorde uses 177
  pages (Verovio 6.4.1: 208); the other screens are unchanged.
- MusicXML import and measured print fix two v16 print holdout failures. A
  `<forward>` after a `<backup>` that reached before the bar start (clamped
  with a `musicxml.backup-underflow` warning) first moves back up through the
  clamped amount, so MuseScore's export of Debussy's "Doctor Gradus ad
  Parnassum" imports instead of failing with a forward cursor overflow. Key
  signature accidentals are now obstacles for directions, so words moved
  beside another direction at a system start no longer land on high sharps.
  A dynamic's text can still touch a slur end. On the v16 development inputs
  all 23 prepared scores render with no text collision candidates and Acorde
  uses 202 pages (Verovio 6.4.1: 231); the 99-score screen's text/notation
  candidates fall from 10 to 7.
- Measured print keeps more text clear of slurs. A slur whose apex only
  dips into the gap toward the next staff of its part stays its own staff's
  ink instead of joining the two staves, so it reserves room in the gap. An
  ottava label and line are placed after the slurs and moved out past any
  slur (including a cross-staff one), note or earlier ottava on their side of
  the staff. Across the development screens text/slur and text/stem contact
  candidates fall from 44 to 15; v15 uses 244 pages (Verovio 6.4.1: 277), v14
  442 (496), v12 385 (448), v10 and v11 907 (990), and the 99-score screen
  1544 (1811).
- The v16 print holdout cohort is selected (24 works). Chamber scores and
  parts now come from DCMLab ABC movements of the Beethoven quartets that no
  earlier cohort drew from any edition (Nos. 7, 8, 10, 11 and 15); a part is
  cut from MuseScore's export of the whole movement.
- Measured print fixes two v15 print holdout failures. A bracketed part group
  no longer repeats its first part's abbreviation beside the bracket at 0.7
  staff space (1.26 mm, under the text floor), since print labels every part.
  A slur whose ends sit nearer another part's staff, as over high ledger-line
  notes under a voice, is no longer taken for a connector between the parts,
  so it reserves room and clears the lyrics above. A chord symbol between the
  staves can still touch a cross-staff slur. On the v15 development inputs all
  23 scores render with no text collision candidates and Acorde uses 244 pages
  (Verovio 6.4.1: 277); v14 uses 440 (496), v12 384 (448), v10 and v11 905
  (990), and the 99-score screen 1542 (1811).
- Measured print fixes the v14 print holdout failures. A tuplet number set
  above (below) its notes is no longer reserved against a staff it lies wholly
  below (above), so triplets on a piano's lower staff stay in the gap instead
  of jumping over the upper staff. A hairpin now clears beams on its side of
  its staff and is held from the staff's own ink rather than its top line.
  MusicXML import keeps the written tuplet number (new
  `TupletNumberDisplay::Written`) when a nested group's rounded `<duration>`
  implies another ratio, so Ravel's double-dotted 32nds read "3", not "105".
  A time signature restated without a change is no longer printed again at
  system starts. On the v14 development inputs all 24 scores render with no
  collision candidates and Acorde uses 437 pages (Verovio 6.4.1: 496); v12
  uses 383 (448), v10 and v11 903 (990), and the 99-score screen 1532 (1811).
- Measured print keeps each lyric verse on one line when a dynamic is authored
  below a sung staff. The dynamic now sits between the staff and the lyrics and
  the row's lyric line moves down to clear it; before, the syllable under the
  dynamic dropped to the next verse's line. The v13 print holdout run found
  this in a Lied (lc5004632). On the v13 development inputs all 24 scores
  render with no collision candidates and Acorde uses 460 pages (Verovio 6.4.1:
  563); v12 uses 382 (448), v10 and v11 901 (990), and the 99-score screen
  1534 (1811).

- MusicXML import keeps a visible chord note visible when the chord's first
  note is hidden (`print-object="no"`): the visible member is drawn from a
  spare voice, mirroring the existing handling of a hidden member of a visible
  chord. The v12 print holdout run found a C. P. E. Bach sonata losing such a
  note.
- Measured print fixes the other v12 holdout failures: an elision tie entered
  as direction words (U+035C) prints as the SMuFL lyric elision instead of
  failing the score; a work title wider than the content width (a whole
  anthology name) shrinks to fit instead of running past the paper edges; and
  chord symbols and directions clear volta ending numbers. On the v12
  development inputs all 24 scores render with no collision candidates and
  Acorde uses 381 pages (Verovio 6.4.1: 448); the v10 and v11 inputs stay
  clear (901 vs 990 pages) and the 99-score screen keeps 1534 pages (Verovio:
  1811) with text/text candidates down from 1 to 0.

- Measured print clears the collisions the v11 print holdout run found. A
  fingering on a grace note is placed where the note's reduced size draws it,
  so it no longer lands on the accidental of the following note; diamond
  (harmonic) noteheads count as note ink for nearby directions; and a direction
  handed down to the next staff of its instrument still clears the directions
  already placed there (the tempo and title words of Debussy's *Pour les
  accords* no longer overprint). On the v10 and v11 development inputs (46
  scores) Acorde has no text-over-notation or text-over-text candidates and uses
  902 pages (Verovio 6.4.1: 990); the 99-score screen is unchanged at 1534 pages
  (Verovio: 1811).

- Measured print leaves out a private-use character that neither print font has
  a glyph for, such as a legacy Opus-font code entered as staff text in the v11
  Koželuch sonata, instead of failing the score. On the v11 development inputs
  all 22 scores render and Acorde uses 478 pages (Verovio 6.4.1: 519).

- Measured print renders a dynamic whose words carry an authored line break or
  indentation (as in the Janáček quartet the v10 print holdout run could not
  render) on one line, reading the break as a space, instead of failing on a
  missing newline glyph. On the v10 development inputs all 24 scores render,
  Acorde uses 424 pages (Verovio 6.4.1: 471), and the screen finds no
  text-over-notation, text-over-text or page-edge candidates.

- Measured print keeps pedal and octave-line labels, and directions near lyrics,
  off the notation the v9 print holdout run found them on. "Ped." marks now sit
  under the lowest staff of their instrument, clear of its notes, stems and
  beams, instead of a fixed distance from the note they start on (which put them
  inside a treble staff in Debussy's *Les fées sont d'exquises danseuses*);
  "8va"/"8vb" labels clear the notes and accidentals they cover. A direction that
  would be pushed onto a syllable moves above its staff once, or otherwise clears
  the syllable on its side; two directions side by side keep a word space; and a
  direction in the gap above a lower staff sits over that staff's notes. On the
  v9 development inputs Acorde has no text-over-notation or text-over-text
  candidates. On the 99-score screen pages stay at 1534 (Verovio 6.4.1: 1811),
  text-over-notation candidates fall from 12 to 11 and text-over-text stays at 1.
- Measured print renders the three v8 print holdout inputs that failed. A voice
  that opens a bar on the other staff of a piano part, as Bach's lower voices do
  in the English Suite No. 1 prelude, now crosses from its conventional staff when
  the staff it is written on already holds four layers, instead of failing import;
  every pitched event is kept. A direction that has no horizontal lane beside a
  cross-staff slur or arpeggio now clears that ink on the nearer side instead of
  failing with `DirectionTooWide`. Page spreading now measures the last system's
  full reservation, so a spread page keeps low notes and text off the page edge.
  On the 99-score development screen (51 earlier inputs, v7 and v8) every input
  renders: 1534 pages against Verovio 6.4.1's 1811, with 12 text-over-notation
  and 1 text-over-text candidates (Verovio: 4857 and 2164) and no page-edge
  clipping.
- Measured print sets word-bearing dynamics (such as "sempre pp") and chord names,
  including Roman numerals, at the 3.24 mm expression-text floor; the v7 print
  holdout run had found them at 1.8 mm and 2.43 mm. Systems are now spread down a
  page that would otherwise end with an empty band, adding at most 18 mm (10 staff
  spaces) between two systems and keeping the last system's ink inside the
  configured margins; a final page is spread only when it can be filled within that
  limit. On the v7 development inputs every text class meets its floor, with 507
  pages against Verovio 6.4.1's 572. On the 51-score collision screen pages fall
  from 663 to 655 (Verovio: 792), text-over-notation candidates from 3 to 1 and
  text-over-text from 2 to 1.
- Measured print renders Ravel's *Miroirs* III and IV, which failed in the v6
  print holdout run (Verovio 6.4.1: 29 and 19 pages; Acorde now 25 and 16). A
  measure with more notes than fit a system is compressed to the system width
  instead of failing with `InfeasibleBreaks`. A decorative symbol the print font
  lacks (for example U+2B1B in direction words) is dropped instead of failing with
  a missing glyph; a missing letter still reports the font error. Staff gaps no
  longer grow without end around cross-staff notes: a slur arched toward the other
  staff of its part reserves room as a cross-staff slur; a pedal or ottava mark
  nearer that staff is reserved there; hairpins and tuplets stay within half the
  minimum gap of their staff; and a gap that has grown in twelve reflow passes is
  held, leaving any remaining ink to the collision review. A direction held to its
  staff now takes a free lane beside a direction already placed there instead of
  overlapping it. On the development cohorts pages fall from 308 to 306 on v5
  (Verovio: 364), 433 to 429 on v4 (510) and 629 to 625 on v3 (727). On the
  51-score collision screen, text-over-text candidates fall from 2 to 1 and
  text-over-notation from 3 to 1.

- Measured print lets a below-staff syllable at the start or end of a measure hang
  over the barline when the barline does not connect to the staff below (as in
  conventional vocal engraving), instead of widening the measure to hold the whole
  syllable. Neighbouring notation ink on one staff keeps 0.35 staff spaces of white
  instead of 0.5. Pedal and ottava labels and lines are now obstacles for
  directions and dynamics placed after them, so an "8vb" label no longer overlaps a
  "p". On the development cohorts (A4, eight measures per system), pages fall from
  323 to 308 on v5 (Verovio 6.4.1: 364), 447 to 433 on v4 (510) and 656 to 629 on
  v3 (727); vocal scores need 25, 21 and 34 pages (Verovio: 27, 21 and 35).

- Measured print breaks a plain direction wider than 45 staff spaces (for example
  an editorial footnote entered as words) into lines at spaces and authored line
  breaks, instead of failing with `InfeasibleBreaks`. Passes that only grow the
  page-edge reservations no longer count toward the 32-pass collision reflow limit,
  so a long ensemble score with many pages no longer fails with
  `CollisionReflowLimit`. Both failures came from the v5 print holdout run; the two
  string quartet scores now render (53 and 106 pages; Verovio 6.4.1: 58 pages and a
  failure).

- Measured print now hangs the shared system margin (brace, overhang) into the page
  margin, so staff lines span exactly the content width as in conventional
  engraving. A labelled system is indented by the same amount, so its label stays
  clear of the brace. Later page-start systems show a part's authored short name
  only; a part without one is named on the first system alone. Neighbouring
  syllables are set apart by their glyph widths plus a hyphen gap (1.1 staff spaces)
  or a word gap (0.65) instead of a fixed 1.18. On the v3 development cohort (A4,
  eight measures per system), pages fall from 722 to 656 (Verovio 6.4.1: 727); on
  v4, from 477 to 447 (Verovio: 510). The collision screen finds no text/notation
  or text/text overlaps in the checked inputs.

- In measured print, a measure that needs extra left room when it starts a system
  (a direction or note drawn left of its barline, or an opening accidental) now
  indents only a system that starts there. Before, the widest such measure set the
  left margin of every system. On the 24-input v3 development cohort (A4, eight
  measures per system), pages fall from 819 to 723 (Verovio 6.4.1: 727); the six
  string quartets fall from 292 to 253 pages (Verovio: 262).
- Draw "Ped." and ottava labels at 1.8 staff spaces (3.24 mm in print) instead of
  0.75 (1.35 mm). Label 8vb and 15mb lines as such instead of "8va" and "15ma".
  The first system of a pedal or ottava line that continues on later systems now
  carries its label, continued ottava lines start after the clef instead of over the
  measure number, and their dashes scale with the staff. An ottava above sits
  1.2 staff spaces over the highest notes it covers on its system, instead of
  5.8 spaces above its first note.
- Measured print reserves the shared rhythmic column for concurrent voices whose
  noteheads neither collide nor carry text, as the renderer draws them, instead of
  the separated fallback. A key signature's flats or sharps no longer widen such
  two-voice columns. On the same cohort, the six piano inputs fall from 23 to 21
  pages (Verovio: 27) and the six Lieder from 42 to 41 (Verovio: 35), with no new
  text or notehead overlap candidates.
- Measured print gives a system its full reservation below when the inter-system
  skyline asks for more room a second time, instead of shrinking it a little on
  each pass. One quartet failed with `CollisionReflowLimit` because ink that moved
  with the gap asked for the same amount again on every pass.

- Measured print sizes the gap under a staff with lyrics from the ink that is
  actually there. Each syllable, hyphen and extender already reserves its own box,
  so the lyric lane no longer also counts as one bar across the whole system, and
  the gap's floor no longer adds room for the highest note anywhere on the staff
  below. A lyric under one measure and a high stem in another now share the gap
  instead of stacking. Pedal and ottava labels and lines now reserve their ink
  between staves, and an 8vb or 15mb label hangs below the lowest notes it covers
  instead of 1.5 staff spaces under its first note. On the v3 development cohort,
  the six Lieder fall from 41 to 39 pages (Verovio 6.4.1: 35) and the total from
  724 to 722 (Verovio: 727), with no new text or notehead overlap candidates.

- MusicXML import keeps a note that starts before the previous note of its numbered voice
  ends (an overlapping `<backup>`) at its written time in a spare voice
  (`musicxml.recovered-overlapping-voice`) instead of refusing the file, and imports a
  hidden member of a visible chord as a hidden note in a spare voice
  (`musicxml.hidden-chord-member`) instead of drawing it with the chord.
- Measured print reserves a tuplet number at the staff its notes are drawn on, and a slur
  no longer arcs over notes of its voice drawn on another staff. A Chaminade song whose
  piano right hand starts on the left-hand staff failed with `InvalidSystemHeight`
  because each reflow pass widened the grand staff.

- Public enums and public structs with five or more public fields are `#[non_exhaustive]` (#496),
  so later minor releases can add variants and fields. `match` outside the crate needs a
  wildcard arm, and these structs are built from a constructor or `Default`. Add
  `StyledText::new`, `NotationSpanner::new`, `MetronomeMark::new`, `ScaleVoiceRangeCmd::new` and
  `SpanMark::endpoints`, and
  `Default` on the score-model, command and glyph structs that consumers build. Small value
  records such as `TimeSignature` and `NoteAddr` and eleven fixed enums such as `Step` stay
  exhaustive. [`docs/api-extensibility.md`](docs/api-extensibility.md) lists every type.
- Move the arrangement modules of `acorde-core` behind the `unstable-arrangement` feature (#497).
  `acorde` forwards the feature; `acorde-wasm` has it and enables it in `full` and `viewer`; the CLI always
  enables it. Items behind it carry no SemVer promise. `expand_harmony` stays stable.
- The CI SemVer check now covers the stable surface only.

- `acorde analyze-cadences --method phrase` (`analyze_phrase_cadences`) finds
  authentic and half cadences at phrase endings in the measure-wise local
  key, including tonicized cadences. On a DCML holdout frozen before the rule
  was written (Grieg, Tchaikovsky, Dvořák; 757 labels) it reaches F1 0.247,
  against 0.075 for the existing rule and 0.052 for a music21 recipe
  ([music21 parity](docs/music21-analysis-parity.md)).
- MusicXML export writes a coda sign with `<sound coda="yes"/>` instead of
  `tocoda`, so it no longer reads back as a "To Coda" jump.
- ABC import reads `V:` `name=`/`nm=` without matching inside `subname=`/`snm=`;
  `V:2 nm="Bass" subname="B."` used to name the part "B.".
- `ScoreEngine::append_history_extension` (and the WASM binding) returns 0 for a
  history identical to the local one instead of `HistoryNotAppendable`.
- PAE import reports a tuplet or `!…!` figure left open at a barline
  (`pae.unsupported-tuplet`, `pae.unsupported-repeat`) instead of applying it
  to notes of the next bar.
- MusicXML and MuseScore import read a mark written `<a></a>` like `<a/>`.
  Dynamics (`<f></f>`), grace notes, repeat barlines, tuplets, lyric extenders,
  staff groups and MIDI programs written that way were dropped or rejected.
  An empty `<voice/>` is now rejected like `<voice></voice>`, and an empty
  MuseScore `workTitle` keeps the default title in both forms.
- MEI import and export keep dashed and dotted barlines (`dashed`, `dotted`),
  which export used to write as single barlines. MEI export reports a
  left-hand tap, which it writes as `tap`, under `/score/part/N/left-hand-taps`.
- ABC export reports octave and percussion clefs, which it writes as plain
  treble or bass clefs, under `/score/part/N/staff/M/clef`, and ottava lines,
  which it drops, under `/score/part/N/ottavas`.
- Analysis adds 57 jSymbolic features (pitch, melodic, rhythm in seconds,
  meter and texture) computed as music21 computes them
  (`extract_features`, CLI `acorde analyze-features`), neo-Riemannian triad
  transformations (`Triad`: P, L, R, N, S, chromatic and disjunct mediants,
  hexatonic cycles, shortest PLR path) and twelve-tone rows (`ToneRow`:
  transformations, matrix, transformation search, all-interval test,
  combinatoriality). All agree with music21 10.5.2
  ([music21 parity](docs/music21-analysis-parity.md)).
- Analysis adds the five music21 key profiles (`KeyProfile`: Krumhansl–
  Kessler, Aarden–Essen, simple weights, Bellman–Budge, Temperley–Kostka–
  Payne) with all 24 correlations, windowed key analysis
  (`windowed_key_analysis`) and smoothed per-measure keys (`floating_keys`).
  CLI: `acorde analyze-key-profile`. On 60 Bach chorales every distribution,
  correlation and window agrees with music21 10.5.2
  ([music21 parity](docs/music21-analysis-parity.md)).
- Analysis adds pitch-class set theory (`PitchClassSet`, `SetClass`): Forte
  normal order, prime form, set-class names such as `3-11B` and `4-Z15A`,
  interval vectors, Z partners and invariance. All results agree with
  music21 10.5.2 on every one of the 4,095 non-empty sets. `chordify` reduces
  a score to sounding slices and `analyze_set_classes` labels each one; the
  CLI command is `acorde analyze-set-classes`. Slices agree with music21's
  `chordify` on 4,758 of 4,758 slices in 60 Bach chorales
  ([music21 parity](docs/music21-analysis-parity.md)).
- `ValidationError` and `ValidationWarning` implement `Display`, with the same
  1-based messages `acorde validate` prints; the CLI now uses them.
- MusicXML import gives a note inside nested tuplet brackets the length its
  `<duration>` says when its `<time-modification>` names one level only; such
  notes no longer change length on round-trip (#509).
- MusicXML import names more values it cannot keep (#511): `maxima`
  (`musicxml.unsupported-note-type`), a key change after the first note of a
  measure (`musicxml.mid-measure-key`), `ppppp`/`pppppp`/`fffff`/`ffffff`/`rf`
  (`musicxml.approximated-dynamic`), the articulations `detached-legato`,
  `spiccato`, `stress`, `unstress` and `soft-accent`, harmonic details
  (`artificial`, `base-pitch`, `touching-pitch`, `sounding-pitch`), and marks
  on a chord member its chord lacks. An `<unpitched/>` note without a display
  position now stays unpitched on B4 instead of becoming a pitched C4.
- MusicXML import keeps a `<chord/>` member written on another staff than its
  chord: it becomes a note at the chord's onset on its own staff (still
  reported as `musicxml.chord-staff-mismatch`) instead of being dropped, so
  every note of a chord spanning staves round-trips at one onset (#508).
- MusicXML import accepts a `<voice>` that is a name, not a number
  (`musicxml.named-voice`), and composite or multiple time signatures such as
  `3+2/8` or `3/8 + 2/8 + 3/4`, which import as one meter of the same length
  (`musicxml.composite-time-signature`). Both files of the test suite that
  failed to open now import (#510).
- ABC import reads the `stem=up` / `stem=down` voice modifier of a `V:` field
  and sets `stem_up` on every pitched note of that voice. `stem=auto` or no
  modifier keeps automatic direction (#519).
- Add `acorde_soundfont::load_with_limit` and `load_materialized_with_limit`, so
  hosts can load SoundFonts above the 64 MiB default (`MAX_ASSET_BYTES`). The
  host limit is clamped to `MAX_ASSET_BYTES_HARD_CAP` (1 GiB); `load` and
  `load_materialized` keep the 64 MiB default (#507).
- Render SVG in time linear in the measure count again: a staff's lyric baseline
  is computed once per staff instead of once per system row (#506). Output is
  unchanged; 10,000 measures render in under 1 s instead of about 80 s.
- MusicXML export writes every measure covered by a multi-measure rest;
  `<multiple-rest>` stays a display hint on the first one (#505). Before, the
  covered measures were dropped, so saving and reopening shortened the score.

- Measured print no longer fails with `DirectionTooWide` when a direction is
  wider than every bar it overlaps; as a last resort it may cross barlines
  (#521).
- MusicXML import keeps a wedge written for one staff of a part when its stop
  comes before any note on that staff; it now starts on the next note of the
  part instead of being dropped (#522).

- Record the v3 final print holdout as a fail (#499). Acorde could not render
  one of 24 inputs (`DirectionTooWide`) and drew one hairpin fewer than the
  source on two others; one input failed in MuseScore conversion. The cohort
  now counts as development data.

- In measured print, let ink outside the outer staves extend up to 6 mm into
  the top and bottom margins; staff lines stay inside them. On 18 retired
  development inputs at eight measures per system, pages fall from 183 to 171
  (Verovio: 156, ratio 1.096), with no new collision candidates (#498).

- Add `assess_arrangement` behind the new `unstable-arrangement` feature of `acorde-core`.
  It counts melody masking, semitone clashes, parallel fifths and octaves, out-of-range
  notes and bass leaps in a finished arrangement, with a frozen baseline for the
  arrangement corpus v1. See [arrangement assessment](docs/arrangement-assessment.md).
- Add `suggest_arrangements` and `replay_arrangement` behind the same feature: one request
  and result shape for the six arrangement proposal engines, with optional assessment
  limits that set candidates aside. See [arrangement suggestions](docs/arrangement-suggestions.md).
- Add `suggest_reharmonizations` and `apply_reharmonizations` behind the same feature: find
  secondary-dominant, tritone-substitution and two-five candidates inside an editable range,
  with locks and melody-fit ranking. See [reharmonization](docs/reharmonization.md).
- Add `compose_melody` behind the same feature: an eight-bar period or sentence from a key,
  chords and an optional motif, with strong beats on chord tones, phrase endings on dominant
  and tonic degrees, and a report of what was met. A `ternary` form writes A-B-A′ over 24 bars:
  a contrasting B section and an A′ that restates A's first phrase and ornaments its
  consequent. See [melody composition](docs/melody-composition.md).

- Score Acorde's parallel fifth/octave flags and music21's figured-bass
  checker against Luke Dahn's list of consecutives in 41 Bach chorales. On the
  20 held-out chorales, run once, both cover 9 of 24 labels; most misses are
  measure-numbering offsets between the list and the corpus files (#502).

- Compare Acorde's cadence candidates with a pinned music21 10.5.2 recipe at
  the same Mozart onsets, through the common label evaluator. On the 18
  reserved movements, scored once, Acorde has F1 0.122 and the music21 recipe
  0.176; both find authentic cadences only (#502).

- Add an opt-in key-path local-key estimator,
  `estimate_local_key_path_with_aarden_essen_profile` and
  `analyze-local-keys --method path`. On a new frozen 16-work When in Rome
  holdout it does not reach music21 (2,548 versus 2,576 exact labels); the
  window method stays the default (#501).
- Space measured print systems from the ink skylines of neighboring systems
  instead of each system's tallest ink. Systems stay at least 7 staff spaces
  apart, and a system that ends a page keeps its full reservation. On 18
  OpenScore scores at four measures per system, pages fall from 248 to 234
  (Verovio: 156), with no new text collisions (#498).
- In measured print, place a hairpin 1.5 staff spaces from noteheads whose
  stems point away from it, instead of 4 (#498).

## 2.0.1 - 2026-11-23

- Add opt-in performer editions and rhythm engraving, with score replay and
  melody-preservation checks for solo, duet, and chamber arrangements.
- Plan extracted-part page turns using written silence and repeat visits; report
  turns that do not meet the requested duration. `PrintLayoutError` gains the
  `InvalidPageTurnTiming` variant.
- Keep print lyrics, chords, dynamics, and titles clear of nearby notation in
  the included regression fixtures. The performer listening comparison remains
  unverified.
- Apply size optimization to the `acorde-wasm` package in the default release
  profile; hosted builds still enforce the separate WASM size budgets.

- **Rust compatibility:** `HarmonyGrooveStandardBassError` adds enum variants;
  exhaustive matches must be updated. See the [migration notes](docs/migrations.md#v201-standard-bass-screening-errors).
- Versioned preset and layer replay configs from 2.0.0 require regeneration.
- Support melody grace notes in harmony/groove proposals and response fills across measure boundaries (#472, #473).
- Improve standard-bass notation and MuseScore chord symbol round trips (#477).
- Screen standard-bass arrangements, preserve legacy accompaniment, and retain response spacing (#478).
- Organize the documentation and index the detailed engraving evidence separately.

## 2.0.0 - 2026-11-22

- Add an experimental local transcription workspace for reviewing piano and
  accordion note candidates and exporting MIDI and MusicXML. Setup and known
  limits are documented in [the example](examples/transcription/README.md).
- Add an optional Transkun piano model and evaluation tools. The reported
  evaluations cover limited samples; acoustic accordion accuracy and participant
  correction time remain unmeasured.

- Use documented size-oriented Cargo settings for CI WASM release builds and
  browser smoke tests. Default Cargo release builds remain available; their
  artifacts can exceed the CI WASM size budgets and performance may differ.

- **Migration:** Public score-model structs gain fields and enums gain variants.
  Update complete Rust struct literals and exhaustive matches before upgrading.
  See the [v2.0.0 migration notes](docs/migrations.md#v200-score-model-and-measured-print).
  Existing Score JSON uses defaults for the newly added fields. Measured print
  remains opt-in and its Verovio parity gates are still open.

- Preserve open tie starts at system breaks and connect a tie to an explicitly
  tied matching pitch in another voice in measured print, including when the
  original voice continues with a rest or has no further event.

- Keep measured cross-staff lyric continuations on their written staff across
  page breaks and reserve their ink between staves. Split a continuation when
  its notes move to another staff within a system.

- Preserve the explicit MusicXML staff side of each lyric verse in the new
  serde-defaulted `Lyric::placement_above` field, through Score JSON and lyric
  editing. Measured print places above-staff lyrics and their continuations on
  the upper side; support remains partial and other SVG rendering still uses
  the lower side. Import reports that limitation, and other supported exporters
  report loss of the side metadata. Adding the public field requires a semver
  review for Rust struct-literal consumers.

- Reserve measured lyric and annotation spacing for voice displacement so
  syllables can share their baseline. MusicXML import now diagnoses lyric
  placement values that the score model cannot preserve.

- Reserve page-start part names inside the configured left print margin in
  measured engraving. Reserve actual displaced lyric and ordinary beam ink
  between staves, and size grace-note slur clearance to the smaller glyphs.

- Interpret MusicXML print breaks before their containing measure and handle
  both empty and paired print elements. Export reports an unrepresentable
  trailing break; import reports unsupported no-break and page-number settings.

- When page balancing is selected, distribute systems independently between
  explicit page breaks instead of disabling balancing for the whole score.

- Account for voice separation and authored horizontal note offsets when
  measuring print columns, so displaced noteheads have room at barlines.

- Draw measure barlines in connected staff and part groups, keeping distinct
  barline styles and repeat dots on their own visible staves. MusicXML import
  copies each part-level barline to the correct measure of padded staves.

- Import and export one static MusicXML part symbol, including its staff range,
  and apply the MusicXML default brace to multistaff parts. Distinguish square
  group brackets from curved brackets. The new `PartGroupSymbol::Square` variant
  requires semver review. Later part-symbol changes and multiple nested staff
  groups remain lossy and are reported by the corresponding import/export reports.

- Preserve MusicXML part-name and abbreviation visibility and the `none`
  part-group symbol, including its absent default. The new serde-defaulted
  `Part` and `PartLabel` fields and `PartGroupSymbol` variant require semver
  review for Rust consumers. Name-visibility changes use the whole-score patch
  fallback. Measured title-width caching follows the displayed title credit.

- Preserve the first-page MusicXML title and subtitle credit text separately from
  work and movement metadata, and retain work numbers. Score JSON gains
  serde-defaulted `ScoreMetadata::print_title` and `print_subtitle` fields;
  Rust struct-literal consumers need a semver review. Credit styling, positioning,
  additional credits and later-page titles are not yet preserved.

- Preserve MusicXML text enclosure values in `StyledText::enclosure`; older Score JSON defaults to no enclosure. Adding this public field requires a semver release review for Rust struct-literal consumers.

- Add the optional `Measure::timed_dynamics` score-time representation and
  `SetTimedDynamics` command. MusicXML directions between note onsets keep
  their timing through export, playback and measured engraving. Composite
  MusicXML dynamics retain their ordered marks and text; repeat-specific
  playback remains unsupported. The new public fields require version review;
  full print qualification remains in progress.
- Reserve articulation ink between adjacent staves in measured print so lyrics
  clear marks attached to notes on the next staff.
- Reserve top space for every continued volta segment during measured pagination.
- Keep cutaway staves visible when they contain timed dynamics or visible pedal
  directions, including over rests.
- Measured print reserves extra horizontal space when a part name cannot fit
  at 2.7 mm. The resulting system breaks remain under corpus review.
- Import text-bearing MusicXML breath and caesura marks as visible articulations;
  paired tags now follow the same path as self-closing tags.
- Preserve concurrent numbered MusicXML wedges as typed crescendo/decrescendo
  spanners, including starts on notes beamed across staves. MusicXML round trips
  retain their numbers and placements; measured collision reflow follows each
  rendered wedge's side. This extends the serialized
  `NotationSpannerKind` enum; release-version review is required.
- Retain hidden MusicXML articulations as performance data with optional
  `Note::hidden_articulations` indices and `SetHiddenArticulations` editing.
  Hidden notation containers suppress their tuplet digits/brackets and articulation
  ink through export. Measured print reserves final fingering and technique-text bounds.
- Preserve authored dynamic placement in optional, serde-defaulted
  `Note::dynamic_above`, `SetDynamicPlacement`, MusicXML import/export and print
  engraving. Unspecified placement stays unspecified through round trips.
- Preserve MusicXML harmony root/kind spellings, Roman or Nashville numerals,
  alterations, local numeral keys and inversions in optional `ChordSymbol::written`
  JSON. Empty authored root text stays empty. `SetChordSymbol` edits and undo/redo
  retain this data. The added public struct field requires release-version review.
- Measured print uses pinned OFL-licensed Bravura Text 1.482 outlines for inline
  music symbols; ordinary text retains the caller's font. Empty SVG paths are
  accepted as nonpainting PDF geometry.
- Retain authored tuplet bracket, number visibility/ratio, and side in the optional
  serde-defaulted `Note::tuplet_display` field with `SetTupletDisplay` editing and
  MusicXML round trips. Hidden source notes and rests remain invisible in PDF.
- Keep authored beams together when they begin on the lower staff and cross upward;
  synthetic fractional timing rests do not acquire visible tuplet marks on export.
- Measured print clears tuplets, text, articulations, beams and ties using final
  geometry, shares compatible filled unison heads, and measures interleaved rhythmic
  columns per physical staff. Qualification against the retired corpus remains ongoing.
- Add opt-in measured print engraving with caller-supplied text fonts, physical
  minimum spacing, per-system collision reflow, outlined SVG text and shared PDF
  geometry. Existing rendering defaults are unchanged. See the engraving parity
  protocol for development evidence and still-pending qualification gates.
- Preserve compound outline counters in PDF fills, additional-verse lyric
  hyphens/extenders, and the placement of numbered slurs sharing endpoints.
- Separate repeat dots and barline strokes at print size, with larger repeat
  dots and measured trailing clearance before backward repeats.
- Add serde-defaulted `Note::arpeggio_number` and its editing command, preserving
  MusicXML groups that join simultaneous rolled chords across voices or staves.
- Extend `MetronomeMark` JSON with optional, serde-defaulted `written` text
  (`per_minute`, `before`, `after`) to preserve empty, qualified and ranged
  MusicXML metronome values and the order of surrounding words. Playback tempo
  remains independent. Adding the public Rust struct field requires callers
  constructing a literal to specify `written: None`; release versioning must
  account for this API change.

## 1.3.15 - 2026-11-20

- Write new standard-bass preset and layer arrangements on separate treble
  chord and bass staves. Preserve playback and MusicXML round trips, and
  return generated note addresses for both accompaniment staves. Existing
  v1.3.14 resolved configs still replay their two-staff layout; regenerate
  them to adopt the new layout. See the
  [migration notes](docs/migrations.md#v1315-standard-bass-accompaniment-staves).
- Add opt-in source-bound standard-bass screening for harmony/groove candidates
  in Rust and full/viewer WASM. Report exact playback pitches, bass/chord button
  combinations and location-aware failures for the supplied instrument profile.
  The unrestricted arrangement path remains available. See
  [standard-bass screening](docs/harmony-groove-standard-bass.md).

## 1.3.14 - 2026-11-18

- **Migration:** `ChordProposalRequest` and `ResolvedChordProposal` add
  `max_changed_spans` and `contextual_nonchord_tones`; complete Rust literals
  need both fields. Generated chord proposal IDs move to the v2 styles.
  Versioned arrangement replay configs from 1.3.13 must be recreated from
  their source and options before replay under 1.3.14. Rust 1.89 remains the
  minimum. See the [migration notes](docs/migrations.md).

- Add source-bound shared kick/bass rhythm generation and replay in Rust and
  full/viewer WASM. Exact slots retain rests, accents, holding lengths and
  selected synchronization points; approach targets are checked over repeats.
  Ghost notes use an explicit short/quiet approximation or a separately routed
  caller-supplied muted patch. Preserve explicit monophonic MSCX drum maps and
  their MIDI keys during import/export. Fixed 8/16-bar auditions accompany the API.

- Add explicit secondary-dominant and destination-key region targets with
  common-chord or dominant approaches in Rust and full/viewer WASM. Candidates
  retain spelled arrivals, report actual repeat-aware guide-tone resolutions,
  respect locks and change limits, and replay from a source-bound contract.
  Fixed 8/16-bar comparisons cover the original accompaniment and three routes.

- Add score-derived harmony accompaniment and source-bound replay in Rust and
  full/viewer WASM. Spelled voices respect the actual bass and melody intervals,
  including eighth/sixteenth anticipations, cross-bar ties, reattacks and accents.
- Add bounded `suggest_harmony_groove_arrangements` and replay: select distinct
  plain, colored and rhythmic scores from explicit tension and rhythm permissions.
  Results report audible differences, costs, shortages and search limits. Fixed
  8/16-bar inputs and a same-SoundFont listening-pack generator accompany the API.

- Add a bounded, opt-in `plan_harmony_voicings` graph API in Rust and full/viewer
  WASM. It preserves ordered voice identities over repeat transitions and uses
  supplied interval-wide bass/melody context for root omission and register limits.
  The score-level API derives this context before selecting its voices.

- Add opt-in `expand_harmony` in Rust and full/viewer WASM: spelled compound
  degrees, tension roles, slash-bass separation, and checked MusicXML
  add/alter/subtract semantics. Existing arrangement presets remain unchanged.
- Preserve extended chord kinds when importing MSCZ compact labels. Absent
  altered extensions such as G7b9 are represented as added degrees.

- Add opt-in phrase-entry leap bounds to rhythmic ensemble-form development
  in Rust and full/viewer WASM. Adjacent active countermelody phrases retain
  their prior ending pitch for the next chord-tone choice; impossible joins
  fail atomically with a measure diagnostic. Saved contracts replay the bound,
  while the original call and its JSON contract keep their prior behavior.

- Add opt-in `suggest_developed_form_proposals` and replay in Rust and
  full/viewer WASM. Select three to five source-bound sectional scores from
  form profiles and source-rhythm countermelody treatments, deduplicate their
  generated playback, and report failed combinations with form diagnostics.

- Add opt-in `arrange_ensemble_form_development` and source-bound replay in
  Rust and full/viewer WASM. Source-rhythm countermelody transformations now
  follow written section activity and dynamics alongside harmony and bass;
  density and vertical collision checks can reject a developed form atomically.

- Add opt-in source-rhythm countermelody development and replay in Rust and
  full/viewer WASM. Imitation, inversion, augmentation, diminution and answer
  treatments retain motif note/rest durations, stay within chord and melody
  clearance constraints, and return a source-bound resolved contract. Existing
  countermelody calls retain their previous score and JSON behavior.

- Add opt-in `suggest_ensemble_form_proposals` and source-bound replay in Rust
  and full/viewer WASM. Three to five whole-piece proposals vary role entrances,
  section textures, dynamics and attack shape. Candidates are deduplicated by
  generated playback events; collided countermelody sections are omitted with
  their indices recorded in the resolved contract. Invalid or insufficient
  requests return a typed error without a partial proposal set.

- Add authored bass rhythm sections to `arrange_bass_line` and `FormBass`.
  Composable note/rest slots choose chord-relative tones, duration and accents,
  including walking motion, syncopation, ostinato, anticipation and phrase-end
  fills. Bars close at their actual length, mid-bar chord changes split slots,
  and invalid plans return no partial score.

- Add explicit parallel-mode borrowed and short chromatic passing chord targets
  to phrase-harmony search. Passing diminished chords require free bass and
  connect neighboring roots by semitone in one direction. Both targets respect
  locks, change budgets and source-bound resolved chord plans; unsupported or
  conflicting targets return no candidate.

- Add opt-in `arrange_ensemble_form_visits_score` and replay in Rust and
  full/viewer WASM. Repeat visits are unfolded into a separate exportable
  performance score with the selected generated variation. The function
  checks that playback equals the visit-specific event contract and rejects
  source-level references it cannot relocate safely.

- Add explicit root-motion cadence targets to phrase-harmony requests. The
  bounded progression search can require dominant–tonic, subdominant–tonic or
  dominant arrival at caller-selected harmonic positions. Candidates,
  including supplied source plans, must satisfy the target; contradictory
  locks return no candidate. The source score and replay fingerprint remain
  unchanged.

- Add explicit `local_keys` to phrase-harmony requests. Bounded major/minor key
  regions override written keys only during chord search; the original score
  and candidate replay fingerprint remain unchanged. Regions must start and
  end on harmonic bar boundaries and are returned with the result.

- Extend opt-in `suggest_phrase_harmony` with explicit source-entry reanchoring.
  New chord positions can split or merge old regions while preserving mapped
  spelling, bass and source references. Locked original regions retain their
  exact boundaries and chord. Omitted source entries are reported, and the
  changed-region budget is checked against the original plan after reanchoring.

- Add opt-in `suggest_phrase_harmony` to Rust and full/viewer WASM. Callers
  choose chord-change pace by complete phrase ranges, including two changes at
  compound or irregular meter-group boundaries. Existing source-plan chords
  and locks are retained only when their positions match the requested pace;
  otherwise the request returns an atomic diagnostic. This initial API uses
  the existing progression vocabulary and does not change the score model.

- Add opt-in `arrange_ensemble_form_visits` and replay in Rust and full/viewer
  WASM. A second written-measure visit can select another generated texture and
  dynamic while retaining the original melody events and a separate written
  base score. The source-bound contract rejects invalid visit indices,
  unchanged alternatives, incompatible parts and ambiguous event timing.

- Add opt-in `arrange_ensemble_form` and `replay_ensemble_form` in Rust and
  full/viewer WASM. An explicit whole-piece plan coordinates generated role
  entrances, harmony and bass patterns, phrase endings and per-section dynamics.
  Source-bound, versioned replay retains the source parts. Invalid plans and
  downstream realization failures return no partial score or reports. A written
  bar retains its treatment on every repeat visit in this initial contract.

- Add opt-in `suggest_arrangement_proposals` to Rust and full/viewer WASM. It
  combines source-bound chord plans with seven bounded ensemble profiles,
  returns three to five distinct scores or an atomic diagnostic, reports
  written note-event difference axes and replays each resolved proposal.
  `regenerate_arrangement_region` replaces a selected physical-measure range
  while retaining source parts, locked roles/measures and generated measures
  outside the range; it also validates locked source harmonic spans. A selected
  region can add or rest a countermelody, and crossing ties are rejected.
  Deduplication distinguishes tied
  sustain, reattack and articulation, and changed-measure reports ignore note IDs.
  When a countermelody is supplied, three-candidate requests try answer
  textures early enough to expose an orchestration alternative. Proposal
  features include per-measure generated attack counts.

- Add opt-in `arrange_ensemble_roles` to Rust and full/viewer WASM. It composes
  independent chordal-pad, bass and motif-derived countermelody parts around
  unchanged source parts, with separate measure activity for each role, pairwise
  register checks and a
  per-measure generated-attack limit. Invalid sections, collisions and density
  violations return diagnostics without a partial score. The resolved schedule
  replays the same note pitches and timing. Standalone `arrange_countermelody`
  extracts a short source-melody contour, realizes it with chord tones and
  bounded melody clearance, and reports its resolved motif and generated notes.
  `arrange_ensemble_with_melody` creates a separate performance score that can
  rest a selected source melody staff in scheduled measures while the generated
  countermelody takes over; the input score remains unchanged. Optional authored
  countermelody phrase endings reduce attacks and invert the following phrase.

- Extend explicit free-bass harmony realization to suspended second/fourth,
  major/minor added ninth and half-diminished chords in presets, chordal pad
  and independent bass. MusicXML and MSCZ round trips retain these kinds;
  standard-bass presets continue to reject unavailable button qualities.
  `ChordProposalRequest.max_changed_spans` optionally limits reharmonization
  to 0–16 source harmonic regions while retaining locks and unchanged source
  provenance. Opt-in `contextual_nonchord_tones` reduces the proposal weight
  of short weak passing/neighboring notes and resolving suspensions. Both
  selections are recorded in resolved proposals.

- Add opt-in `arrange_bass_line` to Rust and full/viewer WASM. It appends an
  independent GM bass part with root pulses, root/fifth alternation or a
  chromatic approach into the next chord, including changes across barlines.
  It composes with chordal pad parts and preserves the source score; register,
  channel and rhythm errors return no partial score. Results report bass attack
  count and absolute semitone movement in written and repeat-expanded order.

- Add opt-in `arrange_chordal_pad` to Rust and full/viewer WASM. It appends a
  polyphonic GM chord part to a validated score, including a multi-part score,
  without replacing or rewriting existing parts. Explicit harmony can be held,
  reattacked each beat or offbeat, or played as an up-down eighth-note arpeggio.
  Optional, non-overlapping physical-measure sections switch these textures
  within one score while preserving chord changes and the source parts.
  Optional `smooth` voicing chooses close inversions in written chord order
  to reduce movement between adjacent chord changes; the default remains
  root position. `open` voicing spreads an inner chord tone up an octave,
  choosing an in-range inversion or reporting that the requested range cannot
  fit it. Optional `min_melody_gap_semitones` and `melody_part_index` constrain
  every chord region beneath all timed notes in a selected source staff.
  Results report selected voicings and symmetric nearest-tone movement in
  written and repeat-expanded playback order, including backward jumps.
  Opt-in `global-smooth` uses bounded coordinate search to select close
  inversions against the expanded playback graph while respecting the chosen
  register and melody clearance.
  `meter-pulse` follows compound or irregular beat groups, with accented
  attacks and rests. Authored phrase-ending measures hold the final two groups
  while preserving chord changes; resolved groups and start ticks are reported.
  Register and MIDI-channel checks,
  exact note splits and structured diagnostics prevent partial output.

- Add `arrange_sections_with_dynamics` to Rust and full/viewer WASM. Callers
  set sustained accompaniment dynamics over written measure ranges, separately
  from pattern and melodic-voice sections. Staff-local markings change left-hand
  playback velocity and survive repeats without changing the source melody.
  Silent measures have no mark; invalid ranges and accent-only dynamics return
  diagnostics without a partial score.

- Add opt-in `arrange_with_response_fills` to Rust and full/viewer WASM.
  Callers select authored two-beat melody rests; the generator places one
  quarter-note chord tone in the second half of each rest, considering the
  neighboring melody notes and the chord active at its onset. Source melody,
  accompaniment and chord plan are preserved. Invalid or unplayable requests
  return diagnostics without a partial score.

- Add `arrange_sections_with_melodic_voices` to Rust and full/viewer WASM.
  Right-hand harmony can switch independently of accompaniment by physical
  measure, including unison-free rests, thirds, sixths and octaves below the
  original melody. Invalid ranges or incompatible chord tones yield no partial
  score. Existing layer and section APIs keep their output behavior.

- Add opt-in `suggest_chord_plans_at_positions` to Rust and full/viewer WASM.
  Callers can select exact chord-change positions inside bars for melody-only
  proposals; invalid positions return no candidates. The existing one-chord-
  per-bar and source-plan behavior, candidate replay and score schema remain
  unchanged.

- Add optional `min_melody_gap_semitones` to both free-bass voicing APIs.
  Block-chord candidates stay below all overlapping right-hand voices for
  their full written duration; effective ceilings are reported per voicing.
  Impossible constraints return diagnostics without a partial score. Omitted
  or null gaps preserve the existing search and serialized voicing shape.

- Add `suggest_chord_plans_with_locks` to Rust and full/viewer WASM for partial
  reharmonization. Selected source-plan entries become hard progression-search
  constraints, retaining chord spelling, slash bass, boundaries and provenance.
  Invalid locks return no candidates; empty locks preserve existing results.
  Existing request/resolved-plan fields and saved-plan replay remain unchanged.

- Add `arrange_sections_with_voice_leading` to Rust and full/viewer WASM.
  It combines explicit accompaniment sections with the shared free-bass chord
  voicing search, preserving melodic patterns, rests, melody and bass attacks.
  Motion reports follow block-chord attacks across section and repeat edges;
  invalid constraints return no partial score or section/voicing mappings.

- Add `arrange_with_sections` to Rust and full/viewer WASM for explicit
  measure-range accompaniment changes and rests. Generation preserves the
  source melody, pickups, meter changes, harmony carry, repeats and endings.
  Resolved per-measure patterns and notated-swing measures accompany the score;
  invalid or overlapping sections return no partial arrangement. Existing
  single-pattern APIs retain their behavior.

- Add opt-in `arrange_with_voice_leading` to Rust and full/viewer WASM. It
  repositions generated free-bass block-chord tones within a caller range and
  span, preserving melody, harmony, bass pitches and rhythm. The bounded search
  includes repeat-back transitions and reports original/selected voicings and
  motion costs. Existing arrangement APIs keep their output behavior; fixed
  standard-bass buttons and melodic bass patterns are outside this API's scope.

- Chord proposals now evaluate the whole written progression with duration- and
  meter-weighted melody evidence, cadence preferences and a change penalty for
  simplified harmony. Jazz proposals distinguish dominant from major sevenths
  and can use applied dominants that resolve in the following region. Generated
  IDs are `conservative-v2`, `simplified-v2` and `jazz-color-v2`; supplied harmony
  and replay of saved v1 plans are preserved. Standard-bass proposals exclude
  unavailable chord qualities during search. The existing Rust/WASM proposal,
  accompaniment and replay APIs use the new search without a score-schema change.

## 1.3.13 - 2026-11-15

- **Migration:** Analysis result schema and cache keys advance from 13 to 14;
  `analyze-vertical` JSON advances to schema 3. Regenerate saved analysis
  expectations and inspect `timeline_issues` before interpreting missing
  sonorities. Preset and free-layer arrangement markers include 1.3.13, so
  reselect saved inputs before replay. Rust 1.89 remains the minimum. See the
  [migration notes](docs/migrations.md).
- Add a [Simplified Chinese README](README_zh.md) with links from the English
  and Japanese introductions.

- Add bounded `shuffle_accordion_plan` in Rust and full/viewer WASM. Explicit
  section choice sets, a seed and attempt budget select a realizable plan with
  source-checked replay and distinct unsupported, no-candidate and search-limit
  results. See [arrangement plans](docs/arrangement-plans.md).
- Add `arrange_accordion_plan` and `arrange_from_resolved_plan` in Rust and
  full/viewer WASM. Explicit written-measure sections select existing accompaniment
  and added melodic voices in one score, with versioned source-checked replay,
  section/note provenance, bounded input and located diagnostics for invalid
  ranges and unsafe tie/tuplet cuts. See [arrangement plans](docs/arrangement-plans.md).
- Add opt-in located `analyze_voice_leading_quartets` in Rust and WASM plus
  CLI `analyze-voice-leading`. It compares all pairs of monophonic written
  voices across parts and bar lines, retaining four note addresses, pitches,
  onsets, durations, and keyless motion, perfect-interval, and resolution
  flags. A pinned six-quartet development comparison agrees with music21
  10.5.2 on five flags; independent multi-style accuracy is not established.
  The headless browser WASM test remains unverified locally.
- Add opt-in `analyze-local-keys --radius` and a Rust centered-window
  Aarden-Essen local-key estimate for each physical measure. It reports the
  source window and correlation, with the written key signature used only to
  choose between enharmonic spellings. On 24 inspected development works a
  radius selected on those works matches 2,325/3,405 annotated local-key
  positions; this is neither a music21 local-key comparison nor a holdout.
- Add opt-in `analyze-cadences [--infer-key]` and Rust report APIs for located
  dominant-to-tonic outer-voice resolutions. Each candidate retains source
  evidence and lower confidence; the existing `analyze` output is unchanged.
  In 18 inspected Mozart movements this raises correct cadence positions from
  7 to 30 and reduces false positives from 122 to 29, while leaving 303 of
  333 gold cadences undetected. This is a development diagnostic only.
- An opt-in `analyze-vertical --arpeggiated-bars` mode completes exact tertian
  chords from short forward note windows and bar openings. Each added label
  records future note addresses and a lower-confidence rule ID. The default
  vertical-only pass remains unchanged; the CLI JSON contract advances to 3
  and records the mode explicitly.
- After the comparator's triplet timing correction, a frozen second 12-work
  When in Rome harmony evaluation failed at 348 versus 394 correct Roman labels;
  that inspected cohort became development data. The opt-in candidate then
  passed a separately frozen third 12-work task holdout: 559 versus 508 correct
  labels at 2,341 aligned primary annotation positions, with both tools parsing
  all 12 answer-free scores. This is a narrow harmony result, not overall
  music-analysis superiority.
- The BCMH harmony comparator now retains all accepted source-positioned Roman
  labels and both systems' predictions (contract 4). A new adapter verifies the
  pinned stripped inputs and projects the development rerun into the common
  label evaluator: 2,193/4,627 canonical matches for Acorde and 2,073/4,627
  for music21 10.5.2 on 97 equal-timeline works. This is not holdout evidence.
- Analysis passes for vertical sonorities, adjacent voice leading and SATB
  spacing/crossing now share written note onsets within each physical measure.
  Different note durations no longer cause index-matched voices to be compared
  at different times; lone whole rests use the actual measure length. The
  serialized analysis result schema and cache key advance to 14. This does not
  yet align malformed bars across parts or analyze motion across barlines in
  the default SATB-facing result; the separate opt-in quartet pass does.
- Vertical-sonority reports now identify missing or unequal physical measures,
  invalid note durations, and overfull voices; affected measures produce no
  inferred sonority. The preceding CLI schema 2 added `timeline_issues` while
  retaining its `sonorities` and key fields.
- If every staff has a valid, equal total written length, vertical harmony now
  aligns different physical bar partitions by absolute beat. Results use the
  first available staff for measure/beat coordinates and keep each source
  note's own address as evidence. Roman numerals now use the concert key when
  active staves agree across those different bars; a supplied concert key is
  still accepted when they do not.
- A tie continuation with a matching start in the same part at the same
  absolute beat and sounding pitch no longer creates a vertical-harmony attack,
  including ties across voices or staves. Explicit predecessor locations must
  match. New members of a partially tied chord still trigger analysis and
  include held pitches; a dangling tie flag remains a new attack.
- Vertical harmony now applies staff and active instrument transposition before
  combining parts, preserving conventional concert spelling for common
  instrument intervals. On equal physical bars, explicit written keys on
  transposing staves are converted to concert keys; Roman numerals are emitted
  only when contributing staves agree. Missing or conflicting concert keys
  leave chord labels without Roman numerals. Concert pitches outside the score
  model's octave range produce a timeline issue instead of a partial chord
  label.

## 1.3.12 - 2026-11-14

- Add `arrange_standard_bass_with_annotations` in Rust and full/viewer WASM. It
  labels each new simultaneous bass/chord attack with caller-supplied button IDs,
  skips tied continuations, and preserves the source score, chord symbols and
  playback timing. The labels do not certify fingering or physical reach.
- Update `wasm-bindgen-test` to 0.3.80, `rmcp` to 3.9.0 and `zip` to 9.4.0.
  Release WASM builds now use `wasm-opt -Oz` to keep the artifact within the
  existing size budget. Rust 1.89 remains the minimum; Rust 1.100 Clippy
  findings were fixed without changing the affected loops' order.
- **Migration:** Preset and free-layer engine markers include the workspace
  version. Reselect saved inputs to create 1.3.12 markers before replaying
  them. The new annotation API is opt-in; see the
  [migration notes](docs/migrations.md).

## 1.3.11 - 2026-11-07

- **Migration:** Rust 1.89 remains the minimum. Saved preset and free-layer
  configurations carry the workspace version; reselect their inputs to create
  1.3.11 engine markers. The minor-key Roman numeral change below can change
  analysis output even when callers do not opt in to a new API. See the
  [migration notes](docs/migrations.md).
- MusicXML lined pedal starts, releases, resumes, changes, offsets between
  notes, and barline releases keep their written positions through playback
  and export. Direction-level `<other-dynamics>` prose remains visible as text
  in SVG and print PDF; its playback level is still reported as unsupported.
  Humdrum import preserves unambiguous omitted durations and unwritten
  trailing silence. Multi-voice MusicXML cursor handling has focused tests.
- Print pages gain opt-in notation-density layout for lyric-free scores with
  five or more staves and a system cap above four. Staff sizing and lyric
  clearance improve on the pinned Verovio 6.4.1 development corpus. The
  default four-measure cap and explicit three-systems-per-page behavior stay
  as before; print parity still needs blind review and an untouched holdout.
- Playback fixes whole-measure-rest fermata timing. The independent alphaTab
  1.9.0 comparison now audits written note onsets and releases, chord-member
  articulations, and pedal intervals more precisely. These comparator changes
  do not themselves change Acorde playback output.
- Analysis adds opt-in vertical sonorities, key-profile ranking, and
  source-beat-aligned BCMH comparison with music21 10.5.2. Minor-key diminished
  chords on the raised seventh now receive leading-tone Roman numerals,
  including supported inversions. The BCMH gains are development-corpus
  evidence, not a general or frozen-holdout parity claim.
- Opt-in contextual passing/neighbor-note insertion accepts chord plans,
  local keys, phrase endings, explicit selections, and a density cap. It
  returns scored candidates and preserves supported typed references when
  splitting source notes. The existing insertion API retains its signature;
  tied, tuplet, and other unsafe anchors remain conservatively skipped.

## 1.3.10 - 2026-11-06

- **Rust source compatibility:** New public fields on `Measure`, `Note`, `ScoreFragmentMeasureAttributes`, `PrintConfig`, `StandardBassCandidate`, and the standard-bass arrangement options/results require updates to complete struct literals. `ScoreChange`, `ScorePatch`, `SvgGlyphSource`, and `PdfError` add variants that require updates to exhaustive matches. Serde defaults help read older score JSON; they do not preserve Rust source compatibility. Saved preset/layer engine markers must be reselected for 1.3.10. See the migration notes.

### Fixed
- MusicXML wedges pair by their `number` and in time order per staff, so a crescendo that ends where a numbered diminuendo begins no longer draws a zero-length tick and a wedge running to the system edge. A wedge that would end on its own start note is drawn to the next note or the measure end (#391).
- Two-staff parts named "Pianoforte", "Klavier", "Πιάνο", "ピアノ" and other localized piano names, or with a piano instrument id, get the implicit piano brace (#391).
- Print lyrics (1.6 staff spaces) and directions, chord symbols and other annotation text (1.0 staff space) are larger and measured with matching glyph widths. Print lyric collision boxes use the lyric size, so neighbouring syllables no longer merge (#391).
- Print measure text (directions, tempo, `Fine`, …) moves past a slur or tie on its side of the staff instead of crossing it. Span drawing and text placement share one slur-geometry helper (#391).
- Print measures with lyrics keep room for their syllables: a measure is at least as wide as its widest lyric line, its first syllable clears the barline, and every staff of a bar with lyrics shares one beat-to-x map that gives each onset gap the lyric clearance it needs, taking room only from gaps that have more than they need, so syllables stay on their verse line and simultaneous notes stay aligned. A bar still too dense spreads its notes as far as fits instead of keeping colliding rhythmic positions (screen SVG included) (#391).
- Print widens the staff gap where a staff's lyrics would meet noteheads of the staff below in the same measure (e.g. high piano chords under a vocal line) (#391).
- MusicXML import joins several `<words>` in one direction, often split around a `<metronome>`, instead of keeping only the last (Webern's opening tempo printed as `ca 112)`) (#391).
- Physical print-page SVGs, and the PDF pages built from them, now contain only the notation that reaches each page. Previously every page carried the whole score hidden outside its viewBox (#183).
- A chord member tied into another voice's chord at the same onset now draws its tie. Previously only same-voice ties were drawn (#183).
- Print part labels split at their own line breaks, or at the middle space of a long name. They are sized to keep 3 mm of paper clear instead of reaching the page edge (#183).
- MusicXML import reports a wedge replaced by another start (`musicxml.unsupported-overlapping-hairpin`) and a wedge with no stop (`musicxml.unterminated-hairpin`), instead of dropping them silently. Open hairpin state no longer carries into the next part (#183).
- MusicXML import applies a mid-part `<sound><midi-instrument><midi-program>` as a part program change at its position, instead of ignoring it (#203).

### Added
- Opt-in SMuFL music fonts in `acorde-render-svg`. `SvgRenderConfig::with_smufl_font(family)`, or `SvgGlyphSource::Smufl`, draws clefs, noteheads, rests, accidentals, flags, time signatures, dynamics, common articulations and ornaments as SMuFL code points in a host-supplied font such as Bravura, Leipzig or Petaluma. Unmapped symbols stay vector and spacing is unchanged; default output is byte-identical. `glyph_coverage_for` reports `smufl:<family>`, and `render_print_page_svgs_with_glyphs` renders print pages with the setting. WASM render options accept `"smufl_font"`. No font is bundled (#393).
- `acorde-pdf` returns `PdfError::MusicFontText` for SVG containing SMuFL/Private Use Area text, because Harumi draws all SVG text with one font and cannot embed CFF music fonts (#393).
- Humdrum `**kern` and Plaine & Easie (PAE) import behind the new opt-in `acorde-io` features `humdrum` and `pae` (mirrored in the `acorde` umbrella crate, enabled in the CLI): `parse_kern`/`parse_kern_with_report` and `parse_pae`/`parse_pae_with_report`. Kern imports `**kern` spines as parts (lowest spine last), `*^`/`*v` sub-spines as voices, reciprocal durations including tuplets (3, 6, 12, 5, …), dots, chords, ties, slurs, beams, grace notes, common articulations, clef/key/meter/tempo interpretations and barlines/repeats. PAE imports the compact and `@field:` forms: clef/key/time codes, octave marks, carried durations and rhythmic patterns, accidentals, rests, measure rests, chords, grace notes, beams, ties, fermatas, tuplets, barlines/repeats and `!…!f`/`i` repeats. Anything outside the subset is a located `humdrum.*`/`pae.*` import diagnostic; empty, malformed and oversized input returns `Err`. Malformed structure is reported as `Error::Xml("Humdrum: …")` / `Error::Xml("PAE: …")` so the public `Error` enum is unchanged. `acorde convert`/`info`/`report` accept `.krn` and `.pae`. Self-authored CC0 fixtures (`chorale_excerpt.krn`, `incipit_compact.pae`, `incipit_fields.pae`) round-trip through MusicXML (#392).
- `PrintConfig.system_spacing` (`Justified`, the default, or `Packed`). Justified spreads each page's systems over the usable height, up to 1.6 times their reserved height, so pages are not left half empty and the staff space can grow. Spacers and the fixed-height policy keep their positions (#391).
- `scripts/compare_print_corpus.py` measures Acorde print pages and Verovio 6.3.0 on the same MusicXML in headless Chrome: page and system counts, elements past the page edge or margins, text-over-notation and text-over-text candidates, staff space, font sizes, mark counts against the source, and import diagnostics. The ten-score record is in `docs/archive/print-corpus-verovio.md` (#183).
- `scripts/compare_audio_corpus.py` measures Acorde and alphaTab PCM against the same playback schedule (onsets, paired onset difference, release into rests, buffer end, level, import diagnostics). The eight-score record is in `docs/archive/playback-audio-corpus.md` (#203).
- Standard-bass candidates carry a readable `label` (e.g. `C bass + Em chord`) and a `realization` (`direct` or `combined`), and arrangement results report `edition_kinds` (`direct-buttons`, `combined-buttons`, `simplified`, `no-candidate`) and the `harmony_source` (`supplied` or `editorial-proposal`, an option echoed from the input). All new fields default for existing JSON (#358, #359).
- `standard_bass_double_chord_candidates` (Rust and WASM) searches one bass plus two chord buttons, opt-in, capped at 256 results, each button required to contribute a requested pitch class (#358).
- `arrange_standard_bass_proposed_harmony` proposes editorial harmony for the selected melody with `suggest_chord_plans` and marks the result `editorial-proposal` (#359).
- `arrange_standard_bass_with_phrases` lets the melody follow explicit measure-range voice choices; source addresses refer to the unmodified score and playback is re-checked against it (#359).
- A synthetic polyphonic regression test checks the loss report (every source pitch kept or omitted exactly once) and fail-closed ambiguity and omission diagnostics (#359). A Bach Sarabande fixture was not added: the site file is CC BY-SA 3.0.

- Add `acorde mcp --root <dir> [--allow-write]`, a local MCP server over stdio (rmcp 3.8). It
  exposes `score_info`, `validate_score`, `import_report`, `compatibility_report` and
  `render_svg_preview` with the same results and diagnostics as the corresponding CLI paths, plus
  reviewed editing: `open_session`, `preview_edit` (semantic diff and validation, no change),
  `apply_edit` (only the current, valid, previewed proposal), `undo_edit`/`redo_edit`,
  `session_diff`, `write_score` and `close_session`. Ten `Command` types are exposed. Writing
  requires `--allow-write` and an explicit destination inside a root, never replaces the source,
  replaces another existing file only with `overwrite: true`, refuses scores with validation
  errors, and returns the export loss report. Paths must resolve, after symlinks, inside a
  configured root; inputs over 64 MiB and results over 8 MiB are refused. No HTTP transport.
  Tests drive the server both with raw JSON-RPC and with the rmcp client SDK.
- MusicXML export now reports `musicxml.export-shadowed-default-tempo` when a non-default score
  tempo is dropped because the first measure has its own tempo mark (it re-imports as 120 BPM).
- MSCX/MSCZ export writes the score tempo in the first bar when that bar has no tempo of its own, so `settings.tempo_bpm` and playback timing survive a roundtrip (#379).
- Add `arrange_profiled_accompaniment` and `profiled_accompaniment_capabilities` (Rust and full/viewer WASM): `bass-pulse`, `alternating-bass`, `offbeat-chords`, `waltz-bass` and `waltz-alternating-bass` with an explicit standard-bass button profile. Each attack reports the one button actually pressed, its sounding MIDI and per-attack omissions; alternate basses come only from supplied buttons; expanded playback attacks are checked against actions and can be screened with a caller transition policy. `arrange_profiled_bass_pulse` is unchanged (#378).
- Add `arrange_standard_bass_transposed` and `evaluate_standard_bass_transpositions` (Rust and full/viewer WASM): transpose the selected melody and explicit harmony (respelled for the key at each chord, including slash basses and local key changes), then choose buttons again from the unchanged profile, with optional transition screening on the expanded playback order. The bounded search (at most 25 semitone values) classifies each value as arranged, out of range, no button combination, transition rejected or unsupported (#377).

## 1.3.9 - 2026-11-02

- Add explicit standard-bass button profiles, located candidate search, melody-pitch selection and bounded repeat-aware transition/alternative search in Rust and WASM. Source-pitch omissions are reported and results require performer review. A fixed 16-measure Eventide fixture checks selected-melody playback and MSCZ roundtrip with synthetic harmony and a mock profile; it does not establish physical reach or a publishable edition.
- Preserve same-onset voice alignment at supported system openings, and improve diagnostics for unsupported accompaniment rate and range.
- **Compatibility:** `Note::hairpin_above` is a new serde-defaulted public field and new `AccordionPattern` variants affect exhaustive Rust matches. Preset and layer engine markers change with the release; reselect saved inputs. Standard-bass default chord capabilities also change. See the migration notes.

- Correct standard-bass preset and chord-plan capabilities: the documented 12-root default model accepts dominant sevenths and rejects augmented/diminished triads; callers using the latter must choose another arrangement. Add a profiled bass-pulse preset with actual button pitches, per-attack actions and explicit omission reports.

- Whole-score transposition updates chord roots/slash bass and key-aware pitch spelling; checked transposition rejects out-of-range pitches and unsupported fret/pedal rewriting instead of silently clipping.

- Add a lossless single-staff polyphony splitter for free-bass accordion in Rust and WASM, with declared hand limits, pitch provenance and explicit review requirements.

- Add a conservative, explicitly keyed passing/neighbor-note insertion API for Rust and viewer WASM, with source mapping and diagnostics.

- Add driving and lighter 4/4 bass/chord accompaniment options, with explicit
  accent, articulation and standard-bass rate policies. New enum variants require
  updates to exhaustive Rust matches; see the migration notes.

- Add fine bass/chord and habanera 2/4 accompaniment presets. New `AccordionPattern`
  variants require updates to exhaustive Rust matches; see the migration notes.

- Preserve explicit above/below hairpin placement in MusicXML, MSCX, and MEI. SVG and print
  layout reserve additional space for tested adjacent-staff collisions; complex cases remain open.

- Improve beam clearance for chords and refine two-note beam slopes using
  Verovio comparisons. Two-staff pairs account for secondary beams, mixed
  durations, stem attachment, and available clearance in SVG and print.

- MSCX/MSCZ import accepts partial forward moves between directions after a
  backward voice location, without inserting rests or moving later notes.
  Notes and rests at an unresolved backward position still fail explicitly;
  the existing direction-position loss diagnostic remains.

## 1.3.8 - 2026-11-02

- **Compatibility.** Rust 1.89 is now the workspace minimum. Explicit accidentals,
  hidden time signatures, and shared dynamics add public model fields or variants;
  see the migration notes before updating exhaustive Rust matches or struct literals.
- SVG engraving improves slur clearance around stems and beams, simultaneous-voice
  alignment, and grace-note placement. Some dense or multi-part collisions remain open.
- MusicXML import and playback preserve timed pedal changes and dynamics; measured
  single-note tremolo and shared fermata timing are supported. MuseScore instrument
  channels and supported tie locations are retained.
- Update png to 0.18.1, zip to 9.1.3, harumi to 1.23.8, uuid to 1.29.0, and
  rustysynth to 1.3.8.

- Offline render manifests preserve pedal controls attached to rests, including
  swing timing. Hosts can explicitly coalesce identical shared unisons while
  retaining each source address; ordinary playback remains independent.
  MusicXML import reports noncontiguous ties without guessing a sustain.
- MusicXML accepts exactly representable triplet voice-entry gaps and resolves
  numbered slurs by score time across staves. MSCX/MSCZ import MuseScore 4
  chord ornaments and report unsupported cross-staff slur export. Accidental
  reminders no longer repeat after the first occurrence or override the key.
- Single-voice slur side selection now considers mixed stem directions within
  a phrase. Chord stems use inner notes to resolve symmetric outer pitches;
  beams avoid crossing interior noteheads and flatten for beam-side interior
  extrema. Screen and print regressions cover the Verovio-guided cases.
- Same-system slurs now consider the horizontal positions of intermediate
  notes when determining their quadratic bow, improving clearance for peaks
  away from the middle of a phrase.
- Same-system slurs now account for the actual quadratic bow when clearing a
  central high or low note in a phrase.
- Physical print SVG/PDF now keeps a short final system at a notation-demand
  width, including a one-system score. On a same-input Verovio 6.3.0 A4 probe,
  Acorde's one-bar staff shrank from 176.6 to 24.5 mm versus Verovio's 22.0 mm;
  a dense final bar still receives a full line.
- A partially authored beam now carries its explicit stem direction to the
  unmarked notes in the group. Same-input Verovio 6.3.0 probes with upper and
  lower two-note slurs match the resulting up/down stem and opposite-side slur
  placement in both screen and print SVG.
- MusicXML pedal stop followed by start at one score cursor now puts both
  playback actions on the following note while preserving the printed spanner
  endpoint. Full-SF2 rendering releases the old pedal before pressing the new
  one, so the new note keeps its intended sustain. The pinned Webern MXL and a
  synthetic WAV regression cover the retake.
- MusicXML slurs without an explicit `placement` now use the starting Bezier
  control's vertical sign as a bounded above/below hint. The pinned Quilter
  opening phrase bows above its notes, as in Verovio 6.3.0, instead of below
  them. SVG and print slurs use a filled, tapered curve rather than a hairline.

## 1.3.7 - 2026-10-31

- **[breaking for exhaustive Rust source]** `Measure` now has serde-defaulted
  `time_symbol` and `metronome_mark` fields; `StyledText` has a serde-defaulted
  beat position. Score diff/patch enums gained corresponding variants.
  Complete struct literals and exhaustive matches need updating; stored score
  JSON remains readable.
- MusicXML now preserves written common-time and cut-time symbols separately
  from the 4/4 and 2/2 rhythmic values. Screen SVG and print PDF draw vector
  meter glyphs, including a change inside a system. The pinned Quilter piano
  score now prints C on both staves as in the Verovio reference.
- Native and full-SF2 WAV rendering now accepts written `tenuto` when the
  playback schedule has already retained the note's full duration. The pinned
  CC0 Webern score previously failed with `unrealized note expression`; it now
  renders 132 events at both 16 and 48 kHz with the alphaTab-bundled SF2.
- MusicXML now retains explicit metronome equations, including beat unit, dots,
  parentheses, and rate, separately from playback tempo. The Quilter Prelude's
  written quarter-note `=69` appears beside its opening tempo words in screen
  SVG and print PDF. MusicXML roundtrip and score patches preserve the mark;
  a mark without `<sound>` does not invent a playback tempo.
- `audio-render --realize-ornaments` now uses the opt-in deterministic ornament
  schedule for WAV output. Realized attacks no longer carry the ornament mark
  as an unsupported, unrendered instruction; other articulations remain.
  The pinned Chopin Prelude now exports a complete full-SF2 WAV with 603 events.
- Playback now sounds written grace notes before the following main note, borrowing
  a bounded slice from the preceding rhythmic slot (or the main note at the
  beginning of playback). MusicXML-to-MSCZ round trips preserve those attacks.
  On the pinned Chopin Prelude case, the two missing grace attacks now sound
  without moving the following written main-note onsets.
- Physical print pages now move a below-staff direction a short distance right
  when its text box still touches a chord after vertical clearance. The move is
  capped at three staff spaces so longer directions keep their measure anchor.
- Print layouts with opening title and movement/composer credits now reserve
  16 mm before the first music system when the page has room. The physical
  page SVG and vector PDF use the same shifted coordinates, keeping credits
  clear of the opening staff and repaginating if the first page fills.
- Offline PCM16 WAV export now accepts an explicit peak target through
  `audio-render --normalize-peak-dbfs`. The bounded, deterministic pass preserves
  timing and reports input rail samples, so earlier clipping is not hidden.
  The comparison script also reports per-channel peaks and out-of-range
  float samples instead of relying only on a stereo downmix.
- MIDI export now assigns overlapping same-pitch notes to separate channels and
  mirrors their program and controller events. Reimport recognizes mirrored
  control streams without adding duplicate score automation. On the pinned *Just for Today*
  score, all 579 note onsets and durations match Acorde's playback schedule;
  previously eight note durations were ambiguous on one channel.
- The `bass-pulse`, `alternating-bass`, and `offbeat-chords` accordion presets
  now fill 9/8 with three dotted-quarter pulses. Pickup and shortened bars
  retain their measure phase; eighth-aligned chord changes, playback, MSCZ
  export, and bass-staff SVG addresses are covered by regressions.
- MusicXML now retains a direction word's quarter-note position in `StyledText` and
  round-trips it with `<offset>`. Print SVG anchors above-staff words to the notes'
  reflowed beat positions; the two `L.H.` marks in the pinned Quilter Prelude are
  placed at their authored beats rather than spread by a repeated-word heuristic.
  Below-staff words keep their established grand-staff clearance placement.
- MusicXML/MXL now imports each part's initial MIDI volume and front-hemisphere pan into
  CC7/CC10. These settings reach MIDI export and full-SF2 stereo audio and survive MusicXML
  roundtrip at seven-bit controller precision. Rear-hemisphere pan is reported as an import
  loss because MIDI pan cannot encode it. The pinned *Aloha Oe* render now has distinct left
  and right channels; this is a fixed-score correction, not a general audio-quality ranking.
- MusicXML import now keeps later and repeated direction words within one measure, including
  both `L.H.` marks and `poco cresc.` in the pinned Quilter piano score. Print rendering reserves
  a text lane between those grand staves and keeps below-staff words clear of noteheads.
- Full-SF2 audio rendering now applies authored MIDI program changes at their scheduled frames
  and uses the selected preset for later attacks on the source part and channel. Missing presets
  still fail explicitly. This closes one instrument-change gap; same-input alphaTab sound-quality
  superiority is unproven.

## 1.3.6 - 2026-10-31

- Preserved ABC closing bars and corrected marcato orientation. MSCZ export now keeps the
  initial staff clefs, and SVG reserves space for inline meter changes and improves print
  direction legibility. These focused fixes do not establish overall engraving parity.
- Recorded a same-score PCM timing comparison with alphaTab for the pinned fixture. The
  measurement does not establish general playback or audio-quality superiority.
- Kept accordion preset phase through fractional pickups and added versioned free-layer
  combinations and shuffle. New 3/4 waltz patterns provide bass–chord–chord accompaniment;
  an explicit one-note drone sustains through each authored bar independently of chord changes.
  The Rust and viewer WASM APIs preserve source melody, short bars, rests, and repeat playback
  within their documented ranges and rhythm limits.

## 1.3.5 - 2026-10-31

- Fixed ABC alternate-ending closure so repeated sections and playback retain their intended
  span when the ending marker is implicit.
- Added source-positioned chord-plan extraction with exact beat fractions, provenance,
  coverage diagnostics, and an opt-in written-accompaniment analysis. Bounded melody-aware
  chord proposals and replay are available through Rust and viewer WASM. Generated harmony is
  a suggestion and is not presented as historical source evidence.
- Kept accompaniment patterns on the authored measure phase when a chord changes; repeating
  the same chord no longer restarts alternating bass or arpeggios. Preset configurations now
  use a versioned content fingerprint to replay on an equivalent re-parsed score while
  retaining the new input's note IDs. Legacy exact-ID configurations remain accepted with
  their original score and engine version.
- Kept the v1.3.4 Rust struct-literal shape of `AccordionPresetConfig` and
  `AccordionPresetCapabilities`; the fingerprint version is encoded in the existing string.

## 1.3.4 - 2026-10-31

- Added physical page SVG and vector PDF export from validated print layouts, including WASM page
  SVG access, piano and staff-group braces, span continuation, and bounded publication text.
  Density-aware breaks, notation-weighted measure widths, lyric clearance, and larger print text
  improve the pinned piano and vocal fixtures. Broader collision and print-quality review remains
  open; this release does not establish parity with Verovio.
- Added source-backed chord annotations, musical-position comparison, optional display beams,
  MusicXML publication credits, and safer MuseScore nested-excerpt handling.
- Added bounded SF2-to-WAV rendering, note release and score-pedal behavior, plus an opt-in full-SF2
  engine for wider GM preset coverage. The full-SF2 path applies authored pitch bend and MIDI
  CC 1, 7, 10, 11, and 64 on the frame schedule, with isolated channels for overlapping voices.
  Same-input alphaTab comparisons are recorded for fixed fixtures; audio-quality equivalence or
  overall superiority has not been established.

## 1.3.3 - 2026-10-30

- Added bounded print-page validation and PDF assembly from page SVGs with page order and media
  boxes taken from a validated print layout.
- Preserved pickup and shortened-bar timing in MSCZ and ABC, corrected tied staccato playback,
  and kept adjacent authored tuplet groups distinct through layout, SVG, and format export.
- Added source-preserving accordion reduction, explicit-chord and layered accompaniment, and
  versioned seeded presets through Rust and WASM. These APIs return source mappings and diagnostics;
  their documented ranges and host integration limits still apply.
- Raised the all-feature Rust line coverage reported by Codecov on `main` to 92.04%. A regression
  test also found and fixed a panic when tablature optimization encounters an empty voice.
- **[breaking]** `Note` now carries `tuplet_boundary` for authored group edges. Stored score JSON remains readable
  through a default, but Rust code using complete `Note` struct literals must add the field.

## 1.3.2 - 2026-10-30

- Preserved more authored MusicXML semantics during import: part labels, rest notation, beam
  grouping, tempo words, text placement, and voice slots across measures.
- Corrected playback timing for swing pairs, global tempo, irregular measures, cross-voice ties,
  positioned rests, and MIDI export; cue notes no longer produce sounding attacks. Independent
  alternate endings in MSCZ now unfold in the intended order.
- Aligned tuplet beam starts with beat boundaries in SVG output.
- Added an opt-in `playback-only` WASM profile for MSCZ playback event scheduling. The default
  browser API remains available through the full profile.
- Added Codecov reporting and README badges. Workspace line coverage reached 91.02% under the
  all-feature `cargo llvm-cov` command used by CI.

## 1.3.1 - 2026-10-30

- Fixed MSCZ alternate-ending markers that have an orphan closing marker or an open final
  beginning marker. Round-tripping now preserves repeat expansion and playback events.
- Fixed MSCZ parsing of self-closing `<voice/>` elements so later voice slots and tied-note
  playback remain aligned.
- Fixed MuseScore 4.7 MSCZ imports whose `<Part><Staff>` declarations omit IDs. Initial
  `defaultClef`, instrument-relative clefs, and transposition now follow the actual score staves;
  an explicit first-measure clef still takes precedence.
- Added an opt-in `viewer` WASM profile for ABC/MSCZ viewing while retaining the full API as the
  default. The viewer build, browser contract, size, and cold-start evidence are documented in
  `docs/wasm-viewer-profile.md`.
- Fixed WASM SVG `options_json` handling of `staff_gap` across direct, layout, row, and metadata
  rendering. Invalid gaps now return an error instead of being ignored.

## 1.3.0 - 2026-10-28

- Restored `SvgRenderOptions` to its original four public fields. Versions 1.2.19 and 1.2.20
  added `staff_gap`, which broke downstream Rust struct literals despite being patch releases.
- Added `SvgRenderConfig::new(options).with_staff_gap(...)` plus configuration-aware SVG and
  metadata entry points. Future renderer settings belong in this builder type.
- Added an external-crate-style compile regression test for the legacy options literal.
- Renderer and analysis benchmark commands now record fixed-input repetition metadata and host
  information for reproducible local timing evidence; the analysis timing mode requires an explicit
  CPU label.
- Simplified the scorecard and interchange evidence, and documented the published
  `SvgRenderOptions` source-compatibility exception for Rust struct literals.

Recent release notes are listed here; older notes are linked below. Repository tags and commit
history retain the implementation record. Score JSON additions are backward-compatible unless marked
**[breaking]**; consumers should accept unknown additive fields and retain `#[serde(default)]`
compatibility.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

Older release notes are preserved in the archive. Each heading below keeps its existing link.

## [1.2.20] - 2026-10-28

[Full release notes](docs/archive/changelog-1.2.13-1.2.20.md#1220---2026-10-28).

## [1.2.19] - 2026-10-28

[Full release notes](docs/archive/changelog-1.2.13-1.2.20.md#1219---2026-10-28).

## [1.2.18] - 2026-10-25

[Full release notes](docs/archive/changelog-1.2.13-1.2.20.md#1218---2026-10-25).

## [1.2.17] - 2026-09-28

[Full release notes](docs/archive/changelog-1.2.13-1.2.20.md#1217---2026-09-28).

## [1.2.16] - 2026-09-28

[Full release notes](docs/archive/changelog-1.2.13-1.2.20.md#1216---2026-09-28).

## [1.2.15] - 2026-09-28

[Full release notes](docs/archive/changelog-1.2.13-1.2.20.md#1215---2026-09-28).

## [1.2.14] - 2026-09-27

[Full release notes](docs/archive/changelog-1.2.13-1.2.20.md#1214---2026-09-27).

## [1.2.13] - 2026-09-27

[Full release notes](docs/archive/changelog-1.2.13-1.2.20.md#1213---2026-09-27).

## [1.2.12] - 2026-09-27

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#1212---2026-09-27).

## [1.2.11] - 2026-09-27

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#1211---2026-09-27).

## [1.2.10] - 2026-09-27

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#1210---2026-09-27).

## [1.2.9] - 2026-09-27

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#129---2026-09-27).

## [1.2.8] - 2026-09-27

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#128---2026-09-27).

## [1.2.7] - 2026-09-27

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#127---2026-09-27).

## [1.2.6] - 2026-09-27

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#126---2026-09-27).

## [1.2.5] - 2026-09-27

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#125---2026-09-27).

## [1.2.4] - 2026-09-27

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#124---2026-09-27).

## [1.2.3] - 2026-09-23

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#123---2026-09-23).

## [1.2.2] - 2026-09-22

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#122---2026-09-22).

## [1.2.1] - 2026-09-22

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#121---2026-09-22).

## [1.2.0] - 2026-09-21

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#120---2026-09-21).

## [1.1.7] - 2026-09-20

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#117---2026-09-20).

## Earlier releases

[Full release notes](docs/archive/changelog-1.1.7-1.2.12.md#earlier-releases).
