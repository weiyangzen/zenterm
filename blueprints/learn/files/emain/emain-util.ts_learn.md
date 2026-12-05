# emain/emain-util.ts
- source_path: `emain/emain-util.ts`
- source_hash: `88d963fc32565b8ac1a6909755f9f1f8339cf6ec8191e47fca8b5636b8e05de7`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Main-process utilities: zoom level control with broadcast, Electron exec path, delay, Ctrl+Shift state tracking sent to renderers, the navigation guards `shNavHandler` (top-level) and `shFrameNavHandler` (iframes), window-bounds visibility checks and display fitting, and wave-key to Electron accelerator conversion.

## How
- Top-level navigation is always cancelled (except dev hot reload); http/https/file URLs go to the system browser — evidence: `emain/emain-util.ts:113`
- Iframe navigation policy by frame name: `webview` frames always open externally; `pdfview` may load only blob/PDF-extension/wavesrv stream URLs; `tsunami:<port>` frames may load only `http://localhost:<port>`; everything else is cancelled — evidence: `emain/emain-util.ts:140`
- Tsunami apps are local http servers whose port is encoded in the frame name and checked on every navigation — evidence: `emain/emain-util.ts:166`
- Window bounds are corrected to the display with the most overlap so restored windows are never off-screen — evidence: `emain/emain-util.ts:254`
- Ctrl+Shift state is tracked from key events and focus changes and pushed to the renderer for UI hints — evidence: `emain/emain-util.ts:69`

## Zenterm mapping
- Navigation guards disappear with the web runtime. Bounds restore (most-overlap display, visible-on-screen correction) is ported into `zenterm-window-shell`; zoom becomes font-size scaling; modifier-state hints are read from GPUI modifiers.
