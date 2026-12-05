# emain/emain-window.ts
- source_path: `emain/emain-window.ts`
- source_hash: `87b7ddffe545ba74a18ecfed326a96ed75b76b6416618a6d0cff24777a34aaca`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: why

## What
`WaveBrowserWindow` (an Electron `BaseWindow`) and window management. A window shows one workspace; its content view hosts one `WaveTabView` per loaded tab, with only the active one on-screen. Responsibilities: platform window chrome (hidden-inset title bar, transparency/vibrancy on macOS, acrylic on Windows), min size and bounds calculation, debounced persistence of position/size to wavesrv, focus tracking, close confirmation for unsaved multi-tab workspaces, a serialized action queue (create tab, switch tab, close tab, switch workspace), tab initialization handshake (`wave-init`, init and ready promises), and module functions: window registry/lookup, create window for workspace, IPC handlers for tab/workspace commands, `relaunchBrowserWindows` (restore all persisted windows), and the quake (global hotkey drop-down) window toggle across displays and fullscreen.

## How
- Serialized window mutations: actions go through a queue of at most two entries; slot 0 is in progress and a newer request overwrites slot 1, so rapid clicks collapse to the last intent — evidence: `emain/emain-window.ts:555`
- Every action first commits to wavesrv (CreateTab, SetActiveTab, CloseTab, SwitchWorkspace) and then attaches the resulting tab view, so the backend is the source of truth — evidence: `emain/emain-window.ts:588`
- Tab handshake: wait for the renderer's init signal, size and add the view, send `wave-init` with tab/client/window ids, then wait for wave-ready; already-initialized views get a re-init with saved options — evidence: `emain/emain-window.ts:448`
- Background tabs stay loaded and are moved off-screen; closed tabs are destroyed after a 1 s delay to avoid flicker — evidence: `emain/emain-window.ts:611`
- Switching to a workspace not owned by any window, while the current workspace is unnamed with more than one tab, opens it in a new window instead of discarding — evidence: `emain/emain-window.ts:401`
- Position and size are persisted with a 400 ms debounce on resize/move, skipped in fullscreen — evidence: `emain/emain-window.ts:244`
- Relaunch closes existing windows, waits, then recreates all persisted windows in reverse order; the first becomes the primary/quake window — evidence: `emain/emain-window.ts:926`
- Focus is re-asserted on the new tab view at 10 ms and 30 ms because it is lost after the swap — evidence: `emain/emain-window.ts:519`

## Why
### One renderer per tab inside a window, rather than one renderer per window
- driver: tab switches must be instant and keep each tab's terminals, scroll positions and React state alive.
- alternatives: a single renderer that re-renders tab content — worse because xterm instances and webviews would be torn down and rebuilt on every switch.
- tradeoff: memory per tab (a Chromium renderer each), LRU eviction, off-screen positioning and focus workarounds.
- significance: zenterm achieves the same "instant switch, state kept" with GPUI views over live `zenterm-vt` grids at near-zero cost, so Layer-1/Layer-2 switching needs no pooling.
- level: I (likely because inactive tab views are repositioned off-screen instead of removed, `emain/emain-window.ts:543`)

### Backend-authoritative, queue-serialized window actions
- driver: tab/workspace changes come from UI clicks, menus, and backend events concurrently; Electron view manipulation is async and racy.
- alternatives: apply UI changes optimistically and sync later — worse because concurrent switches could leave the wrong view attached or diverge from persisted state.
- tradeoff: each action waits on an RPC round trip; intermediate requests are dropped.
- significance: zenterm's `zenterm-workspace-model` applies L1/L2 actions through one reducer in order; "last intent wins" for switches is kept.
- level: V (`emain/emain-window.ts:573` comment: the queue serializes operations that update the window contents view and replaces slot 1 because there is no point running an action that will be overwritten)

### Protect unsaved workspaces on switch and close
- driver: an unnamed workspace with several tabs represents user work that would otherwise be lost.
- alternatives: always switch in place — worse because the anonymous workspace would be discarded silently.
- tradeoff: surprising new windows when switching from an unsaved workspace.
- significance: maps to zenterm's last-workspace guard and dirty-worktree refuse-close rules (CHR-004).
- level: I (likely because `isNonEmptyUnsavedWorkspace` at `emain/emain-window.ts:143` gates both the switch fallback and the close confirmation; the comment at `:396` explains why owned workspaces skip the check)

### Debounced bounds persistence
- driver: restore window geometry on relaunch without flooding the backend during drags.
- alternatives: save on close only — worse because crashes lose geometry.
- tradeoff: up to 400 ms of movement may be lost on crash.
- significance: zenterm persists window geometry with the same debounce and corrects off-screen bounds on restore.
- level: I (likely because resize and move both use a 400 ms debounce to call SetWindowPosAndSize, `emain/emain-window.ts:656`)

## Zenterm mapping
- `zenterm-window-shell`: native GPUI window (macOS vibrancy, traffic-light insets, Retina, fullscreen, Reduce Motion), bounds persistence and restore, quake window via global hotkey, close confirmation; hosts the two-layer tab bar and the `zenterm-layout` canvas.
- `zenterm-workspace-model`: ordered L1 workspace / L2 tab actions with last-intent-wins switching and unsaved/dirty guards; no `wave-init` handshake, no ipc handlers, no per-tab renderer, no webview.
