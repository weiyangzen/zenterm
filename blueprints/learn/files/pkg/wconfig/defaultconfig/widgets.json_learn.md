# pkg/wconfig/defaultconfig/widgets.json
- source_path: `pkg/wconfig/defaultconfig/widgets.json`
- source_hash: `aebd4baac3f3d91a151a8ac0421c6318df9a8a7d7dbd9c18fa31d998a966c283`
- disposition: harden_port → plt:zenterm-config
- depth: what

## What
Default sidebar launcher widgets, keyed `defwidget@<name>` (the prefix lets telemetry count user-defined widgets separately). Each entry has `display:order` (negative so they sort before user widgets), an icon, a label, and a `blockdef.meta` that becomes the new block's metadata: `terminal` (view term, controller shell), `files` (view preview, `"file": "~"` — always opens the home dir regardless of the active terminal's cwd), `web` (embedded browser view), `sysinfo` (CPU/mem charts), `processviewer` (process list). Users override or hide entries via `widgets.json` in the config dir (null deletes, `display:hidden` hides).

## Zenterm mapping
- `zenterm-config` default widgets: terminal and files only, with the files widget set to `"file": "$HOT_CWD"`, resolved at click time by `zenterm-cwd` (active terminal cwd, then connection home, then `~`).
- Drop `web` (no embedded browser/JS) and AI; `sysinfo`/`processviewer` are optional leaf widgets, not defaults.
