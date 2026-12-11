#!/usr/bin/env bash
# Zenterm Linux v1.6.1 release bundle builder (mirrors .github/workflows/release-linux.yml).
# Produces ${ZT_RELEASE_OUT:-target/release-bundle-linux-<version>}/:
#   zenterm-<version>-<arch>-linux.tar.gz (+ .sha256)
#   containing bin/{zenterm-desktop,zenterm-jobd,zt}, desktop entry, 256px icon, install_user.sh, and docs.
set -euo pipefail
cd "$(dirname "$0")/../.."
export PATH="$HOME/.cargo/bin:$PATH"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
[ -n "$VERSION" ] || { echo "cannot read workspace version" >&2; exit 1; }
ARCH="$(uname -m)"
while IFS= read -r kv; do export "$kv"; done < <(packaging/load_author_env.sh packaging/author.env)
export ZENTERM_GIT_HASH="${ZENTERM_GIT_HASH:-$(git rev-parse --short HEAD 2>/dev/null || echo unknown)}"
export ZT_GIT_HASH="${ZT_GIT_HASH:-$ZENTERM_GIT_HASH}"

OUT="${ZT_RELEASE_OUT:-target/release-bundle-linux-$VERSION}"
STAGE_NAME="zenterm-${VERSION}-${ARCH}-linux"
STAGE="$OUT/$STAGE_NAME"

rm -rf "$STAGE" "$OUT/$STAGE_NAME.tar.gz" "$OUT/$STAGE_NAME.tar.gz.sha256"
mkdir -p "$STAGE/bin" "$STAGE/share/applications" "$STAGE/share/icons/hicolor/256x256/apps"

cargo build --release -p zenterm-desktop -p zenterm-sh -p zenterm-durable-job

install -m755 target/release/zenterm-desktop "$STAGE/bin/zenterm-desktop"
install -m755 target/release/zenterm-sh "$STAGE/bin/zt"
install -m755 target/release/zenterm-jobd "$STAGE/bin/zenterm-jobd"
strip "$STAGE/bin/zenterm-desktop" "$STAGE/bin/zt" "$STAGE/bin/zenterm-jobd"

install -m644 packaging/linux/zenterm.desktop "$STAGE/share/applications/zenterm.desktop"
install -m644 packaging/linux/zenterm.png "$STAGE/share/icons/hicolor/256x256/apps/zenterm.png"
install -m755 packaging/linux/install_user.sh "$STAGE/install.sh"
cp LICENSE NOTICE README.md docs/COMMUNITY_TESTING.md docs/SHORTCUTS.md "$STAGE/"

(cd "$OUT" && tar -czf "$STAGE_NAME.tar.gz" "$STAGE_NAME" && sha256sum "$STAGE_NAME.tar.gz" > "$STAGE_NAME.tar.gz.sha256")
echo "Linux release bundle ready:"
ls -lh "$OUT/$STAGE_NAME.tar.gz" "$OUT/$STAGE_NAME.tar.gz.sha256"
cat "$OUT/$STAGE_NAME.tar.gz.sha256"
