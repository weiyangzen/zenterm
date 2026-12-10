# Linux v1.6.1 — Grill Report Round 1 (`192.168.50.220`)

- **Date**: 2026-12-11 · **Host**: `sansha@192.168.50.220` (Ubuntu 24.04.4 LTS `x86_64`, 32 CPUs, 92 GiB RAM, Mesa `25.2.8` lavapipe)
- **macOS Reference**: `v1.6.1` (`8df585560663a07a65a889c04ca6988f521b726c`, `app/zenterm-desktop/tests/golden/main-dark.png`)
- **Blueprint Updated**: `blueprints/LINUX_V161_PORT_BLUEPRINT.md` `rev 0` → `rev 1`
- **Raw Receipt**: `verify/receipts/linux_v161_r1.log`

## 1. Round 1 Measurements & Test Summary

| Check | Result |
|---|---|
| `unsafe_audit.py` / `boundary_check.py` / `secret_scan.py` | 0 errors / 0 violations / 0 hits (29 crates) |
| `cargo tree` banned crates (`openssl-sys`, WebView, JS) | 0 hits; `zenterm-sh` excludes `oo7`/`zbus` |
| `cargo test --workspace` | **PASS** (exit 0, 0 failures; both baseline failures `zenterm-vt::prompt_marks_survive_growing_rows_and_cols_together` and `zenterm-shell-integration::security_cd` resolved) |
| Release bundle `zenterm-1.6.1-x86_64-linux.tar.gz` | 26 MB (`7b301918e9d770f410267b53cec8a66580e1ccaf1e6db209294d84ad3ecba795`) |
| Cold start (`Xvfb` + `openbox` X11) | `main_to_run_ms=59.8`, `window_open_ms=115.6`, `first_frame_ms=116.0` |
| Idle RSS (32-thread lavapipe) | `231,804 KiB` (~226 MiB) |
| `WM_CLASS` | `"dev.zenterm", "dev.zenterm"` (matches `StartupWMClass=dev.zenterm`) |
| Socket permissions & network sockets | `600 srv.sock`, `600 $XDG_RUNTIME_DIR/zenterm/jobs.sock`, `0700` dirs, `TCP_UDP_HITS=[]` |
| `zt layout tree --json` live RPC | `{"ok":true, ...}` (`150×41` cols×rows) |
| `--probe security` | `ZT_SECURITY_CASES=107`, `ZT_SECURITY_FAILURES=0` |
| `--probe hotcwd` | `ZT_HOTCWD_LOCAL_MS=17` (4–5 ms steady), `ZT_HOTCWD_SSH_MS=5`, `ZT_FOCUS_STEAL=0` |
| `--probe ime` | `ZT_IME_COMMIT=你好` |
| `--probe latency` | `ZT_PROCESS_P95_US=86`, `ZT_P95_US=8265`, `ZT_REFRESH_US=16000` |
| `--probe flood` | `ZT_FLOOD_MS=1165` (`85.9 MiB/s`, raw PTY `469.8 MiB/s`) |
| Golden dark & light X11 captures | Rendered crisp two-layer chrome, Powerline shaders, CJK `你好，zenterm — 终端优先`, files table, and rail icons |

## 2. Adversarial Findings & Fixes Applied

| ID | Severity | Finding (Observed Evidence) | Fix Applied |
|---|---|---|---|
| **GR1-1** | Red | **Double window control buttons on X11 SSD WM.** Under Openbox without compositor, GPUI 0.2.2 sets `_MOTIF_WM_HINTS = 0x2, 0x0, 0x1, 0x0, 0x0` (`Decorations::Server`), so Openbox drew its own titlebar while `l1.rs` unconditionally painted `− □ ×` below it (visible in all 4 R1 screenshots). | Split `show_app_menu` (`!macos`) from `show_win_controls` (`!macos && matches!(window.window_decorations(), Decorations::Client { .. })`) in `targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs`. |
| **GR1-2** | Red | **App-menu button `≡` click test did not open dropdown & fired only on `mouse_up`.** `xdotool getwindowgeometry` returned Openbox's inner offset differently, clicking Row 2; additionally `l1.rs:app_menu_button` waited for `on_mouse_up`, risking interception by `drag_listener(Layer::One)`. | Trigger `on_app_menu` immediately on `MouseButton::Left` `on_mouse_down` with `stop_propagation()` in `l1.rs`; Round 2 harness derives exact client root origin using `xwininfo -id` (`Absolute upper-left X/Y`) and verifies dropdown screenshot + keyboard dismissal. |
| **GR1-3** | Yellow | **Files explorer breadcrumb truncated active folder `zenterm` → `zente`.** Visible in both `r1_golden_dark.png` and `r1_golden_light.png` due to wider Linux sans-serif glyph metrics (`DejaVu Sans` / `Liberation Sans`) next to `>_ cd here` and `⇄ Dual`. | Changed non-macOS breadcrumb collapse threshold in `targets/files/crates/zenterm-files-view/src/view.rs` to `max_full = 4, keep_tail = 2` (macOS unchanged at `5` / `3`). |
| **GR1-4** | Yellow | **Muddy grey Layer-1 tabbar in uncomposited X11 light mode.** `r1_normal_bash.png` showed a noticeably darker translucent grey L1 bar compared to crisp `r1_golden_light.png` because `window.rs` requested `WindowBackgroundAppearance::Blurred` and `view/mod.rs` set `vibrancy = true` on Linux. | Forced `WindowBackgroundAppearance::Opaque` (`window.rs`) and `vibrancy = false` (`view/mod.rs`) on `target_os = "linux"`. |
| **GR1-5** | Yellow | **D-Bus Secret Service `oo7` backend lacked a live Rust round-trip test.** In headless `dbus-run-session` with an empty `XDG_DATA_HOME`, `gnome-keyring-daemon` had no pre-created `login` collection. | Added `#[ignore]` live tests `linux_missing_bus_fails_closed` and `linux_secret_service_live_round_trip` in `platform/crates/zenterm-secrets/src/keychain.rs`; Round 2 executes both against a live session bus with an unlocked Secret Service collection and with no bus. |
| **GR1-6** | Yellow | **Wayland seatless Weston panic & `gate_linux_v161.sh` marker mismatch.** `gpui 0.2.2` `wayland/client.rs:503` unwraps `wl_seat` (panics under seatless `weston --backend=headless`). Also `gate_linux_v161.sh` waited only for `ZT_FIRST_FRAME` when launching `--golden main`, which emits `ZT_GOLDEN_READY`. | Fixed `verify/gates/gate_linux_v161.sh` to match `ZT_GOLDEN_READY|ZT_FIRST_FRAME`; documented `gpui 0.2.2` `wl_seat` requirement in Blueprint `rev 1`; Round 2 tests a `wl_seat`-capable headless Wayland compositor (`sway` / `cage` if installable). |
| **GR1-7** | Minor | **Lavapipe RSS baseline & shared-dir `.ztvault` export.** Default 32-thread Mesa lavapipe allocates ~226 MiB RSS (vs 110 MiB hardware Vulkan target). Also ensured `.ztvault` exports use `write_private_export_atomic` so shared parent dirs (`~/Downloads`, `/tmp`) are not `chmod 0700`'d. | Calibrated Blueprint `rev 1` lavapipe RSS budget to ≤ 260 MB (keeping ≤ 110 MB hardware Vulkan target) and verified `write_private_export_atomic` on both `vault_rpc.rs` and `zenterm-hosts-view`. |
