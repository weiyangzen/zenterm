# Canon: Zenterm Visual Craft & Design Tokens ("做漂亮点")

> **Item**: `LRN-004` · **Status**: frozen (`DEC-04` locked) · **Implements as**: `platform/crates/zenterm-view-api::DesignTokens`
> (verbatim: every number in this file is a `const` or field default; a change requires a new canon revision, not a code tweak).
> **Consumers**: `CHR-002` `zenterm-two-layer-tabbar`, `CHR-003` `zenterm-window-shell`, `FIL-*` files and preview views, `TRM-*` terminal view; golden-screenshot gates `gate_chr_closure.sh`, `gate_fil_closure.sh`, `gate_mst_desktop_e2e.sh`.
> **Colour math**: OKLCH values are normative. sRGB hex is derived (Björn Ottosson OKLab, D65, gamma-encoded, rounded) and
> was verified to be in gamut for every entry. Contrast ratios are WCAG 2.x relative-luminance ratios computed on the hex values.

## 1. Principles

1. **Terminal first** (`主体还是term`). Chrome is quiet. The terminal canvas carries the most luminance contrast against text, and no chrome element is more saturated than terminal output.
2. **Perceptual uniformity.** All six workspace accents share one OKLCH lightness per theme, so no tab shouts.
3. **Depth by luminance steps, not borders.** Surfaces climb in small OKLCH L increments from window to canvas. Borders are 1 px hairlines at 6–10% opacity.
4. **Numbers never jitter.** `tabular-nums` applies to every changing number.
5. **Motion is functional.** Motion is `120 ms` ease-out and is disabled under macOS "Reduce Motion".

## 2. Chrome Geometry (Two-Layer Top Bar, total `64 px`)

| Token | Value | Notes |
|---|---|---|
| `chrome.l1.height` | **`34 px`** | Layer-1 workspace rail. Its vertical centre (17 px) aligns with the macOS traffic-light centre. |
| `chrome.l1.material` | `NSVisualEffectView` material `.titlebar` (appearance-adaptive: renders dark under Dark, light under Light), blending `behindWindow`, state `followsWindowActiveState` | Frosted vibrancy. Non-macOS fallback is a solid `surface.l1` |
| `chrome.l1.inset_leading` | `78 px` (traffic lights visible) / `12 px` (fullscreen, lights hidden) | 3 lights at 12 px Ø, 8 px gap, first centre at x = 20 px, then 12 px clearance |
| `chrome.l1.inset_trailing` | `8 px` | Right edge; drag region fills the free space between `[+]` and the trailing inset |
| `chrome.l1.traffic_light_center_y` | `17 px` | Shell repositions `standardWindowButton`s to this y |
| `chrome.l1.tab.height` | `26 px` | Vertically centred, so 4 px above and 4 px below |
| `chrome.l1.tab.min_w / max_w` | `96 px` / `220 px` | Label truncated with a tail ellipsis by pixel width |
| `chrome.l1.tab.pad_x` | `10 px` | |
| `chrome.l2.height` | **`30 px`** | Connected Layer-2 strip directly under the active L1 card |
| `chrome.l2.tab.height` | `24 px` | 3 px above, 3 px below |
| `chrome.l2.tab.min_w / max_w` | `88 px` / `240 px` | |
| `chrome.l2.inset_leading` | `12 px` + `16 px` connector slot | The `└` connector glyph sits in the slot, x-aligned to the active L1 card's leading edge (clamped ≥ 12 px) |
| `chrome.l2.connector.glyph` | `└` (U+2514) at `text.muted`, 12 px | Echoes zenpi `└ Worktrees:`. Drawn as a 1 px stroke path, not a font glyph, for pixel exactness |
| `chrome.tab.radius_top` | **`6 px`** | Active-tab silhouette: top corners 6 px, bottom corners 0 |
| `chrome.tab.flare` | `6 px` inverse-radius foot on both sides | Chrome-like flare joining the active tab into the surface below |
| `chrome.tab.gap` | `2 px` | Between inactive tabs. A 1 px hairline separator sits centred in the gap |
| `chrome.tab.close.size` | `16 px` hit, `8 px` glyph | Shown on hover or active only, so the label never shifts. Space is reserved |
| `chrome.tab.dot.size` | `8 px` Ø | Workspace accent dot (L1). L2 running/error dot is `6 px` Ø |
| `chrome.add.size` | `24 px` square hit, `12 px` glyph | `[+]` (L1, L2) and `[▾ +wt]` (L2, 44 px wide) |
| `chrome.overflow.fade` | `24 px` linear fade at the overflowing edge | Horizontal scroll, active tab auto-revealed |

**Active-tab silhouette rule.** The active L1 card fills with `surface.l2` and continues seamlessly into the L2 strip, with no hairline under the active card. The active L2 tab fills with `surface.canvas` and continues into the pane canvas. Both use a `6 px` top radius plus a `6 px` flare. Inactive tabs have no fill, `surface.hover` on hover, and a 1 px top hairline accent (`hairline.strong`) on the active tab only.

## 3. Hairlines, Focus, and Emphasis

| Token | Dark | Light | Notes |
|---|---|---|---|
| `hairline.width` | `1 px` (device px on 1x, `0.5 pt` = 1 device px on Retina) | same | Snapped to the device pixel grid |
| `hairline.subtle` (separators in L1) | `#FFFFFF` @ **6%** → over `surface.l1` ≈ `#202225` | `#000000` @ **6%** → over `surface.l1` ≈ `#D8DADD` | L1/L2 tab separators |
| `hairline.default` (L2 bottom, pane splits) | `#FFFFFF` @ **8%** → over `surface.l2` ≈ `#2A2B2F` | `#000000` @ **8%** → over `surface.l2` ≈ `#DDDFE0` | |
| `hairline.strong` (active tab top accent, pane header bottom) | `#FFFFFF` @ **10%** → over `surface.canvas` ≈ `#343437` | `#000000` @ **10%** → over `surface.canvas` ≈ `#E2E3E4` | Upper bound of the 6–10% band |
| `focus.ring.width` | **`1.5 px`** | **`1.5 px`** | Active hot terminal pane border, inside the pane, radius 6 px |
| `focus.ring.color` | `accent` `#6AA7F4` | `accent` `#2971C6` | Keyboard focus on chrome controls uses the same ring with 2 px offset |
| `pane.header.inactive_opacity` | **`60%`** | **`60%`** | Inactive pane headers (text and icons) at 60% opacity. The active header is at 100% with a brighter path |
| `pane.header.height` | `24 px` | `24 px` | |
| `pane.radius` | `6 px` | `6 px` | Split panes are inset 4 px from each other on the 4 px grid |

## 4. Workspace Accent Palette (OKLCH, equal lightness)

Hues are spaced for maximal mutual distinctness at low chroma. Chroma sits in **0.09–0.12**: Sage and Teal at 0.09 because green and cyan look louder per unit C, Coral at 0.12. **Dark theme L = 0.72** (dots on dark chrome), **Light theme L = 0.58** (dots on light chrome), so every accent clears the WCAG 1.4.11 3:1 non-text contrast on its rail.

| Accent | Hue h | Chroma C | **Dark** OKLCH | Dark hex | Dark CR on `surface.l1` | **Light** OKLCH | Light hex | Light CR on `surface.l1` |
|---|---|---|---|---|---|---|---|---|
| **Sage** | 145 | 0.090 | `oklch(0.72 0.090 145)` | `#81B482` | 7.72 | `oklch(0.58 0.090 145)` | `#578859` | 3.37 |
| **Cobalt** | 255 | 0.110 | `oklch(0.72 0.110 255)` | `#74A7E8` | 7.41 | `oklch(0.58 0.110 255)` | `#4B7CBA` | 3.50 |
| **Amber** | 75 | 0.110 | `oklch(0.72 0.110 75)` | `#CD9A50` | 7.32 | `oklch(0.58 0.110 75)` | `#A07020` | 3.54 |
| **Orchid** | 320 | 0.110 | `oklch(0.72 0.110 320)` | `#C38ECF` | 7.11 | `oklch(0.58 0.110 320)` | `#9764A3` | 3.67 |
| **Teal** | 195 | 0.090 | `oklch(0.72 0.090 195)` | `#57B6B6` | 7.71 | `oklch(0.58 0.090 195)` | `#238B8B` | 3.33 |
| **Coral** | 30 | 0.120 | `oklch(0.72 0.120 30)` | `#E68677` | 7.06 | `oklch(0.58 0.120 30)` | `#B65C4E` | 3.69 |

Assignment: the default accent is `WorkspaceId[0] mod 6` in the order above. A user override persists in `zenterm-store`. Accents are used **only** for the 8 px L1 dot, the 2 px underline of the active L1 card, and the matching L2 `└` connector tint (at 50% opacity). They are never used for text or large fills.

## 5. Surface Luminance Steps

All neutrals sit at hue 265 (cool neutral) with chroma ≤ 0.007. In Dark the steps climb **+0.020–0.025 L** from window to canvas. In Light the rail is the darkest chrome and steps brighten toward the canvas.

| Token | Role | **Dark** OKLCH | Dark hex | **Light** OKLCH | Light hex |
|---|---|---|---|---|---|
| `surface.window` | Window background behind everything, gutters between panes | `oklch(0.165 0.006 265)` | `#0D0E11` | `oklch(0.945 0.004 265)` | `#EBEDEF` |
| `surface.l1` | Layer-1 rail (vibrancy tint / non-mac solid) | `oklch(0.190 0.007 265)` | `#121417` | `oklch(0.930 0.005 265)` | `#E6E8EB` |
| `surface.l2` | Layer-2 strip, active L1 card fill | `oklch(0.215 0.007 265)` | `#18191D` | `oklch(0.960 0.004 265)` | `#F0F2F4` |
| `surface.canvas` | Terminal / files canvas, active L2 tab fill | `oklch(0.235 0.006 265)` | `#1D1E21` | `oklch(0.990 0.002 265)` | `#FBFCFD` |
| `surface.pane_header` | Pane header bar | `oklch(0.255 0.006 265)` | `#212326` | `oklch(0.972 0.003 265)` | `#F5F6F8` |
| `surface.hover` | Inactive tab / row hover | `oklch(0.285 0.007 265)` | `#282A2E` | `oklch(0.905 0.006 265)` | `#DEE0E4` |
| `surface.l1.vibrancy_tint_alpha` | Tint over the material | `72%` of `surface.l1` | — | `64%` of `surface.l1` | — |

## 6. Text

| Token | Use | **Dark** OKLCH | Dark hex | CR on canvas | **Light** OKLCH | Light hex | CR on canvas |
|---|---|---|---|---|---|---|---|
| `text.primary` | Active labels, terminal default fg, file names | `oklch(0.930 0.006 265)` | `#E6E8EC` | 13.59 | `oklch(0.250 0.010 265)` | `#1F2227` | 15.53 |
| `text.secondary` | Inactive tab labels, paths, sizes | `oklch(0.780 0.010 265)` | `#B4B7BE` | 8.30 | `oklch(0.430 0.012 265)` | `#4D5057` | 7.86 |
| `text.muted` | Connector, close glyph, timestamps, placeholders | `oklch(0.620 0.012 265)` | `#83868E` | 4.58 | `oklch(0.540 0.012 265)` | `#6B6F76` | 4.91 |

Minimums: `text.muted` stays ≥ 4.5:1 on canvas and on `surface.l2` (Dark 4.82, Light 4.50). `text.primary` on `surface.l1` is Dark 15.04 / Light 13.00.

## 7. Semantic Colours

| Token | Meaning | **Dark** OKLCH | Dark hex | **Light** OKLCH | Light hex |
|---|---|---|---|---|---|
| `accent` | Focus ring, selection, links, primary button | `oklch(0.72 0.130 255)` | `#6AA7F4` | `oklch(0.55 0.150 255)` | `#2971C6` |
| `semantic.success` / **emerald** | `● Following` pill, exit-0 tick, clean git | `oklch(0.76 0.130 160)` | `#5ACA94` | `oklch(0.56 0.115 160)` | `#21895D` |
| `semantic.warn` / **amber** | `🔒 Pinned` pill, `!N` badge, dirty worktree, modified git | `oklch(0.80 0.130 80)` | `#E9B452` | `oklch(0.62 0.130 70)` | `#B77610` |
| `semantic.error` / **coral** | Non-zero exit tick, error dot, destructive hover, failed connect | `oklch(0.70 0.150 28)` | `#ED7668` | `oklch(0.56 0.160 28)` | `#C0453B` |
| `semantic.*.pill_bg` | Pill background = semantic colour over `surface.l2` | 16% alpha → success `#233530`, warn `#393225`, error `#3A2829` | — | 14% alpha → success `#D3E3DF`, warn `#E8E1D4`, error `#E9DADA` | — |
| `badge.attention.bg` | `!N` badge fill | warn @ 20% over `surface.l1` → `#3D3423` | — | warn @ 16% over `surface.l1` → `#DED6C8` | — |

Pill text is the full-strength semantic colour (Dark) or `text.primary` (Light). Pills are never colour-only: each carries a glyph (`●`, `🔒`, `!`).

## 8. Typography

| Token | Value | Notes |
|---|---|---|
| `font.ui.family` | `SF Pro Text` (macOS system UI) / `Inter` (Linux/Windows), fallback `system-ui` | Chrome, headers, files list |
| `font.ui.size.base` | `13 px` / line-height `18 px` | Tab labels, file rows |
| `font.ui.size.small` | `12 px` / line-height `16 px` | Badges, pills, chips, pane headers, timestamps |
| `font.ui.weight` | `400` regular, `500` medium for the active tab label, `600` for badge digits | No bold above 600 in chrome |
| `font.ui.features.numeric` | **`tabular-nums`** (`tnum` on) | **Mandatory** on `!N` badges, file sizes, timestamps, CWD depth counters, sysinfo values |
| `font.ui.tracking` | `0` at 13 px, `+0.1 px` at 12 px | |
| `font.mono.family` | `Menlo` (macOS default) / `JetBrains Mono` (bundled fallback, all platforms) | Terminal and code preview |
| `font.mono.size` | **`13 px`**, line-height `1.2` (≈ 16 px cell height) | User-configurable in steps from 10 to 24 px. The token is the default |
| `font.mono.ligatures` | on (user toggle) | Box-drawing, Powerline, and block elements drawn by geometric shader, never the font |
| `font.branch_pill` | `font.ui.size.small`, `font.mono.family` for the branch text | `⎇ feat-pty` |

## 9. Spacing Scale (4 px grid)

| Token | `space.0` | `space.1` | `space.2` | `space.3` | `space.4` | `space.5` | `space.6` | `space.8` |
|---|---|---|---|---|---|---|---|---|
| px | 0 | 4 | 8 | 12 | 16 | 20 | 24 | 32 |

Rules: all paddings, gaps, and insets are multiples of 4 px. The only exceptions are the `1 px` hairlines, the `1.5 px` focus ring, the `2 px` prompt tick, the `2 px` tab gap, and the `6 px` radius, which are optical tokens, not layout spacing. Radii are `radius.sm = 4 px` (pills, chips), `radius.md = 6 px` (tabs, panes), and `radius.lg = 10 px` (sheets, popovers). Pills are full-round (`height / 2`).

## 10. Motion

| Token | Value | Notes |
|---|---|---|
| `motion.duration.fast` | **`120 ms`** | Tab reorder settle, hover fade, close-glyph reveal, pill state change |
| `motion.duration.slow` | `200 ms` | Sheet / popover open, split drop overlay |
| `motion.easing` | ease-out `cubic-bezier(0.2, 0.0, 0.0, 1.0)` | Same curve everywhere |
| `motion.reduce` | Honour macOS **"Reduce Motion"** (`NSWorkspace.accessibilityDisplayShouldReduceMotion`) and the GTK/Windows equivalents | When set, every duration is `0 ms` (instant), the pulse is replaced by a static ring, and no spatial slide is used |
| `motion.pulse.period` | `1600 ms`, opacity 40% ↔ 100%, sine | Running prompt tick only. At most one pulsing element per pane |
| `motion.frame_budget` | Animations are driven by GPUI frame callbacks and never block PTY rendering | Key-to-photon ≤ 4 ms is unaffected |

## 11. Prompt Gutter Ticks (OSC 133 / 16162)

| Token | Value |
|---|---|
| `gutter.tick.width` | **`2 px`**, flush left in a `6 px` gutter, spanning prompt line(s) through the command output block |
| `gutter.tick.exit_ok` | `semantic.success` (emerald): Dark `#5ACA94`, Light `#21895D` |
| `gutter.tick.exit_err` | `semantic.error` (coral): Dark `#ED7668`, Light `#C0453B` |
| `gutter.tick.running` | `accent` with `motion.pulse` (static 100% under Reduce Motion) |
| `gutter.tick.unknown` | `text.muted` @ 50% (no OSC 133 D received) |
| `gutter.tick.hover` | Widens to `3 px`. Tooltip shows exit code and duration (`tabular-nums`) |

## 12. Files Header Pills and Chips

| Element | Spec |
|---|---|
| **`● Following <term>`** pill | Height `20 px`, pad-x `8 px`, `radius` full, bg `semantic.success.pill_bg`, dot `6 px` emerald, text `font.ui.size.small` medium, term name truncated at 16 chars |
| **`🔒 Pinned`** pill | Same geometry, bg `semantic.warn.pill_bg`, amber lock glyph `10 px` |
| Re-sync button | `20 px` square icon button, `↻` glyph `text.secondary`, hover `surface.hover`. Shown only when Pinned (`ARCHITECTURE_SPEC.md` §5.1) |
| Path breadcrumb | `text.secondary`, last segment `text.primary`, separators `text.muted` `/` |
| L2 CWD chip | Height `18 px`, `radius.sm`, bg `surface.hover`, `font.mono` 12 px `text.secondary`, max 28 chars middle-ellipsis (`~/Github/…/zenterm-cwd`) |
| L2 `⎇ branch` pill | Height `18 px`, `radius.sm`, 1 px `hairline.default` outline, branch text in `font.mono` 12 px. Dirty worktree appends an amber `●` 6 px |
| L1 `!N` badge | Min-width `16 px`, height `16 px`, full radius, `badge.attention.bg`, digits `semantic.warn` weight 600, **`tabular-nums`**. `N > 99` renders `99+` |
| L2 status dot | `6 px` Ø. Running is `accent` (pulse), error is `semantic.error`, idle has no dot (space reserved) |

## 13. `DesignTokens` Shape (contract for `zenterm-view-api`)

`DesignTokens { theme: Theme { Dark, Light }, chrome: ChromeGeometry, hairline: Hairlines, focus: Focus, accents: [Oklch; 6] /* Sage, Cobalt, Amber, Orchid, Teal, Coral */, surface: Surfaces, text: TextColors, semantic: Semantic, font: Typography, space: [f32; 8], radius: Radii, motion: Motion, gutter: GutterTicks }`.
Colours are stored as `Oklch { l: f32, c: f32, h: f32 }` with a `const fn to_srgb_hex()`. A unit test in `zenterm-view-api` asserts that every hex in this file round-trips within ±1 per channel and that every contrast row above holds within ±0.05.
Dark and Light are two `const` instances (`DesignTokens::DARK`, `DesignTokens::LIGHT`). Theme switching follows `NSApp.effectiveAppearance` live, with zero relayout (geometry tokens are theme-invariant).

## 14. Golden-Screenshot Acceptance (consumed by `CHR-004` / `FIL-004` / `MST-004`)

- Render at 1x and 2x, Dark and Light, for 1, 4, and 12 workspaces, L2 overflow, worktree pills (clean and dirty), traffic lights shown and fullscreen, focus ring on split panes, and Reduce Motion on and off. The result must match goldens with a per-pixel ΔE2000 ≤ 2.0 on ≥ 99.5% of pixels.
- Mechanical checks: L1 band height == 34 px and L2 band == 30 px (± 0 device px), the traffic-light centre y == 17 px, no chrome pixel's OKLCH chroma exceeds 0.13 except semantic and accent tokens, and all text/background pairs meet §6 minimums.
