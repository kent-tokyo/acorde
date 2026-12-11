#!/usr/bin/env python3
"""Select the reserved v102 print cohort from repository metadata only.

Usage: select_print_holdout_v102.py OUT.json

Reads Git trees (paths and blob ids) of pinned upstream revisions through
blobless, no-checkout clones. No score content is downloaded or parsed here.
Ranking is SHA-256 over the seed, group and identifiers, as in v3 to v19.
"""
import hashlib
import json
import re
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
SEED = "acorde-print-final-v102-20261211"
PRIOR = [ROOT / f"benchmarks/print/parity-holdout-selection-v{v}.json" for v in range(1, 102)]
# Every DCMLab keyboard corpus is now used by an earlier cohort, so (by the
# user's 2026-11-30 choice) the piano pool is the set of corpora earlier cohorts
# drew piano works from, and only works no cohort, fixture or development run
# has opened are eligible. A file is the same work as an excluded one when its
# stem equals the excluded work id or extends it after "-", "_" or "." (another
# movement of an excluded sonata).
LICENSES = {"OpenScore/Lieder": "CC0-1.0", "DCMLab/couperin_concerts": "CC-BY-NC-SA-4.0",
            "DCMLab/pergolesi_stabat_mater": "CC-BY-NC-SA-4.0",
            "DCMLab/kleine_geistliche_konzerte": "CC-BY-NC-SA-4.0",
            "DCMLab/monteverdi_madrigals": "CC-BY-NC-SA-4.0",
            "DCMLab/ABC": "CC-BY-NC-SA-4.0",
            "DCMLab/peri_euridice": "CC-BY-NC-SA-4.0",
            "DCMLab/bach_chorales": "CC0-1.0", "OpenScore/StringQuartets": "CC0-1.0"}
# The Corelli, Pleyel and Mendelssohn movements ran out at v31 (three chamber
# movements and no part were left), so (by the user's 2026-12-03 choice) chamber
# scores and parts come from three DCMLab ensemble corpora no cohort has drawn
# from: Couperin's Concerts royaux and Nouveaux concerts (melody and figured
# bass), Pergolesi's Stabat Mater (two voices, strings and continuo) and
# Schütz's Kleine geistliche Konzerte (voices and continuo). One movement is one
# work; the "work" for spreading is its concert (Couperin, "c01" of
# "c01n02_allemande"), the whole Stabat Mater, or the single Schütz concerto.
# Those three corpora ran out at v44 (three unseen movements were left), so, as
# the user chose at v31, a further DCMLab ensemble corpus no cohort had drawn
# from joined them: Monteverdi's madrigals (five voices), where one madrigal is
# one work. The madrigals ran out at v46 (no unseen chamber or part movement
# was left in the four corpora), so, by the same choice, the Annotated
# Beethoven Corpus of string quartets joins them. Its movements no cohort,
# fixture or development run has opened are eligible; the work for spreading
# is the quartet ("n01op18-1" of "n01op18-1_02").
# The quartets ran out at v50 (one unseen movement was left), so, by the same
# choice, the two remaining DCMLab ensemble corpora no cohort had drawn from
# join them: Peri's Euridice (voices and continuo; one scene is one work, the
# opera the work for spreading) and Bach's four-part chorales (CC0; one chorale
# is one work).
CHAMBER = ("DCMLab/couperin_concerts", "DCMLab/pergolesi_stabat_mater",
           "DCMLab/kleine_geistliche_konzerte", "DCMLab/monteverdi_madrigals", "DCMLab/ABC",
           "DCMLab/peri_euridice", "DCMLab/bach_chorales")


def parent_of(repository, stem):
    if repository == "DCMLab/couperin_concerts":
        return stem.split("n", 1)[0]
    if repository == "DCMLab/pergolesi_stabat_mater":
        return "stabat_mater"
    if repository == "DCMLab/ABC":
        return stem.split("_", 1)[0]
    if repository == "DCMLab/peri_euridice":
        return "euridice"
    return stem


def safe_id(stem):
    # Local file label only; the selected path and rank are unchanged.
    # Runs of dots (a chorale title cut short with "...") are not a safe label.
    return re.sub(r"\.{2,}", "_", re.sub(r"[^A-Za-z0-9._-]", "_", stem))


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
        lieder_revision, lieder_files = revision, files
        paths = [p for p in files if p.startswith("scores/") and p.endswith(".mxl")]
        composers = set()
        # Every Lieder collection is used by v76, so (by kent's 2026-12-06 choice) one song
        # is one work: a song no earlier cohort selected is eligible even when another song of
        # its collection was. A song is its own folder (composer/collection/song).
        seen_songs = {str(pathlib.PurePosixPath(w["path"]).parent)
                      for prior in PRIOR for w in json.loads(prior.read_text())["works"]
                      if w["repository"] == "OpenScore/Lieder"}
        # Cycles opened before v20 (the v1-v19 cohorts and development) stay excluded whole.
        early_cycles = {tuple(key) for key in json.loads(
            (ROOT / "benchmarks/print/parity-holdout-selection-v20.json").read_text())["excluded_work_keys"]}
        for path in sorted(paths, key=lambda p: rank("vocal", "OpenScore/Lieder", p)):
            if len(composers) == 6:
                break
            parts = pathlib.PurePosixPath(path).parts
            work_id = "/".join(parts[1:-1])
            key = ("OpenScore/Lieder", work_id)
            cycle = "/".join(parts[1:4] if parts[2] == "_" else parts[1:3])
            if (str(pathlib.PurePosixPath(path).parent) in seen_songs
                    or ("OpenScore/Lieder", cycle) in early_cycles
                    or key in used or parts[1] in composers):
                continue
            used.add(key)
            composers.add(parts[1])
            works.append({"group": "vocal", "id": safe_id(pathlib.PurePosixPath(path).stem),
                          "repository": "OpenScore/Lieder", "path": path, "revision": revision,
                          "git_blob_sha1": files[path], "work_id": work_id,
                          "selection_rank": rank("vocal", "OpenScore/Lieder", path),
                          "license": LICENSES["OpenScore/Lieder"]})
        sq_revision, sq_files = add_inventory("OpenScore/StringQuartets")
        # A movement keeps its file name when the repository moves its folder.
        seen_paths = {pathlib.PurePosixPath(w["path"]).name for prior in PRIOR for w in json.loads(prior.read_text())["works"]
                      if w["repository"] == "OpenScore/StringQuartets"}
        movements = []
        for repository in CHAMBER:
            revision, files = add_inventory(repository)
            for path in files:
                stem = pathlib.PurePosixPath(path).stem
                if not (path.startswith("MS3/") and path.endswith(".mscx")):
                    continue
                if (repository, stem) in excluded:
                    continue
                movements.append((repository, path, revision, files[path]))
        for group in ("chamber", "part"):
            parents, corpora = set(), set()
            count = 0
            # Couperin holds most movements, so each group first takes one
            # movement from each corpus, then different concerts or pieces,
            # and one repeats, by rank, only when no other remains.
            ranked = sorted(movements, key=lambda m: rank(group, m[0], m[1]))
            for tier, (repository, path, revision, blob) in [(t, m) for t in range(3) for m in ranked]:
                if count == 6:
                    break
                stem = pathlib.PurePosixPath(path).stem
                parent = (repository, parent_of(repository, stem))
                key = (repository, stem)
                if key in used or (tier == 0 and repository in corpora) or (tier < 2 and parent in parents):
                    continue
                used.add(key)
                parents.add(parent)
                corpora.add(repository)
                # A part's index is not fixed here: the selection reads no score
                # content, so preparation takes the first eight rank hex digits
                # modulo the exported part count.
                works.append({"group": group, "id": safe_id(stem), "repository": repository, "path": path,
                              "revision": revision, "git_blob_sha1": blob, "work_id": stem,
                              "selection_rank": rank(group, repository, path),
                              "license": LICENSES[repository]})
                count += 1
            # The Bach chorales run out at v80, so (by kent's 2026-12-10 choice) a group
            # short of six takes, by rank, the OpenScore string quartet movements no
            # cohort selected (one movement is one work, as v1-v15 drew one per quartet),
            # and then Lieder songs no cohort selected: the whole song for chamber, its
            # voice (the first part) for part. Each source repeats no composer in a group.
            fill = []
            for path, blob in sq_files.items():
                if path.startswith("scores/") and path.endswith(".mxl") and pathlib.PurePosixPath(path).name not in seen_paths:
                    fill.append((0, "OpenScore/StringQuartets", path, sq_revision, blob))
            for path, blob in lieder_files.items():
                parts = pathlib.PurePosixPath(path).parts
                if not (path.startswith("scores/") and path.endswith(".mxl")):
                    continue
                cycle = "/".join(parts[1:4] if parts[2] == "_" else parts[1:3])
                if (str(pathlib.PurePosixPath(path).parent) in seen_songs
                        or ("OpenScore/Lieder", cycle) in early_cycles):
                    continue
                fill.append((1, "OpenScore/Lieder", path, lieder_revision, blob))
            fill.sort(key=lambda m: (m[0], rank(group, m[1], m[2])))
            composers = set()
            for _, repository, path, revision, blob in fill:
                if count == 6:
                    break
                parts = pathlib.PurePosixPath(path).parts
                work_id = "/".join(parts[1:-1]) if repository == "OpenScore/Lieder" else path
                key = (repository, work_id)
                if key in used or (repository, parts[1]) in composers:
                    continue
                used.add(key)
                composers.add((repository, parts[1]))
                entry = {"group": group, "id": safe_id(pathlib.PurePosixPath(path).stem),
                         "repository": repository, "path": path, "revision": revision,
                         "git_blob_sha1": blob, "work_id": work_id,
                         "selection_rank": rank(group, repository, path),
                         "license": LICENSES[repository]}
                if group == "part" and repository == "OpenScore/Lieder":
                    entry["part_index"] = 0
                works.append(entry)
                count += 1
        for entry in works:
            entry["bytes"] = size(clones[entry["repository"]], entry["git_blob_sha1"])
    selection = {
        "schema_version": 1,
        "classification": "reserved final v102 metadata selection; score content and renderings unopened",
        "selected_on": "2026-12-10",
        "seed": SEED,
        "selection_rule": "Ascending SHA-256(seed, group, repository, path) over upstream Git trees at HEAD, "
                          "complete files with no size, difficulty or feature filters. Piano: three DCMLab "
                          "corpora that earlier cohorts (v1-v19) drew piano works from, ranked by "
                          "SHA-256(seed, 'piano-corpus', repository), two unseen MS3 files each (a file is "
                          "seen when its stem equals an excluded work id or extends it after '-', '_' or '.'); "
                          "a corpus with fewer than two unseen MS3 files is skipped. Vocal: OpenScore Lieder, "
                          "six different composers, one song each, excluding every song an earlier cohort selected and every v1-v19 cycle. Chamber and part: MS3 movements (one "
                          "movement is one work) of DCMLab couperin_concerts, pergolesi_stabat_mater, "
                          "kleine_geistliche_konzerte, monteverdi_madrigals, ABC, peri_euridice and bach_chorales (movements no earlier cohort excluded), ranked together, "
                          "six each: first one movement from each corpus, then different concerts or pieces, "
                          "and one repeats, by rank, only when no other remains; one movement appears in at most one group. A group short of six then "
                          "takes, by rank, OpenScore string quartet movements no earlier cohort selected, and then "
                          "OpenScore Lieder songs no earlier cohort selected (not from v1-v19 cycles, not in this "
                          "cohort), one composer per source and group (kent, 2026-12-10). A part is the first "
                          "eight rank hex digits modulo the part count of the prepared export; a Lieder part is "
                          "its first part, the voice.",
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
