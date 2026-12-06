# Community testing

Zenterm 1.0.0 is published as a **community-testing pre-release**.

On the developer's machine (macOS 26, Apple M1 Ultra), every check below passed once, when its own item was accepted. The receipts are in `verify/receipts/`. The final release gate (`verify/gates/gate_stack_all.sh`) only runs checks that need no window: build, signing, SBOM, cargo-deny, cargo-audit, unsafe audit and secret scan. The checks in this file open real windows and measure timing, so they depend on the machine. That makes your results on real hardware the evidence we need.

Please file results as GitHub issues with the label `community-test`. Include:
- OS version;
- CPU and GPU;
- display refresh rate;
- shell;
- the `ZT_*` lines a probe printed.

## How to run the probes

From a source checkout (Rust 1.97 or newer):

```sh
cargo build --release -p zenterm-desktop
B=target/release/zenterm-desktop
$B --probe latency    # ZT_PROCESS_P95_US, ZT_P95_US (key-to-photon), ZT_REFRESH_US
$B --probe flood      # ZT_FLOOD_MS, ZT_FLOOD_RAW_PTY_MIBS
$B --probe stress     # ZT_STRESS_P95_FRAME_MS
$B --probe hotcwd     # ZT_HOTCWD_LOCAL_MS, ZT_HOTCWD_SSH_MS, ZT_FOCUS_STEAL
$B --probe security   # ZT_SECURITY_CASES, ZT_SECURITY_FAILURES
$B --probe ime        # ZT_IME_COMMIT
```

Each probe opens a window for a few seconds. Leave the mouse and keyboard alone while it runs, and close other heavy workloads first.

## Checklist and budgets

| Check | Budget | Developer measurement (macOS, M1 Ultra, 100 Hz) |
|---|---|---|
| Cold start (launch to first frame) | ≤ 300 ms | 211–255 ms |
| Idle RSS | ≤ 110 MB | 103.5–104.2 MB |
| Key-to-render-ready p95 | ≤ 4 ms | 0.5–1.3 ms |
| Key-to-photon p95 | ≤ render-ready + 1 refresh + 2 ms | 9.1–11.1 ms |
| 100 MB output flood | ≤ max(1 s, 1.1 × raw PTY time), cap 2.5 s | 1.7–2.4 s on a lightly loaded host; > 3 s under heavy load |
| Stress: 10 workspaces × 5 tabs × 4 panes | p95 frame ≤ 16.7 ms | 11.7–11.9 ms |
| Hot-CWD (files pane follows `cd`) | ≤ 100 ms, keyboard focus never stolen | local 18–20 ms, SSH 9–12 ms |
| Security corpus (107 adversarial cases) | 0 failures | 0 failures |
| CJK IME | commits `你好` | ok |
| Golden visuals | Dark and Light match `app/zenterm-desktop/tests/golden/` within 3% | ok |

To compare against the golden images, run `zenterm-desktop --golden main --theme dark` (or `light`) and screenshot the 1280×800 window.

## Wanted: Linux (Ubuntu 24.04) desktop

The Linux build comes from GitHub Actions on `ubuntu-24.04`, with the Wayland and X11 backends enabled. It has **never been run by the developer**. We especially want reports on:

- the window opens on Wayland (GNOME) and on X11;
- the shell starts, and the files pane follows `cd` (hot-CWD);
- copy and paste, IME (fcitx5 / ibus), HiDPI scaling;
- SSH with keys or ssh-agent (saving secrets is macOS-only for now: Linux has no Secret Service backend yet);
- the probe results above.

## Not yet available

- **Windows:** a port (ConPTY, named pipes, Windows credential store) is planned and will be tested in a Windows VM before release.
- **Signing:** the macOS build is ad-hoc signed, with no Developer ID and no notarization yet. On first launch, right-click `Zenterm.app` and choose **Open**. Alternatively, run `xattr -dr com.apple.quarantine /Applications/Zenterm.app`.
