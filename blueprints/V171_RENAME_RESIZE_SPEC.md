# Zenterm v1.7.1 — Cross-Platform Tab/Page Rename UX & Linux/Windows Window Resize Specification (`C-ZT-V171-RENAME-RESIZE-SPEC`)

> **Canon ID**: `C-ZT-V171-RENAME-RESIZE-SPEC`
> **Target Release**: `v1.7.1` (macOS Apple Silicon + Linux Wayland/X11 + Windows 11)
> **Blueprint Protocol**: `b3ehive v3.3` (Anti-Cartesian 3-Layer Stack, Minor-Append Revision, Empirical LOC Budgets, Blocking Per-Item Oracles, Master-Only Acceptance)
> **Governs**: `chrome#CHR-019`, `chrome#CHR-020`, `top#MST-019`
> **Status**: Normative Specification

---

## 1. Forensic Root-Cause Diagnosis (macOS / Linux / Windows)

### 1.1 Issue #1 — Tab (L1) & Page (L2) Inline Rename UX (Affects macOS, Linux, and Windows)

Auditing `targets/chrome/crates/zenterm-two-layer-tabbar/src/{labels.rs,view/mod.rs,view/l1.rs,view/l2.rs}` and `targets/chrome/crates/zenterm-window-shell/src/view/mod.rs` revealed ten compounding UX defects shared identically across all three platforms:

1. **Zero IME / CJK Support**: `TwoLayerTabBar` does not implement GPUI `EntityInputHandler` and never calls `window.handle_input(...)`. On macOS (AppKit `NSTextInputClient`), Linux (Wayland `text-input-v3` / X11 XIM), and Windows (IMM32 `WM_IME_COMPOSITION`), Chinese/Japanese/Korean IME composition, preedit underlines, and candidate window anchoring do not work.
2. **Append-Only `RenameBuffer` With Destructive `pristine` Trap**: `RenameBuffer` stores only `(text, pristine)` with no cursor offset or selection range. Pressing `Right` or `Left` does nothing; pressing `Backspace` or typing any character while `pristine == true` wipes the entire existing name. Users cannot navigate inside an existing name to tweak a prefix/suffix or fix a typo.
3. **Missing Standard Text Editing & Clipboard Shortcuts**: `Left`/`Right`/`Home`/`End`, `Shift+Arrows` selection, word navigation (`Opt+Left/Right` on macOS, `Ctrl+Left/Right` on Linux/Windows), line navigation (`Cmd+Left/Right`), forward `Delete`, word/line delete (`Opt+Backspace`, `Cmd+Backspace`, `Ctrl+Backspace`, `Ctrl+U`/`Ctrl+K`), `Cmd/Ctrl+A` (Select All), `Cmd/Ctrl+C` (Copy), `Cmd/Ctrl+X` (Cut), `Cmd/Ctrl+V` (Paste), and `Cmd/Ctrl+Z` (Undo/Reset) are all unhandled.
4. **Premature 64-Byte CJK Truncation**: `RENAME_BUFFER_MAX_BYTES = 64` truncates UTF-8 CJK strings at 21 characters even though `ALIAS_MAX_CHARS = 32` and `TAB_TITLE_MAX_CHARS = 48` allow up to 32/48 characters.
5. **Cramped Tab Width & Clipped Overflow**: `natural_width` measures the *old* label rather than the active rename buffer and enforces no minimum editing width. Narrow tabs (`72–96 px`) squeeze the inline box to ~25 px with `.overflow_hidden()` and no horizontal cursor-follow scrolling.
6. **Silent Validation Errors**: When `validate_alias` / `validate_tab_title` rejects an edit (`Empty`, `TooLong`, `Duplicate`), only a 1.5 px red border appears; the error reason (`RenameError::Display`) is never shown.
7. **Dead Keyboard Focus After `Enter` / `Escape`**: `TwoLayerTabBar::finish_rename_inner` clears `self.rename` without returning focus to the active terminal pane. `WindowShell::sync_focus` returns early because `self.focused_view == target`, leaving focus stranded on `TwoLayerTabBar` until the user clicks the terminal again.
8. **Chrome Capture Shortcuts Hijack Editing Keys**: `WindowShell::on_key_down` runs in `capture_key_down` without checking `tabbar.is_renaming()`, so `Cmd+Shift+Left/Right` (select to line start/end on macOS) reorders tabs instead of selecting text, and `Cmd+W` / `Cmd+T` / `Cmd+1..9` / `Ctrl+Tab` execute mid-rename.
9. **Broken Click-Outside Commit & Ghost Rename State**: Non-focusable chrome surfaces (empty L1 drag bar, sibling tabs/pages, `[+]` buttons) do not blur `TwoLayerTabBar::focus`, so clicking away fails to commit; switching workspaces while renaming a Layer-2 page can leave an invisible ghost `self.rename` intercepting keystrokes.
10. **No Pointer Cursor Placement / Selection Inside Rename Field**: Clicking or dragging inside `rename-field` only calls `stop_propagation()` instead of placing the caret or selecting text, and lacks an `IBeam` text cursor.

### 1.2 Issue #2 — Linux Window Cannot Be Resized (Wayland & X11 CSD)

Auditing `targets/chrome/crates/zenterm-window-shell/src/{window.rs,view/render.rs}` and `gpui-0.2.2/src/platform/linux/{wayland,x11}/window.rs`, and verifying live on Ubuntu 24.04 GNOME Wayland (`192.168.50.165`, `XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=ubuntu:GNOME`):

1. `window.rs` sets `window_decorations: Some(WindowDecorations::Client)` on all `!macos` targets.
2. Under GNOME/Mutter Wayland (which mandates CSD), floating Sway/Hyprland, and composited X11 WMs, `window.window_decorations()` returns `Decorations::Client { tiling }`, stripping native WM resize borders.
3. Zenterm never installs client-side resize border hit-zones and never calls `window.start_window_resize(ResizeEdge)` anywhere in the repository (`0` occurrences). Consequently, dragging any window edge or corner on Linux CSD does nothing and never shows a resize cursor.

### 1.3 Issue #3 — Windows Audit (Issue #1 + Top-Edge Resize Defect)

Auditing `gpui-0.2.2/src/platform/windows/{window.rs,events.rs}` and `targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs`:

1. **Issue #1 on Windows**: Windows shares `TwoLayerTabBar` and `WindowShell` 1:1, so all ten rename UX bugs (including Microsoft Pinyin IME failure and missing `Ctrl+A/C/X/V/Z` & cursor navigation) affect Windows identically. Fixing `CHR-019` with platform-aware primary modifiers (`Ctrl` on Windows/Linux, `Cmd` on macOS) and GPUI `EntityInputHandler` resolves macOS, Linux, and Windows together.
2. **Issue #2 on Windows (Top-Edge Resize Blocked)**: GPUI creates Windows windows with `WS_THICKFRAME | WS_MAXIMIZEBOX` (`is_resizable = true`), so left/right/bottom/bottom-corner resizing works via `DefWindowProcW`. However, in `gpui-0.2.2/src/platform/windows/events.rs:867-920`, `handle_hit_test_msg` checks `hit_test_window_control` (`WindowControlArea::{Drag, Min, Max, Close}`) **before** `DefWindowProcW` and before the `cursor_point.y <= frame_y` (`HTTOP`) band. Because `l1-drag-region` uses `.inset_0()` (`y = 0`) and `l1-window-controls` uses `.top_0()` (`y = 0`), hovering or dragging the top `0..6 px` resize edge on Windows returns `HTCAPTION` / `HTMINBUTTON` / `HTMAXBUTTON` / `HTCLOSE` instead of `HTTOP` / `HTTOPLEFT` / `HTTOPRIGHT`.

---

## 2. Architectural Contracts per Blueprint Item

### 2.1 `chrome#CHR-019` — Cross-Platform Tab/Page Inline Rename Overhaul

1. **Rich `RenameBuffer` (`targets/chrome/crates/zenterm-two-layer-tabbar/src/labels.rs`)**:
   - Raise `RENAME_BUFFER_MAX_BYTES` to `192` (sufficient for 48 four-byte UTF-8 / CJK / emoji characters while staying strictly bounded).
   - Maintain `text: String`, `cursor: usize`, `anchor: usize`, `marked: Option<Range<usize>>`, `initial: String`, and `pristine: bool` (starting with `anchor = 0`, `cursor = text.len()`, `pristine = true` so immediate typing replaces, while `Left`/`Right` collapses the selection to start/end without erasing!).
   - Preserve 100% backward compatibility on existing public methods (`new`, `text`, `is_pristine`, `insert`, `backspace`).
   - Add pure, headless-tested editing methods:
     - `cursor()`, `anchor()`, `selection()` (`Range<usize>`), `marked()`, `has_selection()`, `selected_text()`, `is_composing()`.
     - `move_left(extend)`, `move_right(extend)`, `move_word_left(extend)`, `move_word_right(extend)`, `move_home(extend)`, `move_end(extend)`, `select_all()`, `select_word_at(offset)`, `set_cursor(offset, extend)`.
     - `backspace()`, `delete_forward()`, `delete_word_backward()`, `delete_word_forward()`, `delete_to_start()`, `delete_to_end()`.
     - `insert_sanitized(s)` (strips control & bidi characters, takes first non-empty line, enforces `RENAME_BUFFER_MAX_BYTES`), `replace_range(range, text)`, `replace_and_mark(range, text, selected)`, `unmark()`, `undo_to_initial()`.
     - UTF-16 offset conversion helpers (`offset_to_utf16`, `offset_from_utf16`, `range_to_utf16`, `range_from_utf16`).
2. **Native GPUI `EntityInputHandler` & Keyboard/Mouse Interaction (`targets/chrome/crates/zenterm-two-layer-tabbar/src/view/{mod.rs,l1.rs,l2.rs}`)**:
   - Implement `EntityInputHandler for TwoLayerTabBar` so macOS, Linux (Wayland/X11 IBus/Fcitx5), and Windows (IMM32/TSF) IME composition, dead keys, and printable text input route cleanly through GPUI without double-insertion.
   - In `TwoLayerTabBar::on_key_down`: handle editing/navigation/clipboard/commit/cancel keys (respecting macOS `Cmd`/`Opt` vs Linux/Windows `Ctrl`, and respecting active IME composition) and call `cx.stop_propagation()`; let plain printable keystrokes propagate to GPUI's `EntityInputHandler`.
   - Render `rename_field` using a GPUI `ShapedLine` canvas that:
     - Registers `window.handle_input(&self.focus, ElementInputHandler::new(bounds, entity), cx)`.
     - Computes exact glyph x-offsets (`ShapedLine::x_for_index`) and maintains horizontal scroll (`scroll_x`) keeping the caret comfortably visible even on long names.
     - Paints selection background highlight, IME preedit underline, shaped text, and crisp caret bar (`IBeam` cursor on hover).
     - Supports pointer click (caret placement via `closest_index_for_x`), pointer drag (range selection), double-click (word selection), and triple-click (select all).
     - Attaches `on_mouse_down_out` to commit valid edits (or cancel invalid edits) whenever the user clicks anywhere outside the rename box (including L1 drag bar, sibling tabs/pages, or buttons).
   - Expand the renamed tab/page's `natural_width` dynamically from `r.buffer.text()` with minimum comfortable editing widths (`180 px` L1, `168 px` L2; allowing expansion up to `max_w.max(260 px)`), hide non-essential trailing chrome badges on the actively renamed item, and auto-reveal the renamed slot inside its strip scroll viewport.
   - Render a token-styled `deferred(anchored(...))` validation error pill beneath `rename-field` whenever `r.error` is `Some(err)`, showing the exact reason (`RenameError::Display`).
   - Guard `set_snapshot` so if the target workspace/tab is removed from the snapshot, `self.rename` clears cleanly (no ghost rename).
   - Add `pub fn is_renaming(&self) -> bool` and emit `TabBarEvent::RenameEnded` when an inline rename closes via explicit `Enter` or `Escape` (not on blur caused by clicking another focusable surface).
3. **`WindowShell` Focus & Capture Coordination (`targets/chrome/crates/zenterm-window-shell/src/view/mod.rs`)**:
   - Guard `WindowShell::on_key_down` (capture phase): while `self.tabbar.read(cx).is_renaming()`, pass through all editing/navigation/shortcut keys to `TwoLayerTabBar` (preventing `Cmd+Shift+Left/Right`, `Cmd+W`, `Cmd+1..9`, `Ctrl+Tab`, etc. from hijacking inline rename).
   - Handle `TabBarEvent::RenameEnded` (and explicit `Enter` commits) by calling `refocus_active_block(window, cx)`, immediately restoring keyboard focus to the active terminal pane even when `self.focused_view == self.focus_target()`.

### 2.2 `chrome#CHR-020` — Linux CSD 8-Direction Window Resize & Windows Top-Edge Resize Fix

1. **Pure Resize Geometry Module (`targets/chrome/crates/zenterm-window-shell/src/resize.rs`)**:
   - `#![forbid(unsafe_code)]`.
   - Constants: `RESIZE_EDGE_PX = 6.0`, `RESIZE_TOP_EDGE_PX = 5.0`, `RESIZE_CORNER_PX = 12.0`, `RESIZE_TOP_CORNER_W = 10.0`, `WIN_TOP_RESIZE_INSET_PX = 6.0`.
   - Pure functions:
     - `pub fn active_resize_edges(tiling: Tiling, maximized: bool, fullscreen: bool) -> ResizeMask` (disables all edges when maximized/fullscreen; omits any edge or adjacent corner marked tiled).
     - `pub fn resize_edge_at(pos: (f32, f32), viewport: (f32, f32), tiling: Tiling, maximized: bool, fullscreen: bool) -> Option<ResizeEdge>` (exact 8-direction edge/corner classification).
     - `pub fn cursor_for_resize_edge(edge: ResizeEdge) -> CursorStyle`.
2. **Linux CSD Perimeter Resize Overlay (`targets/chrome/crates/zenterm-window-shell/src/view/render.rs`)**:
   - When `let Decorations::Client { tiling } = window.window_decorations()` and `!window.is_maximized() && !window.is_fullscreen()`:
     - Render up to 8 transparent, `.occlude()` perimeter resize hit-zones (`win-resize-{n,s,w,e,nw,ne,sw,se}`) with matching `CursorStyle::Resize*` and `.on_mouse_down(MouseButton::Left, |_, window, cx| { cx.stop_propagation(); window.start_window_resize(edge); })`.
     - Paint a subtle token-driven `1 px` `hairline_strong` outer window border on floating Linux CSD windows so dark windows have a crisp, discoverable edge against dark desktop backgrounds (untouched on macOS and SSD `Decorations::Server`).
   - Zero per-mousemove `window.refresh()` overhead; zero changes to macOS or Xvfb+openbox SSD golden screenshots.
3. **Windows Top-Edge `WM_NCHITTEST` Inset (`targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs`)**:
   - Add pure helper `pub fn win_top_resize_inset(is_windows: bool, maximized: bool, fullscreen: bool) -> f32` returning `6.0` on unmaximized, non-fullscreen Windows windows and `0.0` otherwise.
   - Offset `l1-drag-region` (`WindowControlArea::Drag`) and `l1-window-controls` (`WindowControlArea::{Min, Max, Close}`) hit areas downward by `top_inset` when `top_inset > 0.0`, allowing GPUI Windows `handle_hit_test_msg` to fall through to `DefWindowProcW` (`HTTOPLEFT` / `HTTOPRIGHT`) and `cursor_point.y <= frame_y` (`HTTOP`) along the entire top edge while keeping Windows 11 Snap Layouts and titlebar dragging intact.

### 2.3 `top#MST-019` — Assemble, Verify Cross-Platform & Release Zenterm `v1.7.1`

1. Bump workspace version in `Cargo.toml` to `1.7.1`.
2. Update `README.md` status header and `docs/COMMUNITY_TESTING.md` with `v1.7.1` checks (macOS/Linux/Windows inline rename with IME/selection/clipboard/focus-return + Linux CSD 8-edge resize + Windows top-edge resize).
3. Run full blocking gate `verify/gates/gate_mst_v171_assembly.sh`:
   - `gate_chr_v171_rename.sh` + `gate_chr_v171_resize.sh` + full Chrome closure suite + workspace `fmt`, `clippy -D warnings`, `cargo test --workspace`, `unsafe_audit`, `boundary_check`, `secret_scan`, `zt_validate_stack`.
   - Isolated macOS `arm64` release build (`target/release-bundle-1.7.1`: `Zenterm.app`, `Zenterm-1.7.1-arm64.dmg`, `zenterm-sh-aarch64-apple-darwin`, `SHA256SUMS`, `codesign --verify --deep --strict`, `hdiutil verify`) + live macOS probes.
   - Linux `x86_64` verification build & headless Wayland/X11 test + Windows `x86_64-pc-windows-msvc` `cargo-xwin check` verification (via clean ephemeral build on Linux build host, cleaned up afterwards so local Mac remains the sole dev workspace).
4. Commit, tag `v1.7.1`, push `main` + `v1.7.1`, publish GitHub Release `v1.7.1` with macOS + Linux assets (and verify `release-linux` workflow / upload), and upgrade local + `50.165` installed Zenterm to `1.7.1`.

---

## 3. Security & Non-Regression Invariants

1. **`#![forbid(unsafe_code)]`**: Zero new `unsafe` code anywhere in `zenterm-two-layer-tabbar` or `zenterm-window-shell`.
2. **Token-Only Styling**: Zero hard-coded `rgb(0x...)` / `rgba(0x...)` / `hsla(...)` literals in chrome crates.
3. **Bidi & Control-Character Sanitization**: Pasted or IME-committed text in `RenameBuffer` strips C0/C1 control characters and Unicode bidi override characters (`U+061C`, `U+200E`, `U+200F`, `U+202A..=U+202E`, `U+2066..=U+2069`).
4. **Zero Shortcut Regression**: All `CHR-002` / `CHR-006` / `CHR-017` / `CHR-018` tests and `docs/SHORTCUTS.md` alignment remain green.
