# Performance checks

The renderer is synchronous and stateless. A reproducible smoke benchmark covers layout and
rendering together for fixed small, medium, and large in-memory scores. It performs one warm-up
and ten measured iterations per case, then reports the lower median together with the OS,
architecture, and an optional CPU label:

```bash
ACORDE_BENCH_CPU="Apple_M4" \
  cargo run --release --locked -p acorde-render-svg --example benchmark
```

The command prints one machine-readable header and one line per case. It fails if a median exceeds
its budget: small (8 measures) allows 25 ms layout, 50 ms render, and 600 KiB SVG; medium (32
measures) allows 50 ms, 100 ms, and 2 MiB; large (128 measures) allows 200 ms, 400 ms, and 8 MiB.
Use the same fixed inputs, CPU label, release profile, and repetition count when comparing
revisions; absolute timings are hardware dependent. The row renderer is the intended unit for
host-side viewport caching and incremental updates, while `ChangeHint` identifies whether layout
or playback invalidation is required.

The analysis corpus is deterministic but its latency is host-measured. Record repeated timings with
its pinned manifest, fingerprint, and an explicit CPU label:

```bash
cargo run --release --locked -p acorde-cli -- benchmark benchmarks/analysis.json \
  --fail-on-mismatch --expected-fingerprint fnv1a64-b3b4b222fa7349e8 \
  --timing-repetitions 10 --cpu-label "Apple M4"
```

This adds `timing.repetitions`, host OS/architecture, CPU label, and min/median/max microseconds to
the JSON report. Timing starts after the corpus has been parsed, so it measures analysis rather
than file I/O. The normal command remains a deterministic correctness gate and omits timing.

## Release print comparison with Verovio

[`scripts/bench_release_print.py`](../scripts/bench_release_print.py) builds the release WASM
package from a git tag and installs a pinned Verovio npm package. It runs
[`bench_print_parity.mjs`](../scripts/bench_print_parity.mjs) in one Node process per engine and
input, alternating the engine order by input, with 2 warmups and 9 measured rounds. Each round
parses the same plain MusicXML and renders every A4 page. Acorde's round also serializes the
canonical score JSON and outlines text with the supplied Tuffy font. The report records the tag,
commit, toolchain, CPU label and artifact hashes. Run it once per release on a fixed host:

```bash
python3 -B scripts/bench_release_print.py --tag vX.Y.Z --cpu-label "<CPU>" \
  --output docs/benchmarks/print-release-vX.Y.Z-<host>.json
```

Latest records, on a shared cloud VM (Intel Xeon @ 2.30GHz, 4 vCPU, Node 22.24.0, wasm-opt
116) against Verovio 6.5.0: [v3.5.0](benchmarks/print-release-v3.5.0-xeon.json) and
[`main` at `89a6add0`](benchmarks/print-release-89a6add0-xeon.json), summarized in the
[benchmark summary](benchmarks/README.md#print-speed-and-memory-re-measured). On the four
fixtures Acorde's median total is 290 ms (3.5.0) and 268 ms (`main`) against Verovio's
290–312 ms, and its peak memory is 131–159 MiB against 211–224 MiB.

The first record was [v2.0.1 against Verovio 6.4.1](benchmarks/print-release-v2.0.1-xeon.json)
on another host: Acorde was faster on two scores and slower on two, peaked at 385–461 MiB
against 210–219 MiB, and initialized in about 40 ms against 210 ms. Times are not comparable
across hosts.

## Measured print speed and memory (2026-12)

Measured print (`engrave_print_pages`) dominates the cost of every other stage: it renders
and checks every page again on each collision pass and may engrave a score up to four
times (relaxed and fewest systems, then two tighter line factors). A change of 2026-12
removed work that grew with the square of the score's length without changing any
output. It was checked on 48 scores from the print holdout sources (OpenScore Lieder,
DCMLab corpora and PDMX), with the Tuffy text font and 64 measures per system at most,
one process per score and stage on a shared 4-core Xeon @ 2.10GHz VM. Every measured-print
page set (27 scores that print without MuseScore preparation) and every screen SVG
(46 scores) was byte-identical to 3.3.0.

| Stage | 3.3.0 total | After | Extra peak memory, mean / max (3.3.0 → after) |
| --- | ---: | ---: | --- |
| Measured print, 27 scores | 151.2 s | 40.6 s (3.7×) | 17.3 / 108.5 MiB → 13.7 / 85.5 MiB |
| Screen SVG, 46 scores | 3.0 s | 1.6 s (1.9×) | 5.6 / 55.0 MiB → 6.0 / 56.0 MiB |

The longest score (a 76-page extracted part) went from 98.6 s to 16.3 s. Extra peak memory
is the process's peak resident size during the stage minus its size after parsing. The
remaining cost is spread over the repeated page rendering, the SVG parse of each page in
the collision review, and number formatting.

## Current evidence

On 2026-12-26 `main` at `89a6add0` passed the renderer budgets on a 4 vCPU Xeon VM: medians of
0.001/0.007/0.030 ms layout and 0.11/0.44/1.9 ms render for the small, medium and large cases.
The synthetic analysis corpus passed 2/2 cases with a median of 65 µs.

The old single-run renderer values are intentionally not used for revision comparisons. Regenerate
them with the commands above before making a speed claim, and retain the command output with the
commit ID. The analysis corpus currently contains two synthetic repository fixtures; a passing
precision/recall result proves that pinned corpus only, not general analysis accuracy. Revisit SIMD
or parallel rendering/analysis only after a larger corpus or host workflow shows a reproducible
bottleneck.
