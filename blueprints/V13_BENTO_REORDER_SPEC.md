# Zenterm v1.3 spec: TAB / PAGE drag reorder, bento-box pane sizing

Status: approved by the operator 2026-12-06 ("tab 之间互换位置 page 之间拖 互换位置…需要实现；自动配平 bento box 长宽,
支持手拖 以及吸附到等分长宽；支持调整总体长宽时 bentobox 等比例分配长宽；build 到 macOS app（改之前先改 blueprint 再改代码）"; follow-up the same day: "加入 去掉 bentobox 的逻辑不顺手
参考 waveterm 修一次").
Items: `plt#PLT-009`, `chrome#CHR-008`, `chrome#CHR-009`, `top#MST-009`.
Revision kind: minor append (new ids only; accepted items stay `[x]` under non-regression).

## 1. Reported defects and gaps

1. **TAB / PAGE drag reorder does nothing.** The tab bar has a drag state machine (`StripState::arm` / `drag_to` /
   `release`, `TabBarEvent::ReorderWorkspaces` / `ReorderTabs`) and the model persists both orders, but in the app a
   dragged TAB (Layer 1, workspace) or PAGE (Layer 2, tab) never changes place. The fix is located by a headless GPUI
   interaction test that presses, moves and releases the pointer through the platform event path over the real
   `TwoLayerTabBar` inside the real `WindowShell`; the root cause is recorded in §3 once found, not guessed.
2. **Panes cannot be resized.** `zenterm-layout` stores a ratio per split and has `LayoutAction::Resize`, but the window
   shell has no divider: the 4 px gutters are inert. New splits halve the target pane, so three side-by-side panes
   are 50 % / 25 % / 25 % and there is no way to even them out.
3. **Adding and removing panes feels wrong** (compared with WaveTerm, `frontend/layout/lib/layoutTree.ts`,
   `layoutNode.ts`, `layoutModel.ts`, `app/store/keymodel.ts`):
   - every split halves the focused pane, so repeated `⌘D` gives 50 / 25 / 12.5 %; WaveTerm adds a same-direction
     sibling with the default weight, so the new pane gets an equal share and the others shrink proportionally;
   - closing a pane gives its whole slot to the one sibling it was split from; WaveTerm shares the freed space among
     all siblings in proportion to their sizes;
   - rail launchers (Files, …) split the focused pane; WaveTerm places a block opened without an explicit split by
     filling a grid (`findNextInsertLocation`: up to 5 columns, then columns are split top / bottom);
   - with an empty MRU stack nothing is focused after a close (WaveTerm falls back to the first block);
   - `⌘W` on the last pane of `Main` only shows a toast (WaveTerm closes the tab when its last block closes).

## 2. Requirements (normative)

### 2.1 TAB / PAGE reorder (`CHR-008`)

- Press on a TAB or PAGE and move more than `chrome.drag_threshold` horizontally: the tab follows the pointer; its
  neighbours glide into their new slots once the dragged centre crosses theirs (existing Chrome rule,
  `geometry::drop_index`); release commits.
- The committed order is persisted (`window.workspace_order` / `workspace.tab_order`) and survives a restart.
- PAGE `Main` stays first (model invariant `reorder_tabs`): it is not draggable and nothing drops before it.
- A press without movement is a plain select; a double-click is rename; neither reorders.
- Dragging outside the strip keeps tracking; releasing anywhere in the window commits; `Esc` during a drag cancels.
- Keyboard parity: TAB keeps `⌘⌥⇧←/→`; PAGE gains `⌘⇧←/→` (move the active PAGE one slot, `Main` pinned; iTerm2's move-tab chord; the chrome grammar holds no `Ctrl` chord besides `⌃⇥`).

### 2.2 Bento-box sizing (`PLT-009` engine, `CHR-009` shell)

Terms: a **chain** is a maximal run of nested splits on the same axis (e.g. `A | (B | C)` is one horizontal chain of
three cells). A chain's **cells** are its non-same-axis children.

- **Balance.** `LayoutAction::Balance { node: Option<NodeId> }` sets every ratio in the chain containing `node`
  (`None`: every chain of the tree) so all cells of a chain get equal extent along the chain axis. Pure, idempotent,
  deterministic; replay of old action logs is unchanged (`Insert` / `Remove` keep their v1.0 semantics).
- **Proportional add / close (auto-balance).** New engine actions, used by the shell for every interactive change
  (DECIDE `pane_add_close=proportional_waveterm`; `Insert` / `Remove` keep their v1.0 semantics for replay):
  - `Add { block, target, dir }`: split `target` like `Insert`, then give the new pane `1 / n` of its chain
    (`n` = cells after the add) and scale every other cell of the chain by `(n − 1) / n`;
  - `Close { block }`: `Remove`, then share the freed extent among the remaining cells of the chain in proportion to
    their sizes; focus falls back to the first block when the MRU stack is empty;
  - `Place { block }`: no explicit target (rail launchers, files opened from the palette): while the top-level row
    has fewer than 5 columns, add a column at the right; else split the column with the fewest rows (rightmost on
    ties) at its bottom; proportional as `Add`.
  A balanced chain therefore stays balanced through every add and close (that is the automatic balancing), and
  chains the user sized by hand keep their proportions.
- **New panes take focus** (split, place, drop). Closing the last pane of a PAGE closes the PAGE; closing the last
  pane of `Main` closes its TAB through the normal TAB close flow (dirty-worktree and last-TAB quit confirmations
  apply) instead of a toast.
- **Balance command.** `⇧⌘E` ("even out"; pane chords use `⌥` only for focus arrows) and double-click on a divider balance (the whole tree / that divider's chain); also
  View ▸ "Balance Panes".
- **Gap-aware geometry.** A split's ratio divides the **content** of its chain (the chain's extent minus the gutters
  inside it): a split whose children hold `a` and `b` cells of the chain gives the first child
  `content · ratio + (a − 1) · gap`. Equal shares are therefore equal pixels at every depth, and balance, snap lines and
  `ratio_at` agree exactly; a two-pane split is unchanged.
- **Drag to resize.** Every split has a divider over its gutter. The hit band is `divider_hit` (8 px) centred on the
  4 px gutter, drawn above panes, with the col/row resize cursor. Dragging sets that split's ratio live from the
  pointer position; the layout is persisted once on release (one store write per drag).
- **Snap.** While dragging, the divider snaps when the pointer is within `divider_snap` (8 px) of a snap line: every
  position that makes the cells of its chain equal (`k / n` of the chain extent for an `n`-cell chain) and the
  midpoint of its own split. Holding `⌥` disables snapping.
- **Minimum size.** No pane shrinks below `pane_min_w` × `pane_min_h` (120 × 64 px); the ratio clamp also keeps
  `MIN_RATIO..=MAX_RATIO`.
- **Proportional window resize.** Ratios are the only stored sizes, so resizing the window (or toggling the widget
  rail) rescales every pane proportionally; no pixel size is cached between frames. The minimum size wins over the
  ratio only while the window is too small, without rewriting the stored ratios.

### 2.3 Assembly (`MST-009`)

Workspace `1.3.0`; `packaging/build_release.sh` produces `Zenterm-1.3.0-arm64.dmg` and `Zenterm.app` with
`zenterm-jobd`; `docs/COMMUNITY_TESTING.md` gains the v1.3 probes (drag TAB / PAGE, drag and snap a divider,
double-click balance, resize the window).

## 3. Root causes

- `CHR-008` (found by `targets/chrome/tests/closure/tests/closure/reorder.rs`, headless pointer events): the press,
  drag tracking and release all worked; the drop target did not. `StripState::release` clamped the dragged tab
  inside the strip and `geometry::drop_index` then required the dragged tab's **centre** to be strictly past a
  neighbour's centre. At either end of the strip the clamped centre equals the end slot's centre, so the last slot
  (and, moving left, the first free slot) was unreachable: two equal TABs could never swap, a PAGE could never move
  next to `Main` or to the end, and a 3-TAB drag to the far right landed one slot short. Fix: the target is computed
  from the unclamped pointer position (the clamp only positions the drawn tab), and a tab passes a neighbour once
  its leading edge crosses the neighbour's centre (Chrome rule). Same fix for the live preview in `StripState::frame`.

## 4. Gates (headless; no real window, no focus stealing)

- `gate_plt_bento.sh` (`PLT-009`): unit + property tests: `Add` / `Close` / `Place` keep balanced chains balanced and
  hand-sized chains proportional on random trees, `Place` grid order (1–5 columns, then rows), balance makes chain
  cells equal for random trees,
  idempotent, keeps other chains; divider geometry matches `compute_rects`; `ratio_at(pointer)` round-trips; snap lines
  are exactly `k / n`; the `LRN-006` replay fixtures still produce identical trees.
- `gate_chr_reorder.sh` (`CHR-008`): GPUI test platform, real shell + tab bar, pointer events through
  `simulate_event`: TAB drag right / left, PAGE drag, `Main` pinned, click-without-move does not reorder, `Esc`
  cancels, order persisted (reload the model from the same store), keyboard PAGE move.
- `gate_chr_bento.sh` (`CHR-009`): GPUI test platform: `⌘D` ×3 gives equal quarters, a hand-sized row keeps its
  proportions through an add and a close, close shares space proportionally, launchers fill 1–5 columns then rows,
  focus after close (MRU, then first), last pane of `Main` routes to the TAB close flow,
  drag a divider (live ratio, one persist on release), snap to `1/3` / `1/2` within 8 px and not beyond, `⌥` disables
  snap, double-click balances the chain, `⇧⌘E` balances all, window resize keeps proportions within 1 px, minimum size
  respected.
- `gate_mst_v13_assembly.sh` (`MST-009`): dependencies accepted, version, crate checks, non-regression of the v1.2
  gates plus the three above, deny / audit / unsafe / secret scan, release build + dmg + codesign + `zenterm-jobd`
  present, Linux compile check, stack validation.
