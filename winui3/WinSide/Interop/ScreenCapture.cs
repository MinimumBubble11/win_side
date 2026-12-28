using System.Runtime.InteropServices;

namespace WinSide.Interop;

internal static class ScreenCapture
{
    /// <summary>Copies the given screen rectangle into a BGRA (premultiplied not required) buffer.</summary>
    public static byte[] Capture(Native.RECT rect)
    {
        var w = Math.Max(1, rect.Width);
        var h = Math.Max(1, rect.Height);
        var screenDc = Native.GetDC(IntPtr.Zero);
        var memDc = Gdi.CreateCompatibleDC(screenDc);
        var bmi = new Gdi.BITMAPINFO
        {
            bmiHeader = new Gdi.BITMAPINFOHEADER
            {
                biSize = (uint)Marshal.SizeOf<Gdi.BITMAPINFOHEADER>(),
                biWidth = w,
                biHeight = -h,
                biPlanes = 1,
                biBitCount = 32,
                biCompression = Gdi.BI_RGB,
            },
        };
        var hbmp = Gdi.CreateDIBSection(screenDc, ref bmi, Gdi.DIB_RGB_COLORS, out var bits, IntPtr.Zero, 0);
        if (hbmp == IntPtr.Zero)
        {
            Gdi.DeleteDC(memDc);
            Native.ReleaseDC(IntPtr.Zero, screenDc);
            throw new InvalidOperationException("CreateDIBSection failed");
        }
        var old = Gdi.SelectObject(memDc, hbmp);
        Gdi.BitBlt(memDc, 0, 0, w, h, screenDc, rect.Left, rect.Top, Native.SRCCOPY | Native.CAPTUREBLT);
        var buffer = new byte[w * h * 4];
        Marshal.Copy(bits, buffer, 0, buffer.Length);
        Gdi.SelectObject(memDc, old);
        Gdi.DeleteObject(hbmp);
        Gdi.DeleteDC(memDc);
        Native.ReleaseDC(IntPtr.Zero, screenDc);
        return buffer;
    }
}
