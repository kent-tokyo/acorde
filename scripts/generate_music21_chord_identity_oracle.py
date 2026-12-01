#!/usr/bin/env python3
"""Write a music21 10.5.2 oracle for spelled-chord identification.

Usage: generate_music21_chord_identity_oracle.py OUT.tsv
Chords: every distinct chordified sonority of the first 60 Bach .mxl files in
the music21 corpus (sorted by path) (pitch order as music21 returns it) plus 3,000 seeded random
spelled chords. Intervals: 2,000 seeded random spelled pairs.
"""
import random
import sys

import music21
from music21 import chord, corpus, interval, pitch

assert music21.__version__ == "10.5.2", music21.__version__

FLAGS = [
    lambda c: c.isTriad(), lambda c: c.isSeventh(), lambda c: c.isNinth(),
    lambda c: c.isMajorTriad(), lambda c: c.isMinorTriad(), lambda c: c.isDiminishedTriad(),
    lambda c: c.isAugmentedTriad(), lambda c: c.isDominantSeventh(),
    lambda c: c.isDiminishedSeventh(), lambda c: c.isHalfDiminishedSeventh(),
    lambda c: c.isItalianAugmentedSixth(), lambda c: c.isItalianAugmentedSixth(permitAnyInversion=True),
    lambda c: c.isFrenchAugmentedSixth(), lambda c: c.isFrenchAugmentedSixth(permitAnyInversion=True),
    lambda c: c.isGermanAugmentedSixth(), lambda c: c.isGermanAugmentedSixth(permitAnyInversion=True),
    lambda c: c.isSwissAugmentedSixth(), lambda c: c.isSwissAugmentedSixth(permitAnyInversion=True),
]


def safe(f, c):
    try:
        v = f(c)
    except Exception:  # music21 raises ChordException and others on odd input
        return "!"
    return "" if v is None else v


def row(names):
    c = chord.Chord(names)
    name = lambda p: "" if p in ("", "!") else p.nameWithOctave
    inv = safe(lambda c: c.inversion(), c)
    flags = "".join("1" if safe(f, c) is True else "0" for f in FLAGS)
    return "\t".join([
        " ".join(names), c.commonName, c.pitchedCommonName,
        name(safe(lambda c: c.root(), c)), name(safe(lambda c: c.bass(), c)),
        str(inv), safe(lambda c: c.inversionText(), c), safe(lambda c: c.quality, c),
        name(safe(lambda c: c.third, c)), name(safe(lambda c: c.fifth, c)),
        name(safe(lambda c: c.seventh, c)), flags,
    ])


def random_pitch(rng):
    return rng.choice("CDEFGAB") + rng.choice(["--", "-", "", "", "", "#", "##"]) + str(rng.randint(2, 6))


def main():
    rng = random.Random(20261201)
    chords, seen = [], set()
    paths = sorted(p for p in corpus.getComposer("bach") if p.suffix == ".mxl")[:60]
    for path in paths:
        score = corpus.parse(path)
        for c in score.chordify().recurse().getElementsByClass("Chord"):
            names = tuple(p.nameWithOctave for p in c.pitches)
            if names and names not in seen:
                seen.add(names)
                chords.append(list(names))
    for _ in range(3000):
        names = [random_pitch(rng) for _ in range(rng.randint(1, 7))]
        chords.append(names)
    with open(sys.argv[1], "w", encoding="utf-8") as out:
        out.write("# music21 10.5.2 chord identity oracle; see scripts/generate_music21_chord_identity_oracle.py\n")
        for names in chords:
            out.write("C\t" + row(names) + "\n")
        for _ in range(2000):
            a, b = random_pitch(rng), random_pitch(rng)
            try:
                i = interval.Interval(pitch.Pitch(a), pitch.Pitch(b))
            except interval.IntervalException:  # beyond quadruply augmented/diminished
                continue
            out.write("\t".join(["I", a, b, i.niceName, i.semiSimpleNiceName, i.directedSimpleName]) + "\n")
    print(len(chords))


if __name__ == "__main__":
    main()
