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
