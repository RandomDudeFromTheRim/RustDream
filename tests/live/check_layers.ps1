# Pixel-compare a live fixture world on dd.exe and rustyond (hidden desktop).
# -Fixture layers (default): planes, offsets, opacity, a journaled filter.
# -Fixture runtimeicon: a mob overlay and an obj whose icons are run-time Blends.
param(
    [string]$Build = 'fast',
    [string]$BaselineExe,
    [string]$RuntimeExe,
    [ValidateSet('layers', 'runtimeicon', 'visualgraph')]
    [string]$Fixture = 'layers',
    [switch]$CaptureWire
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$serve = Join-Path $repo 'tools/scripts/serve.py'
$seeker = Join-Path $PSScriptRoot 'seeker.ps1'
$fixtures = @{
    layers = @{ Title = 'Layer Test'; Ready = 'LAYERS: login'; Prefix = 'mothgen-layer' }
    runtimeicon = @{ Title = 'Runtime Icon Test'; Ready = 'RUNTIMEICON: login'; Prefix = 'runtimeicon' }
    visualgraph = @{ Title = 'Visual Graph Test'; Ready = 'VISUALGRAPH: ready'; Prefix = 'visualgraph' }
}
$fx = $fixtures[$Fixture]
$dmb = Join-Path $PSScriptRoot "$Fixture.dmb"
$state = Join-Path $env:TEMP 'rustyond-serve'
$output = Join-Path $repo 'logs'
$desktop = 'rustyond-layer-parity'
New-Item -ItemType Directory -Force -Path $output | Out-Null

# Rebuild the fixture when its source is newer than the .dmb (or it is missing).
$dme = Join-Path $PSScriptRoot "$Fixture.dme"
$liveDmi = Join-Path $PSScriptRoot 'live.dmi'
if (-not (Test-Path $liveDmi)) {
    python -I (Join-Path $PSScriptRoot 'make_dmi.py') $liveDmi
    if ($LASTEXITCODE -ne 0) { throw "live.dmi was not written" }
}
if (-not (Test-Path $dmb) -or (Get-Item $dme).LastWriteTime -gt (Get-Item $dmb).LastWriteTime) {
    . (Join-Path $PSScriptRoot '..\byond.ps1')
    $dmExe = Join-Path (Assert-Byond) 'dm.exe'
    & $dmExe $dme | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "$Fixture.dme did not compile" }
}

$runs = @(@{ Port = 26171; Engine = 'dd'; Label = 'dd'; Ready = $fx.Ready })
if ($BaselineExe) {
    $runs += @{ Port = 26172; Engine = 'ours'; Label = 'before'; Ready = 'world burst sent'; Exe = $BaselineExe }
}
$runs += @{ Port = 26173; Engine = 'ours'; Label = 'after'; Ready = 'world burst sent' }
if ($RuntimeExe) { $runs[-1].Exe = $RuntimeExe }

foreach ($run in $runs) {
    $argsForServer = @('start', '--engine', $run.Engine, '--dmb', $dmb,
        '--port', $run.Port, '--build', $Build, '--max-sec', 120, '--wait-sec', 25)
    if ($run.Exe) { $argsForServer += @('--exe', (Resolve-Path $run.Exe).Path) }
    $started = $false
    $relay = $null
    try {
        python -I $serve @argsForServer
        if ($LASTEXITCODE -ne 0) { throw "Server did not start on port $($run.Port)" }
        $started = $true
        $clientPort = $run.Port
        if ($CaptureWire) {
            $clientPort = $run.Port + 10
            $capturePath = Join-Path $output "$($fx.Prefix)-$($run.Label).wire"
            $relay = Start-Process -FilePath python -ArgumentList @('-I',
                (Join-Path $repo 'tools/proxy/wire_relay.py'), $clientPort, $run.Port, $capturePath) `
                -WindowStyle Hidden -PassThru
        }
        & $seeker -Action start -Port $clientPort -Title $fx.Title -Desktop $desktop -WaitSec 25
        $log = Join-Path $state "$($run.Port).err"
        if ($Fixture -eq 'visualgraph' -and $run.Engine -eq 'ours') {
            $log = Join-Path $state "$($run.Port).out"
        }
        $ready = if ($Fixture -eq 'visualgraph') { $fx.Ready } else { $run.Ready }
        & $seeker -Action waitlog -Log $log -Pattern $ready -WaitSec 15 -Desktop $desktop
        # Let the client paint the received map before PrintWindow.
        Start-Sleep -Milliseconds 1100
        $capture = Join-Path $output "$($fx.Prefix)-$($run.Label).png"
        & $seeker -Action shot -Title $fx.Title -Desktop $desktop -Out $capture
        if ($Fixture -eq 'visualgraph') {
            & $seeker -Action waitlog -Log $log -Pattern 'VISUALGRAPH: moved card_in_pda=1' -WaitSec 15 -Desktop $desktop
        } else {
            & $seeker -Action keys -Title $fx.Title -Desktop $desktop -Keys 'right,right,right,right,right,right'
        }
        Start-Sleep -Milliseconds 1100
        & $seeker -Action shot -Title $fx.Title -Desktop $desktop -Out (Join-Path $output "$($fx.Prefix)-$($run.Label)-moved.png")
        if ($Fixture -ne 'visualgraph') {
            & $seeker -Action keys -Title $fx.Title -Desktop $desktop -Keys 'left,left,left,left,left,left'
        }
        Start-Sleep -Milliseconds 1100
        & $seeker -Action shot -Title $fx.Title -Desktop $desktop -Out (Join-Path $output "$($fx.Prefix)-$($run.Label)-returned.png")
    } finally {
        if ($started) {
            try { & $seeker -Action cleanup -Desktop $desktop }
            finally {
                if ($relay -and -not $relay.HasExited) { $relay.Kill(); $relay.WaitForExit() }
                python -I $serve stop --port $run.Port
            }
        }
    }
}

Add-Type -AssemblyName System.Drawing
foreach ($suffix in @('', '-moved', '-returned')) {
    $oracle = [System.Drawing.Bitmap]::new((Join-Path $output "$($fx.Prefix)-dd$suffix.png"))
    $actual = [System.Drawing.Bitmap]::new((Join-Path $output "$($fx.Prefix)-after$suffix.png"))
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
        if ($different) { throw "$Fixture parity$suffix differs at $different map pixels" }
        Write-Host "$Fixture parity$suffix PASS (160000 map pixels)"
    } finally {
        $oracle.Dispose()
        $actual.Dispose()
    }
}
