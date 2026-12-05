# frontend/layout/lib/layoutTree.ts
- source_path: `frontend/layout/lib/layoutTree.ts`
- source_hash: `b2762105e213f0ef267ff210dc17cf3c86d1043093f8d6d7b27e23ebaacc0ed6`
- disposition: port_p0 → plt:zenterm-layout
- depth: why

## What
Pure reducer operations on `LayoutTreeState`, one function per action: `computeMoveNode` (drop direction -> Move or Swap action, or nothing), `moveNode`, `insertNode` (auto-placement), `insertNodeAtIndex` (path-addressed), `swapNode`, `deleteNode`, `resizeNode`, `focusNode`, `magnifyNodeToggle`, `clearTree`, `replaceNode`, `splitHorizontal`, `splitVertical`. Defines `DEFAULT_MAX_CHILDREN = 5`. Mutates the passed state in place; the LayoutModel then rebalances, recomputes geometry, and persists. No React or I/O dependencies (only `layoutNode.ts` and `types.ts`).

## How
- Fan-out cap: auto-insert fills nodes to at most 5 children before nesting, so the tree is n-ary with alternating directions rather than strictly binary — evidence: `frontend/layout/lib/layoutTree.ts:35`
- Drop mapping: inner directions on a node whose axis matches insert into the node at index 0/1; otherwise insert beside it in the parent; Outer directions jump to the grandparent and fall through to the inner case when there is none — evidence: `frontend/layout/lib/layoutTree.ts:81`
- Center drop becomes a Swap unless either side is the root — evidence: `frontend/layout/lib/layoutTree.ts:204`
- No-op suppression: a computed move landing at the node's current parent and same or next index returns nothing — evidence: `frontend/layout/lib/layoutTree.ts:219`
- Move removes from the old position after inserting, offsetting the search index when moving forward in the same parent; cross-parent moves reset size to default — evidence: `frontend/layout/lib/layoutTree.ts:251`
- Swap exchanges positions and sizes so the visual slot keeps its share — evidence: `frontend/layout/lib/layoutTree.ts:346`
- Delete clears focus if the deleted node was focused (the model refills it from the focus stack); root deletion empties the tree — evidence: `frontend/layout/lib/layoutTree.ts:370`
- Resize validates every operation in range 0..100 before applying; magnify refuses the root and magnifying also focuses — evidence: `frontend/layout/lib/layoutTree.ts:384`
- Explicit splits splice into a same-axis parent directly (avoiding `addChildAt` flattening) or wrap the target in a new 2-child group that inherits the target's size — evidence: `frontend/layout/lib/layoutTree.ts:470`

## Why
### Reducer of serializable actions instead of direct method mutation
- driver: drag preview needs "compute now, apply later" (ComputeMove produces a Move that sits as a pending action until drop), and wavesrv must be able to request inserts/deletes remotely.
- alternatives: imperative methods on a tree class called from UI handlers — worse because previews would need a cloned tree per hover and remote requests would need a second API.
- tradeoff: every operation is a separate action type plus function, and the in-place mutation still requires the model to copy state before publishing.
- significance: actions are the replay unit; zenterm's deterministic replay (LRN-006 fixtures) is only possible because all mutation funnels through these functions.
- level: I (likely because `computeMoveNode` returns an action instead of mutating, and `LayoutTreeActionType` includes SetPending/CommitPending, see `frontend/layout/lib/types.ts:74`)

### n-ary alternating tree with fan-out 5 rather than a pure binary split tree
- driver: "new block" auto-placement should yield a balanced grid without the user picking a split axis.
- alternatives: strict binary tree (every split = 2 children) — worse because N panes in a row would be log-deep nested and equal sizing would need recursive weight math; a flat grid — worse because arbitrary user splits cannot be represented.
- tradeoff: drop logic needs parent/grandparent cases and a normalization pass (`balanceNode`) after every change.
- significance: the alternating-direction invariant is what lets Outer drops mean "one level up"; breaking it would make drop zones ambiguous.
- level: I (likely because `findNextInsertLocation` doc in `frontend/layout/lib/layoutNode.ts:219` says it fills each node to maxChildren and fills evenly before moving down)

### Splits splice directly instead of reusing addChildAt
- driver: `addChildAt` flattens same-direction children, which would silently merge a newly split group into its parent.
- alternatives: always go through `addChildAt` — worse because a split-right inside a row could flatten the target's existing group.
- tradeoff: two insertion paths with slightly different semantics to keep consistent.
- significance: user-intent splits must produce exactly one new sibling next to the target; zenterm's Cmd+D/Cmd+Shift+D rely on this.
- level: V (`frontend/layout/lib/layoutTree.ts:470` comment: splice directly instead of calling addChildAt, which may flatten nodes)

### Move preserves size within a parent but resets across parents
- driver: sizes are weights relative to siblings; a weight is meaningless in a different parent.
- alternatives: always keep size — worse because a node moved into a sibling set could take an outsized share.
- tradeoff: cross-parent moves lose the user's manual resize for that pane.
- significance: flex ratios are local to their parent; any port must normalize per parent, not globally.
- level: V (`frontend/layout/lib/layoutTree.ts:250` comment: a node moved under the same parent can keep its size, otherwise it should get reset)

## Zenterm mapping
- `zenterm-layout::ops` ports each function as `fn apply(&mut LayoutState, LayoutAction) -> Result<Outcome, LayoutError>` with `#![forbid(unsafe_code)]`; invalid inputs return errors instead of console warnings.
- Keeps compute/commit split for drag previews, Center=swap, no-op suppression, Outer=grandparent, size reset across parents, and fan-out cap; zenterm's Cmd+D / Cmd+Shift+D map to `SplitHorizontal`/`SplitVertical` with the new pane inheriting the hot CWD (via `zenterm-cwd`).
- Hot path (resize drag) mutates sizes in place without allocation; replay against LRN-006 fixtures asserts byte-identical trees.
