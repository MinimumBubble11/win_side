namespace WinSide.Interop;

internal static class ScreenCapture
{
    /// <summary>Captures the given screen rectangle into a BGRA buffer via the Rust core library.</summary>
    public static byte[] Capture(Native.RECT rect)
    {
        return RustCore.CaptureScreen(rect) ?? throw new InvalidOperationException("winside_core capture failed");
    }
}
