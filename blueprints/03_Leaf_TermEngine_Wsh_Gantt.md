# 03_Leaf_TermEngine_Wsh — Read-Only Gantt Projection

> **READ-ONLY PROJECTION** generated from `blueprints/03_Leaf_TermEngine_Wsh_Blueprint.md` (`blueprint_id: term`, `sha256: 762fa6261021ea14`).
> Do not edit manually or parse back as authority (b3ehive Law 1).

- Items: **8** | Accepted `[x]`: **8** | Submitted `[_]`: **0** | Open `[ ]`: **0** | Total Est LOC: **3,300**

| Layer | Mark | ID | Title | Est / Budget | Depends On | Oracle |
|:---:|:---:|:---:|---|:---:|---|---|
| `L2` | `[x]` | `TRM-001` | Build `zenterm-pty`, `zenterm-shell-integration`, & `zenterm-durable-job`: thin audited OS PTY wrapper (`openpty`/ConPTY, every `unsafe` block carrying `// SAFETY:` invariant) + multiplexed SSH/WSL PTY over `zenterm-conn`, clean shell rc integration (`zsh`, `bash`, `fish`, `pwsh`) emitting OSC 7 + OSC 16162, OS-level foreground-process CWD fallback (`proc_pidinfo` macOS / `/proc/<fg_pid>/cwd` Linux, disabled when `shell:hascurcwd == true`), and durable reattachable shell jobs across disconnects | `loc<4500` | `[top#MST-001, top#MST-002, plt#PLT-001, plt#PLT-007]` | `verify/gates/gate_trm_pty.sh` |
| `L2` | `[x]` | `TRM-002` | Build `zenterm-vt` (`#![forbid(unsafe_code)]`): high-throughput VT/xterm-256/TrueColor/Kitty-keyboard/bracketed-paste grid (`alacritty_terminal` core + lock-free SPSC PTY→render ringbuffer + dirty-line bitset), **Terminal Security Sanitizer** (OSC 52 `<= 64 KiB` cap & hard `?` block, OSC 8 URL allowlist & control-char strip, `CSI 21 t`/`18 t`/DECRQSS block, `\x1b[201~` spoof strip), OSC 7/133/16162 handlers, prompt marker index, regex scrollback search, and CLI agent badge (`claude`/`codex`/`zenpi`/`opencode`) publishing live CWD/state into `zenterm-cwd` | `loc<4000` | `[TRM-001]` | `verify/gates/gate_trm_vt.sh` |
| `L2` | `[x]` | `TRM-003` | Build `zenterm-sh` (`zt` primary CLI, `#![forbid(unsafe_code)]`): clean static Rust helper binary (`<= 6 MB` stripped `musl` `x86_64`/`aarch64` + macOS native) talking over `0600` UDS/`PEERCRED` locally and `russh` mux remotely, implementing `view`, `edit`, `run`, `term`, `ssh`, `file`, `blocks`, `meta`, `notify`, `badge`, `focus`, `connserver`, `jobmanager`, and `rcfiles` | `loc<4000` | `[TRM-001]` | `verify/gates/gate_trm_wsh.sh` |
| `L3` | `[x]` | `TRM-004` | Build `zenterm-term-view` (`#![forbid(unsafe_code)]`): 120 Hz GPUI Metal/Vulkan terminal pane implementing `zenterm-view-api::BlockViewFactory` (`view = "term"`), featuring CoreText/FreeType Retina glyph atlas + ligatures + pixel-perfect geometric box-drawing/powerline shaders, full CJK IME preedit/cursor anchor, subtle `2 px` left-gutter OSC 16162 prompt status ticks (exit 0 / nonzero / running pulse), floating `Cmd+F` search pill, OSC 8 hover URL tooltip + click confirm, dangerous multi-line paste confirmation toast, and clean active/dimmed pane header | `loc<4500` | `[TRM-002, TRM-003]` | `verify/gates/gate_trm_view.sh` |
| `L3` | `[x]` | `TRM-005` | Terminal Leaf Performance, Conformance & Security Fuzz Closure Gate: run `vttest` automated vectors, `100 MB` stdout flood (`< 1.0 s`, `>= 60 fps`), `<= 4 ms` p95 key-to-photon probe, CJK IME composition test, **adversarial escape-sequence & paste-injection security suite** against `learn#LRN-006` attack fixtures (OSC 52 `?`, `> 64 KiB` bomb, OSC 8 `javascript:`, `CSI 21 t`, `\x1b[201~` spoof), SSH + durable reconnect E2E, `zenterm-sh` `<= 6 MB` size check, and `#![forbid(unsafe_code)]` boundary audit | `loc<2500` | `[TRM-004]` | `verify/gates/gate_trm_closure.sh` |
| `L3` | `[x]` | `TRM-006` | Apply layered env at spawn and add `zt env` (`blueprints/ENV_SETTINGS_SPEC.md` §3, §4, §6): `zenterm-pty` `SpawnSpec.env_remove` (unset support), `zenterm-term-view` applies `BlockSpec.env` after base overrides and before shell-integration + `ZENTERM_*` (protected names dropped even if present), only for local connections (ignored for SSH), the same for `command_backend`/`zt run` blocks and durable jobs; running shells are never touched; `zenterm-sh` gains read-only `zt env [--json] [NAME]` over the daemon socket (`env.explain`, no in-band fallback) | `loc<1500` | `[TRM-005, plt#PLT-008]` | `verify/gates/gate_trm_env.sh` |
| `L3` | `[x]` | `TRM-007` | Classic macOS terminal shortcuts in the pane (`blueprints/V12_FIXES_SPEC.md` §2, pane table): `zenterm-term-view` encodes `⌘←/→` → `0x01`/`0x05`, `⌥←/→` → `ESC b`/`ESC f`, `⌘⌫` → `0x15`, `⌥⌫` → `0x17`, `⌘⌦` → `0x0b`, `⌥⌦` → `ESC d` (both screens, independent of option-as-meta), `⇧↩` → `0x0a` (kitty `CSI 13;2u` when kitty disambiguation is on); implements the already-routed `⌘↑/⌘↓` prompt jumps over the OSC 133/16162 prompt marks, `⇧Home/⇧End` + `⌘Home/⌘End` scrollback top/bottom, per-pane `⌘=`/`⌘-`/`⌘0` font zoom (8–32 pt, persisted in `spec.meta["term:fontsize"]`), and Linux `Ctrl+Shift+C/V`; unbound `Cmd+letter` still never reaches the PTY; one unit test per table row | `700 / loc<1500` | `[TRM-006]` | `verify/gates/gate_trm_keys.sh` |
| `L3` | `[x]` | `TRM-008` | Durable local panes and agent-session restore (`blueprints/V12_FIXES_SPEC.md` §4): `zenterm-term-view` durable backend over `zenterm-durable-job::JobClient` (spawn with the same argv/cwd/env/shell-integration as `local.rs`, attach with ring replay + resize redraw, write, resize, kill+remove on pane close), job id persisted in `spec.meta["term:job"]`, reattach-or-respawn on build (respawn at `spec.cwd` with layered env + the captured env delta in `spec.meta["term:env"]`); shell integration (`zsh`, `bash`, best-effort `fish`) reports changed exported variables as token-authenticated `OSC 16162;E;<token>;<b64 json>` (`ZENTERM_REPORT_TOKEN`, protected), with protected/`DYLD_*`/`LD_*`/secret-like names never captured; agent session tracking in `spec.meta["term:agent"]` (`claude` via flags or `~/.claude/projects/<slug>/<uuid>.jsonl`, `codex` via `~/.codex/sessions/**/rollout-*.jsonl` `session_meta`, `opencode --continue`, `zenpi -c`; ids and allowlisted flags validated) and a one-shot resume command at the first ready prompt after respawn; foreground-process/cwd fallback for durable jobs; headless gate incl. token-less report rejection, fixture session stores, fake `claude` argv capture, flood `< 1.0 s` and key overhead `< 0.5 ms` p95 | `2,600 / loc<4500` | `[TRM-007]` | `verify/gates/gate_trm_durable.sh` |

```mermaid
flowchart LR
    TRM_001["TRM-001 [x]"]
    TRM_002["TRM-002 [x]"]
    TRM_003["TRM-003 [x]"]
    TRM_004["TRM-004 [x]"]
    TRM_005["TRM-005 [x]"]
    TRM_006["TRM-006 [x]"]
    TRM_007["TRM-007 [x]"]
    TRM_008["TRM-008 [x]"]
    TRM_001 --> TRM_002
    TRM_001 --> TRM_003
    TRM_002 --> TRM_004
    TRM_003 --> TRM_004
    TRM_004 --> TRM_005
    TRM_005 --> TRM_006
    TRM_006 --> TRM_007
    TRM_007 --> TRM_008
```
