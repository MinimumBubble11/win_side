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

    /// <summary>
    /// Removes the 1px light system frame that WinUI 3 borderless windows keep on
    /// Windows 10/11, and asks DWM to draw the frame in dark mode.
    /// </summary>
    public static void ApplyBorderlessDarkFrame(IntPtr hwnd)
    {
        // DWM dark frame: 20 = DWMWA_USE_IMMERSIVE_DARK_MODE, 19 = pre-20H1 variant.
        var dark = 1;
        Native.DwmSetWindowAttribute(hwnd, 20, ref dark, sizeof(int));
        Native.DwmSetWindowAttribute(hwnd, 19, ref dark, sizeof(int));
        // DWMWA_BORDER_COLOR (Windows 11+); ignored on Windows 10.
        var border = 0x0021150D; // #0D1521 in COLORREF (0x00BBGGRR)
        Native.DwmSetWindowAttribute(hwnd, 34, ref border, sizeof(int));

        var style = Native.GetWindowStyle(hwnd, Native.GWL_STYLE).ToInt64();
        style &= ~(Native.WS_CAPTION | Native.WS_THICKFRAME | Native.WS_BORDER | Native.WS_DLGFRAME);
        Native.SetWindowStyle(hwnd, Native.GWL_STYLE, new IntPtr(style));

        var exStyle = Native.GetWindowStyle(hwnd, Native.GWL_EXSTYLE).ToInt64();
        exStyle &= ~(Native.WS_EX_CLIENTEDGE | Native.WS_EX_DLGMODALFRAME | Native.WS_EX_WINDOWEDGE | Native.WS_EX_STATICEDGE);
        Native.SetWindowStyle(hwnd, Native.GWL_EXSTYLE, new IntPtr(exStyle));

        Native.SetWindowPos(
            hwnd,
            IntPtr.Zero,
            0,
            0,
            0,
            0,
            Native.SWP_FRAMECHANGED | Native.SWP_NOMOVE | Native.SWP_NOSIZE | Native.SWP_NOZORDER | Native.SWP_NOACTIVATE);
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
