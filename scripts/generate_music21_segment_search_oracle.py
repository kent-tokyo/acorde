#!/usr/bin/env python3
"""Write a music21 10.5.2 oracle for search.serial.

Usage: python3 -B scripts/generate_music21_segment_search_oracle.py OUT.tsv

Lines (`L` rows): the soprano and bass of the first 12 Bach .mxl files in the
music21 corpus (sorted by path; first 40 notes, tied continuations left
out), the first 30 chords of their chordify, and 30 seeded random lines of
notes and chords. For each line, every `reps` setting and both
`includeChords` values:
  `S` rows: ContiguousSegmentSearcher.byLength(n) for n = 2..5, as lists of
      note/chord indices;
  `M` rows: each matcher's find() for four rows (two taken from the line,
      two random), as indices, activeSegment and matchedSegment.
"""
import random
import sys

import music21
from music21 import chord, corpus, note, stream
from music21.search import serial

assert music21.__version__ == '10.5.2', music21.__version__

REPS = ('skipConsecutive', 'rowsOnly', 'includeAll', 'ignoreAll')
MATCHERS = (
    ('exact', serial.SegmentMatcher),
    ('transposed', serial.TransposedSegmentMatcher),
    ('transformed', serial.TransformedSegmentMatcher),
    ('multiset', serial.MultisetSegmentMatcher),
    ('transposedMultiset', serial.TransposedMultisetMatcher),
    ('transposedInvertedMultiset', serial.TransposedInvertedMultisetMatcher),
)


def build(line):
    s = stream.Stream()
    for names in line:
        if len(names) == 1:
            s.append(note.Note(names[0]))
        else:
            s.append(chord.Chord(names))
    return s


def index_of(segment, objects):
    return ','.join(str(next(i for i, o in enumerate(objects) if o is x)) for x in segment.segment)


def active(value):
    if isinstance(value, str):  # interval string of TransposedSegmentMatcher
        return ','.join(str({'T': 10, 'E': 11}.get(c, c)) for c in value)
    if hasattr(value, 'pitchClasses'):
        value = value.pitchClasses()
    return ','.join(str(v) for v in value)


def main():
    rng = random.Random(20261206)
    lines = []
    paths = sorted(p for p in corpus.getComposer('bach') if p.suffix == '.mxl')[:12]
    for path in paths:
        score = corpus.parse(path)
        for part in (score.parts[0], score.parts[-1]):
            notes = [n for n in part.recurse().notes
                     if n.isNote and (n.tie is None or n.tie.type == 'start')]
            lines.append([[n.pitch.nameWithOctave] for n in notes[:40]])
        chords = [c for c in score.chordify().recurse().getElementsByClass(chord.Chord)]
        lines.append([[p.nameWithOctave for p in c.pitches] for c in chords[:30]])
    letters = 'CDEFGAB'
    for _ in range(30):
        line = []
        for _ in range(rng.randrange(8, 25)):
            size = rng.choice([1, 1, 1, 1, 2, 3])
            names = []
            for _ in range(size):
                names.append(rng.choice(letters) + rng.choice(['', '', '#', '-']) + str(rng.randrange(3, 6)))
            line.append(names)
            if rng.random() < 0.15:
                line.append(list(names))
        lines.append(line)

    out = [f'# music21 {music21.__version__} search.serial oracle; see '
           'scripts/generate_music21_segment_search_oracle.py']
    for number, line in enumerate(lines):
        out.append('L\t' + str(number) + '\t' + ' | '.join(' '.join(n) for n in line))
        s = build(line)
        objects = list(s.notes)
        pcs = [p.pitchClass for names in line for p in chord.Chord(names).pitches]
        rows = []
        for length in (3, 4):
            if len(pcs) > length:
                start = rng.randrange(0, len(pcs) - length)
                rows.append(pcs[start:start + length])
        rows.append([rng.randrange(12) for _ in range(3)])
        rows.append([rng.randrange(12) for _ in range(4)])
        for reps in REPS:
            for include in (True, False):
                searcher = serial.ContiguousSegmentSearcher(s, reps, include)
                for length in range(2, 6):
                    found = searcher.byLength(length)
                    out.append('\t'.join(['S', str(number), reps, str(int(include)), str(length),
                                          ';'.join(index_of(f, objects) for f in found)]))
                for name, matcher_class in MATCHERS:
                    matcher = matcher_class(s, reps, include)
                    try:
                        found = matcher.find(rows)
                        result = ';'.join(
                            f'{index_of(f, objects)}:{active(f.activeSegment)}:{active(f.matchedSegment)}'
                            for f in found)
                    except Exception as error:
                        result = '!' + type(error).__name__
                    out.append('\t'.join(['M', str(number), reps, str(int(include)), name,
                                          ' '.join(','.join(map(str, r)) for r in rows), result]))
    with open(sys.argv[1], 'w') as f:
        f.write('\n'.join(out) + '\n')


if __name__ == '__main__':
    main()
