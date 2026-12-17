#!/usr/bin/env python3
"""Oracle for Acorde's chord-symbol realization (`chord_symbol_pitches`):
music21 10.5.2's `harmony.ChordSymbol(figure)`.

Figures cover every root spelling up to double sharps and flats, every
abbreviation in `harmony.CHORD_TYPES`, slash basses (chord tones and not),
figured alterations (`7b9`, `13#11`) and `add`/`omit`/`subtract`/`alter`
modifications, drawn with a fixed seed. Each row: the figure, then
`!ExceptionName`, or the pitches with octaves (in music21's order), root,
bass and chord kind.

Usage: generate_music21_chord_symbol_realization_oracle.py OUT_TSV [RANDOM_ROWS]
"""
import random, sys
from music21 import harmony

ROOTS = ["C", "G", "D", "A", "E", "B", "F#", "C#", "G#", "D#", "A#", "E#", "B#",
         "F", "B-", "E-", "A-", "D-", "G-", "C-", "F-", "Bb", "Eb", "Ab", "Db",
         "C##", "F##", "B--", "E--", "c", "f#", "b-"]
BASSES = ["C", "D", "E", "F", "G", "A", "B", "F#", "B-", "E-", "A-", "C#", "G#",
          "D-", "Bb", "Eb", "D#", "A#"]
NUMERIC = ["b9", "#9", "#11", "b13", "b5", "#5", "b9#11", "#9b13", "9", "11",
           "13", "6", "b6", "#4", "b9b13", "b10"]
MODS = ["add9", "addb9", "add#9", "add11", "add#11", "add13", "addb13", "add2",
        "add4", "add6", "add7", "addb7", "add#7", "omit3", "omit5", "omit1",
        "omit7", "omit9", "subtract3", "subtract5", "subtract7", "alter#5",
        "alterb5", "alterb9", "alter#11", "alterb3", "alter#3", "add 9",
        "omit 5", "alter b5"]


def abbreviations():
    for kind in harmony.CHORD_TYPES:
        yield from harmony.getAbbreviationListGivenChordType(kind)


def figures(random_rows):
    abbrs = list(dict.fromkeys(abbreviations()))
    seen = []
    for root in ROOTS:
        for abbr in abbrs:
            seen.append(root + abbr)
    for abbr in abbrs:
        for bass in BASSES:
            seen.append("C" + abbr + "/" + bass)
            seen.append("E-" + abbr + "/" + bass)
    for abbr in ["", "7", "m7", "maj7", "9", "13", "m"]:
        for suffix in NUMERIC:
            seen.append("C" + abbr + suffix)
        for mod in MODS:
            seen.append("G" + abbr + mod)
            seen.append("F#" + abbr + mod)
    rng = random.Random(int(__import__("os").environ.get("SEED","20261216")))
    for _ in range(random_rows):
        figure = rng.choice(ROOTS) + rng.choice(abbrs)
        if rng.random() < 0.3:
            figure += rng.choice(NUMERIC)
        for _ in range(rng.choice([0, 0, 1, 1, 2])):
            figure += rng.choice(MODS)
        if rng.random() < 0.3:
            figure += "/" + rng.choice(BASSES)
        seen.append(figure)
    seen += ["Cpower/G", "C,7", "Bbm7b5", "C dom7 add 9", "Csus2/D", "x", "H7",
             "C7add", "Cm7omit", "C7alter", "Cfoo", ""]
    return list(dict.fromkeys(seen))


def main():
    rows = int(sys.argv[2]) if len(sys.argv) > 2 else 6000
    with open(sys.argv[1], "w", encoding="utf-8") as out:
        out.write("# music21 10.5.2 ChordSymbol(figure) oracle; see "
                  "scripts/generate_music21_chord_symbol_realization_oracle.py\n")
        for figure in figures(rows):
            try:
                cs = harmony.ChordSymbol(figure)
                fields = [" ".join(p.nameWithOctave for p in cs.pitches),
                          cs.root().nameWithOctave if cs.root() else "",
                          cs.bass().nameWithOctave if cs.bass() else "",
                          cs.chordKind or ""]
            except Exception as error:  # music21 raises on some figures
                fields = ["!" + type(error).__name__]
            out.write("\t".join([figure, *fields]) + "\n")


if __name__ == "__main__":
    main()
