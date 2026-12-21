"""Turn the Transkun checkpoint from its pip package into the model zip NoteFall uses.

    pip install transkun==2.0.1 torch torchaudio onnx onnxscript onnxruntime
    python scripts/models/transkun/export.py OUT_DIR [TEST_AUDIO]

Runs in CI (the piano-model-2 workflow), so NoteFall never needs PyTorch.
OUT_DIR gets piano-transkun.zip with listen.onnx, touch.onnx, info.json and
Transkun's licence. With TEST_AUDIO, the notes that reference.py finds are
checked against the ones from the original PyTorch code, and written to
test-notes.json as the expected answer for any other port.
"""

import importlib.metadata
import json
import math
import os
import sys
import zipfile

import numpy as np
import torch
import torch.nn.functional as F

# Transkun uses torch.jit.script only for speed, and newer PyTorch dropped it
torch.jit.script = getattr(torch.jit, "script", lambda f: f)

import transkun  # noqa: E402
from transkun.ModelTransformer import Config, TransKun  # noqa: E402

import reference  # noqa: E402

# the exporter only takes 4-D attention, and we run one segment at a time,
# so the batch axis can be dropped around it
_attention = F.scaled_dot_product_attention


def _attention_one(q, k, v):
    return _attention(q[0], k[0], v[0])[None]


def load():
    folder = os.path.join(os.path.dirname(transkun.__file__), "pretrained")
    conf = Config()
    with open(os.path.join(folder, "2.0.conf")) as fh:
        conf.__dict__.update(json.load(fh)["Model"]["config"])
    model = TransKun(conf)
    ckpt = torch.load(os.path.join(folder, "2.0.pt"), map_location="cpu", weights_only=False)
    model.load_state_dict(ckpt.get("best_state_dict", ckpt.get("state_dict")))
    model.backbone.useGradientCheckpoint = False
    return model.eval()


class Listen(torch.nn.Module):
    """Power spectra of one segment -> features, note scores as two factors, and
    the score of a note inside a single frame."""

    def __init__(self, model):
        super().__init__()
        self.backbone = model.backbone
        self.map = model.scorer.map
        self.register_buffer("mel", model.framewiseFeatureExtractor.freq2mels.clone())
        self.register_buffer("keys", torch.tensor(model.targetMIDIPitch))

    def forward(self, power):
        eps = 1e-5
        mel = torch.matmul(power, self.mel).transpose(-1, -2)
        mel = ((mel + eps).log() - math.log(eps)) / -math.log(eps)
        ctx = self.backbone(mel[None], outputIndices=self.keys)[0]
        y = self.map(ctx)
        n = (y.shape[-1] - 1) // 2
        return ctx, y[..., :n] / math.sqrt(n), y[..., n:2 * n], y[..., 2 * n]


class Touch(torch.nn.Module):
    """Features at a note's first and last frame -> velocity and exact timing."""

    def __init__(self, model):
        super().__init__()
        self.velocity = model.velocityPredictor
        self.refine = model.refinedOFPredictor

    def forward(self, start, end):
        x = torch.cat([start, end, start * end], -1)
        return self.velocity(x), self.refine(x)


def export(model, out_dir):
    kw = {"opset_version": 18, "dynamo": True, "external_data": False}
    listen, touch = os.path.join(out_dir, "listen.onnx"), os.path.join(out_dir, "touch.onnx")
    F.scaled_dot_product_attention = _attention_one
    torch.onnx.export(Listen(model).eval(), (torch.rand(reference.FRAMES, 6, 2049),), listen,
                      input_names=["power"], output_names=["ctx", "q", "k", "diag"], **kw)
    F.scaled_dot_product_attention = _attention
    n = torch.export.Dim("n", min=1)
    torch.onnx.export(Touch(model).eval(), (torch.randn(7, 256), torch.randn(7, 256)), touch,
                      input_names=["start", "end"], output_names=["velocity", "refine"],
                      dynamic_shapes=({0: n}, {0: n}), **kw)

    learned = model.framewiseFeatureExtractor.spectrogramExtractor.winGen
    info = {"model": "transkun %s, checkpoint 2.0" % importlib.metadata.version("transkun"),
            "sample_rate": reference.SAMPLE_RATE, "hop": reference.HOP, "window": reference.WINDOW,
            "frames": reference.FRAMES, "pitches": model.targetMIDIPitch,
            "center": torch.sigmoid(learned.center).double().tolist(),
            "width": torch.sigmoid(learned.sigma).double().tolist()}
    licence = next(f for f in importlib.metadata.files("transkun") if f.name == "LICENSE")
    path = os.path.join(out_dir, "piano-transkun.zip")
    with zipfile.ZipFile(path, "w", zipfile.ZIP_STORED) as z:
        z.write(listen, "listen.onnx")
        z.write(touch, "touch.onnx")
        z.writestr("info.json", json.dumps(info, indent=1))
        z.write(str(licence.locate()), "LICENSE.txt")
    print("wrote", path, os.path.getsize(path) // 1_000_000, "MB")
    return path


def check(model, path, test, out_dir):
    audio = reference.load_audio(test)
    notes, pedals, scores = reference.run_model(audio, path)
    theirs = model.transcribe(torch.from_numpy(audio.copy())[:, None], stepInSecond=12,
                              segmentSizeInSecond=16)
    want = sorted((n.pitch, n.start, n.end, n.velocity) for n in theirs if n.pitch > 0)
    got = sorted((n[2], n[0], n[1], n[3]) for n in notes)
    pedal = sorted((n.start, n.end) for n in theirs if n.pitch == reference.PEDAL)
    assert len(got) == len(want) and len(pedal) == len(pedals), (len(got), len(want))
    a, b = np.array(got), np.array(want)
    print("%d notes, %d pedals. Largest difference: %.2f ms, %d in velocity"
          % (len(got), len(pedal), 1000 * np.abs(a[:, 1:3] - b[:, 1:3]).max(),
             np.abs(a[:, 3] - b[:, 3]).max()))
    assert np.abs(a[:, 1:3] - b[:, 1:3]).max() < 0.005 and (a[:, 0] == b[:, 0]).all()
    with open(os.path.join(out_dir, "test-notes.json"), "w") as fh:
        json.dump({"notes": notes, "pedals": pedals, "scores": scores}, fh)


def main():
    out_dir = sys.argv[1]
    os.makedirs(out_dir, exist_ok=True)
    torch.set_grad_enabled(False)
    model = load()
    path = export(model, out_dir)
    if len(sys.argv) > 2:
        check(model, path, sys.argv[2], out_dir)


if __name__ == "__main__":
    main()
