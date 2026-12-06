#!/usr/bin/env python3
"""Write a music21 10.5.2 oracle for voiceLeading.ThreeNoteLinearSegment.

Usage: python3 -B scripts/generate_music21_linear_segment_oracle.py OUT.tsv

Rows: three spelled pitches, then music21's couldBePassingTone,
couldBeDiatonicPassingTone, couldBeChromaticPassingTone, couldBeNeighborTone,
couldBeDiatonicNeighborTone and couldBeChromaticNeighborTone as 1/0, or `!`
where music21 raises. Inputs: every distinct run of three consecutive notes
in each part of the first 60 Bach .mxl files in the music21 corpus (sorted
by path), plus seeded random runs of nearby pitches.
"""
import random
import sys

import music21
from music21 import corpus, voiceLeading

assert music21.__version__ == "10.5.2", music21.__version__

TESTS = ('couldBePassingTone', 'couldBeDiatonicPassingTone', 'couldBeChromaticPassingTone',
         'couldBeNeighborTone', 'couldBeDiatonicNeighborTone', 'couldBeChromaticNeighborTone')


def row(names):
    segment = voiceLeading.ThreeNoteLinearSegment(*names)
    values = []
    for test in TESTS:
        try:
            values.append('1' if getattr(segment, test)() else '0')
        except Exception:
            values.append('!')
    return '\t'.join([' '.join(names)] + values)


def main():
    rng = random.Random(20261206)
    triples = []
    seen = set()

    def add(names):
        key = tuple(names)
        if key not in seen:
            seen.add(key)
            triples.append(names)

    paths = sorted(p for p in corpus.getComposer('bach') if p.suffix == '.mxl')[:60]
    for path in paths:
        score = corpus.parse(path)
        for part in score.parts:
            notes = [n for n in part.flatten().notes if n.isNote]
            names = [n.pitch.nameWithOctave for n in notes]
            for i in range(len(names) - 2):
                add(names[i:i + 3])
    letters = 'CDEFGAB'
    accidentals = ['', '', '', '#', '-', '##', '--', '###', '----']
    for _ in range(6000):
        start = rng.randrange(7 * 3, 7 * 6)
        names = []
        for _ in range(3):
            step = start + rng.choice([-3, -2, -1, -1, 0, 0, 1, 1, 2, 3])
            names.append(letters[step % 7] + rng.choice(accidentals) + str(step // 7))
        if rng.random() < 0.3:
            names[2] = names[0]
        add(names)
    lines = [f'# music21 {music21.__version__} ThreeNoteLinearSegment oracle; see '
             'scripts/generate_music21_linear_segment_oracle.py']
    lines += [row(names) for names in triples]
    with open(sys.argv[1], 'w') as f:
        f.write('\n'.join(lines) + '\n')


if __name__ == '__main__':
    main()
