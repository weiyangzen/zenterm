# External Read-Only Reference Pins (`MST-001`)

Clean-room rule (`DEC-01`): every path below lives OUTSIDE `zenkit-labs/zenterm`. No file from these trees is copied into this repository; only behavioral notes, mappings, and independently authored fixtures are.

| ref_id | path | pinned_rev | how_verified |
|---|---|---|---|
| REF-WAVETERM | `~/.cache/zenterm-ref/waveterm` | `2583a631b799234aa378f2ed9c3afbbf2b9558af` (`v0.14.6-beta.1`) | `git -C ~/.cache/zenterm-ref/waveterm rev-parse HEAD` |
| REF-WAVETERM-FORK | `/Users/mac/_from_50.14/weiyangzen/waveterm` | `cac47149` (fork; canon hashes `021db67e` era files) | sha256 of canon rows in `canon/manifest.tsv` |
| REF-ZENPI | `/Users/mac/_from_50.14/Github/zenpi` | `833c508` | `git -C … rev-parse --short HEAD` |

Clone recipe (blobless, read-only):

```bash
/usr/bin/git clone --filter=blob:none https://github.com/wavetermdev/waveterm.git ~/.cache/zenterm-ref/waveterm
/usr/bin/git -C ~/.cache/zenterm-ref/waveterm checkout 2583a631b799234aa378f2ed9c3afbbf2b9558af
```
