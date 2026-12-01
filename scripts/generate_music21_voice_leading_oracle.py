#!/usr/bin/env python3
"""Write a music21 10.5.2 oracle for voice-leading quartet tests.

Usage: generate_music21_voice_leading_oracle.py OUT.tsv
Quartets: every distinct pair of adjacent-voice moves in the chordified first
20 Bach .mxl files of the music21 corpus (sorted by path), checked in that
file's analyzed key, plus 4,000 seeded random spelled quartets, half of them
with a random key.
"""
import random
import sys

import music21
from music21 import corpus, key, pitch, voiceLeading

assert music21.__version__ == "10.5.2", music21.__version__

TESTS = [
    "noMotion", "obliqueMotion", "similarMotion", "contraryMotion",
    "outwardContraryMotion", "inwardContraryMotion", "antiParallelMotion",
    "parallelFifth", "parallelOctave", "parallelUnison", "parallelUnisonOrOctave",
    "hiddenFifth", "hiddenOctave", "voiceOverlap", "voiceCrossing",
    "isProperResolution", "leapNotSetWithStep",
]


def row(names, key_text):
    q = voiceLeading.VoiceLeadingQuartet(*[pitch.Pitch(n) for n in names])
    if key_text:
        tonic, mode = key_text.split(" ")
        q.key = key.Key(tonic, mode)
    flags = "".join("1" if getattr(q, t)() else "0" for t in TESTS)
    flags += "1" if q.parallelMotion() else "0"
    flags += "1" if q.parallelMotion(allowOctaveDisplacement=True) else "0"
    motion = lambda m: m.name if m else "-"
    return "\t".join([" ".join(names), key_text, flags,
                      motion(q.motionType()), motion(q.motionType(allowAntiParallel=True))])


def random_pitch(rng):
    return rng.choice("CDEFGAB") + rng.choice(["-", "", "", "", "#"]) + str(rng.randint(2, 5))


def random_key(rng):
    tonic = rng.choice("CDEFGAB") + rng.choice(["-", "", "", "#"])
    return tonic + " " + rng.choice(["major", "minor"])


def main():
    rng = random.Random(20261201)
    rows, seen = [], set()
    paths = sorted(p for p in corpus.getComposer("bach") if p.suffix == ".mxl")[:20]
    for path in paths:
        score = corpus.parse(path)
        k = score.analyze("key")
        key_text = k.tonic.name + " " + k.mode
        chords = list(score.chordify().recurse().getElementsByClass("Chord"))
        for a, b in zip(chords, chords[1:]):
            if len(a.pitches) != 4 or len(b.pitches) != 4:
                continue
            upper_a, upper_b = a.sortAscending().pitches[::-1], b.sortAscending().pitches[::-1]
            for i in range(3):
                for j in range(i + 1, 4):
                    names = (upper_a[i].nameWithOctave, upper_b[i].nameWithOctave,
                             upper_a[j].nameWithOctave, upper_b[j].nameWithOctave)
                    if (names, key_text) not in seen:
                        seen.add((names, key_text))
                        rows.append((names, key_text))
    for n in range(4000):
        names = tuple(random_pitch(rng) for _ in range(4))
        rows.append((names, random_key(rng) if n % 2 else ""))
    with open(sys.argv[1], "w", encoding="utf-8") as out:
        out.write("# music21 10.5.2 voice-leading oracle; see scripts/generate_music21_voice_leading_oracle.py\n")
        for names, key_text in rows:
            out.write(row(names, key_text) + "\n")
    print(len(rows))


if __name__ == "__main__":
    main()
