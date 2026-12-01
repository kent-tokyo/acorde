#!/usr/bin/env python3
"""Select the reserved v17 print cohort from repository metadata only.

Usage: select_print_holdout_v17.py OUT.json

Reads Git trees (paths and blob ids) of pinned upstream revisions through
blobless, no-checkout clones. No score content is downloaded or parsed here.
Ranking is SHA-256 over the seed, group and identifiers, as in v3 to v16.
"""
import hashlib
import json
import re
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
SEED = "acorde-print-final-v17-20261201"
PRIOR = [ROOT / f"benchmarks/print/parity-holdout-selection-v{v}.json" for v in range(1, 17)]
# Every DCMLab keyboard corpus is now used by an earlier cohort, so (by the
# user's 2026-11-30 choice) the piano pool is the set of corpora earlier cohorts
# drew piano works from, and only works no cohort, fixture or development run
# has opened are eligible. A file is the same work as an excluded one when its
# stem equals the excluded work id or extends it after "-", "_" or "." (another
# movement of an excluded sonata).
LICENSES = {"OpenScore/Lieder": "CC0-1.0", "DCMLab/ABC": "CC-BY-NC-SA-4.0"}
# The OpenScore quartet pool is nearly spent, so (by the user's 2026-11-30
# choice) chamber scores and parts come from the DCMLab Annotated Beethoven
# Corpus, one movement per work. A quartet any earlier cohort drew from another
# edition (OpenScore "String_Quartet_No.N") is excluded as the same music.
QUARTET = re.compile(r"^n(\d\d)op")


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
    excluded, pool = set(), set()
    for prior in map(lambda p: json.loads(p.read_text()), PRIOR):
        excluded |= {tuple(key) for key in prior.get("excluded_work_keys", [])}
        excluded |= {(w["repository"], w["work_id"]) for w in prior["works"]}
        pool |= {w["repository"] for w in prior["works"] if w["group"] == "piano"}

    def unseen(repository, stem):
        for excluded_repository, work_id in excluded:
            if excluded_repository == repository and (
                    stem == work_id or (stem.startswith(work_id) and stem[len(work_id)] in "-_.")):
                return False
        return True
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

        # Piano: three corpora by rank with at least two unseen MS3 files, two works each.
        chosen = []
        for repository in sorted(pool, key=lambda r: rank("piano-corpus", r)):
            if len(chosen) == 3:
                break
            revision, files = add_inventory(repository)
            candidates = sorted((p for p in files if p.startswith("MS3/") and p.endswith(".mscx")
                                 and unseen(repository, pathlib.PurePosixPath(p).stem)),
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
        revision, files = add_inventory("OpenScore/Lieder")
        paths = [p for p in files if p.startswith("scores/") and p.endswith(".mxl")]
        composers = set()
        for path in sorted(paths, key=lambda p: rank("vocal", "OpenScore/Lieder", p)):
            if len(composers) == 6:
                break
            parts = pathlib.PurePosixPath(path).parts
            # Lieder: composer/collection.
            work_id = "/".join(parts[1:3])
            if parts[2] == "_":
                work_id = "/".join(parts[1:4])
            key = ("OpenScore/Lieder", work_id)
            if key in excluded or key in used or parts[1] in composers:
                continue
            used.add(key)
            composers.add(parts[1])
            works.append({"group": "vocal", "id": safe_id(pathlib.PurePosixPath(path).stem),
                          "repository": "OpenScore/Lieder", "path": path, "revision": revision,
                          "git_blob_sha1": files[path], "work_id": work_id,
                          "selection_rank": rank("vocal", "OpenScore/Lieder", path),
                          "license": LICENSES["OpenScore/Lieder"]})
        seen_quartets = {int(match.group(1)) for repository, work_id in excluded
                         if repository == "OpenScore/StringQuartets"
                         and work_id.startswith("Beethoven,")
                         for match in [re.search(r"String_Quartet_No\.(\d+)", work_id)] if match}
        revision, files = add_inventory("DCMLab/ABC")
        movements = [p for p in files if p.startswith("MS3/") and p.endswith(".mscx")
                     and QUARTET.match(pathlib.PurePosixPath(p).stem)
                     and int(QUARTET.match(pathlib.PurePosixPath(p).stem).group(1)) not in seen_quartets
                     and ("DCMLab/ABC", pathlib.PurePosixPath(p).stem) not in excluded]
        for group in ("chamber", "part"):
            quartets = set()
            count = 0
            # Different quartets first; a quartet repeats, by rank, only when
            # fewer than six unseen quartets remain.
            ranked = sorted(movements, key=lambda p: rank(group, "DCMLab/ABC", p))
            for repeat, path in [(False, p) for p in ranked] + [(True, p) for p in ranked]:
                if count == 6:
                    break
                stem = pathlib.PurePosixPath(path).stem
                quartet = QUARTET.match(stem).group(1)
                key = ("DCMLab/ABC", stem)
                if key in used or (quartet in quartets and not repeat):
                    continue
                used.add(key)
                quartets.add(quartet)
                entry = {"group": group, "id": safe_id(stem), "repository": "DCMLab/ABC", "path": path,
                         "revision": revision, "git_blob_sha1": files[path], "work_id": stem,
                         "selection_rank": rank(group, "DCMLab/ABC", path),
                         "license": LICENSES["DCMLab/ABC"]}
                if group == "part":
                    entry["part_index"] = int(entry["selection_rank"][:8], 16) % 4
                works.append(entry)
                count += 1
        for entry in works:
            entry["bytes"] = size(clones[entry["repository"]], entry["git_blob_sha1"])
    selection = {
        "schema_version": 1,
        "classification": "reserved final v17 metadata selection; score content and renderings unopened",
        "selected_on": "2026-12-01",
        "seed": SEED,
        "selection_rule": "Ascending SHA-256(seed, group, repository, path) over upstream Git trees at HEAD, "
                          "complete files with no size, difficulty or feature filters. Piano: three DCMLab "
                          "corpora that earlier cohorts (v1-v16) drew piano works from, ranked by "
                          "SHA-256(seed, 'piano-corpus', repository), two unseen MS3 files each (a file is "
                          "seen when its stem equals an excluded work id or extends it after '-', '_' or '.'); "
                          "a corpus with fewer than two unseen MS3 files is skipped. Vocal: OpenScore Lieder, "
                          "six different composers, excluding every v1-v16 cycle. Chamber and part: DCMLab ABC "
                          "MS3 movements (one movement is one work) of Beethoven quartets that no earlier "
                          "cohort drew from any edition, six each, different quartets first (a quartet "
                          "repeats, by rank, only when fewer than six remain); one movement appears in at "
                          "most one group, and the part group takes what the chamber group leaves (v17: nine "
                          "unseen movements remain, so three parts). Parts use the first eight rank hex digits modulo four.",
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
