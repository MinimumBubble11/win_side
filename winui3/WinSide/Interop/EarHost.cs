using System.Runtime.InteropServices;
using WinSide.Services;

namespace WinSide.Interop;

/// <summary>Two tiny native windows docked to the screen edges: tap to expand, drag to move.</summary>
internal sealed class EarHost : IDisposable
{
    private const string ClassName = "WinSideEarWinUI";
    private const int MsgMouseLeave = 0x02A3;

    private static readonly Native.WndProcDelegate Proc = WndProc;
    private static bool _classRegistered;

    private readonly ConfigStore _store;
    private readonly Action<bool> _onExpand;
    private readonly IntPtr _left;
    private readonly IntPtr _right;

    private IntPtr _dragHwnd;
    private bool _dragLeft;
    private bool _dragging;
    private Native.POINT _dragStartCursor;
    private int _dragStartTop;
    private int _capWidth;
    private int _capHeight;
    private int _hitWidth;
    private int _hitHeight;
    private float _scale = 1f;
    private MonitorInfo _monitor;
    private bool _leftVisible;
    private bool _rightVisible;

    public EarHost(ConfigStore store, Action<bool> onExpand)
    {
        _store = store;
        _onExpand = onExpand;
        _current = this;
        EnsureClass();
        var instance = Native.GetModuleHandle(null);
        var ex = Native.WS_EX_TOOLWINDOW | Native.WS_EX_TOPMOST | Native.WS_EX_NOACTIVATE | Native.WS_EX_LAYERED;
        _left = Native.CreateWindowEx(ex, ClassName, "WinSideEarLeft", Native.WS_POPUP, 0, 0, 10, 10, IntPtr.Zero, IntPtr.Zero, instance, IntPtr.Zero);
        _right = Native.CreateWindowEx(ex, ClassName, "WinSideEarRight", Native.WS_POPUP, 0, 0, 10, 10, IntPtr.Zero, IntPtr.Zero, instance, IntPtr.Zero);
    }

    private static void EnsureClass()
    {
        if (_classRegistered) return;
        var wc = new Native.WNDCLASSEX
        {
            cbSize = (uint)Marshal.SizeOf<Native.WNDCLASSEX>(),
            style = Native.CS_HREDRAW | Native.CS_VREDRAW,
            lpfnWndProc = Marshal.GetFunctionPointerForDelegate(Proc),
            hInstance = Native.GetModuleHandle(null),
            hCursor = Native.LoadCursor(IntPtr.Zero, new IntPtr(32512)),
            lpszClassName = ClassName,
        };
        Native.RegisterClassEx(ref wc);
        _classRegistered = true;
    }

    public void Update(MonitorInfo monitor, bool leftVisible, bool rightVisible)
    {
        _monitor = monitor;
        _leftVisible = leftVisible;
        _rightVisible = rightVisible;
        var scale = monitor.Scale;
        _scale = (float)scale;
        // Slim capsule: 1/5 of the old 28 dp width, then +15% wider and 1/6 shorter.
        _capWidth = Math.Max(4, (int)Math.Round(28.0 / 5.0 * 1.15 * scale));
        _capHeight = Math.Max(20, (int)Math.Round(56.0 * 5.0 / 6.0 * scale));
        // The clickable window extends one capsule size outward on every side (3x total).
        _hitWidth = _capWidth * 3;
        _hitHeight = _capHeight * 3;
        Place(_left, true, monitor, leftVisible);
        Place(_right, false, monitor, rightVisible);
    }

    private void Place(IntPtr hwnd, bool left, MonitorInfo monitor, bool visible)
    {
        if (!visible)
        {
            Native.ShowWindow(hwnd, Native.SW_HIDE);
            return;
        }
        var work = monitor.Work;
        var ratio = _store.Config.EarY(left);
        var centerY = work.Top + ratio * work.Height;
        var maxTop = Math.Max(work.Top, work.Bottom - _capHeight);
        var capsuleTop = Math.Clamp((int)Math.Round(centerY - _capHeight / 2.0), work.Top, maxTop);
        // Leave a small gap instead of sitting flush against the screen edge.
        var gap = Math.Max(2, (int)Math.Round(3 * _scale));
        var capsuleLeft = left ? work.Left + gap : work.Right - _capWidth - gap;
        WindowHelper.Position(hwnd, capsuleLeft - _capWidth, capsuleTop - _capHeight, _hitWidth, _hitHeight, topmost: true, show: true);
        PaintEar(hwnd);
    }

    private static Native.POINT LParamPoint(IntPtr lParam)
    {
        var v = lParam.ToInt64();
        return new Native.POINT { X = (short)(v & 0xFFFF), Y = (short)((v >> 16) & 0xFFFF) };
    }

    /// <summary>Draws the translucent black capsule with its gray outline through the Rust core.</summary>
    private void PaintEar(IntPtr hwnd)
    {
        if (_capWidth <= 0 || _capHeight <= 0) return;
        RustCore.PaintEar(hwnd, _hitWidth, _hitHeight, _capWidth, _capHeight, _capWidth / 2, 0, _scale);
    }

    private void Paint(IntPtr hwnd, bool left)
    {
        var hdc = Native.BeginPaint(hwnd, out var ps);
        if (hdc == IntPtr.Zero) return;
        PaintEar(hwnd);
        Native.EndPaint(hwnd, ref ps);
    }

    private static IntPtr WndProc(IntPtr hwnd, uint msg, IntPtr wParam, IntPtr lParam)
    {
        var host = _current;
        if (host is null) return Native.DefWindowProc(hwnd, msg, wParam, lParam);
        switch ((int)msg)
        {
            case Native.WM_PAINT:
                host.Paint(hwnd, hwnd == host._left);
                return IntPtr.Zero;
            case Native.WM_LBUTTONDOWN:
                host._dragHwnd = hwnd;
                host._dragLeft = hwnd == host._left;
                host._dragging = false;
                // Use the message coordinates (promoted from touch as well) rather
                // than GetCursorPos, which ignores touch input.
                var down = LParamPoint(lParam);
                Native.ClientToScreen(hwnd, ref down);
                host._dragStartCursor = down;
                Native.GetWindowRect(hwnd, out var wr);
                host._dragStartTop = wr.Top;
                Native.SetCapture(hwnd);
                return IntPtr.Zero;
            case Native.WM_MOUSEMOVE:
                if (host._dragHwnd == hwnd)
                {
                    var cur = LParamPoint(lParam);
                    Native.ClientToScreen(hwnd, ref cur);
                    var dy = Math.Abs(cur.Y - host._dragStartCursor.Y);
                    var dx = Math.Abs(cur.X - host._dragStartCursor.X);
                    if (host._dragging || dy > 8 || dx > 8)
                    {
                        host._dragging = true;
                        var monitor = MonitorHelper.Primary();
                        var minTop = monitor.Work.Top - host._capHeight;
                        var maxTop = Math.Max(minTop, monitor.Work.Bottom - host._capHeight * 2);
                        var top = Math.Clamp(host._dragStartTop + (cur.Y - host._dragStartCursor.Y), minTop, maxTop);
                        Native.GetWindowRect(hwnd, out var wrMove);
                        Native.SetWindowPos(hwnd, Native.HWND_TOPMOST, wrMove.Left, top, 0, 0, Native.SWP_NOACTIVATE | Native.SWP_NOSIZE);
                        // Keep the opposite ear at the same height while dragging.
                        var sibling = hwnd == host._left ? host._right : host._left;
                        if (Native.IsWindowVisible(sibling))
                        {
                            Native.GetWindowRect(sibling, out var wrSib);
                            Native.SetWindowPos(sibling, Native.HWND_TOPMOST, wrSib.Left, top, 0, 0, Native.SWP_NOACTIVATE | Native.SWP_NOSIZE);
                        }
                    }
                }
                return IntPtr.Zero;
            case Native.WM_LBUTTONUP:
                if (host._dragHwnd == hwnd)
                {
                    Native.ReleaseCapture();
                    var left = host._dragLeft;
                    if (host._dragging)
                    {
                        Native.GetWindowRect(hwnd, out var wrEnd);
                        var monitor = MonitorHelper.Primary();
                        var center = wrEnd.Top + wrEnd.Height / 2.0;
                        var ratio = (center - monitor.Work.Top) / Math.Max(1, monitor.Work.Height);
                        host._store.Config.SetEarY(left, ratio);
                        host._store.Save();
                        // Both ears share the same height; reposition the other one too.
                        host.Update(host._monitor, host._leftVisible, host._rightVisible);
                    }
                    else
                    {
                        host._onExpand(left);
                    }
                    host._dragHwnd = IntPtr.Zero;
                    host._dragging = false;
                }
                return IntPtr.Zero;
            case MsgMouseLeave:
                return IntPtr.Zero;
            default:
                return Native.DefWindowProc(hwnd, msg, wParam, lParam);
        }
    }

    private static EarHost? _current;

    public void Attach()
    {
        _current = this;
    }

    public void Dispose()
    {
        if (_current == this) _current = null;
        Native.DestroyWindow(_left);
        Native.DestroyWindow(_right);
    }
}
