param(
    [string]$Desktop = 'rustyond-live',
    [string]$Title = 'Live Test',
    [int]$X1 = 200,
    [int]$Y1 = 200,
    [int]$X2 = 280,
    [int]$Y2 = 200
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
if (-not ('DesktopDriver' -as [type])) {
    Add-Type -Path (Join-Path $PSScriptRoot 'DesktopDriver.cs') -ReferencedAssemblies System.Drawing
}
$window = [DesktopDriver]::Windows($Desktop) | Where-Object { $_.Title -like "*$Title*" } | Select-Object -First 1
if (-not $window) { throw "No '$Title' window on $Desktop" }
$pane = [DesktopDriver]::Children($window.Handle) |
    Where-Object { $_.Visible -and $_.Class -eq 'Static' } |
    Sort-Object { -(($_.Rect.Right - $_.Rect.Left) * ($_.Rect.Bottom - $_.Rect.Top)) } |
    Select-Object -First 1
if (-not $pane) { throw "No map pane in '$($window.Title)'" }
"dragging in pane $($pane.Handle) from $X1,$Y1 to $X2,$Y2"
[DesktopDriver]::LeftDrag($pane.Handle, $X1, $Y1, $X2, $Y2)
Start-Sleep -Milliseconds 500
"dragged"
