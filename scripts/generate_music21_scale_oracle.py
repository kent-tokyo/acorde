#!/usr/bin/env python3
"""Write a music21 10.5.2 oracle for concrete scales.

Usage: generate_music21_scale_oracle.py OUT.tsv

Each row is one query on a freshly built scale (music21's interval networks
cache realizations per scale object, and `nextPitch` mutates a cached
pitch, so scales are never reused; the module-wide pitchFromDegree cache
is cleared before each query):

    kind  tonic  op  arg1  arg2  arg3  result

ops and their results:
    pitches     min|-  max|-  asc|desc|bi|-   getPitches(min, max, direction): nameWithOctave list
    degree      N      asc|desc|bi  1|0       pitchFromDegree(N, direction, equateTermini): pitch or -
    degree_of   pitch  asc|desc|bi  name|pitchClass|step
                                              getScaleDegreeFromPitch: N, - (None) or ? when
                                              music21's random tie-break between nodes decides it
    next        pitch  steps                  nextPitch(pitch, direction=steps): pitch or -
    ranked      pitches  N                    deriveRanked(pitches, N): weight:name list
    derive_all  pitches                       deriveAll(pitches): tonic names
A result of "!Name" means music21 raised that exception.
"""
import random
import sys

import music21
from music21 import pitch, scale
from music21.scale.intervalNetwork import Direction

assert music21.__version__ == "10.5.2", music21.__version__

KINDS = {
    "major": scale.MajorScale,
    "minor": scale.MinorScale,
    "dorian": scale.DorianScale,
    "phrygian": scale.PhrygianScale,
    "lydian": scale.LydianScale,
    "mixolydian": scale.MixolydianScale,
    "locrian": scale.LocrianScale,
    "hypodorian": scale.HypodorianScale,
    "hypophrygian": scale.HypophrygianScale,
    "hypolydian": scale.HypolydianScale,
    "hypomixolydian": scale.HypomixolydianScale,
    "hypoaeolian": scale.HypoaeolianScale,
    "hypolocrian": scale.HypolocrianScale,
    "harmonic_minor": scale.HarmonicMinorScale,
    "melodic_minor": scale.MelodicMinorScale,
    "octatonic": lambda t: scale.OctatonicScale(t),
    "octatonic_half_whole": lambda t: scale.OctatonicScale(t, mode=1),
    "whole_tone": scale.WholeToneScale,
    "chromatic": scale.ChromaticScale,
}
DIRECTIONS = {"asc": Direction.ASCENDING, "desc": Direction.DESCENDING, "bi": Direction.BI, "-": None}


def names(pitches):
    return " ".join(p.nameWithOctave for p in pitches)


def random_pitch(rng, octaves=(2, 6), accidentals=("", "", "", "#", "-")):
    return rng.choice("CDEFGAB") + rng.choice(accidentals) + str(rng.randint(*octaves))


def run(kind, tonic, op, args):
    # music21 caches pitchFromDegree results under the scale class and type
    # only, so the two octatonic modes would read each other's answers.
    scale._pitchDegreeCache.clear()
    sc = KINDS[kind](tonic)
    if op == "pitches":
        low, high, direction = args
        return names(sc.getPitches(None if low == "-" else low, None if high == "-" else high,
                                   direction=DIRECTIONS[direction]))
    if op == "degree":
        degree, direction, equate = args
        p = sc.pitchFromDegree(int(degree), direction=DIRECTIONS[direction], equateTermini=equate == "1")
        return "-" if p is None else p.nameWithOctave
    if op == "degree_of":
        target, direction, attribute = args
        found = sc.getScaleDegreeFromPitch(target, direction=DIRECTIONS[direction], comparisonAttribute=attribute)
        return "-" if found is None else str(found)
    if op == "next":
        origin, steps = args
        p = sc.nextPitch(origin, direction=int(steps))
        return "-" if p is None else p.nameWithOctave
    if op == "ranked":
        pitches, count = args
        return " ".join(f"{w}:{s.tonic.name}" for w, s in sc.deriveRanked(pitches.split(","), int(count)))
    if op == "derive_all":
        return " ".join(s.tonic.name for s in sc.deriveAll(args[0].split(",")))
    raise ValueError(op)


def answer(kind, tonic, op, args):
    outcomes = set()
    for seed in range(4 if op == "degree_of" else 1):
        random.seed(seed)
        try:
            outcomes.add(run(kind, tonic, op, args))
        except Exception as error:  # music21 cannot answer
            outcomes.add("!" + type(error).__name__)
    return outcomes.pop() if len(outcomes) == 1 else "?"


def queries(rng):
    yield "pitches", ["-", "-", "-"]
    yield "pitches", ["-", "-", "desc"]
    yield "pitches", ["-", "-", "bi"]
    for _ in range(3):
        low, high = random_pitch(rng), random_pitch(rng)
        yield "pitches", [low, high, rng.choice(["-", "-", "asc", "desc", "bi"])]
    yield "pitches", ["-", random_pitch(rng), "asc"]
    yield "pitches", [random_pitch(rng), "-", "desc"]
    for _ in range(6):
        yield "degree", [str(rng.randint(-3, 16)), rng.choice(["asc", "asc", "desc", "bi"]),
                         rng.choice(["1", "1", "0"])]
    for _ in range(8):
        yield "degree_of", [random_pitch(rng, (3, 5)), rng.choice(["asc", "asc", "desc", "bi"]),
                            rng.choice(["name", "name", "pitchClass", "step"])]
    for _ in range(6):
        steps = rng.choice([1, 1, -1, -1, 2, -2, 3, -3, 7, -8])
        yield "next", [random_pitch(rng, (2, 6), ("", "", "#", "-", "##")), str(steps)]
    for _ in range(2):
        chosen = [random_pitch(rng, (3, 5)) for _ in range(rng.randint(1, 7))]
        yield "ranked", [",".join(chosen), str(rng.choice([1, 4, 15]))]
    for _ in range(2):
        chosen = [random_pitch(rng, (3, 5)) for _ in range(rng.randint(1, 7))]
        yield "derive_all", [",".join(chosen)]


def main(out_path):
    rng = random.Random(20261203)
    rows = []
    for kind in KINDS:
        tonics = [step + acc + "4" for step in "CDEFGAB" for acc in ("", "#", "-")]
        tonics += [random_pitch(rng, (1, 6), ("", "#", "-", "##", "--")) for _ in range(12)]
        for tonic in tonics:
            for op, args in queries(rng):
                rows.append("\t".join([kind, tonic, op] + args + [""] * (3 - len(args))
                                      + [answer(kind, tonic, op, args)]))
    with open(out_path, "w", encoding="utf-8") as out:
        out.write("# music21 10.5.2 scale oracle; see scripts/generate_music21_scale_oracle.py\n")
        out.write("\n".join(rows) + "\n")
    print(len(rows))


if __name__ == "__main__":
    main(sys.argv[1])
