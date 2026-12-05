# cmd/wsh/cmd/wshcmd-launch.go
- source_path: `cmd/wsh/cmd/wshcmd-launch.go`
- source_hash: `c7de759112da4f3d268876098b0d367ef50ffcb42dbde003c37bb55b8649c80e`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh launch <widget-id> [-m]` instantiates a configured widget. It fetches the full merged config, looks the id up in the user `widgets` map first and then in `defaultwidgets`, and creates a block in the current tab from that widget's stored `BlockDef`. Magnify is set when either the flag or the widget's own setting requests it. It prints the widget id and the new ORef.
Risk: a widget definition can contain a `cmd` controller, so `launch` can start commands defined in config. This is fine for trusted local config but matters if config can be modified remotely (see setconfig).

## How
- One RPC fetches the whole config, then the lookup happens client-side (no per-widget RPC) — evidence: `cmd/wsh/cmd/wshcmd-launch.go:37`
- User widgets shadow defaults with the same id — evidence: `cmd/wsh/cmd/wshcmd-launch.go:43`
- Magnify is the OR of the CLI flag and the widget config — evidence: `cmd/wsh/cmd/wshcmd-launch.go:60`
- The block def is passed through verbatim from config — evidence: `cmd/wsh/cmd/wshcmd-launch.go:59`

## Zenterm mapping
- `zt launch <widget>` resolves the widget server-side in `zenterm-config` (the client sends only the id, never the whole config). Launching a widget that runs a command from a remote `zt` requires an explicit local allowlist entry.
