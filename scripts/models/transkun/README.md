# The piano model, and how to run it

`export.py` makes `piano-transkun.zip` (58 MB, [download](https://github.com/Suma-Udd/notefall/releases/download/piano-model-2/piano-transkun.zip)), `reference.py` runs it. A port to another language should find the same notes: [test-audio.mp3](https://github.com/Suma-Udd/notefall/releases/download/piano-model-2/test-audio.mp3) should give [test-notes.json](https://github.com/Suma-Udd/notefall/releases/download/piano-model-2/test-notes.json) (`notes` are start, end, pitch, velocity in seconds, `pedals` are down, up, `scores` line up with `notes`).

## What's in the zip

Stored without compression. Both networks are ONNX opset 18, float32, and run on the CPU.

| File | Inputs | Outputs |
| --- | --- | --- |
| `listen.onnx` | `power` 691 × 6 × 2049 | `ctx` 90 × 691 × 256, `q` 90 × 691 × 256, `k` 90 × 691 × 256, `diag` 90 × 691 |
| `touch.onnx` | `start` n × 256, `end` n × 256 | `velocity` n × 128, `refine` n × 4 |
| `info.json` | | `pitches` (what the 90 rows are), `center` and `width` of the learned windows |

The 90 rows are the sustain pedal (-64), the soft pedal (-67, ignored), then keys 21 to 108.

## Steps

1. **Audio**: mono float32 at 44.1 kHz. Put 4 s (176400 samples) of silence in front. Cut into segments of 16 s (705600 samples), a new one every 517 × 1024 samples, the last ones filled up with silence. A segment that is all zeros has no notes, skip the networks.
2. **Frames**: 2048 zeros in front of the segment, then 691 frames of 4096 samples, one every 1024, with zeros after the end. Subtract the mean of all frame values and divide by their standard deviation (n - 1) + 1e-8. This is one mean and one deviation for the whole segment, so loudness doesn't matter.
3. **Windows**: each frame times six windows: a periodic Hann, then for each `center` c and `width` w, `exp(-0.5 * ((x - 4096c) / (2048w))²)`.
4. **Spectrum**: real FFT of each, `|X|² / 4096`. That is `power`. Mel bands and the log are inside the network.
5. **Pick the notes**, per row. A note from frame b to frame e scores `dot(q[e], k[b]) * (e - b)`, a note inside one frame scores `diag[b]`, no note scores 0. `best_intervals` finds the best set that doesn't overlap, from the last frame backwards. Reading the result starts at frame `first`: 172 in the first segment, afterwards the frame where that row's last finished note ended, minus 517, not below 0.
6. **Exact timing and velocity**: for each note feed `ctx` at its first and last frame to `touch`. Velocity is the largest of the 128. `refine[0..2]` move the start and end by part of a frame (through `_bernoulli_mean`, use float64). `refine[2..4] > 0` says whether a note that touches the segment's edge really starts or ends there.
7. **Join the segments** as in `run_model`: when a note overlaps the one before it on the same row, it replaces it if it has a real start, otherwise it makes it longer. Notes without a start or an end are dropped, except that the last note of a row always counts as ended.

## Around the model

Checked on 13 pieces of the MAESTRO test set, 30 s each:

- **Tuning correction** is still needed. 25 cents off is fine (98.6% of note starts right), 40 cents sharp drops to 86%.
- **Loudness correction** isn't needed, see step 2.
- **`key_lengths` must not be used.** This model already gives how long the key was held, and shortening that makes it worse (77% to 72%).
- **Hard to hear**: warn when the median of `scores` is under 2.8. That caught 8 of the 9 clips that fell below 95%, with no false alarms.

## Compared with the model before it

F1 on the same clips, averaged over the 13 pieces. "Before" is NoteFall 0.7 with all of its corrections. "Start + end" needs the end of the note within 50 ms or 20% of its length too.

| Sound | Note starts, before | Note starts, Transkun | Start + end, before | Start + end, Transkun |
| --- | --- | --- | --- | --- |
| Clean | 97.7% | 98.8% | 58.7% | 77.2% |
| Like a TikTok download (small room, compressed twice) | 95.3% | 98.2% | 51.0% | 73.8% |
| Phone in an echoey, noisy room | 75.8% | 93.0% | 32.3% | 60.7% |
| Piano 25 cents sharp | 97.6% | 98.6% | 58.7% | 77.1% |

Speed on the same CPU is close: about 26 s of one core for a 30 s clip, against 18 to 26 s before.

The test pieces weren't used to train either model, but they are from the same recording series as the training music, and the messy versions are made on the computer. Expect less on real clips.
