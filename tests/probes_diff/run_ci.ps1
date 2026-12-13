#requires -Version 7.0

param(
    [ValidateSet('smoke', 'full')][string]$Suite = 'smoke',
    [string]$RuntimePath,
    [ValidateRange(1, 16)][int]$Jobs = 4
)

$ErrorActionPreference = 'Stop'
# Dream Maker prints its version/usage and returns 1 when called with no arguments.
$PSNativeCommandUseErrorActionPreference = $false
. (Join-Path $PSScriptRoot '..\byond.ps1')
$bin = Get-ByondBin
$dm = Join-Path $bin 'dm.exe'
if (-not (Test-Path -LiteralPath $dm -PathType Leaf)) { throw "Missing pinned BYOND compiler: $dm" }
$banner = @(& $dm 2>&1 | ForEach-Object { "$_" }) -join [Environment]::NewLine
if ($banner -notmatch "(?m)^DM compiler version $([regex]::Escape($ExpectedByondVersion))\s*$") {
    throw "BYOND $ExpectedByondVersion is required for CI; compiler says: $banner"
}

# Minimums prevent truncated results or removed cases from making the job green.
# Additional cases in these probes are picked up automatically.
$minimum = [ordered]@{
    alistops = 16
    alistresize = 6
    appearance_lifetime = 11
    corevalues = 22
    fileasset = 1
    ignite = 3
    isbanned = 5
    jsonencode = 11
    listmodel = 6
    listreplace = 3
    namearglist = 3
    pixloc = 4
    profiledirect = 2
    regexnext = 3
    regexrepl = 8
    resleeproots = 2
}
$probeDirs = @(Get-ChildItem -LiteralPath $PSScriptRoot -Directory | Where-Object {
    Test-Path -LiteralPath (Join-Path $_.FullName "$($_.Name).dme") -PathType Leaf
})
$expected = if ($Suite -eq 'smoke') { @($minimum.Keys) } else { @($probeDirs.Name) }
if (-not $expected) { throw 'No BYOND parity probes selected' }
$path = Join-Path $PSScriptRoot 'results.tsv'
if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
$arguments = @{ Jobs = $Jobs; Quiet = $true }
if ($RuntimePath) { $arguments.RuntimePath = $RuntimePath }
if ($Suite -eq 'smoke') { $arguments.Probe = @($expected) }
& (Join-Path $PSScriptRoot 'run_diff.ps1') @arguments
$harnessExit = $LASTEXITCODE
if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw 'The BYOND harness did not produce results' }
# Only the first three TSV fields are structural; rendered values can contain tabs or quotes.
$rows = @(Get-Content -LiteralPath $path | Select-Object -Skip 1 | ForEach-Object {
    $parts = $_ -split [char]9, 4
    if ($parts.Count -lt 3) { throw 'Malformed BYOND result row' }
    [pscustomobject]@{ Probe = $parts[0]; Check = $parts[1]; Status = $parts[2] }
})
$problems = [System.Collections.Generic.List[string]]::new()
$passes = @($rows | Where-Object Status -in @('PASS', 'PASS_NUM'))
foreach ($name in $expected) {
    $cases = @($rows | Where-Object Probe -eq $name)
    if (-not $cases) { $problems.Add("$name has no result rows") }
    if ($Suite -eq 'smoke') {
        $count = @($passes | Where-Object Probe -eq $name | Select-Object -ExpandProperty Check -Unique).Count
        if ($count -lt $minimum[$name]) { $problems.Add("$name has $count passes, expected at least $($minimum[$name])") }
    }
}
$allowed = @('PASS', 'PASS_NUM')
if ($Suite -eq 'full') { $allowed += 'ORACLE_ERR', 'DRIVER' }
foreach ($row in $rows) {
    if ($row.Probe -notin $expected -or $row.Status -notin $allowed) {
        $problems.Add("$($row.Probe) $($row.Check): $($row.Status)")
    }
}
if (-not $passes) { $problems.Add('No comparisons passed') }
if ($harnessExit -ne 0) { $problems.Add("Harness exit code: $harnessExit") }

$summary = @(
    "### Stock BYOND $ExpectedByondVersion ($Suite)"
    ''
    "$($passes.Count) passed across $($expected.Count) selected probes."
    ''
    '| Status | Cases |'
    '| --- | ---: |'
)
$summary += @($rows | Group-Object Status | Sort-Object Name | ForEach-Object { "| $($_.Name) | $($_.Count) |" })
$summary | Write-Host
if ($env:GITHUB_STEP_SUMMARY) { $summary | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY }
if ($problems.Count) { throw ('BYOND parity CI failed: ' + ($problems -join '; ')) }
