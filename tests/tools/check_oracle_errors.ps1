$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../probes_diff/oracle_errors.ps1')
$text = "runtime error: first error`r`nproc name: t1 (/proc/t1)`r`ncall stack:`r`nt1()`r`n" +
    "runtime error: Unexpected character at // disabled`r`n17 (character 1)`r`nproc name: t5 (/proc/t5)`r`n"
$errorsByProc = Get-OracleRuntimeErrors $text
if ($errorsByProc.Count -ne 2) { throw 'Expected two independently attributed errors' }
if ($errorsByProc['t1'] -ne 'first error') { throw 'Single-line error changed' }
if ($errorsByProc['t5'] -ne 'Unexpected character at // disabled\n17 (character 1)') { throw 'Multiline error lost or not escaped for TSV' }
if ((Get-OracleRuntimeErrors "no errors").Count -ne 0) { throw 'Invented an error' }
$lf = Get-OracleRuntimeErrors ($text -replace "`r", '')
if ($lf['t5'] -ne $errorsByProc['t5']) { throw 'LF and CRLF differ' }
'PASS: single-line, multiline, attribution, TSV escaping, LF and CRLF'
