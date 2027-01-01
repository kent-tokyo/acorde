#!/usr/bin/env python3
"""Measure note reading on a fixed sample of the Muse OMR Benchmark (CC0).

Scores are the `--count` file numbers with the lowest SHA-256 of `SEED:number`, so the
sample can be rebuilt. Pages are rasterized 2480 px wide with pdftoppm and read with the
`omr_bench` example of this checkout. A score with a page taller than 12,000 px is left
out and listed.

    python3 -B scripts/bench_omr.py WORK [--count 40] [--seed acorde-omr-eval-v1]

Measure this set as it is; do not inspect its errors or tune on it. Use another seed for
development.
"""

import argparse
import hashlib
import json
import struct
import subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
BASE = ("https://huggingface.co/datasets/musegroup/omr_benchmark/resolve/"
        "e27f6a8634e80ad0997af8a806c8dc00e45c4a07")
MAX_HEIGHT = 12_000


def download(relative: str, target: Path) -> None:
    if target.exists():
        return
    partial = target.with_suffix(target.suffix + ".part")
    subprocess.run(["curl", "-fsSL", "--retry", "5", "-o", str(partial), f"{BASE}/{relative}"], check=True)
    partial.rename(target)


def select(ids: list[str], seed: str, count: int) -> list[str]:
    return sorted(ids, key=lambda i: hashlib.sha256(f"{seed}:{i}".encode()).hexdigest())[:count]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("work_dir", type=Path)
    parser.add_argument("--count", type=int, default=40)
    parser.add_argument("--seed", default="acorde-omr-eval-v1")
    parser.add_argument("--binary", type=Path, help="a prebuilt omr_bench to measure instead")
    args = parser.parse_args(argv)
    work = args.work_dir.resolve()
    pdfs, scores, pages = work / "pdf", work / "mscz", work / f"pages-{args.seed}-{args.count}"
    for directory in (pdfs, scores, pages):
        directory.mkdir(parents=True, exist_ok=True)
    listing = work / "benchmark_dataset.json"
    download("benchmark_dataset.json", listing)
    dataset = json.loads(listing.read_text())
    kept, too_tall = [], []
    for number in select(sorted(dataset), args.seed, args.count):
        entry = dataset[number]
        pdf = pdfs / f"score_file_{number}.pdf"
        download(entry["pdf_image"], pdf)
        download(entry["score"], scores / f"score_file_{number}.mscz")
        if not list(pages.glob(f"{number}-*.png")):
            subprocess.run(["pdftoppm", "-png", "-scale-to-x", "2480", "-scale-to-y", "-1",
                            str(pdf), str(pages / number)], check=True)
        # PNG stores the height in bytes 20..24.
        heights = [struct.unpack(">I", p.read_bytes()[20:24])[0] for p in pages.glob(f"{number}-*.png")]
        (too_tall if max(heights) > MAX_HEIGHT else kept).append(number)
    binary = args.binary
    if binary is None:
        subprocess.run(["cargo", "build", "--release", "--locked", "-p", "acorde-omr", "--example", "omr_bench"],
                       cwd=REPO, check=True)
        binary = REPO / "target/release/examples/omr_bench"
    print(f"seed {args.seed}: {len(kept)} scores, left out as too tall: {too_tall}", flush=True)
    subprocess.run([str(binary), str(pages), str(scores), *kept], check=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
