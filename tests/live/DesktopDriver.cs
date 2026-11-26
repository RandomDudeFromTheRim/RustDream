// Drives GUI programs on a separate, never-shown Windows desktop so tests never
// touch the user's screen, focus, cursor or keyboard. Programs are started on
// that desktop (CreateProcess with lpDesktop), input is posted straight to
// window handles (PostMessage, no SendInput/keybd_event), and screenshots are
// taken from the window itself (PrintWindow), not from the screen.
//
// Loaded by seeker.ps1 through Add-Type; plain C# 5 so Windows PowerShell 5.1
// can compile it.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class DesktopDriver
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct STARTUPINFO
    {
        public int cb; public string lpReserved; public string lpDesktop; public string lpTitle;
        public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
        public short wShowWindow, cbReserved2; public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct PROCESS_INFORMATION { public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId; }

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr devmode, int flags, uint access, IntPtr sa);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr OpenDesktop(string name, int flags, bool inherit, uint access);
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desk, EnumProc cb, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, EnumProc cb, IntPtr lParam);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder sb, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder sb, int max);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out RECT r);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] static extern uint MapVirtualKey(uint code, uint mapType);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CreateProcess(string app, StringBuilder cmd, IntPtr pa, IntPtr ta, bool inherit, uint flags,
        IntPtr env, string cwd, ref STARTUPINFO si, out PROCESS_INFORMATION pi);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);

    const uint DESKTOP_ALL = 0x01FF; // read/write objects, create window/menu, hook, enumerate, switch...
    const uint GENERIC_ALL = 0x10000000;

    public class Window
    {
        public IntPtr Handle; public int Pid; public string Title; public string Class; public RECT Rect; public bool Visible;
        public override string ToString()
        {
            return string.Format("{0} pid={1} class={2} {3}x{4} visible={5} '{6}'", Handle, Pid, Class,
                Rect.Right - Rect.Left, Rect.Bottom - Rect.Top, Visible, Title);
        }
    }

    /// Opens the named desktop, creating it the first time. It is never switched
    /// to, so nothing on it is ever shown on the user's screen.
    public static IntPtr Desktop(string name)
    {
        IntPtr h = OpenDesktop(name, 0, false, DESKTOP_ALL | GENERIC_ALL);
        if (h == IntPtr.Zero) h = CreateDesktop(name, IntPtr.Zero, IntPtr.Zero, 0, DESKTOP_ALL | GENERIC_ALL, IntPtr.Zero);
        if (h == IntPtr.Zero) throw new InvalidOperationException("cannot open or create desktop " + name + " (error " + Marshal.GetLastWin32Error() + ")");
        return h;
    }

    /// Starts a program on the named desktop and returns its process id.
    public static int Launch(string desktop, string commandLine, string workDir)
    {
        Desktop(desktop);
        STARTUPINFO si = new STARTUPINFO();
        si.cb = Marshal.SizeOf(typeof(STARTUPINFO));
        si.lpDesktop = "WinSta0\\" + desktop;
        PROCESS_INFORMATION pi;
        StringBuilder cmd = new StringBuilder(commandLine);
        if (!CreateProcess(null, cmd, IntPtr.Zero, IntPtr.Zero, false, 0, IntPtr.Zero, workDir, ref si, out pi))
            throw new InvalidOperationException("CreateProcess failed (error " + Marshal.GetLastWin32Error() + "): " + commandLine);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        return pi.dwProcessId;
    }

    static Window Describe(IntPtr h)
    {
        uint pid; GetWindowThreadProcessId(h, out pid);
        StringBuilder t = new StringBuilder(512), c = new StringBuilder(256);
        GetWindowText(h, t, t.Capacity); GetClassName(h, c, c.Capacity);
        RECT r; GetWindowRect(h, out r);
        return new Window { Handle = h, Pid = (int)pid, Title = t.ToString(), Class = c.ToString(), Rect = r, Visible = IsWindowVisible(h) };
    }

    /// Top-level windows on the named desktop.
    public static List<Window> Windows(string desktop)
    {
        List<Window> found = new List<Window>();
        EnumDesktopWindows(Desktop(desktop), delegate (IntPtr h, IntPtr l) { found.Add(Describe(h)); return true; }, IntPtr.Zero);
        return found;
    }

    /// All descendant windows of a window.
    public static List<Window> Children(IntPtr parent)
    {
        List<Window> found = new List<Window>();
        EnumChildWindows(parent, delegate (IntPtr h, IntPtr l) { found.Add(Describe(h)); return true; }, IntPtr.Zero);
        return found;
    }

    const uint WM_KEYDOWN = 0x0100, WM_KEYUP = 0x0101, WM_CHAR = 0x0102, WM_CLOSE = 0x0010;

    static IntPtr KeyLParam(uint vk, bool up, bool extended)
    {
        uint scan = MapVirtualKey(vk, 0);
        uint l = 1 | (scan << 16);
        if (extended) l |= 1u << 24;
        if (up) l |= (1u << 30) | (1u << 31);
        return (IntPtr)unchecked((int)l);
    }

    /// Posts a key press (down + up) to a window. Arrow keys are extended keys.
    public static void Key(IntPtr hwnd, int vk)
    {
        bool ext = vk >= 0x21 && vk <= 0x2E; // page/end/home/arrows/insert/delete
        PostMessage(hwnd, WM_KEYDOWN, (IntPtr)vk, KeyLParam((uint)vk, false, ext));
        PostMessage(hwnd, WM_KEYUP, (IntPtr)vk, KeyLParam((uint)vk, true, ext));
    }

    /// Posts characters to a window as WM_CHAR, as typing would produce.
    public static void Text(IntPtr hwnd, string text)
    {
        foreach (char ch in text) PostMessage(hwnd, WM_CHAR, (IntPtr)ch, (IntPtr)1);
    }

    /// Posts a mouse move in client coordinates on a hidden-desktop window.
    public static void MouseMove(IntPtr hwnd, int x, int y)
    {
        IntPtr position = (IntPtr)((y << 16) | (x & 0xffff));
        PostMessage(hwnd, 0x0200, IntPtr.Zero, position);  // WM_MOUSEMOVE
    }

    /// Posts a left click in client coordinates on a hidden-desktop window.
    public static void LeftClick(IntPtr hwnd, int x, int y)
    {
        IntPtr position = (IntPtr)((y << 16) | (x & 0xffff));
        PostMessage(hwnd, 0x0200, IntPtr.Zero, position);  // WM_MOUSEMOVE
        Thread.Sleep(50);
        PostMessage(hwnd, 0x0201, (IntPtr)1, position);    // WM_LBUTTONDOWN
        Thread.Sleep(50);
        PostMessage(hwnd, 0x0202, IntPtr.Zero, position);  // WM_LBUTTONUP
    }

    /// Posts a right click in client coordinates on a hidden-desktop window.
    public static void RightClick(IntPtr hwnd, int x, int y, bool shift)
    {
        IntPtr position = (IntPtr)((y << 16) | (x & 0xffff));
        PostMessage(hwnd, 0x0204, (IntPtr)(2 | (shift ? 4 : 0)), position);
        PostMessage(hwnd, 0x0205, (IntPtr)(shift ? 4 : 0), position);
    }

    /// Posts a left-button press, a move, and a release (a drag) to a window.
    public static void LeftDrag(IntPtr hwnd, int x1, int y1, int x2, int y2)
    {
        IntPtr a = (IntPtr)((y1 << 16) | (x1 & 0xffff));
        IntPtr b = (IntPtr)((y2 << 16) | (x2 & 0xffff));
        PostMessage(hwnd, 0x0201, (IntPtr)1, a);       // WM_LBUTTONDOWN
        Thread.Sleep(50);
        PostMessage(hwnd, 0x0200, (IntPtr)1, a);       // WM_MOUSEMOVE
        Thread.Sleep(50);
        PostMessage(hwnd, 0x0200, (IntPtr)1, b);       // WM_MOUSEMOVE with button
        Thread.Sleep(50);
        PostMessage(hwnd, 0x0202, IntPtr.Zero, b);     // WM_LBUTTONUP
    }

    public static void Close(IntPtr hwnd) { PostMessage(hwnd, WM_CLOSE, IntPtr.Zero, IntPtr.Zero); }

    /// Renders a window into a PNG without looking at the screen. flags 2 is
    /// PW_RENDERFULLCONTENT (includes DirectX/composited content where possible).
    public static string Capture(IntPtr hwnd, string path, uint flags)
    {
        RECT r; GetWindowRect(hwnd, out r);
        int w = Math.Max(1, r.Right - r.Left), h = Math.Max(1, r.Bottom - r.Top);
        using (Bitmap bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb))
        {
            using (Graphics g = Graphics.FromImage(bmp))
            {
                IntPtr hdc = g.GetHdc();
                bool ok = PrintWindow(hwnd, hdc, flags);
                g.ReleaseHdc(hdc);
                if (!ok) throw new InvalidOperationException("PrintWindow failed");
            }
            bmp.Save(path, ImageFormat.Png);
        }
        return string.Format("{0} ({1}x{2})", path, w, h);
    }
}
