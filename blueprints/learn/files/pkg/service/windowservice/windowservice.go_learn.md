# pkg/service/windowservice/windowservice.go
- source_path: `pkg/service/windowservice/windowservice.go`
- source_hash: `ad6fe3d183ac219a72fb88e5f76954dbc22b8f60c4ea3e38add77024a488d605`
- disposition: redesign_clean → plt:zenterm-srv
- depth: how

## What
Window-level service called mostly by the Electron main process: `GetWindow`, `CreateWindow`, `SetWindowPosAndSize` (persist geometry, clear `IsNew`), `SwitchWorkspace` (rebind window, broadcast updates), `CloseWindow` (with `fromElectron` echo suppression). Thin wrappers over `pkg/wcore/window.go`.
Risks: `SwitchWorkspace` broadcasts updates even when the call failed; `CloseWindow` collects updates but discards them.

## How
- No-op guard: a geometry save with neither position nor size returns immediately without touching the DB — evidence: `pkg/service/windowservice/windowservice.go:61`
- First geometry save marks the window as no longer new (placement decided) — evidence: `pkg/service/windowservice/windowservice.go:75`
- Workspace switch returns the new workspace to the caller and fans out the collected updates asynchronously to all subscribers (other windows) via the broker, guarded by the panic handler — evidence: `pkg/service/windowservice/windowservice.go:93`, `pkg/service/windowservice/windowservice.go:98`
- Close propagates `fromElectron` so the core does not send a close event back to its originator — evidence: `pkg/service/windowservice/windowservice.go:111`

## Zenterm mapping
- `zenterm-window-shell` (chrome) persists geometry through `zenterm-store` directly in-process; the `IsNew` placement flag and no-op guard are kept.
- Cross-window update fan-out becomes a `zenterm-wps` publish after commit; there is no Electron origin to echo-suppress, but the same "originator flag" pattern applies to GPUI-initiated closes.
