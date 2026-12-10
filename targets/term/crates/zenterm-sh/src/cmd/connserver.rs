//! `zt connserver`: the remote agent `zenterm-conn` starts over one SSH exec
//! channel. It speaks `zenterm-rpc` frames (4-byte length + JSON) on
//! stdin/stdout, serves read-only host queries, and exits when stdin closes
//! (fail-stop: no orphaned agents).
//!
//! | method      | params                         | result                         |
//! |-------------|--------------------------------|--------------------------------|
//! | `conn.hello`| `{}`                           | `{name, version, git, os, arch, home, pid}` |
//! | `srv.ping`  | `{}`                           | `{"pong": true}`               |
//! | `fs.stat`   | `{"path"}`                     | entry                          |
//! | `fs.list`   | `{"path"}`                     | `[entry]` (sorted by name)     |
//! | `fs.read`   | `{"path", "offset"?, "len"?}`  | `{"data": base64, "eof", "size"}` |

use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

use serde_json::{Value, json};
use zenterm_rpc::{Frame, RpcError, read_frame, write_frame};

use super::Command;
use super::version::{GIT_HASH, VERSION_STR};
use crate::cli::{Matches, Spec};
use crate::error::{CliError, Result};
use crate::fsops::{self, Entry};
use crate::transport::Ctx;

pub const CONNSERVER: Command = Command {
    name: "connserver",
    summary: "remote agent for zenterm connections (speaks RPC frames on stdio)",
    help: "Usage: zt connserver\n\n\
           Started by zenterm over an SSH exec channel; not meant to be run by hand.\n\
           Reads length-prefixed RPC frames on stdin and answers on stdout until stdin closes.\n",
    spec: Spec::new(&[]),
    run: connserver,
    hidden: false,
};

fn connserver(_: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(0, "connserver")?;
    let stdin = io::stdin().lock();
    let stdout = io::stdout().lock();
    serve(BufReader::new(stdin), BufWriter::new(stdout)).map_err(|e| CliError::io("connserver", e))
}

/// Serves requests until `r` reaches EOF. Non-request frames are ignored.
pub fn serve<R: Read, W: Write>(mut r: R, mut w: W) -> io::Result<()> {
    loop {
        let frame = match read_frame(&mut r) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        };
        let Frame::Req { id, method, params } = frame else {
            continue;
        };
        let (result, error) = match dispatch(&method, &params) {
            Ok(v) => (Some(v), None),
            Err(e) => (None, Some(e)),
        };
        write_frame(&mut w, &Frame::Resp { id, result, error })?;
    }
}

fn path_param(params: &Value) -> std::result::Result<&Path, RpcError> {
    params
        .get("path")
        .and_then(Value::as_str)
        .filter(|p| Path::new(p).is_absolute())
        .map(Path::new)
        .ok_or_else(|| RpcError::invalid_params("\"path\" must be an absolute path"))
}

fn dirs_home() -> Option<String> {
    #[cfg(windows)]
    {
        std::env::var("USERPROFILE")
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| dirs::home_dir().map(|p| p.to_string_lossy().into_owned()))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn fs_err(e: io::Error) -> RpcError {
    RpcError::new(RpcError::INTERNAL, e.to_string())
}

fn dispatch(method: &str, params: &Value) -> std::result::Result<Value, RpcError> {
    match method {
        "conn.hello" => Ok(json!({
            "name": "zenterm-sh",
            "version": VERSION_STR,
            "git": GIT_HASH,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "home": std::env::var("HOME").ok().filter(|v| !v.is_empty()).or_else(dirs_home),
            "pid": std::process::id(),
        })),
        "srv.ping" => Ok(json!({ "pong": true })),
        "fs.stat" => Ok(Entry::stat(path_param(params)?).map_err(fs_err)?.to_json()),
        "fs.list" => {
            let entries = fsops::list(path_param(params)?).map_err(fs_err)?;
            Ok(Value::Array(entries.iter().map(Entry::to_json).collect()))
        }
        "fs.read" => {
            let path = path_param(params)?;
            let offset = params.get("offset").and_then(Value::as_u64).unwrap_or(0);
            let len = params
                .get("len")
                .and_then(Value::as_u64)
                .unwrap_or(fsops::MAX_READ_CHUNK);
            let size = std::fs::metadata(path).map_err(fs_err)?.len();
            let (data, eof) = fsops::read_range(path, offset, len).map_err(fs_err)?;
            Ok(json!({ "data": fsops::base64(&data), "eof": eof, "size": size }))
        }
        other => Err(RpcError::method_not_found(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(id: u64, method: &str, params: Value) -> Vec<u8> {
        let mut buf = Vec::new();
        write_frame(
            &mut buf,
            &Frame::Req {
                id,
                method: method.into(),
                params,
            },
        )
        .expect("frame");
        buf
    }

    fn responses(mut out: &[u8]) -> Vec<(u64, Option<Value>, Option<RpcError>)> {
        let mut v = Vec::new();
        while !out.is_empty() {
            match read_frame(&mut out).expect("resp") {
                Frame::Resp { id, result, error } => v.push((id, result, error)),
                other => panic!("unexpected {other:?}"),
            }
        }
        v
    }

    #[test]
    fn serves_until_eof() {
        let d = tempfile::tempdir().expect("tmp");
        let f = d.path().join("f.bin");
        std::fs::write(&f, b"foobar").expect("w");
        let fp = f.to_str().expect("utf8");
        let mut input = req(1, "conn.hello", json!({}));
        input.extend(req(2, "fs.read", json!({"path": fp, "offset": 3})));
        input.extend(req(
            3,
            "fs.list",
            json!({"path": d.path().to_str().expect("utf8")}),
        ));
        input.extend(req(4, "fs.stat", json!({"path": "relative"})));
        input.extend(req(5, "nope", json!({})));
        input.extend(req(6, "srv.ping", Value::Null));
        let mut out = Vec::new();
        serve(input.as_slice(), &mut out).expect("serve");
        let r = responses(&out);
        assert_eq!(r.len(), 6);
        assert_eq!(
            r[0].1.as_ref().map(|v| v["name"].clone()),
            Some(json!("zenterm-sh"))
        );
        assert_eq!(r[1].1, Some(json!({"data": "YmFy", "eof": true, "size": 6})));
        assert_eq!(r[2].1.as_ref().and_then(Value::as_array).map(Vec::len), Some(1));
        assert_eq!(r[3].2.as_ref().map(|e| e.code), Some(RpcError::INVALID_PARAMS));
        assert_eq!(r[4].2.as_ref().map(|e| e.code), Some(RpcError::METHOD_NOT_FOUND));
        assert_eq!(r[5].1, Some(json!({"pong": true})));
    }

    #[test]
    fn garbage_is_an_error_not_a_hang() {
        let bad = [0xffu8, 0xff, 0xff, 0xff];
        assert!(serve(&bad[..], Vec::new()).is_err());
        assert!(serve(&[][..], Vec::new()).is_ok());
    }
}
