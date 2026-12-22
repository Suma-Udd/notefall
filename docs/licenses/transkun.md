# Transkun piano model

NoteFall for Windows listens to piano recordings with Transkun, from

> Yujia Yan and Zhiyao Duan, "Scoring Intervals using Non-Hierarchical
> Transformer for Automatic Piano Transcription", ISMIR 2024.
> https://arxiv.org/abs/2404.09466

The checkpoint is the one in the authors' `transkun` 2.0.1 pip package.
NoteFall converts it to ONNX once in CI (`scripts/models/transkun/export.py`)
and publishes that file on this repo's `piano-model-2` release. The note
decoding (`rust/engine/src/listen/transkun.rs`) is ported from the same package,
which is under the MIT licence:

```
MIT License

Copyright (c) 2021 Yujia Yan

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
