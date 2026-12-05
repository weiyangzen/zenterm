# frontend/util/ijson.ts
- source_path: `frontend/util/ijson.ts`
- source_hash: `327ceab956c29a33d39cf04a9cc5feeadbc8ab60a265f33dd06040eea26d88df`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
TypeScript twin of Go `pkg/ijson`: "incremental JSON", a tiny command language for mutating a JSON
document by path. A path is an array of object keys and array indices; commands are `set`, `del` and
`append`. Exports `getPath`, `setPath` (with `force`, `remove`, `combinefn` options),
`combineFn_arrayAppend`, `applyCommand`, plus `formatPath` producing `$.a[0]["b c"]` strings for
errors. Consumed by the experimental `view/term/ijson.tsx` viewer, which applies a stream of commands to
build a document.

## How
- Paths are validated up front (only strings and non-negative integers) and every type mismatch throws unless `force` is set, which then overwrites with a fresh container — evidence: `frontend/util/ijson.ts:160`
- Missing intermediate containers are auto-created with the type implied by the next path part (object for key, array for index) — evidence: `frontend/util/ijson.ts:158`
- Removal prunes upward: containers that become empty are deleted from their parent — evidence: `frontend/util/ijson.ts:175`
- Array removal only pops the last element; interior removals leave a null hole to keep indices stable — evidence: `frontend/util/ijson.ts:141`
- Mutation is in place (the input object is modified and returned), not persistent/immutable — evidence: `frontend/util/ijson.ts:182`
- Risk: object keys are used verbatim, so a `__proto__` path segment would walk into the prototype (prototype-pollution class) if commands come from an untrusted stream — evidence: `frontend/util/ijson.ts:174`

## Zenterm mapping
- No counterpart in v1: the ijson viewer is not part of the term/files scope. If structured patching is ever needed (e.g. config edits), it is done on typed Rust values or `serde_json::Value` with `json-patch` semantics, which has no prototype chain to pollute.
