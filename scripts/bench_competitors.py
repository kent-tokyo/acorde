#!/usr/bin/env python3
"""Re-measure Acorde against Verovio and music21 for one release tag.

Fetches the pinned inputs into a work directory, runs the comparison scripts on one host
and writes their JSON reports and `summary.md` to `<work>/out/<tag>/`.

    python3 -B scripts/bench_competitors.py WORK --tag vX.Y.Z --previous vW.X.Y \
      --cpu-label "<CPU>" --musescore /path/to/mscore

Requirements: the ones of bench_release_print.py (git with both tags, cargo, wasm-pack,
wasm-opt, Node.js and npm), MuseScore 3.2.3 for the long print inputs, and network access to
PyPI, GitHub, GitLab and Zenodo. The checkout should be at the tag being measured, because
the analysis scripts and the native CLI come from it. Timings are only comparable within
one run on an otherwise idle host. `--only` runs some steps; `--dry-run` prints them.
"""

import argparse
import hashlib
import json
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
SCRIPTS = REPO / "scripts"
ARCHIVE = REPO / "docs/archive"
LILYPOND = ("https://gitlab.com/lilypond/lilypond.git", "82dc1f58c4f2bebc46ecf61564984ea4fa9f5f5d")
DLC_URL = "https://zenodo.org/api/records/15150283/files/distant_listening_corpus-v3.1.zip/content"
STEPS = ("print", "long-print", "musicxml", "cadence", "local-key", "harmony")
# music21 versions the recorded comparisons are pinned to.
MUSIC21 = {"interchange": "10.5.3", "analysis": "10.5.2"}


class Runner:
    def __init__(self, dry_run: bool):
        self.dry_run = dry_run

    def __call__(self, command: list, log: Path | None = None, cwd: Path | None = None) -> None:
        command = [str(c) for c in command]
        print("+ " + " ".join(command), flush=True)
        if self.dry_run:
            return
        if log is None:
            subprocess.run(command, check=True, cwd=cwd)
            return
        with open(log, "w", encoding="utf-8") as handle:
            subprocess.run(command, check=True, cwd=cwd, stdout=handle, stderr=subprocess.STDOUT)


def music21_python(run: Runner, work: Path, kind: str) -> Path:
    venv = work / f"music21-{MUSIC21[kind]}"
    python = venv / "bin/python"
    if not python.exists():
        run([sys.executable, "-m", "venv", venv])
        run([python, "-m", "pip", "install", "--quiet", f"music21=={MUSIC21[kind]}"])
    return python


def checkout(run: Runner, target: Path, url: str, commit: str, sparse: str | None = None) -> None:
    if (target / ".complete").exists():
        return
    if not run.dry_run:
        shutil.rmtree(target, ignore_errors=True)
        target.mkdir(parents=True)
    run(["git", "init", "-q"], cwd=target)
    if sparse:
        run(["git", "sparse-checkout", "set", sparse], cwd=target)
    run(["git", "fetch", "-q", "--depth", "1", url, commit], cwd=target)
    run(["git", "checkout", "-q", "FETCH_HEAD"], cwd=target)
    if not run.dry_run:
        (target / ".complete").touch()


def protocol_sources(run: Runner, work: Path, *names: str) -> Path:
    root = work / "data/dcml"
    for name in names:
        for corpus, source in json.loads((ARCHIVE / name).read_text())["sources"].items():
            checkout(run, root / corpus, source["url"], source["commit"])
    return root


def distant_listening_corpus(run: Runner, work: Path) -> Path:
    root, archive = work / "data/dlc", work / "data/dlc.zip"
    if not (root / ".complete").exists():
        run(["curl", "-fsSL", "--retry", "5", "-o", archive, DLC_URL])
        if not run.dry_run:
            with zipfile.ZipFile(archive) as files:
                files.extractall(root)
            (root / ".complete").touch()
    return root


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("work_dir", type=Path)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--previous", help="earlier tag to measure for the print comparison")
    parser.add_argument("--cpu-label", required=True)
    parser.add_argument("--musescore", type=Path, help="required for long-print")
    parser.add_argument("--only", action="append", choices=STEPS)
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args(argv)
    steps = args.only or list(STEPS)
    if "long-print" in steps and not args.musescore:
        parser.error("long-print needs --musescore")

    run = Runner(args.dry_run)
    work = args.work_dir.resolve()
    out = work / "out" / args.tag
    out.mkdir(parents=True, exist_ok=True)
    tags = [t for t in (args.previous, args.tag) if t]
    python = sys.executable

    acorde = REPO / "target/release/acorde"
    if set(steps) & {"musicxml", "cadence", "local-key", "harmony"}:
        run(["cargo", "build", "--release", "--locked", "-p", "acorde-cli"], cwd=REPO)

    def print_reports(name: str, extra: list) -> None:
        for tag in tags:
            run([python, "-B", SCRIPTS / "bench_release_print.py", "--tag", tag,
                 "--cpu-label", args.cpu_label, "--work-dir", work / f"build-{tag}",
                 "--output", out / f"{name}-{tag}.json", *extra], log=out / f"{name}-{tag}.log")
        run([python, "-B", SCRIPTS / "summarize_release_print.py",
             *[out / f"{name}-{tag}.json" for tag in tags]], log=out / f"{name}.md")

    if "print" in steps:
        print_reports("print", [])
    if "long-print" in steps:
        long = work / "data/long-print"
        run([python, "-B", SCRIPTS / "prepare_long_print_inputs.py", long, "--musescore", args.musescore])
        names = [f"{w['group']}-{w['id']}" for w in json.loads(
            (REPO / "benchmarks/print/parity-holdout-selection-v114.json").read_text())["works"]]
        inputs = [a for n in names for a in ("--input", f"{n}={long / 'inputs' / (n + '.musicxml')}")]
        print_reports("long-print", ["--measures-per-system", "64", *inputs])
    if "musicxml" in steps:
        m21 = music21_python(run, work, "interchange")
        lily = work / "data/lilypond"
        checkout(run, lily, *LILYPOND, sparse="input/regression/musicxml")
        bundled = work / f"music21-{MUSIC21['interchange']}"
        corpus = next(bundled.glob("lib/python*/site-packages/music21/corpus"), bundled)
        compare = SCRIPTS / "compare_musicxml_roundtrip.py"
        for name, path in (("music21-corpus", corpus), ("lilypond", lily / "input/regression/musicxml")):
            for tool, how, interpreter in (("acorde", ["--acorde", acorde], python),
                                           ("music21", ["--music21"], m21)):
                run([interpreter, "-B", compare, *how, "--json", out / f"musicxml-{name}-{tool}.json", path],
                    log=out / f"musicxml-{name}-{tool}.log")
    if set(steps) & {"cadence", "local-key", "harmony"}:
        m21 = music21_python(run, work, "analysis")
    if "cadence" in steps:
        for version in ("v2", "v3"):
            protocol = f"analysis-dcml-cadence-protocol-{version}.json"
            root = protocol_sources(run, work, protocol)
            run([m21, "-B", SCRIPTS / "compare_dcml_cadences.py", acorde, root, "holdout", "--music21",
                 "--protocol", ARCHIVE / protocol, "--out", out / f"cadence-{version}.json"],
                log=out / f"cadence-{version}.log")
    if "local-key" in steps:
        root = protocol_sources(run, work, "analysis-dcml-local-key-protocol-v1.json")
        run([m21, "-B", SCRIPTS / "compare_dcml_local_keys.py", acorde, root, "holdout", "--music21",
             "--variant", "regions", "--out", out / "local-key.json"], log=out / "local-key.log")
    if "harmony" in steps:
        root = distant_listening_corpus(run, work)
        run([m21, "-B", SCRIPTS / "compare_dcml_harmony.py", acorde, root, "holdout", "--music21",
             "--out", out / "harmony.json"], log=out / "harmony.log")

    if not args.dry_run:
        write_summary(out, args)
    return 0


def write_summary(out: Path, args: argparse.Namespace) -> None:
    """Collect whatever reports exist; a missing step is simply absent."""
    commit = subprocess.run(["git", "-C", str(REPO), "rev-parse", "HEAD"], capture_output=True,
                            text=True, check=True).stdout.strip()
    binary = REPO / "target/release/acorde"
    sha = hashlib.sha256(binary.read_bytes()).hexdigest() if binary.exists() else "not built"
    lines = [f"# Competitor comparison, {args.tag}", "",
             f"CPU: {args.cpu_label}. Checkout: `{commit}`. Native CLI SHA-256: `{sha}`.",
             "Analysis rows are re-measurements of already scored sets, not new holdout results.", ""]
    for name, title in (("print", "Print, four short scores"), ("long-print", "Print, 24 long scores")):
        if (out / f"{name}.md").exists():
            lines += [f"## {title}", "", (out / f"{name}.md").read_text().strip(), ""]
    rows = []
    for path in sorted(out.glob("musicxml-*.json")):
        r = json.loads(path.read_text())
        rows.append(f"| {path.stem.removeprefix('musicxml-')} | {r['files']} | {r['complete']} | "
                    f"{r['complete_nothing_added']} | {r['recall']:.4f} | {r['precision']:.4f} | {r['f1']:.4f} |")
    if rows:
        lines += ["## MusicXML round trip", "",
                  "| Corpus and tool | Files | Nothing lost | Nothing lost or added | Recall | Precision | F1 |",
                  "| --- | ---: | ---: | ---: | ---: | ---: | ---: |", *rows, ""]
    rows = []
    for version in ("v2", "v3"):
        path = out / f"cadence-{version}.json"
        if path.exists():
            for tool, result in json.loads(path.read_text())["results"].items():
                a = result["all"]
                if a["predicted"]:  # learned methods predict nothing without `learned-models`
                    rows.append(f"| Cadence {version}, {tool} | {a['correct']}/{a['gold']} | F1 {a['f1']:.4f} |")
    if (out / "local-key.json").exists():
        for tool, result in json.loads((out / "local-key.json").read_text())["results"].items():
            a = result["all"]
            rows.append(f"| Local key, {tool} | {a['exact']}/{a['positions']} | {a['exact'] / a['positions']:.1%} |")
    if (out / "harmony.json").exists():
        for tool, result in json.loads((out / "harmony.json").read_text())["summary"]["ALL"]["systems"].items():
            s = result["share"]
            rows.append(f"| Harmony, {tool} | root / root+type / key / all | "
                        f"{s['root']:.1%} / {s['root+type']:.1%} / {s['key']:.1%} / {s['all']:.1%} |")
    if rows:
        lines += ["## Analysis", "", "| Task and tool | Count | Score |", "| --- | --- | --- |", *rows, ""]
    (out / "summary.md").write_text("\n".join(lines), encoding="utf-8")


if __name__ == "__main__":
    sys.exit(main())
