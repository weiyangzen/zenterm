#!/usr/bin/env bash
# Zenterm release builder (MST-005, MST-006). Produces target/release-bundle/:
#   Zenterm.app (ad-hoc signed, hardened runtime), Zenterm-<version>-arm64.dmg,
#   zenterm-sh-{aarch64-apple-darwin,x86_64-unknown-linux-musl,aarch64-unknown-linux-musl},
#   zenterm.cdx.json (CycloneDX SBOM), SHA256SUMS.
# Signing: ad-hoc (`codesign -s -`) per DECIDE in blueprints/canon/frozen_decisions.md; a Developer ID
# identity can be supplied via ZT_SIGN_IDENTITY (notarization is out of scope for this host).
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
VERSION="${ZT_RELEASE_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
[ -n "$VERSION" ] || { echo "cannot read the workspace version" >&2; exit 1; }
# Author contacts compiled into Settings → About (blueprints/ENV_SETTINGS_SPEC.md §8).
while IFS= read -r kv; do export "$kv"; done < <(packaging/load_author_env.sh packaging/author.env)
export ZENTERM_GIT_HASH="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
OUT="${ZT_RELEASE_OUT:-target/release-bundle}"
IDENT="${ZT_SIGN_IDENTITY:--}"
# Refuse to clobber a bundle directory that currently hosts a running zenterm-desktop or zenterm-jobd.
if [ -d "$OUT/Zenterm.app/Contents/MacOS" ]; then
  ABS_OUT="$(cd "$OUT" && pwd)"
  if pgrep -f "$ABS_OUT/Zenterm.app/Contents/MacOS/" >/dev/null 2>&1; then
    echo "ERROR: a live Zenterm instance is currently running from $ABS_OUT/Zenterm.app." >&2
    echo "Refusing to overwrite a running app bundle. Pass ZT_RELEASE_OUT=target/release-bundle-$VERSION instead." >&2
    exit 1
  fi
fi
rm -rf "$OUT"; mkdir -p "$OUT"

# 1. desktop binary (release, arm64)
cargo build --release -p zenterm-desktop
cargo build --profile zt-min -p zenterm-sh
cargo build --release -p zenterm-durable-job --bin zenterm-jobd

# 2. .app bundle
APP="$OUT/Zenterm.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/zenterm-desktop "$APP/Contents/MacOS/zenterm-desktop"
cp target/zt-min/zenterm-sh "$APP/Contents/MacOS/zenterm-sh"
# Durable job holder (V12_FIXES_SPEC §4.1): local panes survive a GUI crash.
cp target/release/zenterm-jobd "$APP/Contents/MacOS/zenterm-jobd"
[ -f packaging/macos/Zenterm.icns ] && cp packaging/macos/Zenterm.icns "$APP/Contents/Resources/"
sed "s/@VERSION@/$VERSION/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist" >/dev/null
codesign --force --options runtime --entitlements packaging/macos/entitlements.plist -s "$IDENT" "$APP/Contents/MacOS/zenterm-sh"
codesign --force --options runtime --entitlements packaging/macos/entitlements.plist -s "$IDENT" "$APP/Contents/MacOS/zenterm-jobd"
codesign --force --options runtime --entitlements packaging/macos/entitlements.plist -s "$IDENT" "$APP"
codesign --verify --deep --strict "$APP"

# 3. dmg
STAGE="$(mktemp -d)"; trap 'rm -rf "$STAGE"' EXIT
cp -R "$APP" "$STAGE/"; ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "Zenterm $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO "$OUT/Zenterm-$VERSION-arm64.dmg"
codesign --force -s "$IDENT" "$OUT/Zenterm-$VERSION-arm64.dmg"
hdiutil verify -quiet "$OUT/Zenterm-$VERSION-arm64.dmg"

# 4. zenterm-sh static helpers
cp target/zt-min/zenterm-sh "$OUT/zenterm-sh-aarch64-apple-darwin"
if command -v cargo-zigbuild >/dev/null 2>&1; then
  for t in x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
    cargo zigbuild --profile zt-min -p zenterm-sh --target "$t"
    cp "target/$t/zt-min/zenterm-sh" "$OUT/zenterm-sh-$t"
  done
else
  echo "note: cargo-zigbuild not installed; skipping Linux musl zenterm-sh cross-builds" >&2
fi

# 5. SBOM (CycloneDX JSON for the desktop app's full dependency graph, when cargo-cyclonedx is installed)
if command -v cargo-cyclonedx >/dev/null 2>&1; then
  cargo cyclonedx --format json --spec-version 1.5 --manifest-path app/zenterm-desktop/Cargo.toml >/dev/null
  SB="$(ls app/zenterm-desktop/*.cdx.json | head -1)"; mv "$SB" "$OUT/zenterm.cdx.json"
  # cargo-cyclonedx also writes one SBOM per workspace member; keep only the app SBOM.
  find platform targets app -name "*.cdx.json" -not -path "*/target/*" -delete
else
  echo "note: cargo-cyclonedx not installed; skipping CycloneDX SBOM generation" >&2
fi

(
  cd "$OUT"
  SUM_FILES=("Zenterm-$VERSION-arm64.dmg" zenterm-sh-*)
  [ -f zenterm.cdx.json ] && SUM_FILES+=("zenterm.cdx.json")
  shasum -a 256 "${SUM_FILES[@]}" > SHA256SUMS
)
echo "release bundle ready in $OUT"
