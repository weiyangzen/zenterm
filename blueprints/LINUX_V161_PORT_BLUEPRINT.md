# Zenterm Linux v1.6.1 — 1:1 Port Blueprint

> **Document ID**: `LNX-PORT-161` · **Version Lock**: `1.6.1`  
> **Single Source of Truth (macOS Baseline)**: `weiyangzen/zenterm` tag `v1.6.1`, commit `8df585560663a07a65a889c04ca6988f521b726c`  
> **Normative macOS References**: `blueprints/00_Master_Blueprint.md` through `05_Leaf_HotCwdFiles_Widgets_Blueprint.md`, `ARCHITECTURE_SPEC.md`, `ENV_SETTINGS_SPEC.md`, `V12_FIXES_SPEC.md`, `V13_BENTO_REORDER_SPEC.md`, `V131_ENV_PASTE_SPEC.md`, `V14_ZT_AGENTIC_LAYOUT_SPEC.md`, `V141_FIXES_AND_INJECT_SPEC.md`, `V142_PASTE_UX_SPEC.md`, `V15_TERMIUS_REPLACE_SPEC.md`, `V161_TERMIUS_GRILL_HARDENING_SPEC.md`, `learn/canon/zenterm_security_threat_model.md`, `learn/canon/zenpi_two_layer_tabs.md`, `docs/SHORTCUTS.md`  
> **Target Platform**: Linux `x86_64` (reference verification host: `sansha@192.168.50.220`, Ubuntu 24.04.4 LTS, kernel `7.0.0-44-generic`, 32 logical CPUs, 92 GiB RAM, Mesa Vulkan `25.2.8`, AMD Raphael iGPU + lavapipe software Vulkan)  
> **Display Backends**: X11 (`x11` GPUI feature, verified SSD via Xvfb + openbox) and Wayland (`wayland` GPUI feature, verified tiled SSD & floating CSD via Sway 1.9 headless + `grim`)
> **Rust Toolchain Lock**: `1.97.1` (`rust-toolchain.toml`), edition `2024`, workspace version `1.6.1`  
> **Blueprint Revision**: `rev 3 (2026-12-11)` — **FINAL (3/3 real-machine rounds passed on `192.168.50.220`, `GR1-1`..`GR3-4` resolved, 0 open Red defects).**

---

## 1. Mission, Non-Goals & Architectural Invariants

1. **macOS `v1.6.1` is the sole behavioral and visual reference.** Every feature, security boundary (`T-01`..`T-15`), Termius-parity workflow (`v1.5.0`–`v1.6.1`), durable job recovery, Hot-CWD explorer, dual-pane SFTP queue, agentic `zt` CLI command, and two-layer 34 px + 30 px chrome geometry must operate at 1:1 functional parity on Linux `x86_64`.
2. **Zero macOS regression.** All changes live inside the existing single workspace (`Cargo.toml`, 29 crates) under narrow `cfg` boundaries or genuinely shared correctness fixes. `KeyChord::label()` keeps returning macOS glyph strings so `shortcuts_doc_matches_bindings` stays frozen.
3. **Supply-chain & `unsafe` policy (`DEC-02`, `T-11`, `T-12`).**
   - Banned crates remain forbidden (`openssl-sys`, `wry`, `webkit2gtk`, `tauri`, `v8`, `deno_core`).
   - Workspace `[lints.rust] unsafe_code = "forbid"` stays enforced. Linux adds **zero** new `unsafe` blocks anywhere in the 29 crates.
   - Crate layering (`verify/lib/boundary_check.py`) remains strictly DAG-ordered (`platform/*` never depends on `targets/*` or `app/*`; sibling leaves never depend on each other).
   - Pure-Rust OS Secret Service reuses `oo7 = "0.5"` (already present in `Cargo.lock`, using `async-io` and pure-Rust crypto — zero `openssl-sys`, zero `unsafe`).
4. **Locked version.** Workspace `version` remains `"1.6.1"`. Release artifacts follow `zenterm-1.6.1-x86_64-linux.tar.gz` (plus `.sha256`), `zenterm-sh-x86_64-unknown-linux-musl`, and `zenterm-sh-aarch64-unknown-linux-musl`.
5. **Out of scope for `v1.6.1`:** Windows DX12/WSL2 (covered in `WINDOWS_V161_PORT_BLUEPRINT.md`), mobile FFI, `v2.0` cloud sync, `.deb`/Flatpak/Snap store publication (tarball + `.desktop` installer helper are in scope), hardware verification of physical RS-232 UART / remote `mosh-server` if absent from `50.220`.

---

## 2. Empirical Baseline on `192.168.50.220` (Commit `8df585560663`)

Measured before any code edits:

| Check | Baseline Result | Root Cause |
|---|---|---|
| `cargo build --release --locked -p zenterm-desktop -p zenterm-sh -p zenterm-durable-job` | PASS (`1m 17s` cold on 32 cores; `zenterm-desktop` 113M unstripped, `zenterm-jobd` 3.8M, `zenterm-sh` 4.4M) | Baseline compiles via vendored `packaging/vendor/xattr-0.2.3`. |
| `Xvfb + openbox` X11 first frame (auto Vulkan / `lvp_icd.json`) | PASS (`ZT_FIRST_FRAME`, `main_to_run_ms=92.8`, `window_open_ms=157.6`, `first_frame_ms=158.0`) | Note: Mesa 25.2 on Ubuntu 24.04 names ICD `/usr/share/vulkan/icd.d/lvp_icd.json` (no `.x86_64` suffix). |
| `cargo test -p zenterm-shell-integration --test security_cd` | **FAIL** (`adversarial_absolute_paths_land_exactly` on `"bang'!x"`) | `security_cd.rs:224-230` generated `cd_command(ShellKind::Bash, ...)` (emitting ANSI-C `$'...'` to dodge bash history expansion) and fed it to `/bin/sh`, which is `dash` on Ubuntu 24.04 (whereas `/bin/sh` on macOS is `bash`). |
| `cargo test -p zenterm-vt --lib` | **FAIL** (`prompt_marks_survive_growing_rows_and_cols_together`, `history 10: resize 24x80 -> 45x120`: `["filler 8", "$ one"]` vs `["$ one", "$ two"]`) | Passes on macOS, fails deterministically on Ubuntu glibc allocator — `zenterm-vt` prompt mark re-anchoring relies on unstable row identity during `alacritty_terminal` resize (exact root cause to inspect and fix cleanly for all OSes in `LNX-009`). |
| `zenterm-secrets::KeychainStore` | **STUB** (`SecretError::Unavailable`) | `platform/crates/zenterm-secrets/src/keychain.rs:26,87-104` only implements `target_os = "macos"`. |
| Window chrome, shortcuts, input paste, probes | **MACOS-ONLY UX / GAPS** | Cataloged in §§3–6 below. |

---

## 3. Full 29-Crate 1:1 Parity Matrix (macOS `v1.6.1` → Linux `v1.6.1`)

| Layer | Crate | macOS `v1.6.1` Baseline | Linux `v1.6.1` Gap | Action ID |
|---|---|---|---|---|
| Platform | `zenterm-view-api` | Tokens (`Menlo` / `.SystemUIFont`), `ConnectionRef`, view traits | `ui_family = "Inter"` often absent; lacks cross-platform shortcut display helper (`⌘` vs `Ctrl+Shift+`) & `AltGr`-safe modifier predicate helper | `LNX-003`, `LNX-005` |
| Platform | `zenterm-core` | Pure-Rust domain models | None blocking | Parity (verify) |
| Platform | `zenterm-store` | SQLite WAL, `0700`/`0600`, `nlink <= 1`, `SQLITE_OPEN_NOFOLLOW` | Verify full tests under Linux ext4/tmpfs | Parity (verify) |
| Platform | `zenterm-wps` | Event bus | Pure Rust | Parity (verify) |
| Platform | `zenterm-rpc` | UDS `0600` in `0700` dir, `LOCAL_PEERCRED` | Already implements `SO_PEERCRED` (`src/peer.rs:28-36`); add explicit Linux self-test covering UID + PID match & mode enforcement | `LNX-010` |
| Platform | `zenterm-secrets` | macOS Keychain (`security-framework`), service `zenterm.<svc>` | **Stub returning `Unavailable`**. Implement FreeDesktop Secret Service over D-Bus via `oo7 = "0.5"` (`dbus::Service`, unlocked default/login collection, fail-closed `Unavailable`/`Backend` when bus or unlocked keyring absent — **zero plaintext fallback**) | `LNX-001` |
| Platform | `zenterm-config` | `~/.config/zenterm`, `0700`/`0600`, `notify` watcher | `Cargo.toml:20` enables `notify/macos_fsevent` unguarded → target-gate `macos_fsevent` to macOS; harden `ensure_private_dir` to reject symlinked dirs & foreign UID on Unix; add `MAX_SOCKET_PATH_BYTES` + `XDG_RUNTIME_DIR` preferred fallback when `~/.config/zenterm/rpc.sock` exceeds 100 bytes | `LNX-002` |
| Platform | `zenterm-layout` | Atomic Bento tiling solver | Pure Rust | Parity (verify) |
| Platform | `zenterm-cwd` | 5-level Hot-CWD chain, OSC 7 / 16162 | Pure Rust | Parity (verify) |
| Platform | `zenterm-conn` | `russh` 0.66, `ProxyJump`, `ProxyCommand`, `SSH_AUTH_SOCK`, `known_hosts` `0600`, SFTP, Serial (`/dev/tty*`), Telnet, Mosh, telemetry | Ensure `known_hosts` creation & tighten pre-existing loose perms; verify loopback SSH + TOFU + MITM fail-closed + SFTP + agent auth on `50.220` | `LNX-010` |
| Platform | `zenterm-fs` | `LocalVfs` (`O_NOFOLLOW`, atomic rename, `trash`), `SftpVfs`, `TransferEngine` | Already POSIX-native; verify `trash` / `O_NOFOLLOW` / `ELOOP` / `chmod` on Linux | `LNX-010` |
| Platform | `zenterm-srv` | Headless daemon, `SIGTERM`/`SIGINT`, `0600` logs & env index, Vault RPC | `vault_rpc.rs:268-274` writes `.ztvault` before `chmod 0600` → write atomically with `0600` temp file + rename; wire real `KeychainStore` (via `LNX-001`) | `LNX-001`, `LNX-002` |
| Platform | `zenterm-vault` | Argon2id + AES-256-GCM `.ztvault`, CRDT merge | Pure Rust | Parity (verify) |
| Term | `zenterm-vt` | `alacritty_terminal` 0.26, T-02/T-03/T-04/T-05/T-14 | Fix `prompt_marks_survive_growing_rows_and_cols_together` deterministic failure under glibc Linux | `LNX-009` |
| Term | `zenterm-pty` | `portable-pty`, `libproc` cwd/name, `SIGHUP`/`SIGKILL` | Fix `signal_number()` (`src/pty.rs:372-393`) for non-English glibc locales (use numeric/English-safe fallback without losing `SIGKILL`/`SIGTERM`); `/proc/<pid>/cmdline` argv0 basename fallback when `/proc/<pid>/comm` hits 15-byte truncation; guard `LANG=en_US.UTF-8` injection against host locale availability (fallback `C.UTF-8` on Linux when `en_US.UTF-8` absent) | `LNX-002` |
| Term | `zenterm-durable-job` | `zenterm-jobd`, `0600` socket, `SO_SNDBUF`/`SO_RCVBUF` 1 MiB, crash reattach | Prefer `XDG_RUNTIME_DIR` (if private `0700` owner-matched dir and within 100-byte `sun_path`) before `/tmp/zenterm-<uid>/jobs.sock` in `default_socket_path()`; enforce `MAX_SOCKET_PATH_BYTES` | `LNX-002` |
| Term | `zenterm-shell-integration` | zsh/bash/fish hooks, injection-proof `quote_arg` / `cd_command` | Fix `tests/security_cd.rs:224-230` so `ShellKind::Bash` runs under `bash` (and add matching `ShellKind::Other` check under `/bin/sh` `dash`); verify `zenterm.bash`, `zenterm.zsh`, `zenterm.fish` live on `50.220` | `LNX-009` |
| Term | `zenterm-term-view` | Terminal GPUI view, shortcuts, clipboard text+image, DnD, fonts, session log | Bind Linux `Ctrl+Shift+C/V/F/A`, `Ctrl+Alt+K` (clear), `Ctrl+=/Ctrl+-/Ctrl+0` (zoom), `Ctrl+Click` OSC 8 links, `Ctrl+Enter` paste confirm (preserving `Super` fallback & keeping bare `Ctrl+<letter>` routed to PTY!); font fallback chain including `JetBrainsMono Nerd Font`, `JetBrains Mono`, `Symbols Nerd Font Mono`, `DejaVu Sans Mono`, `Liberation Mono`, `Noto Sans Mono`, `Noto Sans CJK SC`; shell fallback `$SHELL` → `/bin/bash` → `/bin/sh` | `LNX-003`, `LNX-005` |
| Term | `zenterm-sh` | Static `zt` CLI helper (≤ 6 MB) | Build & verify native GNU + static `x86_64-unknown-linux-musl` / `aarch64-unknown-linux-musl` helpers (≤ 6 MB) | `LNX-008` |
| Chrome | `zenterm-workspace-model` | Layer 1/2 model, `git worktree` argv-only | Verify all unit & worktree tests on Linux `git` | Parity (verify) |
| Chrome | `zenterm-two-layer-tabbar` | 34 px L1 + 30 px L2 tabs, drag-reorder, `keys.rs` | Remove empty 78 px leading inset on non-macOS (use compact 8 px inset); add subtle left in-window app-menu trigger callback slot & right-aligned client window controls (`−`, `□`/`❐`, `×` with `WindowControlArea::{Min,Max,Close}`) + right-click `window.show_window_menu`; add Linux/Windows chrome chord mapping (`route_platform_chrome`) + `KeyChord::platform_label()` (keeping `KeyChord::label()` macOS-frozen); fix AltGr & `"return"` in inline rename | `LNX-003`, `LNX-004` |
| Chrome | `zenterm-window-shell` | Window options, menus, palette, auth modal, overlays, rail, motion | Set `window_decorations: Some(WindowDecorations::Client)` when transparent titlebar is active on Linux (with `client_inset` resize border and tiled fallback, matching GPUI 0.2.2 X11/Wayland behavior); guard macOS-only `Services`/`Hide` menus; render in-window popup application menu from L1 `≡` button (New Folder/Host Tab, New Terminal Page, New Worktree Page, Split Right/Down, Balance Panes, Toggle Broadcast, Toggle Widget Rail, Theme System/Dark/Light, Settings, Full Screen, Quit); wire Linux app bindings (`Ctrl+Shift+Q`, `Ctrl+,`, `F11`, `Ctrl+Shift+\`, `Ctrl+Shift+K`/`P`); support plain `Ctrl+V` / `Ctrl+C` / `Ctrl+A` / `Ctrl+Enter` + AltGr in Auth modal & Command Palette; replace hardcoded `⌘`/`⇧⌘O`/`⌘M`/`⌘\` literals with platform helper; forward platform edit chords from menu actions; query Linux `reduce-motion` (`gsettings` / `GTK_ENABLE_ANIMATIONS` fallback, non-blocking); fix `palette.rs:285` serial regex (`^COM[0-9]+$` instead of prefix `"COM"` matching `compute-1`) | `LNX-003`, `LNX-004`, `LNX-005` |
| Chrome | `zenterm-settings-view` | Settings modal, env editor, paste-bash, appearance, security, about | Wire `EnvBackend::secrets_available()` dynamically to `zenterm_secrets::KeychainStore::is_supported_runtime()` (probing D-Bus Secret Service availability on Linux instead of hardcoded `cfg!(target_os = "macos")`); update macOS-only copy (`env.rs:22`, `appearance.rs:72`, `paste.rs:393`); enable plain `Ctrl+V`/`Ctrl+C`/`Ctrl+A`/`Ctrl+Enter` + AltGr in `view/mod.rs`, `input.rs`, `text.rs`, `paste.rs` | `LNX-001`, `LNX-003`, `LNX-005` |
| Chrome | `zenterm-hosts-view` | Vault CRUD, Ed25519 keygen, SSH config, Tunnels, Snippets, Multi-Host, Templates, Sync | Write `remove_known_host_line` & `export_ztvault_file` atomically with `0600` temp file + rename (eliminate brief world-readable race); enable plain `Ctrl+V`/`Ctrl+C`/`Ctrl+A` + AltGr in inputs; OS-appropriate serial placeholder (`/dev/ttyUSB0` on Linux, `/dev/cu.usbserial` on macOS, `COM3` on Windows) | `LNX-002`, `LNX-003`, `LNX-005` |
| Files | `zenterm-files-model` | Hot-CWD FS state, Dual-Pane model, Git overlay | Verify tests on Linux | Parity (verify) |
| Files | `zenterm-file-preview` | 41 tree-sitter grammars, Markdown/SVG/CSV/image/edit | Verify tests on Linux | Parity (verify) |
| Files | `zenterm-files-view` | Single-pane Hot-CWD & Dual-Pane SFTP UI, preview quick-edit | Bind Linux `Ctrl+F`, `Alt+Up`/`Ctrl+Shift+Up` (enclosing), `Alt+Left`/`Alt+Right` (back/forward), `Ctrl+H`/`Ctrl+Shift+.` (hidden files), `Ctrl+S` (quick-edit save); replace hardcoded `⌘[`/`⌘]`/`⌘↑`/`⌘S` hints with platform labels; fix AltGr in filter input; surface dual-pane `apply_chmod` failures as a UI toast instead of log-only `warn!` | `LNX-003`, `LNX-005` |
| Files | `zenterm-side-widgets` | Local + remote SSH sysinfo & process viewer | Verify Linux `sysinfo` sampling & signal sending (`SIGTERM`/`SIGKILL`) | Parity (verify) |
| App | `zenterm-desktop` | Entrypoint, daemon wiring, `zenterm-jobd` spawn, `ConnManager`, `zt`, golden, probes | Fix `probe/security.rs:204` (use `zsh` → `bash`, fail if neither runnable rather than `let _ =`) & `probe/security.rs:277` (fallback to `ss -H -ltnup` / `/proc/net/{tcp,tcp6,udp,udp6}` when `lsof` is absent; fail if no socket probe succeeds — zero silent false-pass!); fix `probe/hotcwd.rs:38` (detect shell kind instead of hardcoding `ShellKind::Zsh`); update `probe/perf.rs:219` to dispatch platform chord; fix `packaging/linux/zenterm.desktop` (`StartupWMClass=dev.zenterm` matching `app_id`); add `packaging/linux/build_linux_release.sh` & `packaging/linux/install_user.sh` | `LNX-006`, `LNX-007`, `LNX-008` |

---

## 4. Security Threat Model Parity (`T-01`..`T-15`)

| Threat | macOS `v1.6.1` Control | Linux `v1.6.1` Control | Verification on `192.168.50.220` |
|---|---|---|---|
| `T-01` IPC hijack | `0600` UDS in `0700` dir, `LOCAL_PEERCRED`, zero TCP/UDP | `0600` UDS in `0700` dir, `SO_PEERCRED` (UID + PID), zero TCP/UDP | Unit tests + live `ss -tulpn` / `/proc/<pid>/fd` + `stat -c %a` |
| `T-02` OSC 52 | Block `?` readback, ≤ 64 KiB write cap, focus-gated | Identical (`zenterm-vt`) | `cargo test -p zenterm-vt` + `--probe security` |
| `T-03` OSC 8 | Scheme allowlist, bidi/ctrl strip, host-mismatch badge, `⌘+click` | Same + `Ctrl+Click` opening via `cx.open_url` (`xdg-open`/portal) | `cargo test -p zenterm-vt` + code audit |
| `T-04` Report leaks | Block CSI 21t/18t/14t, DECRQSS, OSC 4/10/11/12 `?` | Identical (`zenterm-vt`) | `cargo test -p zenterm-vt` + `--probe security` |
| `T-05` Paste escape | Strip `200~`/`201~`, C0/C1, CRLF→LF, `Composer` vs `Shell` | Identical (`zenterm-vt`, `zenterm-term-view`) + `Ctrl+Shift+V` path | `cargo test -p zenterm-vt -p zenterm-term-view` |
| `T-06` SSH MITM & agent | `russh` strict `known_hosts`, fail-closed MITM, agent fwd off by default | Identical (`SSH_AUTH_SOCK`), `0600` `known_hosts` | `cargo test -p zenterm-conn` + loopback SSH test |
| `T-07` Secrets at rest | macOS Keychain (`security-framework`), `SecretString`, zero plaintext | **D-Bus FreeDesktop Secret Service via `oo7 = "0.5"`** (`org.freedesktop.secrets`, collection `default`, service attr `zenterm.<svc>`, account attr `<account>`). Auto-unlocks only if session allows non-interactive unlock (`collection.is_locked()`); returns `SecretError::Unavailable` / `Backend` when no bus or locked — **never** writes plaintext to disk. Atomic `0600` temp+rename for `.ztvault` export and `known_hosts` edit | Dedicated live test under `dbus-run-session` + unlocked `gnome-keyring-daemon` (round-trip `set`/`get`/`delete` + missing-bus fail-closed test) |
| `T-08` VFS traversal | `O_NOFOLLOW`, canonical parent check, trash-first delete | Identical (`O_NOFOLLOW | O_CLOEXEC`, FreeDesktop trash) | `cargo test -p zenterm-fs -p zenterm-files-model` |
| `T-09` Markdown/SVG XSS | Pure-Rust CommonMark + `resvg`, no external href, no JS | Identical | `cargo test -p zenterm-file-preview` |
| `T-10` Git worktree injection | Charset allowlist, argv-only `git`, `GIT_CONFIG_GLOBAL=/dev/null` | Identical | `cargo test -p zenterm-workspace-model` |
| `T-11` Supply chain | `Cargo.lock`, `--locked`, no `openssl-sys`/WebView | Reuses `oo7 0.5` already in `Cargo.lock`; zero `openssl-sys` | `cargo tree` banned-crate check |
| `T-12` `unsafe` drift | `unsafe_code = "forbid"`, allowlist `{zenterm-pty, zenterm-secrets}` | Zero `unsafe` lines added for Linux | `python3 verify/lib/unsafe_audit.py` |
| `T-13` Busy-PTY `cd` | Only on `shell:state == "ready"`, shell-specific quoting | Identical + verified on Ubuntu `dash`, `bash`, `zsh`, `fish` | `cargo test -p zenterm-shell-integration` |
| `T-14` VT DoS | Bounded parser, 100 MB flood budget | Identical | `cargo test -p zenterm-vt` + `--probe flood` |
| `T-15` Store tampering | `0700`/`0600`, `O_NOFOLLOW`, `nlink <= 1`, quarantine on bad restore | Identical + symlinked config dir rejection | `cargo test -p zenterm-store -p zenterm-config` |

---

## 5. Linux Keyboard Shortcut Contract (Terminal Supremacy Preserved)

Bare `Ctrl+<letter>` (e.g. `Ctrl+C`, `Ctrl+D`, `Ctrl+W`, `Ctrl+R`, `Ctrl+L`, `Ctrl+K`, `Ctrl+A`, `Ctrl+E`, `Ctrl+Z`, `Ctrl+\`) **always** passes directly to the focused terminal PTY.

| Scope | Action | macOS (`v1.6.1`) | Linux (`v1.6.1`) | Display Label (Linux) |
|---|---|---|---|---|
| Term | Copy | `⌘C` | `Ctrl+Shift+C` (also `Super+C`) | `Ctrl+Shift+C` |
| Term | Paste (text + agent image `0x16`) | `⌘V` | `Ctrl+Shift+V` (also `Super+V`) | `Ctrl+Shift+V` |
| Term | Scrollback search | `⌘F` | `Ctrl+Shift+F` | `Ctrl+Shift+F` |
| Term | Select all | `⌘A` | `Ctrl+Shift+A` | `Ctrl+Shift+A` |
| Term | Clear scrollback | `⌘K` | `Ctrl+Alt+K` (also `Super+K`) | `Ctrl+Alt+K` |
| Term | Font larger / smaller / reset | `⌘=` / `⌘-` / `⌘0` | `Ctrl+=` (`Ctrl+Shift++`) / `Ctrl+-` / `Ctrl+0` | `Ctrl+=` / `Ctrl+-` / `Ctrl+0` |
| Term | Previous / next prompt | `⌘↑` / `⌘↓` | `Ctrl+Shift+Up` / `Ctrl+Shift+Down` | `Ctrl+Shift+↑` / `↓` |
| Term | Scrollback top / bottom | `⇧Home` / `⇧End` | `Shift+Home` / `Shift+End` | `Shift+Home` / `End` |
| Term | Word back / forward / del word | `⌥←` / `⌥→` / `⌥⌫` / `⌥⌦` | `Alt+←` / `Alt+→` / `Alt+Backspace` / `Alt+Delete` | `Alt+←` / `→` |
| Term | Newline in agent composer | `⇧↩` | `Shift+Enter` | `Shift+Enter` |
| Term | Open OSC 8 hyperlink | `⌘+Click` | `Ctrl+Click` | `Ctrl+Click` |
| Term | Confirm paste sheet | `↩` / `⌘↩` | `Enter` / `Ctrl+Enter` | `Ctrl+Enter` |
| L1 TAB | Jump TAB 1–9 | `⌥⌘1`…`9` | `Alt+Shift+1`…`9` (also `Super+Alt+1`…`9`) | `Alt+Shift+1`…`9` |
| L1 TAB | Prev / next TAB | `⌥⌘[` / `⌥⌘]` | `Ctrl+Alt+[` / `Ctrl+Alt+]` | `Ctrl+Alt+[` / `]` |
| L1 TAB | Open folder / host as new TAB | `⇧⌘O` | `Ctrl+Shift+O` | `Ctrl+Shift+O` |
| L1 TAB | Move TAB left / right | `⌥⇧⌘←` / `⌥⇧⌘→` | `Ctrl+Alt+Shift+Left` / `Right` | `Ctrl+Alt+Shift+←` / `→` |
| L1 TAB | Close TAB | `⌥⌘W` | `Ctrl+Alt+W` | `Ctrl+Alt+W` |
| L2 PAGE | Jump PAGE 1–9 | `⌘1`…`9` | `Alt+1`…`9` | `Alt+1`…`9` |
| L2 PAGE | Prev / next PAGE | `⇧⌘[` / `⇧⌘]`, `⌃⇧⇥` / `⌃⇥` | `Ctrl+Shift+Tab` / `Ctrl+Tab`, `Ctrl+PageUp` / `Ctrl+PageDown` | `Ctrl+Tab` |
| L2 PAGE | New terminal PAGE | `⌘T` | `Ctrl+Shift+T` | `Ctrl+Shift+T` |
| L2 PAGE | New `git worktree` PAGE | `⇧⌘T` | `Ctrl+Alt+T` | `Ctrl+Alt+T` |
| L2 PAGE | Close focused pane | `⌘W` | `Ctrl+Shift+W` | `Ctrl+Shift+W` |
| L2 PAGE | Close active PAGE | `⇧⌘W` | `Ctrl+Alt+Shift+W` | `Ctrl+Alt+Shift+W` |
| L2 PAGE | Move PAGE left / right | `⇧⌘←` / `⇧⌘→` | `Ctrl+Shift+Left` / `Ctrl+Shift+Right` | `Ctrl+Shift+←` / `→` |
| Pane | Split right / down | `⌘D` / `⇧⌘D` | `Ctrl+Shift+D` / `Ctrl+Alt+D` | `Ctrl+Shift+D` / `Ctrl+Alt+D` |
| Pane | Magnify / restore | `⌘M` / `⇧⌘↩` | `Ctrl+Shift+M` / `Ctrl+Shift+Enter` | `Ctrl+Shift+M` |
| Pane | Hot-CWD Files / Dual SFTP | `⌘E` | `Ctrl+Shift+E` | `Ctrl+Shift+E` |
| Pane | Balance all panes | `⇧⌘E` | `Ctrl+Alt+E` | `Ctrl+Alt+E` |
| Pane | Next / prev pane | `⌘]` / `⌘[` | `Ctrl+Shift+]` / `Ctrl+Shift+[` | `Ctrl+Shift+]` / `[` |
| Pane | Directional pane focus | `⌥⌘←→↑↓` | `Ctrl+Alt+Left/Right/Up/Down` | `Ctrl+Alt+←→↑↓` |
| Pane | Command Palette / Quick Connect | `⇧⌘K` | `Ctrl+Shift+K` (and `Ctrl+Shift+P`) | `Ctrl+Shift+K` |
| App | Quit | `⌘Q` | `Ctrl+Shift+Q` (+ WM `Alt+F4`) | `Ctrl+Shift+Q` |
| App | Settings | `⌘,` | `Ctrl+,` | `Ctrl+,` |
| App | Full screen | `⌃⌘F` | `F11` | `F11` |
| App | Toggle widget rail | `⌘\` | `Ctrl+Shift+\` (preserves terminal `Ctrl+\` SIGQUIT) | `Ctrl+Shift+\` |
| UI Inputs | Copy / Paste / Select All / Save / Submit | `⌘C/V/A/S/↩` | `Ctrl+C/V/A/S/Enter` (+ `Ctrl+Shift+V` paste); AltGr (`Ctrl+Alt`) passes text unmodified | `Ctrl+S`, `Ctrl+Enter` |
| Files view | Filter / Back / Forward / Up / Hidden | `⌘F` / `⌘[` / `⌘]` / `⌘↑` / `⌘.` | `Ctrl+F` / `Alt+←` / `Alt+→` / `Alt+↑` / `Ctrl+H` (and `Ctrl+.`) | `Alt+←` / `Alt+→` / `Alt+↑` |

---

## 6. Window Chrome & Packaging Spec (Linux `v1.6.1`)

1. **Client-side decorations (`zenterm-window-shell/src/window.rs`, `zenterm-two-layer-tabbar`).**
   - On Linux (`target_os = "linux"`), keep the 34 px Layer-1 TAB bar + 30 px Layer-2 PAGE bar with identical colors, radii, borders, and typography from `DesignTokens::{dark, light}`.
   - Remove the 78 px macOS traffic-light spacer (`l1_inset` returns `8.0 px` on non-macOS).
   - Place a compact 26×24 px `≡` menu trigger on the far left of Row 1 (`on_mouse_down` so row drag listeners cannot swallow it) opening an overlay dropdown exposing all macOS application menu items (excluding macOS-only Services / Hide / Hide Others / Show All). Always shown on Linux because no global macOS menu bar exists.
   - Gate the right-aligned 36×34 px window buttons (`−`, `□`/`❐`, `×` with `WindowControlArea::{Min, Max, Close}`) strictly on `matches!(window.window_decorations(), Decorations::Client { .. })` (`GR1-1`). When GPUI falls back to `Decorations::Server` (uncomposited X11 WMs such as Openbox, or SSD Wayland compositors such as KDE/Sway), omit client `−`/`□`/`×` buttons so double titlebars never appear.
   - Use `WindowBackgroundAppearance::Opaque` and `vibrancy = false` on Linux (`GR1-4`) because `Blurred` over uncomposited X11 windows produces muddy translucent Layer-1 tabbar surfaces.
   - Collapse Files explorer breadcrumbs at `max_full = 4, keep_tail = 2` on non-macOS (`GR1-3`) so wider Linux sans-serif glyph metrics (`DejaVu Sans` / `Liberation Sans`) never clip the active leaf directory beside `>_ cd here` and `⇄ Dual`.
   - Pass `window_decorations: Some(WindowDecorations::Client)` when transparent titlebar is active, keeping `appears_transparent: true` and `traffic_light_position: None` on non-macOS; right-clicking empty drag space calls `window.show_window_menu(ev.position)`.
2. **Fonts.**
   - Default `ui_family` on Linux: `"Ubuntu"` / fontconfig `"sans-serif"` (clean fallback instead of missing `"Inter"`).
   - Default `mono_family` on Linux: `"DejaVu Sans Mono"` with fallback stack `["JetBrainsMono Nerd Font", "Symbols Nerd Font Mono", "JetBrains Mono", "Liberation Mono", "Noto Sans Mono", "Noto Sans CJK SC", "monospace"]`.
3. **Desktop entry & release packaging (`packaging/linux/`).**
   - Update `packaging/linux/zenterm.desktop`: `StartupWMClass=dev.zenterm` (matching `app_id: Some("dev.zenterm")`).
   - Add `packaging/linux/build_linux_release.sh`: builds stripped `zenterm-desktop`, `zenterm-jobd`, `zt` (`zenterm-sh`), packages `target/release-bundle-linux-1.6.1/zenterm-1.6.1-x86_64-linux.tar.gz` + `.sha256` with `.desktop`, 256×256 PNG icon, `install.sh` (installs into `~/.local/{bin,share/applications,share/icons}`), `LICENSE`, `NOTICE`, `README.md`, `docs/COMMUNITY_TESTING.md`.
   - Optionally build static musl `zenterm-sh-x86_64-unknown-linux-musl` (≤ 6 MB) when toolchain linker permits.

---

## 7. Work Items & Blocking Verification Gate (`verify/gates/gate_linux_v161.sh`)

| ID | Scope | Owned Paths | Acceptance Oracle |
|---|---|---|---|
| `LNX-001` | Pure-Rust FreeDesktop Secret Service (`oo7 0.5`) + runtime probe for Settings `secrets_available()` | `platform/crates/zenterm-secrets/`, `targets/chrome/crates/zenterm-settings-view/`, `app/zenterm-desktop/` | Live `dbus-run-session` + `gnome-keyring-daemon` round-trip `set`/`get`/`delete` + missing-bus fail-closed test |
| `LNX-002` | `notify/macos_fsevent` target gate, symlink/UID guard in `zenterm-config`, atomic `0600` write in `vault_rpc.rs` & `zenterm-hosts-view`, `XDG_RUNTIME_DIR` socket fallback in `zenterm-durable-job`, locale-safe `signal_number()` + `/proc/<pid>/cmdline` + `LANG` fallback in `zenterm-pty` | `platform/crates/zenterm-config/`, `platform/crates/zenterm-srv/`, `targets/term/crates/zenterm-durable-job/`, `targets/term/crates/zenterm-pty/`, `targets/chrome/crates/zenterm-hosts-view/` | `cargo test` green across all 5 crates + `0600`/`0700` checks |
| `LNX-003` | Cross-platform shortcut helpers, AltGr-safe text guard, Linux terminal/chrome/files/settings/hosts/palette/auth bindings (terminal supremacy intact) | `platform/crates/zenterm-view-api/`, `targets/term/crates/zenterm-term-view/`, `targets/chrome/crates/zenterm-two-layer-tabbar/`, `targets/chrome/crates/zenterm-window-shell/`, `targets/chrome/crates/zenterm-settings-view/`, `targets/chrome/crates/zenterm-hosts-view/`, `targets/files/crates/zenterm-files-view/` | Unit tests for collision-free Linux bindings, terminal bare `Ctrl+C/D/W/K/\` passthrough, AltGr insertion, and unchanged `KeyChord::label()` |
| `LNX-004` | Non-macOS client chrome: remove 78 px empty gap, add `≡` app menu dropdown, add `Min`/`Max`/`Close` window controls, right-click window menu, guard macOS-only native menus, `WindowDecorations::Client` | `targets/chrome/crates/zenterm-two-layer-tabbar/`, `targets/chrome/crates/zenterm-window-shell/` | Real X11 (`Xvfb` + `openbox`) dark & light screenshot inspection via visual audit matching macOS `main-dark.png` craftsmanship |
| `LNX-005` | Linux fonts (`ui_family`, Nerd Font + CJK fallbacks), platform UI copy (`appearance.rs`, `env.rs`, `hosts-view` serial placeholder, shortcut hints), reduce-motion detection, `palette.rs` serial `^COM\d+$` fix, dual-pane `apply_chmod` error toast | `platform/crates/zenterm-view-api/`, `targets/term/crates/zenterm-term-view/`, `targets/chrome/crates/zenterm-window-shell/`, `targets/chrome/crates/zenterm-settings-view/`, `targets/chrome/crates/zenterm-hosts-view/`, `targets/files/crates/zenterm-files-view/` | Unit tests + screenshot font legibility check (ASCII, Powerline, CJK) |
| `LNX-006` | `probe/security.rs` fail-closed shell & listening-socket checks (`lsof` → `ss` → `/proc/net/*`), `probe/hotcwd.rs` dynamic shell kind, `probe/perf.rs` platform chord | `app/zenterm-desktop/src/probe/` | `zenterm-desktop --probe security` exits 0 with non-zero socket-check verification + `--probe latency/flood/hotcwd` |
| `LNX-007` | Desktop entry `StartupWMClass=dev.zenterm` + `packaging/linux/build_linux_release.sh` + `packaging/linux/install_user.sh` | `packaging/linux/` | Tarball builds cleanly, `sha256sum -c` passes, binary stripped, `desktop-file-validate` (if present) |
| `LNX-008` | `verify/gates/gate_linux_v161.sh` & standalone `targets/chrome/tests/closure/Cargo.toml` `xattr` vendor patch check | `verify/gates/gate_linux_v161.sh` | Full script exits `0` on `192.168.50.220` |
| `LNX-009` | Fix baseline Linux test failures: `zenterm-vt` `prompt_marks_survive_growing_rows_and_cols_together` & `zenterm-shell-integration` `security_cd.rs` (`bash` vs `dash`) | `targets/term/crates/zenterm-vt/`, `targets/term/crates/zenterm-shell-integration/` | `cargo test --workspace` 100% green on `192.168.50.220` AND macOS |
| `LNX-010` | Live integration verification on `192.168.50.220`: daemon UDS `0600` + `SO_PEERCRED` + zero TCP/UDP, `zt` CLI, `zenterm-jobd` crash recovery, Wayland (`weston --backend=headless`), X11 (`Xvfb` + `openbox`) dark & light screenshots, Secret Service keyring test | `verify/receipts/linux_v161_r{1,2,3}.log`, `blueprints/reports/linux_v161_grill_r{1,2,3}.md` | 3 complete `[self-test → grill → fix blueprint → fix code]` rounds |

### Performance & Security Budgets (Linux `v1.6.1`, lavapipe vs hardware Vulkan noted in receipts)
- Cold start to `ZT_FIRST_FRAME`: ≤ 500 ms under software Vulkan lavapipe (≤ 300 ms hardware Vulkan target; Round 1 measured `116.0 ms` under lavapipe on 32-core `50.220`).
- Idle RSS: ≤ 260 MB under default 32-thread Mesa lavapipe software Vulkan (LLVM JIT + per-thread rasterizer arenas; Round 1 measured `226 MiB` / `231,804 KiB`); ≤ 110 MB hardware Vulkan target.
- Wayland headless note (`GR1-6`): `gpui 0.2.2` `wayland/client.rs:503` unwraps `wl_seat`, so seatless `weston --backend=headless` exits early; headless Wayland verification must run a compositor advertising `wl_seat` (e.g. `sway` / `wlroots` with `WLR_BACKENDS=headless` and a virtual seat) or a live desktop Wayland session.
- Security corpus (`--probe security`): `0` failures across all 107 fixtures, verified open TCP/UDP socket count = `0` via `/proc/<pid>/fd` + `/proc/net/{tcp,tcp6,udp,udp6}`.
- `unsafe_audit.py`: `0` errors; `boundary_check.py`: `0` violations; `secret_scan.py`: `0` hits; banned crates (`openssl-sys`, `wry`, `webkit2gtk`, `tauri`, `v8`, `deno_core`): `0`.
- `zenterm-sh` (`zt`) must remain free of `oo7` / `zbus` / `openssl-sys`.
- Golden/first-frame gate (`verify/gates/gate_linux_v161.sh`) accepts `ZT_GOLDEN_READY` for `--golden` launches and `ZT_FIRST_FRAME` for normal launches (`GR1-6`).

---

## 8. 3-Round Grill Revision Log (`192.168.50.220`)

- **rev 0 (2026-12-11)**: Initial blueprint drafted from macOS `v1.6.1` (`8df585560663`) + full 29-crate audit + empirical baseline on `50.220`.
- **rev 1 (Round 1, 2026-12-11)**: See `blueprints/reports/linux_v161_grill_r1.md` and `verify/receipts/linux_v161_r1.log`. Fixed `GR1-1` (duplicate window control buttons on SSD X11/Wayland WMs — now gated on `Decorations::Client`), `GR1-2` (`≡` app menu trigger moved to `on_mouse_down` so drag listener cannot swallow click), `GR1-3` (Files breadcrumb clipping `zente` on Linux sans-serif metrics — tightened non-macOS collapse to `max_full = 4, keep_tail = 2`), `GR1-4` (muddy translucent L1 tabbar on uncomposited X11 — forced `Opaque` + `vibrancy = false` on Linux), `GR1-5` (added ignored live `oo7` Secret Service round-trip & missing-bus fail-closed Rust tests in `zenterm-secrets`), `GR1-6` (documented `gpui 0.2.2` `wayland/client.rs:503` `wl_seat.unwrap()` & fixed `gate_linux_v161.sh` `ZT_GOLDEN_READY` wait), and `GR1-7` (calibrated lavapipe RSS budget to 260 MB vs 110 MB hardware Vulkan target). Also split `write_private_export_atomic` in `zenterm-secrets::fs_sec` so `.ztvault` export never mutates parent directory permissions on shared export dirs (`~/Downloads`, `/tmp`).
- **rev 2 (Round 2, 2026-12-11)**: See `blueprints/reports/linux_v161_grill_r2.md` and `verify/receipts/linux_v161_r2.log`. All 8 stages of `gate_linux_v161.sh`, interactive X11 split/files shortcuts, bare `Ctrl+C` passthrough, `zenterm-jobd` `SIGKILL` survival, `--probe stress` (200 panes, `p95=16.0 ms`), and all R1 visual fixes verified green. Added normative cross-platform overlay/toolbar invariants from `GR2-1`..`GR2-5`: Command Palette modal width `640 px` with single-line ellipsized query + `flex_none` hint and stacked 2-line ellipsized `title`/`subtitle` rows (zero overlap across OS font metrics); Auth/TOFU/MITM modal width `540 px` so full SHA-256 fingerprints fit unclipped; Settings `Paste bash` box sizes to `PLACEHOLDER` line count + `2 px` border when empty & unfocused; Files pane `Following` pill capped at `max_w = 112 px` with tightened toolbar gap and `flex_1 min_w(0)` filename ellipsis for ~400 px split widths; explicit `linux_locked_collection_fails_closed` test alongside missing-bus and unlocked Secret Service live round-trip; Round 3 expands coverage to composited X11 CSD (`picom`), headless Wayland with `wl_seat` (`sway` + `grim`), HostsView screenshot, and static musl `zenterm-sh`.
- **rev 3 (Round 3, 2026-12-11)**: See `blueprints/reports/linux_v161_grill_r3.md` and `verify/receipts/linux_v161_r3.log`. All 8 stages of `gate_linux_v161.sh`, cold start (`92.3–93.4 ms` under lavapipe), `--probe security` (`107/107`, 0 failures), live `oo7` Secret Service 3-state matrix (missing bus `Unavailable`, locked `Default_5fkeyring` fail-closed `Backend`, unlocked `gnome-keyring-daemon` round-trip), static-pie musl `zenterm-sh` (`4.4 MB` unstripped), native Wayland headless rendering (`sway 1.9` + `grim`, `xwayland disable`), and Hosts Vault live `~/.ssh/config` rendering verified green. Fixed `GR3-1` (GPUI `0.2.2` `flex_col` `text_ellipsis()` width collapse in Command Palette — added `.w_full()` on row/container/`title`/`subtitle`, re-verified all 7 rows + filtering legible), `GR3-2` (narrow Files pane `Name` column `min_w(120 px)` + `.flex_none()` metric columns so all filenames stay readable in 1/3 split without altering 1/2-pane layout), `GR3-3` (verified floating Wayland `Decorations::Client` rendering Zenterm's `[≡]` and `− □ ×` chrome with zero duplicate titlebar at `1440×900`), and `GR3-4` (`build_linux_release.sh` respects pre-set `ZENTERM_GIT_HASH`). Final tarball SHA-256: `64a8c01139abc3d1e2843b9771a34c0caa4d3174dfbcf02b096299c43d3c7627` (26 MB); re-verified post-Windows shared fixes (`ZT_GIT_HASH`, `l1.rs`, `window.rs`, `view/mod.rs`, `view/render.rs`, `pane.rs`, `zt.rs`, `perf.rs`) via `gate_linux_v161.sh` 8/8 PASS with final tarball SHA-256 `96336e275d57cb712b52580701b0fef39069857de93f1fab6abb3c394435b92e` (26 MB). **Linux v1.6.1 port status: GREEN (3/3 rounds complete).**
