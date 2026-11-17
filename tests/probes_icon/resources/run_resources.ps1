[CmdletBinding(DefaultParameterSetName = 'Live')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Live')][string]$RustGDll,
    [Parameter(Mandatory, ParameterSetName = 'Cached')][switch]$ReuseOracle
)

$ErrorActionPreference = 'Stop'
$byond = 'C:\Program Files (x86)\BYOND\bin'
$runtime = (Resolve-Path "$PSScriptRoot\..\..\..\target\release\byond-dmb.exe").Path
$work = Join-Path "$PSScriptRoot\..\..\..\logs" ("byond-resources-" + [guid]::NewGuid())
[void][IO.Directory]::CreateDirectory($work)
$work = (Resolve-Path $work).Path
Copy-Item -Path "$PSScriptRoot\resource.dme", "$PSScriptRoot\fixture.json", "$PSScriptRoot\..\base.png" -Destination $work
if (-not $ReuseOracle) {
    Copy-Item -LiteralPath $RustGDll -Destination (Join-Path $work 'rust_g.dll')
    . "$PSScriptRoot\..\..\check_byond_data.ps1"
    Assert-ByondDataFolder
}
Write-Host "Resource probe artifacts in $work"

Push-Location $work
try {
    & "$byond\dm.exe" 'resource.dme'
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path 'resource.dmb')) { throw 'Resource probe compilation failed' }
    $expectedPath = "$PSScriptRoot\oracle_resource.txt"
    if (-not $ReuseOracle) {
        $daemon = Start-Process "$byond\dd.exe" -ArgumentList 'resource.dmb','-trusted' -WorkingDirectory $work -WindowStyle Hidden -PassThru
        try {
            $deadline = (Get-Date).AddSeconds(20)
            while (-not (Test-Path 'result.txt')) {
                if ($daemon.HasExited -or (Get-Date) -ge $deadline) { throw 'DreamDaemon did not finish the resource probe' }
                Start-Sleep -Milliseconds 150
            }
        } finally {
            if (-not $daemon.HasExited) { Stop-Process -Id $daemon.Id }
        }
        Move-Item -LiteralPath 'result.txt' -Destination 'oracle_resource.txt'
        $expectedPath = 'oracle_resource.txt'
        Remove-Item -LiteralPath (Join-Path $work 'created\copied.json')
        Remove-Item -LiteralPath (Join-Path $work 'created')
    }
    & $runtime (Join-Path $work 'resource.dmb') --auto --quiet --exec 0
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path 'result.txt')) { throw 'Runtime resource probe failed' }
    $expected = (Get-Content -Raw $expectedPath).TrimEnd()
    $actual = (Get-Content -Raw 'result.txt').TrimEnd()
    if ($expected -cne $actual) { throw "Resource mismatch. Expected [$expected], got [$actual]" }
    Write-Host "PASS: $actual"
} finally {
    Pop-Location
}
