# Zenterm v1.3.1 spec: paste bash into Settings → Environment; theme switch; crash-safe preferences

Status: approved by the operator 2026-12-06 ("那几个 add variables 应该是"粘贴一段bash"，然后lint 完自动解析，然后自动按照层加载；
而不是现在一个个加。先改进blueprint再按照blueprint做完 … 第三段版本号（fix） 1.3.1，然后release").
Follow-up the same day: "你黑白 style开关我没找到？ 补一个黑色主题给我切黑色，这些config 都是自动保存，一旦程序崩溃重新回来还能回到刚才那个配置".
Items: `plt#PLT-010`, `plt#PLT-011`, `chrome#CHR-010`, `chrome#CHR-011`, `top#MST-010`.
Revision kind: minor append (new ids only; PLT-008, CHR-005 and CHR-007 stay `[x]` under non-regression, the
`+ Variable` row editor keeps working).

## 1. Problem

Settings → Environment adds variables one row at a time (`+ Variable`, name, `Tab`, value, `Enter`). Real variables
come as text: a block of `export` lines from `.zshrc`, a `.env` file or a README. Retyping them is slow and error-prone,
and nothing tells the user that `$(…)` or `${X:-y}` will not do what bash does.

## 2. Requirements (normative)

### 2.1 Import engine (`PLT-010`, `zenterm_config::env::import`)

Pure, deterministic, no process is started (bash is never run). It turns pasted text into env-layer entries with
line-level diagnostics.

```rust
pub enum Severity { Error, Warning, Info }
pub struct Diagnostic { pub line: usize /* 1-based */, pub severity: Severity, pub code: &'static str, pub message: String }
pub struct ImportedVar {
    pub line: usize,                 // line of the last statement that set it
    pub layer: Option<LayerKind>,    // None = the scope selected in Settings
    pub name: String,
    pub op: EnvOp,                   // Set / Unset / Prepend / Append (never Secret)
    pub secret: bool,                // store the Set value in the keychain
}
pub struct Import { pub vars: Vec<ImportedVar>, pub diagnostics: Vec<Diagnostic> }
pub fn parse_bash(src: &str) -> Import;
pub fn is_secret_like(name: &str) -> bool;
impl Import { pub fn errors(&self) -> usize; pub fn for_layer(&self, layer: LayerKind, current: LayerKind) -> EnvLayer; }
impl EnvLayer { pub fn to_bash(&self) -> String; }   // "Copy as bash"; parse_bash(to_bash(l)) == l (secrets as comments)
```

**Accepted statements** (one or more per line, separated by `;`; `\`-newline joins lines):

| Input | Result |
|---|---|
| `NAME=word`, `export NAME=word …`, `declare -x` / `typeset -x` / `declare -gx NAME=word` | set (or prepend / append, below) |
| `NAME+=word` | as `NAME=${NAME}word` |
| `unset NAME …`, `unset -v NAME …`, `export -n NAME …` | unset |
| `export NAME` (no value) | Info `export-only`: nothing to import |
| `# @global`, `# @tab`, `# @page` (case-insensitive, own line) | later lines go to that layer |
| blank lines, `#` comments, a `#!` first line, trailing `# comment` | ignored |
| a Markdown fence line (```` ``` ````, `~~~`, with or without a language) | ignored (README pastes) |
| a leading shell prompt `$ ` or `% ` | stripped, the rest is parsed |

**Words.** Single quotes are literal. Double quotes allow `$NAME`, `${NAME}` and the escapes `\$ \` \" \\` and
`\`-newline. `$'…'` (ANSI-C quoting) supports `\n \t \r \\ \' \"`; any other escape is Error `ansi-escape`. Unquoted backslash
escapes the next character. An unquoted `~` at the start of the value or right after a `:` means `$HOME`.

**Translation to the layer schema** (so the resolver, which expands only `${NAME}` and `$$`, gives what bash would):
- `$NAME` / `${NAME}` → `${NAME}`; a literal `$` (quoted, escaped) → `$$`.
- `~` → kept as `~` in prepend / append items (the resolver expands it), `${HOME}` in a set value.
- **Self reference.** Split the value on unquoted `:`. If `${NAME}` is the last segment and nowhere else → `prepend`
  the other segments; if it is the first → `append`; if it is the only segment → Info `no-op`; otherwise a set that
  keeps `${NAME}`. Empty segments are dropped (Warning `empty-path-item`).
- **Repeats** compose in order like bash: prepend + prepend → one prepend (newest first), append + append → one
  append, a set followed by a self reference → the earlier value substituted; anything else → a set holding
  `${NAME}`. Info `overrides` names the earlier line.
- **References to the same layer.** The resolver lets a layer see only the layers before it, so `B=$A` after `A=1` in
  the same layer would read the inherited `A`. The importer substitutes the literal of an earlier non-secret set in the
  same layer; for an earlier secret / prepend / append it keeps `${A}` and reports Warning `same-layer-ref`.
- **Secrets.** A set with a literal (not only references) value whose name `is_secret_like` (`TOKEN`, `SECRET`,
  `PASSWORD`, `PASSWD`, `CREDENTIAL`, `API_KEY`, `PRIVATE`, `_KEY` suffix; case-insensitive) is marked `secret`.

**Lint.** Errors drop only their own statement; the rest of the paste still imports.

| Code | Severity | When |
|---|---|---|
| `cmd-subst` | Error | `$(…)` or backticks ("paste the value, not the command") |
| `arith` | Error | `$((…))` |
| `param-op` | Error | `${X:-y}`, `${#X}`, `${X/…}` and every other parameter operator |
| `special-param` | Error | `$1`, `$@`, `$?`, `$$`, `$!`, `$-`, `$*`, `$#` |
| `unterminated` | Error | an unclosed quote at the end of the paste |
| `bad-name` | Error | name fails `^[A-Za-z_][A-Za-z0-9_]{0,127}$` |
| `protected` | Error | `TERM`, `COLORTERM`, `TERM_PROGRAM*`, `ZENTERM_*` |
| `too-long` | Error | value over 32 KiB; paste over 256 KiB (whole paste) |
| `too-many` | Error | more than 256 entries in one layer |
| `ansi-escape` | Error | an unsupported escape inside `$'…'` |
| `operator` | Error | `&&`, `\|\|`, `\|`, `&`, `<`, `>` in a statement |
| `not-env` | Warning | any other command (`alias`, `source`, `if`, functions, `set -o`, `eval`, …): skipped |
| `same-layer-ref`, `empty-path-item` | Warning | above |
| `export-only`, `no-op`, `overrides`, `secret` | Info | above (`secret`: "stored in the keychain") |
| `no-layer` | Error | added by the Settings view (§2.2): the line targets a TAB / PAGE this Settings page has no layer for, or a layer that failed to load |
| `secret-plain` | Warning | added by the Settings view (§2.2): a secret-looking name where no keychain is available; imported as a plain value |

### 2.2 Settings paste box (`CHR-010`)

- The Environment section opens with a **Paste bash** box (monospace, multi-line, 4–12 visible lines, scrolls) above
  the variable list, with a placeholder showing `export`, `PATH` and `# @page` examples. Click or `⌘V` into it; typing,
  `Enter` (newline), arrows, `⌫`, `⌦`, `⌘⌫` (to line start) work. `⌘↩` imports, `Esc` leaves the box.
- **Live lint and preview**, re-parsed on every change: one line per diagnostic (`L3 · error · …`, colour by severity),
  then the parsed variables: name, op, value (`••••` for secrets), target layer chip, and `new` / `changed` / `same`
  against that layer's rows.
- **Import N variables** (primary button, also `⌘↩`) merges every parsed variable into its layer: a row with the same
  name is replaced (op, value, secret), other rows stay (DECIDE `paste_merges=true`); each touched layer is saved once
  through the existing `env.set` path. Afterwards the box keeps only the lines that had an Error (empty when there
  were none), so they can be fixed and imported again, and the status reads `Imported 5 → GLOBAL 3 · PAGE 2`.
  Disabled when nothing new or changed was parsed. Error lines are never imported.
- **Layers.** Lines before any marker go to the selected scope. `# @tab` / `# @page` without a TAB / PAGE in this
  Settings context are Errors for the lines they cover. New terminals resolve GLOBAL → TAB → PAGE as before; running
  shells are not changed (§4 of `ENV_SETTINGS_SPEC.md`), and the footer says so.
- **Secrets** are imported with the secret flag (keychain). Where secrets are unavailable (Linux), they import as
  plain values with a Warning on the line.
- **Copy as bash** next to the variable list copies the selected layer as `export` lines (`to_bash`), so a layer can be
  moved to another machine or edited elsewhere and pasted back.
- `+ Variable` and the row editor stay (CHR-007 behaviour unchanged) as the secondary path.

### 2.3 Theme switch and crash-safe preferences (`PLT-011` platform, `CHR-011` shell)

**Gap.** The dark theme exists (`DesignTokens::for_mode(Dark)`) but there is no control: the window follows the OS
appearance unless the user hand-edits `theme = "dark"` into `settings.toml`. The rail's collapsed state and the window's
size / position live only in memory, so a crash (or a quit) loses them.

- **Choices:** `System` (follow the OS appearance; no `theme` key), `Light`, `Dark`.
- **Controls:**
  - a theme button at the bottom of the rail, above the gear (moon in light mode, sun in dark mode): one click
    switches to the other theme and pins it;
  - View ▸ Theme ▸ System / Light / Dark (GPUI 0.2 menus carry no check state; Settings shows the current one);
  - Settings gains an **Appearance** section, above About, with the segmented control `[System | Light | Dark]`;
    it asks the shell through `HostRequest::SetTheme(Option<ThemeMode>)`.
- **Applied live** to every view (tab bar, panes, terminals, Settings), with no restart.
- **Saved at the moment of the change:**
  - The theme goes to `settings.toml` (`theme = "dark"` / `"light"`, removed for System). The write goes through
    `zenterm_config::write_theme`: `toml_edit`, comments and other keys kept, temp file + rename, mode 0600.
  - The rail's collapsed state and the window bounds (`x, y, w, h`, maximized / full-screen) go to
    `<data_dir>/ui-state.json` (JSON, temp file + rename, mode 0600). The rail is written on toggle; the bounds are
    written 300 ms after the last move or resize.
  - Nothing waits for a clean quit, so after a crash or `kill -9` the next start shows the same theme, rail and window.
- **Restore at start:** the theme pin comes from `zenterm_config::read_theme_pin(dir)`, which replaces the desktop's
  line scan. The bounds are restored only if they still intersect a display by at least 64 × 64 px; otherwise the
  window is centred at the default size. A missing or unreadable state file means defaults (logged at debug).
- **Already crash-safe (non-regression):** env layers (saved per edit or import), the pane layout and divider ratios
  (per action / per release), TAB / PAGE order, and pane font size (TRM-007, block meta).

### 2.4 Assembly and release (`MST-010`)

Workspace `1.3.1`; release build `Zenterm-1.3.1-arm64.dmg`; the desktop passes `ShellDeps::state_file` and reads the theme
pin through `read_theme_pin`. `docs/COMMUNITY_TESTING.md` gains the v1.3.1 probes:
- paste a block with `export`, `PATH=…:$PATH`, a `*_TOKEN`, `# @page` and a `$(…)` line; check the lint, the
  preview, Import and a new terminal;
- switch to Dark from the rail button, collapse the rail, move the window, `pkill -9 zenterm-desktop`, restart: it
  comes back dark, collapsed and in place. Release: commit, push `main`, tag `v1.3.1`, GitHub pre-release "Zenterm 1.3.1 (community testing)" with the
macOS assets (dmg, `zenterm-sh-*`, SBOM, `SHA256SUMS`); the Linux tarball is attached by `release-linux.yml` on publish.
The notes cover v1.2, v1.3 and v1.3.1 (v1.2.0 and v1.3.0 were never published).

## 3. Gates (headless; no real window, no focus stealing)

- `gate_plt_env_import.sh` (`PLT-010`): unit + black-box tests: every table row above; `.zshrc` / `.env` / README
  fixtures; self-reference → prepend / append; repeats compose; same-layer substitution; secrets; every lint code with
  its line; markers; `parse_bash(to_bash(l)) == l` on random layers (fixed-seed LCG); the import of a fixture resolved by
  `resolve` equals what `env -i HOME=… PATH=… bash -c 'source fixture; env'` exports for the touched names (bash runs only in the gate, on
  fixed fixtures, with the same inherited `HOME` / `PATH` given to `resolve`); non-regression `gate_plt_env.sh`.
- `gate_chr_settings_paste.sh` (`CHR-010`): GPUI test platform, real shell + real `SettingsView`: paste with `⌘V` into
  the box, lint lines and preview appear, `⌘↩` / the button imports, `env.set` once per touched layer, merge keeps other
  rows, markers fill TAB / PAGE, error lines stay out, the real daemon persists GLOBAL / TAB / PAGE and a new terminal
  resolves them, Copy as bash round-trips; non-regression `gate_chr_settings_env.sh`, `gate_chr_settings.sh`.
- `gate_plt_theme.sh` (`PLT-011`): `write_theme` keeps comments and other keys, removes the key for System, is atomic and
  0600, and round-trips through `read_theme_pin` and `Settings::load`; `HostRequest::SetTheme` exists; non-regression
  `gate_plt_env.sh`.
- `gate_chr_theme_state.sh` (`CHR-011`): GPUI test platform, real shell (+ real Settings view): the rail button flips the
  tokens and writes `settings.toml`; View ▸ Theme actions; the Settings Appearance control goes through
  `HostRequest::SetTheme`; System removes the key and follows the appearance. A "crash" (the app and window dropped
  without any quit hook) and a fresh shell on the same config dir and state file comes back with the same theme, rail
  state and window bounds. An off-screen or corrupt state file gives the defaults. Non-regression `gate_chr_bento.sh`,
  `gate_chr_settings_env.sh`.
- `gate_mst_v131_assembly.sh` (`MST-010`): dependencies, version, crate checks, non-regression of every v1.1–v1.3 item
  gate plus the four above, deny / audit / unsafe / secret scan, release build + dmg + codesign + `zenterm-jobd`, Linux
  compile check, stack validation. Publishing is the operator-authorised step after the gate, not part of it.
