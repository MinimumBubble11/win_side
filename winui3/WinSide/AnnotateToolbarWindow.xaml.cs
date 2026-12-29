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
    private const double CornerDip = 8;
    private const double WindowWidthDip = 250;
    private const double WindowHeightDip = 47;
    private const double IconDip = 13;
    private const double LabelDip = 6.5;
    // Clear slider: 17 dp thumb, 63 dp travel (both scaled with the toolbar).
    private const double ClearTravelDip = 63;
    private const double ClearThumbDip = 17;

    private readonly record struct Item(int Code, string Glyph, string Label);

    private static readonly Item[] Items =
    [
        new(0, "\uE8B0", "选择"),
        new(1, "\uE70F", "笔"),
        new(2, "\uE75C", "橡皮"),
        new(3, "\uE7A7", "撤销"),
        new(4, "\uE74E", "保存"),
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
    private Native.POINT _pressCursor;
    private int _dragLeft;
    private int _dragTop;
    private Flyout? _paletteFlyout;
    private Flyout? _clearFlyout;
    private Border? _clearFill;
    private Border? _clearThumb;
    private bool _clearDragging;
    private double _clearProgress;
    private double _clearPressX;
    private Native.POINT _clearPressCursor;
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
        var pt = e.GetCurrentPoint(Root).Position;
        _press = HitIndex(pt);
        _tracking = true;
        _dragging = false;
        Native.GetCursorPos(out _pressCursor);
        Native.GetWindowRect(_hwnd, out var rc);
        _dragLeft = rc.Left;
        _dragTop = rc.Top;
        Root.CapturePointer(e.Pointer);
        UpdateVisuals();
    }

    private void OnRootPointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_tracking && !_dragging)
        {
            Native.GetCursorPos(out var cur);
            var dx = cur.X - _pressCursor.X;
            var dy = cur.Y - _pressCursor.Y;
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
            DragToCursor();
            return;
        }
        if (_press < 0)
        {
            var pt = e.GetCurrentPoint(Root).Position;
            var hit = HitIndex(pt);
            if (hit != _hover)
            {
                _hover = hit;
                UpdateVisuals();
            }
        }
    }

    private void DragToCursor()
    {
        Native.GetCursorPos(out var cur);
        var x = _dragLeft + cur.X - _pressCursor.X;
        var y = _dragTop + cur.Y - _pressCursor.Y;
        var monitor = MonitorHelper.Primary();
        var w = (int)Math.Round(WindowWidthDip * _scale);
        var h = (int)Math.Round(WindowHeightDip * _scale);
        x = Math.Clamp(x, monitor.Work.Left, Math.Max(monitor.Work.Left, monitor.Work.Right - w));
        y = Math.Clamp(y, monitor.Work.Top, Math.Max(monitor.Work.Top, monitor.Work.Bottom - h));
        _appWindow.Move(new PointInt32(x, y));
    }

    private void OnRootPointerReleased(object sender, PointerRoutedEventArgs e)
    {
        var pressed = _press;
        var wasDragging = _dragging;
        _press = -1;
        _tracking = false;
        _dragging = false;
        Root.ReleasePointerCapture(e.Pointer);
        if (wasDragging) DragToCursor();
        UpdateVisuals();
        if (pressed >= 0 && !wasDragging)
        {
            var pt = e.GetCurrentPoint(Root).Position;
            if (HitIndex(pt) == pressed) Execute(pressed);
        }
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
            case 4:
                _ = SaveAsync();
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
        var panel = new StackPanel { Spacing = 6, Width = 136 };
        panel.Children.Add(new TextBlock
        {
            Text = "滑动清屏",
            FontSize = 9,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            HorizontalAlignment = HorizontalAlignment.Center,
        });

        var host = new Grid
        {
            Width = ClearTravelDip + ClearThumbDip,
            Height = ClearThumbDip + 6,
            HorizontalAlignment = HorizontalAlignment.Center,
            Background = new SolidColorBrush(Windows.UI.Color.FromArgb(0, 0, 0, 0)),
        };
        var track = new Border
        {
            Height = 6,
            CornerRadius = new CornerRadius(3),
            Background = Theme.Brush(Theme.Card),
            BorderBrush = Theme.Brush(Theme.Border),
            BorderThickness = new Thickness(1),
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(ClearThumbDip / 2, 0, ClearThumbDip / 2, 0),
        };
        var fill = new Border
        {
            Height = 6,
            CornerRadius = new CornerRadius(3),
            Background = Theme.Brush(Theme.AccentSoft),
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Left,
        };
        var thumb = new Border
        {
            Width = ClearThumbDip,
            Height = ClearThumbDip,
            CornerRadius = new CornerRadius(ClearThumbDip / 2),
            Background = Theme.Brush(Theme.CardHover),
            BorderBrush = Theme.Brush(Theme.Accent),
            BorderThickness = new Thickness(1.5),
            HorizontalAlignment = HorizontalAlignment.Left,
            VerticalAlignment = VerticalAlignment.Center,
        };
        host.Children.Add(track);
        host.Children.Add(fill);
        host.Children.Add(thumb);
        panel.Children.Add(host);
        panel.Children.Add(new TextBlock
        {
            Text = "向右拖动滑块清空笔迹",
            FontSize = 6.5,
            Foreground = Theme.Brush(Theme.Muted),
            HorizontalAlignment = HorizontalAlignment.Center,
        });

        _clearFill = fill;
        _clearThumb = thumb;

        // Track the drag on the whole panel so the pointer can leave the host
        // while the captured pointer still delivers moves.
        panel.Background = new SolidColorBrush(Windows.UI.Color.FromArgb(0, 0, 0, 0));
        panel.PointerPressed += (_, e) =>
        {
            _clearDragging = true;
            panel.CapturePointer(e.Pointer);
            _clearPressX = e.GetCurrentPoint(host).Position.X;
            Native.GetCursorPos(out _clearPressCursor);
            UpdateClearFromX(_clearPressX);
            e.Handled = true;
        };
        panel.PointerMoved += (_, _) =>
        {
            if (!_clearDragging) return;
            Native.GetCursorPos(out var cur);
            var scale = _scale <= 0 ? 1.0 : _scale;
            UpdateClearFromX(_clearPressX + (cur.X - _clearPressCursor.X) / scale);
        };
        panel.PointerReleased += (_, e) =>
        {
            if (!_clearDragging) return;
            _clearDragging = false;
            panel.ReleasePointerCapture(e.Pointer);
            var progress = _clearProgress;
            ResetClearSlider();
            if (progress >= 0.9)
            {
                RustCore.AnnotateClear();
                RustCore.AnnotateSetTool(1);
                _tool = 1;
                UpdateVisuals();
                _clearFlyout?.Hide();
                FocusOverlay();
            }
        };
        panel.PointerCaptureLost += (_, _) =>
        {
            if (!_clearDragging) return;
            _clearDragging = false;
            ResetClearSlider();
        };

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

    private void UpdateClearFromX(double x)
    {
        var progress = Math.Clamp((x - ClearThumbDip / 2) / ClearTravelDip, 0, 1);
        SetClearProgress(progress);
    }

    private void ResetClearSlider()
    {
        _clearDragging = false;
        SetClearProgress(0);
    }

    private void SetClearProgress(double progress)
    {
        _clearProgress = progress;
        if (_clearThumb is not null)
        {
            _clearThumb.Margin = new Thickness(progress * ClearTravelDip, 0, 0, 0);
            _clearThumb.Background = Theme.Brush(progress > 0 ? Theme.Accent : Theme.CardHover);
        }
        if (_clearFill is not null)
        {
            _clearFill.Margin = new Thickness(ClearThumbDip / 2, 0, 0, 0);
            _clearFill.Width = progress * ClearTravelDip;
        }
    }

    private async Task SaveAsync()
    {
        _paletteFlyout?.Hide();
        _clearFlyout?.Hide();
        // The capture must not include the toolbar, so hide it for a moment.
        Native.ShowWindow(_hwnd, Native.SW_HIDE);
        await Task.Delay(80);
        var ok = RustCore.AnnotateSave();
        Native.ShowWindow(_hwnd, Native.SW_SHOWNOACTIVATE);
        RaiseAboveOverlay();
        if (ok) Native.MessageBeep(Native.MB_ICONASTERISK);
        FocusOverlay();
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
