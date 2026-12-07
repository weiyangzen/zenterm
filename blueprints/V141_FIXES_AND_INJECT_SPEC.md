# Zenterm v1.4.1 — macOS Nerd Font Fallback, Clean TUI Probes & Opt-In `zt send` Safety Switch Spec

> **Status**: Normative specification (`C-ZT-V141-SPEC`) governing `plt#PLT-013`, `term#TRM-010`, `chrome#CHR-013`, and `top#MST-012` (`v1.4.1` minor append over `v1.4.0`).
> **Triggering Production Issues (`2026-12-07`)**:
> 1. **GitHub Issue #1 (`macOS：OMP 处理请求时，状态栏图标变成方框问号，结束后同一位置的图标恢复`)**:
>    - Root cause (empirically verified on macOS CoreText):
>      1. `Theme::mono_font()` (`targets/term/crates/zenterm-term-view/src/theme.rs:157`) sets `fallbacks: None` on the terminal `Font` (default `"Menlo"`). macOS CoreText refuses to run a global installed-font scan for **BMP Private Use Area (`U+E000..=U+F8FF`)** codepoints (`\u{F06D}` flame, `\u{F115}` folder, `\u{E70F}` context, `\u{F090}`/`\u{F08B}`/`\u{F0E4}`/`\u{F017}`/`\u{F155}` turn-stats icons) unless a covering font is explicitly present in `kCTFontCascadeListAttribute` (or cached on the same `CTLine`). However, CoreText *does* globally scan for **Supplementary PUA-A (`U+F0000..=U+FFFFD`)**, such as OMP's idle brand icon `icon.omp = U+F0D57`. Thus:
>         - Idle status bar starts with `U+F0D57` → CoreText scans and caches the user's Nerd Font on that `CTLine` → BMP PUA icons later on the same row render.
>         - During `Working…`, OMP replaces `U+F0D57` with Braille `⠋` (`U+280B` → `AppleBraille`) → no Plane-15 PUA char remains on that `CTLine` → BMP PUA icons fall straight to `LastResort` glyph 4 (box question mark `[?]`).
>         - On completion, `U+F0D57` returns so the status bar recovers, while the per-turn stats line (which contains only BMP PUA icons) stays `LastResort` permanently.
>      2. `settings.font_family` and `settings.font_size` in `settings.toml` (`zenterm-config`) were never wired into `DesignTokens.typography` in `app/zenterm-desktop/src/app.rs`, so user-configured Nerd Fonts were ignored.
> 2. **Bare `codex` Warning Toast (`裸进codex 有个错误提示什么的不知道啥意思得改`)**:
>    - Root cause (empirically verified against `codex-cli 0.173.0`):
>      - Bare `codex` immediately emits `\x1b]10;?\x1b\\` and `\x1b]11;?\x1b\\` (standard xterm OSC 10/11 dark/light theme queries).
>      - `zenterm-vt` strips them per Threat Model T-04 and emits `TermSignal::Blocked(BlockedKind::ColorQuery)`.
>      - `zenterm-term-view/src/session.rs:268-276` unconditionally converts every `TermSignal::Blocked(_)` into a user-visible warning toast, and `blocked_label()` lacked an arm for `ColorQuery`, falling into `_ => "unsafe control sequence"` → popping up `"Blocked terminal request: unsafe control sequence"` on every bare `codex` launch.
> 3. **Opt-In PTY Prompt Injection Safety Switch (`zt send` + Settings Double Confirmation)**:
>    - Operator ruling (`2026-12-07`): make `zt` PTY input injection (simulating human paste + optional Enter into an existing terminal pane) an **explicit opt-in security switch** (`term.allow_pty_inject`, default `false` / fail-closed). Turning it ON in Settings MUST require an **explicit second user confirmation** explaining the local-process injection risk.

---

## 1. Security Invariants (Non-Negotiable)

1. **Fail-Closed Default (`term.allow_pty_inject = false`)**: Out of the box, `zt send` and `HostRequest::SendToBlock(BlockCommand::InjectInput)` are hard-refused (`HostError::Refused`) with zero bytes written to any PTY.
2. **Double Confirmation on Enable (1-Click Disable)**: In Settings → Security, clicking the switch while OFF MUST NOT immediately persist `true`; it enters a pending confirmation state showing the security warning and requires an explicit click on **Confirm enable** (`Cancel` and `Esc` abort with zero config writes). Clicking the switch while ON disables it immediately (safe direction).
3. **UDS `0600` + `PEERCRED` Only — Never In-Band OSC**: `zt send` is served strictly over the authenticated local Unix Domain Socket (`zenterm-srv`). `zenterm-vt`'s `ZT_VERBS` allowlist (`osc.rs`) MUST NEVER include `"send"`; remote SSH output can never inject input into a local terminal even when `term.allow_pty_inject = true`.
4. **Paste-Spoof & Payload Hygiene (T-05 / T-07)**: `BlockCommand::InjectInput` rejects NUL bytes and payloads `> 256 KiB`, strips embedded `\x1b[200~` / `\x1b[201~` markers before bracketed-paste wrapping, requires an explicit `<block-id>` (never broadcast), and audit-logs only `(block_id, bytes, enter)` (never payload contents).
5. **Threat Model T-04 Preserved**: `zenterm-vt::Sanitizer` keeps default fail-closed stripping of `OSC 4/5/10..=19 ?`, `CSI 11..21 t`, `DECRQSS`, and `DCS`/`APC` with zero PTY reply bytes. Silencing routine capability/theme probe toasts happens exclusively in `TermSession` (`zenterm-term-view`), never by weakening the sanitizer.

---

## 2. Requirements (Normative)

### 2.1 Platform Layer — `plt#PLT-013` (`zenterm-config`, `zenterm-view-api`, `zenterm-srv`)

1. **`zenterm-config`**:
   - Add `Settings.font_fallbacks: Vec<String>` (default `[]`, validated: `<= 32` entries, each non-empty, no NUL, `<= 256` bytes).
   - Add `TermSettings.allow_pty_inject: bool` (default `false`).
   - Add atomic TOML-preserving helpers `write_pty_inject(dir: &Path, allow: bool) -> Result<(), ConfigError>` and `read_pty_inject(dir: &Path) -> bool` (in `platform/crates/zenterm-config/src/security.rs`, using `toml_edit::DocumentMut` + `SETTINGS_WRITE` + `atomic_write` at mode `0600`, mirroring `theme.rs`).
2. **`zenterm-view-api`**:
   - Add `#[serde(default)] pub mono_fallbacks: Vec<String>` to `Typography` (default `Vec::new()`).
   - Add `BlockCommand::InjectInput { text: String, enter: bool }`.
   - Add `HostRequest::SetPtyInject(bool)`.
3. **`zenterm-srv`**:
   - Extend the synchronous UDS `zt` dispatch surface (introduced in `PLT-012`) with `zt.send` gating: check live `read_pty_inject(&config_dir)` before dispatching `send`, returning a deterministic JSON-RPC error (`Refused: PTY input injection is disabled; enable it in Settings -> Security`) when `false` without ever touching the UI shell or PTY.

### 2.2 Terminal Layer — `term#TRM-010` (`zenterm-term-view`, `zenterm-sh`)

1. **macOS Nerd Font PUA Fallback & Typography Wiring (`zenterm-term-view`)**:
   - Add `targets/term/crates/zenterm-term-view/src/fonts.rs`:
     - Pure family ranking function `discover_nerd_fallbacks(installed: &[String], primary: &str, configured: &[String]) -> Vec<String>`:
       1. Start with `configured` entries (trimmed, deduped, excluding `primary`).
       2. Scan `installed` (from `TextSystem::all_font_names()`) and append matching Nerd Font / symbol families (excluding `primary` and duplicates) in priority tiers:
          - Tier 0: dedicated symbol-only Nerd Fonts (`Symbols Nerd Font Mono`, `Symbols Nerd Font`).
          - Tier 1: monospace Nerd Fonts (`*Nerd Font Mono*`, `*NerdFontMono*`, `* NFM`, `* NFM *`, `*NFM`).
          - Tier 2: general Nerd Fonts (`*Nerd Font*`, `*NerdFont*`, `* NF`, `* NF *`, `* NFP`, `* NFP *`).
          - Tier 3: Powerline/icon fallbacks (`PowerlineSymbols`).
     - Resolve and cache `Option<FontFallbacks>` once per `(mono_family, mono_fallbacks)` configuration; attach it to `Theme::mono_font(bold, italic)` so macOS CoreText includes the Nerd Font in `kCTFontCascadeListAttribute` across Regular, Bold, and Italic.
     - Safe primary-font resolution: if `tokens.typography.mono_family` is not installed, fall back cleanly to `"Menlo"` (macOS) / `"DejaVu Sans Mono"` (Linux).
     - `TermBlockView::set_tokens` invalidates `RenderState.metrics` and `RowCache` whenever `mono_family`, `mono_size`, or `mono_fallbacks` changes.
   - Regression test (macOS CoreText): register a real or minimal TTF Nerd Font containing BMP PUA (`U+F06D`, `U+F115`, `U+E70F`, `U+F090`) and Plane-15 (`U+F0D57`) glyphs and prove that shaping both the `Working…` row (`⠋ 2s \u{F06D} Opus \u{F115} ~/proj \u{E70F} 12%`) and the per-turn stats row (`\u{F090} 1.2k`) with primary `"Menlo"` resolves every BMP PUA icon from the Nerd Font (never `LastResort`) across Regular, Bold, and Italic.
2. **Clean TUI Startup Probe Handling (`zenterm-term-view/src/session.rs`)**:
   - Introduce `blocked_toast_message(kind: BlockedKind) -> Option<&'static str>` with an **exhaustive** match over all 12 `BlockedKind` variants (no `_ =>` catch-all):
     - Return `None` (silent `tracing::debug!` log only, zero toast) for routine TUI startup/capability probes: `ColorQuery`, `Decrqss`, `StringSequence`, `CsiWindowReport`, `Osc7Invalid`.
     - Return `Some(...)` (clear, specific warning toast, deduped once per kind per pane) for genuine security events:
       - `Osc52Read` → `"Blocked clipboard read (OSC 52)"`
       - `Osc52Oversize` → `"Blocked oversized clipboard write (OSC 52)"`
       - `Osc8Scheme` → `"Blocked unsafe hyperlink scheme (OSC 8)"`
       - `TitleReport` → `"Blocked title readback request (CSI 20/21t)"`
       - `ZtVerbDenied` → `"Blocked unauthorized zt command"`
       - `ControlCharsInOsc` → `"Blocked malformed OSC control sequence"`
       - `OscOverflow` → `"Blocked oversized OSC sequence"`
   - Unit test feeding the exact bare `codex` startup escape sequence (`\x1b[?2004h...\x1b]10;?\x1b\\\x1b]11;?\x1b\\`) through `Terminal::advance` → `TermSession::on_signals` proves **zero** toasts are produced while `zenterm-vt` still strips OSC 10/11 with zero PTY reply bytes; feeding `OSC 52 ; c ; ?` and `CSI 21 t` still produces their specific security warning toasts (and `CSI 21 t` produces exactly one toast, not two).
3. **`zt send` CLI & `InjectInput` Execution (`zenterm-sh` + `zenterm-term-view`)**:
   - `zenterm-sh`: add `zt send <block-id> [--enter] [--stdin | <text>...]` (also supporting `--block <id>` and `--text <text>`):
     - Strictly UDS-only (never in-band OSC); fails closed if daemon is unreachable or refuses (`allow_pty_inject = false`).
     - Validates non-empty payload (or `--enter` alone), no NUL bytes, `<= 256 KiB`.
     - `--json` outputs `{"ok": true, "block_id": "...", "bytes": N, "enter": bool}`.
   - `zenterm-term-view`: implement `BlockCommand::InjectInput { text, enter }` in `TermBlockView::handle_command`:
     - Strips embedded `\x1b[200~` and `\x1b[201~` (T-05); rejects NUL bytes and `> 256 KiB` (`HostError::Refused`).
     - Wraps `text` in `\x1b[200~...\x1b[201~]` when `terminal.mode_bracketed_paste()` is true (plain sanitized bytes otherwise).
     - When `enter == true`, writes `\r` after the text (as a separate write after a 30 ms settle pause when bracketed paste was used in live mode, or immediately in deterministic test mode / non-bracketed mode) so TUIs (`codex`, `claude`, `omp`) reliably submit the pasted prompt.

### 2.3 Chrome Layer — `chrome#CHR-013` (`zenterm-settings-view`, `zenterm-window-shell`)

1. **Settings → Security Card (`zenterm-settings-view`)**:
   - Add `targets/chrome/crates/zenterm-settings-view/src/view/security.rs` rendering a **Security** card above About (updating `ABOUT_ITEM` accordingly):
     - Displays **"Allow external PTY input (`zt send`)"** toggle reflecting `zenterm_config::read_pty_inject(&config_dir)`.
     - Clicking while `OFF` sets `pending_inject_confirm = true` without calling `HostRequest::SetPtyInject`; displays an inline warning confirmation panel explaining the risk with **`Confirm enable`** and **`Cancel`** buttons (`Esc` cancels).
     - Clicking **`Confirm enable`** sends `HostRequest::SetPtyInject(true)` and clears `pending_inject_confirm`.
     - Clicking while `ON` immediately sends `HostRequest::SetPtyInject(false)`.
     - Exposes test/inspection helper `SettingsView::pty_inject_state() -> (bool, bool)` (`(enabled, pending_confirm)`).
2. **WindowShell Wiring (`zenterm-window-shell`)**:
   - Handle `HostRequest::SetPtyInject(allow)` in `WindowShell::handle_request`: persist via `zenterm_config::write_pty_inject(&config_dir, allow)`, update cached `allow_pty_inject`, and toast on persistence error.
   - Add `WindowShell::set_typography(mono_family: Option<String>, mono_size: f32, mono_fallbacks: Vec<String>, ...)` and `WindowShell::set_pty_inject(bool)` so `app/zenterm-desktop` applies font settings at startup and on live `TOPIC_CONFIG_CHANGED` reloads (propagating updated `DesignTokens` to all mounted views).

### 2.4 Desktop Assembly & Release — `top#MST-012` (`app/zenterm-desktop`, `packaging`, `docs`)

- Bump workspace version to `1.4.1`.
- Wire `config.settings.font_family`, `config.settings.font_size`, and `config.settings.font_fallbacks` into `DesignTokens.typography` at startup and on `TOPIC_CONFIG_CHANGED`.
- Route UDS `zt.send` synchronously through `Hub` → `HostRequest::SendToBlock { block_id, cmd: BlockCommand::InjectInput { text, enter } }` **only** after verifying `read_pty_inject(&config_dir) == true`, auditing `(block_id, bytes, enter)` at `tracing::info!` (never payload text), and rejecting `"send"` from in-band OSC unconditionally.
- Safeguard `packaging/build_release.sh`: honor `ZT_RELEASE_OUT` (defaulting to `target/release-bundle`) and refuse to `rm -rf` a bundle directory containing a currently running `zenterm-desktop` or `zenterm-jobd` process unless `ZT_RELEASE_OUT` targets a separate path (so building never kills a live working Zenterm).
- Update `docs/COMMUNITY_TESTING.md` with v1.4.1 checks (OMP `symbolPreset: nerd` idle/Working…/stats icons, bare `codex` zero warning toast, Settings → Security double confirmation + `zt send --enter`).
- Headless assembly gate `verify/gates/gate_mst_v141_assembly.sh` proving all v1.4.0 + v1.4.1 invariants, full v1.1–v1.4.0 non-regression, `cargo-deny`/`cargo-audit`/`unsafe_audit`/`secret_scan`, release bundle build (using safe isolated output when `target/release-bundle/Zenterm.app` is live), codesign verify, Linux compile check, and `zt_validate_stack`.
