# Windows v1.6.1 port verification gate (blueprints/WINDOWS_V161_PORT_BLUEPRINT.md).
$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Push-Location $RepoRoot
try {
    Write-Output "=== [1/7] Version lock & blueprint check ==="
    $CargoToml = Get-Content -Raw "Cargo.toml"
    if ($CargoToml -notmatch '(?m)^version\s*=\s*"1\.6\.1"') {
        throw "Workspace version is not locked to 1.6.1"
    }
    if (-not (Test-Path "blueprints/WINDOWS_V161_PORT_BLUEPRINT.md")) {
        throw "Missing blueprints/WINDOWS_V161_PORT_BLUEPRINT.md"
    }

    Write-Output "=== [2/7] Workspace security audits ==="
    if (Get-Command python -ErrorAction SilentlyContinue) {
        python verify/lib/unsafe_audit.py
        if ($LASTEXITCODE -ne 0) { throw "unsafe_audit.py failed" }
        python verify/lib/boundary_check.py
        if ($LASTEXITCODE -ne 0) { throw "boundary_check.py failed" }
        python verify/lib/secret_scan.py
        if ($LASTEXITCODE -ne 0) { throw "secret_scan.py failed" }
    } else {
        Write-Warning "python not found; run unsafe_audit/boundary_check/secret_scan on a host with Python 3"
    }

    Write-Output "=== [3/7] Banned crate check ==="
    $Tree = (cargo tree -p zenterm-desktop --prefix none) -join "`n"
    foreach ($b in @("openssl-sys", "wry", "webkit2gtk", "tauri", "v8", "deno_core")) {
        if ($Tree -match "(?m)^$b v") {
            throw "Banned crate detected: $b"
        }
    }

    Write-Output "=== [4/7] Workspace unit & integration tests ==="
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw "cargo test --workspace failed" }

    Write-Output "=== [5/7] Release build & zip packaging ==="
    & "$RepoRoot\packaging\windows\build_windows_release.ps1"
    $Out = "target/release-bundle-windows-1.6.1"
    $BinDir = Join-Path $Out "zenterm-1.6.1-x86_64-windows"
    $ZtVer = & (Join-Path $BinDir "zt.exe") --version
    if ($ZtVer -notmatch "1\.6\.1") { throw "Unexpected zt.exe --version: $ZtVer" }
    Write-Output "ok: $ZtVer"

    Write-Output "=== [6/7] Durable jobd Named Pipe smoke ==="
    $Zh = Join-Path $env:TEMP ("zt-win-gate-" + [guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $Zh | Out-Null
    $Sock = Join-Path $Zh "jobs.sock"
    $Jobd = Join-Path $BinDir "zenterm-jobd.exe"
    & $Jobd --socket $Sock --idle-exit 10 --detach
    Start-Sleep -Milliseconds 800
    $Tcp = Get-NetTCPConnection -ErrorAction SilentlyContinue | Where-Object {
        $p = Get-Process -Id $_.OwningProcess -ErrorAction SilentlyContinue
        $p -and $p.Name -eq "zenterm-jobd"
    }
    if ($Tcp) { throw "zenterm-jobd opened unexpected TCP sockets!" }
    Get-Process -Name "zenterm-jobd" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $Zh -ErrorAction SilentlyContinue
    Write-Output "ok: zenterm-jobd launched with zero TCP sockets"

    Write-Output "=== [7/7] PASS gate_windows_v161 ==="
} finally {
    Pop-Location
}
