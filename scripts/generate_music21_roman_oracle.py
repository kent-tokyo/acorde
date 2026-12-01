#!/usr/bin/env python3
"""Write a music21 10.5.2 oracle for Roman numerals of arbitrary chords.

Usage: generate_music21_roman_oracle.py OUT.tsv
Rows `R`: every distinct chordified sonority of the first 60 Bach .mxl files
in the music21 corpus (sorted by path) in that file's analyzed key and with
no key, plus 3,000 seeded random chords in random keys (a quarter with no
key). Each row has romanNumeralFromChord with and without
preferSecondaryDominants: figure, romanNumeral, scaleDegree, key,
functionalityScore and romanToFunction (full and main function only).
Rows `Q`: opensIncorrectly and closesIncorrectly for adjacent-voice moves of
the first 20 of those files plus 2,000 seeded random quartets in random keys.
"""
import random
import sys

import music21
from music21 import chord, corpus, key, pitch, roman, voiceLeading
from music21.analysis import harmonicFunction

assert music21.__version__ == "10.5.2", music21.__version__


def describe(rn):
    function = harmonicFunction.romanToFunction(rn)
    main = harmonicFunction.romanToFunction(rn, onlyHauptHarmonicFunction=True)
    k = rn.key
    return [rn.figure, rn.romanNumeral, str(rn.scaleDegree),
            k.tonic.name + " " + k.mode, str(rn.functionalityScore),
            str(function) if function else "-", str(main) if main else "-"]


def roman_row(names, key_text):
    fields = ["R", " ".join(names), key_text]
    for secondary in (False, True):
        k = key.Key(*key_text.split(" ")) if key_text else None
        try:
            rn = roman.romanNumeralFromChord(chord.Chord(names), k, preferSecondaryDominants=secondary)
            fields += describe(rn)
        except Exception as error:  # music21 cannot parse some figures it writes
            fields += ["!" + type(error).__name__] + [""] * 6
    return "\t".join(fields)


def quartet_row(names, key_text):
    q = voiceLeading.VoiceLeadingQuartet(*[pitch.Pitch(n) for n in names])
    q.key = key.Key(*key_text.split(" "))
    out = []
    for test in (q.opensIncorrectly, q.closesIncorrectly):
        try:
            out.append("1" if test() else "0")
        except Exception as error:
            out.append("!" + type(error).__name__)
    return "\t".join(["Q", " ".join(names), key_text] + out)


def random_pitch(rng, wild=False):
    accidentals = ["--", "-", "", "", "", "#", "##"] if wild else ["-", "", "", "", "#"]
    return rng.choice("CDEFGAB") + rng.choice(accidentals) + str(rng.randint(2, 5))


def random_key(rng):
    return rng.choice("CDEFGAB") + rng.choice(["-", "", "", "#"]) + " " + rng.choice(["major", "minor"])


def main():
    rng = random.Random(20261201)
    rows, quartets, seen, seen_q = [], [], set(), set()
    paths = sorted(p for p in corpus.getComposer("bach") if p.suffix == ".mxl")[:60]
    for n, path in enumerate(paths):
        score = corpus.parse(path)
        k = score.analyze("key")
        key_text = k.tonic.name + " " + k.mode
        chords = list(score.chordify().recurse().getElementsByClass("Chord"))
        for c in chords:
            names = tuple(p.nameWithOctave for p in c.pitches)
            for kt in (key_text, ""):
                if names and (names, kt) not in seen:
                    seen.add((names, kt))
                    rows.append((names, kt))
        if n >= 20:
            continue
        for a, b in zip(chords, chords[1:]):
            if len(a.pitches) != 4 or len(b.pitches) != 4:
                continue
            upper_a, upper_b = a.sortAscending().pitches[::-1], b.sortAscending().pitches[::-1]
            for i in range(3):
                for j in range(i + 1, 4):
                    names = (upper_a[i].nameWithOctave, upper_b[i].nameWithOctave,
                             upper_a[j].nameWithOctave, upper_b[j].nameWithOctave)
                    if (names, key_text) not in seen_q:
                        seen_q.add((names, key_text))
                        quartets.append((names, key_text))
    for n in range(3000):
        names = tuple(random_pitch(rng, wild=True) for _ in range(rng.randint(1, 6)))
        rows.append((names, random_key(rng) if n % 4 else ""))
    for _ in range(2000):
        quartets.append((tuple(random_pitch(rng) for _ in range(4)), random_key(rng)))
    with open(sys.argv[1], "w", encoding="utf-8") as out:
        out.write("# music21 10.5.2 Roman numeral oracle; see scripts/generate_music21_roman_oracle.py\n")
        for names, key_text in rows:
            out.write(roman_row(names, key_text) + "\n")
        for names, key_text in quartets:
            out.write(quartet_row(names, key_text) + "\n")
    print(len(rows), len(quartets))


if __name__ == "__main__":
    main()
