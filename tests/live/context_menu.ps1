param([string]$Desktop = 'rustyond-context', [string]$Title = 'Context Menu Test', [switch]$Shift, [string]$Out = '')
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -Path (Join-Path $PSScriptRoot 'DesktopDriver.cs') -ReferencedAssemblies System.Drawing
$window = [DesktopDriver]::Windows($Desktop) | Where-Object { $_.Title -eq $Title } | Select-Object -First 1
if (-not $window) { throw "No test window on $Desktop" }
$children = @([DesktopDriver]::Children($window.Handle) | Where-Object { $_.Visible })
$children | ForEach-Object { $_.ToString() }
$pane = $children | Where-Object { $_.Class -eq 'Static' } | Select-Object -First 1
if (-not $pane) { throw 'No map Static child; inspect the window inventory' }
[DesktopDriver]::RightClick($pane.Handle, 200, 200, $Shift.IsPresent)
$deadline = [DateTime]::UtcNow.AddSeconds(5)
do {
    $menus = @([DesktopDriver]::Windows($Desktop) | Where-Object { $_.Pid -eq $window.Pid -and $_.Class -eq '#32768' -and $_.Visible })
    if ($menus.Count) { break }
    Start-Sleep -Milliseconds 100
} while ([DateTime]::UtcNow -lt $deadline)
if (-not $menus.Count) { throw 'No context popup appeared' }
foreach ($menu in $menus) {
    if ($Out) { [DesktopDriver]::Capture($menu.Handle, [IO.Path]::GetFullPath($Out), 2) }
}
[DesktopDriver]::Key($pane.Handle, 0x1B)
