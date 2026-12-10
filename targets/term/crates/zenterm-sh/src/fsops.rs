//! Local filesystem operations shared by `zt file` and `zt connserver`.

use std::fs;
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// Largest single `read_range` chunk.
pub const MAX_READ_CHUNK: u64 = 1024 * 1024;

/// One directory entry or stat result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// File name (lossy UTF-8).
    pub name: String,
    /// Full path (lossy UTF-8).
    pub path: String,
    /// `file`, `dir`, `symlink` or `other`.
    pub kind: &'static str,
    /// Size in bytes.
    pub size: u64,
    /// Permission bits.
    pub mode: u32,
    /// Modification time, seconds since the Unix epoch.
    pub mtime: i64,
}

impl Entry {
    /// Stats `path` without following a final symlink.
    pub fn stat(path: &Path) -> io::Result<Entry> {
        let md = fs::symlink_metadata(path)?;
        let ft = md.file_type();
        let kind = if ft.is_dir() {
            "dir"
        } else if ft.is_file() {
            "file"
        } else if ft.is_symlink() {
            "symlink"
        } else {
            "other"
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        #[cfg(unix)]
        let (mode, mtime) = (md.permissions().mode() & 0o7777, md.mtime());
        #[cfg(not(unix))]
        let (mode, mtime) = (0u32, system_time_to_unix_secs(md.modified().ok()));
        Ok(Entry {
            name,
            path: path.to_string_lossy().into_owned(),
            kind,
            size: md.len(),
            mode,
            mtime,
        })
    }

    /// The public JSON shape.
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "path": self.path,
            "kind": self.kind,
            "size": self.size,
            "mode": format!("{:o}", self.mode),
            "mtime": self.mtime,
        })
    }
}

/// Lists `dir`, sorted by name. Entries that vanish mid-listing are skipped.
pub fn list(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for de in fs::read_dir(dir)? {
        let de = de?;
        match Entry::stat(&de.path()) {
            Ok(e) => out.push(e),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Reads at most `len` (capped at [`MAX_READ_CHUNK`]) bytes from `offset`.
/// Returns the bytes and whether the end of file was reached.
pub fn read_range(path: &Path, offset: u64, len: u64) -> io::Result<(Vec<u8>, bool)> {
    use std::io::{Seek, SeekFrom};
    let mut f = fs::File::open(path)?;
    let size = f.metadata()?.len();
    f.seek(SeekFrom::Start(offset))?;
    let want = len.min(MAX_READ_CHUNK);
    let mut buf = Vec::with_capacity(usize::try_from(want.min(size.saturating_sub(offset))).unwrap_or(0));
    f.take(want).read_to_end(&mut buf)?;
    let eof = offset.saturating_add(buf.len() as u64) >= size;
    Ok((buf, eof))
}

/// Atomically replaces `path` with everything read from `src`: data goes to a
/// sibling temp file that is fsynced and renamed over the target. An existing
/// target's permission bits are kept.
pub fn atomic_write(path: &Path, src: &mut dyn Read) -> io::Result<u64> {
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    #[cfg(unix)]
    let keep_mode = fs::metadata(path).ok().map(|m| m.permissions().mode());
    let (tmp, mut f) = create_temp(&dir, &name.to_string_lossy())?;
    let result = (|| {
        let n = io::copy(src, &mut f)?;
        f.flush()?;
        #[cfg(unix)]
        if let Some(mode) = keep_mode {
            f.set_permissions(fs::Permissions::from_mode(mode))?;
        }
        f.sync_all()?;
        // Close the file handle before renaming (required on Windows NTFS).
        drop(f);
        fs::rename(&tmp, path)?;
        Ok(n)
    })();
    if result.is_err() {
        // Best effort: never leave a stray temp file behind.
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Creates a fresh `.<name>.zt-<pid>-<n>.tmp` in `dir` (never follows or
/// reuses an existing file).
fn create_temp(dir: &Path, name: &str) -> io::Result<(PathBuf, fs::File)> {
    let pid = std::process::id();
    for n in 0..100u32 {
        let tmp = dir.join(format!(".{name}.zt-{pid}-{n}.tmp"));
        match fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a temporary file",
    ))
}

/// Appends everything from `src` to `path` (created if missing).
pub fn append(path: &Path, src: &mut dyn Read) -> io::Result<u64> {
    let mut f = fs::OpenOptions::new().append(true).create(true).open(path)?;
    let n = io::copy(src, &mut f)?;
    f.flush()?;
    Ok(n)
}

#[cfg(not(unix))]
fn system_time_to_unix_secs(t: Option<std::time::SystemTime>) -> i64 {
    let Some(t) = t else {
        return 0;
    };
    match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_secs()).unwrap_or(i64::MAX),
    }
}

/// Removes a file, a symlink, or (with `recursive`) a directory tree.
pub fn remove(path: &Path, recursive: bool) -> io::Result<()> {
    let md = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        if md.file_type().is_symlink_dir()
            || (zenterm_secrets::win_sec::is_reparse_point(&md) && md.is_dir())
        {
            return fs::remove_dir(path);
        }
    }
    if md.is_dir() {
        if recursive {
            fs::remove_dir_all(path)
        } else {
            fs::remove_dir(path)
        }
    } else {
        fs::remove_file(path)
    }
}

/// Standard base64 (with padding) for binary payloads over JSON.
pub fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(i.as_bytes()), o, "{i}");
        }
        assert_eq!(base64(&[0xff, 0xfe]), "//4=");
    }

    #[test]
    fn list_stat_and_read_range() {
        let d = tempfile::tempdir().expect("tmp");
        fs::write(d.path().join("b.txt"), b"hello world").expect("w");
        fs::create_dir(d.path().join("a")).expect("mkdir");
        let l = list(d.path()).expect("list");
        let names: Vec<_> = l.iter().map(|e| (e.name.as_str(), e.kind)).collect();
        assert_eq!(names, [("a", "dir"), ("b.txt", "file")]);
        assert_eq!(l[1].size, 11);
        assert_eq!(l[1].to_json()["kind"], "file");
        let (data, eof) = read_range(&d.path().join("b.txt"), 6, 100).expect("read");
        assert_eq!((data.as_slice(), eof), (&b"world"[..], true));
        let (data, eof) = read_range(&d.path().join("b.txt"), 0, 5).expect("read");
        assert_eq!((data.as_slice(), eof), (&b"hello"[..], false));
        assert!(Entry::stat(&d.path().join("missing")).is_err());
    }

    #[test]
    fn atomic_write_keeps_mode_and_leaves_no_temp() {
        let d = tempfile::tempdir().expect("tmp");
        let p = d.path().join("f");
        fs::write(&p, b"old").expect("w");
        #[cfg(unix)]
        fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).expect("chmod");
        let n = atomic_write(&p, &mut &b"new data"[..]).expect("write");
        assert_eq!(n, 8);
        assert_eq!(fs::read(&p).expect("r"), b"new data");
        #[cfg(unix)]
        assert_eq!(fs::metadata(&p).expect("md").permissions().mode() & 0o777, 0o600);
        assert_eq!(list(d.path()).expect("list").len(), 1);
        append(&p, &mut &b"+"[..]).expect("append");
        assert_eq!(fs::read(&p).expect("r"), b"new data+");
    }

    #[test]
    fn remove_respects_recursive() {
        let d = tempfile::tempdir().expect("tmp");
        let sub = d.path().join("s");
        fs::create_dir(&sub).expect("mkdir");
        fs::write(sub.join("x"), b"1").expect("w");
        assert!(remove(&sub, false).is_err());
        remove(&sub, true).expect("rm -r");
        assert!(!sub.exists());
    }
}
