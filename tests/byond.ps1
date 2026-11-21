# Shared BYOND setup for the probe harnesses (dot-source it: . "$PSScriptRoot\..\byond.ps1").
#
# Every developer has BYOND installed at the version the oracles are taken from, so the
# harnesses run dd.exe themselves and nothing dd.exe produces is committed. Set BYOND_BIN
# if your BYOND\bin folder is somewhere else.

$ExpectedByondVersion = '516.1667'

# A repository next to the main rustyond checkout (tgstation, OpenDream). From a git
# worktree under .claude/worktrees the script's own parent folder is not that place.
function Get-SiblingRepo([string]$Name) {
    $common = & git -C $PSScriptRoot rev-parse --path-format=absolute --git-common-dir 2>$null
    if ($LASTEXITCODE -eq 0 -and $common) { $main = Split-Path -Parent $common }
    else { $main = Split-Path -Parent $PSScriptRoot }
    return Join-Path (Split-Path -Parent $main) $Name
}

function Get-ByondBin {
    if ($env:BYOND_BIN) { return $env:BYOND_BIN }
    return 'C:\Program Files (x86)\BYOND\bin'
}

# Fails with a clear message unless dm.exe and dd.exe exist; warns when the version isn't
# the one the suite is checked against. Returns the bin folder.
function Assert-Byond {
    $bin = Get-ByondBin
    foreach ($exe in 'dm.exe', 'dd.exe') {
        if (-not (Test-Path -LiteralPath (Join-Path $bin $exe))) {
            throw "BYOND not found: $(Join-Path $bin $exe). Install BYOND $ExpectedByondVersion, or set BYOND_BIN to its bin folder."
        }
    }
    # With no arguments dm.exe prints "DM compiler version X" and its usage, and compiles nothing.
    $banner = (& (Join-Path $bin 'dm.exe') 2>&1 | Select-Object -First 1) -join ''
    if ($banner -notmatch [regex]::Escape($ExpectedByondVersion)) {
        Write-Warning "BYOND reports '$banner'; the suite expects $ExpectedByondVersion. Oracle results may differ."
    }
    return $bin
}
