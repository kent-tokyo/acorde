#!/usr/bin/env python3
"""Freeze harmony protocol v4 (2026-12-26) for harmonic conventions in the default
harmony reading (cadential six-fours, absent sevenths, rootless diminished chords).

Development stays that of v2. The holdout is eight corpora on which no free
model has been trained, tuned or scored. Cases and hashes come from protocol v1.

Usage: freeze_free_harmony_protocol_v4.py OUT_JSON
"""
import json, sys
from pathlib import Path

from freeze_free_harmony_protocol import DEVELOPMENT, V1

HOLDOUT = ["couperin_clavecin", "kleine_geistliche_konzerte", "liszt_pelerinage",
           "mahler_kindertotenlieder", "medtner_tales", "pergolesi_stabat_mater",
           "rachmaninoff_piano", "wf_bach_sonatas"]


def main():
    v1 = json.loads(V1.read_text())
    cases = []
    for case in v1["cases"]:
        corpus = case["id"].split("/")[0]
        if corpus in DEVELOPMENT or corpus in HOLDOUT:
            cases.append(case | {"split": "holdout" if corpus in HOLDOUT else "development"})
    protocol = {
        "schema_version": 1,
        "task": v1["task"], "source": v1["source"], "inputs": v1["inputs"],
        "scoring": v1["scoring"], "comparator": v1["comparator"],
        "training_data": (
            "PDMX (scores marked public domain or CC0 without a licence conflict), OpenScore "
            "Lieder (CC0) and generated progressions. No DCML labels or scores."),
        "gate": (
            "Scored once with everything frozen: the current default reading (free-harmony-v1) and "
            "the new one on the same cases, by the same scoring. The new reading replaces it only "
            "if root is at least 0.02 and root+type at least 0.03 higher, and the model file is at "
            "most 150 KB. A miss is reported; no change follows on this holdout."),
        "cases": cases,
    }
    Path(sys.argv[1]).write_text(json.dumps(protocol, indent=1, ensure_ascii=False) + "\n")
    for split in ("development", "holdout"):
        print(split, sum(c["split"] == split for c in cases))


if __name__ == "__main__":
    main()
