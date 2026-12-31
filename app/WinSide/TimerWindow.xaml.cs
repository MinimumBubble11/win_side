using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Foundation;
using Windows.Graphics;
using WinSide.Controls;
using WinSide.Interop;
using WinSide.Services;

namespace WinSide;

internal enum TimerPhase
{
    Picker,
    Running,
    Paused,
    Finished,
}

public sealed partial class TimerWindow : Window
{
    private const double WidthDip = 340;
    private const double HeightDip = 256;
    private const string AlarmSoundPath = @"C:\Windows\Media\Alarm02.wav";
    private const int AlarmTimeoutSeconds = 30;

    private readonly TimeWheelPicker _picker = new();
    private readonly DispatcherTimer _tick = new() { Interval = TimeSpan.FromMilliseconds(100) };
    private readonly DispatcherTimer _alarmTimer = new() { Interval = TimeSpan.FromSeconds(AlarmTimeoutSeconds) };
    private IntPtr _hwnd;
    private AppWindow? _appWindow;
    private TimerPhase _phase = TimerPhase.Picker;
    private bool _countdown;
    private TimeSpan _countdownTotal;
    private TimeSpan _accumulated;
    private TimeSpan _selection;
    private DateTime? _startedAt;
    private bool _alarmPlaying;
    private bool _positioned;
    private bool _dragging;
    private Point _pressPoint;
    private Point _lastPoint;
    private int _dragLeft;
    private int _dragTop;
    private double _dragScale = 1.0;

    public TimerWindow()
    {
        InitializeComponent();
        Title = "WinSide 计时器";
        PickerHost.Content = _picker;
        _picker.SelectionChanged += (_, _) => UpdateUi();
        _tick.Tick += (_, _) => OnTick();
        _alarmTimer.Tick += (_, _) => StopAlarm();
        Closed += (_, _) => StopAlarm();
        ConfigureWindow();
        UpdateUi();
    }

    private void ConfigureWindow()
    {
        _hwnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
        var id = Microsoft.UI.Win32Interop.GetWindowIdFromWindow(_hwnd);
        _appWindow = AppWindow.GetFromWindowId(id);
        if (_appWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.SetBorderAndTitleBar(false, false);
            presenter.IsResizable = false;
            presenter.IsMaximizable = false;
            presenter.IsMinimizable = false;
            presenter.IsAlwaysOnTop = true;
        }
        WindowHelper.ApplyBorderlessDarkFrame(_hwnd);
        var monitor = MonitorHelper.Primary();
        var w = (int)Math.Round(WidthDip * monitor.Scale);
        var h = (int)Math.Round(HeightDip * monitor.Scale);
        _appWindow!.Resize(new SizeInt32(w, h));
        WindowHelper.ApplyPanelRegion(_hwnd, w, h, (int)Math.Round(14 * monitor.Scale), true, true);

        // Drag by header blank area: native caption region (the system moves the
        // window, works for touch/pen and is perfectly smooth).
        EnableNativeHeaderDrag(monitor.Scale, w);

        // Fallback pointer drag in case the caption region is not available.
        DragArea.PointerPressed += (_, e) =>
        {
            _dragging = true;
            DragArea.CapturePointer(e.Pointer);
            _pressPoint = e.GetCurrentPoint(Root).Position;
            _lastPoint = _pressPoint;
            _dragScale = Root.XamlRoot?.RasterizationScale ?? MonitorHelper.Primary().Scale;
            Native.GetWindowRect(_hwnd, out var rc);
            _dragLeft = rc.Left;
            _dragTop = rc.Top;
            e.Handled = true;
        };
        DragArea.PointerMoved += (_, e) =>
        {
            if (!_dragging) return;
            var pt = e.GetCurrentPoint(Root);
            if (!pt.IsInContact && !pt.Properties.IsLeftButtonPressed) return;
            var cur = pt.Position;
            var dx = (int)Math.Round((cur.X - _lastPoint.X) * _dragScale);
            var dy = (int)Math.Round((cur.Y - _lastPoint.Y) * _dragScale);
            if (dx == 0 && dy == 0) return;
            _lastPoint = cur;
            _dragLeft += dx;
            _dragTop += dy;
            WindowHelper.MoveTo(_hwnd, _dragLeft, _dragTop);
        };
        DragArea.PointerReleased += (_, e) =>
        {
            _dragging = false;
            DragArea.ReleasePointerCapture(e.Pointer);
        };
        DragArea.PointerCaptureLost += (_, _) => _dragging = false;
    }

    /// <summary>
    /// Marks the header (everything left of the close button) as a native
    /// window caption so the system handles dragging.
    /// </summary>
    private void EnableNativeHeaderDrag(double scale, int widthPx)
    {
        try
        {
            // Root padding: top 10 dp; DragArea height: 40 dp.
            var headerHeight = (int)Math.Round(50 * scale);
            // Right padding 14 dp + close button 36 dp + a little slack.
            var closeWidth = (int)Math.Round(52 * scale);
            var captionWidth = Math.Max(1, widthPx - closeWidth);
            var source = Microsoft.UI.Input.InputNonClientPointerSource.GetForWindowId(_appWindow!.Id);
            source.SetRegionRects(
                Microsoft.UI.Input.NonClientRegionKind.Caption,
                [new RectInt32(0, 0, captionWidth, headerHeight)]);
        }
        catch
        {
            // Older systems: fall back to the XAML pointer drag above.
        }
    }

    public void Toggle()
    {
        if (Native.IsWindowVisible(_hwnd)) Hide();
        else Show();
    }

    public void Show()
    {
        if (!_positioned)
        {
            _positioned = true;
            var monitor = MonitorHelper.Primary();
            var w = (int)Math.Round(WidthDip * monitor.Scale);
            var h = (int)Math.Round(HeightDip * monitor.Scale);
            var x = monitor.Work.Left + (monitor.Work.Width - w) / 2;
            var y = monitor.Work.Top + (monitor.Work.Height - h) / 2 - monitor.Work.Height / 12;
            Native.SetWindowPos(_hwnd, Native.HWND_TOPMOST, x, y, w, h, Native.SWP_NOACTIVATE);
        }
        Native.ShowWindow(_hwnd, Native.SW_SHOWNOACTIVATE);
        if (!_tick.IsEnabled) _tick.Start();
    }

    public void Hide()
    {
        _tick.Stop();
        StopAlarm();
        Native.ShowWindow(_hwnd, Native.SW_HIDE);
    }

    private TimeSpan Elapsed => _accumulated + (_startedAt is { } s ? DateTime.UtcNow - s : TimeSpan.Zero);

    private TimeSpan Remaining => _countdownTotal > Elapsed ? _countdownTotal - Elapsed : TimeSpan.Zero;

    private void OnPlayClick(object sender, RoutedEventArgs e)
    {
        switch (_phase)
        {
            case TimerPhase.Picker:
                _selection = _picker.Selection;
                _accumulated = TimeSpan.Zero;
                _startedAt = DateTime.UtcNow;
                if (_selection == TimeSpan.Zero)
                {
                    _countdown = false;
                    _countdownTotal = TimeSpan.Zero;
                }
                else
                {
                    _countdown = true;
                    _countdownTotal = _selection;
                }
                _phase = TimerPhase.Running;
                break;
            case TimerPhase.Running:
                _accumulated = Elapsed;
                _startedAt = null;
                _phase = TimerPhase.Paused;
                break;
            case TimerPhase.Paused:
                _startedAt = DateTime.UtcNow;
                _phase = TimerPhase.Running;
                break;
            case TimerPhase.Finished:
                StopAlarm();
                _accumulated = TimeSpan.Zero;
                _startedAt = DateTime.UtcNow;
                _phase = TimerPhase.Running;
                break;
        }
        UpdateUi();
    }

    private void OnResetClick(object sender, RoutedEventArgs e)
    {
        if (_phase == TimerPhase.Picker)
        {
            _picker.SetSelection(0, 0, 0);
            UpdateUi();
            return;
        }
        CancelToPicker();
        UpdateUi();
    }

    private void OnCloseClick(object sender, RoutedEventArgs e)
    {
        CancelToPicker();
        UpdateUi();
        Hide();
    }

    private void CancelToPicker()
    {
        StopAlarm();
        _phase = TimerPhase.Picker;
        _accumulated = TimeSpan.Zero;
        _startedAt = null;
        _picker.SetSelection(_selection.Hours, _selection.Minutes, _selection.Seconds);
    }

    private void StartAlarm()
    {
        StopAlarm();
        if (System.IO.File.Exists(AlarmSoundPath))
        {
            Native.PlaySound(AlarmSoundPath, IntPtr.Zero, Native.SND_FILENAME | Native.SND_ASYNC | Native.SND_LOOP | Native.SND_NODEFAULT);
            _alarmPlaying = true;
        }
        else
        {
            Native.MessageBeep(Native.MB_ICONASTERISK);
        }
        _alarmTimer.Start();
    }

    private void StopAlarm()
    {
        _alarmTimer.Stop();
        if (!_alarmPlaying) return;
        _alarmPlaying = false;
        Native.PlaySound(null, IntPtr.Zero, 0);
    }

    private void OnTick()
    {
        if (_phase != TimerPhase.Running) return;
        if (_countdown && Elapsed >= _countdownTotal)
        {
            _phase = TimerPhase.Finished;
            _accumulated = _countdownTotal;
            _startedAt = null;
            StartAlarm();
        }
        UpdateUi();
    }

    private void UpdateUi()
    {
        switch (_phase)
        {
            case TimerPhase.Picker:
            {
                var zero = _picker.Selection == TimeSpan.Zero;
                ModeLabel.Text = zero ? "正计时" : "倒计时";
                ModeLabel.Foreground = Theme.Brush(Theme.Muted);
                _picker.SetDisplay(_picker.Hours, _picker.Minutes, _picker.Seconds, compact: false, Theme.Text);
                break;
            }
            case TimerPhase.Finished:
            {
                ModeLabel.Text = "时间到！";
                ModeLabel.Foreground = Theme.Brush(Theme.Danger);
                _picker.SetDisplay(0, 0, 0, compact: true, Theme.Danger);
                break;
            }
            default:
            {
                ModeLabel.Text = _countdown ? "倒计时" : "正计时";
                ModeLabel.Foreground = Theme.Brush(Theme.Muted);
                int totalSeconds;
                if (_countdown)
                {
                    totalSeconds = (int)Math.Ceiling(Remaining.TotalSeconds);
                }
                else
                {
                    totalSeconds = (int)Math.Floor(Elapsed.TotalSeconds);
                }
                totalSeconds = Math.Clamp(totalSeconds, 0, 99 * 3600 + 59 * 60 + 59);
                var h = totalSeconds / 3600;
                var m = totalSeconds / 60 % 60;
                var s = totalSeconds % 60;
                var color = _phase == TimerPhase.Running ? Theme.Accent : Theme.Text;
                _picker.SetDisplay(h, m, s, compact: true, color);
                break;
            }
        }
        PlayIcon.Glyph = _phase == TimerPhase.Running ? "\uE769" : "\uE768";
    }
}
