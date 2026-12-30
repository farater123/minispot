#!/usr/bin/env bash
# Build (if needed) and install minispot for the current user.
#
# Usage: scripts/install.sh [--prefix DIR] [--skip-build]
# Default prefix: ~/.local  (binaries -> PREFIX/bin, desktop entry ->
# PREFIX/share/applications, icon -> PREFIX/share/icons/hicolor/256x256/apps).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ -x "$SCRIPT_DIR/minispot-player" ] && [ -x "$SCRIPT_DIR/minispot-sync" ]; then
  ROOT="$SCRIPT_DIR"
else
  ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
fi
PREFIX="${PREFIX:-$HOME/.local}"
SKIP_BUILD=0
while [ $# -gt 0 ]; do
  case "$1" in
    --prefix)
      PREFIX="${2:?--prefix needs a directory}"
      shift 2
      ;;
    --prefix=*)
      PREFIX="${1#*=}"
      shift
      ;;
    --skip-build)
      SKIP_BUILD=1
      shift
      ;;
    -h|--help)
      sed -n '2,7p' "$0"
      exit 0
      ;;
    *)
      echo "install.sh: unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

cd "$ROOT"
# Two layouts are supported: a source checkout (build if needed) and an
# unpacked release tarball with prebuilt minispot-player/minispot-sync.
if [ -x "$ROOT/minispot-player" ] && [ -x "$ROOT/minispot-sync" ]; then
  PLAYER="$ROOT/minispot-player"
  SYNC="$ROOT/minispot-sync"
else
  if [ "$SKIP_BUILD" -eq 0 ]; then
    cargo build --release -p minispot-player -p minispot-sync
  fi
  PLAYER="$ROOT/target/release/player"
  SYNC="$ROOT/target/release/sync"
  [ -x "$PLAYER" ] || { echo "install.sh: $PLAYER not found (build first)" >&2; exit 1; }
  [ -x "$SYNC" ] || { echo "install.sh: $SYNC not found (build first)" >&2; exit 1; }
fi

BIN_DIR="$PREFIX/bin"
APP_DIR="$PREFIX/share/applications"
ICON_DIR="$PREFIX/share/icons/hicolor/256x256/apps"
DOC_DIR="$PREFIX/share/doc/minispot"
install -d "$BIN_DIR" "$APP_DIR" "$ICON_DIR" "$DOC_DIR"
install -m 755 "$PLAYER" "$BIN_DIR/minispot-player"
install -m 755 "$SYNC" "$BIN_DIR/minispot-sync"
if [ -f "$ROOT/assets/icon.png" ]; then
  install -m 644 "$ROOT/assets/icon.png" "$ICON_DIR/minispot.png"
elif [ -f "$ROOT/icon.png" ]; then
  install -m 644 "$ROOT/icon.png" "$ICON_DIR/minispot.png"
fi
for doc in README.md README.en.md PRIVACY.md DISCLAIMER.md FAQ.md CHANGELOG.md LICENSE config.example.toml; do
  [ -f "$ROOT/$doc" ] && install -m 644 "$ROOT/$doc" "$DOC_DIR/$doc"
done

cat > "$APP_DIR/minispot.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=minispot
Comment=Offline music player for a local library
Exec=$BIN_DIR/minispot-player
Icon=minispot
Terminal=false
Categories=AudioVideo;Audio;Player;
StartupWMClass=minispot
DESKTOP
chmod 644 "$APP_DIR/minispot.desktop"

echo "minispot installed:"
echo "  $BIN_DIR/minispot-player"
echo "  $BIN_DIR/minispot-sync"
echo "  $APP_DIR/minispot.desktop"
echo "Run: minispot-player --library \"\$HOME/Music/minispot\""
