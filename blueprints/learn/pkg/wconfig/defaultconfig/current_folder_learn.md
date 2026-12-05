# pkg/wconfig/defaultconfig
- folder: `pkg/wconfig/defaultconfig`
- depth: why

## What
Embedded defaults layer. `defaultconfig.go` declares the `ConfigFS` embed; the JSON files are one per config part: `settings.json` (flat key defaults incl. telemetry on, OSC 52 `always`, wsh auto-install prompt), `widgets.json` (terminal, files at `~`, web, sysinfo, processviewer), `termthemes.json` (7 themes), `backgrounds.json` (13 CSS backgrounds), `mimetypes.json` (icons), `presets.json` and `waveai.json` (empty), plus subfolder `presets/` (the `ai@global` preset).

## How
- All top-level and one-level-nested JSON files are compiled into the binary — evidence: `pkg/wconfig/defaultconfig/defaultconfig.go:8`
- File names equal the `FullConfigType` JSON tags so the loader finds them by part name — evidence: `pkg/wconfig/settingsconfig.go:648`
- Default widget ids carry the `defwidget@` prefix, which telemetry uses to tell defaults from custom widgets — evidence: `pkg/wconfig/settingsconfig.go:944`
- Default files widget hard-codes the home directory — evidence: `pkg/wconfig/defaultconfig/widgets.json:20`
- Clipboard write via OSC 52 is allowed unconditionally by default — evidence: `pkg/wconfig/defaultconfig/settings.json:34`

## Why
### Defaults as data files rather than Go literals
- driver: the same JSON shape users write is the shape shipped, so defaults double as documentation and can be overridden key by key.
- alternatives: Go struct literals — type-checked, but users could not see or copy them.
- tradeoff: malformed defaults are only caught at runtime (as `defaults:` config errors).
- significance: zenterm keeps defaults as data but parses them in a unit test so they cannot ship broken.
- level: I (likely because errors from this FS are prefixed `defaults:` in `ReadDefaultsConfigFile`)

### Empty placeholder files for parts without defaults
- driver: uniform loader behavior across parts.
- alternatives: no file — the loader already tolerates absence.
- tradeoff: noise files with identical content.
- significance: purely cosmetic; zenterm omits them.
- level: I (likely because `presets.json` and `waveai.json` are byte-identical `{}`)

### Permissive security defaults
- driver: frictionless first-run experience (clipboard from remote tools works, telemetry and updates on).
- alternatives: prompt-on-first-use defaults — more friction.
- tradeoff: a malicious program output can overwrite the clipboard; usage data leaves the machine by default.
- significance: zenterm flips these: OSC 52 `ask` with a size cap, no telemetry, files widget at `$HOT_CWD`.
- level: I (likely because the values favor convenience; no comment states a reason)

## Zenterm mapping
- `zenterm-config` embedded defaults: terminal + files (`"file": "$HOT_CWD"`) widgets, clean-room themes, typed backgrounds, MIME icon table; drop web/AI/telemetry/autoupdate defaults.
