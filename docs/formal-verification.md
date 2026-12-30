# Formal verification

A few small parts of acorde have machine-checked specifications. TLA+ covers the order of
operations; Lean 4 covers integer arithmetic and the playing order of bars. Nothing here ships: `formal/` is not part of
any crate or package.

```sh
TLA2TOOLS_JAR=/path/to/tla2tools.jar formal/check.sh
```

This needs Java, [TLA+ tools 1.7.4](https://github.com/tlaplus/tlaplus/releases/tag/v1.7.4)
and the Lean version in `formal/lean/lean-toolchain`. The `formal.yml` workflow runs the same
script when the specifications or the modeled code change.

## What is checked

| Specification | Code | Properties |
|---|---|---|
| `formal/tla/Player.tla` | `npm/player.js` | Nothing starts again after pause, stop or dispose; a disposed player is silent; one timer while playing and none otherwise |
| `formal/tla/Sessions.tla` | `cli/src/mcp.rs` sessions | A proposal is applied only by its own id to its own session; ids are never reused; the open limit holds |
| `formal/tla/EditSession.tla` | `cli/src/mcp.rs`, `core` `CommandStack` | The applied score is the previewed one; history stays within its limit; undo and redo lead back through the same scores |
| `formal/lean/Acorde/Split.lean` | `duration_for_ticks`, `emit_span`, `emit_rest`, `split_beats` | The written values add up to the span, come from the value table and never get longer |
| `formal/lean/Acorde/Ticks.lean` | `Duration::to_ticks` | When a dotted length is exact |
| `formal/lean/Acorde/Fraction.lean` | `BeatFraction::new`, `add` | The result is the exact value, in lowest terms, within `u32` |
| `formal/lean/Acorde/Pitch.lean` | `Pitch::from_midi`, `respell`, `next_enharmonic` | Respelling never changes the sounding semitone |
| `formal/lean/Acorde/Length.lean` | `io` `Fraction::new`, `add`, `minus`, `less_than` | Exact and in lowest terms while the reduced terms fit `u64` |
| `formal/lean/Acorde/Gap.lean` | `append_gap_rests` | It ends, and the hidden rests add up to the gap exactly |
| `formal/lean/Acorde/Repeat.lean` | `measure_sequence` | The jumps end without the length limit; every entry is a bar of the score |

`Duration::to_ticks` counts 480 ticks to the quarter note and rounds down when the dots do
not divide the value: a 128th note with any dot, a 64th with two or more, a 32nd with three or
more, and so on. A dotted 128th is 22 ticks instead of 22.5.

## What this does not show

- A TLA+ model is written by hand from the code, so it can drift. It is also bounded: the
  model checker explores a few calls, values and timers, not all of them.
- Lean proves properties of a Lean model, not of the Rust source. The link is
  `crates/{core,io}/tests/data/formal_vectors.txt`: the model prints its answers there, and a
  Rust test compares the implementation with each of them. That is testing, not proof.
- The rounding of note lengths too large for `u64` is compared on samples, not proved. The
  length limit of `measure_sequence` is not modelled.
- Layout, engraving, import and export are not covered. Their floating-point geometry and
  large input space are left to tests and fuzzing.

## Tests tied to the specifications

- `scripts/tests/test_player.mjs` replays the player counterexamples against a fake
  `AudioContext`, and tries every sequence of three calls with a fourth from `onposition`.
- `crates/core/tests/command_stack_model.rs` compares `CommandStack` with a model over every
  sequence of seven edits, undos and redos.
- `crates/core/src/model/formal_tests.rs` (feature `unstable-arrangement`), and the tests in
  `crates/io/src/fraction.rs` and `gap.rs`, check the Lean vectors.

The `...BeforeFix` and `...NoGuards` configurations model the code without its fix or guards.
The check expects TLC to find a counterexample for them, which shows the properties can fail.
