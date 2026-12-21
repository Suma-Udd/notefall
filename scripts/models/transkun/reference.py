"""Piano recordings to notes with a model made only for piano.

This is Transkun, "Scoring Intervals using Non-Hierarchical Transformer for
Automatic Piano Transcription" (Yujia Yan and Zhiyao Duan, ISMIR 2024, MIT
licence). Instead of guessing frame by frame it scores whole notes, every
possible start with every possible end, and picks the best set of them. The
checkpoint was trained on how long the keys were really held (not on how long
the notes ring with the pedal), so the lengths come out right by themselves.
It also hears the sustain pedal and how hard each key was hit.

The network was exported once to ONNX (export.py next to this file, run by
the piano-model-2 workflow), so it runs on onnxruntime like everything
else here and PyTorch is never needed. The code below is a numpy port of
Transkun's own transcribe(), and finds the same notes.

The model is one zip of about 58 MB with two networks in it: "listen" turns the
sound into a description of every key at every moment, "touch" reads the exact
timing and the velocity of each note that was picked.

This is the reference for the Rust app, which has to find the same notes. See
README.md next to this file for the shapes and the steps in words.

    python scripts/models/transkun/reference.py MODEL.zip AUDIO OUT.json
"""

import json
import subprocess
import sys
import zipfile

import numpy as np

SAMPLE_RATE = 44100
HOP = 1024
WINDOW = 4096
FRAMES = 691            # one 16 s segment
SEGMENT = 16 * SAMPLE_RATE
STEP = 517 * HOP        # about 12 s, so the segments overlap by 4 s
LEAD = SEGMENT - 12 * SAMPLE_RATE   # 4 s of silence put in front, so the start gets an overlap too
PEDAL = -64             # the network's "pitches" for the pedals, before the 88 keys


# running the network ---------------------------------------------------------

def _session(data):
    import onnxruntime as ort

    opts = ort.SessionOptions()
    opts.log_severity_level = 3
    return ort.InferenceSession(data, sess_options=opts, providers=["CPUExecutionProvider"])


def load_model(path):
    """(listen session, touch session, info dict) out of the model zip."""
    with zipfile.ZipFile(path) as z:
        return (_session(z.read("listen.onnx")), _session(z.read("touch.onnx")),
                json.loads(z.read("info.json")))


def _windows(info):
    """The six windows each frame is looked at through: a Hann window and five
    Gaussian ones whose place and width the network learned."""
    x = np.arange(WINDOW)
    hann = 0.5 - 0.5 * np.cos(2 * np.pi * x / WINDOW)
    rows = [hann] + [np.exp(-0.5 * ((x - WINDOW * c) / (w * WINDOW / 2)) ** 2)
                     for c, w in zip(info["center"], info["width"])]
    return np.array(rows, np.float32)


def power_spectra(segment, windows):
    """One segment of audio -> (FRAMES, 6, bins) power, evened out in loudness."""
    x = np.zeros((FRAMES - 1) * HOP + WINDOW, np.float32)
    x[WINDOW // 2:WINDOW // 2 + len(segment)] = segment
    frames = np.lib.stride_tricks.sliding_window_view(x, WINDOW)[::HOP]
    frames = (frames - frames.mean()) / (frames.std(ddof=1) + 1e-8)
    spec = np.fft.rfft(frames[:, None] * windows, axis=-1)
    return ((spec.real ** 2 + spec.imag ** 2) / WINDOW).astype(np.float32)


# picking the notes (port of transkun's NeuralSemiCRFInterval and transcribe) --

def best_intervals(q, k, diag, first):
    """The best set of notes for each key, as [(begin frame, end frame, score)].

    A note from frame b to frame e scores q[e] . k[b] * (e - b), a note inside
    a single frame scores diag. Notes of one key can't overlap (one may start
    on the frame where the last one ended). Working from the end backwards,
    the best total from each frame on is either the best from the next frame,
    or a note starting here plus the best from where it ends. `first` is the
    frame to start reading each key from, because the segment before this one
    already settled what came earlier.
    """
    keys, n, _ = q.shape
    out = []
    span = np.arange(n, dtype=np.float32)
    span = span[None] - span[:, None]                 # [begin, end] -> length
    for lo in range(0, keys, 15):                     # a few keys at a time, to save memory
        score = np.matmul(k[lo:lo + 15], q[lo:lo + 15].transpose(0, 2, 1)) * span
        m = len(score)
        rows = np.arange(m)
        one = np.maximum(diag[lo:lo + 15], 0)
        best = np.zeros((m, n), np.float32)
        best[:, -1] = one[:, -1]
        jump = np.full((m, n), -1)
        for b in range(n - 2, -1, -1):
            total = best[:, b + 1:] + score[:, b, b + 1:]
            e = total.argmax(axis=1)
            top = total[rows, e]
            note = top > best[:, b + 1]
            jump[note, b] = e[note] + b + 1
            best[:, b] = np.where(note, top, best[:, b + 1]) + one[:, b]
        for i in range(m):
            b, found = int(first[lo + i]), []
            while b < n:
                if one[i, b] > 0:
                    found.append((b, b, float(one[i, b])))
                e = int(jump[i, b])
                if e < 0:
                    b += 1
                else:
                    found.append((b, e, float(score[i, b, e])))
                    b = e
                if b == n - 1:
                    if one[i, b] > 0:
                        found.append((b, b, float(one[i, b])))
                    break
            out.append(found)
    return out


def _bernoulli_mean(logit):
    """Mean of a continuous Bernoulli distribution, how the network says "where
    exactly between these two frames"."""
    x = np.asarray(logit, np.float64)
    near = np.abs(x) < 1e-2
    safe = np.where(near, 1.0, x)
    return np.where(near, 0.5 + x / 12, 1 / (1 - np.exp(-safe)) - 1 / safe)


def _segment_notes(listen, touch, power, first):
    """Notes in one segment: [[start, end, velocity, has start, has end, score]]
    per key with times in frames, and the frame where each key's last note ended."""
    ctx, q, k, diag = listen.run(None, {"power": power})
    found = best_intervals(q, k, diag, first)
    key = np.array([i for i, f in enumerate(found) for _ in f], int)
    if not len(key):
        return [[] for _ in found], [0] * len(found)
    b = np.array([n[0] for f in found for n in f])
    e = np.array([n[1] for f in found for n in f])
    velocity, refine = touch.run(None, {"start": ctx[key, b], "end": ctx[key, e]})
    velocity = velocity.argmax(axis=1)
    shift = np.clip((_bernoulli_mean(refine[:, :2]) - 0.5) / 0.99, -0.5, 0.5)
    inside = refine[:, 2:] > 0   # did it really start or end here, or is it cut by the segment?

    notes, last, i = [], [], 0
    for f in found:
        mine, prev, settled = [], 0.0, 0
        for bi, ei, score in f:
            start = max(bi + shift[i, 0], prev)
            prev = end = max(ei + shift[i, 1], start + 1e-6)
            has_end = bool(ei < SEGMENT // HOP or inside[i, 1])
            mine.append([start, end, int(velocity[i]), bool(bi > 0 or inside[i, 0]), has_end, score])
            if has_end:
                settled = ei
            i += 1
        notes.append(mine)
        last.append(settled)
    return notes, last


def run_model(audio, path, on_progress=None):
    """44.1 kHz mono audio -> (notes, pedals, scores).

    Notes are (start, end, pitch, velocity) in seconds, pedals (down, up), and
    scores has how strongly the network believed in each note.
    """
    listen, touch, info = load_model(path)
    windows = _windows(info)
    pitches = info["pitches"]
    padded = np.concatenate([np.zeros(LEAD, np.float32), audio])
    starts = range(0, len(padded), STEP)
    first = [LEAD // HOP] * len(pitches)
    events = [[] for _ in pitches]
    for i, s in enumerate(starts):
        seg = padded[s:s + SEGMENT]
        if np.any(seg):
            found, last = _segment_notes(listen, touch, power_spectra(seg, windows), first)
        else:   # digital silence
            found, last = [[] for _ in pitches], [0] * len(pitches)
        first = [max(x - STEP // HOP, 0) for x in last]
        for mine, new in zip(events, found):
            for n in new:
                n[0] = max(n[0] * HOP + s - LEAD, 0) / SAMPLE_RATE
                n[1] = max((n[1] * HOP + s - LEAD) / SAMPLE_RATE, n[0])
                if mine and n[0] < mine[-1][1]:      # heard in the segment before too
                    if n[3]:
                        mine[-1] = n
                    else:                            # the rest of a note that was cut
                        mine[-1][4] = n[4]
                        mine[-1][1] = max(n[1], mine[-1][1])
                elif n[3]:
                    mine.append(n)
        if on_progress:
            on_progress((i + 1) / len(starts))

    notes, pedals = [], []
    for pitch, mine in zip(pitches, events):
        if mine:
            mine[-1][4] = True
        mine = [n for n in mine if n[4]]
        for n, after in zip(mine, mine[1:]):
            n[1] = min(n[1], after[0])
        for start, end, velocity, _, _, score in mine:
            if end <= start:
                continue
            if pitch > 0:
                notes.append(((float(start), float(end), pitch, max(1, velocity)), score))
            elif pitch == PEDAL:
                pedals.append((float(start), float(end)))
    notes.sort(key=lambda n: (n[0][0], n[0][2]))
    return [n for n, _ in notes], pedals, [s for _, s in notes]


def load_audio(path):
    """Any audio or video file as mono float32 at 44.1 kHz, through ffmpeg."""
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-vn", "-ac", "1",
                          "-ar", str(SAMPLE_RATE), "-f", "f32le", "-"],
                         capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.float32)


def main():
    model, audio, out = sys.argv[1:4]
    notes, pedals, scores = run_model(load_audio(audio), model)
    with open(out, "w") as fh:
        json.dump({"notes": notes, "pedals": pedals, "scores": scores}, fh)
    print("%d notes, %d pedal presses" % (len(notes), len(pedals)))


if __name__ == "__main__":
    main()
