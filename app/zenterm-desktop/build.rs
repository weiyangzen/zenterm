//! Embeds the Windows SxS application manifest (Common Controls v6 required by
//! `comctl32.dll!TaskDialogIndirect` in GPUI, Per-Monitor DPI v2, UTF-8 code
//! page, longPathAware, asInvoker) and application icon into `zenterm-desktop.exe`.
#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/zenterm.manifest");
    println!("cargo:rerun-if-changed=../../packaging/windows/zenterm.rc");
    println!("cargo:rerun-if-changed=../../packaging/windows/zenterm.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let win_pkg = manifest_dir.join("..").join("..").join("packaging").join("windows");
    let manifest = win_pkg.join("zenterm.manifest");
    let manifest_str = manifest.to_string_lossy().replace(r"\\?\", "");
    println!("cargo:rustc-link-arg-bin=zenterm-desktop=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bin=zenterm-desktop=/MANIFESTUAC:NO");
    println!("cargo:rustc-link-arg-bin=zenterm-desktop=/MANIFESTINPUT:{manifest_str}");

    let rc_file = win_pkg.join("zenterm.rc");
    if let Ok(out_dir) = std::env::var("OUT_DIR") {
        let res_path = PathBuf::from(out_dir).join("zenterm.res");
        let status = Command::new("rc.exe")
            .arg("/nologo")
            .arg("/fo")
            .arg(&res_path)
            .arg(&rc_file)
            .status();
        if let Ok(s) = status
            && s.success()
        {
            let res_str = res_path.to_string_lossy().replace(r"\\?\", "");
            println!("cargo:rustc-link-arg-bin=zenterm-desktop={res_str}");
        }
    }
}
