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
    // Square button cells laid edge to edge with a thin divider between them;
    // the active/hovered/pressed cell is filled with a rounded square.
    private const double CellDip = 44;
    private const double DividerDip = 1;
    private const double FillInsetDip = 3;
    private const double CornerDip = 9;
    private const double WindowHeightDip = CellDip;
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

    private static readonly double WindowWidthDip = Items.Length * CellDip + (Items.Length - 1) * DividerDip;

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
    private readonly WindowFade _fade;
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
    private bool _closing;
    private readonly Native.SubclassProc _subclassProc;
    private RectInt32[] _buttonRects = [];
    private Native.POINT _pressScreen;
    private bool _nativeMove;
    private Flyout? _paletteFlyout;
    private Flyout? _clearFlyout;
    private Slider? _clearSlider;
    private bool _clearResetting;
    private double _clearProgress;
    private double _scale = 1.0;

    public AnnotateToolbarWindow()
    {
        InitializeComponent();
        // Must match TOOLBAR_TITLE in core/src/annotate.rs.
        Title = "WinSide 批注工具";
        BuildButtons();

        _hwnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
        _fade = new WindowFade(_hwnd);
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

        _subclassProc = WindowSubclassProc;
        Native.SetWindowSubclass(_hwnd, _subclassProc, 1, IntPtr.Zero);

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
            Native.RemoveWindowSubclass(_hwnd, _subclassProc, 1);
            if (!_closing) RustCore.AnnotateStop();
        };
    }

    private static double CellLeftDip(int index) => index * (CellDip + DividerDip);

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

            var fill = new Border
            {
                CornerRadius = new CornerRadius(CornerDip),
                Margin = new Thickness(FillInsetDip),
                Child = stack,
            };
            _cards[i] = fill;
            _icons[i] = icon;
            _labels[i] = label;

            ButtonGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(CellDip) });
            Grid.SetColumn(fill, ButtonGrid.ColumnDefinitions.Count - 1);
            ButtonGrid.Children.Add(fill);

            if (i < Items.Length - 1)
            {
                ButtonGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(DividerDip) });
                var divider = new Border
                {
                    Background = Theme.Brush(Theme.Border),
                    Opacity = 0.7,
                    Margin = new Thickness(0, 10, 0, 10),
                };
                Grid.SetColumn(divider, ButtonGrid.ColumnDefinitions.Count - 1);
                ButtonGrid.Children.Add(divider);
            }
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
            Windows.UI.Color? bg;
            Windows.UI.Color fg;
            if (code == 5 && hot)
            {
                bg = Theme.CardActive;
                fg = Theme.Danger;
            }
            else if (pressed)
            {
                bg = Theme.CardActive;
                fg = Theme.Text;
            }
            else if (active)
            {
                bg = Theme.AccentSoft;
                fg = Theme.Accent;
            }
            else if (hot)
            {
                bg = Theme.CardHover;
                fg = Theme.Text;
            }
            else
            {
                bg = null;
                fg = Theme.Muted;
            }
            _cards[i].Background = bg is { } color ? Theme.Brush(color) : null;
            _icons[i].Foreground = Theme.Brush(fg);
            _labels[i].Foreground = Theme.Brush(fg);
        }
    }

    /// <summary>
    /// The whole toolbar surface is a native window caption, so the system drags
    /// it from anywhere (smooth with touch/pen). Button clicks are picked up here
    /// from the non-client mouse messages; once the press moves past the system
    /// drag threshold it is handed to the native window-move loop, which makes a
    /// drag started on a button behave exactly like a drag on the caption.
    /// </summary>
    private IntPtr WindowSubclassProc(IntPtr hwnd, uint msg, IntPtr wParam, IntPtr lParam, IntPtr id, IntPtr data)
    {
        switch (msg)
        {
            case Native.WM_NCLBUTTONDOWN:
            case Native.WM_NCLBUTTONDBLCLK:
            {
                if (_nativeMove) return Native.DefSubclassProc(hwnd, msg, wParam, lParam);
                var p = LParamPoint(lParam);
                var index = HitButton(p);
                if (index < 0) return Native.DefSubclassProc(hwnd, msg, wParam, lParam);
                _press = index;
                _pressScreen = p;
                Native.SetCapture(hwnd);
                UpdateVisuals();
                return IntPtr.Zero;
            }
            case Native.WM_LBUTTONUP:
            case Native.WM_NCLBUTTONUP:
            {
                if (_press < 0) return Native.DefSubclassProc(hwnd, msg, wParam, lParam);
                var p = ScreenPoint(hwnd, msg, lParam);
                var pressed = _press;
                _press = -1;
                _hover = -1;
                Native.ReleaseCapture();
                UpdateVisuals();
                if (HitButton(p) == pressed)
                {
                    DispatcherQueue.TryEnqueue(() => Execute(pressed));
                }
                return IntPtr.Zero;
            }
            case Native.WM_MOUSEMOVE:
            case Native.WM_NCMOUSEMOVE:
            {
                if (_nativeMove) return Native.DefSubclassProc(hwnd, msg, wParam, lParam);
                var p = ScreenPoint(hwnd, msg, lParam);
                if (_press >= 0)
                {
                    if (ExceededDragThreshold(p)) StartNativeMove(hwnd, p);
                    return IntPtr.Zero;
                }
                var hit = HitButton(p);
                if (hit != _hover)
                {
                    _hover = hit;
                    UpdateVisuals();
                    if (hit >= 0) TrackLeave(hwnd);
                }
                return IntPtr.Zero;
            }
            case Native.WM_CAPTURECHANGED:
            {
                if (_press >= 0 && !_nativeMove)
                {
                    _press = -1;
                    UpdateVisuals();
                }
                return Native.DefSubclassProc(hwnd, msg, wParam, lParam);
            }
            case Native.WM_MOUSELEAVE:
            case Native.WM_NCMOUSELEAVE:
            {
                if (_hover >= 0 && _press < 0)
                {
                    _hover = -1;
                    UpdateVisuals();
                }
                return Native.DefSubclassProc(hwnd, msg, wParam, lParam);
            }
        }
        return Native.DefSubclassProc(hwnd, msg, wParam, lParam);
    }

    private static Native.POINT LParamPoint(IntPtr lParam)
    {
        var v = lParam.ToInt64();
        return new Native.POINT { X = (short)(v & 0xFFFF), Y = (short)((v >> 16) & 0xFFFF) };
    }

    private static Native.POINT ScreenPoint(IntPtr hwnd, uint msg, IntPtr lParam)
    {
        var p = LParamPoint(lParam);
        if (msg == Native.WM_NCLBUTTONUP || msg == Native.WM_NCMOUSEMOVE) return p;
        Native.ClientToScreen(hwnd, ref p);
        return p;
    }

    private int HitButton(Native.POINT screen)
    {
        var p = screen;
        if (!Native.ScreenToClient(_hwnd, ref p)) return -1;
        for (var i = 0; i < _buttonRects.Length; i++)
        {
            var r = _buttonRects[i];
            if (p.X >= r.X && p.X < r.X + r.Width && p.Y >= r.Y && p.Y < r.Y + r.Height) return i;
        }
        return -1;
    }

    private bool ExceededDragThreshold(Native.POINT p)
    {
        var dx = Math.Abs(p.X - _pressScreen.X);
        var dy = Math.Abs(p.Y - _pressScreen.Y);
        return dx >= Math.Max(2, Native.GetSystemMetrics(Native.SM_CXDRAG) / 2)
            || dy >= Math.Max(2, Native.GetSystemMetrics(Native.SM_CYDRAG) / 2);
    }

    /// <summary>Hands the active press over to the system window-move loop.</summary>
    private void StartNativeMove(IntPtr hwnd, Native.POINT screen)
    {
        _press = -1;
        _hover = -1;
        UpdateVisuals();
        _paletteFlyout?.Hide();
        _clearFlyout?.Hide();
        Native.ReleaseCapture();
        _nativeMove = true;
        var lParam = new IntPtr((screen.Y << 16) | (screen.X & 0xFFFF));
        Native.SendMessage(hwnd, Native.WM_NCLBUTTONDOWN, new IntPtr(Native.HTCAPTION), lParam);
        _nativeMove = false;
        Native.ReleaseCapture();
    }

    private static void TrackLeave(IntPtr hwnd)
    {
        var tme = new Native.TRACKMOUSEEVENT
        {
            cbSize = (uint)System.Runtime.InteropServices.Marshal.SizeOf<Native.TRACKMOUSEEVENT>(),
            dwFlags = Native.TME_LEAVE | Native.TME_NONCLIENT,
            hwndTrack = hwnd,
        };
        Native.TrackMouseEvent(ref tme);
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
    /// Marks the whole toolbar surface as a native window caption so the system
    /// drags the window from anywhere (including from a button). Buttons are no
    /// longer XAML hit-test targets; their rectangles are used by the window
    /// subclass to tell clicks from drags.
    /// </summary>
    private void EnableNativeDragRegions(int w, int h)
    {
        var rects = new RectInt32[Items.Length];
        for (var i = 0; i < Items.Length; i++)
        {
            rects[i] = new RectInt32(
                (int)Math.Round(CellLeftDip(i) * _scale),
                0,
                (int)Math.Round(CellDip * _scale),
                h);
        }
        _buttonRects = rects;
        try
        {
            var source = Microsoft.UI.Input.InputNonClientPointerSource.GetForWindowId(_appWindow.Id);
            source.SetRegionRects(
                Microsoft.UI.Input.NonClientRegionKind.Caption,
                [new RectInt32(0, 0, w, h)]);
        }
        catch
        {
            // Without the caption region nothing drags the window; the toolbar stays usable via XAML.
        }
    }

    /// <summary>Shows the toolbar with a fade-in animation.</summary>
    public void ShowWithAnimation() => _fade.Show();

    public void Shutdown()
    {
        if (_closing) return;
        _closing = true;
        _paletteFlyout?.Hide();
        _clearFlyout?.Hide();
        _fade.Hide(CloseAfterFade);
    }

    private void CloseAfterFade()
    {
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
