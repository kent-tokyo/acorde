#!/usr/bin/env python3
"""Train the harmony model (crates/analysis/src/harmony_model_v1.bin).

Reads the development split of DCML harmony protocol v1, strips <Harmony>
from each MS3 score, dumps the model inputs of every sounding slice with
`acorde analyze-harmony --features-out`, labels each slice with the DCML
label in force there, and fits a two-layer network with numpy. One set of
weights reads all twelve candidate roots (the twelve-class inputs are
rotated to the candidate), so the model is transposition-independent.

With --check it trains without the six corpora in CHECK and prints their
accuracy; without it, on all development corpora.

Usage: train_dcml_harmony_model.py ACORDE DLC_ROOT CACHE (--out BIN | --check)
Needs numpy. The same inputs give the same model.
"""
import argparse, csv, json, re, struct, subprocess, tempfile, time
from concurrent.futures import ThreadPoolExecutor
from fractions import Fraction
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
PROTOCOL = ROOT / "docs/archive/analysis-dcml-harmony-protocol-v1.json"
QUALITIES = ["M", "m", "Mm7", "o", "o7", "mm7", "%7", "MM7", "+", "Ger", "It", "Fr"]
CHECK = ["corelli", "grieg_lyric_pieces", "monteverdi_madrigals", "mozart_piano_sonatas",
         "scarlatti_sonatas", "schubert_winterreise"]
FIFTHS = {"F": -1, "C": 0, "G": 1, "D": 2, "A": 3, "E": 4, "B": 5}
MAJOR = [0, 2, 4, -1, 1, 3, 5]
MINOR = [0, 2, -3, -1, 1, -4, -2]
NUMERALS = ["I", "II", "III", "IV", "V", "VI", "VII"]
Q, INV = len(QUALITIES), 4


def local_key(global_key, local):
    """(tonic fifths, is minor) of a DCML local key such as 'iv/V'."""
    tonic = FIFTHS[global_key[0].upper()] + 7 * (global_key.count("#") - global_key[1:].count("b"))
    minor = global_key[0].islower()
    for numeral in reversed(local.split("/")):
        accidentals, roman = re.fullmatch(r"([#b]*)([IViv]+)", numeral).groups()
        tonic += (MINOR if minor else MAJOR)[NUMERALS.index(roman.upper())]
        tonic += 7 * (accidentals.count("#") - accidentals.count("b"))
        minor = roman.islower()
    return tonic, minor


def inversion(root_tpc, bass_tpc, quality):
    if quality in ("Ger", "It", "Fr"):
        return -1
    # Letter distance from root to bass: third, fifth, seventh.
    return {0: 0, 2: 1, 4: 2, 6: 3}.get((bass_tpc - root_tpc) * 4 % 7, -1)


def gold(path):
    """{(measure, beat): (root pc, quality, inversion, key pc, minor)} in score order."""
    rows = {}
    with open(path, newline="", encoding="utf-8") as handle:
        for row in csv.DictReader(handle, delimiter="\t"):
            position = (int(row["mc"]) - 1, float(Fraction(row["mc_onset"]) * 4))
            if position in rows:
                continue
            if not row.get("localkey") or not row.get("chord_type"):
                continue
            if row["chord_type"] not in QUALITIES or not row["root"] or not row["bass_note"]:
                continue
            try:
                tonic, minor = local_key(row["globalkey"], row["localkey"])
            except (AttributeError, ValueError, KeyError):
                continue
            root, bass = tonic + int(row["root"]), tonic + int(row["bass_note"])
            rows[position] = (root * 7 % 12, QUALITIES.index(row["chord_type"]),
                              inversion(root, bass, row["chord_type"]), tonic * 7 % 12,
                              int(minor))
    return rows


def dump(acorde, score, out):
    with tempfile.TemporaryDirectory() as tmp:
        stripped = Path(tmp) / "score.mscx"
        stripped.write_text(re.sub(r"\s*<Harmony>.*?</Harmony>", "",
                                   score.read_text(encoding="utf-8"), flags=re.S),
                            encoding="utf-8")
        subprocess.run([acorde, "analyze-harmony", str(stripped), "--features-out", str(out)],
                       check=False, stderr=subprocess.DEVNULL)


def read_dump(path):
    data = path.read_bytes()
    width = struct.unpack_from("<I", data)[0]
    record = np.dtype([("measure", "<u4"), ("beat", "<f8"), ("offset", "<f8"),
                       ("duration", "<f8"), ("x", "<f4", (width,))])
    return np.frombuffer(data, record, offset=4)


def load(acorde, dlc_root, cache, split):
    """Per piece: (corpus, slices, targets (n,5; -1 = no label), gold labels)."""
    cache.mkdir(parents=True, exist_ok=True)
    cases = [c for c in json.loads(PROTOCOL.read_text())["cases"] if c["split"] == split]

    def one(case):
        corpus, stem = case["id"].split("/")
        out = cache / f"{corpus}__{stem}.bin"
        if not out.exists():
            dump(acorde, dlc_root / corpus / "MS3" / f"{stem}.mscx", out)
        if not out.exists():
            return None
        slices = read_dump(out)
        labels = gold(dlc_root / corpus / "harmonies" / f"{stem}.harmonies.tsv")
        start = {}
        for s in slices:
            start.setdefault(int(s["measure"]), float(s["offset"] - s["beat"]))
        timed = sorted((start[m] + b, label) for (m, b), label in labels.items() if m in start)
        offsets = np.array([t for t, _ in timed])
        targets = np.full((len(slices), 5), -1, np.int8)
        if len(timed):
            index = np.searchsorted(offsets, slices["offset"] + 1e-4, side="right") - 1
            for i, j in enumerate(index):
                if j >= 0:
                    targets[i] = timed[j][1]
        return corpus, slices, targets, timed

    with ThreadPoolExecutor(4) as pool:
        return [p for p in pool.map(one, cases) if p is not None]


class Network:
    def __init__(self, inputs, hidden, seed=0):
        rng = np.random.default_rng(seed)
        sizes = [inputs, *hidden, Q + INV + 2]
        self.p = []
        for a, b in zip(sizes, sizes[1:]):
            self.p += [(rng.normal(0, (2 / a) ** 0.5, (a, b))).astype("f4"),
                       np.zeros(b, "f4")]
        self.m = [np.zeros_like(p) for p in self.p]
        self.v = [np.zeros_like(p) for p in self.p]
        self.t = 0

    def forward(self, x):
        layers = [x]
        for i in range(0, len(self.p) - 2, 2):
            layers.append(np.maximum(layers[-1] @ self.p[i] + self.p[i + 1], 0))
        return layers, layers[-1] @ self.p[-2] + self.p[-1]

    def step(self, layers, delta, rate, decay):
        grads = [None] * len(self.p)
        for i in range(len(self.p) - 2, -1, -2):
            grads[i] = layers[i // 2].T @ delta
            grads[i + 1] = delta.sum(0)
            if i:
                delta = (delta @ self.p[i].T) * (layers[i // 2] > 0)
        self.t += 1
        for i, (p, g) in enumerate(zip(self.p, grads)):
            if p.ndim == 2:
                p *= 1 - rate * decay
            self.m[i] += 0.1 * (g - self.m[i])
            self.v[i] += 0.001 * (g * g - self.v[i])
            p -= (rate * (self.m[i] / (1 - 0.9**self.t))
                  / (np.sqrt(self.v[i] / (1 - 0.999**self.t)) + 1e-8)).astype("f4")


def rows_of(width):
    return (width - 8) // 12


def rotations(x):
    """(n, width) -> (n*12, width): each candidate root moved to class 0."""
    n, width = x.shape
    rows = rows_of(width)
    index = (np.arange(12)[:, None] + np.arange(12)[None]) % 12
    turned = x[:, : rows * 12].reshape(n, rows, 12)[:, :, index].transpose(0, 2, 1, 3)
    scalars = np.repeat(x[:, None, rows * 12:], 12, axis=1)
    return np.concatenate([turned.reshape(n, 12, rows * 12), scalars], axis=2).reshape(n * 12, width)


def softmax(a):
    a = a - a.max(1, keepdims=True)
    np.exp(a, out=a)
    a /= a.sum(1, keepdims=True)
    return a


def predict(net, x):
    """Log probabilities: chords (n,12,Q), inversions (n,12,INV), keys (n,12,2)."""
    n = len(x)
    _, out = net.forward(rotations(x))
    out = out.reshape(n, 12, Q + INV + 2)
    chord = np.log(softmax(out[:, :, :Q].reshape(n, 12 * Q).copy()) + 1e-9).reshape(n, 12, Q)
    inv = np.log(softmax(out[:, :, Q:Q + INV].reshape(n * 12, INV).copy()) + 1e-9)
    key = np.log(softmax(out[:, :, Q + INV:].reshape(n, 24).copy()) + 1e-9).reshape(n, 12, 2)
    return chord, inv.reshape(n, 12, INV), key


def train(net, x, targets, epochs, batch=256, rate=2e-3, decay=1e-2, log=None):
    rng = np.random.default_rng(1)
    order = np.arange(len(x))
    started = time.time()
    steps = epochs * (len(x) // batch)
    done = 0
    for epoch in range(epochs):
        rng.shuffle(order)
        for k in range(0, len(x) - batch + 1, batch):
            j = order[k:k + batch]
            y = targets[j].astype(int)
            layers, out = net.forward(rotations(x[j].astype("f4")))
            out = out.reshape(batch, 12, Q + INV + 2)
            delta = np.zeros_like(out)
            arange = np.arange(batch)
            chord = softmax(out[:, :, :Q].reshape(batch, 12 * Q).copy())
            chord[arange, y[:, 0] * Q + y[:, 1]] -= 1
            delta[:, :, :Q] = chord.reshape(batch, 12, Q)
            has = np.flatnonzero(y[:, 2] >= 0)
            inv = softmax(out[has, y[has, 0], Q:Q + INV].copy())
            inv[np.arange(len(has)), y[has, 2]] -= 1
            delta[has, y[has, 0], Q:Q + INV] = inv * 0.3
            keyed = np.flatnonzero(y[:, 3] >= 0)  # some corpora label no keys
            if len(keyed):
                key = softmax(out[keyed, :, Q + INV:].reshape(len(keyed), 24).copy())
                key[np.arange(len(keyed)), y[keyed, 3] * 2 + y[keyed, 4]] -= 1
                delta[keyed, :, Q + INV:] = key.reshape(len(keyed), 12, 2)
            now = rate * min(1.0, (done + 1) / 200) * (1 - done / steps)
            net.step(layers, delta.reshape(batch * 12, -1) / batch, now, decay)
            done += 1
        if log:
            log(epoch, round(time.time() - started))


def export(net, path):
    """"AHM1", layer count, then per layer: inputs, outputs (u16), one f32
    scale and bias per output, and the weights as i8 rows per output."""
    layers = len(net.p) // 2
    data = bytearray(b"AHM1") + struct.pack("<B", layers)
    for i in range(layers):
        w, b = net.p[2 * i].T, net.p[2 * i + 1]
        scale = np.abs(w).max(1) / 127
        scale[scale == 0] = 1
        q = np.clip(np.rint(w / scale[:, None]), -127, 127).astype(np.int8)
        data += struct.pack("<HH", w.shape[1], w.shape[0])
        data += scale.astype("<f4").tobytes() + b.astype("<f4").tobytes() + q.tobytes()
        net.p[2 * i] = (q * scale[:, None]).astype("f4").T.copy()
    path.write_bytes(data)


def viterbi(scores, change):
    """Best path through (n, states) log scores with a flat change cost."""
    n, states = scores.shape
    total = scores[0].copy()
    back = np.zeros((n, states), np.int16)
    stay = np.arange(states, dtype=np.int16)
    for i in range(1, n):
        best = int(total.argmax())
        jump = total[best] - change
        keep = total >= jump
        back[i] = np.where(keep, stay, best)
        total = np.where(keep, total, jump) + scores[i]
    path = np.zeros(n, np.int32)
    path[-1] = total.argmax()
    for i in range(n - 1, 0, -1):
        path[i - 1] = back[i, path[i]]
    return path


def weights(slices):
    return np.sqrt(np.clip(slices["duration"], 0.05, 4.0))


def evaluate(net, pieces, settings):
    """Accuracy on gold labels for each (chord_cost, key_cost, key_weight)."""
    totals = np.zeros((len(settings), 4))
    for _, slices, _, timed in pieces:
        if not timed:
            continue
        x = slices["x"].astype("f4")
        parts = [predict(net, x[k:k + 2048]) for k in range(0, len(x), 2048)]
        chord = np.concatenate([p[0] for p in parts]).reshape(len(x), -1)
        key = np.concatenate([p[2] for p in parts]).reshape(len(x), -1)
        w = weights(slices)[:, None]
        offsets = slices["offset"]
        at = np.searchsorted(offsets, np.array([t for t, _ in timed]) + 1e-4, side="right") - 1
        gold_labels = np.array([g for _, g in timed])
        for i, (chord_cost, key_cost, key_weight) in enumerate(settings):
            c = viterbi(chord * w, chord_cost)[np.maximum(at, 0)]
            k = viterbi(key * w * key_weight, key_cost)[np.maximum(at, 0)]
            root = c // Q == gold_labels[:, 0]
            both = root & (c % Q == gold_labels[:, 1])
            keyed = (k // 2 == gold_labels[:, 3]) & (k % 2 == gold_labels[:, 4])
            totals[i] += [len(timed), root.sum(), both.sum(), keyed.sum()]
    return totals[:, 1:] / totals[:, :1]




def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("acorde")
    parser.add_argument("dlc_root", type=Path)
    parser.add_argument("cache", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--hidden", default="96,64")
    parser.add_argument("--epochs", type=int, default=5)
    args = parser.parse_args()
    pieces = load(args.acorde, args.dlc_root, args.cache, "development")
    fit = [p for p in pieces if not (args.check and p[0] in CHECK)]
    x = np.concatenate([p[1]["x"][p[2][:, 0] >= 0].astype("f2") for p in fit])
    y = np.concatenate([p[2][p[2][:, 0] >= 0] for p in fit])
    print(len(pieces), "pieces,", len(x), "training slices", flush=True)
    hidden = [int(h) for h in args.hidden.split(",")]
    net = Network(x.shape[1], hidden)
    check = [p for p in pieces if p[0] in CHECK]

    def log(epoch, seconds):
        line = f"epoch {epoch} ({seconds}s)"
        if args.check:
            line += " check root/root+type/key " + str(evaluate(net, check[::4], [(0, 0, 1)])[0].round(4))
        print(line, flush=True)

    train(net, x, y, args.epochs, log=log)
    if args.out:
        export(net, args.out)
    if args.check:
        export(net, args.cache / "check.bin")
        settings = [(c, k, 1) for c in (0, 0.25) for k in (0, 1, 2, 4, 8)]
        for setting, result in zip(settings, evaluate(net, check, settings)):
            print(setting, result.round(4))


if __name__ == "__main__":
    main()
