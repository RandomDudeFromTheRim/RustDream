# cargo for Windows PowerShell 5.1: `.\tools\cargo.ps1 build --profile fast`
#
# PowerShell 5.1 turns anything a native program writes to stderr into error
# records, so a successful cargo run (which prints its progress on stderr)
# reports failure. This runs cargo with stderr passed through as plain text and
# exits with cargo's real exit code.
$ErrorActionPreference = 'Continue'
& cargo @args 2>&1 | ForEach-Object { if ($_ -is [System.Management.Automation.ErrorRecord]) { $_.ToString() } else { $_ } }
exit $LASTEXITCODE
