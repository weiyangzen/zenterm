# Windows v1.6.1 port verification gate (blueprints/WINDOWS_V161_PORT_BLUEPRINT.md).
$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Push-Location $RepoRoot
try {
    $prevEap = $ErrorActionPreference

    Write-Output "=== [1/7] Version lock & blueprint check ==="
    $CargoToml = Get-Content -Raw "Cargo.toml"
    if ($CargoToml -notmatch '(?m)^version\s*=\s*"1\.6\.1"') {
        throw "Workspace version is not locked to 1.6.1"
    }
    if (-not (Test-Path "blueprints/WINDOWS_V161_PORT_BLUEPRINT.md")) {
        throw "Missing blueprints/WINDOWS_V161_PORT_BLUEPRINT.md"
    }
    if (-not (Test-Path "packaging/windows/zenterm.manifest")) {
        throw "Missing packaging/windows/zenterm.manifest (required for comctl32 v6 TaskDialogIndirect)"
    }

    Write-Output "=== [2/7] Workspace security audits ==="
    if (Get-Command python -ErrorAction SilentlyContinue) {
        $ErrorActionPreference = "Continue"
        python verify/lib/unsafe_audit.py
        if ($LASTEXITCODE -ne 0) { throw "unsafe_audit.py failed" }
        python verify/lib/boundary_check.py
        if ($LASTEXITCODE -ne 0) { throw "boundary_check.py failed" }
        python verify/lib/secret_scan.py
        if ($LASTEXITCODE -ne 0) { throw "secret_scan.py failed" }
        $ErrorActionPreference = $prevEap
    } else {
        throw "python not found; Python 3 is required for security audits"
    }

    Write-Output "=== [3/7] Banned crate check ==="
    $ErrorActionPreference = "Continue"
    $Tree = (cargo tree -p zenterm-desktop --prefix none 2>$null) -join "`n"
    $ErrorActionPreference = $prevEap
    foreach ($b in @("openssl-sys", "wry", "webkit2gtk", "tauri", "v8", "deno_core")) {
        if ($Tree -match "(?m)^$b v") {
            throw "Banned crate detected: $b"
        }
    }
    Write-Output "ok: zero banned crates on x86_64-pc-windows-msvc"

    Write-Output "=== [4/7] Workspace unit & integration tests ==="
    # Exclude parallel `examples` linking: 4 UI crates intentionally share example name `golden`
    # for verify/lib/golden.sh, which hits Windows NTFS file locking (LNK1104) when linked in parallel.
    $ErrorActionPreference = "Continue"
    cargo test --workspace --lib --bins --tests
    $testRc = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    if ($testRc -ne 0) { throw "cargo test --workspace --lib --bins --tests failed ($testRc)" }

    Write-Output "=== [5/7] Windows Credential Manager verification ==="
    $sessId = (Get-Process -Id $PID).SessionId
    $ErrorActionPreference = "Continue"
    if ($sessId -gt 0) {
        cargo test -p zenterm-secrets --lib keychain::tests::windows_credential_manager_live_round_trip -- --ignored --exact
        $credRc = $LASTEXITCODE
        $ErrorActionPreference = $prevEap
        if ($credRc -ne 0) { throw "windows_credential_manager_live_round_trip failed ($credRc)" }
        Write-Output "ok: live Credential Manager round-trip passed in interactive Session $sessId"
    } else {
        cargo test -p zenterm-secrets --lib keychain::tests::windows_no_logon_session_fails_closed -- --ignored --exact
        $credRc = $LASTEXITCODE
        $ErrorActionPreference = $prevEap
        if ($credRc -ne 0) { throw "windows_no_logon_session_fails_closed failed ($credRc)" }
        Write-Output "ok: Session 0 network logon fails closed (SecretError::Unavailable); run windows_credential_manager_live_round_trip inside interactive Session >= 1 for write round-trip"
    }

    Write-Output "=== [6/7] Release build & zip packaging ==="
    $ErrorActionPreference = "Continue"
    & "$RepoRoot\packaging\windows\build_windows_release.ps1"
    $ErrorActionPreference = $prevEap
    $Out = "target/release-bundle-windows-1.6.1"
    $BinDir = Join-Path $Out "zenterm-1.6.1-x86_64-windows"
    $ZtVer = & (Join-Path $BinDir "zt.exe") --version
    if ($ZtVer -notmatch "1\.6\.1") { throw "Unexpected zt.exe --version: $ZtVer" }
    Write-Output "ok: $ZtVer"

    Write-Output "=== [7/7] Durable jobd Named Pipe smoke (zero TCP/UDP) ==="
    $Zh = Join-Path $env:TEMP ("zt-win-gate-" + [guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $Zh | Out-Null
    $Sock = Join-Path $Zh "jobs.sock"
    $Jobd = Join-Path $BinDir "zenterm-jobd.exe"
    $OutF = Join-Path $Zh "pid.txt"
    $p = Start-Process -FilePath $Jobd -ArgumentList @("--socket", $Sock, "--idle-exit", "10", "--detach") -RedirectStandardOutput $OutF -NoNewWindow -PassThru
    $null = $p.Handle
    if (-not $p.WaitForExit(5000)) { throw "zenterm-jobd --detach did not exit" }
    Start-Sleep -Milliseconds 400
    $pidText = (Get-Content -Raw $OutF).Trim()
    $childPid = [int]$pidText
    $proc = Get-Process -Id $childPid -ErrorAction SilentlyContinue
    if (-not $proc) { throw "detached zenterm-jobd pid $childPid is not running" }
    $Tcp = @(Get-NetTCPConnection -OwningProcess $childPid -ErrorAction SilentlyContinue)
    $Udp = @(Get-NetUDPEndpoint -OwningProcess $childPid -ErrorAction SilentlyContinue)
    Stop-Process -Id $childPid -Force -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $Zh -ErrorAction SilentlyContinue
    if ($Tcp.Count -gt 0 -or $Udp.Count -gt 0) {
        throw "zenterm-jobd opened unexpected network sockets (tcp=$($Tcp.Count), udp=$($Udp.Count))"
    }
    Write-Output "ok: zenterm-jobd detached pid=$childPid running with zero TCP/UDP sockets"
    Write-Output "PASS gate_windows_v161"
} finally {
    Pop-Location
}
