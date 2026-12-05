# pkg/wconfig/defaultconfig/defaultconfig.go
- source_path: `pkg/wconfig/defaultconfig/defaultconfig.go`
- source_hash: `27bbc3061674275e68d94e0454db8774527a35cf9d55b44cf7e423b9b5bc61db`
- disposition: harden_port → plt:zenterm-config
- depth: how

## What
Tiny package that embeds every default config JSON (top-level `*.json` and one level of `*/*.json`, e.g. `presets/ai.json`) into the binary as an `embed.FS` named `ConfigFS`. The loader in `settingsconfig.go` reads it as the first (defaults) layer before the user config dir. No logic or side effects; the defaults ship with and are versioned by the binary.

## How
- Compile-time embed of both top-level and one-subdir JSON files; the `all:` prefix also includes dot/underscore files in subdirs — evidence: `pkg/wconfig/defaultconfig/defaultconfig.go:8`
- Exposed as a read-only `fs.FS` so defaults and user dir share one loader code path — evidence: `pkg/wconfig/defaultconfig/defaultconfig.go:9`
- Consumed as the defaults layer, read before the user dir for every part — evidence: `pkg/wconfig/settingsconfig.go:661`

## Zenterm mapping
- `zenterm-config` embeds defaults with `include_str!` (or `include_dir`) and parses them in a unit test so a malformed default fails CI rather than at runtime.
