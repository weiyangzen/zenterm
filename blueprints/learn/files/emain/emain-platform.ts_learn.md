# emain/emain-platform.ts
- source_path: `emain/emain-platform.ts`
- source_hash: `1d0bb70189b6909da2a672ce151a5800d81d105dd1fe9353f72f63c19bb83f6d`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Platform and path resolution for the main process: dev vs packaged mode, app name, config and data directories (env overrides, XDG, legacy `~/.waveterm` home with `wave.lock`, env-paths defaults), Electron app/resources paths, wavesrv binary path (per-arch), XDG_CURRENT_DESKTOP correction, ARM64 translation warning, and sync IPC getters for dev flag, platform, user, host, webview preload path and dirs.

## How
- Directory precedence: explicit env override, then XDG, then legacy home if it contains a `wave.lock`, then platform default; directories are created on demand — evidence: `emain/emain-platform.ts:113`
- Legacy home is accepted only when a lock file proves it holds valid data from a supported version — evidence: `emain/emain-platform.ts:83`
- Dev builds use a separate `-dev` directory suffix so development never touches production data — evidence: `emain/emain-platform.ts:30`
- Directories are created recursively with default permissions (no explicit mode) — evidence: `emain/emain-platform.ts:96`
- XDG desktop is restored from the original value because Electron overrides it for Chromium — evidence: `emain/emain-platform.ts:216`

## Zenterm mapping
- `zenterm-config`/`zenterm-store` resolve dirs with the same precedence (env override, XDG, platform default, `-dev` suffix) but create them with 0700 and files 0600; no legacy WaveTerm dir import (DEC-06). No Electron paths.
