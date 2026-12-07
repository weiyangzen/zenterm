# Zenterm v1.4.2 — External Paste UX, Bracketed Paste Fidelity, Image Paste & Finder Drop Spec

> **Status**: Normative specification (`C-ZT-V142-SPEC`) governing `term#TRM-011` and `top#MST-013` (`v1.4.2` minor append over `v1.4.1`).
> **Triggering Production Audit (`2026-12-07`, against `v1.4.1` commit `acc756b` and real `codex v0.174.0` / `zsh` / `vim`)**:
> Operator reported: *"复制进codex窗口能直接粘贴么 还要提示不是多此一举？你看看外部复制进去行为有哪里不对的"*
> Full audit of the external copy-paste path (`zenterm-vt/src/paste.rs`, `zenterm-vt/src/agent.rs`, `zenterm-term-view/src/{session.rs,view.rs,overlay.rs}`) uncovered **six concrete defects**:
> 1. **Spurious multi-line / trailing-newline confirmation modal when Bracketed Paste Mode (`DECSET 2004`) is active (`paste.rs:116-121`)**:
>    - `sanitize_paste(text, bracketed_mode)` unconditionally raised `"pastes multiple lines"` and `"ends with a newline (would run immediately)"` even when `bracketed_mode == true`.
>    - Real `codex` (`v0.174.0`), `claude`, `omp`, `vim`, `zsh`, `fish`, and `bash 5.1+` enable `\x1b[?2004h`. Inside `\x1b[200~...\x1b[201~]`, newlines are literal buffer text and **never execute** — making the `"would run immediately"` warning factually wrong and forcing an unnecessary confirmation modal on every multi-line prompt or line copied with a trailing newline.
> 2. **Shell-command regex false positives inside AI agent & alt-screen TUI composers (`paste.rs:126-129`, `session.rs:370-380`, `view.rs:622-629`)**:
>    - Pasting prose, prompts, stack traces, or code snippets mentioning `sudo`, `rm -rf`, `eval `, `curl ... | sh`, `chmod -R`, `git push -f`, `reboot`, or `shutdown` into `codex`/`claude`/`omp`/`vim` triggered `"looks dangerous: ..."` even though the foreground app is an interactive bracketed-paste composer/editor rather than a shell interpreter.
>    - In addition, `detect_agent` (`zenterm-vt/src/agent.rs`) did not recognize `omp` alongside `codex`/`claude`/`zenpi`/`opencode`.
> 3. **Unnormalized CRLF (`\r\n`) and bare CR (`\r`) inside bracketed paste → double blank lines (`paste.rs:112-114`, `session.rs:75-85`)**:
>    - `sanitize_paste` only normalized line endings when `!bracketed_mode`, and `paste_bytes` sent raw bytes inside `\x1b[200~...\x1b[201~]`.
>    - Empirically verified against real `codex v0.174.0`, `/bin/zsh` (`?2004h`), and `/usr/bin/vim` (`?2004h`): sending `\r\n` (standard clipboard format from browsers, Electron apps, Slack, VS Code, and Windows text) inside bracketed paste produced **double blank lines** (`a\n\nb\n\nc\n` in `vim`, doubled lines in `zsh`, garbled double-redraw in `codex`), whereas normalized `\n` rendered cleanly across all three.
> 4. **Clipboard image paste (`Cmd+V` with screenshot/image) silently dropped (`view.rs:889-899`)**:
>    - `TermBlockView::paste` only called `cx.read_from_clipboard().and_then(|i| i.text())`. When the clipboard holds an image (`ClipboardEntry::Image(_)`, e.g., macOS `Cmd+Ctrl+Shift+4` screenshot or "Copy Image") with no text entry, `Cmd+V` did nothing.
>    - `codex` (`tui/src/clipboard_paste.rs`: *"Paste an image with `ctrl+v` to attach it to your message"*), `claude`, and `omp` read native clipboard images on `Ctrl+V` (`0x16`). Forwarding `0x16` when `Cmd+V` sees an image-only clipboard inside an interactive bracketed-paste TUI/agent lets `Cmd+V` attach screenshots seamlessly without ever emitting stray `^V` at a plain shell prompt.
> 5. **Finder external file/screenshot drag-and-drop missing (`overlay.rs:571-611`)**:
>    - `TermBlockView` had no `.on_drop::<gpui::ExternalPaths>` handler, so dragging a file or screenshot from Finder/Desktop into `codex` or a terminal pane did nothing.
> 6. **`Cmd+Enter` swallowed while paste-confirmation sheet is open + stale IME preedit on paste (`view.rs:752-760`, `view.rs:889-899`)**:
>    - `view.rs:72` binds `cmd-enter` → `ConfirmPaste`, yet `key_down` only matched plain `enter` and called `cx.stop_propagation()` for everything else, silently swallowing `Cmd+Enter`.
>    - Active IME preedit (`self.preedit`) was not cleared when pasting, leaving stale marked text behind.

---

## 1. Security Invariants (Non-Negotiable — Threat Model T-05 Intact)

1. **Paste-Bracket Spoof Immunity**: Embedded 7-bit (`\x1b[200~`, `\x1b[201~`) and 8-bit (`\u{009B}200~`, `\u{009B}201~`) markers MUST ALWAYS be stripped repeatedly (preventing nested marker reassembly) and ALWAYS require user confirmation (`needs_confirm == true`), regardless of `bracketed_mode` or `PasteTarget`.
2. **Control-Character Hygiene**: C0 controls (except `\t`, `\n`, `\r`), DEL (`0x7F`), and C1 controls (`U+0080..=U+009F`) MUST ALWAYS be stripped and require confirmation (`needs_confirm == true`), regardless of `bracketed_mode` or `PasteTarget`.
3. **Oversize Confirmation**: Pastes exceeding `CONFIRM_ABOVE_BYTES` (1 MiB) MUST ALWAYS require confirmation, regardless of `bracketed_mode` or `PasteTarget`.
4. **Raw-PTY Newline Protection**: When `bracketed_mode == false` (`DECSET 2004` off), multi-line text and trailing newlines CAN execute immediately and MUST continue to require confirmation.
5. **Shell-Prompt Dangerous-Command Protection**: At a shell prompt (`PasteTarget::Shell`, i.e., `!alt_screen && agent.is_none()`, or whenever `!bracketed_mode`), dangerous command heuristics (`sudo`, `rm -rf`, `curl | sh`, `chmod -R 777`, `dd of=`, fork bomb, `eval`, etc.) MUST continue to require confirmation. All 8 frozen security paste fixtures (`platform/learn_fixtures/security/paste/*.json`), `gate_trm_vt.sh`, `gate_trm_closure.sh`, and `app/zenterm-desktop/src/probe/security.rs` MUST remain 100% green with zero weakening.
6. **Dropped-Path Safety**: External Finder drops MUST reject paths containing NUL or control characters, shell-quote paths containing whitespace or shell metacharacters, and wrap in bracketed-paste markers when `DECSET 2004` is active.
7. **`#![forbid(unsafe_code)]` & Anti-Cartesian Boundaries**: Zero `unsafe` code added; `term` leaf stays strictly isolated (`leaf ↛ leaf`).

---

## 2. Requirements (Normative)

### 2.1 Terminal Layer — `term#TRM-011` (`zenterm-vt`, `zenterm-term-view`)

1. **`zenterm-vt` (`paste.rs`, `agent.rs`, `lib.rs`)**:
   - Keep `PasteVerdict { pub text: String, pub needs_confirm: bool, pub reasons: Vec<String> }` backwards-compatible.
   - Add `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum PasteTarget { Shell, Composer }` and `pub fn sanitize_paste_for(text: &str, bracketed_mode: bool, target: PasteTarget) -> PasteVerdict`:
     - `pub fn sanitize_paste(text: &str, bracketed_mode: bool) -> PasteVerdict` delegates to `sanitize_paste_for(text, bracketed_mode, PasteTarget::Shell)`.
     - Line-ending normalization:
       - When `bracketed_mode == true`: normalize `\r\n` → `\n` and lone `\r` → `\n` (eliminates CRLF double blank lines in `codex`, `zsh`, `vim`).
       - When `bracketed_mode == false`: normalize `\r\n` → `\r` and `\n` → `\r` (as Enter sends).
     - Newline confirmation: raise `"pastes multiple lines"` / `"ends with a newline (would run immediately)"` **only when `!bracketed_mode`**.
     - Dangerous-command heuristics (`DANGEROUS`): check when `target == PasteTarget::Shell || !bracketed_mode`; skip for `PasteTarget::Composer` with `bracketed_mode == true`.
     - Structural T-05 checks (embedded `200~`/`201~` spoof markers, stripped C0/C1/DEL control chars, `> CONFIRM_ABOVE_BYTES`) ALWAYS apply and ALWAYS set `needs_confirm = true`.
   - `detect_agent` (`agent.rs`): recognize `"omp"` alongside `"claude"`, `"codex"`, `"zenpi"`, `"opencode"`.
2. **`zenterm-term-view` (`session.rs`, `view.rs`, `overlay.rs`)**:
   - `paste_bytes(text, bracketed)` (`session.rs`): when `bracketed == true`, normalize `\r\n` → `\n` and `\r` → `\n` before wrapping in `\x1b[200~...\x1b[201~]` so both `Cmd+V` and `zt send` (`prepare_inject_input`) never emit raw CRLF inside brackets.
   - `TermSession`:
     - Add `pub fn paste_target(&self, bracketed: bool, alt_screen: bool) -> PasteTarget`: returns `PasteTarget::Composer` iff `bracketed && (alt_screen || self.agent.is_some())`, else `PasteTarget::Shell`.
     - Add `pub fn paste_for(&mut self, text: &str, bracketed: bool, alt_screen: bool) -> PasteOutcome` calling `sanitize_paste_for(text, bracketed, self.paste_target(bracketed, alt_screen))`.
     - Keep `pub fn paste(&mut self, text: &str, bracketed: bool) -> PasteOutcome` delegating to `self.paste_for(text, bracketed, false)`.
     - Add `pub fn should_forward_clipboard_image(&self, bracketed: bool, alt_screen: bool) -> bool`: returns `true` iff `self.paste_target(bracketed, alt_screen) == PasteTarget::Composer`.
     - Add pure, unit-tested `pub fn format_dropped_paths(paths: &[std::path::PathBuf], shell: ShellKind) -> String`: drops empty/control-char/NUL paths, leaves simple safe paths (`[A-Za-z0-9_./:@+-]+`, not starting with `-`) unquoted, quotes any path with spaces or shell metacharacters via `quote_arg`, and joins with single spaces.
   - `TermBlockView` (`view.rs`, `overlay.rs`):
     - `paste_text`: reads both `mode_bracketed_paste()` and `mode_alt_screen()` from the terminal and routes via `self.session.paste_for(text, bracketed, alt_screen)`.
     - `paste`: returns early when a confirmation sheet (`pending_paste` or `link_confirm`) is open so GPUI action dispatch cannot leak a `Cmd+V` behind an open modal; clears any stale IME preedit (`self.preedit.clear()`). If `item.text()` is non-empty `Some(text)`, pastes text as before; else if `!self.search.is_open()` and `item.entries()` contains `ClipboardEntry::Image(_)` and `self.session.should_forward_clipboard_image(bracketed, alt_screen)`, writes `vec![0x16]` (`Ctrl+V`) to the PTY so `codex`/`claude`/`omp` attach the clipboard image directly.
     - `key_down` when `pending_paste().is_some()`: accept both plain `enter` AND `cmd-enter` (`ConfirmPaste`) to confirm, and `escape` to cancel.
     - `.on_drop::<gpui::ExternalPaths>` on the pane container (`overlay.rs`): formats dropped paths via `format_dropped_paths`, strips/normalizes via `paste_bytes` with current `mode_bracketed_paste()`, focuses the pane, and writes directly to the PTY without triggering a spurious confirmation sheet.

### 2.2 Desktop Assembly & Release — `top#MST-013` (`Cargo.toml`, `docs/`, `packaging/`)

- Bump workspace version to `1.4.2`.
- Update `docs/COMMUNITY_TESTING.md` with `v1.4.2` paste checks (multi-line & trailing-newline direct paste into `codex`, prose with `sudo`/`rm -rf` direct paste into `codex` vs shell-prompt confirmation, CRLF zero double blank lines, screenshot `Cmd+V` into `codex`, Finder drag-and-drop file path).
- Headless assembly gate `verify/gates/gate_mst_v142_assembly.sh` verifying `gate_trm_v142_paste.sh`, full `v1.1`–`v1.4.1` non-regression (including `gate_trm_vt.sh`, `gate_trm_closure.sh`, `gate_trm_v141.sh`), `cargo-deny`/`cargo-audit`/`unsafe_audit`/`secret_scan`, isolated release bundle build (`ZT_RELEASE_OUT=target/release-bundle-1.4.2`), `codesign --verify --deep --strict`, Linux `cargo-zigbuild` compile check, and `zt_validate_stack`.
