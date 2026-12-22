#!/usr/bin/env python3
"""Build the Windows app (the Rust one in rust/) and its installer.

    pip install imageio-ffmpeg onnxruntime
    python scripts/build_windows.py

Leaves NoteFall-<v>-windows-x64-Setup.exe and a portable zip in dist/. Needs
Rust, Visual Studio's C++ tools and Inno Setup 6. ffmpeg.exe and
onnxruntime.dll come out of the two pip packages. CI runs this on every
release, see .github/workflows/release.yml.
"""

import glob
import os
import re
import shutil
import subprocess
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RUST = os.path.join(ROOT, "rust")
DIST = os.path.join(ROOT, "dist")
# Microsoft's small installer for the part of Edge that draws the window. Windows 11 has it already.
WEBVIEW2 = "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
# onnxruntime.dll needs these, and not every computer has them
RUNTIME = ("msvcp140.dll", "msvcp140_1.dll", "vcruntime140.dll", "vcruntime140_1.dll")


def version():
    with open(os.path.join(RUST, "Cargo.toml")) as fh:
        return re.search(r'^version = "(.+)"', fh.read(), re.M).group(1)


def find_iscc():
    found = shutil.which("iscc")
    if found:
        return found
    for base in (os.environ.get("ProgramFiles(x86)"), os.environ.get("ProgramFiles")):
        path = base and os.path.join(base, "Inno Setup 6", "ISCC.exe")
        if path and os.path.exists(path):
            return path
    raise SystemExit("Inno Setup 6 not found. Install it (choco install innosetup) and try again.")


def find_runtime(name):
    """From Visual Studio's folder that's meant for shipping with apps."""
    found = sorted(glob.glob(os.path.join(
        os.environ.get("ProgramFiles", ""), "Microsoft Visual Studio", "*", "*", "VC", "Redist", "MSVC",
        "*", "x64", "Microsoft.VC*.CRT", name)))
    if not found:
        raise SystemExit(name + " not found, is Visual Studio with its C++ tools installed?")
    return found[-1]


def main():
    import imageio_ffmpeg
    import onnxruntime

    env = dict(os.environ, RUSTFLAGS="-C target-feature=+crt-static")
    subprocess.run(["cargo", "build", "--release", "--locked", "-p", "notefall-app"], cwd=RUST, env=env, check=True)

    app = os.path.join(DIST, "NoteFall")
    shutil.rmtree(app, ignore_errors=True)
    os.makedirs(app)
    shutil.copy(os.path.join(RUST, "target", "release", "NoteFall.exe"), app)
    shutil.copy(imageio_ffmpeg.get_ffmpeg_exe(), os.path.join(app, "ffmpeg.exe"))
    shutil.copy(os.path.join(os.path.dirname(onnxruntime.__file__), "capi", "onnxruntime.dll"), app)
    for name in RUNTIME:
        shutil.copy(find_runtime(name), app)

    v = version()
    print("built", shutil.make_archive(os.path.join(DIST, "NoteFall-%s-windows-x64" % v), "zip", DIST, "NoteFall"))

    webview = os.path.join(DIST, "webview2.exe")
    urllib.request.urlretrieve(WEBVIEW2, webview)
    subprocess.run([find_iscc(), "/Q", "/DAppVersion=" + v, "/DSourceDir=" + app, "/DOutputDir=" + DIST,
                    "/DWebView2=" + webview, "/DIconFile=" + os.path.join(RUST, "app", "icons", "icon.ico"),
                    os.path.join(ROOT, "scripts", "installer", "notefall.iss")], check=True)
    os.remove(webview)
    print("built", os.path.join(DIST, "NoteFall-%s-windows-x64-Setup.exe" % v))


if __name__ == "__main__":
    main()
