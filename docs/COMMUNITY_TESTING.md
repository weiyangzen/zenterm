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
$B --probe extreme-scale # ZT_EXTREME_COLD_OPEN_MS, ZT_EXTREME_206_P95_FRAME_MS, ZT_EXTREME_MOUNTED_PANES
$B --probe hotcwd     # ZT_HOTCWD_LOCAL_MS, ZT_HOTCWD_SSH_MS, ZT_FOCUS_STEAL
$B --probe security     # ZT_SECURITY_CASES, ZT_SECURITY_FAILURES
$B --probe ime          # ZT_IME_COMMIT
$B --probe zenpi-models # ZT_ZENPI_MODELS_PASSED, ZT_ZENPI_PTY_VT, ZT_ZENPI_SECRET_LEAK (set ZT_ZENPI_50168_LIVE=1 for live 50.168)
```

Each probe opens a window for a few seconds. Leave the mouse and keyboard alone while it runs, and close other heavy workloads first.

## Checklist and budgets

| Check | Budget | Developer measurement (macOS, M1 Ultra, 100 Hz) |
|---|---|---|
| Grid/PAGE/TAB pin, push-to-back, minimize dock, pinned-first optimize & Call-for-Grid (`v1.8.4`) | 0 PTY restarts across minimize/restore/optimize/cross-PAGE Call-for-Grid; strict same-tier mouse drag across L1/L2/Pane; `#N` grid numbering persisted | Verified in `v184_grid_pin_min_call` closure suite & `gate_mst_v184_release.sh` |
| Layer-2 PAGE bar flush-left alignment (`v1.8.3`) | `l2-tab-0` at `8.0 px` (`±0.5 px`) across all L1 TAB switches, resizes & L2 drag reorder | Verified in `v183_page_left_align` closure suite |
| `zenpi` `50.168` DeepSeek & GPT models inside Zenterm (`v1.8.3`) | 4/4 models (`deepseek-flash`, `deepseek-v4-pro`, `gpt-6.3-astra`, `gpt-6.2-sol`) + PTY/VT + 0 secret leaks | Verified in loopback & live `192.168.50.168:18080` (`--probe zenpi-models`) |
| TabBar single-click vs drag (`v1.8.0`) | 0 accidental drags on Tap-to-Click / jitter ≤ 8 px / diagonal exit | Verified in `v180_click_drag` closure suite |
| Preset BentoBox switch (`v1.8.0`) | 0 PTY restarts; split tree preserved; overflow dock active | Verified in `v180_preset_bento` closure suite |
| Headless Agent Dashboard & `zt dag` (`v1.8.0`) | VT suspended (`set_visible(false)`); isolated cards + Sugiyama DAG | Verified in `v180_agent_dashboard` & `gate_trm_v180_agent_dag_cli` |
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

## v1.2 checks: shortcuts and crash recovery

Each of these takes a minute in a normal Zenterm window. Report anything that does not behave as described.

**Shortcuts.** The full list is in [`docs/SHORTCUTS.md`](SHORTCUTS.md). At a zsh or bash prompt with a long command line typed:

| Keys | Expected |
|---|---|
| `⌘←` / `⌘→` | cursor to line start / end |
| `⌥←` / `⌥→` | cursor one word back / forward (no `;3D` printed) |
| `⌘⌫` / `⌥⌫` | delete to line start / delete the previous word |
| `⇧↩` inside `claude` or `codex` | newline in the prompt, not submit |
| `⌘↑` / `⌘↓` after a few commands | viewport jumps between prompts |
| `⌘=` / `⌘-` / `⌘0` | font size of that pane up / down / reset; kept after restart |
| `⌃⇥` / `⌃⇧⇥` | next / previous PAGE |
| `⌘]` / `⌘[`, `⌘⌥←→↑↓` | move focus between panes |

**Settings variables.** Settings → Environment → `+ Variable`, type a name, `Tab`, type a value, `Enter`. Reopen Settings: the row is still there. Open a new terminal in that scope: `zt env NAME` shows it.

**Crash recovery.**
1. Open two panes. In one, `cd` somewhere and `export ZT_PROBE=1`. In the other, start `claude` (or `codex`) and send one message.
2. Kill the app without quitting: `pkill -9 zenterm-desktop`.
3. Start Zenterm again. Both panes must come back still running: the same directory, `echo $ZT_PROBE` prints `1`, and the agent is still in its conversation.
4. Now simulate a lost job holder: `pkill -9 zenterm-desktop; pkill -9 zenterm-jobd`, then start Zenterm. Each pane must come back in its last directory with `ZT_PROBE` set. The agent pane must run `claude --resume <id>` (or `codex resume <id>`) by itself, and a toast must say `Resumed claude session …`.
5. Quit normally (`⌘Q`) and run `pgrep zenterm-jobd`. Nothing should be left running a few seconds later.

## v1.3 checks: TAB / PAGE reorder and bento-box panes

Each takes a minute in a normal Zenterm window. Report anything that does not behave as described.

**Reorder.**
1. Open three folders (three TABs). Drag the first TAB to the right past the others and release: it lands last. Drag it back: it lands first. With two TABs, dragging one onto the other swaps them.
2. In one TAB create three PAGEs (`⌘T` ×2). Drag a PAGE left or right: it moves. `Main` cannot be dragged, and nothing drops in front of it.
3. Start a drag and press `Esc`: the tab returns to its place. Start a drag, move the pointer down over the panes and release: the move still happens.
4. `⇧⌘←` / `⇧⌘→` move the active PAGE. Quit and restart: the TAB and PAGE order is kept.

**Bento-box panes.**
1. Press `⌘D` three times: four equal columns. `⌘W` one of them: the rest share the space equally again.
2. Drag the bar between two panes: it follows the pointer. Near an equal division (1/3, 1/2, …) it snaps; hold `⌥` to place it freely. No pane gets smaller than about 120 × 64 px.
3. Make one pane wide, then `⌘D` and `⌘W`: the hand-made proportions are kept.
4. Double-click a bar: its row or column is evened out. `⇧⌘E` (or View ▸ Balance Panes) evens out every row and column.
5. Resize the window or toggle the side rail (`⌘\`): every pane scales in proportion.
6. On a PAGE with one pane, open different views from the side rail (Files with `⌘E`, then the others): each opens as a new column, up to five, after which new panes stack under the rightmost columns. A view that is already open is focused instead of opened twice.
7. `⌘W` on the only pane of `Main` closes that TAB (with the usual confirmation if it is the last one).

## v1.3.1 checks: paste bash into the env layers, theme switch, crash-safe preferences

Each takes a minute in a normal Zenterm window. Report anything that does not behave as described.

**Paste bash (Settings ▸ Environment).**
1. Open Settings (`⌘,`). Copy a few lines from your `.zshrc` or a project's `.env` (`export EDITOR=nvim`, `export PATH="$HOME/.cargo/bin:$PATH"`, …), click the **Paste bash** box and press `⌘V`. Every line is listed with its layer and `new` / `changed` / `same`; secret-looking names (`…_KEY`, `…_TOKEN`) show `••••`.
2. Add a line `export NOW=$(date)` and a line `alias ll='ls -l'`: the first is an error ("paste the value, not the command"), the second a warning; neither is imported. Nothing you paste is ever run.
3. Add `# @page` above a line: that line goes to the PAGE layer, the ones above it to the selected layer. Press **Import** (or `⌘↩`): the rows appear in their layers, rows already there are kept, and only the lines with errors stay in the box.
4. Open a new terminal (`⌘D`) and `echo $EDITOR`: the imported values are there. Running shells are not changed.
5. **Copy as bash** under the rows copies the layer as `export` lines; pasting them into another layer gives the same rows.

**Theme and crash-safe preferences.**
1. The sun / moon button on the side rail (above the gear) switches between the light and the dark theme at once; View ▸ Theme ▸ System / Light / Dark and Settings ▸ Appearance do the same. `settings.toml` gets `theme = "dark"` (System removes it); your comments stay.

## v1.4.0 checks: agentic layout CRUD, atomic grid, optimal reflow

1. Run `zt grid 2x6 --new-tab --tab-title "W03" --json`: a new tab `W03` opens with 12 equal-sized panes (`<= 1 px` width/height difference) and prints all 12 `block_ids` + `tab_id`.
2. In a 1×6 row tab, run `zt run --root-down -- echo bottom --json`: the new pane spans the full window width below all 6 columns instead of squeezing inside column 1.
3. Run `zt blocks --json` and `zt layout tree --json`: each block includes pixel `rect` (`x, y, w, h`), live terminal `grid_size` (`cols, rows`), `focused`, `title`, and `alive`.
4. Run `zt layout optimize --json` after manually squishing or adding panes: panes reflow into an optimal symmetric grid (`2×6` on ultrawide, `3×4` on 16:9) without restarting any running shell/job.
5. Run `zt close <block-id>`: the pane disappears and its durable job is reaped cleanly.

## v1.4.1 checks: macOS Nerd Font fallback, clean bare `codex`, opt-in `zt send`

1. **OMP `symbolPreset: nerd` (GitHub Issue #1)**: With a Nerd Font (e.g. `Symbols Nerd Font Mono` or `JetBrainsMono Nerd Font`) installed on macOS, launch `omp` with `symbolPreset: nerd` and submit a prompt. During `Working…` (braille spinner) and in the per-turn stats line after completion, all BMP PUA icons (`\u{F06D}`, `\u{F115}`, `\u{E70F}`, `\u{F090}`) stay crisp icons and never turn into `[?]` boxes.
2. **Bare `codex` startup**: Run `codex` directly inside a Zenterm pane. Zero spurious `"Blocked terminal request: unsafe control sequence"` warning toasts pop up while Threat Model T-04 stripping of OSC 10/11 remains intact.
3. **Opt-in `zt send` double confirmation**:
   - Out of the box, `zt send <block-id> "echo ok" --enter` fails closed with a policy refusal directing you to **Settings ▸ Security**.
   - Open Settings (`⌘,`) ▸ **Security** and click **Allow external PTY input (`zt send`)**: an inline warning confirmation appears; clicking **Cancel** or pressing `Esc` leaves it OFF (`term.allow_pty_inject = false`).
   - Click the toggle again and click **Confirm enable**: `term.allow_pty_inject = true` is saved to `settings.toml`, and `zt send <block-id> "echo ok" --enter` injects the text + Enter into the target pane.
   - Click the toggle while ON: it disables immediately in one click and `zt send` is refused again.
2. Choose Dark, collapse the rail (`⌘\`), move and resize the window. Wait one second, then force-quit Zenterm (Activity Monitor ▸ Force Quit, or `kill -9`). Start it again: dark theme, collapsed rail, same window size and place.
3. Move the window to a second display, quit, disconnect that display and start again: the window opens centred on the main display.

## v1.4.2 checks: direct external paste into `codex`, CRLF fidelity, image paste & Finder drop

1. **Direct multi-line & trailing-newline paste into `codex` / `claude` / `omp`**: Copy a multi-line prompt or a line with a trailing newline from a browser, chat app, or editor and press `⌘V` in a `codex` window. It pastes directly into the composer with zero confirmation sheet.
2. **Prose mentioning shell commands inside `codex` vs shell prompt**: Copy a prompt mentioning `sudo rm -rf` or `curl ... | sh` and paste into `codex`: it pastes directly into the prompt box. Paste the same command into a plain `zsh` prompt: the paste-confirmation sheet still protects the shell (and both `↩` and `⌘↩` confirm, `Esc` cancels).
3. **CRLF (`\r\n`) fidelity**: Copy multi-line text with Windows/browser CRLF endings and paste into `codex`, `zsh`, or `vim`: single line breaks are preserved with zero double blank lines.
4. **Screenshot / clipboard image `⌘V`**: Take a screenshot to the clipboard (`⌃⇧⌘4`) and press `⌘V` inside `codex`: `codex` attaches the image directly. Pressing `⌘V` with an image clipboard at a plain `zsh` prompt emits nothing.
5. **Finder drag-and-drop**: Drag a file or screenshot (including names with spaces or Chinese characters) from Finder onto a `codex` or terminal pane: the pane receives focus and inserts the cleanly quoted path.
6. **Threat Model T-05 intact**: Pasting text containing spoofed `\x1b[201~` bracketed-paste escapes, raw control bytes, or > 1 MiB payloads still strips unsafe sequences and requires explicit confirmation even inside `codex`.

## v1.5.0 checks: Core Termius desktop replacement (Vault, Jump Hosts, 2FA, Tunnels, Dual-Pane SFTP, BYO `.ztvault`)

1. **Hosts Vault & Group Inheritance**: Open **Hosts** from the right widget rail (or press `⇧⌘K` for Quick Connect / Command Palette). Create a Group (`Prod`) with default user `deploy` and port `2222`, then add a child Host inheriting those defaults. Click **Connect**: Zenterm opens a native multiplexed `russh` terminal pane using the inherited `deploy@<host>:2222`.
2. **Live `~/.ssh/config` Discovery & Export**: Open **Hosts** → `~/.ssh/config` discovered hosts (supporting recursive `Include` globs) appear automatically with 1-click **Import** and **Export**.
3. **Multi-Hop Jump Host & Strict `known_hosts` MITM Guard**: Configure a host with a `Jump Host` bastion. Connect: every hop independently checks `~/.ssh/known_hosts`. If a host key changes, Zenterm shows the red-alert MITM modal with expected vs presented SHA-256 fingerprints and ONLY **Disconnect (Safe)** (zero 1-click accept bypass). Remove old keys cleanly in **Hosts → Known Hosts**.
4. **2FA (`keyboard-interactive`) & Port Forwarding (`-L`/`-R`/`-D`)**: Connect to an SSH server with RFC 4256 2FA OTP prompts (masked non-echo fields). Open **Tunnels** in the rail, start a Local (`-L`), Remote (`-R`), or Dynamic SOCKS5 (`-D`) tunnel, and observe live connection & TX/RX byte counters.
5. **Dual-Pane SFTP, Transfer Queue & `chmod`**: Press `⌘E` in an SSH pane — Hot-CWD `● Following <term>` single-pane remains default. Click **`⇄ Dual`** to switch into `Local ↔ Remote` (or `Remote ↔ Remote`) Dual-Pane SFTP, copy a folder/file to stream `64 KiB` chunks in the bottom Transfer Queue (Pause/Resume/Cancel/Retry + Conflict Policy), and change permissions with the `chmod` modal (`rwx` grid + octal).
6. **BYO Encrypted `.ztvault` Sync**: In **Hosts → Sync**, export an Argon2id + AES-256-GCM `.ztvault` bundle (optionally including Keychain secrets) into your iCloud / Dropbox / Git sync folder, and merge it on a second machine via CRDT `(updated_ms, rev, deleted_ms)` tombstones with zero plaintext secrets on disk.

## v1.6.0 checks: Full desktop Termius parity (Serial / Telnet / Mosh, Snippets & Multi-Host, Broadcast, Group→Bento Grid, Templates, Remote Stats)

1. **Serial, Telnet (Red Cleartext Banner) & Mosh**: Open a `serial:///dev/tty.*` host with custom baud/8N1/flow control, a `mosh://user@host` roaming shell, or a `telnet://host:23` session — Telnet displays a permanent non-dismissible red **`CLEARTEXT · TELNET`** security banner.
2. **Snippets Library & Multi-Host Parallel Runner**: Open **Snippets** in the rail, author a parameterized snippet with `{{env}}` variables, click **Insert** / **Run** into the focused terminal, or click **Multi-Host** to run it concurrently across selected SSH hosts with per-host exit codes and stdout/stderr report.
3. **Broadcast Input**: With 2+ terminal panes open in a tab, enable **Broadcast Input** (`Shell ▸ Toggle Broadcast Input`, `⇧⌘K`, or `zt broadcast on`): every participating pane shows the unmistakable high-contrast broadcast border & top `BROADCAST INPUT ACTIVE · N panes` banner while mirroring keystrokes across sibling panes; clicking **Stop Broadcast** disables it in 1 click.
4. **Group → Bento Grid & Workspace Templates**: Click **Open Group in Bento Grid** on a host group to open all its hosts atomically in one balanced tab. Save the tab via `⇧⌘K` → **Save Active Tab as Workspace Template** (or `zt template save <name>`), close the tab, and relaunch it cleanly from **Templates** or `zt template run <name>`.
5. **Remote SSH Live Server Stats & Processes**: Open **System** (`sysinfo`) and **Processes** from the rail while focused on an SSH terminal pane: both widgets automatically switch to agentless read-only SSH telemetry (`CPU`/`RAM`/remote process table with host badge) and switch back to local stats when focusing a local pane.

## v1.6.1 checks: Termius-parity grill hardening (Non-blocking SSH, Keygen, Dual-Pane SFTP, CLI)

1. **Non-blocking TOFU / 2FA & Retry**: Connect to an unknown or passphrase-protected SSH host (`⇧⌘K` or **Hosts** → **Connect** / **Split**). The pane opens immediately with `Connecting…` while prompting for TOFU fingerprint acceptance or password/passphrase (zero freeze); intentionally wrong credentials display an in-pane error card with 1-click **Retry**.
2. **Fail-closed MITM & Save in OS Keychain**: Rotate a loopback SSH server's host key and reconnect: the red-alert MITM mismatch modal offers only **Disconnect (Safe)**. On a trusted Password prompt, check **`[x] Save in OS Keychain`**: subsequent logins reuse the saved Vault identity automatically without plain-text storage in SQLite.
3. **Full HostsView CRUD & Pure-Rust Ed25519 Keygen**: Create groups, hosts (including detected serial ports), `-L`/`-R`/`-D` tunnels with live TX/RX poll, `{{var}}` snippets + non-blocking **Multi-Host** execution, Ed25519 keys with optional passphrase, and export/import `.ztvault` bundles.
4. **Dual-Pane SFTP Auto-Connect & Endpoint Switching**: Open **Dual-Pane SFTP** on an unconnected Vault host: SFTP auto-connects lazily, supports `Local ↔ Remote` and `Remote ↔ Remote` endpoint switching plus drag-and-drop copy, auto-refreshes destination panes upon `TransferEngine` completion, and restores Dual-Pane state across restarts.
5. **`zt` CLI Parity**: Run `zt ssh <host>` (uses native `zenterm-conn` by default; `zt ssh --help` documents `--system-ssh`), `zt tunnel start <id-or-label>`, `zt tunnel stop <id-or-label>`, and `zt broadcast on` across multi-pane tabs.

## v1.7.0 checks: extreme-scale stability (512×512 tabs/pages + 206+ single-page blocks out of the box)

1. **Zero-Flag Default Startup**: Launch `Zenterm.app` normally with no flags or custom `settings.toml`. Startup automatically raises `RLIMIT_NOFILE` (up to `65536`, gracefully clamped to macOS `rlim_max`), enables lazy per-workspace tab hydration, enables `512 × 512 × 256` scale limits, and bounds live mounted panes to `48` (LRU hibernation) with `512 KiB` per-pane rings.
2. **206+ Panes on One Page (Virtualized Canvas Viewport)**: Open a page with `> 36` panes (e.g., `206` panes). The canvas automatically switches to the flat virtualized grid viewport (`Showing X–Y of N panes · ▲ ▼ · ⌘M Zoom`), rendering only visible panes with smooth scrolling, zero stack overflow, and instant `⌘M` single-pane zoom. Pages with `<= 36` panes remain 100% standard bento layout with draggable dividers.
3. **Hundreds of Workspaces & Pages + Durable Hibernation**: Create or open hundreds of L1 workspaces and L2 pages, switch rapidly via `⌃⇥` / `⌘⌥]` / tabbar wheel scroll, and return to earlier pages: hidden panes pause timers/polls and hibernate smoothly beyond 48 mounted panes while durable local shells stay alive in `zenterm-jobd` and reattach seamlessly on return (or on `zt send` / `zt focus`).
4. **Live Extreme-Scale Probe**: Run `ZENTERM_HOME=$(mktemp -d) target/release/zenterm-desktop --probe extreme-scale` (seeds `256` workspaces × `256` pages = `65,536` pages + a `206`-block active page) and verify `ZT_EXTREME_VIRTUALIZED=1`, `ZT_EXTREME_MOUNTED_PANES <= 48`, and `ZT_EXTREME_NOFILE_SOFT >= 4096`.

## v1.7.1 checks (Cross-Platform Tab/Page Rename UX & Linux/Windows Window Resize)

1. **Tab (L1) & Page (L2) Inline Rename with IME & Full Editing (macOS, Linux, Windows)**:
   - Double-click (or right-click → **Rename…**) any Layer-1 TAB or Layer-2 PAGE. Verify the tab expands cleanly to fit the editor, pressing `→` or `←` collapses the initial selection without wiping the existing name, and `Shift+Arrows`, word motions (`⌥←/→` on macOS, `Ctrl+←/→` on Linux/Windows), `⌘/Ctrl+A/C/X/V/Z`, mouse click/drag/double-click selection, and horizontal scroll on long names all behave natively.
   - Switch to a CJK IME (macOS Pinyin / Linux IBus or Fcitx5 / Windows Microsoft Pinyin) and compose Chinese characters (up to 32 chars on L1, 48 chars on L2): verify marked preedit underline renders cleanly, candidate window anchors below the rename field, and committing + `Enter` persists the CJK name.
   - Verify pressing `⌘⇧←/→` (macOS) or `⌘W`/`Ctrl+Shift+W` while renaming never reorders or closes tabs.
   - Enter a duplicate or empty name and press `Enter`: verify the editor stays open with a readable error popover below the field.
   - Press `Enter` or `Esc` to finish renaming: verify keyboard focus returns immediately to the active terminal pane so typing resumes without clicking the canvas. Clicking anywhere outside the rename box (drag bar, sibling tab, terminal) commits a valid edit.
2. **Linux CSD 8-Direction Window Resize (GNOME Wayland, Sway Floating, Composited X11)**:
   - Launch `zenterm-desktop` on a Linux Wayland (e.g. Ubuntu 24.04 GNOME/Mutter) or composited X11 session.
   - Hover all 4 edges (`N/S/W/E`) and 4 corners (`NW/NE/SW/SE`): verify the matching OS resize cursor appears (`↕`, `↔`, `↖↘`, `↗↙`) and dragging smoothly resizes the window down to `640×400` and back up while keeping the leading `≡` menu button and trailing `−`/`□`/`×` window controls unobstructed.
   - Maximize or fullscreen the window and verify resize handles disable cleanly; unmaximize and verify all 8 directions resume.
3. **Windows 11 Top-Edge Resize (`WM_NCHITTEST`)**:
   - Launch `zenterm-desktop.exe` floating on Windows 11. Hover the top `0..6 px` edge (above both the titlebar drag region and the `−`/`□`/`×` controls) and top-left/top-right corners: verify `↕` / `↖↘` / `↗↙` resize cursors appear and dragging resizes the top edge cleanly while `y >= 6 px` preserves titlebar drag, double-click maximize, and Windows 11 Snap Layouts.
