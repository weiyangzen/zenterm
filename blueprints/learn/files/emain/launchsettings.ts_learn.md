# emain/launchsettings.ts
- source_path: `emain/launchsettings.ts`
- source_hash: `2437d347b6e73e5c5f71c0e573ce9b18cf8dc6afe3f7420127ae16d9f9fb80f3`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
`getLaunchSettings` reads `settings.json` from the Wave config dir synchronously, before wavesrv is running, for options that must be applied before Electron is ready (disable hardware acceleration, global hotkey). Returns undefined on any error.

## How
- Pre-backend bootstrap: read directly from disk because the normal config path (wavesrv RPC) is not up yet; doc says to use only at startup — evidence: `emain/launchsettings.ts:10`
- Fail-silent parse: missing or malformed file yields undefined and defaults apply — evidence: `emain/launchsettings.ts:18`

## Zenterm mapping
- `zenterm-config` is in-process and loads synchronously before the first frame, so no separate launch-settings path is needed; parse errors are surfaced as a toast instead of silently ignored.
