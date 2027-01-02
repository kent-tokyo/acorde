# Benchmark summary

The latest result for each comparison with another tool, with where it comes from. Each row
holds only for its own inputs, versions and settings; a lead on one corpus does not show
general compatibility, engraving, playback or analysis superiority. "Recorded" rows are
copied from the dated evidence documents and were not re-run for this page.

Last updated 2027-01-01. "Re-measured" rows were run on 2026-12-26 on one shared cloud VM
(Intel Xeon @ 2.30GHz, 4 vCPU, Linux x86_64, Rust 1.100.1, Node 22.24.0), against release
`v3.5.0` and `main` at `89a6add0`.

## Competitor comparison for v3.8.0 (2027-01-01)

Measured on one shared cloud VM (Intel Xeon @ 2.10GHz, 4 vCPU, Linux x86_64, Rust 1.100.1,
Node 22.24.0, wasm-pack 0.15.0, wasm-opt 116) with
[`bench_competitors.py`](../../scripts/bench_competitors.py) and the scripts it calls. Reports are
in [`v3.8.0/`](v3.8.0/). Analysis rows re-measure sets that were already scored, so they are not
new holdout results. Times are only comparable within one row's run.

Print against Verovio 6.5.0, A4. "Ratio" is Acorde's time divided by Verovio's.

| Inputs | Release | Total ms: Acorde / Verovio | Total ratio | Median ratio | Median peak MiB | Pages |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 4 short songs, 4 measures per system | 3.7.0 | 423 / 399 | 1.06 | 1.03 | 151 / 224 | 10 / 9 |
| | 3.8.0 | 385 / 392 | 0.98 | 0.98 | 148 / 215 | 10 / 9 |
| 24 long scores, up to 64 per system | 3.7.0 | 24,375 / 4,841 | 5.03 | 1.37 | 149 / 219 | 150 / 122 |
| | 3.8.0 | 15,510 / 5,519 | 2.81 | 1.31 | 141 / 219 | 150 / 122 |

One chamber score (`chamber-pdmx-QmXAYagk2vmZtYvB`, 9.8 s against 1.9 s, 46 pages against 35)
accounts for most of the long-score total. The goal of a ratio of 1.2 or less is not met.

MusicXML round trip, notated elements kept (music21 10.5.3). Both tools run on the same files.

| Corpus | Tool | Files | Nothing lost | Nothing lost or added | Recall | Precision | F1 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| music21 bundled corpus | Acorde | 654 | 584 | 411 | 0.995 | 0.991 | 0.993 |
| | music21 | 654 | 553 | 552 | 0.945 | 0.991 | 0.967 |
| LilyPond MusicXML tests | Acorde | 167 | 150 | 145 | 0.982 | 0.983 | 0.983 |
| | music21 | 167 | 123 | 111 | 0.957 | 0.969 | 0.963 |

The comparison script changed after the 2026-12-26 run (rounded tuplet onsets and hidden tuplets
are no longer counted as losses), so these figures are not comparable with older ones. Acorde
still adds elements to more files of the music21 corpus than music21 does.

Analysis against expert labels (music21 10.5.2), default build:

| Task | Acorde | music21 |
| --- | --- | --- |
| Harmony, 180 pieces: root / root+quality / local key / all | 71.3 / 64.0 / 82.2 / 53.0 % | 71.2 / 47.0 / 72.8 / 34.5 % |
| Local key, 10,480 positions | 76.4 % (`regions`) | 65.5 % (best window) |
| Cadence F1, 706 labels | 0.318 (`phrase`) | 0.054 |
| Cadence F1, 512 labels | 0.234 (`phrase`) | 0.038 |

OMR, 40 scores of the Muse OMR Benchmark chosen by
[`bench_omr.py`](../../scripts/bench_omr.py) (seed `acorde-omr-eval-v1`). The sample differs from
the one in [OMR validation](../omr-validation.md), so compare releases only within this table.

| Release | Note F1 | Pitch F1 | Median note F1 | Exact measure count | Mean s/page |
| --- | ---: | ---: | ---: | ---: | ---: |
| 3.7.0 | 0.541 | 0.606 | 0.795 | 12/40 | 1.45 |
| 3.8.0 | 0.541 | 0.606 | 0.795 | 12/40 | 0.76 |

## Print speed and memory (re-measured)

[`bench_release_print.py`](../../scripts/bench_release_print.py), Verovio 6.5.0, four OpenScore
lieder fixtures, A4, at most four measures per system, 2 warmups and 9 measured rounds, wasm-pack
0.15.0 with wasm-opt 116. Reports: [v3.5.0](print-release-v3.5.0-xeon.json),
[main](print-release-89a6add0-xeon.json).

| Score | Median ms: 3.5.0 / main / Verovio | Peak RSS MiB: 3.5.0 / main / Verovio | Pages: Acorde / Verovio |
| --- | ---: | ---: | ---: |
| Aloha Oe | 84 / 77 / 102–122 | 146 / 151 / 211–224 | 3 / 3 |
| Just for Today | 106 / 97 / 94–96 | 159 / 153 / 213–222 | 4 / 3 |
| Quilter Prelude | 32 / 30 / 37 | 145 / 136 / 217–218 | 1 / 1 |
| Webern | 68 / 64 / 57 | 145 / 131 / 222–224 | 2 / 2 |
| Total | 290 / 268 / 290–312 | | 10 / 9 |

Verovio ran once beside each build, so its range shows the run-to-run spread on this host.
Acorde initializes in 28–42 ms against 172–177 ms. On these four short scores Acorde is faster
on two and slower on two and uses less memory, and it needs one more page on one score. This
does not carry over to long scores: on the 24-input print holdout sources, Acorde 3.4.0 took a
median 2.42 times Verovio 6.4.1's time and more peak memory
([report](../archive/print-parity-v114-benchmark-3.4.0.json)); that set has not been re-measured
since. Against the first release record ([v2.0.1](print-release-v2.0.1-xeon.json), Verovio 6.4.1,
another host) peak memory fell from 385–461 MiB; times are not comparable across hosts.

## Engraving quality (recorded)

| Comparison | Result | Source |
| --- | --- | --- |
| Frozen v114 cohort, 24 inputs, Verovio 6.4.1 | Gates 1–3 passed on one run: 88 pages against 119, none over Verovio, no wrong or omitted mark in the implementing assistant's review. Gate 4 measurements recorded. The maintainer marked the goal met on 2026-12-17. Not independent human review | [Engraving parity](../engraving-parity.md) |

## MusicXML round trip (re-measured)

[`compare_musicxml_roundtrip.py`](../../scripts/compare_musicxml_roundtrip.py) counts the notated
elements that survive reading and writing a file. Acorde `main` (`acorde convert`) against
music21 10.5.3 (`converter.parse(...).write('musicxml')`).

| Corpus | Tool | Files with nothing lost | Nothing lost or added | Recall | Precision | F1 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| LilyPond MusicXML tests, 167 files | Acorde | 135 | 130 | 0.957 | 0.968 | 0.963 |
| | music21 | 123 | 111 | 0.951 | 0.962 | 0.956 |
| music21 bundled corpus, 300 files | Acorde | 258 | 181 | 0.987 | 0.984 | 0.985 |
| | music21 | 251 | 250 | 0.928 | 0.993 | 0.959 |

Acorde keeps more, but on the music21 corpus it adds elements to many more files than music21
does (music21 adds nothing to 250 of its 251 complete files). That is an open gap. The
LilyPond tests come from `input/regression/musicxml` of LilyPond `master` at
`82dc1f58c4f2bebc46ecf61564984ea4fa9f5f5d`. The corpus sample is every n-th
`.xml`/`.mxl`/`.musicxml` file, 300 of the files in the music21 10.5.3 wheel, sorted by path.
Both runs count a file music21 cannot convert as lost.

Earlier recorded interchange results (different file sets, not comparable with the table):
MuseScore-written MSCX, 300 PDMX files, files with nothing lost or added: Acorde 251, MuseScore 3
itself 263 ([PR #796](https://github.com/kent-tokyo/acorde/pull/796)).

## Playback against alphaTab 1.9.0 (recorded)

| Comparison | Acorde | alphaTab | Source |
| --- | --- | --- | --- |
| Written attacks, four source scores | 1,536/1,536 | 1,093/1,536 (all differences in one split-bar score) | [Playback evidence](../playback-evidence.md) |
| Written note ends, strict rule | 824/824 | 586/612 | same |
| Guitar techniques, one GP7 file | Attacks and pitches match alphaTab's MIDI except trill speed | | same |

No blind listening comparison has been completed, so audio quality is **not** established
([#388](https://github.com/kent-tokyo/acorde/issues/388)).

## Analysis against music21 (recorded)

Agreement with music21 on deterministic features is in the
[feature parity table](../music21-analysis-parity.md). The rows below are scored against
independent expert labels. Each holdout was scored once. Default builds do not include the
[learned models](../../crates/analysis/MODELS.md) (CC BY-NC-SA 4.0).

| Task and holdout | Acorde | music21 10.5.2 | Build |
| --- | --- | --- | --- |
| Harmony, 155 pieces (protocol v2): root / root+quality / local key | 74.3 / 66.7 / 78.6 % | 63 / 42 % root / root+quality | default |
| Harmony, 180 pieces: root / root+quality / all three | 80.9 / 75.1 / 64.1 % | 71.2 / 47.0 / 34.5 % | `learned-models` |
| Cadence F1, 706 labels | 0.318 (`phrase`) | 0.048 | default |
| Cadence F1, 512 labels | 0.393 (`learned`) | 0.038 | `learned-models` |
| Local key exact, 10,480 positions | 76.4 % (`regions`) | 65.5 % (floatingKey) | default |
| Global key, 12 scores | 10/11 | 10/11 | default; superiority gate **failed** |
| Voice-leading rules, 30,861 chorale quartets | agrees on 30,837 | reference | agreement, not accuracy |

Both harmony models on the same 180 DCML pieces (44,960 labels, re-measured on main on
2026-12-30, root / root+quality / local key / all three): default 71.3 / 64.0 / 82.2 / 53.1 %,
`learned-models` 80.9 / 75.1 / 84.7 / 64.1 %. These pieces had been scored before with the
learned model, so this compares the two models and is not a new holdout result.

The default harmony model later gained three analytic conventions: on another holdout
(145 pieces) roots rise from 70.6 to 72.4 % and root+quality from 59.3 to 63.7 %. music21 was
not run on that one ([report](../archive/analysis-free-harmony-holdout-v4.json)). Cadence
recall is still low, and no multi-style final suite has been frozen.

## Renderer, analysis latency and WASM size (re-measured, Acorde only)

| Case | layout µs | render µs | SVG bytes |
| --- | ---: | ---: | ---: |
| small, 8 measures | 1 | 112 | 19,510 |
| medium, 32 measures | 7 | 444 | 77,556 |
| large, 128 measures | 30 | 1,921 | 310,667 |

Median of 10 runs on `main`, within the [budgets](../performance.md). The synthetic analysis corpus
passes 2/2 cases with median 65 µs.

WASM size of `main`, built with the size-oriented settings from the
[README](../../README.md#size-oriented-wasm-builds) (wasm-opt 116, `--target web`, gzip level 9):

| Build | Raw bytes | gzip bytes |
| --- | ---: | ---: |
| `playback-only` | 1,187,478 | 417,555 |
| `viewer` | 7,167,416 | 2,306,169 |
| full (default) | 8,452,590 | 2,756,355 |
| full with `measured-print` | 12,530,534 | 4,725,374 |

The [viewer profile record](../wasm-viewer-profile.md) measured 4.49 MB (viewer) and 5.50 MB
(full) on 2026-10-30; the builds have grown with later features.

