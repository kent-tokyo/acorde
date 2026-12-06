#!/usr/bin/env python3
"""Write music21's chord-symbol figure for every chord of the chord-identity oracle.

Usage: python3 -B scripts/generate_music21_chord_symbol_oracle.py OUT.tsv

Reads crates/analysis/tests/fixtures/music21_chord_identity.tsv (column 2:
pitches) and writes, per chord, music21 10.5.2
`harmony.chordSymbolFigureFromChord(chord, includeChordType=True)`: the
figure and the chord kind. music21 lists the names after `add` and `omit`
in set order, which changes between runs, so those names are written sorted
(Acorde sorts them the same way). `ERROR` marks a chord music21 raises on.
"""
import sys
from pathlib import Path

import music21
from music21 import chord, harmony

FIXTURE = Path(__file__).resolve().parent.parent / 'crates/analysis/tests/fixtures/music21_chord_identity.tsv'


def sort_names(figure):
    """Sorts the names music21 writes after `add` and after `omit`.

    music21 writes `add` and each added name with a comma, then `omit` and
    each omitted name with a comma, and drops the last character.
    """
    if 'add' not in figure:
        return figure
    head, _, tail = figure.partition('add')
    added, _, omitted = (tail + ',').partition('omit')
    out = head + 'add' + ''.join(n + ',' for n in sorted(x for x in added.split(',') if x))
    if omitted:
        out += 'omit' + ''.join(n + ',' for n in sorted(x for x in omitted.split(',') if x))
    return out[:-1]


def main():
    out = [f'# music21 {music21.__version__} chordSymbolFigureFromChord oracle; see {Path(__file__).name}']
    seen = set()
    for line in FIXTURE.read_text().splitlines():
        if line.startswith('#'):
            continue
        pitches = line.split('\t')[1]
        if pitches in seen:
            continue
        seen.add(pitches)
        try:
            figure, kind = harmony.chordSymbolFigureFromChord(chord.Chord(pitches.split()), True)
            out.append(f'{pitches}\t{sort_names(figure)}\t{kind}')
        except Exception as error:  # music21 raises on some chords
            out.append(f'{pitches}\tERROR\t{type(error).__name__}')
    Path(sys.argv[1]).write_text('\n'.join(out) + '\n')


if __name__ == '__main__':
    main()
