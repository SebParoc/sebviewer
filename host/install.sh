#!/usr/bin/env bash
# Installs (or updates) sebviewer-host as ~/.local/bin/sebviewer-host.  Usage:
#   curl -fsSL https://github.com/SebParoc/sebviewer/releases/latest/download/install-host.sh | bash
# Set SEBVIEWER_VERSION=0.9.0 to pin a version (0.9.0 or newer).
set -euo pipefail

REPO="${SEBVIEWER_REPO:-SebParoc/sebviewer}"
BIN="$HOME/.local/bin"
EXE="$BIN/sebviewer-host"
OLD="${SEBVIEWER_DIR:-$HOME/.local/share/sebviewer}/venv"   # the Python host, up to 0.8
UNIT="$HOME/.config/systemd/user/sebviewer-host.service"

say() { printf '\033[1;36m%s\033[0m\n' "$*"; }
die() { printf '\033[1;31m%s\033[0m\n' "$*" >&2; exit 1; }

ARCH=$(uname -m)
case "$ARCH" in x86_64|aarch64) ;; *) die "no build for $ARCH; build it from source: cargo install --path host" ;; esac
if [ -n "${SEBVIEWER_VERSION:-}" ]; then
  URL="https://github.com/$REPO/releases/download/v$SEBVIEWER_VERSION"
else
  URL="https://github.com/$REPO/releases/latest/download"
fi
FILE="sebviewer-host-linux-$ARCH"

mkdir -p "$BIN"
TMP=$(mktemp -d "$BIN/.sebviewer.XXXXXX")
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
say "Installed sebviewer-host $OUT"

# Autostart that still points to the Python host
if [ -f "$UNIT" ] && grep -qF "$OLD/bin/sebviewer-host" "$UNIT"; then
  sed -i "s|$OLD/bin/sebviewer-host|$EXE|" "$UNIT"
  systemctl --user daemon-reload || true
  say "Autostart now uses the new host"
fi
if systemctl --user is-active --quiet sebviewer-host.service 2>/dev/null; then
  systemctl --user restart sebviewer-host.service
  say "Restarted the running service"
fi
if [ -f "$OLD/pyvenv.cfg" ]; then
  rm -rf "${OLD:?}"
  say "Removed the old Python host (your PIN and settings stay)"
fi

mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/sebviewer-host.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=SebViewer Host
Comment=Control this PC from the SebViewer Android app
Exec=$EXE
Terminal=true
Categories=Network;RemoteAccess;
DESKTOP

case ":$PATH:" in *":$BIN:"*) ;; *) say "Note: add $BIN to your PATH";; esac
say "Done. Start it with:  sebviewer-host"
say "Autostart at login:   sebviewer-host --install-service"
