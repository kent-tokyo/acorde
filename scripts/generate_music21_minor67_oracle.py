#!/usr/bin/env python3
"""Write a music21 10.5.2 oracle for the minor sixth and seventh degrees of
Roman numerals under each `roman.Minor67Default`.

Usage: generate_music21_minor67_oracle.py OUT.tsv

Rows: figure, key, sixthMinor, seventhMinor, then music21
`RomanNumeral(figure, key, sixthMinor=…, seventhMinor=…)`'s pitches
(nameWithOctave, space separated), or "!" when music21 raises. Figures are
textbook and seeded random numerals on the sixth and seventh degrees (with
and without `#`/`b`, every quality, inversions, secondary numerals), each in
two seeded minor keys and one major key under every pair of settings.
"""
import random
import sys

import music21
from music21 import key, roman

assert music21.__version__ == "10.5.2", music21.__version__

MODES = {
    "quality": roman.Minor67Default.QUALITY,
    "cautionary": roman.Minor67Default.CAUTIONARY,
    "flat": roman.Minor67Default.FLAT,
    "sharp": roman.Minor67Default.SHARP,
}
TEXTBOOK = [
    "vi", "VI", "#vi", "bVI", "#VI", "bvi", "vio", "#vio", "viø7", "#viø7", "vi7", "#vi7",
    "VI7", "bVI7", "vii", "VII", "#vii", "bVII", "#VII", "bvii", "viio", "viio7", "#viio7",
    "viiø7", "bviio7", "vii/o65", "VII7", "bVII7", "VI+", "#VI+", "viio6", "#viio64",
    "V/vi", "V/VI", "V7/bVI", "V/#vi", "viio7/vii", "V/VII", "V/bVII", "vi/V", "VI/IV",
    "bbVI", "##vi", "##viio7", "vi6", "VI64", "vii42", "VII65",
]


def describe(figure, key_text, sixth, seventh):
    try:
        rn = roman.RomanNumeral(figure, key.Key(key_text), sixthMinor=MODES[sixth],
                                seventhMinor=MODES[seventh])
        return " ".join(p.nameWithOctave for p in rn.pitches)
    except Exception as error:  # music21 cannot read the figure
        return "!" + type(error).__name__


def random_figure(rng):
    front = rng.choice(["", "", "b", "#", "bb", "##"])
    numeral = rng.choice(["vi", "VI", "vii", "VII"])
    quality = rng.choice(["", "", "o", "ø", "+"])
    inversion = rng.choice(["", "6", "64", "7", "65", "43", "42"])
    figure = front + numeral + quality + inversion
    if rng.random() < 0.25:
        figure += "/" + rng.choice(["V", "iv", "vi", "VI", "bVII", "#vi", "vii"])
    elif rng.random() < 0.15:
        figure = rng.choice(["V", "V7", "viio7", "ii"]) + "/" + front + numeral
    return figure


def random_tonic(rng):
    return rng.choice("CDEFGAB") + rng.choice(["-", "", "", "#"])


def main(out_path):
    rng = random.Random(20261206)
    figures = TEXTBOOK + [random_figure(rng) for _ in range(400)]
    rows = []
    seen = set()
    for figure in figures:
        keys = [random_tonic(rng).lower(), random_tonic(rng).lower(), random_tonic(rng).upper()]
        for key_text in keys:
            for sixth in MODES:
                for seventh in MODES:
                    item = (figure, key_text, sixth, seventh)
                    if item in seen:
                        continue
                    seen.add(item)
                    rows.append("\t".join([figure, key_text, sixth, seventh,
                                           describe(figure, key_text, sixth, seventh)]))
    with open(out_path, "w", encoding="utf-8") as out:
        out.write("# music21 10.5.2 minor sixth/seventh oracle; see scripts/generate_music21_minor67_oracle.py\n")
        out.write("\n".join(rows) + "\n")
    print(len(rows))


if __name__ == "__main__":
    main(sys.argv[1])
