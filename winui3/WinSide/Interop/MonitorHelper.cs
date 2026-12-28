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

    /// <summary>Rounds the inner side of a panel; the side touching the screen edge stays square.</summary>
    public static void ApplyPanelRegion(IntPtr hwnd, int width, int height, int radius, bool roundLeft, bool roundRight)
    {
        if (width <= 0 || height <= 0) return;
        radius = Math.Clamp(radius, 0, Math.Min(width, height) / 2);
        if (radius <= 0)
        {
            Native.SetWindowRgn(hwnd, IntPtr.Zero, true);
            return;
        }
        var rgn = Gdi.CreateRoundRectRgn(0, 0, width + 1, height + 1, radius * 2, radius * 2);
        if (rgn == IntPtr.Zero) return;
        if (!roundLeft)
        {
            var edge = Gdi.CreateRectRgn(0, 0, radius + 1, height + 1);
            if (edge != IntPtr.Zero)
            {
                Gdi.CombineRgn(rgn, rgn, edge, Native.RGN_OR);
                Gdi.DeleteObject(edge);
            }
        }
        if (!roundRight)
        {
            var edge = Gdi.CreateRectRgn(width - radius, 0, width + 1, height + 1);
            if (edge != IntPtr.Zero)
            {
                Gdi.CombineRgn(rgn, rgn, edge, Native.RGN_OR);
                Gdi.DeleteObject(edge);
            }
        }
        if (Native.SetWindowRgn(hwnd, rgn, true) == IntPtr.Zero)
        {
            Gdi.DeleteObject(rgn);
        }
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
        var abd = new Native.APPBARDATA
        {
            cbSize = (uint)Marshal.SizeOf<Native.APPBARDATA>(),
            hWnd = _hwnd,
            uCallbackMessage = Native.WM_APP + 1,
            uEdge = edge == 0 ? Native.ABE_LEFT : Native.ABE_RIGHT,
            rc = rect,
        };
        if (Native.SHAppBarMessage(Native.ABM_NEW, ref abd) == IntPtr.Zero) return;
        Native.SHAppBarMessage(Native.ABM_QUERYPOS, ref abd);
        if (edge == 0) abd.rc.Right = abd.rc.Left + rect.Width;
        else abd.rc.Left = abd.rc.Right - rect.Width;
        if (Native.SHAppBarMessage(Native.ABM_SETPOS, ref abd) != IntPtr.Zero)
        {
            _registered = true;
        }
        else
        {
            Remove();
        }
    }

    public void Remove()
    {
        if (!_registered) return;
        var abd = new Native.APPBARDATA
        {
            cbSize = (uint)Marshal.SizeOf<Native.APPBARDATA>(),
            hWnd = _hwnd,
        };
        Native.SHAppBarMessage(Native.ABM_REMOVE, ref abd);
        _registered = false;
    }
}

