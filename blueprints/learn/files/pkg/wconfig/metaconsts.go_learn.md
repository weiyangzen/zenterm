# pkg/wconfig/metaconsts.go
- source_path: `pkg/wconfig/metaconsts.go`
- source_hash: `d6623ee431ba17e9ef7cfa17ae89531c58d12bc7b22275b43ffa99ea9edd989e`
- disposition: harden_port → plt:zenterm-config
- depth: how

## What
Generated file (header marks it DO NOT EDIT) containing one `ConfigKey_*` string constant per JSON tag of `SettingsType`, grouped by namespace (`app:`, `ai:`, `term:`, `conn:`, `window:`, `telemetry:`, `tsunami:`, ...), including the `section:*` clear keys. Lets Go callers reference settings keys without string literals (e.g. connection controllers setting `conn:askbeforewshinstall`). No logic, no side effects. Risk: drift if regeneration is skipped after editing `SettingsType`.

## How
- Generated from `SettingsType` by reflection in the codegen tool with prefix `ConfigKey_` — evidence: `cmd/generatego/main-generatego.go:73`
- Marked generated so it is never hand-edited — evidence: `pkg/wconfig/metaconsts.go:4`
- Clear-section keys (`app:*`, `ai:*`, `term:*`) are emitted as ordinary constants alongside leaf keys — evidence: `pkg/wconfig/metaconsts.go:9`
- Used by other packages to write config values by key — evidence: `pkg/remote/conncontroller/conncontroller.go:653`

## Zenterm mapping
- Not ported as a file: `zenterm-config` uses typed `serde` structs with field access, so key constants are unnecessary; a `schemars`-derived JSON schema replaces the generated consts for editors.
- If string keys are kept for layered overrides, derive them with a macro from the struct (single source of truth, compile-time checked).
