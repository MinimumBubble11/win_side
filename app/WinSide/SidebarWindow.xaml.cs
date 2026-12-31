using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using WinSide.Interop;
using WinSide.Services;
using Windows.UI;

namespace WinSide;

public sealed partial class SidebarWindow : Window
{
    // Same feedback the Windows volume flyout plays after a volume change.
    private const string VolumeFeedbackSoundPath = @"C:\Windows\Media\Windows Background.wav";
    private const int SlideMs = 200;

    private readonly ConfigStore _store;
    private readonly SystemMonitor _monitor = new();
    private readonly AppBarInterop _appbar;
    private readonly DispatcherTimer _tick = new() { Interval = TimeSpan.FromSeconds(1) };

    private IntPtr _hwnd;
    private AppWindow? _appWindow;
    private bool _expanded;
    private bool _showSettings;
    private bool _syncingSliders;
    private bool _slidersReady;
    private bool _muted;
    private bool _volumeChanged;

    // Last geometry computed by ApplyLayout, used by the slide animation.
    private int _barX, _barTop, _barW, _barH;
    private bool _barTopmost;
    private Microsoft.UI.Dispatching.DispatcherQueueTimer? _slideTimer;
    private System.Diagnostics.Stopwatch? _slideClock;
    private int _slideFromX, _slideToX, _slideY, _slideW, _slideH, _slideMs;
    private bool _slideTopmost;
    private Action? _slideDone;
    private EventHandler<object>? _slideReadyHandler;

    private ProgressBar? _cpuBar, _memBar, _diskBar;
    private TextBlock? _cpuText, _memText, _diskText;
    private TextBlock? _widthLabel;
    private Button? _edgeLeftButton, _edgeRightButton, _modeAppBarButton, _modeOverlayButton;

    public bool IsExpanded => _expanded;
    public bool IsLeft => _store.Config.IsLeft;

    public SidebarWindow(ConfigStore store)
    {
        _store = store;
        InitializeComponent();
        Title = "WinSide";
        ConfigureWindow();
        _appbar = new AppBarInterop(_hwnd);
        ShowPage();
        UpdateHeader();
        InitSliders();
        WireVolumeFeedback();
        UpdateClock();
        _tick.Tick += (_, _) =>
        {
            UpdateClock();
            UpdateMetrics();
        };
        _tick.Start();
        UpdateMetrics();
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
        }
        WindowHelper.ApplyBorderlessDarkFrame(_hwnd);
    }

    public void ShowExpanded(bool left)
    {
        _store.Config.Edge = left ? "left" : "right";
        _store.Config.StartCollapsed = false;
        _store.Save();
        var wasExpanded = _expanded;
        // Coming back from collapsed state always lands on the default page (tools)
        // scrolled to the top.
        if (!_expanded)
        {
            _showSettings = false;
            UpdateHeader();
            ShowPage();
        }
        _expanded = true;
        ApplyLayout(show: false);
        if (!wasExpanded && WindowHelper.AnimationsEnabled())
        {
            // Pop out from the docked screen edge.
            var monitor = MonitorHelper.Primary();
            var startX = IsLeft ? monitor.Monitor.Left - _barW : monitor.Monitor.Right;
            WindowHelper.Position(_hwnd, startX, _barTop, _barW, _barH, _barTopmost, show: true);
            Native.SetForegroundWindow(_hwnd);
            ScrollToTop();
            App.Current.UpdateShell();
            StartSlideWhenRendered(startX, _barX, _barTop, _barW, _barH, _barTopmost, SlideMs, null);
            return;
        }
        WindowHelper.Position(_hwnd, _barX, _barTop, _barW, _barH, _barTopmost, show: true);
        Native.SetForegroundWindow(_hwnd);
        ScrollToTop();
        App.Current.UpdateShell();
    }

    /// <summary>
    /// Waits for the panel to render a frame at its off-screen start position
    /// before sliding, so it slides in with its content instead of as an empty
    /// black rectangle.
    /// </summary>
    private void StartSlideWhenRendered(int fromX, int toX, int y, int w, int h, bool topmost, int milliseconds, Action? done)
    {
        StopSlide();
        var frames = 0;
        EventHandler<object>? handler = null;
        handler = (_, _) =>
        {
            if (++frames < 2) return;
            Microsoft.UI.Xaml.Media.CompositionTarget.Rendering -= handler;
            _slideReadyHandler = null;
            StartSlide(fromX, toX, y, w, h, topmost, milliseconds, done);
        };
        _slideReadyHandler = handler;
        Microsoft.UI.Xaml.Media.CompositionTarget.Rendering += handler;
    }

    /// <summary>Slides the window horizontally with an ease-out curve, then runs <paramref name="done"/>.</summary>
    private void StartSlide(int fromX, int toX, int y, int w, int h, bool topmost, int milliseconds, Action? done)
    {
        StopSlide();
        _slideFromX = fromX;
        _slideToX = toX;
        _slideY = y;
        _slideW = w;
        _slideH = h;
        _slideTopmost = topmost;
        _slideMs = Math.Max(1, milliseconds);
        _slideDone = done;
        _slideClock = System.Diagnostics.Stopwatch.StartNew();
        _slideTimer ??= DispatcherQueue.CreateTimer();
        _slideTimer.Interval = TimeSpan.FromMilliseconds(15);
        _slideTimer.Tick -= OnSlideTick;
        _slideTimer.Tick += OnSlideTick;
        _slideTimer.Start();
    }

    private void OnSlideTick(Microsoft.UI.Dispatching.DispatcherQueueTimer sender, object args)
    {
        var t = Math.Clamp(_slideClock!.ElapsedMilliseconds / (double)_slideMs, 0, 1);
        var eased = 1 - Math.Pow(1 - t, 3);
        var x = (int)Math.Round(_slideFromX + (_slideToX - _slideFromX) * eased);
        WindowHelper.Position(_hwnd, x, _slideY, _slideW, _slideH, _slideTopmost, show: true);
        if (t < 1) return;
        var done = _slideDone;
        StopSlide();
        done?.Invoke();
    }

    /// <summary>Stops a running slide without running its completion action.</summary>
    private void StopSlide()
    {
        if (_slideReadyHandler is { } pending)
        {
            Microsoft.UI.Xaml.Media.CompositionTarget.Rendering -= pending;
            _slideReadyHandler = null;
        }
        _slideTimer?.Stop();
        _slideClock = null;
        _slideDone = null;
    }

    private void ScrollToTop()
    {
        try
        {
            PageScroll.ChangeView(null, 0, null, true);
        }
        catch
        {
            // ignore
        }
    }

    public void Collapse() => Collapse(animate: true);

    /// <summary>Collapses the sidebar; when animating it slides off the screen edge first.</summary>
    public void Collapse(bool animate)
    {
        _expanded = false;
        _store.Config.StartCollapsed = true;
        _store.Save();
        StopSlide();
        if (animate && WindowHelper.AnimationsEnabled() && Native.IsWindowVisible(_hwnd) && _barW > 0)
        {
            var monitor = MonitorHelper.Primary();
            var endX = IsLeft ? monitor.Monitor.Left - _barW : monitor.Monitor.Right;
            Native.GetWindowRect(_hwnd, out var rc);
            if (rc.Left != endX)
            {
                StartSlide(rc.Left, endX, rc.Top, rc.Width, rc.Height, _barTopmost, SlideMs, FinishCollapse);
                return;
            }
        }
        FinishCollapse();
    }

    private void FinishCollapse()
    {
        _appbar.Remove();
        Native.ShowWindow(_hwnd, Native.SW_HIDE);
        App.Current.UpdateShell();
    }

    /// <summary>Removes the AppBar and hides the window without touching the saved state.</summary>
    public void Shutdown()
    {
        StopSlide();
        _appbar.Remove();
        _tick.Stop();
        Native.ShowWindow(_hwnd, Native.SW_HIDE);
    }

    public void ApplyLayout(bool show)
    {
        StopSlide();
        var monitor = MonitorHelper.Primary();
        var scale = monitor.Scale;
        var isLeft = _store.Config.IsLeft;
        var width = Math.Max(120, (int)Math.Round(_store.Config.WidthDip * scale));
        var monitorRect = monitor.Monitor;
        var ratioHeight = Math.Max(160, (int)Math.Round(monitorRect.Height * 0.542));
        // Make sure the teaching-tools and quick-tools cards are not clipped on
        // small-DPI-height screens (e.g. 1920x1080 @150% = 720 dip tall); the
        // system-status card below can still scroll.
        var neededHeight = RequiredTopContentHeight(scale);
        var height = Math.Min(monitor.Work.Height, Math.Max(ratioHeight, neededHeight));
        var maxTop = Math.Max(monitorRect.Top, monitorRect.Bottom - height);
        var top = Math.Clamp(monitorRect.Top + (monitorRect.Height - height) / 2, monitorRect.Top, maxTop);
        var x = isLeft ? monitorRect.Left : monitorRect.Right - width;

        if (_expanded && _store.Config.IsAppBar)
        {
            _appbar.Remove();
            var clean = MonitorHelper.Primary();
            var bar = new Native.RECT
            {
                Left = isLeft ? clean.Work.Left : clean.Work.Right - width,
                Top = clean.Work.Top,
                Right = isLeft ? clean.Work.Left + width : clean.Work.Right,
                Bottom = clean.Work.Bottom,
            };
            _appbar.Register(isLeft ? 0 : 2, bar);
        }
        else
        {
            _appbar.Remove();
        }

        var overlay = !_store.Config.IsAppBar;
        _barX = x;
        _barTop = top;
        _barW = width;
        _barH = height;
        _barTopmost = overlay;
        WindowHelper.Position(_hwnd, x, top, width, height, topmost: overlay, show: show && _expanded);
        WindowHelper.ApplyPanelRegion(_hwnd, width, height, (int)Math.Round(16 * scale), !isLeft, isLeft);
        CollapseIcon.Glyph = isLeft ? "\uE76B" : "\uE76C";
    }

    /// <summary>
    /// Pixel height needed to fully show the header, the first two cards of the
    /// current page and the dock bar (the rest of the page stays scrollable).
    /// </summary>
    private int RequiredTopContentHeight(double scale)
    {
        try
        {
            var widthDip = _store.Config.WidthDip;
            Root.Measure(new Windows.Foundation.Size(widthDip, double.PositiveInfinity));
            var full = Root.DesiredSize.Height;
            var avail = Math.Max(1, widthDip - 24); // ScrollViewer horizontal padding
            double overflow = 0;
            for (var i = 2; i < PageHost.Children.Count; i++)
            {
                if (PageHost.Children[i] is FrameworkElement extra)
                {
                    extra.Measure(new Windows.Foundation.Size(avail, double.PositiveInfinity));
                    overflow += extra.DesiredSize.Height + PageHost.Spacing;
                }
            }
            var neededDip = Math.Max(0, full - overflow);
            return (int)Math.Ceiling(neededDip * scale);
        }
        catch
        {
            return 0;
        }
    }

    private void OnCollapseClick(object sender, RoutedEventArgs e) => Collapse();

    private void OnSettingsClick(object sender, RoutedEventArgs e)
    {
        _showSettings = !_showSettings;
        UpdateHeader();
        ShowPage();
        if (_expanded) ApplyLayout(show: true);
    }

    private void UpdateHeader()
    {
        SettingsLabel.Text = _showSettings ? "返回" : "设置";
        SettingsIcon.Glyph = _showSettings ? "\uE72B" : "\uE713";
        DockPanel.Visibility = _showSettings ? Visibility.Collapsed : Visibility.Visible;
    }

    private void UpdateClock()
    {
        var now = DateTime.Now;
        ClockText.Text = now.ToString("HH:mm");
        string[] weekdays = ["日", "一", "二", "三", "四", "五", "六"];
        DateText.Text = $"{now:MM-dd} 星期{weekdays[(int)now.DayOfWeek]}";
    }

    private void InitSliders()
    {
        _syncingSliders = true;
        var volume = RustCore.GetVolume();
        if (volume is { } v)
        {
            VolumeSlider.Value = Math.Round(Math.Clamp(v, 0f, 1f) * 100);
        }
        else
        {
            VolumeSlider.IsEnabled = false;
            VolumeButton.IsEnabled = false;
            VolumeIcon.Opacity = 0.35;
        }
        _muted = RustCore.GetMute() == true;
        UpdateVolumeVisuals();
        _syncingSliders = false;
        _slidersReady = true;
    }

    private void OnVolumeChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (!_slidersReady || _syncingSliders) return;
        _volumeChanged = true;
        RustCore.SetVolume((float)(e.NewValue / 100.0));
        if (e.NewValue > 0 && _muted)
        {
            _muted = false;
            RustCore.SetMute(false);
            UpdateVolumeVisuals();
        }
    }

    private void OnVolumeButtonClick(object sender, RoutedEventArgs e)
    {
        var target = !_muted;
        if (!RustCore.SetMute(target)) return;
        _muted = target;
        UpdateVolumeVisuals();
    }

    /// <summary>Plays the volume feedback sound once the slider is let go, like the Windows volume flyout.</summary>
    private void WireVolumeFeedback()
    {
        VolumeSlider.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, _) => FinishVolumeDrag()), true);
        VolumeSlider.AddHandler(UIElement.PointerCaptureLostEvent, new PointerEventHandler((_, _) => FinishVolumeDrag()), true);
    }

    private void FinishVolumeDrag()
    {
        if (!_volumeChanged) return;
        _volumeChanged = false;
        if (!System.IO.File.Exists(VolumeFeedbackSoundPath)) return;
        Native.PlaySound(
            VolumeFeedbackSoundPath,
            IntPtr.Zero,
            Native.SND_FILENAME | Native.SND_ASYNC | Native.SND_NODEFAULT);
    }

    private void UpdateVolumeVisuals()
    {
        VolumeIcon.Glyph = _muted ? "\uE74F" : "\uE767";
        VolumeIcon.Foreground = Theme.Brush(_muted ? Theme.Danger : Theme.Text);
    }

    private void ShowPage()
    {
        if (_showSettings) BuildSettingsPage();
        else BuildToolsPage();
        ScrollToTop();
    }

    // ---------- Page builders ----------

    private static (Border Card, StackPanel Body) MakeCard(string title)
    {
        var body = new StackPanel { Spacing = 4 };
        body.Children.Add(new TextBlock
        {
            Text = title,
            FontSize = 12,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            Foreground = Theme.Brush(Theme.Muted),
            Margin = new Thickness(4, 0, 0, 2),
        });
        var card = new Border
        {
            Background = Theme.Brush(Theme.Card),
            CornerRadius = new CornerRadius(18),
            Padding = new Thickness(10, 12, 10, 10),
            Child = body,
        };
        return (card, body);
    }

    private static Grid NewTileGrid(int rows)
    {
        var grid = new Grid { ColumnSpacing = 4, RowSpacing = 4 };
        for (var c = 0; c < 4; c++)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        }
        for (var r = 0; r < rows; r++)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        }
        return grid;
    }

    /// <summary>Seewo-style vertical tile: rounded square icon with the label below.</summary>
    private static Button MakeGridTile(string glyph, string label, RoutedEventHandler click)
    {
        var iconBox = new Border
        {
            Width = 52,
            Height = 52,
            CornerRadius = new CornerRadius(16),
            Background = Theme.Brush(Theme.CardActive),
            HorizontalAlignment = HorizontalAlignment.Center,
            Child = new FontIcon { Glyph = glyph, FontSize = 22, Foreground = Theme.Brush(Theme.Text) },
        };
        var stack = new StackPanel { Spacing = 5, HorizontalAlignment = HorizontalAlignment.Center };
        stack.Children.Add(iconBox);
        stack.Children.Add(new TextBlock
        {
            Text = label,
            FontSize = 12,
            Foreground = Theme.Brush(Theme.Muted),
            HorizontalAlignment = HorizontalAlignment.Center,
            TextAlignment = TextAlignment.Center,
        });
        var button = new Button
        {
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
            BorderThickness = new Thickness(0),
            Padding = new Thickness(2, 6, 2, 4),
            CornerRadius = new CornerRadius(14),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Center,
            VerticalContentAlignment = VerticalAlignment.Center,
            Content = stack,
        };
        button.Click += click;
        return button;
    }

    private static void AddDescription(StackPanel body, string text)
    {
        body.Children.Add(new TextBlock
        {
            Text = text,
            FontSize = 12,
            TextWrapping = TextWrapping.Wrap,
            Foreground = Theme.Brush(Theme.Muted),
        });
    }

    private void BuildToolsPage()
    {
        PageHost.Children.Clear();

        // Teaching tools sit on top of the tools page.
        var (teachCard, teachBody) = MakeCard("授课工具");
        var teachGrid = NewTileGrid(1);
        var timerTile = MakeGridTile("\uE823", "计时器", (_, _) => App.Current.ShowTimer());
        var annotateTile = MakeGridTile("\uE70F", "随时批注", async (_, _) => await App.Current.StartAnnotationAsync());
        Grid.SetColumn(timerTile, 0);
        Grid.SetColumn(annotateTile, 1);
        teachGrid.Children.Add(timerTile);
        teachGrid.Children.Add(annotateTile);
        teachBody.Children.Add(teachGrid);
        PageHost.Children.Add(teachCard);

        var (quickCard, quickBody) = MakeCard("快捷工具");
        var grid = NewTileGrid(2);
        (string Glyph, string Label, string Target)[] actions =
        [
            ("\uE7C4", "任务管理器", "taskmgr.exe"),
            ("\uE70B", "记事本", "notepad.exe"),
            ("\uE8EF", "计算器", "calc.exe"),
            ("\uE790", "画图", "mspaint.exe"),
            ("\uE8B7", "资源管理器", "explorer.exe"),
            ("\uE713", "系统设置", "ms-settings:"),
        ];
        for (var i = 0; i < actions.Length; i++)
        {
            var a = actions[i];
            var tile = MakeGridTile(a.Glyph, a.Label, (_, _) => QuickActions.Launch(a.Target));
            Grid.SetRow(tile, i / 4);
            Grid.SetColumn(tile, i % 4);
            grid.Children.Add(tile);
        }
        var keyboardTile = MakeGridTile("\uE765", "虚拟键盘", (_, _) => QuickActions.ToggleTouchKeyboard());
        Grid.SetRow(keyboardTile, actions.Length / 4);
        Grid.SetColumn(keyboardTile, actions.Length % 4);
        grid.Children.Add(keyboardTile);
        quickBody.Children.Add(grid);
        PageHost.Children.Add(quickCard);

        var (sysCard, sysBody) = MakeCard("系统状态");
        (_cpuText, _cpuBar) = AddMetric(sysBody, "CPU", Theme.Accent);
        (_memText, _memBar) = AddMetric(sysBody, "内存", Windows.UI.Color.FromArgb(255, 52, 211, 153));
        (_diskText, _diskBar) = AddMetric(sysBody, "C 盘", Windows.UI.Color.FromArgb(255, 250, 204, 21));
        PageHost.Children.Add(sysCard);
        UpdateMetrics();
    }

    private static (TextBlock Value, ProgressBar Bar) AddMetric(StackPanel body, string label, Color color)
    {
        var row = new Grid();
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var name = new TextBlock { Text = label, FontSize = 14, Foreground = Theme.Brush(Theme.Text) };
        var value = new TextBlock { Text = "--", FontSize = 13, Foreground = Theme.Brush(Theme.Muted), HorizontalAlignment = HorizontalAlignment.Right };
        Grid.SetColumn(value, 1);
        row.Children.Add(name);
        row.Children.Add(value);
        body.Children.Add(row);
        var bar = new ProgressBar { Height = 8, Minimum = 0, Maximum = 100, Foreground = Theme.Brush(color), Background = Theme.Brush(Theme.CardHover), CornerRadius = new CornerRadius(4) };
        body.Children.Add(bar);
        return (value, bar);
    }

    private void BuildSettingsPage()
    {
        PageHost.Children.Clear();

        var (edgeCard, edgeBody) = MakeCard("展开位置");
        var edgeGrid = new Grid { ColumnSpacing = 8 };
        edgeGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        edgeGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _edgeRightButton = MakeSegment("右侧");
        _edgeLeftButton = MakeSegment("左侧");
        _edgeRightButton.Click += (_, _) => SetEdge(false);
        _edgeLeftButton.Click += (_, _) => SetEdge(true);
        Grid.SetColumn(_edgeRightButton, 0);
        Grid.SetColumn(_edgeLeftButton, 1);
        edgeGrid.Children.Add(_edgeRightButton);
        edgeGrid.Children.Add(_edgeLeftButton);
        edgeBody.Children.Add(edgeGrid);
        AddDescription(edgeBody, "左右两侧常驻小三角；这里决定侧栏从哪一侧展开。收起时小三角悬浮在屏幕边缘，不占用工作区。");
        PageHost.Children.Add(edgeCard);

        var (modeCard, modeBody) = MakeCard("停靠方式");
        var modeGrid = new Grid { ColumnSpacing = 8 };
        modeGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        modeGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _modeAppBarButton = MakeSegment("占用工作区");
        _modeOverlayButton = MakeSegment("悬浮覆盖");
        _modeAppBarButton.Click += (_, _) => SetDockMode(true);
        _modeOverlayButton.Click += (_, _) => SetDockMode(false);
        Grid.SetColumn(_modeAppBarButton, 0);
        Grid.SetColumn(_modeOverlayButton, 1);
        modeGrid.Children.Add(_modeAppBarButton);
        modeGrid.Children.Add(_modeOverlayButton);
        modeBody.Children.Add(modeGrid);
        AddDescription(modeBody, "占用工作区：最大化窗口会自动避让侧栏。悬浮覆盖：侧栏覆盖在窗口之上。");
        PageHost.Children.Add(modeCard);

        var (widthCard, widthBody) = MakeCard("展开宽度");
        var widthGrid = new Grid { ColumnSpacing = 10 };
        widthGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        widthGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var slider = new Slider
        {
            Minimum = 288,
            Maximum = 520,
            StepFrequency = 8,
            Value = _store.Config.WidthDip,
            VerticalAlignment = VerticalAlignment.Center,
        };
        _widthLabel = new TextBlock { Text = $"{_store.Config.WidthDip:0} dp", FontSize = 15, Foreground = Theme.Brush(Theme.Text), VerticalAlignment = VerticalAlignment.Center };
        Grid.SetColumn(_widthLabel, 1);
        slider.ValueChanged += (_, e) =>
        {
            _store.Config.WidthDip = Math.Round(e.NewValue);
            _store.Config.Sanitize();
            _widthLabel.Text = $"{_store.Config.WidthDip:0} dp";
            _store.Save();
            if (_expanded) ApplyLayout(show: true);
        };
        widthGrid.Children.Add(slider);
        widthGrid.Children.Add(_widthLabel);
        widthBody.Children.Add(widthGrid);
        AddDescription(widthBody, "默认 328 dp，大致对应参考占屏比例，可调 288–520 dp。");
        PageHost.Children.Add(widthCard);

        var (earCard, earBody) = MakeCard("小三角位置");
        var reset = new Button
        {
            Content = new TextBlock { Text = "重置两侧小三角到居中", FontSize = 14 },
            Height = 44,
            CornerRadius = new CornerRadius(12),
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        reset.Click += (_, _) =>
        {
            _store.Config.LeftEarY = 0.5;
            _store.Config.RightEarY = 0.5;
            _store.Save();
            App.Current.UpdateShell();
        };
        earBody.Children.Add(reset);
        AddDescription(earBody, "也可以直接按住侧边小三角上下拖动。");
        PageHost.Children.Add(earCard);

        var (autoCard, autoBody) = MakeCard("开机自启");
        var autoSwitch = new ToggleSwitch
        {
            IsOn = RustCore.GetAutostart(),
            Header = "登录 Windows 后自动启动 WinSide",
            OnContent = "已开启",
            OffContent = "已关闭",
        };
        autoSwitch.Toggled += (_, _) => RustCore.SetAutostart(autoSwitch.IsOn);
        autoBody.Children.Add(autoSwitch);
        PageHost.Children.Add(autoCard);

        var (fileCard, fileBody) = MakeCard("配置文件");
        fileBody.Children.Add(new TextBlock { Text = _store.Path, FontSize = 12, TextWrapping = TextWrapping.Wrap, Foreground = Theme.Brush(Theme.Muted) });
        var open = new Button
        {
            Content = new TextBlock { Text = "打开配置文件夹", FontSize = 14 },
            Height = 44,
            CornerRadius = new CornerRadius(12),
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        open.Click += (_, _) => QuickActions.OpenFolder(_store.Dir);
        fileBody.Children.Add(open);
        PageHost.Children.Add(fileCard);

        var (aboutCard, aboutBody) = MakeCard("关于");
        aboutBody.Children.Add(new TextBlock { Text = $"WinSide 0.3 · WinUI 3 + Rust Core {RustCore.Version()}", FontSize = 13, Foreground = Theme.Brush(Theme.Text) });
        aboutBody.Children.Add(new TextBlock { Text = "界面：WinUI 3；核心：Rust winside_core.dll（系统监控 / 音量 / AppBar / 圆角 / 托盘 / 透明批注）", FontSize = 12, TextWrapping = TextWrapping.Wrap, Foreground = Theme.Brush(Theme.Muted) });
        PageHost.Children.Add(aboutCard);

        UpdateSettingsVisuals();
    }

    private static Button MakeSegment(string text)
    {
        return new Button
        {
            Content = new TextBlock { Text = text, FontSize = 14, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold },
            Height = 44,
            Padding = new Thickness(0),
            CornerRadius = new CornerRadius(12),
            BorderThickness = new Thickness(1),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Center,
            VerticalContentAlignment = VerticalAlignment.Center,
        };
    }

    private void SetEdge(bool left)
    {
        _store.Config.Edge = left ? "left" : "right";
        _store.Save();
        UpdateSettingsVisuals();
        if (_expanded) ApplyLayout(show: true);
        App.Current.UpdateShell();
    }

    private void SetDockMode(bool appbar)
    {
        _store.Config.DockMode = appbar ? "appbar" : "overlay";
        _store.Save();
        UpdateSettingsVisuals();
        if (_expanded) ApplyLayout(show: true);
        App.Current.UpdateShell();
    }

    private void UpdateSettingsVisuals()
    {
        void Seg(Button? b, bool selected)
        {
            if (b is null) return;
            b.Background = new SolidColorBrush(selected ? Theme.Accent : Theme.Card);
            b.BorderBrush = new SolidColorBrush(selected ? Theme.Accent : Theme.Border);
            if (b.Content is TextBlock tb) tb.Foreground = new SolidColorBrush(selected ? Theme.Bg : Theme.Text);
        }
        Seg(_edgeLeftButton, _store.Config.IsLeft);
        Seg(_edgeRightButton, !_store.Config.IsLeft);
        Seg(_modeAppBarButton, _store.Config.IsAppBar);
        Seg(_modeOverlayButton, !_store.Config.IsAppBar);
    }

    private void UpdateMetrics()
    {
        var m = _monitor.Metrics;
        if (_cpuText is null || _memText is null || _diskText is null) return;
        _cpuText.Text = $"{m.CpuPercent:0}%";
        _memText.Text = $"{m.MemoryUsedGb:F1} / {m.MemoryTotalGb:F1} GB";
        _diskText.Text = $"剩余 {m.DiskFreeGb:F1} / {m.DiskTotalGb:F1} GB";
        _cpuBar!.Value = m.CpuPercent;
        _memBar!.Value = m.MemoryPercent;
        _diskBar!.Value = m.DiskPercent;
    }
}
