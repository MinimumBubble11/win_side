using System.Runtime.InteropServices;

namespace WinSide.Interop;

public readonly record struct MonitorInfo(Native.RECT Monitor, Native.RECT Work, uint Dpi)
{
    public double Scale => Math.Max(1.0, Dpi / 96.0);
}

internal static class MonitorHelper
{
    public static MonitorInfo Primary()
    {
        var hmon = Native.MonitorFromPoint(new Native.POINT { X = 0, Y = 0 }, Native.MONITOR_DEFAULTTOPRIMARY);
        var info = new Native.MONITORINFO { cbSize = (uint)Marshal.SizeOf<Native.MONITORINFO>() };
        if (hmon != IntPtr.Zero && Native.GetMonitorInfo(hmon, ref info))
        {
            var dpi = 96u;
            var hwnd = Native.GetForegroundWindow();
            if (hwnd != IntPtr.Zero)
            {
                var d = Native.GetDpiForWindow(hwnd);
                if (d != 0) dpi = d;
            }
            return new MonitorInfo(info.rcMonitor, info.rcWork, dpi);
        }
        return new MonitorInfo(
            new Native.RECT { Left = 0, Top = 0, Right = 1920, Bottom = 1080 },
            new Native.RECT { Left = 0, Top = 0, Right = 1920, Bottom = 1040 },
            96);
    }
}

internal static class WindowHelper
{
    public static void Position(IntPtr hwnd, int x, int y, int w, int h, bool topmost = true, bool show = true)
    {
        var flags = Native.SWP_NOACTIVATE;
        if (show) flags |= Native.SWP_SHOWWINDOW;
        Native.SetWindowPos(hwnd, topmost ? Native.HWND_TOPMOST : Native.HWND_NOTOPMOST, x, y, w, h, flags);
    }

    /// <summary>Rounds the inner side of a panel through the Rust core; the edge side stays square.</summary>
    public static void ApplyPanelRegion(IntPtr hwnd, int width, int height, int radius, bool roundLeft, bool roundRight)
    {
        RustCore.SetPanelRegion(hwnd, width, height, radius, roundLeft, roundRight);
    }
}

internal sealed class AppBarInterop
{
    private readonly IntPtr _hwnd;
    private bool _registered;

    public AppBarInterop(IntPtr hwnd) => _hwnd = hwnd;

    public void Register(int edge, Native.RECT rect)
    {
        Remove();
        _registered = RustCore.AppBarRegister(_hwnd, edge, rect);
    }

    public void Remove()
    {
        if (!_registered) return;
        RustCore.AppBarRemove(_hwnd);
        _registered = false;
    }
}
