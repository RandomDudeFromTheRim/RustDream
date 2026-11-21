param(
    [Parameter(Mandatory)][ValidateSet('start', 'waitlog', 'shot', 'keys', 'text', 'stop', 'list', 'close')][string]$Action,
    [int]$Port,
    [int]$ProcId,
    [string]$Out,
    [string[]]$Keys = @(),
    [int]$HoldMs = 120,
    [string]$Title = 'Live Test',
    [string]$Text = '',
    # start / waitlog: how long to wait (server port, game window, log line).
    [int]$WaitSec = 60,
    # waitlog: wait until this file has a line matching -Pattern.
    [string]$Log,
    [string]$Pattern
)
# Drive a stock DreamSeeker for the live smoke test: start it against a port,
# screenshot its main window, send key presses to it, close it. `start` waits
# until the server accepts connections and the game window (-Title) is up, so
# callers need no sleeps.
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class W {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr p);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern IntPtr PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public delegate bool EnumProc(IntPtr h, IntPtr p);
}
"@
[void][W]::SetProcessDPIAware()

function Get-Windows([int]$procId) {
    $found = New-Object System.Collections.ArrayList
    $cb = [W+EnumProc] {
        param($h, $p)
        $owner = [uint32]0
        [void][W]::GetWindowThreadProcessId($h, [ref]$owner)
        if ($owner -eq $procId -and [W]::IsWindowVisible($h)) {
            $r = New-Object W+RECT
            [void][W]::GetWindowRect($h, [ref]$r)
            $sb = New-Object System.Text.StringBuilder 256
            [void][W]::GetWindowText($h, $sb, 256)
            [void]$found.Add([pscustomobject]@{ Handle = $h; Title = $sb.ToString(); W = $r.R - $r.L; H = $r.B - $r.T; Rect = $r })
        }
        return $true
    }
    [void][W]::EnumWindows($cb, [IntPtr]::Zero)
    return $found
}

function Main-Window([int]$procId) {
    # DreamSeeker hands a new connection to an already-running instance, so the
    # launched pid may own no window. Fall back to any dreamseeker window titled
    # like the world.
    $own = Get-Windows $procId | Where-Object { $_.Title -and $_.Title -ne 'BYOND' } |
        Sort-Object { $_.W * $_.H } -Descending | Select-Object -First 1
    if ($own) { return $own }
    foreach ($p in Get-Process dreamseeker -ErrorAction SilentlyContinue) {
        $w = Get-Windows $p.Id | Where-Object { $_.Title -like "$Title*" } | Select-Object -First 1
        if ($w) { return $w }
    }
}

$seeker = Join-Path $(if ($env:BYOND_BIN) { $env:BYOND_BIN } else { 'C:\Program Files (x86)\BYOND\bin' }) 'dreamseeker.exe'
switch ($Action) {
    'start' {
        $deadline = (Get-Date).AddSeconds($WaitSec)
        $listening = $false
        while (-not $listening -and (Get-Date) -lt $deadline) {
            $tcp = New-Object System.Net.Sockets.TcpClient
            try { $tcp.Connect('127.0.0.1', $Port); $listening = $true } catch { Start-Sleep -Milliseconds 500 } finally { $tcp.Close() }
        }
        if (-not $listening) { throw "nothing is listening on 127.0.0.1:$Port after $WaitSec s" }
        $p = Start-Process -FilePath $seeker -ArgumentList "byond://127.0.0.1:$Port" -PassThru
        $win = $null
        while (-not $win -and (Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 500
            $win = Main-Window $p.Id
        }
        if ($win) { "window '$($win.Title)' up (launcher pid $($p.Id))" } else { "launched pid $($p.Id); no '$Title' window after $WaitSec s" }
    }
    'waitlog' {
        # The game window appears before login finishes; wait for a server log
        # line (for example `LIVE: login`) before sending input.
        $deadline = (Get-Date).AddSeconds($WaitSec)
        $hit = $null
        while (-not $hit -and (Get-Date) -lt $deadline) {
            $hit = Select-String -LiteralPath $Log -Pattern $Pattern -ErrorAction SilentlyContinue | Select-Object -First 1
            if (-not $hit) { Start-Sleep -Milliseconds 300 }
        }
        if ($hit) { "found: $($hit.Line)" } else { throw "no line matching '$Pattern' in $Log after $WaitSec s" }
    }
    'list' {
        Get-Windows $ProcId | ForEach-Object { "{0} {1}x{2} '{3}'" -f $_.Handle, $_.W, $_.H, $_.Title }
    }
    'shot' {
        $win = Main-Window $ProcId
        if (-not $win) { throw "no visible window for pid $ProcId" }
        [void][W]::ShowWindow($win.Handle, 9)
        [void][W]::SetForegroundWindow($win.Handle)
        Start-Sleep -Milliseconds 300
        $r = $win.Rect
        $bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size)
        $bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
        $g.Dispose(); $bmp.Dispose()
        "saved $Out ($($win.W)x$($win.H)) '$($win.Title)'"
    }
    'keys' {
        $win = Main-Window $ProcId
        if (-not $win) { throw "no visible window for pid $ProcId" }
        [void][W]::SetForegroundWindow($win.Handle)
        Start-Sleep -Milliseconds 200
        $vk = @{ up = 0x26; down = 0x28; left = 0x25; right = 0x27 }
        foreach ($k in $Keys) {
            $code = [byte]$vk[$k]
            [W]::keybd_event($code, 0, 0, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds $HoldMs
            [W]::keybd_event($code, 0, 2, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 400
        }
        "sent $($Keys -join ',')"
    }
    'text' {
        # Type a command into DreamSeeker's input bar and press Enter.
        $win = Main-Window $ProcId
        if (-not $win) { throw "no visible window for pid $ProcId" }
        [void][W]::SetForegroundWindow($win.Handle)
        Start-Sleep -Milliseconds 300
        Add-Type -AssemblyName System.Windows.Forms
        [System.Windows.Forms.SendKeys]::SendWait($Text + '{ENTER}')
        "typed '$Text'"
    }
    'close' {
        # Close the game window (WM_CLOSE). DreamSeeker keeps its process alive
        # after that, so end the owning process too once it shows no window at
        # all; a process still showing another window (the pager, another
        # game) is left alone.
        $win = Main-Window $ProcId
        if (-not $win) { "no window"; break }
        $owner = [uint32]0
        [void][W]::GetWindowThreadProcessId($win.Handle, [ref]$owner)
        [void][W]::PostMessage($win.Handle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
        "closed '$($win.Title)'"
        for ($i = 0; $i -lt 10; $i++) {
            Start-Sleep -Milliseconds 300
            if (-not (Get-Process -Id $owner -ErrorAction SilentlyContinue)) { break }
            if (-not (Get-Windows ([int]$owner))) {
                Stop-Process -Id $owner -Force -ErrorAction SilentlyContinue
                "ended windowless dreamseeker $owner"
                break
            }
        }
    }
    'stop' {
        Stop-Process -Id $ProcId -Force -ErrorAction SilentlyContinue
        "stopped $ProcId"
    }
}
