#!/usr/bin/env bash
# User-local installer for the Zenterm Linux tarball bundle (no root required).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
PREFIX="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN_DIR="$HOME/.local/bin"

mkdir -p "$BIN_DIR" "$PREFIX/applications" "$PREFIX/icons/hicolor/256x256/apps"
install -m755 "$ROOT/bin/zenterm-desktop" "$BIN_DIR/zenterm-desktop"
install -m755 "$ROOT/bin/zenterm-jobd" "$BIN_DIR/zenterm-jobd"
install -m755 "$ROOT/bin/zt" "$BIN_DIR/zt"
install -m644 "$ROOT/share/icons/hicolor/256x256/apps/zenterm.png" "$PREFIX/icons/hicolor/256x256/apps/zenterm.png"
sed "s|^Exec=.*|Exec=$BIN_DIR/zenterm-desktop|" "$ROOT/share/applications/zenterm.desktop" > "$PREFIX/applications/zenterm.desktop"
chmod 644 "$PREFIX/applications/zenterm.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$PREFIX/applications" 2>/dev/null || true
echo "Installed Zenterm to $BIN_DIR and $PREFIX/applications/zenterm.desktop"
