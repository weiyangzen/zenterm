# pkg/filebackup
- folder: `pkg/filebackup`
- depth: why

## What
Local pre-edit backups, in a single file, `filebackup.go`. It snapshots a file into a dated 0700 cache directory with a JSON sidecar (path, timestamp, perms), restores it to the recorded path, and prunes snapshots older than 5 days. Consumers: the AI write-file tools (before every edit), a wshserver restore RPC, and main-server startup cleanup.

## How
- Backups are taken right before AI file writes. evidence: `pkg/aiusechat/tools_writefile.go:165`
- Restore is exposed as a server RPC. evidence: `pkg/wshrpc/wshserver/wshserver.go:421`
- Cleanup runs from main-server. evidence: `cmd/server/main-server.go:197`
- The package depends only on the stdlib, uuid and `wavebase` for the caches dir. evidence: `pkg/filebackup/filebackup.go:16`, `pkg/filebackup/filebackup.go:17`

## Why
### A standalone local package, separate from the remote fileshare stack
- driver: backups protect the user against AI-agent edits on the local machine. They are a safety net, not a file-access API.
- alternatives: implement backups inside the AI tool code. Worse because restore and cleanup are also needed from the RPC and startup paths.
- tradeoff: it works only for local paths (remote edits get no backup), and restore is non-atomic.
- significance: destructive operations by automated agents should be reversible by default. Zenterm generalizes this as trash-first remove and pre-write snapshots in `zenterm-fs`.
- level: I (likely because all three `MakeFileBackup` call sites are in `pkg/aiusechat/tools_writefile.go`)

### Time-boxed retention in the app cache
- driver: bound disk use while giving users days to notice a bad edit.
- alternatives: keep backups forever (unbounded growth), or only in memory (lost on crash).
- tradeoff: date-directory mtime is coarse, and RemoveAll follows no symlinks but deletes whole directories.
- significance: safety copies need explicit lifecycle and limits.
- level: I (likely because `BackupRetentionPeriod` is a fixed constant applied at startup, `pkg/filebackup/filebackup.go:20`)

## Zenterm mapping
- `zenterm-fs`: snapshots opened with O_NOFOLLOW are streamed into a 0700 cache with 0600 files and fsync. Restore uses the atomic temp+fsync+rename writer and re-checks the canonical path. Remove is trash-first, and bounded retention is confined to the cache root.
