#!/usr/bin/env python3
"""Build crates/soundfont/assets/reeds.bin from the TinySOL accordion recordings.

TinySOL (https://zenodo.org/records/3685367, CC BY 4.0) holds single-reed notes of a concert
accordion. For every third key and two dynamics this picks the take whose tone fits its
neighbours, cleans the noise between the harmonics, evens level and tone, finds a loop of whole
periods and encodes it as Ogg Vorbis.

Usage: build_reed_samples.py TINYSOL_DIR OUTPUT   (needs numpy, scipy and ffmpeg/libvorbis)
"""
import csv, glob, os, struct, subprocess, sys, tempfile
import numpy as np
from scipy.signal import resample_poly, stft, istft

SR = 44100
OUT_SR = 32000
KEYS = list(range(28, 110, 3))
LAYERS = ["mf", "ff"]
SECONDS = 2.9
QUALITY = "2"
BANDS = 100 * 2 ** (np.arange(0, 21) / 3)  # third octaves, 100 Hz to 10 kHz


def read(path):
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-f", "f32le", "-ac", "1",
                          "-ar", str(SR), "-"], capture_output=True, check=True).stdout
    return np.frombuffer(raw, "f4").astype(float)


def level(x, seconds=0.02):
    n = int(seconds * SR)
    c = np.cumsum(np.concatenate([[0], x * x]))
    i = np.arange(len(x))
    a, b = np.maximum(i - n // 2, 0), np.minimum(i + n // 2, len(x))
    return np.sqrt((c[b] - c[a]) / (b - a) + 1e-20)


def onset(x):
    env = level(x)
    steady = np.median(env[env > env.max() * 0.25])
    first = np.argmax(env > steady * 0.03)
    full = first + np.argmax(env[first:] > steady * 0.7)
    return first, full


def pitch(x, f0):
    """Fundamental from the strongest harmonics, parabolic-interpolated."""
    n = 1 << 20
    X = np.abs(np.fft.rfft(x * np.hanning(len(x)), n))
    found, weight = [], []
    for h in range(1, 13):
        lo, hi = int(h * f0 * 0.985 * n / SR), int(h * f0 * 1.015 * n / SR)
        if hi >= len(X) - 1:
            break
        i = lo + int(np.argmax(X[lo:hi]))
        a, b, c = np.log(X[i - 1:i + 2] + 1e-20)
        found.append((i + 0.5 * (a - c) / (a - 2 * b + c)) * SR / n / h)
        weight.append(X[i] * h)
    order = np.argsort(found)
    w = np.cumsum(np.array(weight)[order])
    return float(np.array(found)[order][np.searchsorted(w, w[-1] / 2)])


def features(x, f0):
    first, full = onset(x)
    s = x[full + int(0.3 * SR):full + int(2.6 * SR)]
    if len(s) < 2.2 * SR:
        return None
    f = pitch(s, f0)
    X = np.abs(np.fft.rfft(s * np.hanning(len(s)))) ** 2
    fr = np.fft.rfftfreq(len(s), 1 / SR)
    bands = np.array([X[(fr >= b * 2 ** (-1 / 3)) & (fr < b * 2 ** (1 / 3))].sum() for b in BANDS])
    near = np.abs(fr / f - np.round(fr / f)) * f < 12
    noise = X[~near & (fr > 60)].sum() / X[near].sum()
    env = level(s, 0.1)
    return {
        "first": first, "full": full, "f": f,
        "bands": 10 * np.log10(bands / bands.sum() + 1e-6),
        "noise": 10 * np.log10(noise + 1e-12),
        "drift": 20 * np.log10(np.percentile(env, 95) / np.percentile(env, 5)),
        "attack": (full - first) / SR,
    }


def choose(root):
    rows = [r for r in csv.DictReader(open(glob.glob(f"{root}/*metadata.csv")[0] if glob.glob(f"{root}/*metadata.csv") else f"{root}/meta.csv"))
            if "Accordion" in r["Path"]]
    paths = {os.path.basename(p): p for p in glob.glob(f"{root}/**/*.wav", recursive=True)}
    result = {}
    for layer in LAYERS:
        table = []
        for key in KEYS:
            takes = []
            for r in rows:
                if int(r["Pitch ID"]) == key and r["Dynamics"] == layer:
                    x = read(paths[os.path.basename(r["Path"])])
                    f = features(x, 440 * 2 ** ((key - 69) / 12))
                    if f:
                        takes.append({**f, "x": x, "name": os.path.basename(r["Path"]), "key": key})
            if takes:
                table.append(takes)
        # What a take of this register sounds like: the median of the takes around each key.
        for i, takes in enumerate(table):
            around = [t["bands"] for near in table[max(0, i - 2):i + 3] for t in near]
            target = np.median(around, 0)
            for t in takes:
                t["target"] = target
                t["cost"] = (np.sqrt(np.mean((t["bands"] - target).clip(-20, 20) ** 2))
                             + 25 * max(0, t["attack"] - 0.09) + 0.6 * max(0, t["drift"] - 1.5)
                             + 0.15 * max(0, t["noise"] + 35))
        best = [(t["cost"], None) for t in table[0]]
        history = [best]
        for a, b in zip(table, table[1:]):
            step = []
            for t in b:
                costs = [best[j][0] + 0.7 * np.sqrt(np.mean((t["bands"] - p["bands"]).clip(-20, 20) ** 2))
                         for j, p in enumerate(a)]
                j = int(np.argmin(costs))
                step.append((costs[j] + t["cost"], j))
            history.append(step)
            best = step
        j = int(np.argmin([c for c, _ in best]))
        picks = []
        for takes, step in zip(reversed(table), reversed(history)):
            picks.append(takes[j])
            j = step[j][1]
        result[layer] = picks[::-1]
    return result


def process(t):
    x, f = t["x"], t["f"]
    # Very slow speakers start partway into their swell.
    first = max(t["first"], t["full"] - int(0.16 * SR))
    start = max(0, first - int(0.004 * SR))
    t = {**t, "first": first}
    x = x[start:start + int((SECONDS + 0.4) * SR)]
    size, hop = 4096, 512
    fr, tm, Z = stft(x, SR, nperseg=size, noverlap=size - hop)
    # Tone: halfway to the register's median, at most 6 dB.
    lift = ((t["target"] - t["bands"]) * 0.5).clip(-6, 6)
    gain = np.interp(np.log2(np.maximum(fr, 50)), np.log2(BANDS), lift)
    # Noise between the harmonics, once the reed speaks.
    away = np.abs(fr / f - np.round(fr / f)) * f
    keep = np.clip(1 - (away - 22) / 22, 0, 1) if f > 90 else np.ones_like(fr)
    mask = 10 ** (-16 * (1 - keep) / 20)
    mask[fr < f * 0.6] = 0.02
    speak = np.clip((tm - (t["full"] - t["first"]) / SR) / 0.08, 0, 1)
    Z *= 10 ** (gain[:, None] / 20) * (1 - speak[None] * (1 - mask[:, None]))
    y = istft(Z, SR, nperseg=size, noverlap=size - hop)[1][:len(x)]
    # Slow bellows drift would pump in the loop; faster life stays.
    env = level(y, 0.5)
    at = t["full"] - t["first"] + int(0.25 * SR)
    env[:at] = env[at]
    y = y * (np.median(env) / env)
    y = resample_poly(y, 320, 441)
    y[:64] *= np.linspace(0, 1, 64)
    y = y[:int(SECONDS * OUT_SR)]
    # Loop: whole periods, best match over the crossfade.
    fade = int(0.2 * OUT_SR)
    end = len(y) - 200
    period = OUT_SR / f
    tail = y[end - fade:end]
    best = (-9, 0)
    lowest = int(at / SR * OUT_SR) + fade
    for n in range(int(1.0 * OUT_SR / period), int((end - lowest) / period) + 1):
        for d in (-1, 0, 1):
            begin = end - int(round(n * period)) + d
            if begin - fade < 0:
                continue
            head = y[begin - fade:begin]
            r = float((head * tail).sum() / np.sqrt((head ** 2).sum() * (tail ** 2).sum()))
            # Longer loops hide the repetition.
            if r + 0.02 * n * period / OUT_SR > best[0]:
                best = (r + 0.02 * n * period / OUT_SR, begin, r)
    begin, r = best[1], best[2]
    # Bake the crossfade into the end of the loop, keeping the power level whatever the
    # correlation of the two halves.
    ramp = np.linspace(0, np.pi / 2, fade)
    a, b = np.cos(ramp), np.sin(ramp)
    norm = np.sqrt(1 + 2 * a * b * max(r, -0.5))
    y[end - fade:end] = (y[end - fade:end] * a + y[begin - fade:begin] * b) / norm
    y = y[:end + 64]
    y[end:] = y[begin:begin + 64]
    steady = y[begin:end]
    # Equal loudness: K-weighting-like shelf over an RMS.
    X = np.abs(np.fft.rfft(steady)) ** 2
    q = np.fft.rfftfreq(len(steady), 1 / OUT_SR)
    w = (q ** 2 / (q ** 2 + 60 ** 2)) * (1 + 1.5 * q ** 2 / (q ** 2 + 1500 ** 2))
    y = y * 0.09 / np.sqrt((X * w).sum() / len(steady) ** 2 * 2)
    return y, begin, end, r


def encode(y):
    with tempfile.TemporaryDirectory() as d:
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ac", "1", "-ar", str(OUT_SR), "-i", "-",
                        "-c:a", "libvorbis", "-q:a", QUALITY, "-map_metadata", "-1", "-fflags", "+bitexact",
                        "-flags:a", "+bitexact", f"{d}/a.ogg"], input=y.astype("f4").tobytes(), check=True)
        return open(f"{d}/a.ogg", "rb").read()


def main():
    root, output = sys.argv[1:3]
    chosen = choose(root)
    entries, blob = [], b""
    for layer, picks in enumerate(chosen[n] for n in LAYERS):
        for t in picks:
            y, begin, end, r = process(t)
            peak = np.abs(y).max()
            # Headroom is kept per sample; the reader scales it back.
            scale = min(1.0, 0.95 / peak)
            data = encode(y * scale)
            entries.append(struct.pack("<BBHIIIf", t["key"], layer, 0, begin, end, len(data), 1 / scale)
                           + struct.pack("<f", t["f"]))
            blob += data
            print(f'{t["name"]:34} f={t["f"]:7.2f} atk={t["attack"]*1000:4.0f}ms noise={t["noise"]:5.0f} '
                  f'drift={t["drift"]:.1f} cost={t["cost"]:.1f} loop={(end-begin)/OUT_SR:.2f}s r={r:.3f} peak={peak:.2f} {len(data)}B')
    with open(output, "wb") as out:
        out.write(b"REED" + struct.pack("<HHI", 1, len(entries), OUT_SR) + b"".join(entries) + blob)
    print(len(entries), "samples", os.path.getsize(output), "bytes")


main()
