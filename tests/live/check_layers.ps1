param(
    [string]$Build = 'fast',
    [string]$BaselineExe
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$serve = Join-Path $repo 'tools/scripts/serve.py'
$seeker = Join-Path $PSScriptRoot 'seeker.ps1'
$dmb = Join-Path $PSScriptRoot 'layers.dmb'
$state = Join-Path $env:TEMP 'rustyond-serve'
$output = Join-Path $repo 'logs'
$desktop = 'rustyond-layer-parity'
New-Item -ItemType Directory -Force -Path $output | Out-Null

# Rebuild the fixture when its source is newer than the .dmb (or it is missing).
$dme = Join-Path $PSScriptRoot 'layers.dme'
if (-not (Test-Path $dmb) -or (Get-Item $dme).LastWriteTime -gt (Get-Item $dmb).LastWriteTime) {
    . (Join-Path $PSScriptRoot '..\byond.ps1')
    $dmExe = Join-Path (Assert-Byond) 'dm.exe'
    & $dmExe $dme | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "layers.dme did not compile" }
}

$runs = @(@{ Port = 26171; Engine = 'dd'; Label = 'dd'; Ready = 'LAYERS: login' })
if ($BaselineExe) {
    $runs += @{ Port = 26172; Engine = 'ours'; Label = 'before'; Ready = 'world burst sent'; Exe = $BaselineExe }
}
$runs += @{ Port = 26173; Engine = 'ours'; Label = 'after'; Ready = 'world burst sent' }

foreach ($run in $runs) {
    $argsForServer = @('start', '--engine', $run.Engine, '--dmb', $dmb,
        '--port', $run.Port, '--build', $Build, '--max-sec', 120, '--wait-sec', 25)
    if ($run.Exe) { $argsForServer += @('--exe', (Resolve-Path $run.Exe).Path) }
    $started = $false
    try {
        python -I $serve @argsForServer
        if ($LASTEXITCODE -ne 0) { throw "Server did not start on port $($run.Port)" }
        $started = $true
        & $seeker -Action start -Port $run.Port -Title 'Layer Test' -Desktop $desktop -WaitSec 25
        $log = Join-Path $state "$($run.Port).err"
        & $seeker -Action waitlog -Log $log -Pattern $run.Ready -WaitSec 15 -Desktop $desktop
        # Let the client paint the received map before PrintWindow.
        Start-Sleep -Milliseconds 1100
        $capture = Join-Path $output "mothgen-layer-$($run.Label).png"
        & $seeker -Action shot -Title 'Layer Test' -Desktop $desktop -Out $capture
        & $seeker -Action keys -Title 'Layer Test' -Desktop $desktop -Keys 'right,right,right,right,right,right'
        Start-Sleep -Milliseconds 1100
        & $seeker -Action shot -Title 'Layer Test' -Desktop $desktop -Out (Join-Path $output "mothgen-layer-$($run.Label)-moved.png")
        & $seeker -Action keys -Title 'Layer Test' -Desktop $desktop -Keys 'left,left,left,left,left,left'
        Start-Sleep -Milliseconds 1100
        & $seeker -Action shot -Title 'Layer Test' -Desktop $desktop -Out (Join-Path $output "mothgen-layer-$($run.Label)-returned.png")
    } finally {
        if ($started) {
            try { & $seeker -Action cleanup -Desktop $desktop }
            finally { python -I $serve stop --port $run.Port }
        }
    }
}

Add-Type -AssemblyName System.Drawing
foreach ($suffix in @('', '-moved', '-returned')) {
    $oracle = [System.Drawing.Bitmap]::new((Join-Path $output "mothgen-layer-dd$suffix.png"))
    $actual = [System.Drawing.Bitmap]::new((Join-Path $output "mothgen-layer-after$suffix.png"))
    try {
        $different = 0
        # Compare the fixture's map rectangle, excluding window chrome and status.
        for ($y = 31; $y -lt 431; $y++) {
            for ($x = 8; $x -lt 408; $x++) {
                if ($oracle.GetPixel($x, $y).ToArgb() -ne $actual.GetPixel($x, $y).ToArgb()) {
                    $different++
                }
            }
        }
        if ($different) { throw "Layer parity$suffix differs at $different map pixels" }
        Write-Host "Layer parity$suffix PASS (160000 map pixels)"
    } finally {
        $oracle.Dispose()
        $actual.Dispose()
    }
}
