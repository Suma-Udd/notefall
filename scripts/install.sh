#!/bin/sh
# NoteFall installer for Mac and Linux.
#
#   curl -LsSf https://raw.githubusercontent.com/Suma-Udd/notefall/main/scripts/install.sh | sh
#
# Downloads the newest NoteFall from the releases page and adds it to your
# apps. No admin rights needed. Run it again to update.
set -e

say() { printf '\033[1;32m==>\033[0m %s\n' "$1"; }
stop() { echo "$1" >&2; exit 1; }

case "$(uname -s)-$(uname -m)" in
Darwin-arm64)  FILE='mac-arm64\.dmg' ;;
Darwin-x86_64) FILE='mac-x64\.dmg' ;;
Linux-x86_64)  FILE='linux-x64\.tar\.gz' ;;
*) stop "Sorry, there's no NoteFall for this computer ($(uname -s) $(uname -m)) yet." ;;
esac

say "Looking for the newest NoteFall"
URL="$(curl -fsSL https://api.github.com/repos/Suma-Udd/notefall/releases/latest |
    grep -o "https://[^\"]*/releases/download/[^\"]*$FILE" | head -n 1)" || true
[ -n "$URL" ] || stop "Couldn't find the download. Are you online?"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
say "Downloading ${URL##*/}"
curl -fL --progress-bar -o "$TMP/download" "$URL"

BIN="$HOME/.local/bin"
mkdir -p "$BIN"
# older versions of this script installed NoteFall with uv
if command -v uv >/dev/null 2>&1; then uv tool uninstall notefall >/dev/null 2>&1 || true; fi

say "Installing NoteFall"
if [ "$(uname -s)" = Darwin ]; then
    APPS="$HOME/Applications"
    mkdir -p "$APPS" "$TMP/image"
    hdiutil attach -quiet -nobrowse -readonly -mountpoint "$TMP/image" "$TMP/download"
    rm -rf "$APPS/NoteFall.app"
    ditto "$TMP/image/NoteFall.app" "$APPS/NoteFall.app" || { hdiutil detach -quiet "$TMP/image"; exit 1; }
    hdiutil detach -quiet "$TMP/image"
    ln -sf "$APPS/NoteFall.app/Contents/MacOS/NoteFall" "$BIN/notefall"
else
    DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
    APP="$DATA/notefall-app"
    tar -xzf "$TMP/download" -C "$TMP"
    rm -rf "$APP"
    mkdir -p "$DATA/applications" "$DATA/icons"
    mv "$TMP/NoteFall" "$APP"
    rm -f "$BIN/notefall"
    # the system's own ffmpeg can clash with the libraries NoteFall brings, so use the one inside
    cat > "$BIN/notefall" <<SH
#!/bin/sh
for f in "$APP"/_internal/imageio_ffmpeg/binaries/ffmpeg-linux*; do export NOTEFALL_FFMPEG="\$f"; done
exec "$APP/NoteFall" "\$@"
SH
    chmod +x "$BIN/notefall"
    curl -fsSL -o "$DATA/icons/notefall.png" https://raw.githubusercontent.com/Suma-Udd/notefall/main/docs/media/logo.png || true
    cat > "$DATA/applications/notefall.desktop" <<DT
[Desktop Entry]
Type=Application
Name=NoteFall
Comment=Turn piano music into a falling notes video
Exec="$BIN/notefall"
Icon=$DATA/icons/notefall.png
Categories=AudioVideo;Music;
Terminal=false
DT
fi

say "Done! Open NoteFall from your apps."
