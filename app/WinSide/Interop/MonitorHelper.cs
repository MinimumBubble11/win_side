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
            // Read the DPI from the monitor, not the foreground window: a foreground
            // window owned by a DPI-unaware process reports 96 dpi and made the ear
            // capsule (and everything scaled from it) occasionally shrink.
            var dpi = 96u;
            if (Native.GetDpiForMonitor(hmon, 0 /* MDT_EFFECTIVE_DPI */, out var dpiX, out _) == 0 && dpiX != 0)
            {
                dpi = dpiX;
            }
            else
            {
                var hwnd = Native.GetForegroundWindow();
                if (hwnd != IntPtr.Zero)
                {
                    var d = Native.GetDpiForWindow(hwnd);
                    if (d != 0) dpi = d;
                }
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
    /// <summary>True when Windows is configured to play window/UI animations.</summary>
    public static bool AnimationsEnabled()
    {
        return !Native.SystemParametersInfo(Native.SPI_GETCLIENTAREAANIMATION, 0, out var enabled, 0)
            || enabled != 0;
    }

    /// <summary>
    /// Shows or hides a window with the system window animation (fade, 180 ms).
    /// Falls back to a plain ShowWindow when animations are disabled or the
    /// system refuses to animate the window.
    /// </summary>
    public static void ShowWithFade(IntPtr hwnd, bool show, int milliseconds = 180)
    {
        var flags = show ? Native.AW_BLEND : Native.AW_BLEND | Native.AW_HIDE;
        if (AnimationsEnabled() && Native.AnimateWindow(hwnd, (uint)milliseconds, flags))
        {
            return;
        }
        Native.ShowWindow(hwnd, show ? Native.SW_SHOWNOACTIVATE : Native.SW_HIDE);
    }

    public static void Position(IntPtr hwnd, int x, int y, int w, int h, bool topmost = true, bool show = true)    {
        var flags = Native.SWP_NOACTIVATE;
        if (show) flags |= Native.SWP_SHOWWINDOW;
        Native.SetWindowPos(hwnd, topmost ? Native.HWND_TOPMOST : Native.HWND_NOTOPMOST, x, y, w, h, flags);
    }

    /// <summary>
    /// Moves the window synchronously (SetWindowPos) keeping size and z-order.
    /// Used during drags: AppWindow.Move is applied asynchronously, which makes
    /// pointer-relative drag positions oscillate on touch input.
    /// </summary>
    public static void MoveTo(IntPtr hwnd, int x, int y)
    {
        Native.SetWindowPos(hwnd, Native.HWND_TOPMOST, x, y, 0, 0,
            Native.SWP_NOSIZE | Native.SWP_NOZORDER | Native.SWP_NOACTIVATE);
    }

    /// <summary>Rounds the inner side of a panel through the Rust core; the edge side stays square.</summary>
    public static void ApplyPanelRegion(IntPtr hwnd, int width, int height, int radius, bool roundLeft, bool roundRight)
    {
        const int cornerPreference = 33; // DWMWA_WINDOW_CORNER_PREFERENCE
        const int cornerRound = 2; // DWMWCP_ROUND
        const int cornerDoNotRound = 1; // DWMWCP_DONOTROUND

        if (roundLeft && roundRight)
        {
            // Windows 11: let DWM draw smooth rounded corners. Clipping the window with a
            // region as well would double-round the content with a mismatched radius and
            // leave a hollow crescent in the corners.
            var round = cornerRound;
            if (Native.DwmSetWindowAttribute(hwnd, cornerPreference, ref round, sizeof(int)) == 0)
            {
                RustCore.SetPanelRegion(hwnd, width, height, 0, false, false);
                return;
            }
        }
        else
        {
            // Single-sided panels must keep a region clip; turn DWM rounding off so the
            // content rectangle reaches the region edge. Unsupported on Windows 10.
            var none = cornerDoNotRound;
            Native.DwmSetWindowAttribute(hwnd, cornerPreference, ref none, sizeof(int));
        }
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
        var border = 0x00442A1E; // #1E2A44 in COLORREF (0x00BBGGRR)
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
