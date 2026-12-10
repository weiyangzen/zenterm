//! Audited Windows security primitives: current-user SID queries, protected owner-only NTFS
//! DACLs, Named Pipe SDDL generation, peer PID token-SID verification, process existence checks,
//! and OS reduce-motion query.
#![cfg(windows)]
#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::fs::Metadata;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_SUCCESS, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    SDDL_REVISION_1, SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, EqualSid, GetLengthSid, GetSecurityDescriptorDacl,
    GetTokenInformation, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

const STILL_ACTIVE: u32 = 259;

struct OwnedHandle(HANDLE);
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: self.0 is an owned Win32 kernel handle opened in this module.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

struct LocalAllocGuard(HLOCAL);
impl Drop for LocalAllocGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: self.0 was allocated by a Win32 Convert* API requiring LocalFree.
            unsafe {
                LocalFree(self.0);
            }
        }
    }
}

/// Encodes an OS string as a NUL-terminated UTF-16 vector for Win32 `*W` entrypoints.
pub fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Returns `true` when `meta` carries `FILE_ATTRIBUTE_REPARSE_POINT` (symlink or junction).
pub fn is_reparse_point(meta: &Metadata) -> bool {
    (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

fn token_user_sid_bytes(token: HANDLE) -> io::Result<Vec<u8>> {
    let mut needed: u32 = 0;
    // SAFETY: querying required buffer length with null output buffer is documented Win32 usage.
    unsafe {
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut needed);
    }
    if needed == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: buf is valid and writable for `needed` bytes; token is open with TOKEN_QUERY.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GetTokenInformation(TokenUser) initializes a TOKEN_USER header at offset 0 of buf.
    let sid = unsafe { (*(buf.as_ptr().cast::<TOKEN_USER>())).User.Sid };
    if sid.is_null() {
        return Err(io::Error::other("token returned null user SID"));
    }
    // SAFETY: sid points into `buf` and is guaranteed valid by GetTokenInformation success.
    let len = unsafe { GetLengthSid(sid) } as usize;
    // SAFETY: sid is readable for `GetLengthSid(sid)` bytes.
    let bytes = unsafe { std::slice::from_raw_parts(sid.cast::<u8>(), len) };
    Ok(bytes.to_vec())
}

/// Raw binary SID bytes of the current process's user account.
pub fn current_user_sid_bytes() -> io::Result<Vec<u8>> {
    let mut token: HANDLE = null_mut();
    // SAFETY: GetCurrentProcess() returns the current-process pseudo-handle; token out-param is valid.
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let _guard = OwnedHandle(token);
    token_user_sid_bytes(token)
}

/// String form (e.g. `S-1-5-21-...`) of the current process's user SID.
pub fn current_user_sid_string() -> io::Result<String> {
    let mut sid_bytes = current_user_sid_bytes()?;
    let mut wide_ptr: *mut u16 = null_mut();
    // SAFETY: sid_bytes contains a valid binary SID returned by GetTokenInformation.
    let ok = unsafe { ConvertSidToStringSidW(sid_bytes.as_mut_ptr().cast(), &mut wide_ptr) };
    if ok == 0 || wide_ptr.is_null() {
        return Err(io::Error::last_os_error());
    }
    let _guard = LocalAllocGuard(wide_ptr.cast());
    let mut len = 0usize;
    // SAFETY: ConvertSidToStringSidW returns a NUL-terminated UTF-16 buffer freed by _guard.
    unsafe {
        while *wide_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(wide_ptr, len);
        Ok(String::from_utf16_lossy(slice))
    }
}

/// Stable 32-bit display/compatibility hash derived from the current user SID.
/// Access control ALWAYS relies on protected DACLs and exact `EqualSid`, never this hash.
pub fn current_user_uid_hash() -> u32 {
    let bytes = current_user_sid_bytes().unwrap_or_default();
    let mut h: u32 = 0x811c_9dc5;
    for b in bytes {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// Protected SDDL granting generic-all access exclusively to the current user SID.
pub fn current_user_pipe_sddl() -> io::Result<String> {
    let sid = current_user_sid_string()?;
    Ok(format!("D:P(A;;GA;;;{sid})"))
}

/// Applies a protected owner-only DACL to `path` (`is_dir` adds object/container inheritance).
pub fn apply_owner_only_dacl(path: &Path, is_dir: bool) -> io::Result<()> {
    let sid = current_user_sid_string()?;
    let sddl = if is_dir {
        format!("D:P(A;OICI;GA;;;{sid})")
    } else {
        format!("D:P(A;;GA;;;{sid})")
    };
    let sddl_w = to_wide_null(OsStr::new(&sddl));
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: sddl_w is NUL-terminated UTF-16; sd is freed by _sd_guard on drop.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_w.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    };
    if ok == 0 || sd.is_null() {
        return Err(io::Error::last_os_error());
    }
    let _sd_guard = LocalAllocGuard(sd.cast());

    let mut dacl_present: i32 = 0;
    let mut dacl: *mut ACL = null_mut();
    let mut dacl_defaulted: i32 = 0;
    // SAFETY: sd is a valid self-relative security descriptor owned by _sd_guard.
    let got = unsafe {
        GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut dacl, &mut dacl_defaulted)
    };
    if got == 0 || dacl_present == 0 || dacl.is_null() {
        return Err(io::Error::last_os_error());
    }

    let mut path_w = to_wide_null(path.as_os_str());
    // SAFETY: path_w is NUL-terminated mutable UTF-16 as required by SetNamedSecurityInfoW; dacl borrows _sd_guard.
    let status = unsafe {
        SetNamedSecurityInfoW(
            path_w.as_mut_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            dacl,
            null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let _ = null::<u8>();
    Ok(())
}

/// Returns `true` iff process `pid` exists and its token user SID equals the current process's SID.
pub fn process_matches_current_user(pid: u32) -> io::Result<bool> {
    if pid == 0 {
        return Ok(false);
    }
    // SAFETY: OpenProcess returns null on error and a handle owned by _proc on success.
    let proc_h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc_h.is_null() {
        return Err(io::Error::last_os_error());
    }
    let _proc = OwnedHandle(proc_h);
    let mut token: HANDLE = null_mut();
    // SAFETY: proc_h is open with PROCESS_QUERY_LIMITED_INFORMATION; token is owned by _tok.
    let ok = unsafe { OpenProcessToken(proc_h, TOKEN_QUERY, &mut token) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let _tok = OwnedHandle(token);
    let mut peer_sid = token_user_sid_bytes(token)?;
    let mut my_sid = current_user_sid_bytes()?;
    // SAFETY: both slices hold valid binary SIDs populated by token_user_sid_bytes.
    let eq = unsafe { EqualSid(peer_sid.as_mut_ptr().cast(), my_sid.as_mut_ptr().cast()) };
    Ok(eq != 0)
}

/// Returns `true` when Windows reports process `pid` as still running (`STILL_ACTIVE`).
pub fn process_exists(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // SAFETY: OpenProcess returns null when the PID does not exist or access is denied.
    let proc_h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc_h.is_null() {
        return false;
    }
    let _proc = OwnedHandle(proc_h);
    let mut code: u32 = 0;
    // SAFETY: proc_h is valid and code is writable.
    let ok = unsafe { GetExitCodeProcess(proc_h, &mut code) };
    ok != 0 && code == STILL_ACTIVE
}

/// Returns `true` when Windows client-area animations are turned off (Reduce Motion).
pub fn reduce_motion_enabled() -> bool {
    let mut enabled: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes a BOOL (i32) into `enabled`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    };
    ok != 0 && enabled == 0
}
