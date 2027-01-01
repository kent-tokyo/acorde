# Convert ABC notation to MIDI in Rust

acorde reads an ABC tune and writes a Standard MIDI File. It is plain Rust, with no `abc2midi` to
install and no C library to link. The same conversion works from JavaScript, Python and the
command line, which are further down this page.

## Rust

ABC support is a feature you turn on:

```toml
[dependencies]
acorde = { version = "3.7", features = ["abc"] }
```

```rust
use acorde::io::{parse_abc_with_report, serialize_performance_midi};

const TUNE: &str = "X:1
T:Example
M:4/4
L:1/8
Q:1/4=112
K:D
|: d2 {e}fd A2 !trill!d2 | (3efg fe d4 :|
";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let report = parse_abc_with_report(TUNE)?;
    for diagnostic in &report.diagnostics {
        eprintln!("{diagnostic:?}");
    }
    std::fs::write("tune.mid", serialize_performance_midi(&report.score)?)?;
    Ok(())
}
```

If you don't need the diagnostics, `acorde::io::parse_abc` returns the score directly. acorde
3.7.0 and earlier have a false alarm here, fixed in 3.8.0: they report a line that starts with
`|:` as an unknown header, although they read the repeat correctly.

There are two MIDI writers, and for listening you want the first:

- `serialize_performance_midi` writes what a player would do. Grace notes and trills become
  real notes.
- `serialize_midi` stays closer to the page. It leaves grace notes out and writes a trill as one
  plain note, which is easier to import into a notation program.

Both play repeats out in full.

To drive your own synthesizer instead of writing a file, `acorde::core::to_playback_events` gives
you the notes as a list of timed events.

### Files with several tunes

`parse_abc` reads one tune at a time. Given a tunebook, it keeps only the last tune, so split the
file at each `X:` line first:

```rust
fn split_tunes(book: &str) -> Vec<String> {
    let mut tunes: Vec<String> = Vec::new();
    for line in book.lines() {
        if line.starts_with("X:") {
            tunes.push(String::new());
        }
        if let Some(tune) = tunes.last_mut() {
            tune.push_str(line);
            tune.push('\n');
        }
    }
    tunes
}
```

acorde 3.8.0 and later have this built in as `acorde::io::split_abc_tunes`, which also skips text
between tunes and applies `M:`, `L:` and `C:` lines from the top of the file to every tune. They
also warn you in the diagnostics when a file holds more than one tune. In JavaScript,
`book.split(/^(?=X:)/m)` is enough for most files.

## JavaScript

```sh
npm install acorde-wasm
```

```js
import { readFileSync, writeFileSync } from "node:fs";
import { parse_abc, serialize_performance_midi } from "acorde-wasm/node";

const score = parse_abc(readFileSync("tune.abc", "utf8"));
writeFileSync("tune.mid", serialize_performance_midi(score, "{}"));
```

In the browser, import from `acorde-wasm` and call `await init()` first, as in
[the ABC to SVG guide](abc-to-svg-javascript.md).

## Command line and Python

Get `acorde` from [GitHub Releases](https://github.com/kent-tokyo/acorde/releases), or run
`pip install acorde-py`. Both use the plain writer, so grace notes are left out and trills are
not played.

```sh
acorde convert tune.abc tune.mid
```

```python
import acorde

with open("tune.mid", "wb") as f:
    f.write(acorde.load("tune.abc").to_midi())
```

If you want sound rather than MIDI, the command line can also make a WAV file. You supply the
SoundFont:

```sh
acorde audio-render tune.abc soundfont.sf2 tune.wav --realize-ornaments
```

## What gets played, and what doesn't

We checked these lists by converting small tunes with acorde 3.7.0 and reading the notes back.

These come out as written: repeats, `[1` and `[2` endings, ties, tuplets, broken rhythm (`>` and
`<`), chords, key signatures and modes, accidentals, pickup bars, multi-bar rests (`Z2`), `&`
overlays, tempo from `Q:` (including `3/8=80`), key, meter and tempo changes, dynamics from `!p!` to
`!f!`, crescendos, `!staccato!` and `!fermata!`. Voices written with `V:` on a line of its own each
get a track.

Endings played on several passes (`[1,3`) work too, as long as the last ending before the final
pass closes with `:|`.

These need a change to the ABC first:

| In your file | What happens now | Write this instead |
|---|---|---|
| `.C`, `TC` | Played as plain notes | `!staccato!C`, `!trill!C` |

In 3.7.0 and earlier, three more things go wrong. They are fixed in 3.8.0:

| In your file | What 3.7.0 does | Write this instead |
|---|---|---|
| `\|1 ... :\|2 ...` | The first ending is played on both passes, then the second | `\|[1 ... :\|[2 ...` |
| `[V:1] C D E F` | Notes are lost or put in the wrong voice | `V:1` on its own line, then the music |
| A tie held over while another voice is written | The note is struck again | Write each voice through to the end before starting the next |

And these are not played at all:

- `D.C.`, `D.S.`, `!fine!` and the part order in `P:AAB`. The music runs straight through.
- Chord symbols such as `"G7"`. They are kept in the score, but there is no automatic
  accompaniment.
- The Irish roll `~`, and any swing feel. Reels and hornpipes come out even.
- `%%MIDI` lines, so every voice uses the piano (program 0) unless you set the instrument on the
  score yourself.
- `transpose=` and the octave in clefs like `treble-8`. Notes sound at the pitch written.
- Quarter tones such as `^/C`.

`D.C.`, `D.S.`, `!fine!` and `P:` show up in the diagnostics. The others pass silently, so
listen to a few of your own tunes before you convert a large collection.

If you only work with ABC in JavaScript, [abcjs](https://abcjs.net) covers more of the language
and has its own player. acorde makes more sense when you are in Rust, or when the same program
also has to read MusicXML, MuseScore or Guitar Pro files. See
[how acorde compares](../comparison.md).
