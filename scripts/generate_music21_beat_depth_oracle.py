#!/usr/bin/env python3
"""Write a music21 10.5.2 oracle for metrical beat depth.

Usage: python3 -B scripts/generate_music21_beat_depth_oracle.py OUT.tsv

For time signatures n/d (n = 1..18, d = 1, 2, 4, 8, 16, 32) this does what
`analysis.metrical.labelBeatDepth` does per note: copy the time signature,
call `beatSequence.subdivideNestedHierarchy(depth=3)` and ask
`getBeatDepth(offset)`. Offsets: every multiple of 1/24 quarter and of 1/20
quarter inside the bar. Rows: time signature, offset as a fraction, depth
(`!` where music21 raises).
"""
import copy
import sys
from fractions import Fraction

import music21
from music21 import meter

assert music21.__version__ == '10.5.2', music21.__version__


def main():
    lines = [f'# music21 {music21.__version__} beat depth oracle; see '
             'scripts/generate_music21_beat_depth_oracle.py']
    for den in (1, 2, 4, 8, 16, 32):
        for num in range(1, 19):
            ts = meter.TimeSignature(f'{num}/{den}')
            bar = Fraction(4 * num, den)
            try:
                temp = copy.deepcopy(ts)
                temp.beatSequence.subdivideNestedHierarchy(depth=3)
            except Exception:
                lines.append(f'{num}/{den}\t0\t!')
                continue
            offsets = sorted({Fraction(k, 24) for k in range(int(bar * 24))}
                             | {Fraction(k, 20) for k in range(int(bar * 20))})
            for offset in offsets:
                try:
                    depth = str(temp.getBeatDepth(offset))
                except Exception:
                    depth = '!'
                lines.append(f'{num}/{den}\t{offset}\t{depth}')
    with open(sys.argv[1], 'w') as f:
        f.write('\n'.join(lines) + '\n')


if __name__ == '__main__':
    main()
