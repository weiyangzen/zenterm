# cmd/wsh/cmd/wshcmd-tab_test.go
- source_path: `cmd/wsh/cmd/wshcmd-tab_test.go`
- source_hash: `2c073b1cbf32e6432385988a08fe2d0178eb582e641b37148c057cf6f4d29b9d`
- disposition: clean_port → term:zenterm-sh
- depth: what

## What
Table-driven unit test for the pure `reorderTabIds` helper used by `wsh tab move`. It covers moving first to last and last to first, moves of more than one position to the right and to the left, adjacent moves by one in each direction, and a two-element swap. Every case asserts the full resulting order, which pins down the remove-then-insert-at-target semantics and the preservation of the other tabs' relative order. No RPC, no I/O.

## Zenterm mapping
- Not copied. `zenterm-workspace` has an independently authored property test (`proptest`) for `MoveTab`: the result is a permutation of the input, the moved id ends up at `to_index`, and the relative order of the other ids is preserved.
