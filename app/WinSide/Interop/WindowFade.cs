using System.Diagnostics;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Media;

namespace WinSide.Interop;

/// <summary>
/// Fades a WinUI 3 window in and out by animating its per-window alpha.
/// <c>AnimateWindow(AW_BLEND)</c> cannot be used here: it switches the window to a
/// layered surface before WinUI's compositor has rendered any content, so only a
/// black rectangle fades. Showing the window fully transparent first and waiting
/// for two composition frames keeps the content visible while the alpha animates.
/// </summary>
internal sealed class WindowFade
{
    private const int DurationMs = 180;
    private const int StepMs = 15;
    private const uint LwaAlpha = 0x2;

    private readonly IntPtr _hwnd;
    private readonly DispatcherQueue _queue;
    private DispatcherQueueTimer? _timer;
    private EventHandler<object>? _renderHandler;
    private Action? _afterHide;
    private Stopwatch? _clock;
    private byte _fromAlpha;
    private byte _toAlpha;
    private bool _hideWhenDone;
    private bool _layeredAdded;
    private byte _alpha = 255;

    public WindowFade(IntPtr hwnd)
    {
        _hwnd = hwnd;
        _queue = DispatcherQueue.GetForCurrentThread();
    }

    /// <summary>Logical visibility, including the time a fade-out is still running.</summary>
    public bool IsVisible { get; private set; }

    public void Show()
    {
        StopAnimation();
        IsVisible = true;
        if (Native.IsWindowVisible(_hwnd))
        {
            SetAlpha(255);
            RemoveLayered();
            return;
        }
        if (!WindowHelper.AnimationsEnabled())
        {
            Native.ShowWindow(_hwnd, Native.SW_SHOWNOACTIVATE);
            return;
        }

        // Keep the first frames fully transparent: WinUI only starts rendering
        // a window's content after the window becomes visible.
        EnableLayered(0);
        Native.ShowWindow(_hwnd, Native.SW_SHOWNOACTIVATE);
        var frames = 0;
        EventHandler<object>? handler = null;
        handler = (_, _) =>
        {
            if (++frames < 2) return;
            CompositionTarget.Rendering -= handler;
            _renderHandler = null;
            StartAnimation(0, 255, hideWhenDone: false);
        };
        _renderHandler = handler;
        CompositionTarget.Rendering += handler;
    }

    public void Hide(Action? afterHide = null)
    {
        StopAnimation();
        IsVisible = false;
        _afterHide = afterHide;
        if (!Native.IsWindowVisible(_hwnd) || !WindowHelper.AnimationsEnabled())
        {
            FinishHide();
            return;
        }
        var from = _layeredAdded ? _alpha : (byte)255;
        if (from == 0)
        {
            FinishHide();
            return;
        }
        EnableLayered(from);
        StartAnimation(from, 0, hideWhenDone: true);
    }

    private void StartAnimation(byte from, byte to, bool hideWhenDone)
    {
        _fromAlpha = from;
        _toAlpha = to;
        _hideWhenDone = hideWhenDone;
        _clock = Stopwatch.StartNew();
        _timer ??= _queue.CreateTimer();
        _timer.Interval = TimeSpan.FromMilliseconds(StepMs);
        _timer.Tick -= OnTick;
        _timer.Tick += OnTick;
        SetAlpha(from);
        _timer.Start();
    }

    private void OnTick(DispatcherQueueTimer sender, object args)
    {
        var t = Math.Clamp(_clock!.ElapsedMilliseconds / (double)DurationMs, 0, 1);
        var eased = 1 - Math.Pow(1 - t, 3);
        SetAlpha((byte)Math.Round(_fromAlpha + (_toAlpha - _fromAlpha) * eased));
        if (t < 1) return;
        StopAnimation(keepAfterHide: true);
        if (_hideWhenDone)
        {
            FinishHide();
        }
        else
        {
            RemoveLayered();
        }
    }

    private void FinishHide()
    {
        Native.ShowWindow(_hwnd, Native.SW_HIDE);
        RemoveLayered();
        var after = _afterHide;
        _afterHide = null;
        after?.Invoke();
    }

    private void StopAnimation(bool keepAfterHide = false)
    {
        if (_renderHandler is { } handler)
        {
            CompositionTarget.Rendering -= handler;
            _renderHandler = null;
        }
        if (_timer is not null)
        {
            _timer.Stop();
            _timer.Tick -= OnTick;
        }
        _clock = null;
        if (!keepAfterHide) _afterHide = null;
    }

    private void EnableLayered(byte alpha)
    {
        if (!_layeredAdded && (Native.GetWindowStyle(_hwnd, Native.GWL_EXSTYLE).ToInt64() & Native.WS_EX_LAYERED) == 0)
        {
            var ex = Native.GetWindowStyle(_hwnd, Native.GWL_EXSTYLE).ToInt64();
            Native.SetWindowStyle(_hwnd, Native.GWL_EXSTYLE, new IntPtr(ex | Native.WS_EX_LAYERED));
            _layeredAdded = true;
        }
        SetAlpha(alpha);
    }

    private void SetAlpha(byte alpha)
    {
        _alpha = alpha;
        if (_layeredAdded)
        {
            Native.SetLayeredWindowAttributes(_hwnd, 0, alpha, LwaAlpha);
        }
    }

    private void RemoveLayered()
    {
        if (!_layeredAdded) return;
        _layeredAdded = false;
        var ex = Native.GetWindowStyle(_hwnd, Native.GWL_EXSTYLE).ToInt64();
        Native.SetWindowStyle(_hwnd, Native.GWL_EXSTYLE, new IntPtr(ex & ~(long)Native.WS_EX_LAYERED));
        Native.SetWindowPos(_hwnd, IntPtr.Zero, 0, 0, 0, 0,
            Native.SWP_NOMOVE | Native.SWP_NOSIZE | Native.SWP_NOZORDER | Native.SWP_NOACTIVATE | Native.SWP_FRAMECHANGED);
    }
}
