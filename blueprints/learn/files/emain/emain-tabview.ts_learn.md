# emain/emain-tabview.ts
- source_path: `emain/emain-tabview.ts`
- source_hash: `8242be75e20e0b5e4c0a01b269cb9d87968d63c93624e46002fa2cd947284d1f`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
`WaveTabView`, a `WebContentsView` subclass: one full Chromium renderer per Wave tab, loading the frontend `index.html` with the preload script and `webviewTag` enabled. Manages init/ready promises, keyboard chord mode, on/off-screen positioning, and destruction. Module functions keep an LRU cache of tab views (default 10, active tabs never evicted), a pre-created "hot spare" view, and `getOrCreateWebViewForTab`, which wires navigation guards, window-open handlers, before-input key handling and auth-key header injection.

## How
- Per-tab renderer: each tab is a separate WebContentsView with `preload` and `webviewTag: true`; nodeIntegration, contextIsolation and sandbox are not set, so Electron defaults apply — evidence: `emain/emain-tabview.ts:139`
- Hot spare: a view is created ahead of time and handed out on the next tab open, then replenished after 500 ms, hiding renderer start-up latency — evidence: `emain/emain-tabview.ts:384`
- LRU cache with eviction of least recently used, non-active views beyond the max size — evidence: `emain/emain-tabview.ts:278`
- Background tabs are kept alive but moved off-screen (-15000, -15000) instead of being detached — evidence: `emain/emain-tabview.ts:213`
- Navigation guard: in-page navigation is cancelled and http/https/file URLs go to the external browser — evidence: `emain/emain-tabview.ts:315`
- Window-open from the app is denied; http/https/file URLs open externally; webview popups are re-dispatched to the renderer as events and denied — evidence: `emain/emain-tabview.ts:345`

## Zenterm mapping
- Removed: GPUI tab content is a cheap view tree, so there is no per-tab renderer process, no hot spare, no LRU of Chromium instances, and no off-screen trick. Layer-2 tab switches swap the view instantly while PTYs stay live in `zenterm-srv`. No webview tag exists to guard.
