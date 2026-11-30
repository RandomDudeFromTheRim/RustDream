$ErrorActionPreference = 'Stop'
$parseErrors = $null
$tokens = $null
$harness = Join-Path $PSScriptRoot 'run_diff.ps1'
$ast = [System.Management.Automation.Language.Parser]::ParseFile($harness, [ref]$tokens, [ref]$parseErrors)
if ($parseErrors.Count) { throw ($parseErrors | Out-String) }
$oracle = $ast.Find({ param($node)
    $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Invoke-Oracle'
}, $true)
if (-not $oracle) { throw 'Invoke-Oracle was not found' }

$OfflineOracle = $true
$name = 'offline-guard-selftest'
$dir = $env:TEMP
$script:launched = $false
function Start-Process {
    $script:launched = $true
    throw 'Offline guard attempted to start a process'
}
function Remove-Item { throw 'Offline guard attempted to remove oracle output' }
try {
    & $oracle.Body.GetScriptBlock()
    throw 'Missing oracle was not rejected'
} catch {
    if ($_.Exception.Message -notlike 'OfflineOracle:*DreamDaemon was not started.*') { throw }
}
if ($script:launched) { throw 'Offline guard launched a process' }
Write-Output 'PASS: missing cached oracle is rejected before process launch or output deletion'
