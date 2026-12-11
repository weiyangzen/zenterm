//! Embeds the build's git revision as `ZT_GIT_HASH` so `zt version` reports a
//! reproducible identity (the key `zenterm-conn` compares before re-uploading a
//! remote binary). `ZT_GIT_HASH` in the build environment overrides detection.

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=ZT_GIT_HASH");
    println!("cargo:rerun-if-env-changed=ZENTERM_GIT_HASH");
    let hash = std::env::var("ZT_GIT_HASH")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .or_else(|| {
            std::env::var("ZENTERM_GIT_HASH")
                .ok()
                .filter(|h| !h.trim().is_empty())
        })
        .or_else(git_hash)
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=ZT_GIT_HASH={hash}");
}

fn git_hash() -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let hash = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    let valid = !hash.is_empty() && hash.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then_some(hash)
}
