# pkg/wconfig/settingsconfig.go
- source_path: `pkg/wconfig/settingsconfig.go`
- source_hash: `1fdf019e6b0665b659e82289482d0b7cb81737c8cf22b60f029ee07e1cedf10f`
- disposition: harden_port → plt:zenterm-config
- depth: why

## What
Typed schema plus loader/writer for all user configuration. Defines `SettingsType` (flat namespaced keys like `term:fontsize`, `conn:wshenabled`, `ai:apitoken`), per-part types (widgets, presets, backgrounds, term themes, mime types, connections `ConnKeywords`, bookmarks, AI modes) and the aggregate `FullConfigType`. `ReadFullConfig` reflects over `FullConfigType` fields and, for each part name, merges embedded defaults then the user config dir, each from `<part>/*.json` (sorted) then `<part>.json`. Values of the form `$ENV:NAME[:fallback]` are substituted from the process environment. Writers (`SetBaseConfigValue`, `SetConnectionsConfigValue`) read-modify-write user JSON via an atomic write at 0644 under a global mutex. Consumers: the watcher (broadcasts the whole config to every frontend), wshserver set-config RPCs, SSH/conn controllers. Risks: plaintext `ai:apitoken` fields, env-var values flowing into a broadcast event, connection keys written without key validation (including `cmd:initscript*`, which runs on next connect), 0644 files.

## How
- Two-layer merge: embedded defaults FS first, user config dir second; within a layer, drop-in `<part>/*.json` files are merged in descending name order and `<part>.json` last — evidence: `pkg/wconfig/settingsconfig.go:658`
- Merge mode chosen per field by struct tag: `settings` uses meta-merge (supports `section:*` clear keys such as `term:*`), every other part uses a simple key overwrite where a JSON `null` deletes a default entry — evidence: `pkg/wconfig/settingsconfig.go:685`
- Errors are collected, never fatal: each JSON parse failure becomes a `ConfigError` with line/col and a trailing-comma hint, and the rest of the config still loads — evidence: `pkg/wconfig/settingsconfig.go:533`
- `$ENV:` indirection resolved recursively through maps and arrays at load time; an unset var with no fallback yields an empty string — evidence: `pkg/wconfig/settingsconfig.go:491`
- `SetBaseConfigValue` validates each key against the `SettingsType` JSON tags via reflection and coerces JSON numbers to the field type; unknown keys are rejected — evidence: `pkg/wconfig/settingsconfig.go:851`
- `SetConnectionsConfigValue` merges arbitrary keys into the named connection without schema checks — evidence: `pkg/wconfig/settingsconfig.go:892`
- Writes serialised by one process-wide mutex, keys emitted grouped by namespace for stable diffs, and written via atomic replace at mode 0644 — evidence: `pkg/wconfig/settingsconfig.go:580`
- Secret material can appear in config both as plaintext (`ai:apitoken`) and by reference (`ssh:passwordsecretname`, `ai:apitokensecretname`) — evidence: `pkg/wconfig/settingsconfig.go:299`

## Why
### Flat namespaced keys over nested objects
- driver: the same key vocabulary is used for block metadata, presets, and connection overrides, so `term:fontsize` can be set globally, per connection, or per block and resolved by simple lookup.
- alternatives: nested `{"term": {"fontsize": ...}}` objects — worse because overrides would need deep merging and per-level clear semantics.
- tradeoff: the struct has well over a hundred fields and needs a generated constants file to stay in sync; the `section:*` clear key is an extra convention to learn.
- significance: layered override resolution (default → user → connection → block) depends on identical keys at every layer; changing the scheme breaks presets and per-block meta.
- level: I (likely because `merge:"meta"` reuses `waveobj.MergeMeta`, the same routine used for block metadata, see `pkg/waveobj/wtypemeta.go:189`)

### Embedded defaults + user drop-in directories
- driver: ship working defaults inside the binary while letting users override a single key, or drop whole files (`widgets/foo.json`), without copying the defaults.
- alternatives: write a full default config to disk on first run — worse because upgrades could not change defaults without clobbering user edits.
- tradeoff: the effective config is only visible by merging two filesystems; a typo creates a silent new key instead of an error (except via `SetBaseConfigValue`).
- significance: defaults are code, user files are pure deltas; zenterm keeps this model so a new `"file": "$HOT_CWD"` default reaches existing users automatically.
- level: I (likely because `readConfigPart` reads `defaultconfig.ConfigFS` before `os.DirFS(configDir)` with the same part names)

### Never fail the whole config on one bad file
- driver: a hand-edited JSON with a trailing comma must not leave the app without a config; errors are shown in the UI instead.
- alternatives: reject the reload and keep the last good config — safer, but upstream chose partial load so the other files still apply.
- tradeoff: a half-parsed file can yield surprising partial state; errors are only advisory.
- significance: zenterm keeps error collection but applies reloads per file atomically (last good version of a file retained if it fails to parse).
- level: I (likely because `readConfigHelper` returns parsed data plus a `ConfigError` list and the trailing-comma heuristic targets hand-editing)

### `$ENV:` substitution inside config values
- driver: let users keep API keys and paths out of JSON by pointing at environment variables.
- alternatives: reference the secret store by name only — safer, since env values are copied into `FullConfigType` and published in the config event to every frontend subscriber.
- tradeoff: convenient, but turns any env var (including tokens) into broadcast config data, and the server's env is the Electron-launched env.
- significance: any value derived from env or secrets must not ride a broadcast channel. zenterm drops `$ENV:` for secret-bearing keys, supports only resolved placeholders such as `$HOT_CWD` evaluated at use time, and keeps secrets in `zenterm-secrets`.
- level: I (likely because `resolveEnvReplacements` runs in `readConfigHelper` before the config is published by the watcher)

## Zenterm mapping
- `zenterm-config`: typed `serde` structs with `deny_unknown_fields` for settings and connections alike (closing the `SetConnectionsConfigValue` hole, especially `cmd:initscript*`), same two-layer default+user merge, error list per file.
- Drop plaintext `ai:apitoken` and AI sections (AI is out of scope); secret fields are name references resolved in-process by `zenterm-secrets`; no `$ENV:` for secrets.
- Atomic write (temp + rename) at 0600 in a 0700 config dir; config change events carry only non-secret values.
- Default files widget is `"file": "$HOT_CWD"` (resolved by `zenterm-cwd`), replacing upstream `"~"`.
