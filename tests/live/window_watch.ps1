param(
    # Stop after this many seconds, or earlier when -StopFile appears.
    [int]$Seconds = 120,
    [string]$StopFile,
    [int]$IntervalMs = 50,
    # The desktop to watch: the user's ('Default'), or a test desktop.
    [string]$Desktop = 'Default'
)
# Reports every window that becomes visible on the user's desktop while it runs,
# with its owning process. Run it around a tool to prove the tool never shows
# anything on screen (consoles flashing for a few milliseconds included):
#
#   start:  powershell -File window_watch.ps1 -StopFile $env:TEMP\ww.stop > $env:TEMP\ww.txt
#   ...run the tool...
#   stop:   New-Item $env:TEMP\ww.stop ; read ww.txt (empty "new windows" = clean)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
if (-not ('DesktopDriver' -as [type])) {
    Add-Type -Path (Join-Path $PSScriptRoot 'DesktopDriver.cs') -ReferencedAssemblies System.Drawing
}
$seen = @{}
foreach ($w in [DesktopDriver]::Windows($Desktop)) { if ($w.Visible) { $seen["$($w.Handle)"] = $true } }
"watching desktop $Desktop ($($seen.Count) windows already visible)"
$deadline = (Get-Date).AddSeconds($Seconds)
$found = 0
while ((Get-Date) -lt $deadline -and -not ($StopFile -and (Test-Path -LiteralPath $StopFile))) {
    foreach ($w in [DesktopDriver]::Windows($Desktop)) {
        if (-not $w.Visible -or $seen.ContainsKey("$($w.Handle)")) { continue }
        $seen["$($w.Handle)"] = $true
        $name = try { (Get-Process -Id $w.Pid -ErrorAction Stop).ProcessName } catch { '?' }
        "{0:HH:mm:ss.fff} NEW WINDOW {1} ({2}): {3}" -f (Get-Date), $name, $w.Pid, $w
        $found++
    }
    Start-Sleep -Milliseconds $IntervalMs
}
if ($StopFile) { Remove-Item -LiteralPath $StopFile -ErrorAction SilentlyContinue }
"done: $found new window(s)"
