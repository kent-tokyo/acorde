#!/usr/bin/env python3
"""Write a music21 10.5.2 oracle for melodic measures and respelling.

Usage: generate_music21_melodic_oracle.py OUT.tsv
Every part of the first 60 Bach .mxl files in the music21 corpus (sorted by
path), plus seeded random sequences:
  D  quarter lengths of notesAndRests -> analysis.patel.nPVI
  P  pitch-space values of the notes  -> patel.melodicIntervalVariability,
                                         metrical.thomassenMelodicAccent
  S  spelled pitches -> analysis.discrete.Ambitus.getPitchSpan, and
                        analysis.enharmonics.EnharmonicSimplifier.bestPitches
                        with EnharmonicScoreRules and ChordEnharmonicScoreRules
"""
import random
import sys

import music21
from music21 import corpus, note, pitch, stream
from music21.analysis import discrete, enharmonics, metrical, patel

assert music21.__version__ == "10.5.2", music21.__version__


def fmt(x):
    return repr(float(x))


def durations_row(qls):
    s = stream.Stream()
    for ql in qls:
        s.append(note.Rest(quarterLength=-ql) if ql < 0 else note.Note(quarterLength=ql))
    try:
        value = fmt(patel.nPVI(s))
    except ZeroDivisionError:
        value = "-"
    return "\t".join(["D", ",".join(fmt(abs(q)) for q in qls), value])


def pitches_row(ps_list):
    s = stream.Stream([note.Note(ps) for ps in ps_list])
    try:
        miv = fmt(patel.melodicIntervalVariability(s))
    except (ValueError, ZeroDivisionError):
        miv = "-"
    notes = list(s.notes)
    metrical.thomassenMelodicAccent(notes)
    accents = ",".join(fmt(n.editorial.melodicAccent) for n in notes)
    return "\t".join(["P", ",".join(fmt(p) for p in ps_list), miv, accents])


def spelled_row(names):
    s = stream.Stream([note.Note(n) for n in names])
    low, high = discrete.Ambitus().getPitchSpan(s)
    out = ["S", " ".join(names), low.nameWithOctave, high.nameWithOctave]
    for rules in (enharmonics.EnharmonicScoreRules, enharmonics.ChordEnharmonicScoreRules):
        try:
            best = enharmonics.EnharmonicSimplifier([pitch.Pitch(n) for n in names], rules).bestPitches()
            out.append(" ".join(p.nameWithOctave for p in best))
        except KeyError:  # base-40 has no triple accidentals
            out.append("!")
    return "\t".join(out)


def main():
    rng = random.Random(20261201)
    rows = []
    paths = sorted(p for p in corpus.getComposer("bach") if p.suffix == ".mxl")[:60]
    for path in paths:
        score = corpus.parse(path)
        for part in score.parts:
            flat = part.flatten()
            qls = [float(n.quarterLength) * (-1 if n.isRest else 1) for n in flat.notesAndRests]
            if len(qls) >= 2:
                rows.append(durations_row(qls))
            notes = [n for n in flat.notes if n.isNote]
            if notes:
                rows.append(pitches_row([n.pitch.ps for n in notes]))
            names = [n.pitch.nameWithOctave for n in notes]
            for i in range(0, len(names), 8):
                rows.append(spelled_row(names[i:i + 8]))
    accidentals = ["--", "-", "", "", "", "#", "##"]
    for _ in range(1500):
        n = rng.randint(2, 12)
        qls = [rng.choice([0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 1 / 3]) * rng.choice([1, 1, 1, -1]) for _ in range(n)]
        rows.append(durations_row(qls))
        ps = [float(rng.randint(55, 67)) for _ in range(rng.randint(1, 12))]
        rows.append(pitches_row(ps))
        names = [rng.choice("CDEFGAB") + rng.choice(accidentals) + str(rng.randint(3, 5)) for _ in range(rng.randint(1, 7))]
        rows.append(spelled_row(names))
    with open(sys.argv[1], "w", encoding="utf-8") as out:
        out.write("# music21 10.5.2 melodic oracle; see scripts/generate_music21_melodic_oracle.py\n")
        for row in rows:
            out.write(row + "\n")
    print(len(rows))


if __name__ == "__main__":
    main()
