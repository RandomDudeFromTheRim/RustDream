function Get-OracleRuntimeErrors([string]$Text) {
    $errorsByProc = @{}
    foreach ($match in [regex]::Matches($Text, '(?m)^runtime error: ([\s\S]*?)\r?\n(?:\r?\n)*proc name: ([A-Za-z_][A-Za-z0-9_]*)')) {
        $errorsByProc[$match.Groups[2].Value.ToLowerInvariant()] =
            $match.Groups[1].Value.Trim() -replace '\r?\n', '\n'
    }
    return $errorsByProc
}
