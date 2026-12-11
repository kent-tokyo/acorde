# Guitar techniques against alphaTab 1.9.0 (2026-12-11)

One AlphaTex score ([`alphatab_guitar_techniques.atex`](../../tests/fixtures/alphatab_guitar_techniques.atex))
with a bend, vibrato, shift slide, palm mute, dead note, hammer-on, natural harmonics at frets 7
and 12, let ring, a trill with a named auxiliary fret, and a ghost note. alphaTab 1.9.0 wrote it
as GP7 with `Gp7Exporter` ([`alphatab_guitar_techniques.gp`](../../tests/fixtures/alphatab_guitar_techniques.gp),
SHA-256 `97bbd61b…ddd4`) and as MIDI with `MidiFileGenerator`
([`alphatab_tex_to_gp_and_midi.mjs`](../../scripts/alphatab_tex_to_gp_and_midi.mjs)). Acorde read
the GP7 file and wrote `acorde performance-midi`. [`compare_performance_midi.py`](../../scripts/compare_performance_midi.py)
lists both. Tempo 90, so a quarter note is 0.667 s.

| Note | alphaTab 1.9.0 | Acorde |
|---|---|---|
| Full bend | 0 → +200 cents, own channel | 0 → +198 cents (sampled every 10 ms) |
| Vibrato | ±25 cents | ±30 cents |
| Shift slide D4 → E4 | 0 → +183 cents at the end | 0 → +189 cents in the last 0.12 s |
| Palm mute | 0.083 s, same velocity | 0.181 s, 12 lower |
| Dead note | 0.031 s, same velocity | 0.040 s, 30 lower |
| Harmonic, fret 7 on G | D5 | D5 |
| Harmonic, fret 12 on B | B4 | B4 |
| Let ring, then the same string | Rings until the next attack on the string | Same |
| Trill E4 with fret 7 | E4–F♯4 in written 16ths (0.167 s) | E4–F♯4 at 15 notes per second |
| Ghost note | 16 lower | 16 lower |

Every attack time and pitch matches, except the trill: alphaTab plays its notated speed, while
Acorde alternates at about 14–15 notes per second, a fixed performance rate. Before this
comparison Acorde ignored the trill's named auxiliary (it used the key's next step, F4) and did not
import `HarmonicType` harmonics; both are fixed in the same change. Base velocities differ because
alphaTab's default dynamic is *f* (95) and Acorde's is *mf* (64).

This is one hand-written input exercising each technique once, not a corpus result or a
comparison of synthesized sound.
