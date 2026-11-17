param(
    [Parameter(Mandatory=$true)][string]$Game,
    [Parameter(Mandatory=$true)][string]$Runtime,
    [Parameter(Mandatory=$true)][string]$Output
)

$ErrorActionPreference = 'Stop'
$gamePath = (Resolve-Path -LiteralPath $Game).Path
$runtimePath = (Resolve-Path -LiteralPath $Runtime).Path
$directory = (New-Item -ItemType Directory -Path $Output).FullName
$scratch = Join-Path $directory 'fixture'
New-Item -ItemType Directory "$scratch/_rustyond_map_audit","$scratch/_maps/voidcrew/ships" | Out-Null
Copy-Item -LiteralPath "$gamePath/_rustyond_map_audit.dmb","$gamePath/_rustyond_map_audit.rsc" -Destination $scratch
Copy-Item -LiteralPath "$gamePath/_rustyond_map_audit/tiny.dmm" -Destination "$scratch/_rustyond_map_audit"
Copy-Item -LiteralPath "$gamePath/_maps/voidcrew/ships/ship_nanobead.dmm" -Destination "$scratch/_maps/voidcrew/ships"
Copy-Item -LiteralPath "$gamePath/strings" -Recurse -Destination $scratch

Push-Location $scratch
try {
    $result = 'rustyond-map-audit.jsonl'
    $dd = Start-Process 'C:/Program Files (x86)/BYOND/bin/dd.exe' -ArgumentList '_rustyond_map_audit.dmb -trusted -invisible' `
        -WorkingDirectory $scratch -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput "$directory/dd.out.log" -RedirectStandardError "$directory/dd.err.log"
    try {
        $deadline = (Get-Date).AddSeconds(90)
        while (!$dd.HasExited -and (Get-Date) -lt $deadline) {
            if ((Test-Path -LiteralPath $result) -and (Select-String -Path $result -SimpleMatch '"stage":"done"' -Quiet)) {
                break
            }
            Start-Sleep -Milliseconds 500
        }
    } finally {
        if (!$dd.HasExited) { Stop-Process -Id $dd.Id }
    }
    if (Test-Path -LiteralPath $result) { Move-Item -LiteralPath $result -Destination "$directory/dd.jsonl" }

    & $runtimePath "$scratch/_rustyond_map_audit.dmb" --auto --boot --serve 60 --quiet --boot-audit `
        --boot-progress --boot-max-rss-mib 2048 --boot-wall-limit 120 1> "$directory/rust.out.log" 2> "$directory/rust.err.log"
    $LASTEXITCODE | Set-Content "$directory/rust.exit.txt"
    if (Test-Path -LiteralPath $result) { Move-Item -LiteralPath $result -Destination "$directory/rust.jsonl" }
} finally {
    Pop-Location
}
