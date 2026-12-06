param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Dmb,
    [int]$Seconds = 120,
    [int]$Ticks = 100000,
    [string]$Out = "$env:TEMP\timed_serve",
    [switch]$Profile
)
# Headless serve of a dmb for a fixed wall time; no window. Prints the tail of the log.
New-Item -ItemType Directory -Force $Out | Out-Null
$env:RUSTYOND_PROFILE_EVERY = "30"
if ($Profile) { $env:RUSTYOND_PROFILE_PROCS = "1" } else { Remove-Item Env:RUSTYOND_PROFILE_PROCS -ErrorAction SilentlyContinue }
$dir = Split-Path $Dmb
$p = Start-Process -FilePath $Exe -WorkingDirectory $dir -WindowStyle Hidden -PassThru `
    -ArgumentList @((Split-Path $Dmb -Leaf), "--auto", "--boot", "--quiet", "--serve", "$Ticks") `
    -RedirectStandardOutput "$Out\stdout.txt" -RedirectStandardError "$Out\stderr.txt"
Start-Sleep -Seconds $Seconds
if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
Write-Host "stdout: $Out\stdout.txt"
