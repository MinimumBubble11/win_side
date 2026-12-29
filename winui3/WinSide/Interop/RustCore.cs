using System.Runtime.InteropServices;

namespace WinSide.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct RustMetrics
{
    public double CpuPercent;
    public double MemoryPercent;
    public double MemoryUsedGb;
    public double MemoryTotalGb;
    public double DiskPercent;
    public double DiskFreeGb;
    public double DiskTotalGb;
}

/// <summary>P/Invoke bridge to the Rust core library (winside-core).</summary>
internal static class RustCore
{
    private const string Dll = "winside_core.dll";

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr winside_version();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_get_metrics(out RustMetrics metrics);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_capture_screen(int x, int y, int w, int h, byte[] buffer, int bufferLen);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_appbar_register(IntPtr hwnd, int edge, int left, int top, int right, int bottom);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern void winside_appbar_remove(IntPtr hwnd);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_set_panel_region(IntPtr hwnd, int width, int height, int radius, int roundLeft, int roundRight);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_paint_ear(IntPtr hwnd, int winWidth, int winHeight, int capWidth, int capHeight, int radius, int arrow, float scale);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_get_volume(out float level);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_set_volume(float level);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_get_mute();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_set_mute(int mute);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_annotate_start(int edge);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern void winside_annotate_stop();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_annotate_active();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_annotate_set_tool(int tool);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_annotate_get_tool();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_annotate_set_color(int index);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_annotate_set_width(int index);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_annotate_undo();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_annotate_clear();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_annotate_save();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_annotate_focus();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_tray_init(IntPtr callback);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern void winside_tray_shutdown();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_single_instance();

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_set_autostart(int enable);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern int winside_get_autostart();

    public static string Version()
    {
        try
        {
            return Marshal.PtrToStringUTF8(winside_version()) ?? "unknown";
        }
        catch
        {
            return "unavailable";
        }
    }

    public static bool TryGetMetrics(out RustMetrics metrics)
    {
        try
        {
            return winside_get_metrics(out metrics) == 0;
        }
        catch
        {
            metrics = default;
            return false;
        }
    }

    public static byte[]? CaptureScreen(Native.RECT rect)
    {
        var w = Math.Max(1, rect.Width);
        var h = Math.Max(1, rect.Height);
        var buffer = new byte[w * h * 4];
        try
        {
            return winside_capture_screen(rect.Left, rect.Top, w, h, buffer, buffer.Length) == 0 ? buffer : null;
        }
        catch
        {
            return null;
        }
    }

    public static bool AppBarRegister(IntPtr hwnd, int edge, Native.RECT rect)
    {
        try
        {
            return winside_appbar_register(hwnd, edge, rect.Left, rect.Top, rect.Right, rect.Bottom) == 1;
        }
        catch
        {
            return false;
        }
    }

    public static void AppBarRemove(IntPtr hwnd)
    {
        try
        {
            winside_appbar_remove(hwnd);
        }
        catch
        {
            // ignore
        }
    }

    public static void SetPanelRegion(IntPtr hwnd, int width, int height, int radius, bool roundLeft, bool roundRight)
    {
        try
        {
            winside_set_panel_region(hwnd, width, height, radius, roundLeft ? 1 : 0, roundRight ? 1 : 0);
        }
        catch
        {
            // ignore
        }
    }

    public static void PaintEar(IntPtr hwnd, int winWidth, int winHeight, int capWidth, int capHeight, int radius, int arrow, float scale)
    {
        try
        {
            winside_paint_ear(hwnd, winWidth, winHeight, capWidth, capHeight, radius, arrow, scale);
        }
        catch
        {
            // ignore
        }
    }

    public static float? GetVolume()
    {
        try
        {
            return winside_get_volume(out var level) == 0 ? level : null;
        }
        catch
        {
            return null;
        }
    }

    public static bool SetVolume(float level)
    {
        try
        {
            return winside_set_volume(level) == 0;
        }
        catch
        {
            return false;
        }
    }

    public static bool? GetMute()
    {
        try
        {
            var rc = winside_get_mute();
            return rc is 0 or 1 ? rc == 1 : null;
        }
        catch
        {
            return null;
        }
    }

    public static bool SetMute(bool mute)
    {
        try
        {
            return winside_set_mute(mute ? 1 : 0) == 0;
        }
        catch
        {
            return false;
        }
    }

    public static bool AnnotateStart(bool leftEdge)
    {
        try
        {
            return winside_annotate_start(leftEdge ? 0 : 1) == 0;
        }
        catch
        {
            return false;
        }
    }

    public static void AnnotateStop()
    {
        try
        {
            winside_annotate_stop();
        }
        catch
        {
            // ignore
        }
    }

    public static bool AnnotateActive()
    {
        try
        {
            return winside_annotate_active() == 1;
        }
        catch
        {
            return false;
        }
    }

    public static bool AnnotateSetTool(int tool)
    {
        try
        {
            return winside_annotate_set_tool(tool) == 0;
        }
        catch
        {
            return false;
        }
    }

    public static int AnnotateGetTool()
    {
        try
        {
            return winside_annotate_get_tool();
        }
        catch
        {
            return -1;
        }
    }

    public static bool AnnotateSetColor(int index)
    {
        try
        {
            return winside_annotate_set_color(index) == 0;
        }
        catch
        {
            return false;
        }
    }

    public static bool AnnotateSetWidth(int index)
    {
        try
        {
            return winside_annotate_set_width(index) == 0;
        }
        catch
        {
            return false;
        }
    }

    public static bool AnnotateUndo()
    {
        try
        {
            return winside_annotate_undo() == 1;
        }
        catch
        {
            return false;
        }
    }

    public static bool AnnotateClear()
    {
        try
        {
            return winside_annotate_clear() == 0;
        }
        catch
        {
            return false;
        }
    }

    public static bool AnnotateSave()
    {
        try
        {
            return winside_annotate_save() == 0;
        }
        catch
        {
            return false;
        }
    }

    public static bool AnnotateFocus()
    {
        try
        {
            return winside_annotate_focus() == 0;
        }
        catch
        {
            return false;
        }
    }

    public static bool TrayInit(IntPtr callback)
    {
        try
        {
            return winside_tray_init(callback) == 0;
        }
        catch
        {
            return false;
        }
    }

    public static void TrayShutdown()
    {
        try
        {
            winside_tray_shutdown();
        }
        catch
        {
            // ignore
        }
    }

    public static bool SingleInstanceAcquire()
    {
        try
        {
            return winside_single_instance() == 1;
        }
        catch
        {
            return true;
        }
    }

    public static bool SetAutostart(bool enable)
    {
        try
        {
            return winside_set_autostart(enable ? 1 : 0) == 0;
        }
        catch
        {
            return false;
        }
    }

    public static bool GetAutostart()
    {
        try
        {
            return winside_get_autostart() == 1;
        }
        catch
        {
            return false;
        }
    }
}
