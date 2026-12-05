# pkg/wconfig/defaultconfig/termthemes.json
- source_path: `pkg/wconfig/defaultconfig/termthemes.json`
- source_hash: `25f63c60e87010150e9582f8840d342f8314f84d3b0c1262e5e0cc0d695d5574`
- disposition: harden_port → plt:zenterm-config
- depth: what

## What
Seven built-in terminal color themes keyed by id (`default-dark`, `onedarkpro`, `dracula`, `monokai`, `campbell`, `warmyellow`, `rosepine`). Each has `display:name`, `display:order`, the 16 ANSI colors (normal and bright), plus `gray`, `cmdtext`, `foreground`, `background`, `selectionBackground`, and `cursor` (empty string means "use the renderer default"). Matches `TermThemeType` in `settingsconfig.go`; selected via `term:theme` globally, per connection, or per block. Pure data, no security relevance.

## Zenterm mapping
- `zenterm-config` ships its own palette set (clean-room values, not copied) using the same field shape: 16 ANSI + fg/bg/cursor/selection, with empty meaning default; theme ids selectable per block via layered override.
