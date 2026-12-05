# pkg/filebackup/filebackup.go
- source_path: `pkg/filebackup/filebackup.go`
- source_hash: `67e251ca04ae43cd6c79d8099107f38b7494ae15fd55ab03d136d42f6045868c`
- disposition: harden_port → plt:zenterm-fs
- depth: how

## What
Local pre-edit backups, used by the AI write-file tools. Three entry points:
- `MakeFileBackup(absPath)` copies the file to `<caches>/waveai-backups/<YYYY-MM-DD>/<base>.<dirhash8>.<uuidv7>.bak` and writes a sibling `.json` with the full path, an RFC3339 timestamp and the octal permissions.
- `RestoreBackup(bak, target)` checks that the metadata path matches the target, then writes the bytes back with the original permissions.
- `CleanupOldBackups` removes date directories older than 5 days, called at server startup.

Risks: whole files are read into memory, restore is not atomic, and every step follows symlinks.

## How
- Collision-free names: an 8-hex SHA-256 prefix of the parent dir separates same-named files, and a UUIDv7 makes each backup unique while keeping time order. evidence: `pkg/filebackup/filebackup.go:42`, `pkg/filebackup/filebackup.go:45`
- Private storage: the backup dir is created 0700, and the backup and metadata files are 0600. evidence: `pkg/filebackup/filebackup.go:55`, `pkg/filebackup/filebackup.go:63`
- Restore guard: the restore is refused unless the recorded `FullPath` equals the requested target, so a backup cannot be restored onto another path. evidence: `pkg/filebackup/filebackup.go:108`
- Non-atomic restore: `os.WriteFile` truncates and writes in place using the stored perms. A crash mid-write leaves a torn file, and a symlinked target is followed. evidence: `pkg/filebackup/filebackup.go:118`
- Backup capture uses `os.Stat` and `os.ReadFile` (symlinks followed, whole file in memory). evidence: `pkg/filebackup/filebackup.go:29`, `pkg/filebackup/filebackup.go:34`
- Retention: date directories whose mtime is older than 5 days are deleted with RemoveAll. Errors are logged, not returned. evidence: `pkg/filebackup/filebackup.go:20`, `pkg/filebackup/filebackup.go:153`

## Zenterm mapping
- `zenterm-fs` does the pre-edit snapshot with O_NOFOLLOW open, a streamed copy into a 0700 app cache, and a 0600 file with fsync. Restore uses the same atomic temp+fsync+rename writer as `write_file`, and re-checks the canonical target path against the metadata.
- Expired snapshots go through trash-first removal (or bounded deletion confined to the app cache root), with per-entry errors surfaced in diagnostics.
