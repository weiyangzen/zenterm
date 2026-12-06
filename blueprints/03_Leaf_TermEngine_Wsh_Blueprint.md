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

- [_] [TRM-006] Apply layered env at spawn and add `zt env` (`blueprints/ENV_SETTINGS_SPEC.md` §3, §4, §6): `zenterm-pty` `SpawnSpec.env_remove` (unset support), `zenterm-term-view` applies `BlockSpec.env` after base overrides and before shell-integration + `ZENTERM_*` (protected names dropped even if present), only for local connections (ignored for SSH), the same for `command_backend`/`zt run` blocks and durable jobs; running shells are never touched; `zenterm-sh` gains read-only `zt env [--json] [NAME]` over the daemon socket (`env.explain`, no in-band fallback)
  - layer: L3
  - depends_on: [TRM-005, plt#PLT-008]
  - owned_paths: targets/term/crates/zenterm-pty/, targets/term/crates/zenterm-term-view/src/local.rs, targets/term/crates/zenterm-durable-job/, targets/term/crates/zenterm-sh/, verify/gates/gate_trm_env.sh
  - oracle: verify/gates/gate_trm_env.sh
  - tier: T1
  - budget: loc<1500
  - capability: [layered-env]
  - canon: [C-ZT-ENV-SPEC]

## Decisions

- DECIDE lockfree_pty_to_vt_ringbuffer=spsc_dirty_bitset because decoupling PTY I/O + VTE parsing onto a dedicated worker thread with dirty-row bitset snapshots guarantees `< 1.0 s` `100 MB` flood drain at `>= 60 fps` and `<= 4 ms` input-to-frame p95; else synchronous UI-thread parsing stutters under build logs.
- DECIDE security_sanitizer_in_vt_core=fail_closed_defaults because remote SSH sessions and untrusted CLI logs are hostile input surfaces (`DEC-02`), so blocking OSC 52 readback `?`, `CSI 21 t`, and `\x1b[201~` paste spoofs inside `zenterm-vt` protects every pane uniformly; else relying on frontend checks leaks data on headless or fast streams.
- DECIDE geometric_box_drawing_shaders=builtin_exact_pixels because font-metric gaps break TUI borders (`vim`, `htop`, `zenpi`), and rendering box-drawing/Powerline/block glyphs geometrically at exact cell pixel bounds delivers crisp visual craft ("做漂亮点") across every font size and DPI; else borders flicker or detach.
- DECIDE env_applies_to_new_shells_only=true (operator, 2026-12-06) because a running process's environment cannot be changed from outside, and injecting `export` lines into a live shell would surprise users and miss child processes; layered env reaches only terminals, `zt run` blocks and durable jobs created after the change; else half-synced shells give inconsistent, hard-to-debug environments.
- DECIDE env_remote=not_applied_in_1_1 because forwarding local layered values (often tokens) to SSH hosts leaks them to remote machines; else a per-variable remote opt-in is a later revision.
