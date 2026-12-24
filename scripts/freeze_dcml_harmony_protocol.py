#!/usr/bin/env python3
"""Freeze the DCML harmony protocol v1 (2026-12-24).

Data: Distant Listening Corpus v3.1 (Zenodo record 15150283, CC BY-NC-SA
4.0, not redistributed here). Holdout: Kozeluch's sonatas, Mendelssohn's
string quartets, Bach's English and French suites, Pleyel's quartets and
Schumann's Liederkreis, chosen by corpus before any harmony model existed;
their label files were hashed, never read. Development: every other corpus.

Usage: freeze_dcml_harmony_protocol.py DLC_ROOT ARCHIVE_ZIP OUT_JSON
DLC_ROOT is the extracted archive (one directory per corpus).
"""
import hashlib, json, sys
from pathlib import Path

HOLDOUT = ["bach_en_fr_suites", "kozeluh_sonatas", "mendelssohn_quartets",
           "pleyel_quartets", "schumann_liederkreis"]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    root, archive, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
    cases = []
    for labels in sorted(root.glob("*/harmonies/*.harmonies.tsv")):
        corpus, stem = labels.parts[-3], labels.name[: -len(".harmonies.tsv")]
        score = root / corpus / "MS3" / f"{stem}.mscx"
        if not score.exists():
            continue
        cases.append({"id": f"{corpus}/{stem}",
                      "split": "holdout" if corpus in HOLDOUT else "development",
                      "score_sha256": sha(score), "labels_sha256": sha(labels)})
    protocol = {
        "schema_version": 1,
        "task": "chord root, chord quality and local key of DCML harmony labels",
        "source": {"doi": "10.5281/zenodo.15150283", "archive_sha256": sha(archive),
                   "license": "CC BY-NC-SA 4.0 (data not redistributed here)"},
        "inputs": "Each MS3 file with every <Harmony> element removed.",
        "scoring": (
            "Gold labels are rows with a local key, chord type, root and bass; the first row "
            "per (mc, onset) counts. A label is correct when the system's chord sounding at its "
            "position has the same root pitch class (root), also the same quality (root+type), "
            "the local key has the same tonic pitch class and mode (key), or all three (all). "
            "Primary: the share of gold labels; a missing prediction is wrong. Reported also "
            "weighted by the duration to the next label."),
        "comparator": (
            "music21 10.5.2 on MusicXML written by `acorde convert` from the same stripped file: "
            "chord.Chord of the pitches sounding at the position, its root and its seventh-chord or "
            "augmented-sixth name, else its triad quality; the local "
            "key from analysis.floatingKey.KeyAnalyzer (window 2)."),
        "gate": (
            "Scored once with the model frozen. Targets on the holdout: root >= 0.75, root+type "
            ">= 0.68, all >= 0.50, key at least 0.03 above `analyze-local-keys --method regions`, "
            "and every measure above music21's. A missed target is reported as missed; no model, "
            "setting or scoring change follows on this holdout."),
        "cases": cases,
    }
    out.write_text(json.dumps(protocol, indent=1, ensure_ascii=False) + "\n")
    print(len(cases), "cases;", sum(c["split"] == "holdout" for c in cases), "holdout")


if __name__ == "__main__":
    main()
