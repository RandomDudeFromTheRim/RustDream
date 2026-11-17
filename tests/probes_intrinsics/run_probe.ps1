param(
  [Parameter(Mandatory=$true)][string]$Probe,   # directory name under this script's dir, e.g. p_lists
  [string]$Dme = "p.dme",
  [string]$Dmb = "p.dmb",
  [string]$OracleOut = "oracle.txt",
  [string]$RunProc = "/proc/probe",
  [int]$OracleWaitSec = 7
)
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$exe = "$root\target\release\byond-dmb.exe"
$dm  = 'C:\Program Files (x86)\BYOND\bin\dm.exe'
$dd  = 'C:\Program Files (x86)\BYOND\bin\dd.exe'
$dir = Join-Path (Split-Path -Parent $MyInvocation.MyCommand.Path) $Probe
if (!(Test-Path $dir)) { throw "no probe dir $dir" }

Push-Location $dir
try {
  # ---- compile ----
  if (Test-Path $Dmb) { Remove-Item $Dmb -Force }
  $c = & $dm $Dme 2>&1
  $cex = $LASTEXITCODE
  Write-Output "COMPILE exit=$cex"
  $c | Where-Object { $_ -match 'error|warning' } | Select-Object -First 10 | ForEach-Object { Write-Output "  $_" }
  if (!(Test-Path $Dmb)) { Write-Output "NO DMB PRODUCED"; return }

  # ---- oracle ----
  if (Test-Path $OracleOut) { Remove-Item $OracleOut -Force }
  $so = Join-Path $dir 'dd.out.log'
  $se = Join-Path $dir 'dd.err.log'
  $p = Start-Process -FilePath $dd -ArgumentList @("`"$Dmb`"", '-trusted') -WorkingDirectory $dir -PassThru -RedirectStandardOutput $so -RedirectStandardError $se
  Start-Sleep -Seconds $OracleWaitSec
  if (!$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Milliseconds 300
  Write-Output "ORACLE:"
  if (Test-Path $OracleOut) { Get-Content $OracleOut -Raw | ForEach-Object { Write-Output $_ } } else { Write-Output "  (no oracle file)"; Get-Content $so -ErrorAction SilentlyContinue | Select-Object -First 8 | ForEach-Object { Write-Output "  out: $_" }; Get-Content $se -ErrorAction SilentlyContinue | Select-Object -First 8 | ForEach-Object { Write-Output "  stderr: $_" } }

  # ---- ours ----
  $auto = & $exe "$dir\$Dmb" --auto 2>&1
  $line = $auto | Select-String -Pattern 'path=' | Where-Object { $_.Line -match "path=$([regex]::Escape($RunProc)) " } | Select-Object -First 1
  if (!$line) { Write-Output "OURS: could not find $RunProc in proc table"; $auto | Select-Object -Skip 24 -First 10 | ForEach-Object { Write-Output "  $_" }; return }
  $idx = if ($line.Line -match 'proc\[(\d+)\]') { $Matches[1] } else { $null }
  Write-Output "OURS (proc index $idx):"
  $o = @(& $exe "$dir\$Dmb" --auto --quiet --exec $idx 2>&1)
  $start = 0
  for ($k = 0; $k -lt $o.Count; $k++) { if ($o[$k] -match '^EXEC ') { $start = $k; break } }
  $o[$start..($o.Count-1)] | ForEach-Object { Write-Output $_ }
} finally {
  Pop-Location
}
