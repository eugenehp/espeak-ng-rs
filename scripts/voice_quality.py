#!/usr/bin/env python3
"""Compare voice settings: intelligibility and a few acoustic measures.

    /opt/homebrew/opt/python@3.14/bin/python3.14 scripts/voice_quality.py \
        [--bin target/release/espeak-ng-rs] [--model base] [--config "name=args" ...]

For each configuration, renders the Harvard sentences below with espeak-ng-rs
and reports:

  wer      word error rate of Whisper's transcript (intelligibility; lower is better)
  hf%      share of energy above 4 kHz (the buzzy top end; lower is softer)
  f0 st    spread of the pitch over voiced frames, in semitones (intonation)
  jitter%  mean frame-to-frame pitch change in voiced runs (steadiness; 0 = machine-steady)
  clip     samples at full scale

These are proxies, not a listening test: they show what a setting does and
that it does not cost intelligibility, not how natural it sounds.
"""
import argparse
import os
import re
import subprocess
import sys
import tempfile
import wave

import numpy as np

SENTENCES = [
    "The birch canoe slid on the smooth planks.",
    "Glue the sheet to the dark blue background.",
    "It's easy to tell the depth of a well.",
    "These days a chicken leg is a rare dish.",
    "Rice is often served in round bowls.",
    "The juice of lemons makes fine punch.",
    "The box was thrown beside the parked truck.",
    "The hogs were fed chopped corn and garbage.",
    "Four hours of steady work faced us.",
    "A large size in stockings is hard to sell.",
    "The boy was there when the sun rose.",
    "A rod is used to catch pink salmon.",
    "The source of the huge river is the clear spring.",
    "Kick the ball straight and follow through.",
    "Help the woman get back to her feet.",
]

CONFIGS = [
    ("default", ""),
    ("natural", "--preset natural"),
    ("clear", "--preset clear"),
    ("warm", "--preset warm"),
    ("female", "--preset female"),
]


def norm(s):
    return re.sub(r"[^a-z0-9' ]", " ", s.lower().replace("’", "'")).split()


def wer(ref, hyp):
    r, h = norm(ref), norm(hyp)
    d = list(range(len(h) + 1))
    for i in range(1, len(r) + 1):
        prev, d[0] = d[0], i
        for j in range(1, len(h) + 1):
            cur = min(d[j] + 1, d[j - 1] + 1, prev + (r[i - 1] != h[j - 1]))
            prev, d[j] = d[j], cur
    return d[len(h)] / max(1, len(r))


def read_wav(path):
    with wave.open(path) as w:
        rate = w.getframerate()
        x = np.frombuffer(w.readframes(w.getnframes()), dtype="<i2").astype(np.float64) / 32768.0
    return x, rate


def hf_share(x, rate, cut=4000.0):
    spec = np.abs(np.fft.rfft(x)) ** 2
    freqs = np.fft.rfftfreq(len(x), 1.0 / rate)
    return spec[freqs >= cut].sum() / max(spec.sum(), 1e-12)


def pitch_track(x, rate, frame=0.04, hop=0.01, lo=60.0, hi=400.0):
    """Autocorrelation pitch per frame; NaN where unvoiced."""
    n, h = int(frame * rate), int(hop * rate)
    lags = np.arange(int(rate / hi), int(rate / lo))
    out = []
    for start in range(0, len(x) - n, h):
        f = x[start:start + n] - x[start:start + n].mean()
        energy = (f * f).sum()
        if energy < 1e-4 * n:
            out.append(np.nan)
            continue
        ac = np.array([(f[:-l] * f[l:]).sum() for l in lags]) / energy
        k = int(np.argmax(ac))
        out.append(rate / lags[k] if ac[k] > 0.5 else np.nan)
    return np.array(out)


def measures(x, rate):
    f0 = pitch_track(x, rate)
    voiced = f0[~np.isnan(f0)]
    st = 12 * np.log2(voiced / np.median(voiced)) if len(voiced) else np.array([0.0])
    # Frame-to-frame change inside voiced runs.
    pairs = [(a, b) for a, b in zip(f0[:-1], f0[1:]) if not (np.isnan(a) or np.isnan(b))]
    jitter = np.mean([abs(b - a) / a for a, b in pairs]) * 100 if pairs else 0.0
    return {
        "hf": hf_share(x, rate) * 100,
        "f0": float(np.std(st)),
        "jitter": float(jitter),
        "clip": int(np.sum(np.abs(x) >= 32767 / 32768.0)),
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default="target/release/espeak-ng-rs")
    ap.add_argument("--voice", default="en-us")
    ap.add_argument("--model", default="base")
    ap.add_argument("--config", action="append", default=[], help='extra "name=args"')
    ap.add_argument("--no-asr", action="store_true")
    args = ap.parse_args()

    configs = CONFIGS + [tuple(c.split("=", 1)) for c in args.config]
    model = None
    if not args.no_asr:
        import whisper

        model = whisper.load_model(args.model)

    print(f"{'config':<22}{'wer':>7}{'hf%':>8}{'f0 st':>8}{'jitter%':>9}{'clip':>6}{'secs':>7}")
    with tempfile.TemporaryDirectory() as tmp:
        for name, extra in configs:
            errs, rows, secs = [], [], 0.0
            for i, text in enumerate(SENTENCES):
                wav = os.path.join(tmp, f"{name}-{i}.wav")
                cmd = [args.bin, "-v", args.voice, *extra.split(), "-w", wav, text]
                subprocess.run(cmd, check=True, stderr=subprocess.DEVNULL)
                x, rate = read_wav(wav)
                secs += len(x) / rate
                rows.append(measures(x, rate))
                if model is not None:
                    hyp = model.transcribe(wav, language="en", fp16=False)["text"]
                    errs.append(wer(text, hyp))
            avg = {k: np.mean([r[k] for r in rows]) for k in rows[0]}
            w = f"{np.mean(errs) * 100:6.1f}%" if errs else "     -"
            print(f"{name:<22}{w:>7}{avg['hf']:8.2f}{avg['f0']:8.2f}{avg['jitter']:9.2f}"
                  f"{int(sum(r['clip'] for r in rows)):6d}{secs:7.1f}")
            sys.stdout.flush()


if __name__ == "__main__":
    main()
