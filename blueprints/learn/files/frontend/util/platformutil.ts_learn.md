# frontend/util/platformutil.ts
- source_path: `frontend/util/platformutil.ts`
- source_hash: `bd0d59bed0231d186dc47d5d91bfe864aa2438c34ca8e1c62c223b32e9983472`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Module-level platform state and helpers: the `PLATFORM` value (default darwin, set at startup), the
macOS version (fetched over RPC in `wave.ts`), predicates `isMacOS`, `isWindows`,
`isMacOSTahoeOrLater` (major >= 16, used for macOS 26 visual adjustments), and `makeNativeLabel`, which
builds context-menu text such as "Reveal in Finder" / "Open File in Default Application".

## How
- Mutable module globals set once during bootstrap and read everywhere afterwards (implicit init ordering) — evidence: `frontend/util/platformutil.ts:7`
- macOS version gate parses the major component and treats unknown version as "not Tahoe" (safe default) — evidence: `frontend/util/platformutil.ts:19`
- Platform-specific vocabulary for file-manager actions (Finder / Explorer / File Manager) — evidence: `frontend/util/platformutil.ts:38`
- Version is obtained asynchronously from the backend before first render — evidence: `frontend/wave.ts:171`

## Zenterm mapping
- `cfg(target_os)` at compile time replaces runtime platform strings; macOS version checks (e.g. vibrancy material choice on newer macOS) live in `zenterm-window-shell` using native APIs, synchronously, with no RPC round-trip at startup.
- "Reveal in Finder"/"Open in Default Application" become native actions in `zenterm-files-view` context menus.
