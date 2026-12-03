#!/usr/bin/env python3
"""Write a music21 10.5.2 oracle for realizing Roman numeral figures.

Usage: generate_music21_roman_figure_oracle.py OUT.tsv

Rows: figure, key, then music21 `RomanNumeral(figure, key)`'s pitches
(nameWithOctave, space separated), root, scaleDegree, romanNumeral and the
secondary key ("-" when none), or "!" when music21 raises. Figures are every
figure in crates/analysis/tests/fixtures/music21_roman.tsv (what
`romanNumeralFromChord` writes for 60 Bach chorales and random chords), a
list of textbook figures, and seeded random figures; each is read in three
seeded keys.
"""
import random
import sys
from pathlib import Path

import music21
from music21 import key, roman

assert music21.__version__ == "10.5.2", music21.__version__

ROOT = Path(__file__).resolve().parents[1]
TEXTBOOK = [
    "I", "i", "V7", "V65", "V43", "V42", "V2", "viio7", "viio65", "viiø7", "vii/o7", "iiø65",
    "ii7", "IV6", "iv64", "Cad64", "N6", "N", "N53", "bII6", "It6", "It", "Ger65", "Ger7",
    "Ger6/5", "Fr43", "Fr4/3", "Sw43", "It+6", "V+", "III+", "Vd7", "Vd65", "Vd43", "Vd2",
    "V7/V", "V65/V", "viio7/V", "viio42/ii", "V7/IV", "V/V/V", "V7/bVI", "IV/IV", "Ger65/V",
    "It6/V", "Fr43/V", "bVI", "bVII", "#iv", "#ivo7", "bIII", "#vi", "#viio", "vi", "VI",
    "vii", "VII", "vio", "viio", "I[add6]", "I[add9]", "V7[no5]", "V7[no3]", "V[no3][no5]",
    "V7[b5]", "V[#5]", "V7b9", "V9", "V11", "V13", "ii9", "I64", "I6", "V65[b5]", "iv7",
    "IV7", "I7", "i7", "III7", "VI7", "V#5", "V7#5", "ii6b5", "I0", "vii07", "iiº7", "V4",
    "V3", "Vb5", "V7b5", "V65b3", "I[addb6]", "I[add#4]", "V7/o", "Fr6", "Sw", "Ger",
]


def describe(figure, key_text):
    try:
        rn = roman.RomanNumeral(figure, key.Key(key_text))
        pitches = " ".join(p.nameWithOctave for p in rn.pitches)
        secondary = rn.secondaryRomanNumeralKey
        secondary = "-" if secondary is None else secondary.tonic.name + " " + secondary.mode
        return [pitches, rn.root().nameWithOctave, str(rn.scaleDegree), rn.romanNumeral, secondary]
    except Exception as error:  # music21 cannot read the figure
        return ["!" + type(error).__name__, "", "", "", ""]


def random_figure(rng):
    front = rng.choice(["", "", "", "b", "#", "bb"])
    numeral = rng.choice(["I", "II", "III", "IV", "V", "VI", "VII", "i", "ii", "iii", "iv", "v", "vi", "vii",
                          "It", "Ger", "Fr", "Sw", "N"])
    quality = rng.choice(["", "", "", "o", "ø", "+", "d"])
    inversion = rng.choice(["", "6", "64", "7", "65", "43", "42", "2", "9", "b9", "#5", "b5", "7b9", "653"])
    extra = rng.choice(["", "", "", "[add6]", "[no5]", "[b5]", "[#3]", "[addb9]"])
    figure = front + numeral + quality + inversion + extra
    if rng.random() < 0.2:
        figure += "/" + rng.choice(["V", "IV", "ii", "vi", "bVI", "iii", "V/V"])
    return figure


def random_key(rng):
    tonic = rng.choice("CDEFGAB") + rng.choice(["-", "", "", "#"])
    return tonic.upper() if rng.random() < 0.5 else tonic.lower()


def main(out_path):
    rng = random.Random(20261203)
    figures = []
    for line in (ROOT / "crates/analysis/tests/fixtures/music21_roman.tsv").read_text().splitlines():
        fields = line.split("\t")
        if fields[0] == "R":
            for figure in (fields[3], fields[10]):
                if figure and not figure.startswith("!"):
                    figures.append(figure)
    figures = sorted(set(figures)) + TEXTBOOK + [random_figure(rng) for _ in range(3000)]
    rows = []
    seen = set()
    for figure in figures:
        for _ in range(3):
            key_text = random_key(rng)
            if (figure, key_text) in seen:
                continue
            seen.add((figure, key_text))
            rows.append("\t".join([figure, key_text] + describe(figure, key_text)))
    with open(out_path, "w", encoding="utf-8") as out:
        out.write("# music21 10.5.2 Roman numeral figure oracle; see scripts/generate_music21_roman_figure_oracle.py\n")
        out.write("\n".join(rows) + "\n")
    print(len(rows))


if __name__ == "__main__":
    main(sys.argv[1])
