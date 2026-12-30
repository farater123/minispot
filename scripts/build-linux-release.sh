#!/usr/bin/env bash
# Build Linux release artifacts into dist/: a portable tar.gz and a .deb.
# Usage: scripts/build-linux-release.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="${VERSION:-$(awk -F'"' '/^version = /{print $2; exit}' Cargo.toml)}"
ARCH="${ARCH:-amd64}"
DIST="$ROOT/dist"
STAGE="$DIST/minispot-${VERSION}-linux-x86_64"
DOCS=(README.md README.en.md PRIVACY.md DISCLAIMER.md FAQ.md CHANGELOG.md LICENSE config.example.toml)

cargo build --release -p minispot-player -p minispot-sync

rm -rf "$STAGE"
mkdir -p "$STAGE/assets"
install -m 755 target/release/player "$STAGE/minispot-player"
install -m 755 target/release/sync "$STAGE/minispot-sync"
for doc in "${DOCS[@]}"; do
  install -m 644 "$doc" "$STAGE/$doc"
done
install -m 644 assets/icon.png "$STAGE/assets/icon.png"
install -m 755 scripts/install.sh "$STAGE/install.sh"

./scripts/check-release.sh "$STAGE"

TARBALL="$DIST/minispot-${VERSION}-linux-x86_64.tar.gz"
rm -f "$TARBALL"
tar -C "$DIST" -czf "$TARBALL" "minispot-${VERSION}-linux-x86_64"

if command -v dpkg-deb >/dev/null 2>&1; then
  DEBROOT="$DIST/deb/minispot_${VERSION}_${ARCH}"
  rm -rf "$DEBROOT"
  install -d "$DEBROOT/DEBIAN" "$DEBROOT/usr/bin" \
    "$DEBROOT/usr/share/applications" \
    "$DEBROOT/usr/share/icons/hicolor/256x256/apps" \
    "$DEBROOT/usr/share/doc/minispot"
  install -m 755 target/release/player "$DEBROOT/usr/bin/minispot-player"
  install -m 755 target/release/sync "$DEBROOT/usr/bin/minispot-sync"
  install -m 644 assets/icon.png "$DEBROOT/usr/share/icons/hicolor/256x256/apps/minispot.png"
  for doc in "${DOCS[@]}"; do
    install -m 644 "$doc" "$DEBROOT/usr/share/doc/minispot/$doc"
  done
  cat > "$DEBROOT/usr/share/applications/minispot.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=minispot
Comment=Offline music player for a local library
Exec=minispot-player
Icon=minispot
Terminal=false
Categories=AudioVideo;Audio;Player;
StartupWMClass=minispot
DESKTOP
  chmod 644 "$DEBROOT/usr/share/applications/minispot.desktop"
  cat > "$DEBROOT/DEBIAN/control" <<CONTROL
Package: minispot
Version: ${VERSION}
Section: sound
Priority: optional
Architecture: ${ARCH}
Maintainer: minispot contributors <noreply@example.invalid>
Installed-Size: $(du -sk "$DEBROOT/usr" | cut -f1)
Depends: libasound2 (>= 1.0.16) | libasound2t64, libc6 (>= 2.31), libdbus-1-3, libgcc-s1, libgl1, libx11-6, libxcb1, libxkbcommon0, libxi6, libxcursor1, libxrandr2
Description: Minimalist desktop music player with Telegram sync and yt-dlp import
 Local library player with optional Telegram sync, import by URL, online
 streaming cache, AI categorisation/search and local recommendations.
CONTROL
  DEB="$DIST/minispot_${VERSION}_${ARCH}.deb"
  rm -f "$DEB"
  dpkg-deb --build --root-owner-group "$DEBROOT" "$DEB" >/dev/null
  echo "Built: $DEB"
else
  echo "dpkg-deb not found — skipped .deb" >&2
fi

echo "Built: $TARBALL"
