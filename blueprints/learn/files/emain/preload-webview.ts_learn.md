# emain/preload-webview.ts
- source_path: `emain/preload-webview.ts`
- source_hash: `0322c21162384bf02bfc8a74e02967fc0334c06fd2ebe8ecf6b8b8c5e9c320d8`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Preload injected into `<webview>` guests (the web block that browses arbitrary sites). Exposes nothing to the page; it only listens for DOM events and forwards two kinds of messages to main: right-click on an image (`webview-image-contextmenu` with the image src) and mouse back/forward buttons (`webview-mouse-navigate`).

## How
- No `contextBridge` exposure: remote pages get no API; communication is one-way from preload to main — evidence: `emain/preload-webview.ts:21`
- Image context menu defers 50 ms and yields if the page already handled the event — evidence: `emain/preload-webview.ts:15`
- Only trusted (user-generated) mouse events trigger navigation, so page scripts cannot synthesize back/forward — evidence: `emain/preload-webview.ts:30`

## Zenterm mapping
- Removed: zenterm has no webview and does not browse remote web content. Links open in the system browser after the OSC 8 allowlist check.
