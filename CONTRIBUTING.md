# Contributing

Bug reports, ideas and pull requests are all welcome. [How it works](docs/how-it-works.md) explains the moving parts and where each one lives.

## Run it from source

```bash
git clone https://github.com/Suma-Udd/notefall
cd notefall
python3 -m venv .venv && source .venv/bin/activate   # Windows: .venv\Scripts\activate
pip install -e ".[dev]"
notefall                # the app
notefall song.mid       # the command line
pytest                  # the tests
```

The app needs a Python with tkinter, which the python.org installers and most Linux distros (`python3-tk`) have.

That's the Mac and Linux app. The Windows app is in `rust/`:

```bash
cd rust
cargo run --release -p notefall-app                    # the app
cargo run --release -p notefall-engine -- song.mid     # the command line
cargo test                                             # the tests
```

It needs `ffmpeg` on your PATH, and for recordings `ORT_DYLIB_PATH` pointing at an ONNX Runtime library (1.22 or newer, there's one inside the `onnxruntime` pip package). On Linux you also need `libwebkit2gtk-4.1-dev`.

## Rebuild the demo

```bash
python examples/make_demo.py           # docs/media/demo.mp4, demo-landscape.mp4 and demo.webp
python examples/make_demo.py --quick   # a small fast preview
```

The demo is fully generated: the script writes the MIDI itself and makes its own sound, so there are no mystery files.

## Build the apps

```bash
pip install pyinstaller
python scripts/build_app.py
```

That builds the double-click app for Mac or Linux into `dist/`. On Windows it's `pip install imageio-ffmpeg onnxruntime` and `python scripts/build_windows.py`, with Rust, Visual Studio's C++ tools and Inno Setup 6 installed.

## Releases

1. Bump the version in `pyproject.toml`, `notefall/__init__.py` and `rust/Cargo.toml`, and add a section to [CHANGELOG.md](CHANGELOG.md).
2. Push a tag like `v0.3.0`, or open **Actions → release → Run workflow** and type the tag.

GitHub Actions then builds the Windows, Mac and Linux apps, checks that each one starts, and publishes them on the [releases page](https://github.com/Suma-Udd/notefall/releases).
