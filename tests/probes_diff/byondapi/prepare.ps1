# Builds the byondapi test library before run_diff.ps1 compiles this probe:
#   byondapi_test.dll   (i686, loaded by the 32-bit dd.exe)
#   byondapi_test64.dll (x86_64, loaded by rustyond, which tries <name>64 first)
# Both are build output (gitignored). Needs the i686-pc-windows-msvc Rust target
# (`rustup target add i686-pc-windows-msvc`, listed in AGENTS.md's prerequisites).
# Exit code 0: both DLLs are in place. 2: the target is missing, so run_diff.ps1 skips
# the probe. 1: the build failed.
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = (Resolve-Path (Join-Path $here '..\..\..')).Path
$manifest = Join-Path $here 'lib\Cargo.toml'
$targetDir = Join-Path $repo 'target\byondapi_test'
$pairs = @(
    @{ Target = 'i686-pc-windows-msvc'; Out = 'byondapi_test.dll' },
    @{ Target = 'x86_64-pc-windows-msvc'; Out = 'byondapi_test64.dll' }
)

# Up to date: both DLLs are newer than every library source, so no cargo run.
$sources = @(Get-ChildItem -LiteralPath (Join-Path $here 'lib') -Recurse -File |
        Where-Object { $_.FullName -notmatch '\\target\\' })
$newestSource = ($sources | Measure-Object -Property LastWriteTimeUtc -Maximum).Maximum
$fresh = $true
foreach ($p in $pairs) {
    $out = Join-Path $here $p.Out
    if (-not (Test-Path -LiteralPath $out) -or (Get-Item -LiteralPath $out).LastWriteTimeUtc -lt $newestSource) { $fresh = $false }
}
if ($fresh) { exit 0 }

$ErrorActionPreference = 'Continue'
$installed = @(& rustup target list --installed 2>$null)
$ErrorActionPreference = 'Stop'
foreach ($p in $pairs) {
    if ($installed -notcontains $p.Target) {
        Write-Host "byondapi test library needs the $($p.Target) Rust target: run ``rustup target add $($p.Target)``"
        exit 2
    }
}

foreach ($p in $pairs) {
    # cargo writes progress to stderr; under 5.1 that must not count as failure.
    $ErrorActionPreference = 'Continue'
    & cmd /c "cargo build --quiet --release --manifest-path `"$manifest`" --target $($p.Target) --target-dir `"$targetDir`" 2>&1"
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { Write-Host "byondapi test library: cargo failed for $($p.Target)"; exit 1 }
    $built = Join-Path $targetDir "$($p.Target)\release\byondapi_test.dll"
    Copy-Item -LiteralPath $built -Destination (Join-Path $here $p.Out) -Force
}
exit 0
