#!/usr/bin/env pwsh
#requires -Version 7.0
<#
.SYNOPSIS
Rebuilds the vendored Mocari tree from the pinned upstream crate plus the patch
series, or verifies that the committed tree still matches.

.DESCRIPTION
The vendored tree is a build product: `third_party/mocari/VENDOR.lock` pins the
baseline crate and `third_party/mocari/patches/series` lists the local patches.
See docs/VENDORING.md.

Default mode rebuilds `third_party/mocari` in place. `-Verify` rebuilds into a
temporary directory and compares, exiting non-zero on any difference.

.PARAMETER Verify
Reconstruct into a temporary directory and compare with the committed tree.

.PARAMETER Crate
Path to the pristine `.crate` archive. Defaults to
`third_party/mocari/upstream/mocari-<version>.crate`, then crates.io.

.PARAMETER KeepWork
Keep the temporary reconstruction directory for inspection.
#>
[CmdletBinding()]
param(
    [switch]$Verify,
    [string]$Crate,
    [switch]$KeepWork
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$vendor = Join-Path $repoRoot "third_party/mocari"
$lockPath = Join-Path $vendor "VENDOR.lock"
$seriesPath = Join-Path $vendor "patches/series"

$managed = @("src", "tests", "examples", "Cargo.toml", "Cargo.lock", "README.md", "LICENSE")
$textExtensions = @(".rs", ".toml", ".wgsl", ".md", ".json", ".lock")

function Read-LockValue {
    param([string]$Key)
    $pattern = '^\s*#\s*' + [regex]::Escape($Key) + '\s*=\s*"(?<value>[^"]*)"\s*$'
    foreach ($line in Get-Content -LiteralPath $lockPath) {
        if ($line -match $pattern) { return $Matches["value"] }
    }
    throw "VENDOR.lock has no $Key entry"
}

function Get-ManagedRelativeFiles {
    param([string]$Base)
    $files = foreach ($item in $managed) {
        $path = Join-Path $Base $item
        if (-not (Test-Path $path)) { continue }
        if ((Get-Item $path).PSIsContainer) {
            Get-ChildItem $path -Recurse -File | ForEach-Object {
                $_.FullName.Substring($Base.Length + 1).Replace("\", "/")
            }
        }
        else {
            $item
        }
    }
    $files | Sort-Object -Unique
}

if (-not (Test-Path $lockPath)) { throw "missing $lockPath" }
if (-not (Test-Path $seriesPath)) { throw "missing $seriesPath" }

$version = Read-LockValue "baseline-version"
$expectedChecksum = Read-LockValue "crate-sha256"

$cratePath = $Crate
if (-not $cratePath) {
    $pinned = Join-Path $vendor "upstream/mocari-$version.crate"
    if (Test-Path $pinned) { $cratePath = $pinned }
}

$work = Join-Path ([IO.Path]::GetTempPath()) ("mocari-replay-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $work | Out-Null

try {
    if (-not $cratePath) {
        $cratePath = Join-Path $work "mocari-$version.crate"
        Write-Host "downloading mocari $version from crates.io"
        Invoke-WebRequest -Uri "https://static.crates.io/crates/mocari/mocari-$version.crate" -OutFile $cratePath
    }

    $actualChecksum = (Get-FileHash -Algorithm SHA256 -LiteralPath $cratePath).Hash.ToLowerInvariant()
    if ($expectedChecksum -and $actualChecksum -ne $expectedChecksum) {
        throw "crate checksum mismatch: VENDOR.lock says $expectedChecksum, archive is $actualChecksum"
    }

    tar -xzf $cratePath -C $work
    $root = Join-Path $work "mocari-$version"
    if (-not (Test-Path $root)) { throw "archive did not contain mocari-$version" }

    # Upstream ships a few CRLF files; the repository stores LF (see .gitattributes),
    # so normalize before patching or patch contexts will not match.
    Get-ChildItem $root -Recurse -File |
        Where-Object { $textExtensions -contains $_.Extension } |
        ForEach-Object {
            $text = [IO.File]::ReadAllText($_.FullName)
            if ($text.Contains("`r`n")) {
                $normalized = $text.Replace("`r`n", "`n")
                [IO.File]::WriteAllText($_.FullName, $normalized, (New-Object System.Text.UTF8Encoding($false)))
            }
        }

    git -C $root init -q
    foreach ($entry in Get-Content -LiteralPath $seriesPath) {
        $name = $entry.Trim()
        if (-not $name -or $name.StartsWith("#")) { continue }
        $patch = Join-Path $vendor "patches/$name"
        if (-not (Test-Path $patch)) { throw "missing patch listed in series: $name" }
        git -c core.autocrlf=false -C $root apply --whitespace=nowarn $patch
        if ($LASTEXITCODE -ne 0) { throw "patch failed: $name" }
        Write-Verbose "applied $name"
    }

    if ($Verify) {
        $problems = [System.Collections.Generic.List[string]]::new()
        $expectedFiles = Get-ManagedRelativeFiles $vendor
        foreach ($relative in $expectedFiles) {
            $committed = Join-Path $vendor $relative
            $rebuilt = Join-Path $root $relative
            if (-not (Test-Path $rebuilt)) { $problems.Add("missing from rebuild: $relative"); continue }
            if ((Get-FileHash -LiteralPath $committed).Hash -ne (Get-FileHash -LiteralPath $rebuilt).Hash) {
                $problems.Add("differs from rebuild: $relative")
            }
        }
        foreach ($relative in (Get-ManagedRelativeFiles $root)) {
            if ($expectedFiles -notcontains $relative) { $problems.Add("unexpected in rebuild: $relative") }
        }

        if ($problems.Count -gt 0) {
            $problems | ForEach-Object { Write-Host "  $_" }
            Write-Error "third_party/mocari does not match baseline $version plus patches/series"
            exit 1
        }
        Write-Host "third_party/mocari matches mocari $version plus $(@(Get-Content -LiteralPath $seriesPath | Where-Object { $_.Trim() -and -not $_.Trim().StartsWith('#') }).Count) patches"
        exit 0
    }

    foreach ($item in $managed) {
        $source = Join-Path $root $item
        if (-not (Test-Path $source)) { continue }
        $destination = Join-Path $vendor $item
        if (Test-Path $destination) { Remove-Item -Recurse -Force $destination }
        Copy-Item $source $destination -Recurse -Force
    }
    Write-Host "rebuilt third_party/mocari from mocari $version plus patches/series"
    Write-Host "next: UPDATE_VENDOR_MANIFEST=1 cargo test -p mocari_host --test vendor_manifest_test"
}
finally {
    if (-not $KeepWork) { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue }
}