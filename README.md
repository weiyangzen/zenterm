# Zenterm

Zenterm is a fast, secure terminal workspace written in pure Rust and rendered with [GPUI](https://www.gpui.rs).

![Zenterm main window (dark)](app/zenterm-desktop/tests/golden/main-dark.png)

> **Status: 1.0.0 community-testing pre-release.** It runs daily on macOS (Apple Silicon). The Linux build has not been run by the developer yet, and Windows is not available. See [docs/COMMUNITY_TESTING.md](docs/COMMUNITY_TESTING.md) and please report your results.

## What it is

- **Terminal first.** The terminal core is alacritty_terminal plus a security sanitizer, running on a dedicated reader and parser pipeline. Panes tile freely, and command blocks are durable: they can be reattached after the window closes.
- **Hot-CWD files explorer.** The files pane follows the focused terminal's working directory, locally and over SSH, without stealing keyboard focus. It previews and quick-edits source code (41 tree-sitter grammars), Markdown, SVG, CSV and images.
- **Two-layer tabs.** A 34 px workspace row sits above a 30 px row of tabs and git worktrees. Opening a worktree runs plain `git worktree` with argv only, never through a shell.
- **`zt` helper.** A static, roughly 2 MB binary that talks to Zenterm from any shell, including over SSH. Commands include `zt view`, `zt edit`, `zt run`, `zt ssh`, `zt file`, `zt notify` and `zt badge`.
- **Security by default.**
  - No TCP or UDP sockets. The local daemon listens on a 0600 Unix socket and checks the peer UID with PEERCRED.
  - Strict SSH `known_hosts`.
  - Paste confirmation and bracketed-paste spoof protection.
  - OSC 52 and terminal-report hardening.
  - The files view is contained: no `../` or symlink escapes.
  - Secrets are kept in the macOS Keychain. Linux has no Secret Service backend yet, so saved secrets are unavailable there; SSH keys and ssh-agent work.
  - `unsafe` is forbidden in all crates except `zenterm-pty` and `zenterm-secrets`.

## Install

Download from [Releases](https://github.com/weiyangzen/zenterm/releases).

| Platform | Asset |
|---|---|
| macOS 13+ on Apple Silicon | `Zenterm-1.0.0-arm64.dmg` |
| Ubuntu 24.04 (x86_64) | `zenterm-1.0.0-x86_64-linux.tar.gz` |
| `zt` helper | `zenterm-sh-<target>`; static musl builds for Linux x86_64 and aarch64 |

**macOS:** this build is ad-hoc signed and not notarized. On first launch, right-click `Zenterm.app` and choose **Open**. Alternatively, run:

```sh
xattr -dr com.apple.quarantine /Applications/Zenterm.app
```

Verify downloads against `SHA256SUMS`. The CycloneDX SBOM is attached as `zenterm.cdx.json`.

## Build from source

You need Rust 1.97 or newer (pinned in `rust-toolchain.toml`).

```sh
cargo run --release -p zenterm-desktop   # the app
cargo build --release -p zenterm-sh      # the zt helper
packaging/build_release.sh               # macOS .app/.dmg, musl zt, SBOM, SHA256SUMS
```

Ubuntu 24.04 build dependencies:

```sh
sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libx11-xcb-dev libxcb1-dev libvulkan-dev libfontconfig1-dev libfreetype6-dev
```

## Repository layout

| Path | Contents |
|---|---|
| `platform/crates/` | Shared platform: store, RPC, config, layout, hot-CWD bus, SSH connections, contained VFS, daemon |
| `targets/term/` | PTY, VT pipeline, shell integration, durable jobs, the `zt` CLI, terminal view |
| `targets/chrome/` | Workspace model, two-layer tab bar, window shell |
| `targets/files/` | Files model, preview, files view, side widgets |
| `app/zenterm-desktop/` | Thin assembly of the desktop app |
| `verify/` | Acceptance gates, golden images, receipts |
| `blueprints/` | Design blueprints, decisions and reports from development. `blueprints/learn/` holds study notes about WaveTerm (see `NOTICE`). |

## License

[Apache License 2.0](LICENSE). See [NOTICE](NOTICE).

---

## 中文简介

Zenterm 是一个用纯 Rust 和 GPUI 实现的终端工作区。它以终端为主体，文件浏览器会自动跟随当前终端的目录（本地和 SSH 都支持），顶部是两层标签栏（工作区和标签/worktree）。默认安全：不开任何网络端口，粘贴和终端回读都做了防护。

当前版本 1.0.0 是**社区测试版**。macOS（Apple Silicon）可以日常使用。Linux 版由 CI 构建，开发者还没有实际运行过，欢迎按 [docs/COMMUNITY_TESTING.md](docs/COMMUNITY_TESTING.md) 测试后提 issue。Windows 版正在移植中。
