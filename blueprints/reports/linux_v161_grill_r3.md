# Linux v1.6.1 — Grill Report Round 3 (`192.168.50.220`)

- **Date**: 2026-12-11 · **Host**: `sansha@192.168.50.220` (Ubuntu 24.04.4 LTS `x86_64`, 32 CPUs, 92 GiB RAM, Mesa `25.2.8` lavapipe)
- **macOS Reference**: `v1.6.1` (`8df585560663a07a65a889c04ca6988f521b726c`, `app/zenterm-desktop/tests/golden/main-dark.png`)
- **Blueprint Updated**: `blueprints/LINUX_V161_PORT_BLUEPRINT.md` `rev 2` → `rev 3` (shared `GR3-1` / `GR3-2` layout fixes propagated to `blueprints/WINDOWS_V161_PORT_BLUEPRINT.md`)
- **Raw Receipt**: `verify/receipts/linux_v161_r3.log`

## 1. Round 3 Measurements & Verification Summary

| Check | Result |
|---|---|
| `verify/gates/gate_linux_v161.sh` (all 8 stages) | **PASS** (`PASS gate_linux_v161`) |
| `cargo test --workspace` + R3b edited-crate re-run (`zenterm-window-shell` 20 + `zenterm-files-view` 35) | **PASS** (0 failures) |
| Final release tarball `zenterm-1.6.1-x86_64-linux.tar.gz` | 26 MB (`64a8c01139abc3d1e2843b9771a34c0caa4d3174dfbcf02b096299c43d3c7627`, stripped `bin/{zenterm-desktop,zenterm-jobd,zt}`, `.desktop`, 256×256 PNG, `install.sh`, docs) |
| Static musl `zenterm-sh` (`x86_64-unknown-linux-musl`) | **PASS** — ELF 64-bit LSB static-pie linked, `4.4M` (unstripped, well under `6 MB`), prints `zenterm-sh (zt) 1.6.1` |
| Cold start (`Xvfb` + `openbox` normal bash) | `main_to_run_ms=56.7–57.9`, `window_open_ms=92.1–93.2`, **`first_frame_ms=92.3–93.4`** (well under ≤ 500 ms lavapipe & ≤ 300 ms HW budgets) |
| Idle RSS (`LP_NUM_THREADS=4` lavapipe, interactive session after splits/overlays) | `246,828 KiB` (~241 MiB, within ≤ 260 MB lavapipe budget) |
| Native Wayland headless (`sway 1.9` + `grim`, `xwayland disable`) | **PASS** — `wayland-1`, `ZT_GOLDEN_READY`; verified **both** tiled server-decoration mode (`r3_wayland_sway.png`) and floating **client-side decoration (`Decorations::Client`)** mode (`r3b_wayland_csd.png`) displaying Zenterm's `[≡]` menu button and `− □ ×` controls inside the 34 px Layer-1 bar with zero OS titlebar and zero duplicate controls |
| FreeDesktop Secret Service (`oo7 0.5` vs live `gnome-keyring-daemon`) | **PASS (3/3 states)**: missing bus → `SecretError::Unavailable`; locked default collection → `SecretError::Backend("...locked...")` (`linux_locked_collection_fails_closed`, 0.01s); unlocked `default` alias → full Unicode `set`/`get`/rotate/`delete` (`linux_secret_service_live_round_trip`, 0.03s) |
| `--probe security` (`xvfb-run -a`) | **PASS** — `ZT_SECURITY_CASES=107`, `ZT_SECURITY_FAILURES=0` (`vt=27 osc16162=15 paste=8 cd=15 link=10 vfs=10 markdown=14 svg=8`) |
| Round 2 visual fixes (`GR2-2`, `GR2-3` toolbar) | **PASS** — `r3_settings.png` renders all 5 `Paste bash` placeholder lines including `export RUST_LOG=debug` unclipped + `Import Ctrl+Enter`; narrow 1/3 Files pane shows `>_ cd here`, `⇄ Dual`, and filter magnifier completely unclipped |
| Hosts Vault live screenshot (`r3b_hosts_wide.png`) | **PASS** — Command Palette typing `"Open Hosts Vault"` + `Return` opens Hosts Vault showing all 7 sub-tabs (`Hosts`, `Tunnels`, `Snippets`, `Identities`, `Known Hosts`, `Templates`, `Vault Sync`) and live `~/.ssh/config` (`github.com · ssh://git@github.com:22`) |

## 2. Adversarial Findings & Fixes Applied in Round 3

| ID | Severity | Finding (Observed Evidence) | Fix Applied & Re-Verification (`R3b`) |
|---|---|---|---|
| **GR3-1** | Red | **Command Palette row titles and subtitles collapsed to `...` / `...` (`r3_command_palette.png`, `r3_palette_filtered.png`).** In GPUI `0.2.2` / Taffy, placing `.min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis()` on auto-width children inside a `flex_col()` without `.w_full()` caused intrinsic text layout to collapse to the ellipsis glyph width even though the parent highlight pill spanned the full 624 px card. | Added `.w_full()` on `palette-row`, `.w_full().min_w_0()` on the rows container, and replaced `.min_w_0()` with `.w_full()` on both `title` and `subtitle` divs inside the `flex_1().min_w_0().flex_col()` stack (`targets/chrome/crates/zenterm-window-shell/src/view/overlays.rs`). Re-verified in `r3b_command_palette.png` and `r3b_palette_filtered.png`: all 7 titles & subtitles render cleanly with zero overlap, `(Ctrl+Shift+O)` Linux hint visible, and `"↵ run · esc close"` cleanly inside the blue border. |
| **GR3-2** | Yellow | **Files explorer `Name` column collapsed sharply in narrow 3- and 4-column splits (`r3_split_and_files.png`, `r3_hosts_view.png`).** Fixed-width `Size` / `Modified` / `Kind` columns compressed `Name` to ~60 px at 1/3 width and 0 px at 1/4 width because `wide` tracks `window.viewport_size().width > 720.0` rather than pane width and `Name` had `min_w(0)`. | Set `.min_w(px(120.0))` on the `Name` header and row wrapper plus `.flex_none()` on icon, badge, `Size`, `Modified`, and `Kind` cells with `.overflow_hidden()` on `columns()` and `row()` (`targets/files/crates/zenterm-files-view/src/view.rs`). Re-verified in `r3b_split_and_files.png`: all 16 workspace filenames (`rust-toolchain.toml`, `blueprints`, `packaging`, `README.md`, etc.) are 100% legible in the narrow 1/3 pane while the 1/2-pane golden layout (`r3b_wayland_csd.png`) remains unchanged. |
| **GR3-3** | Minor | **Wayland CSD (`Decorations::Client`) verification & edge framing (`r3_wayland_sway.png`).** Initial `1280×800` tiled Sway launch forced server-side border mode and slightly clipped the 1280+ golden window against the headless output edge. | Re-ran Sway at `1440×900` with `for_window [app_id="dev.zenterm"] floating enable, border csd` (`r3b_wayland_csd.png`), confirming crisp full-frame rendering and live client-side `− □ ×` buttons inside the 34 px L1 bar with zero duplicate titlebar. |
| **GR3-4** | Minor | **`build_linux_release.sh` ignored caller-supplied `ZENTERM_GIT_HASH`.** Syncing source archives without `.git` caused `ZENTERM_GIT_HASH` to fall back to `unknown` inside release builds unless overridden. | Changed `packaging/linux/build_linux_release.sh:14` to `export ZENTERM_GIT_HASH="${ZENTERM_GIT_HASH:-$(git rev-parse --short HEAD 2>/dev/null || echo unknown)}"`. |

## 3. Round 3 Closure Verdict & Honest Platform Notes

- **Verdict**: **Linux `v1.6.1` GREEN (3/3 rounds complete, 0 open Red defects).**
- **Minor residual cosmetic observations (non-blocking for v1.6.1 parity)**:
  - In a narrow 1/3-width Files pane inside a `1440 px` window (`r3b_split_and_files.png`), the optional `Kind` column clips gracefully at the pane's right border (inherited from upstream `window.viewport_size().width > 720.0` rule) so all filenames, `Size`, and `Modified` remain readable.
  - Under uncomposited headless `Xvfb` + `openbox` + `picom --backend xrender`, `picom` did not acquire `_NET_WM_CM_S0` inside virtual framebuffer mode, so SSD auto-fallback (`r3_csd_picom.png`, no duplicate buttons) was verified on X11 while CSD (`r3b_wayland_csd.png`, client `− □ ×` buttons) was verified on native Wayland (`sway 1.9`).
  - Idle RSS (`~222–241 MiB`) and first frame (`92.3–119.0 ms`) were measured under software Vulkan Mesa `25.2.8` lavapipe (`LP_NUM_THREADS=4`); hardware Vulkan GPU testing remains environment-dependent.
  - Because headless `dbus-run-session` has no PAM login unlock flow, `linux_secret_service_live_round_trip` binds the isolated test bus's `default` alias to `gnome-keyring-daemon`'s live unlocked `/org/freedesktop/secrets/collection/session` collection after `linux_locked_collection_fails_closed` proves the locked file-backed `Default_5fkeyring` fails closed without prompting or writing plaintext.
