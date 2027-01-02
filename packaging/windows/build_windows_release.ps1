# Zenterm Windows v1.6.1 release bundle builder.
# Produces target/release-bundle-windows-<version>/zenterm-<version>-x86_64-windows.zip (+ .sha256).
$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Push-Location $RepoRoot
try {
    if ($env:ZT_RELEASE_VERSION) {
        $Version = $env:ZT_RELEASE_VERSION
    } else {
        $CargoToml = Get-Content -Raw "Cargo.toml"
        if ($CargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
            throw "Cannot read workspace version from Cargo.toml"
        }
        $Version = $Matches[1]
    }

    # Load packaging/author.env identically to packaging/load_author_env.sh (no execution).
    $Allowed = @(
        "ZENTERM_AUTHOR_NAME", "ZENTERM_AUTHOR_GITHUB", "ZENTERM_AUTHOR_LINKEDIN",
        "ZENTERM_AUTHOR_X", "ZENTERM_AUTHOR_WECHAT", "ZENTERM_AUTHOR_EMAIL",
        "ZENTERM_AUTHOR_WEBSITE"
    )
    if (Test-Path "packaging/author.env") {
        foreach ($line in Get-Content "packaging/author.env") {
            if ($line -match '^\s*$' -or $line -match '^\s*#') { continue }
            $idx = $line.IndexOf('=')
            if ($idx -lt 1) { continue }
            $k = $line.Substring(0, $idx).Trim()
            $v = $line.Substring($idx + 1).Trim().Trim('"').Trim("'")
            if ($Allowed -contains $k) {
                [Environment]::SetEnvironmentVariable($k, $v, "Process")
            }
        }
    }
    if (-not $env:ZENTERM_GIT_HASH) {
        try {
            $env:ZENTERM_GIT_HASH = (git rev-parse --short HEAD 2>$null).Trim()
        } catch {
            $env:ZENTERM_GIT_HASH = "unknown"
        }
        if (-not $env:ZENTERM_GIT_HASH) { $env:ZENTERM_GIT_HASH = "unknown" }
    }
    if (-not $env:ZT_GIT_HASH) { $env:ZT_GIT_HASH = $env:ZENTERM_GIT_HASH }

    cargo build --release -p zenterm-desktop -p zenterm-sh -p zenterm-durable-job
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }

    $OutDir = if ($env:ZT_RELEASE_OUT) { $env:ZT_RELEASE_OUT } else { "target/release-bundle-windows-$Version" }
    $StageName = "zenterm-$Version-x86_64-windows"
    $StageDir = Join-Path $OutDir $StageName
    $ZipPath = Join-Path $OutDir "$StageName.zip"
    $ShaPath = "$ZipPath.sha256"

    if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
    if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
    if (Test-Path $ShaPath) { Remove-Item -Force $ShaPath }
    New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

    Copy-Item "target/release/zenterm-desktop.exe" (Join-Path $StageDir "zenterm-desktop.exe")
    Copy-Item "target/release/zenterm-jobd.exe" (Join-Path $StageDir "zenterm-jobd.exe")
    Copy-Item "target/release/zenterm-sh.exe" (Join-Path $StageDir "zt.exe")
    if (Test-Path "packaging/windows/zenterm.ico") {
        Copy-Item "packaging/windows/zenterm.ico" (Join-Path $StageDir "zenterm.ico")
    }
    foreach ($doc in @("LICENSE", "NOTICE", "README.md", "docs/COMMUNITY_TESTING.md", "docs/SHORTCUTS.md")) {
        if (Test-Path $doc) {
            Copy-Item $doc (Join-Path $StageDir (Split-Path $doc -Leaf))
        }
    }

    Compress-Archive -Path $StageDir -DestinationPath $ZipPath -CompressionLevel Optimal
    $Hash = (Get-FileHash -Algorithm SHA256 -Path $ZipPath).Hash.ToLowerInvariant()
    "$Hash  $StageName.zip" | Set-Content -NoNewline -Encoding Ascii -Path $ShaPath
    Write-Output "Windows release bundle ready: $ZipPath"
    Write-Output "$Hash  $StageName.zip"
} finally {
    Pop-Location
}
