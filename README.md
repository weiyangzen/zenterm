# Zenterm

Zenterm is a fast, local-first, security-hardened terminal workspace and Termius replacement written in pure Rust and rendered with [GPUI](https://www.gpui.rs).

![Zenterm main window (dark)](app/zenterm-desktop/tests/golden/main-dark.png)

> **Status: v1.8.1 (Durability & UX reliability patch on top of v1.8.0: fixes startup-tab durable job duplication & orphan lock contention, removes passive OSC 8 hyperlink toast spam while preserving T-03 stripping, and preserves unsubmitted injected input drafts across crashes and restarts).** Runs daily on macOS (Apple Silicon) and Linux (Ubuntu 24.04 Wayland/X11). Windows `x86_64-pc-windows-msvc` builds and verifies in cross-compile/CI; real hardware Serial/Mosh and custom `ProxyCommand` bastions are tracked in [docs/COMMUNITY_TESTING.md](docs/COMMUNITY_TESTING.md).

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

Download pre-built releases from [Releases](https://github.com/weiyangzen/zenterm/releases), or build from source below (`v1.8.1` can be built directly on macOS into an isolated bundle):

| Platform | Asset |
|---|---|
| macOS 13+ on Apple Silicon | `Zenterm-<version>-arm64.dmg` (e.g. `Zenterm-1.8.1-arm64.dmg`) |
| Linux (Ubuntu 24.04 x86_64) | `zenterm-<version>-x86_64-linux.tar.gz` |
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
ZT_RELEASE_OUT=target/release-bundle-1.8.1 packaging/build_release.sh # isolated macOS .app/.dmg, musl zt, SBOM, SHA256SUMS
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

- **当前版本 `v1.8.1`**：在 `v1.8.0`（跨项目 `zenpi` 协同、双层标签栏单击防误拖、Preset BentoBox 与 Headless Agent Dashboard / DAG）及 `v1.5.0`–`v1.7.1` 完整 Termius 对齐与超大规模虚拟化能力之上，重点修复三项核心稳定性与体验问题：
  1. **修复多标签 LRU 淘汰切回时重复拉起与孤儿进程抢锁问题**：根治启动首标签在 `Hub::bind` 之前挂载导致 `term:job` 落库丢失的竞态，改为同步原子 `merge_block_meta` 立即落盘 SQLite；补充按 `block_id` 兜底找回存活 job、`attach` 退避重试、重拉前同步清理旧 job、`zenterm-jobd` 单 `block_id` 唯一存活约束、被取代 `Detached` 孤儿自动回收，以及 `0600` 权限持久化诊断日志（`desktop.log` / `jobd.log`）。
  2. **根除 `"Blocked unsafe hyperlink scheme (OSC 8)"` 弹窗刷屏**：定位根因为 Codex 等编码 Agent 与 CLI 工具频繁输出 `file://`、`vscode://` 等被动 OSC 8 超链接，并在标签 LRU 唤醒重绘时反复触发告警；在完整保留 `zenterm-vt` T-03 安全剥离（所有非白名单协议仍静默降级为纯文本并记录 debug 日志）的前提下，取消被动 OSC 8 警告弹窗刷屏。
  3. **崩溃或重启时保留输入框未提交的注入内容**：对通过 `zt send`（无 `--enter`）、Snippet 填充（不执行）、延迟回车窗口或 Composer 括号粘贴写入的未提交内容，原子持久化至 SQLite（`blocks.meta["term:pending_input"]`，附带敏感凭证过滤与 `injected_job` 幂等标识）。崩溃重连同一存活 job 时不重复粘贴；正常退出/重启/进程重建后待 Shell 提示符或 TUI 输入框就绪自动恢复注入；用户按下 `Enter`、`Ctrl+C`、`Ctrl+D` 或 `Ctrl+U` 后立即清理。
- **社区测试**：macOS Apple Silicon 可日常使用；因时间与硬件条件限制，真机交互手势、自定义 `ProxyCommand`、物理串口 / `mosh-client` 及 Linux 真机桌面运行请参考 [docs/COMMUNITY_TESTING.md](docs/COMMUNITY_TESTING.md) 帮忙实测并反馈，感谢大家的测试、issue 反馈与分享！
