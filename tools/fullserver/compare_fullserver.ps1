[CmdletBinding()]
param(
    # Defaults follow AGENTS.md: the /tg/station checkout beside this repository,
    # BYOND from BYOND_BIN (or its default install), and output under %TEMP%.
    [string]$Dmb,
    [string]$OutRoot,
    [string]$DdBin,
    [string]$RustBin,
    [string]$WorkDir,
    [int]$DdPort = 25567,
    [int]$RustPort = 25568,
    [int]$DdTimeoutSec = 420,
    [int]$RustTimeoutSec = 1500,
    [int]$UntilMc = 3000,
    [int]$ServeTicks = 600,
    [int]$BootWallLimit = 1200,
    [switch]$SkipDd,
    [switch]$SkipRust,
    [string[]]$ExtraRustLog = @(),
    [string[]]$ExtraDdLog = @(),
    [switch]$NormalizeOnly
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
. (Join-Path $root 'tests\byond.ps1')
if (-not $Dmb) { $Dmb = Join-Path (Get-SiblingRepo 'tgstation') 'tgstation.dmb' }
if (-not $OutRoot) { $OutRoot = Join-Path ([IO.Path]::GetTempPath()) 'rustyond-fullserver' }
if (-not $DdBin) { $DdBin = Join-Path (Get-ByondBin) 'dd.exe' }
if (-not $RustBin) { $RustBin = Join-Path $root 'target\release\byond-dmb.exe' }
if (-not $WorkDir) { $WorkDir = Split-Path -Parent (Resolve-Path -LiteralPath $Dmb).Path }
$WorkDir = [IO.Path]::GetFullPath($WorkDir).TrimEnd('\', '/')
if (-not (Test-Path -LiteralPath $Dmb)) { throw "DMB not found: $Dmb" }
if (-not (Test-Path -LiteralPath $DdBin) -and -not $SkipDd) { throw "dd.exe not found: $DdBin" }
if (-not (Test-Path -LiteralPath $RustBin) -and -not $SkipRust) { throw "byond-dmb.exe not found: $RustBin" }

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$runDir = Join-Path $OutRoot "run-$stamp"
$dirs = @('dd', 'rust', 'report')
foreach ($name in $dirs) { New-Item -ItemType Directory -Force -Path (Join-Path $runDir $name) | Out-Null }
Write-Host "FULLSERVER_RUN=$runDir"

function Assert-PortFree([int]$Port) {
    $listener = Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue
    if ($listener) {
        throw "port $Port is already listening (PID $($listener.OwningProcess -join ',')); choose another port"
    }
}

function Invoke-Engine {
    param(
        [string]$Name,
        [string]$Exe,
        [string[]]$EngineArgs,
        [string]$OutFile,
        [string]$ErrFile,
        [int]$TimeoutSec
    )
    Assert-PortFree $(if ($Name -eq 'dd') { $DdPort } else { $RustPort })
    $command = "$Exe " + ($EngineArgs -join ' ')
    $psi = [Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $Exe
    $psi.WorkingDirectory = $WorkDir
    $psi.Arguments = ($EngineArgs -join ' ')
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $psi
    $started = Get-Date
    [void]$process.Start()
    # Drain both pipes while the engine runs; a full stderr buffer stalls dd.exe.
    $stdoutTask = $process.StandardOutput.ReadToEndAsync()
    $stderrTask = $process.StandardError.ReadToEndAsync()
    $deadline = $started.AddSeconds($TimeoutSec)
    $timedOut = $false
    while (-not $process.HasExited -and (Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
    }
    if (-not $process.HasExited) {
        $timedOut = $true
        $process.Kill()
    }
    $process.WaitForExit()
    $ended = Get-Date
    $utf8 = [Text.UTF8Encoding]::new($false)
    [IO.File]::WriteAllText($OutFile, $stdoutTask.Result, $utf8)
    [IO.File]::WriteAllText($ErrFile, $stderrTask.Result, $utf8)
    $exitCode = $process.ExitCode
    $meta = [ordered]@{
        name        = $Name
        command     = $command
        pid         = $process.Id
        started_utc = $started.ToUniversalTime().ToString('o')
        ended_utc   = $ended.ToUniversalTime().ToString('o')
        wall_s      = [Math]::Round(($ended - $started).TotalSeconds, 3)
        timeout_s   = $TimeoutSec
        timed_out   = $timedOut
        exit_code   = $exitCode
    }
    $metaFile = Join-Path (Split-Path -Parent $OutFile) 'meta.json'
    $meta | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $metaFile -Encoding utf8
    Write-Host ("  {0}: exit={1} wall={2}s timeout={3}" -f $Name, $exitCode, $meta.wall_s, $timedOut)
    return $meta
}

function Copy-RecentLogs {
    param([string]$Destination, [datetime]$Since)
    $logRoot = Join-Path $WorkDir 'data\logs'
    if (-not (Test-Path -LiteralPath $logRoot)) { return 0 }
    New-Item -ItemType Directory -Force -Path $Destination | Out-Null
    $count = 0
    Get-ChildItem -LiteralPath $logRoot -Recurse -File -ErrorAction SilentlyContinue |
        Where-Object { $_.LastWriteTime -ge $Since.AddSeconds(-3) } |
        ForEach-Object {
            $relative = $_.FullName.Substring($WorkDir.Length).TrimStart('\', '/')
            $target = Join-Path $Destination $relative
            $targetDir = Split-Path -Parent $target
            New-Item -ItemType Directory -Force -Path $targetDir | Out-Null
            Copy-Item -LiteralPath $_.FullName -Destination $target -Force
            $count++
        }
    return $count
}

$ddMeta = $null
$rustMeta = $null
if ($NormalizeOnly) {
    Write-Host 'NORMALIZE-ONLY (no engines started)'
} else {
    if (-not $SkipDd) {
        Write-Host 'RUN dd.exe (headless oracle)'
        $ddOut = Join-Path $runDir 'dd\stdout.txt'
        $ddErr = Join-Path $runDir 'dd\stderr.txt'
        $ddArgs = @("`"$Dmb`"", "$DdPort", '-trusted', '-invisible', '-logself', '-quiet', '-map-threads', '1')
        $ddStart = Get-Date
        $ddMeta = Invoke-Engine -Name 'dd' -Exe $DdBin -EngineArgs $ddArgs -OutFile $ddOut -ErrFile $ddErr -TimeoutSec $DdTimeoutSec
        $ddLogs = Copy-RecentLogs -Destination (Join-Path $runDir 'dd\tg_logs') -Since $ddStart
        $ddMeta.log_files = $ddLogs
        $ddMeta | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $runDir 'dd\meta.json') -Encoding utf8
        Write-Host "  harvested $ddLogs TG log file(s)"
    }

    if (-not $SkipRust) {
        Write-Host 'RUN rustyond (headless parity)'
        $rustOut = Join-Path $runDir 'rust\stdout.txt'
        $rustErr = Join-Path $runDir 'rust\stderr.txt'
        $rustArgs = @(
            "`"$Dmb`"", '--auto', '--boot', '--until-mc', "$UntilMc", '--serve', "$ServeTicks",
            '--quiet', '--boot-wall-limit', "$BootWallLimit", '--error-sites',
            '--listen', "127.0.0.1:$RustPort"
        )
        $rustStart = Get-Date
        $rustMeta = Invoke-Engine -Name 'rust' -Exe $RustBin -EngineArgs $rustArgs -OutFile $rustOut -ErrFile $rustErr -TimeoutSec $RustTimeoutSec
        $rustLogs = Copy-RecentLogs -Destination (Join-Path $runDir 'rust\tg_logs') -Since $rustStart
        $rustMeta.log_files = $rustLogs
        $rustMeta | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $runDir 'rust\meta.json') -Encoding utf8
        Write-Host "  harvested $rustLogs TG log file(s)"
    }
}

$normalizer = Join-Path $PSScriptRoot 'normalize_errors.py'
$rustFiles = @(
    (Join-Path $runDir 'rust\stdout.txt'),
    (Join-Path $runDir 'rust\stderr.txt')
)
$ddFiles = @(
    (Join-Path $runDir 'dd\stdout.txt'),
    (Join-Path $runDir 'dd\stderr.txt')
)
foreach ($engine in @('rust', 'dd')) {
    $logDir = Join-Path $runDir "$engine\tg_logs"
    if (Test-Path -LiteralPath $logDir) {
        $target = if ($engine -eq 'rust') { $rustFiles } else { $ddFiles }
        foreach ($file in (Get-ChildItem -LiteralPath $logDir -Recurse -File -ErrorAction SilentlyContinue)) {
            $target += $file.FullName
        }
        if ($engine -eq 'rust') { $rustFiles = $target } else { $ddFiles = $target }
    }
}
# -File passes comma-separated array values as one string on PowerShell 5.1.
$rustFiles += @($ExtraRustLog | ForEach-Object { $_ -split ',' } | Where-Object { $_ -and (Test-Path -LiteralPath $_) })
$ddFiles += @($ExtraDdLog | ForEach-Object { $_ -split ',' } | Where-Object { $_ -and (Test-Path -LiteralPath $_) })
$rustFiles = @($rustFiles | Where-Object { Test-Path -LiteralPath $_ })
$ddFiles = @($ddFiles | Where-Object { Test-Path -LiteralPath $_ })
python $normalizer --rust $rustFiles --dd $ddFiles --out (Join-Path $runDir 'report')
if ($LASTEXITCODE -ne 0) { throw "error normalization failed ($LASTEXITCODE)" }

$cadence = @()
foreach ($meta in @($ddMeta, $rustMeta)) {
    if ($null -eq $meta) { continue }
    $cadence += [pscustomobject]@{
        engine = $meta.name
        label  = 'process wall'
        value_s = $meta.wall_s
        source = 'meta.json'
        line   = "exit=$($meta.exit_code) timed_out=$($meta.timed_out) timeout_s=$($meta.timeout_s)"
    }
}
$cadencePath = Join-Path $runDir 'report\cadence_process.tsv'
$lines = @("engine`tlabel`tvalue_s`tsource`tline")
foreach ($row in $cadence) {
    $lines += (@($row.engine, $row.label, $row.value_s, $row.source, $row.line) -join "`t")
}
$lines | Set-Content -LiteralPath $cadencePath -Encoding utf8

$report = Join-Path $runDir 'report'
Write-Host "FULLSERVER_REPORT=$report"
Write-Host ("FULLSERVER_DONE dd_exit={0} rust_exit={1}" -f $(if ($ddMeta) { $ddMeta.exit_code } else { 'skip' }), $(if ($rustMeta) { $rustMeta.exit_code } else { 'skip' }))
