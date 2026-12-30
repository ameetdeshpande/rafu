# Shared by WindowsSmoke and Accessibility. Use only the test process.
# Winit also owns an untitled event window which can be the "main" handle.
if (-not ('RafuTestWindow' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;

public static class RafuTestWindow {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint id);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out Rect rect);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern int GetWindowText(IntPtr h, StringBuilder title, int length);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern int GetClassName(IntPtr h, StringBuilder name, int length);
    delegate bool Visit(IntPtr h, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr data);
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int Left, Top, Right, Bottom; }

    public static bool Accept(int expected, uint owner, string title, string name,
                              bool visible, bool enabled, bool minimized, int width, int height) {
        return expected > 0 && expected == owner && visible && enabled && !minimized
            && width > 0 && height > 0 && name != "" && name != "Winit Thread Event Target"
            && Regex.IsMatch(title, @"\ARafu +[0-9]+\.[0-9]+\.[0-9]+\z");
    }

    public static bool Matches(IntPtr h, int expected) {
        uint owner;
        Rect rect;
        if (h == IntPtr.Zero || GetWindowThreadProcessId(h, out owner) == 0
            || owner != expected || !GetClientRect(h, out rect)) return false;
        var title = new StringBuilder(128);
        var name = new StringBuilder(256);
        GetWindowText(h, title, title.Capacity);
        GetClassName(h, name, name.Capacity);
        return Accept(expected, owner, title.ToString(), name.ToString(),
            IsWindowVisible(h), IsWindowEnabled(h), IsIconic(h),
            rect.Right - rect.Left, rect.Bottom - rect.Top);
    }

    public static IntPtr Active(int expected) {
        var h = GetForegroundWindow();
        return Matches(h, expected) && GetForegroundWindow() == h ? h : IntPtr.Zero;
    }

    // UI Automation can inspect a background window. Never use this to send input.
    public static IntPtr Find(int expected) {
        IntPtr window = IntPtr.Zero;
        int count = 0;
        EnumWindows(delegate(IntPtr h, IntPtr data) {
            if (Matches(h, expected)) { window = h; count++; }
            return true;
        }, IntPtr.Zero);
        return count == 1 ? window : IntPtr.Zero;
    }
}
'@
}

function Get-RafuActiveWindow([int]$ProcessId) {
    [RafuTestWindow]::Active($ProcessId)
}

function Assert-RafuForeground {
    $app.Refresh()
    if ($app.HasExited -or $target -eq [IntPtr]::Zero -or
        (Get-RafuActiveWindow $app.Id) -ne $target) {
        throw 'Rafu lost focus. No further keys will be sent. Run again and leave the visible test window in front.'
    }
}

function Send-RafuKeys([string]$Keys) {
    Assert-RafuForeground
    $keyboard.SendKeys($Keys)
    Assert-RafuForeground
}
