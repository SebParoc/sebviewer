#!/usr/bin/env bash
# Installs (or updates) s-viewer-host as ~/.local/bin/s-viewer-host.  Usage:
#   curl -fsSL https://github.com/SebParoc/s-viewer/releases/latest/download/install-host.sh | bash
# Set S_VIEWER_VERSION=0.9.0 to pin a version (0.9.0 or newer).
set -euo pipefail

REPO="${S_VIEWER_REPO:-SebParoc/s-viewer}"
BIN="$HOME/.local/bin"
EXE="$BIN/s-viewer-host"
# Up to 0.10 it was called sebviewer-host, and up to 0.8 it was in Python
WAS="$BIN/sebviewer-host"
OLD="${SEBVIEWER_DIR:-$HOME/.local/share/sebviewer}/venv"
UNITS="$HOME/.config/systemd/user"
APPS="$HOME/.local/share/applications"

say() { printf '\033[1;36m%s\033[0m\n' "$*"; }
die() { printf '\033[1;31m%s\033[0m\n' "$*" >&2; exit 1; }

ARCH=$(uname -m)
case "$ARCH" in x86_64|aarch64) ;; *) die "no build for $ARCH; build it from source: cargo install --path host" ;; esac
if [ -n "${S_VIEWER_VERSION:-}" ]; then
  URL="https://github.com/$REPO/releases/download/v$S_VIEWER_VERSION"
else
  URL="https://github.com/$REPO/releases/latest/download"
fi
FILE="s-viewer-host-linux-$ARCH"

mkdir -p "$BIN"
TMP=$(mktemp -d "$BIN/.s-viewer.XXXXXX")
trap 'rm -rf "${TMP:?}"' EXIT
say "Downloading $FILE"
curl -fsSL -o "$TMP/$FILE" "$URL/$FILE"
curl -fsSL -o "$TMP/$FILE.sha256" "$URL/$FILE.sha256"
(cd "$TMP" && sha256sum --quiet -c "$FILE.sha256") || die "the download is damaged, try again"
chmod 755 "$TMP/$FILE"
if ! OUT=$("$TMP/$FILE" --version 2>&1); then
  printf '%s\n' "$OUT" >&2
  case "$OUT" in
    *libpipewire*) die "PipeWire is missing. Fedora: pipewire-libs, Debian/Ubuntu: libpipewire-0.3-0t64, Arch: libpipewire" ;;
    *GLIBC*) die "this Linux is too old for the ready-made build (it needs Ubuntu 24.04, Debian 13, Fedora 40 or newer)" ;;
    *) die "the program doesn't start on this PC" ;;
  esac
fi
mv -f "$TMP/$FILE" "$EXE"
say "Installed s-viewer-host $OUT"

# The autostart from before, with the options it has
if [ -f "$UNITS/sebviewer-host.service" ]; then
  sed "s|$OLD/bin/sebviewer-host|$EXE|; s|$WAS|$EXE|; s|SebViewer|S-viewer|g" "$UNITS/sebviewer-host.service" > "$UNITS/s-viewer-host.service"
  RUNS=$(systemctl --user is-active sebviewer-host.service 2>/dev/null || true)
  STARTS=$(systemctl --user is-enabled sebviewer-host.service 2>/dev/null || true)
  systemctl --user disable --now sebviewer-host.service 2>/dev/null || true
  rm -f "$UNITS/sebviewer-host.service"
  systemctl --user daemon-reload || true
  [ "$STARTS" != enabled ] || systemctl --user enable s-viewer-host.service 2>/dev/null || true
  [ "$RUNS" != active ] || systemctl --user start s-viewer-host.service || true
  say "Autostart now uses s-viewer-host"
elif systemctl --user is-active --quiet s-viewer-host.service 2>/dev/null; then
  systemctl --user restart s-viewer-host.service
  say "Restarted the running service"
fi
# The old command goes on working, for whatever still calls it: Claude's settings, scripts
if [ -e "$WAS" ] || [ -L "$WAS" ]; then
  ln -sfn s-viewer-host "$WAS"
  rm -f "$APPS/sebviewer-host.desktop"
  say "It was called sebviewer-host; that command still works"
fi
if [ -f "$OLD/pyvenv.cfg" ]; then
  rm -rf "${OLD:?}"
  say "Removed the old Python host (your PIN and settings stay)"
fi

mkdir -p "$APPS"
cat > "$APPS/s-viewer-host.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=S-viewer Host
Comment=Control this PC from the S-viewer Android app
Exec=$EXE
Terminal=true
Categories=Network;RemoteAccess;
DESKTOP

case ":$PATH:" in *":$BIN:"*) ;; *) say "Note: add $BIN to your PATH";; esac
say "Done. Start it with:  s-viewer-host"
say "Autostart at login:   s-viewer-host --install-service"
