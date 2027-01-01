#!/usr/bin/env python3
"""Print a Markdown table for one or more `bench_release_print.py` reports.

    python3 -B scripts/summarize_release_print.py REPORT.json...
"""

import json
import statistics
import sys


def summarize(report: dict) -> dict:
    scores: dict[str, dict] = {}
    for row in report["results"]:
        scores.setdefault(row["score"], {})[row["engine"]] = row
    both = [s for s in scores.values() if {"acorde", "verovio"} <= s.keys()]

    def total(engine, key):
        return sum(s[engine][key] for s in both)

    def memory(engine):
        return statistics.median(s[engine]["process_max_rss_kib"] for s in both) / 1024

    return {
        "tag": report["tag"], "inputs": len(both),
        "acorde_ms": total("acorde", "median_ms"), "verovio_ms": total("verovio", "median_ms"),
        "median_ratio": statistics.median(s["acorde"]["median_ms"] / s["verovio"]["median_ms"] for s in both),
        "faster": sum(s["acorde"]["median_ms"] < s["verovio"]["median_ms"] for s in both),
        "acorde_mib": memory("acorde"), "verovio_mib": memory("verovio"),
        "acorde_pages": total("acorde", "pages"), "verovio_pages": total("verovio", "pages"),
    }


def main() -> None:
    print("| Release | Inputs | Total ms: Acorde / Verovio | Total ratio | Median ratio | "
          "Acorde faster on | Median peak MiB | Pages |")
    print("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
    for path in sys.argv[1:]:
        with open(path, encoding="utf-8") as handle:
            s = summarize(json.load(handle))
        print(f"| {s['tag']} | {s['inputs']} | {s['acorde_ms']:.0f} / {s['verovio_ms']:.0f} "
              f"| {s['acorde_ms'] / s['verovio_ms']:.2f} | {s['median_ratio']:.2f} | {s['faster']} "
              f"| {s['acorde_mib']:.0f} / {s['verovio_mib']:.0f} | {s['acorde_pages']} / {s['verovio_pages']} |")


if __name__ == "__main__":
    main()
