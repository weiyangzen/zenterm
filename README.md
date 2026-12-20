# Zenterm

Zenterm is a fast, local-first, security-hardened terminal workspace and Termius replacement written in pure Rust and rendered with [GPUI](https://www.gpui.rs).

![Zenterm main window (dark)](app/zenterm-desktop/tests/golden/main-dark.png)

> **Status: v1.8.0 (Cross-project `zenpi` synergy: Two-Layer TabBar single-click drag fix, `zenpi` Auto-Format Preset BentoBox mode, Headless Agent Dashboard + Sugiyama DAG canvas, and standalone `zt dag` / `zt agents` CLI).** Runs daily on macOS (Apple Silicon) and Linux (Ubuntu 24.04 Wayland/X11). Windows `x86_64-pc-windows-msvc` builds and verifies in cross-compile/CI; real hardware Serial/Mosh and custom `ProxyCommand` bastions are tracked in [docs/COMMUNITY_TESTING.md](docs/COMMUNITY_TESTING.md).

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

## Docs

- Keyboard shortcuts: [docs/SHORTCUTS.md](docs/SHORTCUTS.md)
- Community testing checklist & probes: [docs/COMMUNITY_TESTING.md](docs/COMMUNITY_TESTING.md)
- Architecture & roadmap blueprints: [blueprints/00_Master_Blueprint.md](blueprints/00_Master_Blueprint.md) and [blueprints/reports/termius_roadmap_p2_p3.md](blueprints/reports/termius_roadmap_p2_p3.md)

## Install

Download pre-built releases from [Releases](https://github.com/weiyangzen/zenterm/releases), or build from source below (`v1.7.1` can be built directly on macOS into an isolated bundle):

| Platform | Asset |
|---|---|
| macOS 13+ on Apple Silicon | `Zenterm-<version>-arm64.dmg` (e.g. `Zenterm-1.7.1-arm64.dmg`) |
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
ZT_RELEASE_OUT=target/release-bundle-1.7.1 packaging/build_release.sh # isolated macOS .app/.dmg, musl zt, SBOM, SHA256SUMS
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

- **当前版本 `v1.6.1`**：涵盖 `v1.5.0`–`v1.6.1` 完整桌面 Termius 对齐能力（加密 Vault 与分组继承、纯 Rust Ed25519 密钥生成、`~/.ssh/config` 多跳 `ProxyJump`、非阻塞异步 SSH / TOFU / 2FA / 红警 MITM 拦截、`-L/-R/-D` 端口转发、不抢焦点的 Hot-CWD 与可拖拽双栏 SFTP 队列、`Serial / Mosh / Telnet`、参数化 `{{var}}` Snippets 与 Multi-Host 并发执行、Broadcast Input、无远端代理的 SSH 实时系统与进程监控、`.ztvault` Argon2id/AES-GCM 离线加密同步及 `zt` CLI 全套编排）。
- **社区测试**：macOS Apple Silicon 可日常使用；因时间与硬件条件限制，真机交互手势、自定义 `ProxyCommand`、物理串口 / `mosh-client` 及 Linux 真机桌面运行请参考 [docs/COMMUNITY_TESTING.md](docs/COMMUNITY_TESTING.md) 帮忙实测并反馈，感谢大家的测试、issue 反馈与分享！
