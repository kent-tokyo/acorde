#!/usr/bin/env python3
"""Write music21's pitch-class set answers for every non-empty set.

Output: one tab-separated row per 12-bit mask (1..4095) with music21's
normalOrder, primeForm, forteClass, intervalVector, Z-relation flag and
inversional-symmetry flag. Used by crates/analysis/tests/set_theory_music21.rs.

Usage: python3 -B scripts/generate_music21_set_class_oracle.py OUT.tsv
"""
import sys

import music21
from music21 import chord


def main(out_path):
    rows = []
    for mask in range(1, 4096):
        pcs = [pc for pc in range(12) if mask >> pc & 1]
        c = chord.Chord(pcs)
        z = 1 if c.hasZRelation else 0
        rows.append("\t".join([
            str(mask),
            ",".join(map(str, c.normalOrder)),
            ",".join(map(str, c.primeForm)),
            c.forteClass,
            "".join(map(str, c.intervalVector)),
            str(z),
        ]))
    with open(out_path, "w") as fh:
        fh.write(f"# music21 {music21.__version__}: mask\tnormalOrder\tprimeForm\tforteClass\tintervalVector\thasZRelation\n")
        fh.write("\n".join(rows) + "\n")


if __name__ == "__main__":
    main(sys.argv[1])
