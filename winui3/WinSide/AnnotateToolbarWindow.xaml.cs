using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using Windows.Graphics;
using WinSide.Interop;
using WinSide.Services;

namespace WinSide;

/// <summary>
/// Floating WinUI toolbar for the live annotation overlay. The ink itself is
/// rendered by the Rust core (full-screen layered window); this window only
/// drives it through the <c>winside_annotate_*</c> exports.
/// </summary>
public sealed partial class AnnotateToolbarWindow : Window
{
    // 0.85 (first pass) * 0.7 (another 30% smaller) of the 60 dp button /
    // 420x76 dp toolbar design units.
    private const double ButtonDip = 36;
    private const double ButtonGapDip = 5; // must match ButtonStack Spacing in XAML
    private const double CornerDip = 8;
    private const double WindowWidthDip = 209;
    private const double WindowHeightDip = 47;
    private const double IconDip = 13;
    private const double LabelDip = 6.5;

    private readonly record struct Item(int Code, string Glyph, string Label);

    private static readonly Item[] Items =
    [
        new(0, "\uE8B0", "选择"),
        new(1, "\uE70F", "笔"),
        new(2, "\uE75C", "橡皮"),
        new(3, "\uE7A7", "撤销"),
        new(5, "\uE711", "退出"),
    ];

    private static readonly Windows.UI.Color[] Swatches =
    [
        Windows.UI.Color.FromArgb(255, 239, 68, 68),
        Windows.UI.Color.FromArgb(255, 250, 204, 21),
        Windows.UI.Color.FromArgb(255, 52, 211, 153),
        Windows.UI.Color.FromArgb(255, 56, 189, 248),
        Windows.UI.Color.FromArgb(255, 248, 250, 252),
    ];

    private static readonly double[] WidthDots = [3, 5, 8];

    private readonly IntPtr _hwnd;
    private readonly AppWindow _appWindow;
    private readonly Border[] _cards = new Border[Items.Length];
    private readonly FontIcon[] _icons = new FontIcon[Items.Length];
    private readonly TextBlock[] _labels = new TextBlock[Items.Length];
    private readonly Border?[] _swatchCells = new Border?[Swatches.Length];
    private readonly Border?[] _widthCells = new Border?[3];

    private int _tool = 1;
    private int _colorIndex;
    private int _widthIndex;
    private int _hover = -1;
    private int _press = -1;
    private bool _tracking;
    private bool _dragging;
    private bool _closing;
    private Point _pressPoint;
    private Point _lastPoint;
    private int _dragLeft;
    private int _dragTop;
    private double _dragScale = 1.0;
    private Flyout? _paletteFlyout;
    private Flyout? _clearFlyout;
    private Slider? _clearSlider;
    private bool _clearResetting;
    private double _clearProgress;
    private double _scale = 1.0;

    public AnnotateToolbarWindow()
    {
        InitializeComponent();
        // Must match TOOLBAR_TITLE in winside-core/src/annotate.rs.
        Title = "WinSide 批注工具";
        BuildButtons();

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
        var exStyle = Native.GetWindowStyle(_hwnd, Native.GWL_EXSTYLE).ToInt64();
        Native.SetWindowStyle(_hwnd, Native.GWL_EXSTYLE, new IntPtr(exStyle | Native.WS_EX_TOOLWINDOW));
        WindowHelper.ApplyBorderlessDarkFrame(_hwnd);

        _tool = RustCore.AnnotateGetTool();
        if (_tool < 0) _tool = 1;
        UpdateVisuals();

        Root.PointerPressed += OnRootPointerPressed;
        Root.PointerMoved += OnRootPointerMoved;
        Root.PointerReleased += OnRootPointerReleased;
        Root.PointerExited += (_, _) =>
        {
            if (_press >= 0) return;
            _hover = -1;
            UpdateVisuals();
        };
        Root.PointerCaptureLost += (_, _) =>
        {
            _press = -1;
            _tracking = false;
            _dragging = false;
            UpdateVisuals();
        };
        Root.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Escape)
            {
                RustCore.AnnotateStop();
                e.Handled = true;
            }
        };
        Closed += (_, _) =>
        {
            if (!_closing) RustCore.AnnotateStop();
        };
    }

    private void BuildButtons()
    {
        for (var i = 0; i < Items.Length; i++)
        {
            var item = Items[i];
            var stack = new StackPanel
            {
                Orientation = Orientation.Vertical,
                Spacing = 0,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
            };
            var icon = new FontIcon
            {
                Glyph = item.Glyph,
                FontSize = IconDip,
                HorizontalAlignment = HorizontalAlignment.Center,
            };
            var label = new TextBlock
            {
                Text = item.Label,
                FontSize = LabelDip,
                HorizontalAlignment = HorizontalAlignment.Center,
            };
            stack.Children.Add(icon);
            stack.Children.Add(label);

            var card = new Border
            {
                Width = ButtonDip,
                Height = ButtonDip,
                CornerRadius = new CornerRadius(CornerDip),
                BorderThickness = new Thickness(1),
                Child = stack,
            };
            _cards[i] = card;
            _icons[i] = icon;
            _labels[i] = label;
            ButtonStack.Children.Add(card);
        }
    }

    private void UpdateVisuals()
    {
        for (var i = 0; i < Items.Length; i++)
        {
            var code = Items[i].Code;
            var active = code is 0 or 1 or 2 && code == _tool;
            var hot = i == _hover;
            var pressed = i == _press;
            Windows.UI.Color bg, border, fg;
            if (code == 5 && hot)
            {
                bg = Theme.CardActive;
                border = Theme.Danger;
                fg = Theme.Danger;
            }
            else if (pressed)
            {
                bg = Theme.CardActive;
                border = Theme.Accent;
                fg = Theme.Text;
            }
            else if (active)
            {
                bg = Theme.AccentSoft;
                border = Theme.Accent;
                fg = Theme.Accent;
            }
            else if (hot)
            {
                bg = Theme.CardHover;
                border = Theme.Border;
                fg = Theme.Text;
            }
            else
            {
                bg = Theme.Card;
                border = Theme.Border;
                fg = Theme.Muted;
            }
            _cards[i].Background = Theme.Brush(bg);
            _cards[i].BorderBrush = Theme.Brush(border);
            _icons[i].Foreground = Theme.Brush(fg);
            _labels[i].Foreground = Theme.Brush(fg);
        }
    }

    private int HitIndex(Point pt)
    {
        for (var i = 0; i < _cards.Length; i++)
        {
            var card = _cards[i];
            var bounds = card
                .TransformToVisual(Root)
                .TransformBounds(new Rect(0, 0, card.ActualWidth, card.ActualHeight));
            if (bounds.Contains(pt)) return i;
        }
        return -1;
    }

    private void OnRootPointerPressed(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(Root);
        _press = HitIndex(pt.Position);
        _tracking = true;
        _dragging = false;
        _pressPoint = pt.Position;
        _lastPoint = pt.Position;
        _dragScale = Root.XamlRoot?.RasterizationScale ?? _scale;
        Native.GetWindowRect(_hwnd, out var rc);
        _dragLeft = rc.Left;
        _dragTop = rc.Top;
        Root.CapturePointer(e.Pointer);
        UpdateVisuals();
    }

    private void OnRootPointerMoved(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(Root);
        // Ignore hover/stale moves that arrive while the button is not actually held.
        if (_tracking && !pt.IsInContact && !pt.Properties.IsLeftButtonPressed) return;
        var cur = pt.Position;
        if (_tracking && !_dragging)
        {
            var dx = (cur.X - _pressPoint.X) * _dragScale;
            var dy = (cur.Y - _pressPoint.Y) * _dragScale;
            if (Math.Abs(dx) + Math.Abs(dy) >= 6)
            {
                // Pressed and dragged (on a button or on the toolbar background):
                // move the window with the pointer instead of firing the button.
                _dragging = true;
                _press = -1;
                _hover = -1;
                UpdateVisuals();
                _paletteFlyout?.Hide();
                _clearFlyout?.Hide();
            }
        }
        if (_dragging)
        {
            DragByPointer(cur);
            return;
        }
        if (_press < 0)
        {
            var hit = HitIndex(cur);
            if (hit != _hover)
            {
                _hover = hit;
                UpdateVisuals();
            }
        }
    }

    /// <summary>
    /// Moves the window by the pointer movement since the previous event.
    /// Pointer positions come from XAML (works for touch and pen, unlike
    /// GetCursorPos) and the move is applied synchronously with SetWindowPos:
    /// AppWindow.Move is asynchronous, which made the drag jitter on touch.
    /// </summary>
    private void DragByPointer(Point cur)
    {
        var dx = (int)Math.Round((cur.X - _lastPoint.X) * _dragScale);
        var dy = (int)Math.Round((cur.Y - _lastPoint.Y) * _dragScale);
        if (dx == 0 && dy == 0) return;
        _lastPoint = cur;
        var monitor = MonitorHelper.Primary();
        var w = (int)Math.Round(WindowWidthDip * _scale);
        var h = (int)Math.Round(WindowHeightDip * _scale);
        _dragLeft = Math.Clamp(_dragLeft + dx, monitor.Work.Left, Math.Max(monitor.Work.Left, monitor.Work.Right - w));
        _dragTop = Math.Clamp(_dragTop + dy, monitor.Work.Top, Math.Max(monitor.Work.Top, monitor.Work.Bottom - h));
        WindowHelper.MoveTo(_hwnd, _dragLeft, _dragTop);
    }

    private void OnRootPointerReleased(object sender, PointerRoutedEventArgs e)
    {
        var pressed = _press;
        var wasDragging = _dragging;
        _press = -1;
        _tracking = false;
        _dragging = false;
        Root.ReleasePointerCapture(e.Pointer);
        var pt = e.GetCurrentPoint(Root).Position;
        if (wasDragging) DragByPointer(pt);
        UpdateVisuals();
        if (pressed >= 0 && !wasDragging && HitIndex(pt) == pressed) Execute(pressed);
    }

    private void Execute(int index)
    {
        switch (Items[index].Code)
        {
            case 0:
                SetTool(0);
                break;
            case 1:
                if (_tool != 1) SetTool(1);
                else ShowPalette();
                break;
            case 2:
                if (_tool != 2) SetTool(2);
                else ShowClear();
                break;
            case 3:
                RustCore.AnnotateUndo();
                FocusOverlay();
                break;
            case 5:
                RustCore.AnnotateStop();
                break;
        }
    }

    private void SetTool(int tool)
    {
        RustCore.AnnotateSetTool(tool);
        _tool = tool;
        UpdateVisuals();
        FocusOverlay();
    }

    /// <summary>Gives keyboard focus back to the overlay and keeps the toolbar on top of it.</summary>
    private void FocusOverlay()
    {
        RustCore.AnnotateFocus();
        RaiseAboveOverlay();
    }

    public void RaiseAboveOverlay()
    {
        Native.SetWindowPos(
            _hwnd,
            Native.HWND_TOPMOST,
            0,
            0,
            0,
            0,
            Native.SWP_NOMOVE | Native.SWP_NOSIZE | Native.SWP_NOACTIVATE);
    }

    private void ShowPalette()
    {
        _paletteFlyout ??= BuildPaletteFlyout();
        UpdatePaletteVisuals();
        _paletteFlyout.ShowAt(_cards[1]);
    }

    private Flyout BuildPaletteFlyout()
    {
        var panel = new StackPanel { Spacing = 7 };

        var colors = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        for (var i = 0; i < Swatches.Length; i++)
        {
            var index = i;
            var dot = new Microsoft.UI.Xaml.Shapes.Ellipse
            {
                Width = 13,
                Height = 13,
                Fill = new SolidColorBrush(Swatches[i]),
            };
            var cell = new Border
            {
                Width = 21,
                Height = 21,
                CornerRadius = new CornerRadius(10.5),
                BorderThickness = new Thickness(1.5),
                Child = dot,
            };
            cell.Tapped += (_, _) =>
            {
                RustCore.AnnotateSetColor(index);
                _colorIndex = index;
                UpdatePaletteVisuals();
                _paletteFlyout?.Hide();
                FocusOverlay();
            };
            _swatchCells[i] = cell;
            colors.Children.Add(cell);
        }
        panel.Children.Add(colors);

        var widths = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        for (var i = 0; i < 3; i++)
        {
            var index = i;
            var dot = new Microsoft.UI.Xaml.Shapes.Ellipse
            {
                Width = WidthDots[i],
                Height = WidthDots[i],
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
            };
            var cell = new Border
            {
                Width = 25,
                Height = 21,
                CornerRadius = new CornerRadius(6),
                BorderThickness = new Thickness(1),
                Child = dot,
            };
            cell.Tapped += (_, _) =>
            {
                RustCore.AnnotateSetWidth(index);
                _widthIndex = index;
                UpdatePaletteVisuals();
                _paletteFlyout?.Hide();
                FocusOverlay();
            };
            _widthCells[i] = cell;
            widths.Children.Add(cell);
        }
        panel.Children.Add(widths);

        var flyout = new Flyout
        {
            Content = panel,
            Placement = FlyoutPlacementMode.Top,
            ShouldConstrainToRootBounds = false,
        };
        flyout.Closed += (_, _) => FocusOverlay();
        return flyout;
    }

    private void UpdatePaletteVisuals()
    {
        for (var i = 0; i < _swatchCells.Length; i++)
        {
            var cell = _swatchCells[i];
            if (cell is null) continue;
            cell.BorderBrush = Theme.Brush(i == _colorIndex ? Theme.Accent : Theme.Border);
        }
        for (var i = 0; i < _widthCells.Length; i++)
        {
            var cell = _widthCells[i];
            if (cell is null) continue;
            var selected = i == _widthIndex;
            cell.Background = Theme.Brush(selected ? Theme.AccentSoft : Theme.Card);
            cell.BorderBrush = Theme.Brush(selected ? Theme.Accent : Theme.Border);
            if (cell.Child is Microsoft.UI.Xaml.Shapes.Ellipse dot)
            {
                dot.Fill = Theme.Brush(selected ? Theme.Accent : Theme.Muted);
            }
        }
    }

    private void ShowClear()
    {
        _clearFlyout ??= BuildClearFlyout();
        ResetClearSlider();
        _clearFlyout.ShowAt(_cards[2]);
    }

    private Flyout BuildClearFlyout()
    {
        var panel = new StackPanel { Spacing = 2, Width = 136 };
        panel.Children.Add(new TextBlock
        {
            Text = "滑动清屏",
            FontSize = 9,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            HorizontalAlignment = HorizontalAlignment.Center,
        });

        // Native WinUI Slider: its built-in input handling copes with touch;
        // our custom pointer-tracked slider jittered on the touch screen.
        var slider = new Slider
        {
            Minimum = 0,
            Maximum = 100,
            StepFrequency = 1,
            Value = 0,
            Width = 120,
            Height = 28,
            Margin = new Thickness(0, -2, 0, -2),
            HorizontalAlignment = HorizontalAlignment.Center,
            IsThumbToolTipEnabled = false,
            UseSystemFocusVisuals = false,
            IsTabStop = false,
        };
        slider.ValueChanged += (_, e) =>
        {
            if (_clearResetting) return;
            _clearProgress = Math.Clamp(e.NewValue / 100.0, 0, 1);
        };
        slider.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, _) => FinishClearDrag()), true);
        slider.AddHandler(UIElement.PointerCaptureLostEvent, new PointerEventHandler((_, _) => FinishClearDrag()), true);
        _clearSlider = slider;
        panel.Children.Add(slider);

        panel.Children.Add(new TextBlock
        {
            Text = "向右拖动滑块清空笔迹",
            FontSize = 6.5,
            Foreground = Theme.Brush(Theme.Muted),
            HorizontalAlignment = HorizontalAlignment.Center,
        });

        var flyout = new Flyout
        {
            Content = panel,
            Placement = FlyoutPlacementMode.Top,
            ShouldConstrainToRootBounds = false,
        };
        flyout.Closed += (_, _) =>
        {
            ResetClearSlider();
            FocusOverlay();
        };
        return flyout;
    }

    /// <summary>Called when the slider drag ends: clear the ink if dragged far enough.</summary>
    private void FinishClearDrag()
    {
        var progress = _clearProgress;
        ResetClearSlider();
        if (progress < 0.9) return;
        RustCore.AnnotateClear();
        RustCore.AnnotateSetTool(1);
        _tool = 1;
        UpdateVisuals();
        _clearFlyout?.Hide();
        FocusOverlay();
    }

    private void ResetClearSlider()
    {
        _clearProgress = 0;
        if (_clearSlider is null) return;
        _clearResetting = true;
        _clearSlider.Value = 0;
        _clearResetting = false;
    }

    /// <summary>Places the toolbar near the docked edge, vertically centred.</summary>
    public void ShowFor(bool leftEdge)
    {
        var monitor = MonitorHelper.Primary();
        var scale = monitor.Scale;
        _scale = scale;
        var w = (int)Math.Round(WindowWidthDip * scale);
        var h = (int)Math.Round(WindowHeightDip * scale);
        _appWindow.Resize(new SizeInt32(w, h));
        WindowHelper.ApplyPanelRegion(_hwnd, w, h, (int)Math.Round(14 * scale), true, true);
        var margin = (int)Math.Round(28 * scale);
        var workHeight = monitor.Work.Bottom - monitor.Work.Top;
        var x = leftEdge ? monitor.Work.Left + margin : monitor.Work.Right - w - margin;
        var y = monitor.Work.Top + (workHeight - h) / 2;
        Native.SetWindowPos(_hwnd, Native.HWND_TOPMOST, x, y, w, h, Native.SWP_NOACTIVATE);
        EnableNativeDragRegions(w, h);
    }

    /// <summary>
    /// Marks the toolbar surface as a native window caption so the system drags
    /// the window (smooth with touch/pen too), while the five button tiles are
    /// "passthrough" regions so they still receive XAML clicks. Dragging from a
    /// button itself keeps using the pointer-based drag in this window.
    /// </summary>
    private void EnableNativeDragRegions(int w, int h)
    {
        try
        {
            var source = Microsoft.UI.Input.InputNonClientPointerSource.GetForWindowId(_appWindow.Id);
            source.SetRegionRects(
                Microsoft.UI.Input.NonClientRegionKind.Caption,
                [new RectInt32(0, 0, w, h)]);

            var total = Items.Length * ButtonDip + (Items.Length - 1) * ButtonGapDip;
            var left0 = (WindowWidthDip - total) / 2.0;
            var top = (WindowHeightDip - ButtonDip) / 2.0;
            var rects = new RectInt32[Items.Length];
            for (var i = 0; i < Items.Length; i++)
            {
                var x = left0 + i * (ButtonDip + ButtonGapDip);
                rects[i] = new RectInt32(
                    (int)Math.Round(x * _scale),
                    (int)Math.Round(top * _scale),
                    (int)Math.Round(ButtonDip * _scale),
                    (int)Math.Round(ButtonDip * _scale));
            }
            source.SetRegionRects(Microsoft.UI.Input.NonClientRegionKind.Passthrough, rects);
        }
        catch
        {
            // Older systems: the XAML pointer drag below handles the whole window.
        }
    }

    public void Shutdown()
    {
        if (_closing) return;
        _closing = true;
        _paletteFlyout?.Hide();
        _clearFlyout?.Hide();
        try
        {
            Close();
        }
        catch
        {
            // ignore
        }
    }
}
