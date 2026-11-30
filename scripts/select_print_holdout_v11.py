#!/usr/bin/env python3
"""Select the reserved v11 print cohort from repository metadata only.

Usage: select_print_holdout_v11.py OUT.json

Reads Git trees (paths and blob ids) of pinned upstream revisions through
blobless, no-checkout clones. No score content is downloaded or parsed here.
Ranking is SHA-256 over the seed, group and identifiers, as in v3 to v10.
"""
import hashlib
import json
import re
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
SEED = "acorde-print-final-v11-20261130"
PRIOR = [ROOT / f"benchmarks/print/parity-holdout-selection-v{v}.json" for v in (3, 4, 5, 6, 7, 8, 9, 10)]
# DCMLab keyboard corpora that no earlier cohort (v1-v10) drew from, listed from the
# organisation's repository names before any of their content was opened. The
# debussy_piano and romantic_piano_corpus collections are left out because they
# gather works from corpora that earlier cohorts used.
PIANO_POOL = ["DCMLab/debussy_deux_arabesques", "DCMLab/debussy_etudes",
              "DCMLab/frescobaldi_fiori_musicali", "DCMLab/kozeluh_sonatas",
              "DCMLab/schulhoff_suite_dansante_en_jazz", "DCMLab/sweelinck_keyboard"]
LICENSES = {"OpenScore/Lieder": "CC0-1.0", "OpenScore/StringQuartets": "CC0-1.0"}


def safe_id(stem):
    # Local file label only; the selected path and rank are unchanged.
    return re.sub(r"[^A-Za-z0-9._-]", "_", stem)


def rank(*parts):
    return hashlib.sha256("\0".join((SEED,) + parts).encode()).hexdigest()


def tree(repository, work):
    target = work / repository.replace("/", "_")
    subprocess.run(["git", "clone", "--quiet", "--depth", "1", "--filter=blob:none", "--no-checkout",
                    f"https://github.com/{repository}", str(target)], check=True)
    revision = subprocess.run(["git", "-C", str(target), "rev-parse", "HEAD"], capture_output=True,
                              text=True, check=True).stdout.strip()
    listing = subprocess.run(["git", "-C", str(target), "ls-tree", "-r", "-z", "HEAD"],
                             capture_output=True, text=True, check=True).stdout
    files = {}
    for entry in filter(None, listing.split("\0")):
        meta, path = entry.split("\t", 1)
        mode, kind, blob = meta.split()
        if kind == "blob":
            files[path] = blob
    metadata = json.dumps(sorted(files.items()), ensure_ascii=False).encode()
    return revision, files, hashlib.sha256(metadata).hexdigest(), target


def size(clone, blob):
    # Fetches the one selected blob lazily; its content is not read here.
    return int(subprocess.run(["git", "-C", str(clone), "cat-file", "-s", blob],
                              capture_output=True, text=True, check=True).stdout)


def main():
    out = pathlib.Path(sys.argv[1])
    if out.exists():
        raise SystemExit("selection already exists")
    excluded, excluded_repositories = set(), set()
    for prior in map(lambda p: json.loads(p.read_text()), PRIOR):
        excluded |= {tuple(key) for key in prior["excluded_work_keys"]}
        excluded |= {(w["repository"], w["work_id"]) for w in prior["works"]}
        excluded_repositories |= {w["repository"] for w in prior["works"] if w["group"] == "piano"}
    excluded_repositories |= {k[0] for k in excluded if k[0].startswith("DCMLab/")}
    pool = [r for r in PIANO_POOL if r not in excluded_repositories]
    works, inventories = [], []
    with tempfile.TemporaryDirectory() as temporary:
        work = pathlib.Path(temporary)
        clones = {}

        def add_inventory(repository):
            revision, files, digest, clone = tree(repository, work)
            inventories.append({"repository": repository, "revision": revision,
                                "tree_listing_sha256": digest, "files": len(files)})
            clones[repository] = clone
            return revision, files

        # Piano: up to three corpora by rank, two works each.
        chosen = []
        for repository in sorted(pool, key=lambda r: rank("piano-corpus", r)):
            if len(chosen) == 3:
                break
            revision, files = add_inventory(repository)
            candidates = sorted((p for p in files if p.startswith("MS3/") and p.endswith(".mscx")),
                                key=lambda p: rank("piano", repository, p))
            if len(candidates) < 2:
                continue
            chosen.append(repository)
            for path in candidates[:2]:
                stem = pathlib.PurePosixPath(path).stem
                works.append({"group": "piano", "id": safe_id(stem), "repository": repository, "path": path,
                              "revision": revision, "git_blob_sha1": files[path], "work_id": stem,
                              "selection_rank": rank("piano", repository, path),
                              "license": "CC-BY-NC-SA-4.0"})
        used = set()
        for repository, groups in (("OpenScore/Lieder", ("vocal",)),
                                   ("OpenScore/StringQuartets", ("chamber", "part"))):
            revision, files = add_inventory(repository)
            paths = [p for p in files if p.startswith("scores/") and p.endswith(".mxl")]
            for group in groups:
                composers = set()
                for path in sorted(paths, key=lambda p: rank(group, repository, p)):
                    parts = pathlib.PurePosixPath(path).parts
                    # Lieder: composer/collection; quartets: composer/work.
                    work_id = "/".join(parts[1:3])
                    if group == "vocal" and parts[2] == "_":
                        work_id = "/".join(parts[1:4])
                    composer = parts[1]
                    key = (repository, work_id)
                    if key in excluded or key in used or composer in composers:
                        continue
                    used.add(key)
                    composers.add(composer)
                    entry = {"group": group, "id": safe_id(pathlib.PurePosixPath(path).stem),
                             "repository": repository, "path": path, "revision": revision,
                             "git_blob_sha1": files[path], "work_id": work_id,
                             "selection_rank": rank(group, repository, path),
                             "license": LICENSES[repository]}
                    if group == "part":
                        entry["part_index"] = int(entry["selection_rank"][:8], 16) % 4
                    works.append(entry)
                    if len(composers) == 6:
                        break
        for entry in works:
            entry["bytes"] = size(clones[entry["repository"]], entry["git_blob_sha1"])
    selection = {
        "schema_version": 1,
        "classification": "reserved final v11 metadata selection; score content and renderings unopened",
        "selected_on": "2026-11-30",
        "seed": SEED,
        "selection_rule": "Ascending SHA-256(seed, group, repository, path) over upstream Git trees at HEAD, "
                          "complete files with no size, difficulty or feature filters. Piano: up to three DCMLab "
                          "corpora unused by v1-v10, ranked by SHA-256(seed, 'piano-corpus', repository), two "
                          "MS3 files each; a corpus with fewer than two MS3 files is skipped. Vocal, chamber and part: six different composers each, excluding "
                          "every v1-v10 work or cycle and repository fixtures; one work appears in at most one "
                          "group. Parts use the first eight rank hex digits modulo four.",
        "stop_rule": "Freeze candidate, font, source and shared-input hashes before any render. Run once. "
                     "Do not inspect outputs while changing algorithms. A failed or inspected-to-tune "
                     "cohort becomes development data.",
        "retired_selection_sha256": {
            p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in PRIOR},
        "metadata_inventories": inventories,
        "excluded_work_keys": sorted(map(list, excluded)),
        "works": works,
    }
    out.write_text(json.dumps(selection, ensure_ascii=False, indent=1) + "\n")
    print(out, hashlib.sha256(out.read_bytes()).hexdigest(), len(works), "works")


if __name__ == "__main__":
    main()
