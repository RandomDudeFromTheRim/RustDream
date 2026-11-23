param([string]$Build = 'release')
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$serve = Join-Path $repo 'tools/scripts/serve.py'
$seeker = Join-Path $PSScriptRoot 'seeker.ps1'
$desktop = 'rustyond-context-parity'
$title = 'Context Menu Test'
$dme = Join-Path $PSScriptRoot 'contextmenu.dme'
. (Join-Path $PSScriptRoot '../byond.ps1')
& (Join-Path (Assert-Byond) 'dm.exe') $dme | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'contextmenu fixture did not compile' }
$paths = @()
foreach ($engine in @('dd', 'ours')) {
    $port = if ($engine -eq 'dd') { 26181 } else { 26182 }
    $started = $false
    try {
        python -I $serve start --engine $engine --build $Build --dmb ([IO.Path]::ChangeExtension($dme, '.dmb')) --port $port --max-sec 90 --wait-sec 25
        if ($LASTEXITCODE -ne 0) { throw "$engine did not start" }
        $started = $true
        & $seeker -Action start -Port $port -Title $title -Desktop $desktop -WaitSec 25
        $stream = if ($engine -eq 'dd') { 'err' } else { 'out' }
        & $seeker -Action waitlog -Log (Join-Path $env:TEMP "rustyond-serve/$port.$stream") -Pattern 'CONTEXTMENU: ready' -Desktop $desktop -WaitSec 15
        Start-Sleep -Milliseconds 1100
        $path = Join-Path $repo "logs/context-menu-$engine.png"
        & (Join-Path $PSScriptRoot 'context_menu.ps1') -Title $title -Desktop $desktop -Shift -Out $path
        $paths += $path
    } finally {
        & $seeker -Action cleanup -Desktop $desktop
        if ($started) { python -I $serve stop --port $port }
    }
}
Add-Type -AssemblyName System.Drawing
$expected = [System.Drawing.Bitmap]::new($paths[0])
$actual = [System.Drawing.Bitmap]::new($paths[1])
try {
    if ($expected.Size -ne $actual.Size) { throw "Menu sizes differ: DD=$($expected.Size), ours=$($actual.Size)" }
    $different = 0
    for ($y = 0; $y -lt $expected.Height; $y++) {
        for ($x = 0; $x -lt $expected.Width; $x++) {
            if ($expected.GetPixel($x,$y).ToArgb() -ne $actual.GetPixel($x,$y).ToArgb()) { $different++ }
        }
    }
    if ($different) { throw "Context menu differs at $different pixels" }
    'context menu parity PASS'
} finally {
    $expected.Dispose()
    $actual.Dispose()
}
