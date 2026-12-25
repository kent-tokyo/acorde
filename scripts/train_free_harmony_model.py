#!/usr/bin/env python3
"""Train the freely licensed harmony model
(crates/analysis/src/harmony_model_free_v1.bin).

The training scores come from build_free_harmony_corpus.py (PDMX public
domain and CC0 scores, and generated progressions); no DCML data is used to
fit any weight. The network reads chords only; its key outputs stay unused.
With --dlc it reports accuracy on the development split of harmony protocol
v2, which is what the settings were chosen on.

Usage: train_free_harmony_model.py ACORDE CORPUS CACHE [--out BIN]
       [--dlc DLC_ROOT] [--unlabelled DIR --teacher BIN]
ACORDE is a build with --features learned-models (for --features-out).
Needs numpy. The same inputs give the same model.
"""
import argparse, json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

import train_dcml_harmony_model as base

PROTOCOL = base.ROOT / "docs/archive/analysis-free-harmony-protocol-v2.json"
PER_PIECE = 320
CONFIDENT = 0.5


def training_piece(job):
    """(inputs, targets) of the labelled slices of one generated MusicXML."""
    acorde, score, cache = job
    out = cache / f"{score.stem}.bin"
    if not out.exists():
        base.dump(acorde, score, out) if score.suffix == ".mscx" else base.subprocess.run(
            [acorde, "analyze-harmony", str(score), "--features-out", str(out)],
            check=False, stderr=base.subprocess.DEVNULL)
    if not out.exists():
        return None
    slices = base.read_dump(out)
    if not len(slices):
        return None
    start = {}
    for s in slices:
        start.setdefault(int(s["measure"]), float(s["offset"] - s["beat"]))
    labels = sorted((start[m] + b, (r, q, i)) for m, b, r, q, i
                    in json.loads(score.with_suffix(".json").read_text()) if m in start)
    if not labels:
        return None
    offsets = np.array([t for t, _ in labels])
    index = np.searchsorted(offsets, slices["offset"] + 1e-4, side="right") - 1
    targets = np.full((len(slices), 5), -1, np.int8)
    for i, j in enumerate(index):
        if j >= 0 and labels[j][1][1] >= 0:
            targets[i, :3] = labels[j][1]
    chosen = np.flatnonzero(targets[:, 1] >= 0)
    if len(chosen) > PER_PIECE:
        chosen = np.sort(np.random.default_rng(len(slices)).choice(chosen, PER_PIECE,
                                                                  replace=False))
    return slices["x"][chosen].astype("f2"), targets[chosen]


def load_model(path):
    """The network of an exported model file."""
    data, at = path.read_bytes(), 5
    net = base.Network(1, [1])
    net.p = []
    for _ in range(data[4]):
        inputs, outputs = base.struct.unpack_from("<HH", data, at)
        at += 4
        scale = np.frombuffer(data, "<f4", outputs, at)
        bias = np.frombuffer(data, "<f4", outputs, at + 4 * outputs)
        at += 8 * outputs
        weights = np.frombuffer(data, np.int8, inputs * outputs, at)
        at += inputs * outputs
        net.p += [(weights.reshape(outputs, inputs) * scale[:, None]).astype("f4").T.copy(),
                  bias.astype("f4").copy()]
    return net


def pseudo_piece(job):
    """(inputs, targets) of an unlabelled score, labelled by the teacher where
    it is confident."""
    acorde, teacher, score, cache, confident = job
    out = cache / f"u_{score.stem}.bin"
    if not out.exists():
        if score.suffix == ".mscx":
            base.dump(acorde, score, out)
        else:
            base.subprocess.run([acorde, "analyze-harmony", str(score), "--features-out",
                                 str(out)], check=False, stderr=base.subprocess.DEVNULL)
    if not out.exists() or out.stat().st_size < 4:
        return None
    slices = base.read_dump(out)
    if not len(slices):
        return None
    x = slices["x"].astype("f4")
    parts = [base.predict(teacher, x[k:k + 1024]) for k in range(0, len(x), 1024)]
    chord = np.concatenate([p[0] for p in parts]).reshape(len(x), -1)
    inversion = np.concatenate([p[1] for p in parts])
    path = base.viterbi(chord * base.weights(slices)[:, None], 1.0)
    rows = np.arange(len(x))
    chosen = np.flatnonzero(np.exp(chord[rows, path]) > confident)
    if len(chosen) > PER_PIECE // 2:
        chosen = np.sort(np.random.default_rng(len(slices)).choice(chosen, PER_PIECE // 2,
                                                                  replace=False))
    targets = np.full((len(chosen), 5), -1, np.int8)
    root, quality = np.divmod(path[chosen], base.Q)
    targets[:, 0], targets[:, 1] = root, quality
    targets[:, 2] = inversion[chosen, root].argmax(1)
    targets[quality >= 9, 2] = -1
    return slices["x"][chosen].astype("f2"), targets


def development(acorde, dlc_root, cache):
    cases = [c for c in json.loads(PROTOCOL.read_text())["cases"] if c["split"] == "development"]

    def one(case):
        corpus, stem = case["id"].split("/")
        out = cache / f"{corpus}__{stem}.bin"
        if not out.exists():
            base.dump(acorde, dlc_root / corpus / "MS3" / f"{stem}.mscx", out)
        if not out.exists():
            return None
        slices = base.read_dump(out)
        start = {}
        for s in slices:
            start.setdefault(int(s["measure"]), float(s["offset"] - s["beat"]))
        labels = base.gold(dlc_root / corpus / "harmonies" / f"{stem}.harmonies.tsv")
        timed = sorted((start[m] + b, label) for (m, b), label in labels.items() if m in start)
        return corpus, slices, None, timed

    with ThreadPoolExecutor(4) as pool:
        return [p for p in pool.map(one, cases) if p is not None]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("acorde")
    parser.add_argument("corpus", type=Path)
    parser.add_argument("cache", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--dlc", type=Path)
    parser.add_argument("--hidden", default="96,64")
    parser.add_argument("--epochs", type=int, default=6)
    parser.add_argument("--only", help="train on files starting with this prefix (p_ or g_)")
    parser.add_argument("--unlabelled", type=Path,
                        help="MSCX or MusicXML scores without labels, for self-training")
    parser.add_argument("--teacher", type=Path, help="model that labels them")
    parser.add_argument("--confident", type=float, default=CONFIDENT,
                        help="teacher probability a pseudo-label needs")
    args = parser.parse_args()
    args.cache.mkdir(parents=True, exist_ok=True)
    scores = sorted(args.corpus.glob("*.musicxml"))
    if args.only:
        scores = [s for s in scores if s.name.startswith(args.only)]
    with ThreadPoolExecutor(4) as pool:
        pieces = [p for p in pool.map(training_piece,
                                      [(args.acorde, s, args.cache) for s in scores]) if p]
    if args.unlabelled:
        teacher = load_model(args.teacher)
        unlabelled = sorted([*args.unlabelled.rglob("*.mscx"),
                             *args.unlabelled.rglob("*.musicxml")])
        with ThreadPoolExecutor(4) as pool:
            pieces += [p for p in pool.map(pseudo_piece, [(args.acorde, teacher, s, args.cache, args.confident)
                                                          for s in unlabelled]) if p]
        print(len(unlabelled), "unlabelled scores", flush=True)
    x = np.concatenate([p[0] for p in pieces])
    y = np.concatenate([p[1] for p in pieces])
    del pieces
    print(len(scores), "scores,", len(x), "training slices", flush=True)
    check = []
    if args.dlc:
        check = development(args.acorde, args.dlc, args.cache)
    net = base.Network(x.shape[1], [int(h) for h in args.hidden.split(",")])

    def log(epoch, seconds):
        line = f"epoch {epoch} ({seconds}s)"
        if check:
            line += " dev root/root+type " + str(
                base.evaluate(net, check[::3], [(0, 0, 1)])[0][:2].round(4))
        print(line, flush=True)

    base.train(net, x, y, args.epochs, log=log)
    if args.out:
        base.export(net, args.out)
        if check:
            for cost in (0, 0.25, 1):
                print("smoothing", cost,
                      base.evaluate(net, check, [(cost, 0, 1)])[0][:2].round(4))


if __name__ == "__main__":
    main()
