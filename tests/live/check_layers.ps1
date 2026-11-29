# Pixel-compare a live fixture world on dd.exe and rustyond (hidden desktop).
# -Fixture layers (default): planes, offsets, opacity, a journaled filter.
# -Fixture runtimeicon: a mob overlay and an obj whose icons are run-time Blends.
param(
    [string]$Build = 'fast',
    [string]$BaselineExe,
    [string]$RuntimeExe,
    [ValidateSet('layers', 'runtimeicon', 'visualgraph', 'radial', 'area_transfer')]
    [string]$Fixture = 'layers',
    [switch]$CaptureWire
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$serve = Join-Path $repo 'tools/scripts/serve.py'
$seeker = Join-Path $PSScriptRoot 'seeker.ps1'
$fixtures = @{
    layers = @{ Title = 'Layer Test'; Ready = 'LAYERS: login'; Prefix = 'layers' }
    runtimeicon = @{ Title = 'Runtime Icon Test'; Ready = 'RUNTIMEICON: login'; Prefix = 'runtimeicon' }
    visualgraph = @{ Title = 'Visual Graph Test'; Ready = 'VISUALGRAPH: ready'; Prefix = 'visualgraph' }
    radial = @{ Title = 'Radial Image Vis Test'; Ready = 'RADIAL: ready'; Prefix = 'radial' }
    area_transfer = @{ Title = 'Area Transfer Test'; Ready = 'AREA_TRANSFER: ready'; Prefix = 'area-transfer' }
}
$fx = $fixtures[$Fixture]
# The nested masked underlay may be hidden by other layers at a camera position;
# check its transmitted filter as well as visible map pixels.
if ($Fixture -in @('layers', 'area_transfer')) { $CaptureWire = $true }
# Centre of a solid-colour state in a capture, in window coordinates. The
# fixture's slices have distinct colours, so this finds them without hardcoding
# where the client places an image's vis_contents children.
function Slice-Centre([string]$Image, [int[]]$Rgb) {
    $bmp = [System.Drawing.Bitmap]::FromFile((Resolve-Path $Image).Path)
    try {
        $xs = New-Object 'System.Collections.Generic.List[int]'
        $ys = New-Object 'System.Collections.Generic.List[int]'
        for ($y = 0; $y -lt $bmp.Height; $y++) {
            for ($x = 0; $x -lt $bmp.Width; $x++) {
                $p = $bmp.GetPixel($x, $y)
                if ($p.R -eq $Rgb[0] -and $p.G -eq $Rgb[1] -and $p.B -eq $Rgb[2]) {
                    $xs.Add($x); $ys.Add($y)
                }
            }
        }
        if (-not $xs.Count) { throw "no slice with colour $($Rgb -join ',') in $Image" }
        $minx = [int](($xs | Measure-Object -Minimum).Minimum)
        $maxx = [int](($xs | Measure-Object -Maximum).Maximum)
        $miny = [int](($ys | Measure-Object -Minimum).Minimum)
        $maxy = [int](($ys | Measure-Object -Maximum).Maximum)
        return @([int](($minx + $maxx) / 2), [int](($miny + $maxy) / 2))
    } finally { $bmp.Dispose() }
}
$dmb = Join-Path $PSScriptRoot "$Fixture.dmb"
$state = Join-Path $env:TEMP 'rustyond-serve'
$output = Join-Path $repo 'logs'
$desktop = 'rustyond-layer-parity'
New-Item -ItemType Directory -Force -Path $output | Out-Null

# Rebuild the fixture when its source is newer than the .dmb (or it is missing).
$dme = Join-Path $PSScriptRoot "$Fixture.dme"
$liveDmi = Join-Path $PSScriptRoot 'live.dmi'
$generator = Join-Path $PSScriptRoot 'make_dmi.py'
if (-not (Test-Path $liveDmi) -or (Get-Item $generator).LastWriteTime -gt (Get-Item $liveDmi).LastWriteTime) {
    python -I (Join-Path $PSScriptRoot 'make_dmi.py') $liveDmi
    if ($LASTEXITCODE -ne 0) { throw "live.dmi was not written" }
}
if (-not (Test-Path $dmb) -or (Get-Item $dme).LastWriteTime -gt (Get-Item $dmb).LastWriteTime -or (Get-Item $liveDmi).LastWriteTime -gt (Get-Item $dmb).LastWriteTime) {
    . (Join-Path $PSScriptRoot '..\byond.ps1')
    $dmExe = Join-Path (Assert-Byond) 'dm.exe'
    $compileOutput = @(& $dmExe $dme)
    if ($LASTEXITCODE -ne 0) {
        throw "$Fixture.dme did not compile: $($compileOutput | Select-Object -Last 40 | Out-String)"
    }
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
        if ($Fixture -in @('visualgraph', 'radial', 'area_transfer') -and $run.Engine -eq 'ours') {
            $log = Join-Path $state "$($run.Port).out"
        }
        # These fixtures log their ready line from DM (stdout in ours); the
        # others use the server's world-burst marker (stderr in ours).
        $ready = if ($Fixture -in @('visualgraph', 'radial', 'area_transfer')) { $fx.Ready } else { $run.Ready }
        & $seeker -Action waitlog -Log $log -Pattern $ready -WaitSec 15 -Desktop $desktop
        # Let the client paint the received map before PrintWindow.
        Start-Sleep -Milliseconds 1100
        $capture = Join-Path $output "$($fx.Prefix)-$($run.Label).png"
        & $seeker -Action shot -Title $fx.Title -Desktop $desktop -Out $capture
        if ($Fixture -eq 'visualgraph') {
            & $seeker -Action waitlog -Log $log -Pattern 'VISUALGRAPH: moved card_in_pda=1' -WaitSec 15 -Desktop $desktop
        } elseif ($Fixture -eq 'area_transfer') {
            & $seeker -Action text -Title $fx.Title -Desktop $desktop -Text 'Grow'
            & $seeker -Action waitlog -Log $log -Pattern 'AREA_TRANSFER: grown' -WaitSec 15 -Desktop $desktop
        } else {
            & $seeker -Action keys -Title $fx.Title -Desktop $desktop -Keys 'right,right,right,right,right,right'
        }
        Start-Sleep -Milliseconds 1100
        & $seeker -Action shot -Title $fx.Title -Desktop $desktop -Out (Join-Path $output "$($fx.Prefix)-$($run.Label)-moved.png")
        if ($Fixture -notin @('visualgraph', 'area_transfer')) {
            & $seeker -Action keys -Title $fx.Title -Desktop $desktop -Keys 'left,left,left,left,left,left'
        }
        Start-Sleep -Milliseconds 1100
        $returned = Join-Path $output "$($fx.Prefix)-$($run.Label)-returned.png"
        & $seeker -Action shot -Title $fx.Title -Desktop $desktop -Out $returned
        if ($Fixture -eq 'radial') {
            # Both slices must be hittable. MouseEntered and Click are dispatched
            # from the image's vis_contents refs, not from client.screen.
            $box = Slice-Centre $returned @(40, 90, 220)
            $npc = Slice-Centre $returned @(40, 200, 60)
            & $seeker -Action move -Title $fx.Title -Desktop $desktop -X 20 -Y 40
            Start-Sleep -Milliseconds 250
            & $seeker -Action move -Title $fx.Title -Desktop $desktop -X $npc[0] -Y $npc[1]
            Start-Sleep -Milliseconds 600
            & $seeker -Action click -Title $fx.Title -Desktop $desktop -X $npc[0] -Y $npc[1]
            & $seeker -Action move -Title $fx.Title -Desktop $desktop -X 20 -Y 40
            Start-Sleep -Milliseconds 250
            & $seeker -Action move -Title $fx.Title -Desktop $desktop -X $box[0] -Y $box[1]
            Start-Sleep -Milliseconds 600
            & $seeker -Action click -Title $fx.Title -Desktop $desktop -X $box[0] -Y $box[1]
            Start-Sleep -Milliseconds 800
            $text = Get-Content -LiteralPath $log -Raw
            # Stock DreamSeeker sends MouseEntered only for the first image-vis
            # slice the pointer reaches (it never sends MouseExited for these
            # children), so hover is asserted on npc, the first in the sequence.
            foreach ($want in @('RADIAL: enter npc', 'RADIAL: click npc', 'RADIAL: click box')) {
                if ($text -notlike "*$want*") { throw "$($run.Label): missing '$want' in $log" }
            }
            Write-Host "$Fixture $($run.Label) click/enter PASS"
        }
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
        $colours = [System.Collections.Generic.HashSet[int]]::new()
        # Compare the fixture's map rectangle, excluding window chrome and status.
        for ($y = 31; $y -lt 431; $y++) {
            for ($x = 8; $x -lt 408; $x++) {
                [void]$colours.Add($oracle.GetPixel($x, $y).ToArgb())
                if ($oracle.GetPixel($x, $y).ToArgb() -ne $actual.GetPixel($x, $y).ToArgb()) {
                    $different++
                }
            }
        }
        if ($colours.Count -lt 4) { throw "$Fixture oracle$suffix is blank or incomplete ($($colours.Count) colours); comparison is inconclusive" }
        if ($different) { throw "$Fixture parity$suffix differs at $different map pixels" }
        Write-Host "$Fixture parity$suffix PASS (160000 map pixels)"
    } finally {
        $oracle.Dispose()
        $actual.Dispose()
    }
}
if ($Fixture -eq 'layers') {
    python (Join-Path $PSScriptRoot 'check_overlay_filters.py') (Join-Path $output 'layers-dd.wire') (Join-Path $output 'layers-after.wire')
    if ($LASTEXITCODE -ne 0) { throw 'Nested overlay filter wire comparison failed' }
}

if ($Fixture -eq 'area_transfer') {
    python (Join-Path $PSScriptRoot 'check_area_transfer.py') (Join-Path $output 'area-transfer-dd.wire') (Join-Path $output 'area-transfer-after.wire')
    if ($LASTEXITCODE -ne 0) { throw 'Live area transfer wire comparison failed' }
}
