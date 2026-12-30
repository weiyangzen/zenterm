# Zenterm

Zenterm is a fast, local-first, security-hardened terminal workspace and Termius replacement written in pure Rust and rendered with [GPUI](https://www.gpui.rs).

![Zenterm main window (dark)](app/zenterm-desktop/tests/golden/main-dark.png)

> **Status: v1.8.4 (AGY-style Pane Pin + Per-PAGE Minimize/Restore Dock + Tiered TAB/PAGE Pin & Push-to-Back + Pinned-First One-Click Optimize + `#N` Grid IDs & Right-Rail Call-for-Grid + Multi-OS macOS/Linux/Windows Releases).** Runs daily on macOS (Apple Silicon) and Linux (Ubuntu 24.04 Wayland/X11), with automated Windows `x86_64-pc-windows-msvc` CI releases; real hardware Serial/Mosh and custom `ProxyCommand` bastions are tracked in [docs/COMMUNITY_TESTING.md](docs/COMMUNITY_TESTING.md).

## What it is

- **Terminal first & agentic layout.** Built on `alacritty_terminal` with a dedicated reader/parser pipeline, geometric box-drawing/Powerline shaders, macOS Nerd Font BMP-PUA fallback, durable PTY jobs (`zenterm-jobd`) that survive crashes and auto-resume coding agents (`claude`, `codex`, `omp`), CRLF-preserving bracketed paste + clipboard image paste (`⌘V`) + Finder drag-and-drop, and single-frame atomic grids (`⌘D`, drag-snap dividers, optimal reflow).
- **Local-first encrypted Vault & non-blocking `russh` engine.**
  - **Hosts, Groups & Identities:** Hierarchical groups with inheritance, tags/favorites, interactive forms, OS Keychain credential persistence, pure-Rust Ed25519 SSH keypair generation, live `~/.ssh/config` (`Include` + `ProxyJump`) discovery/export, and Known Hosts management.
  - **Hardened multi-hop SSH & Tunnels:** Non-blocking async connect/reconnect with in-pane Retry (zero UI freeze during TOFU/2FA prompts), strict fail-closed MITM host-key verification (zero 1-click bypass), `ProxyJump` chains, HTTP/SOCKS5 proxies (plus explicit opt-in `ssh(1)` `ProxyCommand` fallback), RFC 4256 2FA, certs/FIDO2 agent pass-through, `-L`/`-R`/`-D` port forwarding live metrics, and opt-in `0600` session logs.
  - **BYO `.ztvault` Sync:** Zero forced SaaS login — export and CRDT-merge Argon2id + AES-256-GCM `.ztvault` bundles over iCloud, Git, Syncthing, or S3.
- **Hot-CWD files explorer + Dual-Pane SFTP (`⌘E`).** Keeps the single-pane zero-focus-steal Hot-CWD explorer as the default (41 tree-sitter grammars, Markdown/SVG/CSV/image preview & quick-edit), and toggles 1-click into **Dual-Pane SFTP** (`Local ↔ Remote` and `Remote ↔ Remote`) with lazy SSH auto-connect, scrollable panes, endpoint switcher, drag-and-drop `64 KiB` streaming queue (pause/resume/cancel/retry), `chmod` permissions modal, and persistent state across restarts.
- **Multi-channel ops & agentless remote stats.** Serial (auto-detected `/dev/tty.*`, local echo, flow control), Mosh, Telnet (with permanent red `CLEARTEXT · TELNET` banner), parameterized `{{var}}` Snippets + async Multi-Host parallel execution, Broadcast Input across Bento panes, Group → Bento Grid & Workspace Templates, and read-only remote SSH `CPU`/`RAM`/Load/Disk/Net + process monitor widgets following pane focus.
- **Two-layer tabs, dual-mode BentoBox, Agent Dashboard & `zt` helper.** A 34 px Layer-1 workspace row (`TAB`) sits above a 30 px Layer-2 tab/worktree row (`PAGE`) with held-button horizontal-dominant drag protection. Switch any page seamlessly with zero PTY restart between **Freeform** splits, **`zenpi`-compatible Preset** 3-column layouts (`Project`, `Goal`, `Learn`, `Review`, `Session`), and **Headless Agent Dashboard** (VT painting suspended; isolated agents as Bento cards, linked agents as an interactive Sugiyama DAG with Peek/Action drawer). The static `~2 MB` `zt` CLI orchestrates panes locally or over SSH (`zt grid`, `zt run`, `zt layout mode`, `zt agents`, `zt dag`, `zt ssh`, `zt hosts`, `zt tunnel`, `zt template`, `zt broadcast`, `zt file`, `zt badge`, and Settings-gated `zt send`).
- **Security by default.**
  - Zero listening TCP/UDP control ports: the local daemon uses a `0600` Unix domain socket verified with `LOCAL_PEERCRED` / `SO_PEERCRED`.
  - Fail-closed SSH `known_hosts`, zero silent output-triggered password injection, and SSH agent forwarding OFF by default.
  - Bracketed-paste spoof stripping, shell-paste confirmation, and OSC 52 / terminal-report sanitization.
  - Contained VFS (no `../` or symlink escapes), secrets stored only in macOS Keychain (`unsafe` forbidden workspace-wide outside explicit FFI/PTY/Keychain allowlist).

## What's new in v1.8.4

- **Pane Pin (`AGY GUI`-style), Same-Tier Drag & Per-PAGE Minimize/Restore Dock (`PLT-020` + `CHR-026`, `DEC-20`, `DEC-21`):**
  - Pin any pane via its header thumbtack button (`pane-pin-<id>`) or `zt pane pin`; pinned panes get an accented border and `#N` badge, persist in SQLite `blocks.meta`, and reorder/drag strictly within their own tier (`pinned <-> pinned`, `normal <-> normal`).
  - Minimize any pane inside its current PAGE via its header minimize button (`pane-min-<id>`) or `zt pane minimize` into a compact `30 px` bottom **Minimized Panes Dock** (`#N · title` + 1-click Restore + `×` close) with **zero PTY restart**; PAGEs stay open even when all panes are minimized.
- **Tiered TAB (L1) & PAGE (L2) Pin + Non-Destructive Push-to-Back (`CHR-025`, `DEC-20`):**
  - Right-click any TAB or non-Main PAGE (or use `zt workspace pin|unpin|back` / `zt tab pin|unpin|back`) to **Pin** it to the locked front tier (`Main` stays permanently at L2 index `0`) or **Push to Back** (`推到最后`) non-destructively without archiving or closing any sessions.
  - Mouse drag-and-drop and keyboard reorder preserve smooth **same-tier reordering** (`pinned` among `pinned`, `normal` among `normal`).
- **One-Click Pinned-First Optimize Layout (`CHR-026`, `DEC-21`):**
  - Click the right-rail **Optimize Grid Layout** button (`rail-optimize-layout`), Command Palette, View menu, or run `zt layout optimize` to reflow all visible (non-minimized) panes into an optimal symmetric Bento grid ordered stably as **`[pinned visible panes] ++ [normal visible panes]`**, leaving minimized panes untouched in the dock with zero PTY restarts.
- **Self-Maintained `#N` Grid Numbers & Right-Rail `Call for Grid` (`PLT-020` + `CHR-026` + `TRM-018`, `DEC-22`):**
  - Every pane maintains a globally unique monotonic `#N` grid number persisted in SQLite and displayed on its header and minimized pill.
  - Click the right-rail **`#` Call for Grid** button (`rail-call-grid`) or run `zt call <N>` to move grid `#N` from any other PAGE/TAB (including hibernated or minimized panes) straight into the active PAGE with **zero PTY restart**.
- **All-OS Release CI (`MST-022`):**
  - Ships macOS Apple Silicon (`Zenterm-1.8.4-arm64.dmg`), Linux `x86_64` (`zenterm-1.8.4-x86_64-linux.tar.gz`), and Windows `x86_64` (`zenterm-1.8.4-x86_64-windows.zip` via `.github/workflows/release-windows.yml`).

## What's fixed in v1.8.3

- **Layer-2 PAGE bar anchored flush-left (`CHR-024`, `DEC-18`):**
  - Removed the Layer-1 active-tab horizontal indentation and `└` connector offset from the Layer-2 PAGE strip (`zenterm-two-layer-tabbar`): `Main` (`l2-tab-0`) now sits permanently flush-left at `8 px` (`vp_left = 2 px`, keeping its `6 px` left concave flare completely unclipped) regardless of which Layer-1 TAB is active, across window resizes and drag-reorder, while reclaiming full horizontal width for PAGE tabs.
- **Built-in `zenpi` `50.168` DeepSeek & GPT series verification inside Zenterm (`TRM-017` + `MST-021`, `DEC-19`):**
  - Upgraded `HeadlessAgentHandle` (`zenterm-durable-job`) and `ZenpiBridge` (`zenterm-desktop`) to natively parse real `zenpi --mode headless` v2 nested events (`tool_started` / `tool_finished` / `approval_request` / `turn_completed`) and terminal responses (`id`-correlated `send_prompt_and_wait`), pass isolated per-worker environment variables (`spawn_local_with_env`), and redact configured API keys / `sk-*` bearer tokens before retaining lines in the bounded event ring.
  - Added `zenterm-desktop --probe zenpi-models`, verifying real `zenpi` inside BOTH `ZenpiBridge` headless JSONL AND live Zenterm PTY/VT `TermBlockView` panes across **DeepSeek** (`deepseek-flash`, `deepseek-v4-pro` via `/v1/chat/completions`) and **GPT** (`gpt-6.3-astra`, `gpt-6.2-sol` via `/responses`), in both hermetic loopback mode (default) and live `192.168.50.168:18080` mode (`ZT_ZENPI_50168_LIVE=1`).
- **`b3ehive v3.3` blueprint optimization:**
  - Reconciled stale v3.0.0 headers in `blueprints/00_Master_Blueprint.md` & `blueprints/README.md`, codified `C-ZT-V183-SPEC` (`DEC-18`, `DEC-19`), and refreshed all six same-name `*_Gantt.md` projections and `stack_ir.json`.

## What's fixed in v1.8.2

- **Right-rail opened panes always have a visible, clickable `×` close button:**
  - Removed the top-right floating `Freeform | Preset | Dashboard` switcher overlay that directly covered the right-most pane's `24 px` header and blocked clicking `×` on panes opened from the right widget rail (`Files`, `System`, `Processes`, `Hosts`, `Tunnels`, `Snippets`, `Terminal`), and moved the dense-page virtual HUD pill to the bottom-right so nothing overlaps pane headers.
  - Pinned the `×` close button visibly on all non-terminal right-rail tool/widget panes in interactive windows (even when focus returns to a terminal pane) and stopped `MouseButton::Left` propagation on header buttons so pane-header drag never hijacks clicks on `×` or `Pin`.
- **`Freeform | Preset | Dashboard` mode UI hidden for `b3ehive v3.3` redesign:**
  - Hid the experimental `Freeform | Preset | Dashboard` mode switcher UI while keeping tabs previously saved in `preset`/`dashboard` safely opening in `Freeform` (no trapped tabs) and preserving underlying layout/CLI schemas.
  - Captured the forensic audit of all five mode-semantics flaws and structured redesign options in [`blueprints/V182_B3EHIVE_V33_MODES_DISCUSSION.md`](blueprints/V182_B3EHIVE_V33_MODES_DISCUSSION.md) (`DEC-17`).

## What's fixed in v1.8.1

- **Durable job duplication & orphan lock contention across LRU tab eviction:**
  - Fixed a startup ordering bug where the initially active tab mounted during `open_main_window` before `Hub::bind`, silently dropping `term:job` persistence and causing duplicate spawns / lingering orphan jobs (e.g. holding Codex `thread-writer-locks/*.lock`) once evicted by the 48-pane LRU cache and reopened.
  - Added atomic `Store::merge_block_meta` + direct `ShellHost::merge_block_meta` and synchronous post-mount `term:job` sync, `live_job_for_block` fallback recovery, transient `attach` backoff retries, synchronous kill-before-respawn, single-live-job-per-`block_id` enforcement in `zenterm-jobd`, superseded-detached orphan reaping, and persistent owner-only (`0600`) diagnostic logs (`desktop.log`, `jobd.log`).
- **Eliminated `"Blocked unsafe hyperlink scheme (OSC 8)"` toast spam:**
  - Coding agents (such as Codex) and CLI tools routinely emit passive `file://` and editor-scheme (`vscode://`, `cursor://`) OSC 8 hyperlinks, which re-triggered warning toasts across panes on every LRU tab wake and redraw.
  - Threat Model T-03 stripping in `zenterm-vt` remains strictly enforced (disallowed OSC 8 links are still neutralized to inert plain text and logged at `debug`), while passive OSC 8 warning toasts are suppressed.
- **Preserved unsubmitted injected input across crashes and restarts:**
  - Unsubmitted text injected via `zt send` (without `--enter`), `FillSnippet` (without execute), interrupted deferred-Enter windows, or bracketed-paste composer pastes is now persisted atomically to SQLite (`blocks.meta["term:pending_input"]`) with `injected_job` idempotency and secret-paste filtering.
  - Crash recovery reattaching to the same live durable job never double-pastes; full restarts (`⌘Q` / reboot / respawn) automatically re-inject the saved draft once the shell prompt or bracketed-paste TUI composer settles; pressing `Enter`, `Ctrl+C`, `Ctrl+D`, or `Ctrl+U` immediately clears the saved draft.

## Docs

- Keyboard shortcuts: [docs/SHORTCUTS.md](docs/SHORTCUTS.md)
- Community testing checklist & probes: [docs/COMMUNITY_TESTING.md](docs/COMMUNITY_TESTING.md)
- Architecture & roadmap blueprints: [blueprints/00_Master_Blueprint.md](blueprints/00_Master_Blueprint.md) and [blueprints/reports/termius_roadmap_p2_p3.md](blueprints/reports/termius_roadmap_p2_p3.md)

## Install

Download pre-built releases from [Releases](https://github.com/weiyangzen/zenterm/releases), or build from source below (`v1.8.4` ships pre-built assets for macOS, Linux, and Windows):

| Platform | Asset |
|---|---|
| macOS 13+ on Apple Silicon | `Zenterm-<version>-arm64.dmg` (e.g. `Zenterm-1.8.4-arm64.dmg`) |
| Linux (Ubuntu 24.04 x86_64) | `zenterm-<version>-x86_64-linux.tar.gz` |
| Windows (x86_64 MSVC) | `zenterm-<version>-x86_64-windows.zip` |
| `zt` helper | `zenterm-sh-<target>` (`aarch64-apple-darwin`, static musl `x86_64` / `aarch64-unknown-linux-musl`) |

**macOS:** builds are ad-hoc signed and not notarized. On first launch, right-click `Zenterm.app` and choose **Open**, or run:

```sh
xattr -dr com.apple.quarantine /Applications/Zenterm.app
```

Verify downloads against `SHA256SUMS`. The CycloneDX SBOM is attached as `zenterm.cdx.json`.

## Build from source

You need Rust 1.97 or newer (pinned in `rust-toolchain.toml`).

```sh
cargo run --release -p zenterm-desktop                                # run desktop app
cargo build --release -p zenterm-sh                                   # build zt CLI helper
ZT_RELEASE_OUT=target/release-bundle-1.8.4 packaging/build_release.sh # isolated macOS .app/.dmg, musl zt, SBOM, SHA256SUMS
```

Ubuntu 24.04 build dependencies:

```sh
sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libx11-xcb-dev libxcb1-dev libvulkan-dev libfontconfig1-dev libfreetype6-dev
```

## Repository layout

| Path | Contents |
|---|---|
| `platform/crates/` | Core store (SQLite WAL), UDS RPC, config, layout solver, hot-CWD bus, encrypted Vault, hardened SSH/Serial/Telnet/Mosh `zenterm-conn`, contained/SFTP VFS, daemon |
| `targets/term/` | PTY/channels, VT sanitizer, shell integration, durable jobs (`zenterm-jobd`), `zt` CLI, async GPUI terminal pane |
| `targets/chrome/` | Workspace model, two-layer tab bar, Settings, Hosts/Tunnels/Snippets/Identities/Sync views, window shell & interactive auth/MITM modals |
| `targets/files/` | Hot-CWD + Dual-Pane SFTP controller/UI, tree-sitter preview, agentless local/remote Sysinfo & Processes widgets |
| `app/zenterm-desktop/` | Desktop app assembly, connection manager, headless UI/latency/security probes |
| `verify/` | Oracle acceptance gates (`v1.0`–`v1.6.1`), golden images, non-regression & audit scripts |
| `blueprints/` | `b3ehive v3` specifications, stack IR, Gantt charts, decisions, and roadmap reports |

## License

**[Apache License 2.0 + No Claude Exclusion](LICENSE)** (`LicenseRef-Apache-2.0-No-Claude`; excludes Anthropic, Claude, and Claude Code). See [NOTICE](NOTICE).

---

## 中文简介

Zenterm 是一个使用纯 Rust 与 GPUI 构建的高性能、本地优先（Local-First）、默认安全的终端工作区与 Termius 桌面替代方案。

- **当前版本 `v1.8.4`**：完整支持格子/PAGE/TAB 三层 Pin、非破坏性一键推到最后、当前 PAGE 内格子最小化与底栏恢复、Pin 优先非最小化格子一键最优重排、全局自维护 `#N` 格子编号与右侧边栏 `Call for Grid` 跨 PAGE 零重启调入，并同步发布 **macOS / Linux / Windows** 三端版本：
  1. **格子 Pin、同级拖拽与当前 PAGE 最小化/恢复（`PLT-020` + `CHR-026`）**：每个格子自动维护全局唯一 `#N` 编号，标题栏提供 Pin 与最小化按钮；最小化进底部 Dock（零 PTY 重启），点击一键恢复；同级之间保持鼠标拖拽换位。
  2. **TAB / PAGE 层 Pin 与一键推到最后（`CHR-025`）**：右键菜单或 `zt` 命令可锁定最前（`Main` 永久首位）或非破坏性推到最后，且 Pin 组内 / 普通组内均支持鼠标与键盘自由调序。
  3. **一键最优重排 & 右侧边栏 `Call for Grid`（`CHR-026` + `TRM-018`）**：右侧工具栏一键按 `[Pinned 可见格子] ++ [普通可见格子]` 稳定重排（最小化格子不动）；点击 `#` 按钮或运行 `zt call <N>` 可从其他 PAGE/TAB 零重启将指定编号格子直接调入当前 PAGE。
- **上一版本 `v1.8.3`**：在 `v1.8.2` 基础上完成两项核心体验与工程验收升级，并按 `b3ehive v3.3` 规范完整同步蓝图与甘特图：
  1. **修复第二层 PAGE 标签栏左侧贴边对齐（`CHR-024`, `DEC-18`）**：移除 PAGE 层跟随上方激活 TAB 圆点右移的缩进及 `└` 连接线偏移，使 `Main` 及所有 PAGE 标签永久贴左侧 `8 px` 对齐（保留左凹弧无裁切），无论切换哪一个一级 TAB 或缩放窗口，PAGE 栏左边缘均稳固不动，并释放更多横向标签宽度。
  2. **内置 Zenterm 内测 `zenpi` 跑 `50.168` DeepSeek 与 GPT 系列模型能力（`TRM-017` + `MST-021`, `DEC-19`）**：升级 `HeadlessAgentHandle` 与 `ZenpiBridge` 完整解析 `zenpi --mode headless` v2 嵌套事件与终态响应，支持按 worker 注入隔离环境变量并在事件环落盘前自动脱敏密钥；新增 `zenterm-desktop --probe zenpi-models`，同时通过 `ZenpiBridge` 与 Zenterm 真实 PTY/VT 终端格子端到端验证 DeepSeek（`deepseek-flash`、`deepseek-v4-pro`）与 GPT（`gpt-6.3-astra`、`gpt-6.2-sol`）的工具调用与多轮记忆，默认支持离线回环确定性自测，设置 `ZT_ZENPI_50168_LIVE=1` 可直连 `192.168.50.168:18080` 实机验收。
- **`v1.8.2` 修复摘要**：在 `v1.8.1` 基础上修复右边栏打开格子的关闭体验，并暂时隐藏存在逻辑争议的模式切换条：
  1. **修复右边栏打开的格子关不掉的问题**：移除悬浮在画布右上角、直接遮挡最右侧格子 `×` 关闭按钮的模式切换条，并将超密页虚拟滚动 HUD 移至右下角；在交互窗口中为所有非终端工具/侧栏格子（`Files`、`System`、`Processes`、`Hosts`、`Tunnels`、`Snippets`、`Preview`、`Settings`）常驻显示右上角 `×` 关闭按钮，并在标题栏按钮上阻断左键拖动冒泡，彻底避免拖动标题栏劫持点击 `×`。
  2. **隐藏 `Freeform / Preset / Dashboard` 切换 UI 并归档至 `b3ehive v3.3` 蓝图讨论**：隐藏画布右上角的模式切换条，并将历史保存在 `preset`/`dashboard` 模式的标签页安全恢复为 `Freeform`（不卡死、不丢数据，底层 CLI/Schema 保持兼容）；已将五项逻辑问题与重构方案整理进 [`blueprints/V182_B3EHIVE_V33_MODES_DISCUSSION.md`](blueprints/V182_B3EHIVE_V33_MODES_DISCUSSION.md)（`DEC-17`）待讨论敲定。
- **`v1.8.1` 修复摘要**：在 `v1.8.0`（跨项目 `zenpi` 协同、双层标签栏单击防误拖、Preset BentoBox 与 Headless Agent Dashboard / DAG）及 `v1.5.0`–`v1.7.1` 完整 Termius 对齐与超大规模虚拟化能力之上，重点修复三项核心稳定性与体验问题：
  1. **修复多标签 LRU 淘汰切回时重复拉起与孤儿进程抢锁问题**：根治启动首标签在 `Hub::bind` 之前挂载导致 `term:job` 落库丢失的竞态，改为同步原子 `merge_block_meta` 立即落盘 SQLite；补充按 `block_id` 兜底找回存活 job、`attach` 退避重试、重拉前同步清理旧 job、`zenterm-jobd` 单 `block_id` 唯一存活约束、被取代 `Detached` 孤儿自动回收，以及 `0600` 权限持久化诊断日志（`desktop.log` / `jobd.log`）。
  2. **根除 `"Blocked unsafe hyperlink scheme (OSC 8)"` 弹窗刷屏**：定位根因为 Codex 等编码 Agent 与 CLI 工具频繁输出 `file://`、`vscode://` 等被动 OSC 8 超链接，并在标签 LRU 唤醒重绘时反复触发告警；在完整保留 `zenterm-vt` T-03 安全剥离（所有非白名单协议仍静默降级为纯文本并记录 debug 日志）的前提下，取消被动 OSC 8 警告弹窗刷屏。
  3. **崩溃或重启时保留输入框未提交的注入内容**：对通过 `zt send`（无 `--enter`）、Snippet 填充（不执行）、延迟回车窗口或 Composer 括号粘贴写入的未提交内容，原子持久化至 SQLite（`blocks.meta["term:pending_input"]`，附带敏感凭证过滤与 `injected_job` 幂等标识）。崩溃重连同一存活 job 时不重复粘贴；正常退出/重启/进程重建后待 Shell 提示符或 TUI 输入框就绪自动恢复注入；用户按下 `Enter`、`Ctrl+C`、`Ctrl+D` 或 `Ctrl+U` 后立即清理。
- **社区测试**：macOS Apple Silicon 可日常使用；因时间与硬件条件限制，真机交互手势、自定义 `ProxyCommand`、物理串口 / `mosh-client` 及 Linux 真机桌面运行请参考 [docs/COMMUNITY_TESTING.md](docs/COMMUNITY_TESTING.md) 帮忙实测并反馈，感谢大家的测试、issue 反馈与分享！
