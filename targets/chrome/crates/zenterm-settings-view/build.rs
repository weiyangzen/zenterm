//! Build script: validates the compiled-in author contacts (`ENV_SETTINGS_SPEC.md` §8) with
//! the same rules the library exposes as `about::validate_author_var`, and records the git
//! hash shown in About.

#[path = "src/author_rules.rs"]
mod author_rules;

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/author_rules.rs");
    println!("cargo:rerun-if-env-changed=ZENTERM_AUTHOR_NAME");
    println!("cargo:rerun-if-env-changed=ZENTERM_AUTHOR_GITHUB");
    println!("cargo:rerun-if-env-changed=ZENTERM_AUTHOR_LINKEDIN");
    println!("cargo:rerun-if-env-changed=ZENTERM_AUTHOR_X");
    println!("cargo:rerun-if-env-changed=ZENTERM_AUTHOR_WECHAT");
    println!("cargo:rerun-if-env-changed=ZENTERM_AUTHOR_EMAIL");
    println!("cargo:rerun-if-env-changed=ZENTERM_AUTHOR_WEBSITE");
    println!("cargo:rerun-if-env-changed=ZENTERM_GIT_HASH");

    let mut failed = false;
    for key in author_rules::AUTHOR_VARS {
        let value = match std::env::var(key) {
            Ok(v) => v,
            Err(std::env::VarError::NotPresent) => continue,
            Err(std::env::VarError::NotUnicode(_)) => {
                eprintln!("error: {key} is not valid UTF-8");
                failed = true;
                continue;
            }
        };
        if let Err(why) = author_rules::validate_author_var(key, &value) {
            eprintln!("error: invalid {key}: {why} (see packaging/author.env)");
            failed = true;
        }
    }
    if failed {
        std::process::exit(1);
    }

    println!("cargo:rustc-env=ZENTERM_BUILD_GIT_HASH={}", git_hash());
}

/// `ZENTERM_GIT_HASH` when exported (release builds), else `git rev-parse --short HEAD`
/// (argv only), else `unknown`. Reruns when the checkout's HEAD moves.
fn git_hash() -> String {
    if let Ok(h) = std::env::var("ZENTERM_GIT_HASH")
        && is_hash(&h)
    {
        return h;
    }
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into());
    let git = |args: &[&str]| -> Option<String> {
        let out = Command::new("git")
            .arg("-C")
            .arg(&manifest)
            .args(args)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        for f in ["HEAD", "logs/HEAD"] {
            let p = Path::new(&dir).join(f);
            if p.exists() {
                println!("cargo:rerun-if-changed={}", p.display());
            }
        }
    }
    git(&["rev-parse", "--short=10", "HEAD"])
        .filter(|h| is_hash(h))
        .unwrap_or_else(|| "unknown".into())
}

fn is_hash(h: &str) -> bool {
    (4..=40).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit())
}
