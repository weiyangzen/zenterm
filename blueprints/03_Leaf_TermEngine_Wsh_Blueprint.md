```yaml
blueprint_id: term
role: leaf
same_name_gantt: blueprints/03_Leaf_TermEngine_Wsh_Gantt.md
stable_id_pattern: "^TRM-[0-9]{3}$"
```

# Leaf Blueprint 1 — High-Performance, Hardened Terminal Core, `zenterm-sh` (`zt`) & 120 Hz GPUI View (`targets/term/`)

> **Role**: `leaf` (Isolated target under `targets/term/`. ZERO dependencies on or imports from sibling leaves `targets/chrome/` or `targets/files/`).
> **Mandate 3 ("主体还是term") + Performance & Security (`DEC-02`)**: Native GPU terminal speed (`<= 4 ms` key-to-photon, `< 1.0 s` 100 MB flood, `<= 45 MB` RSS), escape-sequence security hardening (OSC 52/8/CSI-21t/bracketed-paste defenses), pixel-exact box-drawing & CJK IME polish, and clean static `zenterm-sh` (`zt`) CLI (`<= 6 MB` musl).
> **Trait Boundary**: Implements `zenterm-view-api::BlockViewFactory` (`view = "term"`), consumes shared `DesignTokens`, and publishes live `(block_id, connection, cwd, shell_state, exit_code)` into `platform/crates/zenterm-cwd/`.

## Goal

Deliver the pure-Rust terminal engine that makes Zenterm genuinely faster and safer than Electron terminals: minimal-audited-FFI PTY + shell integration + durable reattachable jobs (`TRM-001`), zero-copy SPSC-buffered VT + hardened OSC/CSI sanitizer (`TRM-002`), stripped `<= 6 MB` static Rust `zenterm-sh` (`zt`) CLI for local & SSH hosts (`TRM-003`), 120 Hz GPUI `TermBlockView` with CoreText Retina rendering, geometric box-drawing shaders, CJK IME, OSC 16162 prompt gutter ticks, and dangerous-paste guard (`TRM-004`), and full VT conformance + flood + latency + escape-sequence exploit fuzz closure (`TRM-005`).

## Performance & Security Envelope

| Dimension | Hard Target | Gate |
|---|---|---|
| Key-to-Photon Input Latency | **`<= 4 ms` p95 @ 120 Hz** | `gate_trm_closure.sh` |
| Flood Throughput (`100 MB` stdout) | **`< 1.0 s` drain, `>= 60 fps`, zero UI freeze** | `gate_trm_closure.sh` |
| Memory Safety | `#![forbid(unsafe_code)]` on `zenterm-vt`, `zenterm-sh`, `zenterm-durable-job`, `zenterm-term-view`; `unsafe` quarantined strictly to `zenterm-pty` OS ioctl/`proc_pidinfo` with `// SAFETY:` proofs | `gate_trm_pty.sh` |
| Terminal Security Sanitizer | OSC 52 `<= 64 KiB` cap + unconditional `?` readback block; OSC 8 scheme allowlist (`https`/`http`/`mailto`/`file` w/ confirm) + hover URL tooltip; `CSI 21 t` / `CSI 18 t` / DECRQSS leak block; bracketed-paste `\x1b[201~` spoof strip + multi-line paste confirmation toast | `gate_trm_vt.sh`, `gate_trm_closure.sh` |
| `zenterm-sh` (`zt`) Static Binary | **`<= 6 MB`** stripped `musl` (`x86_64` & `aarch64` Linux) + native macOS | `gate_trm_wsh.sh` |

## Checklist

- [x] [TRM-001] Build `zenterm-pty`, `zenterm-shell-integration`, & `zenterm-durable-job`: thin audited OS PTY wrapper (`openpty`/ConPTY, every `unsafe` block carrying `// SAFETY:` invariant) + multiplexed SSH/WSL PTY over `zenterm-conn`, clean shell rc integration (`zsh`, `bash`, `fish`, `pwsh`) emitting OSC 7 + OSC 16162, OS-level foreground-process CWD fallback (`proc_pidinfo` macOS / `/proc/<fg_pid>/cwd` Linux, disabled when `shell:hascurcwd == true`), and durable reattachable shell jobs across disconnects
  - layer: L2
  - depends_on: [top#MST-001, top#MST-002, plt#PLT-001, plt#PLT-007]
  - owned_paths: targets/term/crates/zenterm-pty/, targets/term/crates/zenterm-shell-integration/, targets/term/crates/zenterm-durable-job/, verify/gates/gate_trm_pty.sh
  - oracle: verify/gates/gate_trm_pty.sh
  - tier: T1
  - budget: loc<4500
  - capability: [view-api-design-tokens, hardened-ssh-vfs, hot-cwd-bus, term-pty-durable]
  - canon: [C-WAVE-OSC, C-WAVETERM-UPSTREAM]

- [x] [TRM-002] Build `zenterm-vt` (`#![forbid(unsafe_code)]`): high-throughput VT/xterm-256/TrueColor/Kitty-keyboard/bracketed-paste grid (`alacritty_terminal` core + lock-free SPSC PTY→render ringbuffer + dirty-line bitset), **Terminal Security Sanitizer** (OSC 52 `<= 64 KiB` cap & hard `?` block, OSC 8 URL allowlist & control-char strip, `CSI 21 t`/`18 t`/DECRQSS block, `\x1b[201~` spoof strip), OSC 7/133/16162 handlers, prompt marker index, regex scrollback search, and CLI agent badge (`claude`/`codex`/`zenpi`/`opencode`) publishing live CWD/state into `zenterm-cwd`
  - layer: L2
  - depends_on: [TRM-001]
  - owned_paths: targets/term/crates/zenterm-vt/, verify/gates/gate_trm_vt.sh
  - oracle: verify/gates/gate_trm_vt.sh
  - tier: T1
  - budget: loc<4000
  - capability: [hot-cwd-bus, secure-uds-rpc-config, term-vt-osc]
  - canon: [C-WAVE-OSC]

- [x] [TRM-003] Build `zenterm-sh` (`zt` primary CLI, `#![forbid(unsafe_code)]`): clean static Rust helper binary (`<= 6 MB` stripped `musl` `x86_64`/`aarch64` + macOS native) talking over `0600` UDS/`PEERCRED` locally and `russh` mux remotely, implementing `view`, `edit`, `run`, `term`, `ssh`, `file`, `blocks`, `meta`, `notify`, `badge`, `focus`, `connserver`, `jobmanager`, and `rcfiles`
  - layer: L2
  - depends_on: [TRM-001]
  - owned_paths: targets/term/crates/zenterm-sh/, verify/gates/gate_trm_wsh.sh
  - oracle: verify/gates/gate_trm_wsh.sh
  - tier: T1
  - budget: loc<4000
  - capability: [secure-uds-rpc-config, hardened-ssh-vfs, term-sh-cli]
  - canon: [C-WAVETERM-UPSTREAM]

- [x] [TRM-004] Build `zenterm-term-view` (`#![forbid(unsafe_code)]`): 120 Hz GPUI Metal/Vulkan terminal pane implementing `zenterm-view-api::BlockViewFactory` (`view = "term"`), featuring CoreText/FreeType Retina glyph atlas + ligatures + pixel-perfect geometric box-drawing/powerline shaders, full CJK IME preedit/cursor anchor, subtle `2 px` left-gutter OSC 16162 prompt status ticks (exit 0 / nonzero / running pulse), floating `Cmd+F` search pill, OSC 8 hover URL tooltip + click confirm, dangerous multi-line paste confirmation toast, and clean active/dimmed pane header
  - layer: L3
  - depends_on: [TRM-002, TRM-003]
  - owned_paths: targets/term/crates/zenterm-term-view/, verify/gates/gate_trm_view.sh
  - oracle: verify/gates/gate_trm_view.sh
  - tier: T2
  - budget: loc<4500
  - capability: [view-api-design-tokens, tiling-layout-engine, term-gpu-view]
  - canon: [C-WAVE-OSC, C-HOST-M1ULTRA]

- [x] [TRM-005] Terminal Leaf Performance, Conformance & Security Fuzz Closure Gate: run `vttest` automated vectors, `100 MB` stdout flood (`< 1.0 s`, `>= 60 fps`), `<= 4 ms` p95 key-to-photon probe, CJK IME composition test, **adversarial escape-sequence & paste-injection security suite** against `learn#LRN-006` attack fixtures (OSC 52 `?`, `> 64 KiB` bomb, OSC 8 `javascript:`, `CSI 21 t`, `\x1b[201~` spoof), SSH + durable reconnect E2E, `zenterm-sh` `<= 6 MB` size check, and `#![forbid(unsafe_code)]` boundary audit
  - layer: L3
  - depends_on: [TRM-004]
  - owned_paths: targets/term/tests/, verify/gates/gate_trm_closure.sh
  - oracle: verify/gates/gate_trm_closure.sh
  - tier: T2
  - budget: loc<2500
  - capability: [waveterm-security-fixtures, b3-gate-lib, term-leaf-closure]
  - canon: [C-WAVE-OSC, C-WAVETERM-UPSTREAM]

- [x] [TRM-006] Apply layered env at spawn and add `zt env` (`blueprints/ENV_SETTINGS_SPEC.md` §3, §4, §6): `zenterm-pty` `SpawnSpec.env_remove` (unset support), `zenterm-term-view` applies `BlockSpec.env` after base overrides and before shell-integration + `ZENTERM_*` (protected names dropped even if present), only for local connections (ignored for SSH), the same for `command_backend`/`zt run` blocks and durable jobs; running shells are never touched; `zenterm-sh` gains read-only `zt env [--json] [NAME]` over the daemon socket (`env.explain`, no in-band fallback)
  - layer: L3
  - depends_on: [TRM-005, plt#PLT-008]
  - owned_paths: targets/term/crates/zenterm-pty/, targets/term/crates/zenterm-term-view/src/local.rs, targets/term/crates/zenterm-durable-job/, targets/term/crates/zenterm-sh/, verify/gates/gate_trm_env.sh
  - oracle: verify/gates/gate_trm_env.sh
  - tier: T1
  - budget: loc<1500
  - capability: [layered-env]
  - canon: [C-ZT-ENV-SPEC]

- [x] [TRM-007] Classic macOS terminal shortcuts in the pane (`blueprints/V12_FIXES_SPEC.md` §2, pane table): `zenterm-term-view` encodes `⌘←/→` → `0x01`/`0x05`, `⌥←/→` → `ESC b`/`ESC f`, `⌘⌫` → `0x15`, `⌥⌫` → `0x17`, `⌘⌦` → `0x0b`, `⌥⌦` → `ESC d` (both screens, independent of option-as-meta), `⇧↩` → `0x0a` (kitty `CSI 13;2u` when kitty disambiguation is on); implements the already-routed `⌘↑/⌘↓` prompt jumps over the OSC 133/16162 prompt marks, `⇧Home/⇧End` + `⌘Home/⌘End` scrollback top/bottom, per-pane `⌘=`/`⌘-`/`⌘0` font zoom (8–32 pt, persisted in `spec.meta["term:fontsize"]`), and Linux `Ctrl+Shift+C/V`; unbound `Cmd+letter` still never reaches the PTY; one unit test per table row
  - layer: L3
  - depends_on: [TRM-006]
  - owned_paths: targets/term/crates/zenterm-term-view/src/keys.rs, targets/term/crates/zenterm-term-view/src/view.rs, targets/term/crates/zenterm-term-view/src/element.rs, targets/term/crates/zenterm-term-view/src/theme.rs, targets/term/crates/zenterm-vt/src/keys.rs, targets/term/crates/zenterm-vt/src/terminal/mod.rs, targets/term/crates/zenterm-vt/src/terminal/tests.rs, verify/gates/gate_trm_keys.sh
  - oracle: verify/gates/gate_trm_keys.sh
  - tier: T1
  - budget: loc<1500
  - est_loc: 700
  - estimate_basis: keys.rs 104 LOC + view.rs key_down/actions (view.rs 1159 LOC, ~150 touched) + zenterm-vt keys.rs encoder; ~14 table rows × test
  - capability: [term-shortcuts]
  - canon: [C-ZT-V12-SPEC, C-WAVE-OSC]

- [x] [TRM-008] Durable local panes and agent-session restore (`blueprints/V12_FIXES_SPEC.md` §4): `zenterm-term-view` durable backend over `zenterm-durable-job::JobClient` (spawn with the same argv/cwd/env/shell-integration as `local.rs`, attach with ring replay + resize redraw, write, resize, kill+remove on pane close), job id persisted in `spec.meta["term:job"]`, reattach-or-respawn on build (respawn at `spec.cwd` with layered env + the captured env delta in `spec.meta["term:env"]`); shell integration (`zsh`, `bash`, best-effort `fish`) reports changed exported variables as token-authenticated `OSC 16162;E;<token>;<b64 json>` (`ZENTERM_REPORT_TOKEN`, protected), with protected/`DYLD_*`/`LD_*`/secret-like names never captured; agent session tracking in `spec.meta["term:agent"]` (`claude` via flags or `~/.claude/projects/<slug>/<uuid>.jsonl`, `codex` via `~/.codex/sessions/**/rollout-*.jsonl` `session_meta`, `opencode --continue`, `zenpi -c`; ids and allowlisted flags validated) and a one-shot resume command at the first ready prompt after respawn; foreground-process/cwd fallback for durable jobs; headless gate incl. token-less report rejection, fixture session stores, fake `claude` argv capture, flood `< 1.0 s` and key overhead `< 0.5 ms` p95
  - layer: L3
  - depends_on: [TRM-007]
  - owned_paths: targets/term/crates/zenterm-term-view/src/lib.rs, targets/term/crates/zenterm-term-view/src/local.rs, targets/term/crates/zenterm-term-view/src/session.rs, targets/term/crates/zenterm-term-view/src/view.rs, targets/term/crates/zenterm-term-view/src/durable.rs, targets/term/crates/zenterm-term-view/src/restore.rs, targets/term/crates/zenterm-term-view/src/agent_session.rs, targets/term/crates/zenterm-shell-integration/, targets/term/crates/zenterm-durable-job/, verify/gates/gate_trm_durable.sh
  - oracle: verify/gates/gate_trm_durable.sh
  - tier: T2
  - budget: loc<4500
  - est_loc: 2600
  - estimate_basis: zenterm-durable-job client.rs 463 + server.rs 697 LOC already exist (adapter only); local.rs 451 LOC spawn spec reused; new durable.rs ~500, restore.rs ~400, agent_session.rs ~500, shell-integration env report ~200 across 3 shells, tests ~900
  - capability: [crash-recovery]
  - canon: [C-ZT-V12-SPEC]

- [x] [TRM-009] Agentic layout CRUD & optimal grid verbs in `zt` (`zenterm-sh`, `blueprints/V14_ZT_AGENTIC_LAYOUT_SPEC.md` §2.2): add `--placement right|down|root-right|root-down|new-tab|replace` (with `-d/--down`, `--root-down`, `-T/--new-tab`, `--replace`), `--target <block-id>`, `--tab <id>`, `--tab-title <t>` to `zt run|term|view|edit|ssh` and print returned `block_id`+`tab_id` in `--json`; upgrade `zt blocks --json` with `rect`, `grid_size` (`cols,rows`), `focused`, `title`, `job_id`, `alive`; add `zt close <block-id>...`, `zt move <block-id> --target <id> --zone left|right|top|bottom|center`, `zt tab list|new|switch|close`, `zt layout tree|resize|balance|optimize`, and atomic `zt grid <R>x<C>|auto [--new-tab] [--tab-title <t>] [--cwd <dir>] [--specs-json <path> | --cmd <cmd>...]`; fail closed over UDS-only (never in-band OSC)
  - layer: L3
  - depends_on: [TRM-008, plt#PLT-012]
  - owned_paths: targets/term/crates/zenterm-sh/, verify/gates/gate_trm_zt_layout.sh
  - oracle: verify/gates/gate_trm_zt_layout.sh
  - tier: T1
  - budget: loc<2200
  - est_loc: 900
  - estimate_basis: zenterm-sh cmd/push.rs 626 LOC + new cmd/layout.rs (~350 LOC) + cmd/tab.rs (~180 LOC) + cmd/blocks.rs geometry fields (~80 LOC) + CLI parser/mock-UDS tests (~300 LOC)
  - capability: [tiling-layout-engine]
  - canon: [C-ZT-V14-SPEC]
- [x] [TRM-010] macOS Nerd Font BMP-PUA fallback, clean TUI probe handling & `zt send` / `InjectInput` (`blueprints/V141_FIXES_AND_INJECT_SPEC.md` §2.2): `zenterm-term-view` adds `fonts.rs` auto-discovering installed Nerd Font / `Symbols Nerd Font` families into `Theme::mono_font()` `FontFallbacks` (plus honoring configured `mono_family`/`mono_size`/`mono_fallbacks` and cache invalidation) so OMP idle/`Working…`/stats BMP-PUA icons never fall back to `LastResort`; `session.rs` silences routine TUI capability/theme probes (`ColorQuery`, `Decrqss`, `StringSequence`, `CsiWindowReport`, `Osc7Invalid`) at `tracing::debug!` while keeping clear exhaustive warning toasts for genuine security blocks (`Osc52Read`/`Osc52Oversize`/`Osc8Scheme`/`TitleReport`/`ZtVerbDenied`/`ControlCharsInOsc`/`OscOverflow`, zero warning toast on bare `codex`, T-04 sanitizer unchanged); `TermBlockView::handle_command` executes `BlockCommand::InjectInput { text, enter }` with T-05 bracketed-paste spoof stripping, NUL/256 KiB checks, and separated Enter delivery; `zenterm-sh` adds UDS-only `zt send <block-id> [--enter] [--stdin | <text>...]`
  - layer: L3
  - depends_on: [TRM-009, plt#PLT-013]
  - owned_paths: targets/term/crates/zenterm-term-view/src/, targets/term/crates/zenterm-sh/src/, verify/gates/gate_trm_v141.sh
  - oracle: verify/gates/gate_trm_v141.sh
  - tier: T1
  - budget: loc<1800
  - est_loc: 680
  - estimate_basis: term-view fonts.rs (~180 LOC + macOS CoreText test ~120 LOC), session.rs probe taxonomy (~90 LOC), view.rs InjectInput + typography reload (~110 LOC), zenterm-sh cmd/send.rs (~180 LOC)
  - capability: [term-pty-durable]
  - canon: [C-ZT-V141-SPEC]
- [x] [TRM-011] External paste UX, bracketed-paste fidelity, clipboard image paste & Finder drop (`blueprints/V142_PASTE_UX_SPEC.md` §2.1): `zenterm-vt` introduces `PasteTarget::{Shell, Composer}` and `sanitize_paste_for` so `bracketed_mode == true` (`DECSET 2004`) normalizes `\r\n`/`\r` → `\n` (eliminating double blank lines in `codex`/`zsh`/`vim`) and stops raising false multi-line/trailing-newline confirmation modals, while `PasteTarget::Composer` (`bracketed && (alt_screen || agent)`) skips shell-command regex false positives (`sudo`/`rm -rf`/`eval`) yet preserves 100% of Threat Model T-05 protections (embedded `200~`/`201~` spoof strip + confirm, C0/C1/DEL strip + confirm, `> 1 MiB` confirm, shell-prompt dangerous-command confirm, raw-PTY newline confirm, all 8 frozen paste fixtures intact); `detect_agent` adds `omp`; `zenterm-term-view` routes `paste_text` via `(bracketed, alt_screen)`, normalizes CRLF inside `paste_bytes`, forwards `0x16` (`Ctrl+V`) on `Cmd+V` with image-only clipboard inside agent/alt-screen TUIs, adds `.on_drop::<ExternalPaths>` with safe path quoting, clears stale IME preedit on paste, and accepts `Cmd+Enter` on open paste-confirmation sheets
  - layer: L3
  - depends_on: [TRM-010]
  - owned_paths: targets/term/crates/zenterm-vt/src/, targets/term/crates/zenterm-term-view/src/, verify/gates/gate_trm_v142_paste.sh
  - oracle: verify/gates/gate_trm_v142_paste.sh
  - tier: T1
  - budget: loc<1200
  - est_loc: 380
  - estimate_basis: zenterm-vt paste.rs + agent.rs (~110 LOC), zenterm-term-view session.rs + view.rs + overlay.rs (~170 LOC), unit & real-PTY gate tests (~100 LOC)
  - capability: [term-pty-durable]
  - canon: [C-ZT-V142-SPEC]
- [x] [TRM-012] Production SSH `RemoteSession` Wiring, Auto-Reconnect, Session Logging & `zt ssh/hosts/tunnel` CLI (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §2.3, `DEC-12`, `DEC-13`): wire `ProcessBackend<RemoteSession>` in `TermViewFactory` for `ConnectionRef::Ssh` (keeping local durable jobs intact); add disconnect/auto-reconnect status banner with manual retry, host Startup Snippet delivery, explicit user-triggered `BlockCommand::FillSnippet` (never silent output-triggered injection, T-05/T-07 intact), opt-in `0600` session output logging (`TermLogWriter`), and upgrade `zenterm-sh` (`zt ssh` via native `zenterm-conn`, `zt hosts list|connect`, `zt tunnel list|start|stop`)
  - layer: L3
  - depends_on: [TRM-011, plt#PLT-015]
  - owned_paths: targets/term/crates/zenterm-pty/src/remote.rs, targets/term/crates/zenterm-term-view/src/, targets/term/crates/zenterm-sh/src/, verify/gates/gate_trm_v15_ssh.sh
  - oracle: verify/gates/gate_trm_v15_ssh.sh
  - tier: T1
  - budget: loc<2500
  - est_loc: 1150
  - estimate_basis: remote.rs reconnect hook (~180) + term-view SSH factory/banner/FillSnippet/logging (~520) + zenterm-sh ssh/hosts/tunnel verbs (~300) + tests & gate (~150)
  - capability: [term-pty-durable, ssh-tunnels-sftp-engine]
  - canon: [C-ZT-TERMIUS-SPEC]
- [x] [TRM-013] Serial / Telnet / Mosh Terminal Backends, Broadcast Input & `zt template/broadcast` (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §3.2, `DEC-14`, `DEC-15`): integrate `Serial`, `Telnet` (with permanent red `CLEARTEXT · TELNET` header warning badge), and `Mosh` channels into `TermViewFactory`; implement Broadcast Input pane participation with high-contrast amber/coral border + `BROADCAST · N panes` pill forwarding keystrokes/IME safely via `HostRequest::BroadcastBytes`; add `zt template list|save|run` and `zt broadcast on|off` CLI verbs
  - layer: L3
  - depends_on: [TRM-012, plt#PLT-016]
  - owned_paths: targets/term/crates/zenterm-pty/src/, targets/term/crates/zenterm-term-view/src/, targets/term/crates/zenterm-sh/src/, verify/gates/gate_trm_v16_channels.sh
  - oracle: verify/gates/gate_trm_v16_channels.sh
  - tier: T1
  - budget: loc<2200
  - est_loc: 950
  - estimate_basis: channel backends (~320) + Telnet warning + Broadcast pane state/border (~300) + zenterm-sh template/broadcast (~180) + tests & gate (~150)
  - capability: [term-pty-durable, ssh-tunnels-sftp-engine]
  - canon: [C-ZT-TERMIUS-SPEC]
- [x] [TRM-014] Non-Blocking Async Remote Connect/Reconnect, Deferred Startup Snippet, Broadcast Paste, Serial Local Echo & CLI Help (`blueprints/V161_TERMIUS_GRILL_HARDENING_SPEC.md` §1–§3): eliminate GPUI main-thread deadlock by returning immediately on remote `TermViewFactory::build` and `TermBlockView::reconnect_now` with `ConnPhase::{Connecting, Connected, Failed(String)}` background connection + in-pane `Connecting…` / `Error + Retry` overlay; defer `META_STARTUP_SNIPPET` until first remote output or 600 ms fallback; route `⌘V` paste through `write_user_input` for broadcast parity and add per-pane broadcast toggle button on pill; honor `serial_local_echo`; offset Broadcast pill when `Cmd+F` search bar is open; document `--system-ssh` in `zt ssh --help`
  - layer: L3
  - depends_on: [TRM-013, plt#PLT-017]
  - owned_paths: targets/term/crates/zenterm-term-view/src/, targets/term/crates/zenterm-sh/src/, verify/gates/gate_trm_v161_grill.sh
  - oracle: verify/gates/gate_trm_v161_grill.sh
  - tier: T1
  - budget: loc<1800
  - est_loc: 520
  - estimate_basis: async PendingBackend/ConnPhase connect & reconnect (~260) + deferred startup snippet + broadcast paste/toggle + local echo + search-bar offset (~140) + tests & gate (~120)
  - capability: [term-pty-durable, ssh-tunnels-sftp-engine]
  - canon: [C-ZT-V161-GRILL-SPEC]
- [x] [TRM-015] Zero-Wakeup Idle VT Pipeline, `paint_layer` `BoundsTree` Isolation, Async Off-UI-Thread `POLL` & Compact Rings (`blueprints/V170_EXTREME_SCALE_SPEC.md` §3.2): eliminate the 50 ms idle wakeup storm in `zenterm-vt::VtPipeline::parse_loop` (`thread::park()` when idle with atomic `pending_tail` flush) and lower default `PipelineConfig::ring_bytes` from `4 MiB` to `512 KiB` (configurable via `ViewOptions::ring_bytes`); in `zenterm-term-view`, wrap `TermBlockView::paint_grid` Steps 0–4 inside `window.paint_layer(bounds, ...)` (collapsing ~4,000 GPUI `BoundsTree` insertions/pane into 1 while keeping cursor/IME/prompt ticks on top after the layer), implement `BlockView::set_visible` (pausing blink/pulse/poll and clearing `RowCache<RowPaint>` while hidden), and move `DurableBackend::proc_info` / `foreground_name` / `process_cwd` polling onto `cx.background_executor()` (zero blocking UDS RPC on GPUI main thread); in `zenterm-durable-job`, reduce `DEFAULT_RING_BYTES` to `512 KiB` and call `zenterm_config::raise_nofile_limit` in `zenterm-jobd` startup (plus `--nofile-limit`)
  - layer: L3
  - depends_on: [TRM-014, plt#PLT-018]
  - owned_paths: targets/term/crates/zenterm-vt/src/, targets/term/crates/zenterm-term-view/src/, targets/term/crates/zenterm-durable-job/src/, verify/gates/gate_trm_v170_scale.sh
  - oracle: verify/gates/gate_trm_v170_scale.sh
  - tier: T1
  - budget: loc<1800
  - est_loc: 540
  - estimate_basis: pipeline.rs zero-wakeup park & 512 KiB ring (~90) + term-view paint_layer/set_visible/async proc_info (~260) + durable-job ring & nofile raise (~60) + unit tests & gate (~130)
  - capability: [term-pty-durable, extreme-scale-runtime]
  - canon: [C-ZT-V170-SCALE-SPEC]
- [x] [TRM-016] Headless Agent Job Runner & Standalone Terminal Agent-Relation DAG Tool (`blueprints/V180_ZENPI_SYNERGY_SPEC.md` §3–§4): extend `zenterm-durable-job` to launch and supervise headless agent processes (`zenpi --mode headless` JSONL stdio pipes or detached CLI agents) with structured event/heartbeat/approval summaries and zero VT grid allocation when detached; extend `zt` (`zenterm-sh`) with `zt layout mode <freeform|preset <kind>|dashboard>`, `zt agents [--json]`, and `zt dag [--project <dir>] [--watch] [--json] [--ascii]` — a standalone terminal tool usable in any terminal that reads `AgentGraphSnapshot` v1 (from `zenterm` UDS + `<project>/.zenpi/dag.json` + `stack_ir.json`) and renders unlinked agents as crisp Unicode independent Bento cards and linked agents as a clean layered Unicode DAG (`╭─╮│╰─╯──▶`) with `NO_COLOR` / ASCII fallback
  - layer: L3
  - depends_on: [TRM-015, plt#PLT-019]
  - owned_paths: targets/term/crates/zenterm-durable-job/src/headless_agent.rs, targets/term/crates/zenterm-durable-job/src/lib.rs, targets/term/crates/zenterm-sh/src/dag_cli.rs, targets/term/crates/zenterm-sh/src/main.rs, verify/gates/gate_trm_v180_agent_dag_cli.sh
  - oracle: verify/gates/gate_trm_v180_agent_dag_cli.sh
  - tier: T1
  - budget: loc<2000
  - est_loc: 1180
  - estimate_basis: headless_agent.rs JSONL pipe supervisor + heartbeat/approval ring (~460) + zenterm-sh dag_cli.rs Unicode card & layered Sugiyama renderer + watch loop (~480) + unit/CLI snapshot tests & gate (~240)
  - capability: [term-pty-durable, zenpi-synergy-bento-dag]
  - canon: [C-ZT-V180-ZENPI-SYNERGY-SPEC]
- [x] [TRM-017] Real `zenpi` v2 Nested JSONL Event & Terminal Response Supervision + Secret Redaction (`blueprints/V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md` §2.1): upgrade `targets/term/crates/zenterm-durable-job/src/headless_agent.rs` to natively parse real `zenpi --mode headless` v2 nested `{"type":"event","sequence":N,"request_id":...,"event":{"type":...}}` frames (`approval_request`, `approval_resolved`, `tool_started`, `tool_finished`, `assistant_text_delta`, `turn_completed`, `turn_failed`, `error`) and v1/v2 terminal `{"type":"response","id":...,"command":...,"success":true|false,"data":{"assistant":{"content":...,"metadata":{"model":...}}},"error":...,"code":...}` replies while preserving 100% `TRM-016` flat JSONL backward compatibility; emit monotonic `"id"` fields on outbound `prompt`/`steer`/`approve`/`resume`/`cancel`/`shutdown` frames; expose `send_prompt_with_id` and `wait_for_response(id, timeout)` returning typed `HeadlessResponseOutcome` (`success`, `content`, `model`, `error`, `code`) plus `tool_calls_observed` on `HeadlessAgentSnapshot`; scrub secret-like env values (`*KEY*`, `*TOKEN*`, `*SECRET*`, `*PASSWORD*`) and `sk-*` bearer tokens before retaining lines in `HeadlessEventRing` or `summary`
  - layer: L3
  - depends_on: [TRM-016]
  - owned_paths: targets/term/crates/zenterm-durable-job/src/headless_agent.rs, verify/gates/gate_trm_v183_zenpi_protocol.sh
  - oracle: verify/gates/gate_trm_v183_zenpi_protocol.sh
  - tier: T1
  - budget: loc<700
  - est_loc: 280
  - estimate_basis: headless_agent.rs nested v2 event/response parsing, request IDs, wait_for_response & secret redaction (~190) + unit tests & gate (~90)
  - capability: [term-pty-durable, zenpi-synergy-bento-dag]
  - canon: [C-ZT-V183-SPEC]
- [x] [TRM-018] `zt` CLI Verbs for Grid Pin, Minimize/Restore, TAB/PAGE Pin & Push-to-Back, and Call-for-Grid (`blueprints/V184_GRID_PIN_MINIMIZE_CALL_SPEC.md` §2.4): extend `targets/term/crates/zenterm-sh` (`zt`) over authenticated local UDS only (`zero OSC 16162`) with `zt call <grid_num>` (summon grid `#N` to active PAGE), `zt pane pin|unpin|minimize|restore <target>`, `zt tab pin|unpin|back <tab>`, and `zt workspace pin|unpin|back <workspace>`, plus keep `zt blocks --json` / `zt layout optimize` surfacing `grid_num`, `pinned`, and `minimized` cleanly while maintaining `<= 6 MB` static binary budget
  - layer: L3
  - depends_on: [TRM-017, plt#PLT-020]
  - owned_paths: targets/term/crates/zenterm-sh/src/cmd/, verify/gates/gate_trm_v184_grid_cli.sh
  - oracle: verify/gates/gate_trm_v184_grid_cli.sh
  - tier: T1
  - budget: loc<700
  - est_loc: 240
  - estimate_basis: zenterm-sh cmd verbs call/pane/tab/workspace (~170) + CLI unit tests & gate (~70)
  - capability: [term-pty-durable]
  - canon: [C-ZT-V184-SPEC]

## Decisions

- DECIDE lockfree_pty_to_vt_ringbuffer=spsc_dirty_bitset because decoupling PTY I/O + VTE parsing onto a dedicated worker thread with dirty-row bitset snapshots guarantees `< 1.0 s` `100 MB` flood drain at `>= 60 fps` and `<= 4 ms` input-to-frame p95; else synchronous UI-thread parsing stutters under build logs.
- DECIDE security_sanitizer_in_vt_core=fail_closed_defaults because remote SSH sessions and untrusted CLI logs are hostile input surfaces (`DEC-02`), so blocking OSC 52 readback `?`, `CSI 21 t`, and `\x1b[201~` paste spoofs inside `zenterm-vt` protects every pane uniformly; else relying on frontend checks leaks data on headless or fast streams.
- DECIDE geometric_box_drawing_shaders=builtin_exact_pixels because font-metric gaps break TUI borders (`vim`, `htop`, `zenpi`), and rendering box-drawing/Powerline/block glyphs geometrically at exact cell pixel bounds delivers crisp visual craft ("做漂亮点") across every font size and DPI; else borders flicker or detach.
- DECIDE env_applies_to_new_shells_only=true (operator, 2026-12-06) because a running process's environment cannot be changed from outside, and injecting `export` lines into a live shell would surprise users and miss child processes; layered env reaches only terminals, `zt run` blocks and durable jobs created after the change; else half-synced shells give inconsistent, hard-to-debug environments.
- DECIDE env_remote=not_applied_in_1_1 because forwarding local layered values (often tokens) to SSH hosts leaks them to remote machines; else a per-variable remote opt-in is a later revision.
- DECIDE v1_2_revision=minor_append (operator, 2026-12-06) because the shortcut gaps and crash recovery extend accepted items without changing their contracts; TRM-007/TRM-008 are new ids and TRM-001..006 stay `[x]` under non-regression; else re-opening accepted items invalidates their receipts.
- DECIDE durable_local_default=on (2026-12-06, `V12_FIXES_SPEC.md` §4.1) because surviving a GUI crash with every shell and agent alive is the agentic-terminal requirement and `zenterm-durable-job` already exists; else only respawn-and-resume is possible and running agent turns are lost.
- DECIDE env_capture_secret_policy=skip_secret_like (2026-12-06, §4.2) because exported secrets already survive a GUI crash in the live job and must never reach disk; else a token exported in one shell is written to the store.
- DECIDE zt_layout_uds_only=true (2026-12-07, `V14_ZT_AGENTIC_LAYOUT_SPEC.md` §1) because closing, moving, resizing, creating grids, and opt-in `zt send` require authenticated synchronous UDS replies and must never fire over in-band OSC from untrusted SSH output; else remote stdout could mutate local layouts or inject keystrokes.
- DECIDE nerd_font_explicit_cascade=true (2026-12-07, `V141_FIXES_AND_INJECT_SPEC.md` §2.2) because macOS CoreText does not globally scan installed fonts for BMP PUA (`U+E000..=U+F8FF`) without an explicit `kCTFontCascadeListAttribute` entry (only piggybacking on Plane-15 scans like `U+F0D57`); attaching discovered Nerd Font families via GPUI `FontFallbacks` fixes OMP `Working…` and per-turn stats icons without unsafe code or bundling copyrighted fonts.
- DECIDE silent_benign_tui_probes=true (2026-12-07, `V141_FIXES_AND_INJECT_SPEC.md` §2.2) because bare `codex`/`claude`/`omp`/`vim` routinely emit `OSC 10/11 ?`, `DECRQSS`, `DCS`/`APC`, and `CSI 14t/18t` on startup; keeping T-04 stripping in `zenterm-vt` while silencing routine probes in `TermSession` stops false-alarm toasts without weakening security.
- DECIDE bracketed_paste_trusts_decset2004=true (2026-12-07, `V142_PASTE_UX_SPEC.md` §1–§2) because when `DECSET 2004` (`ESC[?2004h`) is active and embedded `200~`/`201~` spoof markers are stripped, newlines inside `ESC[200~...ESC[201~]` cannot execute; normalizing `\r\n`/`\r` → `\n` eliminates double blank lines across `codex`/`zsh`/`vim`, and skipping shell-command regexes in bracketed `Composer` targets (`alt_screen || agent`) removes false-positive modals while keeping T-05 spoof/control/oversize/shell-prompt protections 100% intact.
- DECIDE vt_idle_zero_wakeup_park=true (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §3.2) because `sample 65796` proved `326` idle `zenterm-vt-parser` threads waking every `50 ms` at `ThreadPriority::Max` generated `35,860` samples (`301.7%` CPU); switching to `thread::park()` when idle with an atomic `pending_tail` flag eliminates idle wakeups to `0/s` while keeping burst latency sub-millisecond.
- DECIDE term_paint_layer_isolation=steps_0_to_4 (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §1.2 & §3.2) because GPUI `0.2.2` inserts every unlayered quad/sprite into a global `BoundsTree` with O(N²) `find_max_ordering` across panes; wrapping grid Steps 0–4 inside `window.paint_layer(bounds, ...)` collapses ~4,000 insertions/pane into 1 while painting the solid cursor quad + inverted cursor glyph after the layer preserves exact GPUI quad-before-sprite z-order.
- DECIDE async_term_proc_poll_and_512k_rings=true (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §3.2) because calling `DurableBackend::proc_info` synchronously on the GPUI main thread every `750 ms` blocked UI frames on UDS `recvfrom`, and `4 MiB` SPSC + `2 MiB` job rings burned `6 MiB`/pane; offloading `proc_info` to `background_executor` and defaulting both rings to `512 KiB` cuts per-pane memory 6× with zero `100 MiB` flood throughput regression.
- DECIDE zt_dag_standalone_terminal_tool=true (2026-12-19, `V180_ZENPI_SYNERGY_SPEC.md` §3.2) because operators often inspect project agent relationships inside raw SSH/terminal sessions as well as the GPUI desktop; shipping `zt dag` inside the existing ~2 MB `zenterm-sh` binary reading the shared `AgentGraphSnapshot` v1 gives zero-dependency terminal DAG visualization alongside the GPUI dashboard.
