[CmdletBinding()]
param([switch]$ReuseOracle)

$ErrorActionPreference = 'Stop'
$byond = 'C:\Program Files (x86)\BYOND\bin'
$runtime = (Resolve-Path "$PSScriptRoot\..\..\target\release\byond-dmb.exe").Path
$work = Join-Path "$PSScriptRoot\..\..\logs" ("byond-icon-" + [guid]::NewGuid())
$oracle = Join-Path $work 'oracle'
$ours = Join-Path $work 'ours'
[void][IO.Directory]::CreateDirectory($oracle)
[void][IO.Directory]::CreateDirectory($ours)
$oracle = (Resolve-Path $oracle).Path
$ours = (Resolve-Path $ours).Path
Copy-Item -Path "$PSScriptRoot\icon.dme","$PSScriptRoot\*.png","$PSScriptRoot\*.dmi" -Destination $oracle
Write-Host "Icon probe artifacts in $work"

Push-Location $oracle
try {
    & "$byond\dm.exe" 'icon.dme'
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path 'icon.dmb')) { throw 'Icon probe compilation failed' }
    if ($ReuseOracle) {
        Copy-Item "$PSScriptRoot\oracle_icon.txt" .
    } else {
        . "$PSScriptRoot\..\check_byond_data.ps1"
        Assert-ByondDataFolder
        $daemon = Start-Process "$byond\dd.exe" -ArgumentList 'icon.dmb','-trusted' `
            -WorkingDirectory $oracle -WindowStyle Hidden -PassThru
        try {
            $deadline = (Get-Date).AddSeconds(20)
            do {
                if (Test-Path 'oracle_icon.txt') {
                    $lines = @(Get-Content 'oracle_icon.txt' | Where-Object { $_ })
                    if ($lines.Count -eq 5 -and $lines[-1] -match '^variants=') { break }
                }
                if ($daemon.HasExited -or (Get-Date) -ge $deadline) {
                    throw 'DreamDaemon did not finish the icon probe'
                }
                Start-Sleep -Milliseconds 150
            } while ($true)
        } finally {
            if (-not $daemon.HasExited) { Stop-Process -Id $daemon.Id }
        }
    }
    Copy-Item 'icon.dmb','icon.rsc' $ours
} finally {
    Pop-Location
}

Push-Location $ours
try {
    & $runtime (Join-Path $ours 'icon.dmb') --auto --quiet --exec 0
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path 'oracle_icon.txt')) { throw 'Runtime icon probe failed' }
    $expected = (Get-Content "$oracle\oracle_icon.txt" | Where-Object { $_ }) -join "`n"
    $actual = (Get-Content 'oracle_icon.txt' | Where-Object { $_ }) -join "`n"
    if ($expected -cne $actual) { throw "Icon probe mismatch. Expected:`n$expected`nActual:`n$actual" }
    Write-Host 'PASS: all five icon cases'
} finally {
    Pop-Location
}
