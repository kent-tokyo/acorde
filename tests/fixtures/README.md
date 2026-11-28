# Test fixtures

The machine-readable inventory, provenance, checksums, evidence mode, and expected losses are in
[`manifest.json`](manifest.json). The evaluation rules are documented in
[`docs/interchange-evidence.md`](../../docs/interchange-evidence.md).

`just_perfect_fifth_on_c.mid` is a public-domain MIDI file by Hyacinth, obtained
from [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Just_perfect_fifth_on_C.mid).
The file description documents the pitch-bend event (`80,64`) used by the MIDI
round-trip regression test. The source page was accessed on 2026-09-03.

SHA-256: `ff60a251a10c7886d4342a6d37fbe0c85ebdd24571d013cbcddfb37ce4399505`

`4_steps_in_31-et_on_c.mid` and `septimal_major_third_on_c.mid` are additional public-domain
Wikimedia Commons pitch-bend fixtures. Their source pages identify the files as public domain and
describe the authored pitch-bend values; they cover a signed negative and positive nonzero bend.
Their source URLs and SHA-256 values are pinned in `manifest.json`.

## MIDI corpus policy

`program_change_piano_violin.mid` and `program_change_piano_piano.mid` are
self-authored two-note MIDI files at 480 ticks per quarter. Both start with
piano program 0 and C4; at tick 480 the first selects violin program 40 before
E4, while the control selects piano program 0. They are used only for a bounded
full-SF2 audio-render check; their hashes are in `manifest.json`.

The checked-in MIDI set is intentionally a small, legally conservative smoke corpus. New
reproducible boundary cases should be self-authored or explicitly dedicated to CC0/public domain;
the manifest must record the source, license, checksum, and expected semantic fields. The target
boundary matrix includes note pairing and overlaps, multiple tracks/channels, tempo and meter
changes, controllers, program changes, aftertouch, percussion channel 10, signed pitch-bends at
`-8192`, `0`, and `8191`, SMPTE timing, long tick gaps, and malformed-event diagnostics. The
in-memory regression cases `generated_boundary_corpus_preserves_event_meaning` and
`generated_boundary_corpus_reports_timing_and_pairing_boundaries` exercise these protocol
boundaries without adding third-party music to the repository.

Large third-party corpora are **not** downloaded during tests and are **not** automatically added
to this directory. They belong to an external validation run with a separate manifest. In
particular, a dataset's top-level license does not by itself establish that every contained MIDI
transcription is redistributable. Only individually reviewed Public Domain/CC0 or otherwise
permission-cleared files may be promoted into the checked-in fixture corpus.

The external-comparison corpus contract is
[`benchmarks/interoperability/phase18a.json`](../../benchmarks/interoperability/phase18a.json).
It reuses only registered fixtures and requires a separate output SHA-256, external-tool version,
options, typed semantic changes, and source/candidate loss diagnostics. External artifacts are
not added automatically: a nonzero producer exit or unreviewed provenance remains an observation,
not a passing compatibility gate.

`UprightPianoKW-small-20190703.sf2` is a real SF2 fixture from the FreePats Upright Piano KW
sound bank. It is released under the CC0 1.0 public-domain dedication:
[source and license](https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html). It is used
only for bounded PCM decode and deterministic render regression tests.

SHA-256: `cf2a98eb38a32c4954b4b6e2caae4112d62dd8e892eceefdd7942b0e7d01ac2f`

`FluidR3Mono_GM.sf3` is the real SF3 fixture from the MuseScore 2.1 source tree. Its bundled
license text identifies the FluidR3Mono work as MIT and requires retaining the acknowledgements:
[source](https://github.com/musescore/MuseScore/tree/2.1/share/sound). It is used for the optional
SF3 Vorbis decode and deterministic render regression tests.

SHA-256: `cfcd66d89e8386823400eca64934b14fbea7bf48ba1f00d21189af1262794ec2`

`interchange_subset.mei` and `interchange_subset.mscx` are self-authored, redistributable fixtures
for the local MEI/MSCX semantic boundary. They cover MEI tie/layer/microtone, chord-label,
editorial/navigation data and MSCX tab staff tuning, string/fret, bend, Tremolo, and simple
Harmony/name and typed Text data. Their checksums and expected loss contract are pinned in
`manifest.json`.

`interchange_multistaff.mei` is a self-authored, redistributable MEI fixture for the multi-staff,
multi-layer subset. It covers score-level treble/bass clefs and independent layer content; its
checksum and expected loss contract are pinned in `manifest.json`.

`interchange_figured_bass.mscx` is a self-authored MSCX fixture covering an ordered pair of native
`FiguredBassItem/digit` values. It is used for structured import and no-loss regression coverage;
its checksum and expected loss contract are pinned in `manifest.json`.

`openscore_lieder_aloha_oe.mscx` is an external OpenScore Lieder fixture at the pinned revision
recorded in `manifest.json`. The upstream repository declares the score corpus CC0. It is used as
an import-only MuseScore 3.6.1 smoke corpus; MSCX export is not claimed.

`openscore_lieder_aloha_oe.mxl` is the MusicXML export of the same CC0 score at the independently
pinned revision in `manifest.json`. Its physical 3/4+1/4 and 7/8+1/8 split measures are used for
an import-only playback onset regression; MusicXML export is not claimed.

`openscore_lieder_brahms_gestillte_sehnsucht.mxl` is the full CC0 OpenScore Lieder
MusicXML score of Brahms's *Gestillte Sehnsucht*, Op. 91 No. 1. Its upstream revision,
path and checksum are pinned in `manifest.json`. After a failed frozen print evaluation,
it became development data for cross-staff beams, hidden timing rests and authored
tuplet visibility. It is no longer an unseen evaluation input.

`harmony_written.musicxml` is a self-authored fixture for Roman numerals, local keys,
inversions, and authored root/kind text including an explicitly empty root label.

`musicxml_hidden_notations.musicxml` is a self-authored fixture for separate visible
and hidden notation layers. Hidden performance articulations remain in the model
and playback; hidden tuplet digits and brackets do not appear in print.

`freilachs_no_17.mscz` and `freilachs_no_17_accordion.mscz` are public-domain
score archives from the pinned fisarmonica.org revision in `manifest.json`.
Their two independent repeat/alternate-ending groups are tested through direct
MSCZ import and WASM playback scheduling. The expected 36 played bars and 72 beats
cover this playback boundary; other MuseScore interchange fields are not evaluated.

`openscore_omr_score_1003.mscz` is a small compressed MSCZ fixture from the MuseScore OMR
benchmark dataset. The dataset README declares the underlying works Public Domain/CC0-1.0; the
Hugging Face revision, source path, checksum, and import-only evidence mode are pinned in
`manifest.json`. It is used to test bounded ZIP extraction and real MSCX parsing; export is not
claimed.

`crates/render-svg/tests/fixtures/openscore_omr_1003_export.musicxml` is a MuseScore
export of the same source, retained for the lyric/articulation print regression. Its
SHA-256 is `c3310136d683d4837ab165e4446bddd6848bcc3436c063286c5af78e7144a274`.

`openscore_omr_score_1033.mscz` is a second fixture from the same pinned CC0-1.0 dataset and
forms the MuseScore 4.6.3 compressed-MSCZ pair. Both are import-only fixtures.
Three additional MuseScore 4.6.3 MSCZ samples (`1035`, `1036`, and `1016`) cover zero-diagnostic
scores with 1-part/14-measure, 4-part/72-measure, and 1-part/22-measure structures. Their
revisions and checksums are pinned in `manifest.json`.
`openscore_omr_score_1003.mscx` and `openscore_omr_score_1033.mscx` are the corresponding
extracted MSCX payloads from those archives; their source paths and checksums are pinned so the
compressed and uncompressed representations can be tested as a pair.

`issue_283_overlapping_ottavas.mscx` is a self-authored synthetic score. MuseScore 4.7.5 MIDI export gives pitches 91, 67, 60, 79 at beats 0, 1, 1, 2; it wrote valid MIDI before crashing on shutdown. The fixture isolates staff-wide octave offset precedence and is not evidence of general MuseScore interchange fidelity. Its SHA-256 is pinned in `manifest.json`.

`cross_voice_slur.musicxml` is the synthetic reproduction from [Issue #293](https://github.com/kent-tokyo/acorde/issues/293). `issue_293_musescore475_cross_voice.mscz` was generated from that reproduction by MuseScore Studio 4.7.5 (revision 3654226). MuseScore produced a valid archive and then crashed during shutdown. Tests evaluate the cross-voice slur endpoints and SVG continuation; they do not claim lossless preservation of every other field. Both fixture hashes are pinned in `manifest.json`.

`issue_297_repeated_accidentals.musicxml` is a self-authored three-note fixture.
MuseScore 4.7.5 rendered two accidental glyphs from Acorde's MSCZ export; it wrote
the SVG before crashing at shutdown. The input hash is pinned in `manifest.json`;
this verifies the example, not general engraving quality.

`issue_292_hidden_time.musicxml` is a self-authored two-measure hidden-meter fixture.
MuseScore 4.7.5 reopened the Acorde-exported MSCZ and preserved the hidden second meter
in MusicXML; it wrote its output before crashing at shutdown. Its input hash is pinned in
`manifest.json`; this checks the visibility example, not general interchange quality.

`issue_203_instrument_change.musicxml` is a self-authored two-bar score whose second bar
changes the part to MIDI program 41 with `<sound><midi-instrument>`; it is the instrument-change
input of the Issue #203 audio corpus.

`issue_311_trill.musicxml` is a self-authored one-note score;
`issue_311_musescore_trill.mscz` was generated from it by MuseScore Studio 4.7.5.
MuseScore wrote the archive but crashed during shutdown. The regression covers the
trill mark, SVG and playback metadata; it does not establish general compatibility.

`issue_280_channel_switch.mscx` is a self-authored one-voice score converted
by MuseScore Studio 4.7.5, then given explicit native pizzicato/arco channel
switches. MuseScore exported MIDI with programs 45 and 40 respectively before
crashing at shutdown. The fixture currently documents a diagnosed playback loss.

`issue_339_handel_allemande.mscz` is the published fisarmonica.org playable edition of
[Mutopia 166](https://www.mutopiaproject.org/cgibin/piece-info.cgi?id=166), whose source is
listed as public domain. The source revision and archive SHA-256 are pinned in `manifest.json`.
`issue_339_handel_playback_v137.json` contains the ordered part, beat, pitch in cents, and
duration projection from the pinned Acorde v1.3.7 viewer WASM on that exact archive. It is a
playback regression for this one score, not a general MSCZ fidelity claim. Exact positioning
of backward non-note directions remains reported as unsupported.

`issue_295_interstaff_hairpin.musicxml` is a self-authored piano score with a below-staff
crescendo and high notes on the lower staff. It is a focused inter-staff clearance example, not a
representative corpus. Verovio 6.3.0 and Acorde were rendered from this same input; both avoided
a wedge/note collision in this example, while Acorde used more inter-staff space.

- `openscore_gossec_quartet_rh189.mxl`: OpenScore StringQuartets, Gossec RH 189 (CC0-1.0), pinned revision and hash in the manifest. Full-score regression for hidden notation layers and second-violin fingerings near adjacent staff notation.

- `crates/render-svg/tests/fixtures/wolf_italian_serenade_pizz_excerpt.musicxml`: measures 636–643 from Hugo Wolf, *Italian Serenade*, OpenScore/StringQuartets revision `2614b0b2958dd1ce3f52e172a43e5f4d0e29570f`, `scores/Wolf,_Hugo/Italian_Serenade/sq8812200.mxl` (CC0-1.0). Initial attributes are copied from measure 1 for this isolated regression excerpt.

- `crates/render-svg/tests/fixtures/openscore_lieder_stanford_ask_me_no_more_m1-5.musicxml`: measures 1–5 of Stanford, *A Cycle of Songs*, Op. 68 No. 9 "Ask me no more", OpenScore/Lieder revision `38c5db510224d9facdc4b08d741fc788cfb58ea8`, `scores/Stanford,_Charles_Villiers/A_Cycle_of_Songs,_Op.68/9_Ask_me_no_more/lc6794671.mxl` (CC0-1.0), exported to MusicXML by MuseScore 4.7.5 for the v3 print holdout (#499). Header, credits and default/relative positions were removed. Regression for #521: the piano's "Andante espressivo" caption is wider than every bar it overlaps. SHA-256 `94266d66829270d01e2a14e85537ac71e50643404087ed09fffe4d5622047538`.

`issue_476_harmony.musicxml` is a self-authored C, G7, B-flat minor over D,
and F-sharp 7 over C-sharp probe. `issue_476_musescore475.mscz` was generated
from it by MuseScore Studio 4.7.5 (revision 3654226). The app wrote the archive
before crashing on shutdown. Reopening Acorde's MSCZ in the same MuseScore
version rendered these four chord symbols with their roots and slash basses.
The verification used `mscore -F -o output.png input.mscz` and
`mscore -F -o output.musicxml input.mscz`. The displayed symbols were
`C`, `G7`, `B♭m/D` and `F♯7/C♯`; the re-export retained the four structured
roots, kinds, basses, and four quarter-note pitches. This is a fixed-fixture
check, not a claim of complete MuseScore interchange support.

`issue_476_musescore475_lesson.musicxml` is the MuseScore 4.7.5 re-export of
the response arrangement defined in `issue_476_lesson_probe.rs`; its playback
events are compared with the Acorde-generated score.
