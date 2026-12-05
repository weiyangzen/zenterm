# pkg/wconfig/defaultconfig/presets
- folder: `pkg/wconfig/defaultconfig/presets`
- depth: why

## What
Drop-in directory for default presets; contains only `ai.json` with the `ai@global` preset (a single `ai:*` clear key). The loader merges `presets/*.json` before `presets.json`, so presets can be grouped one file per namespace (`ai.json`, formerly also `bg.json`, which was migrated to `backgrounds.json`).

## How
- Subdirectory files are embedded via the one-level glob — evidence: `pkg/wconfig/defaultconfig/defaultconfig.go:8`
- Directory entries merged in descending file-name order before the top-level part file — evidence: `pkg/wconfig/settingsconfig.go:633`
- The only default preset resets the whole `ai:` namespace — evidence: `pkg/wconfig/defaultconfig/presets/ai.json:5`
- Legacy `presets/bg.json` entries are migrated to `backgrounds.json` once — evidence: `pkg/wconfig/settingsconfig.go:899`

## Why
### One file per preset namespace in a drop-in dir
- driver: lets users (and upstream) add preset groups as separate files without editing one large JSON.
- alternatives: a single `presets.json` — simpler, but merge conflicts and harder sharing.
- tradeoff: ordering across files is by name, which is implicit.
- significance: zenterm keeps drop-in dirs for user config but documents ordering explicitly.
- level: I (likely because `readConfigFilesForDir` exists specifically to merge `<part>/*.json`)

### Backgrounds moved out of presets
- driver: backgrounds became a first-class part with their own type.
- alternatives: keep `bg@*` presets — untyped and mixed with other presets.
- tradeoff: a one-time migration path must be kept.
- significance: typed parts over generic presets; zenterm starts typed and needs no migration.
- level: I (likely because `MigratePresetsBackgrounds` copies only `bg@` keys into `backgrounds.json`)

## Zenterm mapping
- AI preset dropped (`DEC-03`); `zenterm-config` keeps preset drop-ins for term/background presets only.
