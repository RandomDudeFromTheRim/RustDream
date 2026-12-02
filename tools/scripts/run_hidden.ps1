<# Run a PowerShell test script and its children on the never-shown test desktop. #>
param(
    [string]$Script,
    [hashtable]$Parameters = @{},
    [string]$Log,
    [string]$Desktop = 'RustDreamChecks',
    [switch]$Child,
    [string]$Spec,
    [switch]$HostJob
)
$ErrorActionPreference = 'Stop'
if ($HostJob) {
    $job = Get-Content -LiteralPath $Spec -Raw | ConvertFrom-Json
    $repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
    Add-Type -AssemblyName System.Drawing
    Add-Type -Path (Join-Path $repo 'tests/live/DesktopDriver.cs') -ReferencedAssemblies System.Drawing
    $command = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -Child -Spec `"$Spec`""
    $childPid = [DesktopDriver]::Launch($job.desktop, $command, $job.cwd)
    try {
        $process = Get-Process -Id $childPid -ErrorAction Stop
        $process.WaitForExit()
    } catch {
        if (-not (Test-Path -LiteralPath $job.result)) { throw }
    }
    if (-not (Test-Path -LiteralPath $job.result)) { throw "Hidden script exited without a result; inspect $($job.log)" }
    exit ([int](Get-Content -LiteralPath $job.result -Raw))
}
if ($Child) {
    $job = Get-Content -LiteralPath $Spec -Raw | ConvertFrom-Json
    $code = 1
    try {
        Set-Location -LiteralPath $job.cwd
        $scriptParameters = @{}
        foreach ($property in $job.parameters.PSObject.Properties) {
            $scriptParameters[$property.Name] = $property.Value
        }
        $global:LASTEXITCODE = 0
        & $job.script @scriptParameters *> $job.log
        $succeeded = $?
        $code = if ($succeeded) { $LASTEXITCODE } else { 1 }
    } catch {
        $_ | Out-File -LiteralPath $job.log -Append
    } finally {
        [IO.File]::WriteAllText($job.result, [string]$code)
    }
    exit $code
}
if (-not $Script) { throw 'Specify -Script and optional -Parameters hashtable.' }
$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$logs = Join-Path $repo 'logs'
[IO.Directory]::CreateDirectory($logs) | Out-Null
$key = [Guid]::NewGuid().ToString('N')
$specPath = Join-Path $logs "hidden-$key.json"
$resultPath = Join-Path $logs "hidden-$key.exit"
if (-not $Log) { $Log = Join-Path $logs "hidden-$key.log" }
$logPath = [IO.Path]::GetFullPath($Log)
[IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($logPath)) | Out-Null
$job = @{
    script = (Resolve-Path -LiteralPath $Script).Path
    parameters = $Parameters
    cwd = (Get-Location).Path
    log = $logPath
    result = $resultPath
    desktop = $Desktop
}
try {
    $job | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $specPath -Encoding UTF8
    & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File $PSCommandPath -HostJob -Spec $specPath
    $code = $LASTEXITCODE
    Write-Output "Hidden script exit=$code log=$logPath"
} finally {
    # These are the two exact GUID-named files this invocation created.
    Remove-Item -LiteralPath $specPath, $resultPath -Force -ErrorAction SilentlyContinue
}
exit $code
