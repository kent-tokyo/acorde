#!/usr/bin/env python3
"""Oracle for Acorde's melodic search (`search.rs`): music21 10.5.2's
`search.base` on generated melodies (fixed seed, no corpus data).

Rows (tab-separated):
  enc     MELODY  then the code points of translateStreamToString,
          ...NoRhythm, ...OnlyRhythm, translateDiatonicStreamToString and
          translateIntervalsAndSpeed (space-separated, `-` when empty)
  search  MELODY  PATTERN  then the matches of rhythmicSearch,
          noteNameSearch and noteNameRhythmicSearch (`-` when none)
  rank    QUERY   CANDIDATES (`|`-separated)  then, per method (notes,
          no_rhythm, only_rhythm, weighted), `index:repr(ratio)` in
          music21's order

A melody is space-separated events: `C#4:1.5:s` (note, quarter length,
tie start/continue/stop or nothing), `C4.E-4.G4:1:` (chord), `r:0.5:`
(rest). A pattern element is `C#:1.5`, `C#:*` (WildcardDuration), `*`
(Wildcard), `rest:1`.

Usage: generate_music21_search_oracle.py OUT_TSV
"""
import random, sys
from fractions import Fraction
from music21 import chord, note, search, stream

LENGTHS = ["0.25", "0.5", "1", "1.5", "2", "3", "4", "1/3", "2/3", "0.125", "0.75", "6"]
NAMES = ["C", "C#", "D-", "D", "E-", "E", "F", "F#", "G", "A-", "A", "B-", "B", "B#", "F-"]


def ql(text):
    return float(Fraction(text))


def random_event(rng):
    length = rng.choice(LENGTHS)
    roll = rng.random()
    if roll < 0.12:
        return f"r:{length}:"
    tie = rng.choice(["", "", "", "", "s", "c", "e"])
    if roll < 0.2:
        pitches = ".".join(rng.choice(NAMES) + str(rng.choice([3, 4, 5])) for _ in range(3))
        return f"{pitches}:{length}:{tie}"
    return f"{rng.choice(NAMES)}{rng.choice([3, 4, 5])}:{length}:{tie}"


def build(tokens):
    s = stream.Stream()
    for token in tokens.split():
        pitches, length, tie = token.split(":")
        if pitches == "r":
            n = note.Rest(quarterLength=ql(length))
        elif "." in pitches:
            n = chord.Chord(pitches.split("."), quarterLength=ql(length))
        else:
            n = note.Note(pitches, quarterLength=ql(length))
        if tie:
            n.tie = __import__("music21").tie.Tie({"s": "start", "c": "continue", "e": "stop"}[tie])
        s.append(n)
    return s


def build_pattern(tokens):
    out = []
    for token in tokens.split():
        if token == "*":
            out.append(search.Wildcard())
            continue
        name, length = token.split(":")
        n = note.Rest() if name == "rest" else note.Note(name)
        if length == "*":
            n.duration = search.WildcardDuration()
        else:
            n.quarterLength = ql(length)
        out.append(n)
    return out


def points(text):
    return " ".join(str(ord(c)) for c in text) or "-"


def melody(rng, low, high):
    return " ".join(random_event(rng) for _ in range(rng.randint(low, high)))


def main():
    rng = random.Random(20261216)
    out = open(sys.argv[1], "w", encoding="utf-8")
    out.write("# music21 10.5.2 search.base oracle; see scripts/generate_music21_search_oracle.py\n")
    for _ in range(600):
        tokens = melody(rng, 0, 30)
        notes = build(tokens).notesAndRests
        out.write("\t".join(["enc", tokens, points(search.translateStreamToString(notes)),
                             points(search.translateStreamToStringNoRhythm(notes)),
                             points(search.translateStreamToStringOnlyRhythm(notes)),
                             points(search.translateDiatonicStreamToString(notes)),
                             points(search.translateIntervalsAndSpeed(build(tokens)))]) + "\n")
    for _ in range(600):
        # A small vocabulary so that patterns match.
        events = [rng.choice(["C4:1:", "D4:0.5:", "E4:0.5:", "r:1:", "C5:1:", "D4:1:",
                              "C4.E4:1:"]) for _ in range(rng.randint(1, 40))]
        tokens = " ".join(events)
        pattern = []
        for _ in range(rng.randint(1, 4)):
            choice = rng.random()
            if choice < 0.15:
                pattern.append("*")
            else:
                name = rng.choice(["C", "D", "E", "rest"])
                pattern.append(f"{name}:{rng.choice(['1', '0.5', '*'])}")
        pattern = " ".join(pattern)
        notes = list(build(tokens).notesAndRests)
        results = []
        for fn in (search.rhythmicSearch, search.noteNameSearch, search.noteNameRhythmicSearch):
            found = fn(stream.Stream(notes).notesAndRests, build_pattern(pattern))
            results.append(" ".join(map(str, found)) or "-")
        out.write("\t".join(["search", tokens, pattern, *results]) + "\n")
    for row in range(300):
        long = row % 5 == 0
        low, high = (150, 260) if long else (0, 25)
        query = melody(rng, low, high)
        candidates = [melody(rng, low, high) for _ in range(rng.randint(1, 5))]
        if rng.random() < 0.3:
            candidates.append(candidates[0])
        fields = ["rank", query, "|".join(candidates)]
        methods = (search.approximateNoteSearch, search.approximateNoteSearchNoRhythm,
                   search.approximateNoteSearchOnlyRhythm, search.approximateNoteSearchWeighted)
        for method in methods:
            streams = [build(c) for c in candidates]
            for index, s in enumerate(streams):
                s.oracleIndex = index
            ranked = method(build(query), streams)
            fields.append(" ".join(f"{s.oracleIndex}:{s.matchProbability!r}" for s in ranked))
        out.write("\t".join(fields) + "\n")


if __name__ == "__main__":
    main()
