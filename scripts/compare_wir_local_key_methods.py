#!/usr/bin/env python3
"""Compare the local-key methods with music21 on the inspected When in Rome works.

Uses the four cohorts of diagnose_wir_local_key_path.py and the second
local-key holdout (64 works, all already scored once, so this is development
evidence). Positions and gold labels are aligned as the holdout scorers do;
music21 10.5.2 uses its window-2 floating key.

Usage: compare_wir_local_key_methods.py WIR_DIR CLEAN_DIR ACORDE OUTPUT
WIR_DIR holds the files fetched with fetch_wir_harmony_holdout.py for the five
selections.
"""

import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess

import music21

from compare_wir_local_keys_music21 import key_name
from diagnose_wir_local_key_path import COHORTS, ROOT, digest, load_work

METHODS = ("window", "path", "regions")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("wir", type=Path)
    parser.add_argument("clean", type=Path)
    parser.add_argument("acorde", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if music21.__version__ != "10.5.2":
        parser.error("requires music21 10.5.2")
    binary = args.acorde.resolve()
    pooled = Counter()
    record = Counter()
    works = []
    for cohort in (*COHORTS, "local-key-holdout-2-selection-v1"):
        selection = json.loads((ROOT / f"docs/archive/analysis-wir-{cohort}.json").read_text())
        for work in selection["works"]:
            path, _, rows, music21_keys = load_work(work, args.wir, args.clean, binary)
            hits = {"music21": sum(music21_keys.get(i) == gold for i, _, gold in rows)}
            for method in METHODS:
                report = json.loads(subprocess.check_output(
                    [str(binary), "analyze-local-keys", str(path), "--method", method]))
                keys = {e["measure"]: key_name(e["key"]) for e in report["local_keys"]}
                hits[method] = sum(keys.get(i) == gold for i, _, gold in rows)
            pooled.update(hits, positions=len(rows))
            record["win" if hits["regions"] > hits["music21"]
                   else "loss" if hits["regions"] < hits["music21"] else "tie"] += 1
            works.append({"cohort": cohort, "work": work["work"], "input_sha256": digest(path),
                          "positions": len(rows), **hits})
            print(cohort, work["work"], len(rows), hits, flush=True)
    output = {"schema_version": 1,
              "classification": "development evidence on inspected works, not a holdout",
              "acorde_binary_sha256": digest(binary), "music21_version": music21.__version__,
              "pooled": dict(pooled), "regions_vs_music21_by_work": dict(record), "works": works}
    args.output.write_text(json.dumps(output, ensure_ascii=False, indent=2) + "\n")


if __name__ == "__main__":
    main()
