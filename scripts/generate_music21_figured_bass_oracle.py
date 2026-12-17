#!/usr/bin/env python3
"""Write the music21 figured-bass realization oracle.

Each row is a generated figured-bass line (key, mode, bass notes with
figures, number of parts, highest pitch and rule settings) realized with
music21's ``figuredBass.realizer.FiguredBassLine.realize``. The row keeps
the pitch names of every segment, the number of solutions and, when there
are at most ``MAX_LISTED`` solutions, the first and last progression and an
FNV-1a (64-bit) digest of every progression in music21's order. Lines music21 refuses
keep the exception class instead.

Usage: python3 scripts/generate_music21_figured_bass_oracle.py OUT.tsv
Environment: SEED (default 1), COUNT (default 1200), JOBS (default 4).
Requires music21 10.5.2.
"""

import multiprocessing
import os
import random
import sys
import warnings

from music21 import environment, key, note, pitch
from music21.figuredBass import realizer, rules

MAX_LISTED = 20000

# music21 warns on stderr whenever a special resolution falls back to the
# ordinary one; the fallback itself is what the oracle records.
environment.Environment.warn = lambda self, *args, **kwargs: None

TONICS = ['C', 'G', 'D', 'A', 'E', 'B', 'F#', 'C#', 'F', 'B-', 'E-', 'A-',
          'D-', 'G-', 'C-', 'G#', 'D#', 'A#']
MODES = ['major', 'major', 'major', 'minor', 'minor', 'minor', 'dorian', 'phrygian']
FIGURES = ['', '', '', '6', '6', '6,4', '7', '7', '6,5', '4,3', '4,2', '2',
           '#', 'b', 'n', '#6', '6,#4', '7,#', '+6', '9', '8', '5,4', '4',
           '#6,4,3', 'b7', '6,4,2', '7,5,#3', '9,7', '6,b5', '#4,2', '#6,5',
           '7,#5', 'b6', '6,4,3', '5', '3', '#3', 'b3', '7,b5', '4,#2', '##',
           '--', '-', 'natural', '\\6', '6/', '+4,2', '♯', '♭', '♮', '6,♯',
           '9,#7', '11', '13', '6_', '_', '#_', '7,5', '6,3', '5,3', '6,5,3',
           '64', 'x', '#b', 'bbbb', '#6,#4,#3', 'b9', '10']


def special_line(rng):
    """A short line built around a dominant seventh, diminished seventh or
    augmented sixth so that music21's special resolutions are exercised."""
    tonic = rng.choice(['C', 'G', 'D', 'F', 'B-', 'E-', 'A', 'E'])
    mode = rng.choice(['major', 'minor'])
    k = key.Key(tonic, mode)
    deg = lambda d: k.pitchFromDegree(d)
    shapes = [
        [(1, ''), (5, '7'), (1, '')],
        [(1, ''), (7, '6,5'), (1, '')],
        [(1, ''), (2, '4,3'), (3, '6')],
        [(1, ''), (2, '4,3'), (1, '')],
        [(1, ''), (4, '4,2'), (3, '6')],
        [(5, '7'), (6, '')],
        [(5, '7'), (4, '')],
        [(5, '7'), (1, '')],
        [(7, '7'), (1, '')],
        [(7, '#7' if mode == 'minor' else 'b7'), (1, '')],
        [(2, '#4,3'), (1, '')],
        [(4, '#4,2'), (3, '6')],
        [(6, '#6'), (5, '')],
        [(6, '#6,5'), (5, '6,4'), (5, '7')],
        [(6, '#6,4,3'), (5, '')],
        [(6, '#6,4,3'), (5, '6,4')],
        [(6, '#6,5'), (5, '')],
        [(6, '#6,#4,3'), (5, '6,4')],
        [(1, ''), (6, '#6'), (5, '#'), (1, '')],
    ]
    shape = rng.choice(shapes)
    notes = []
    for degree, fig in shape:
        p = deg(degree)
        if mode == 'minor' and degree == 7 and fig in ('6,5', '7'):
            p = p.transpose('A1')
        if mode == 'major' and degree == 6 and fig.startswith('#6'):
            p = p.transpose('-A1')
        octave = rng.choice([2, 3]) if p.step in 'CDEF' else rng.choice([2, 2, 3])
        notes.append((p.name + str(octave), fig))
    return tonic, mode, notes


def random_line(rng):
    tonic = rng.choice(TONICS)
    mode = rng.choice(MODES)
    k = key.Key(tonic, mode)
    length = rng.choice([1, 1, 2, 2, 3, 3, 3, 4, 4, 5])
    notes = []
    for _ in range(length):
        p = k.pitchFromDegree(rng.randint(1, 7))
        if rng.random() < 0.12:
            p = p.transpose(rng.choice(['A1', '-A1']))
        octave = rng.choice([2, 3, 3])
        notes.append((p.name + str(octave), rng.choice(FIGURES)))
    return tonic, mode, notes


def random_rules(rng, parts):
    settings = {}
    if rng.random() < 0.35:
        for name in ['ic', 'vc', 'p5', 'p8', 'h5', 'h8', 'vo', 'r7', 'rd7', 'ra6', 'rit']:
            if rng.random() < 0.2:
                settings[name] = 0
        if rng.random() < 0.2:
            settings['sep'] = rng.choice(['none', '7', '15', '19'])
        limits = [m for m in ['1:4', '1:2,2:5', '3:7', '2:12']
                  if max(int(x.split(':')[0]) for x in m.split(',')) <= parts]
        if limits and rng.random() < 0.15:
            settings['ml'] = rng.choice(limits)
        if rng.random() < 0.15:
            settings['dr'] = 1
        if rng.random() < 0.15:
            settings['as'] = 1
        if rng.random() < 0.05:
            settings['ups'] = 1
    return settings


def rules_text(settings):
    if not settings:
        return 'default'
    return ';'.join(f'{k}={v}' for k, v in sorted(settings.items()))


def make_rules(settings):
    r = rules.Rules()
    flags = {
        'ic': 'forbidIncompletePossibilities', 'vc': 'forbidVoiceCrossing',
        'p5': 'forbidParallelFifths', 'p8': 'forbidParallelOctaves',
        'h5': 'forbidHiddenFifths', 'h8': 'forbidHiddenOctaves',
        'vo': 'forbidVoiceOverlap', 'r7': 'resolveDominantSeventhProperly',
        'rd7': 'resolveDiminishedSeventhProperly',
        'ra6': 'resolveAugmentedSixthProperly',
        'rit': 'restrictDoublingsInItalianA6Resolution',
        'dr': 'doubledRootInDim7', 'as': 'applySinglePossibRulesToResolution',
        'ups': '_upperPartsRemainSame',
    }
    for k, v in settings.items():
        if k in flags:
            setattr(r, flags[k], bool(v))
        elif k == 'sep':
            r.upperPartsMaxSemitoneSeparation = None if v == 'none' else int(v)
        elif k == 'ml':
            r.partMovementLimits = [tuple(int(x) for x in pair.split(':'))
                                    for pair in v.split(',')]
    return r


def fnv1a64(text):
    value = 0xcbf29ce484222325
    for byte in text.encode():
        value = ((value ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    return f'{value:016x}'


def possib_text(possib):
    return '.'.join(p.nameWithOctave for p in possib)


def progression_text(progression):
    return ' '.join(possib_text(p) for p in progression)


def realize(case):
    index, seed = case
    rng = random.Random(seed)
    if rng.random() < 0.3:
        tonic, mode, notes = special_line(rng)
    else:
        tonic, mode, notes = random_line(rng)
    parts = rng.choice([4, 4, 4, 4, 4, 3, 3, 2])
    max_pitch = rng.choice(['B5', 'B5', 'B5', 'G5', 'E5', 'C6', 'A4'])
    if parts == 4 and len(notes) > 3 and rng.random() < 0.5:
        notes = notes[:3]
    settings = random_rules(rng, parts)
    line = ' '.join(f'{b}|{f}' for b, f in notes)
    row = [str(index), tonic, mode, str(parts), max_pitch, rules_text(settings), line]
    try:
        with warnings.catch_warnings():
            warnings.simplefilter('ignore')
            fb = realizer.FiguredBassLine(key.Key(tonic, mode))
            for bass, fig in notes:
                fb.addElement(note.Note(bass), fig)
            r = fb.realize(make_rules(settings), parts, pitch.Pitch(max_pitch))
            names = ';'.join(','.join(s.pitchNamesInChord) for s in r._segmentList)
            count = r.getNumSolutions()
            row += ['ok', names, str(count)]
            if count <= MAX_LISTED:
                progressions = r.getAllPossibilityProgressions()
                assert len(progressions) == count
                digest = fnv1a64('\n'.join(progression_text(p) for p in progressions))
                first = progression_text(progressions[0]) if progressions else '-'
                last = progression_text(progressions[-1]) if progressions else '-'
                row += [first, last, digest]
            else:
                row += ['-', '-', '-']
    except Exception as e:  # noqa: BLE001 - the class is the oracle
        row += ['error', type(e).__name__, '-', '-', '-', '-']
    return '\t'.join(row)


def main():
    out = sys.argv[1]
    seed = int(os.environ.get('SEED', '1'))
    count = int(os.environ.get('COUNT', '1200'))
    jobs = int(os.environ.get('JOBS', '4'))
    master = random.Random(seed)
    cases = [(i, master.getrandbits(48)) for i in range(count)]
    with multiprocessing.Pool(jobs) as pool:
        rows = pool.map(realize, cases, chunksize=4)
    with open(out, 'w', encoding='utf-8') as f:
        f.write('# music21 10.5.2 figuredBass realizations; generated by '
                'scripts/generate_music21_figured_bass_oracle.py\n')
        f.write('#id\ttonic\tmode\tparts\tmax\trules\tline\tstatus\t'
                'names_or_error\tsolutions\tfirst\tlast\tfnv1a64\n')
        for row in rows:
            f.write(row + '\n')


if __name__ == '__main__':
    main()
