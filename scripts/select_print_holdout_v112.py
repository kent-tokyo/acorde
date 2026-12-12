#!/usr/bin/env python3
"""Select the reserved v112 print cohort from repository metadata only.

Usage: select_print_holdout_v112.py OUT.json

Reads Git trees (paths and blob ids) of pinned upstream revisions through
blobless, no-checkout clones. No score content is downloaded or parsed here.
Ranking is SHA-256 over the seed, group and identifiers, as in v3 to v19.
"""
import csv
import hashlib
import os
import tarfile
import unicodedata
import json
import re
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
SEED = "acorde-print-final-v112-20261212"
PRIOR = [ROOT / f"benchmarks/print/parity-holdout-selection-v{v}.json" for v in range(1, 112)]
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


PDMX = "PDMX"
PDMX_RECORD = "zenodo:15571083"
PDMX_CSV_MD5 = "30392ccf38bb63ce70e7afae70f9c88c"
PDMX_MXL_MD5 = "49ffd75ecf5489c0be6d41182eb11ff7"
PDMX_URL = "https://zenodo.org/records/15571083/files/{}?download=1"
VOICES = {52, 53, 54}
# Words that mark an arrangement, a transcription or film, game and pop
# material in the title, subtitle, composer or artist fields.
ARRANGED = re.compile(r"\barr\b|arr\.|arrang|transcri|adapt|\btheme\b|easy|simplified|beginner|medley|"
                      r"movie|film|soundtrack|video ?game|anime|disney", re.I)


def md5(path):
    digest = hashlib.md5()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def pdmx_file(name, checksum):
    # PDMX_DIR may hold the downloaded files; otherwise they are fetched from Zenodo.
    directory = pathlib.Path(os.environ.get("PDMX_DIR", tempfile.gettempdir()))
    path = directory / name
    if not path.exists():
        subprocess.run(["curl", "--fail", "--location", "--silent", "--show-error",
                        "-o", str(path), PDMX_URL.format(name)], check=True)
    if md5(path) != checksum:
        raise SystemExit(f"{name} differs from the pinned Zenodo checksum")
    return path


def normal(text):
    return re.sub(r"[^a-z0-9]", "", unicodedata.normalize("NFKD", text).encode("ascii", "ignore")
                  .decode().lower())


def lieder_titles():
    # A Lieder song an earlier cohort selected is its folder name (".../Song_Title/lc123.mxl").
    titles = set()
    for prior in PRIOR:
        for w in json.loads(prior.read_text())["works"]:
            if w["repository"] == "OpenScore/Lieder":
                title = normal(pathlib.PurePosixPath(w["path"]).parent.name.split("_", 1)[-1]
                               if re.match(r"\d+_", pathlib.PurePosixPath(w["path"]).parent.name)
                               else pathlib.PurePosixPath(w["path"]).parent.name)
                if len(title) >= 6:
                    titles.add(title)
    return titles


def composer_key(name):
    # The last name: the last word before any parenthesis or catalogue number.
    name = re.split(r"\(|\b(?:op|no|bwv|hwv|k|d|wq|hob)\b\.?\s*\d", name, flags=re.I)[0]
    words = [w for w in re.findall(r"[^\W\d_]+", name) if len(w) > 1]
    return normal(words[-1]) if words else ""


def pdmx_works(seen_titles, used):
    rows = list(csv.DictReader(open(pdmx_file("PDMX.csv", PDMX_CSV_MD5), newline="", encoding="utf-8")))
    vocal, chamber = [], []
    for row in rows:
        if not (row["subset:rated_deduplicated"] == "True" and row["subset:no_license_conflict"] == "True"
                and row["license"] in ("publicdomain", "cc-zero") and "classical" in row["genres"]
                and row["composer_name"] not in ("", "NA")):
            continue
        text = " ".join(row[k] for k in ("title", "subtitle", "song_name", "composer_name", "artist_name"))
        if ARRANGED.search(text):
            continue
        programs = [int(x) for x in row["tracks"].split("-") if x.isdigit()]
        title = normal(row["title"] + " " + row["song_name"])
        if any(seen in title for seen in seen_titles):
            continue
        if any(x in VOICES for x in programs) and row["has_lyrics"] == "True" and len(programs) <= 6:
            vocal.append(row)
        elif 2 <= len(programs) <= 6 and not any(x in VOICES for x in programs) \
                and any(40 <= x <= 79 for x in programs):
            chamber.append(row)
    # A PDMX score an earlier cohort selected stays out.
    prior_pdmx = {w["path"] for prior in PRIOR for w in json.loads(prior.read_text())["works"]
                  if w["repository"] == PDMX}
    picks = {}
    for group, pool in (("vocal", vocal), ("chamber", chamber), ("part", chamber)):
        composers = set()
        picks[group] = []
        for row in sorted(pool, key=lambda r: rank(group, PDMX, r["mxl"])):
            if len(picks[group]) == 6:
                break
            key = composer_key(row["composer_name"])
            if (not key or key in composers or (PDMX, row["mxl"]) in used
                    or row["mxl"].removeprefix("./") in prior_pdmx):
                continue
            composers.add(key)
            used.add((PDMX, row["mxl"]))
            picks[group].append(row)
    wanted = {row["mxl"].removeprefix("./"): (group, row) for group, rows_ in picks.items() for row in rows_}
    found = {}
    with tarfile.open(pdmx_file("mxl.tar.gz", PDMX_MXL_MD5), "r:gz") as archive:
        for member in archive:
            name = member.name.removeprefix("./")
            if member.isfile() and name in wanted:
                data = archive.extractfile(member).read()
                found[name] = (hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest(), len(data))
    works = []
    for name, (group, row) in wanted.items():
        blob, length = found[name]
        works.append({"group": group, "id": "pdmx-" + pathlib.PurePosixPath(name).stem[:16],
                      "repository": PDMX, "path": name, "revision": PDMX_RECORD,
                      "archive": "mxl.tar.gz", "archive_md5": PDMX_MXL_MD5,
                      "git_blob_sha1": blob, "bytes": length, "work_id": name,
                      "title": row["title"], "composer": row["composer_name"],
                      "selection_rank": rank(group, PDMX, row["mxl"]),
                      "license": {"publicdomain": "PDM-1.0", "cc-zero": "CC0-1.0"}[row["license"]]})
    order = {"vocal": 0, "chamber": 1, "part": 2}
    return sorted(works, key=lambda w: (order[w["group"]], w["selection_rank"]))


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
        # OpenScore Lieder is used up at v107, and so are the DCMLab ensemble corpora and
        # the OpenScore string quartets, so (by kent's 2026-12-11 choice) vocal, chamber and
        # part come from PDMX, a public-domain MuseScore corpus on Zenodo. Only its
        # metadata table is read here; score files are hashed, never parsed.
        works.extend(pdmx_works(lieder_titles(), used))
        inventories.append({"repository": PDMX, "revision": PDMX_RECORD,
                            "PDMX.csv_md5": PDMX_CSV_MD5, "mxl.tar.gz_md5": PDMX_MXL_MD5})
        for entry in works:
            if entry["repository"] != PDMX:
                entry["bytes"] = size(clones[entry["repository"]], entry["git_blob_sha1"])
    selection = {
        "schema_version": 1,
        "classification": "reserved final v112 metadata selection; score content and renderings unopened",
        "selected_on": "2026-12-11",
        "seed": SEED,
        "selection_rule": "Ascending SHA-256(seed, group, repository, path) over upstream Git trees at HEAD, "
                          "complete files with no size, difficulty or feature filters. Piano: three DCMLab "
                          "corpora that earlier cohorts (v1-v19) drew piano works from, ranked by "
                          "SHA-256(seed, 'piano-corpus', repository), two unseen MS3 files each (a file is "
                          "seen when its stem equals an excluded work id or extends it after '-', '_' or '.'); "
                          "a corpus with fewer than two unseen MS3 files is skipped. "
                          "Vocal, chamber and part (kent, 2026-12-11): PDMX (Zenodo record 15571083, PDMX.csv "
                          "and mxl.tar.gz pinned by their Zenodo MD5), rows in the rated_deduplicated and "
                          "no_license_conflict subsets, licence publicdomain or cc-zero, genre classical, with a "
                          "composer, no arrangement, transcription, film, game or easy-edition words in title, "
                          "subtitle, song, composer or artist, and no title containing an OpenScore Lieder song "
                          "title an earlier cohort selected. Vocal: a choir or voice track (General MIDI 52-54) "
                          "with lyrics, at most six tracks. Chamber and part: two to six tracks, no voice track, "
                          "at least one string, brass or wind track (General MIDI 40-79). Each group takes six "
                          "rows by ascending SHA-256(seed, group, 'PDMX', mxl path), one composer (last name) "
                          "per group, one row in at most one group, no row an earlier cohort selected. A part is the first eight rank hex digits "
                          "modulo the part count of the prepared export. Score files are hashed, never parsed, "
                          "before the freeze.",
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
