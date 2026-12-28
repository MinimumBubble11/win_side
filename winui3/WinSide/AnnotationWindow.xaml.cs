using System.Numerics;
using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.UI;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.Graphics;
using Windows.UI;
using WinSide.Interop;
using WinSide.Services;
using Windows.System;

namespace WinSide;

public sealed partial class AnnotationWindow : Window
{
    private enum ToolMode { Pen, Eraser }

    private sealed class Stroke
    {
        public Color Color;
        public float Width;
        public List<Vector2> Points = [];
    }

    private readonly record struct ColorOption(Color Color);

    private readonly List<(Ellipse Dot, Color Color)> _colorDots = [];
    private readonly List<(Border Cell, float WidthDip)> _widthCells = [];
    private readonly List<Stroke> _strokes = [];
    private Stroke? _current;
    private readonly bool _leftEdge;

    private IntPtr _hwnd;
    private AppWindow? _appWindow;
    private Native.RECT _monitorRect;
    private byte[]? _bgra;
    private int _pixelsW;
    private int _pixelsH;
    private CanvasBitmap? _background;
    private ToolMode _tool = ToolMode.Pen;
    private Color _color = Color.FromArgb(255, 239, 68, 68);
    private float _widthDip = 6f;
    private bool _erasing;
    private Vector2 _lastErase;
    private bool _draggingClear;
    private double _clearProgress;
    private bool _closing;

    public AnnotationWindow(MonitorInfo monitor, byte[] bgra, bool leftEdge)
    {
        _leftEdge = leftEdge;
        _monitorRect = monitor.Monitor;
        _bgra = bgra;
        _pixelsW = monitor.Monitor.Width;
        _pixelsH = monitor.Monitor.Height;
        InitializeComponent();
        Title = "WinSide 闅忔椂鎵规敞";
        ConfigureWindow();
        ApplyEdgeLayout();
        BuildPalette();
        UpdateToolbarVisuals();
        Closed += (_, _) => _closing = true;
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
        _appWindow!.MoveAndResize(new RectInt32(_monitorRect.Left, _monitorRect.Top, _monitorRect.Width, _monitorRect.Height));
    }

    public void ShowOverlay()
    {
        Native.ShowWindow(_hwnd, Native.SW_SHOW);
        Native.SetForegroundWindow(_hwnd);
        Root.Focus(FocusState.Programmatic);
        InkCanvas.Invalidate();
    }

    private void ApplyEdgeLayout()
    {
        Dock.Children.Clear();
        if (_leftEdge)
        {
            Dock.Children.Add(ToolbarPanel);
            Dock.Children.Add(ClearPanel);
            Dock.Children.Add(PalettePanel);
            Dock.HorizontalAlignment = HorizontalAlignment.Left;
            Dock.Margin = new Thickness(28, 0, 0, 0);
        }
        else
        {
            Dock.Children.Add(PalettePanel);
            Dock.Children.Add(ClearPanel);
            Dock.Children.Add(ToolbarPanel);
            Dock.HorizontalAlignment = HorizontalAlignment.Right;
            Dock.Margin = new Thickness(0, 0, 28, 0);
        }
    }

    private void BuildPalette()
    {
        var colors = new[]
        {
            Color.FromArgb(255, 239, 68, 68),
            Color.FromArgb(255, 250, 204, 21),
            Color.FromArgb(255, 52, 211, 153),
            Color.FromArgb(255, 56, 189, 248),
            Color.FromArgb(255, 248, 250, 252),
        };
        foreach (var color in colors)
        {
            var dot = new Ellipse
            {
                Width = 28,
                Height = 28,
                Fill = new SolidColorBrush(color),
                Stroke = new SolidColorBrush(Theme.Border),
                StrokeThickness = 2,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
            };
            var cell = new Border
            {
                Width = 44,
                Height = 44,
                Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
                Child = dot,
            };
            cell.PointerPressed += (_, e) =>
            {
                _color = color;
                PalettePanel.Visibility = Visibility.Collapsed;
                UpdatePaletteVisuals();
                e.Handled = true;
            };
            _colorDots.Add((dot, color));
            ColorRow.Children.Add(cell);
        }

        var widths = new[] { 3f, 6f, 10f };
        foreach (var w in widths)
        {
            var dot = new Ellipse
            {
                Width = Math.Clamp(w * 2.2, 8, 22),
                Height = Math.Clamp(w * 2.2, 8, 22),
                Fill = new SolidColorBrush(Theme.Text),
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
            };
            var cell = new Border
            {
                Width = 48,
                Height = 44,
                CornerRadius = new CornerRadius(10),
                Background = new SolidColorBrush(Theme.Card),
                BorderBrush = new SolidColorBrush(Theme.Border),
                BorderThickness = new Thickness(1),
                Child = dot,
            };
            cell.PointerPressed += (_, e) =>
            {
                _widthDip = w;
                PalettePanel.Visibility = Visibility.Collapsed;
                UpdatePaletteVisuals();
                e.Handled = true;
            };
            _widthCells.Add((cell, w));
            WidthRow.Children.Add(cell);
        }
        UpdatePaletteVisuals();
    }

    private void UpdatePaletteVisuals()
    {
        foreach (var (dot, c) in _colorDots)
        {
            var selected = c == _color;
            dot.Stroke = new SolidColorBrush(selected ? Theme.Accent : Theme.Border);
            dot.StrokeThickness = selected ? 3 : 2;
        }
        foreach (var (cell, w) in _widthCells)
        {
            var selected = Math.Abs(w - _widthDip) < 0.01f;
            cell.BorderBrush = new SolidColorBrush(selected ? Theme.Accent : Theme.Border);
            cell.Background = new SolidColorBrush(selected ? Theme.AccentSoft : Theme.Card);
        }
    }

    private void UpdateToolbarVisuals()
    {
        void Apply(Button b, bool active)
        {
            b.Background = new SolidColorBrush(active ? Theme.AccentSoft : Theme.Card);
            b.BorderBrush = new SolidColorBrush(active ? Theme.Accent : Theme.Border);
            b.Foreground = new SolidColorBrush(active ? Theme.Accent : Theme.Muted);
        }
        Apply(PenButton, _tool == ToolMode.Pen);
        Apply(EraserButton, _tool == ToolMode.Eraser);
        Apply(UndoButton, false);
        Apply(SaveButton, false);
        Apply(ExitButton, false);
    }

    private void OnPenClick(object sender, RoutedEventArgs e)
    {
        if (_tool == ToolMode.Pen)
        {
            PalettePanel.Visibility = PalettePanel.Visibility == Visibility.Visible ? Visibility.Collapsed : Visibility.Visible;
            ClearPanel.Visibility = Visibility.Collapsed;
        }
        else
        {
            _tool = ToolMode.Pen;
            PalettePanel.Visibility = Visibility.Collapsed;
            ClearPanel.Visibility = Visibility.Collapsed;
        }
        UpdateToolbarVisuals();
    }

    private void OnEraserClick(object sender, RoutedEventArgs e)
    {
        if (_tool == ToolMode.Eraser)
        {
            ClearPanel.Visibility = ClearPanel.Visibility == Visibility.Visible ? Visibility.Collapsed : Visibility.Visible;
            PalettePanel.Visibility = Visibility.Collapsed;
            _clearProgress = 0;
            UpdateClearVisual();
        }
        else
        {
            _tool = ToolMode.Eraser;
            PalettePanel.Visibility = Visibility.Collapsed;
            ClearPanel.Visibility = Visibility.Collapsed;
        }
        UpdateToolbarVisuals();
    }

    private void OnUndoClick(object sender, RoutedEventArgs e)
    {
        if (_strokes.Count > 0)
        {
            _strokes.RemoveAt(_strokes.Count - 1);
            InkCanvas.Invalidate();
        }
    }

    private async void OnSaveClick(object sender, RoutedEventArgs e)
    {
        await SaveAsync();
    }

    private void OnExitClick(object sender, RoutedEventArgs e) => CloseOverlay();

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            CloseOverlay();
            e.Handled = true;
        }
    }

    private void CloseOverlay()
    {
        if (_closing) return;
        _closing = true;
        try
        {
            Close();
        }
        catch
        {
            // ignore
        }
    }

    // ---------- Win2D ----------

    private void OnCreateResources(CanvasControl sender, CanvasCreateResourcesEventArgs args)
    {
        if (_bgra is null) return;
        var device = CanvasDevice.GetSharedDevice();
        _background = CanvasBitmap.CreateFromBytes(device, _bgra, _pixelsW, _pixelsH, Windows.Graphics.DirectX.DirectXPixelFormat.B8G8R8A8UIntNormalized);
    }

    private void OnDraw(CanvasControl sender, CanvasDrawEventArgs args)
    {
        var ds = args.DrawingSession;
        var w = (float)sender.ActualWidth;
        var h = (float)sender.ActualHeight;
        if (_background is not null)
        {
            ds.DrawImage(_background, new Rect(0, 0, w, h), new Rect(0, 0, _pixelsW, _pixelsH), 1f, CanvasImageInterpolation.Linear);
        }
        foreach (var stroke in _strokes)
        {
            DrawStroke(ds, stroke, 1f);
        }
        if (_current is not null)
        {
            DrawStroke(ds, _current, 1f);
        }
    }

    private static void DrawStroke(CanvasDrawingSession ds, Stroke stroke, float scale)
    {
        if (stroke.Points.Count == 0) return;
        var color = stroke.Color;
        var width = stroke.Width * scale;
        var radius = width / 2f;
        var first = stroke.Points[0];
        if (stroke.Points.Count == 1)
        {
            ds.FillCircle(first, radius, color);
            return;
        }
        for (var i = 1; i < stroke.Points.Count; i++)
        {
            var a = stroke.Points[i - 1] * scale;
            var b = stroke.Points[i] * scale;
            ds.DrawLine(a.X, a.Y, b.X, b.Y, color, width);
            ds.FillCircle(a, radius, color);
            ds.FillCircle(b, radius, color);
        }
    }

    private void OnCanvasPointerPressed(object sender, PointerRoutedEventArgs e)
    {
        if (_closing) return;
        if (PalettePanel.Visibility == Visibility.Visible || ClearPanel.Visibility == Visibility.Visible)
        {
            PalettePanel.Visibility = Visibility.Collapsed;
            ClearPanel.Visibility = Visibility.Collapsed;
            return;
        }
        var point = e.GetCurrentPoint(InkCanvas).Position;
        InkCanvas.CapturePointer(e.Pointer);
        var p = new Vector2((float)point.X, (float)point.Y);
        if (_tool == ToolMode.Eraser)
        {
            _erasing = true;
            _lastErase = p;
            EraseAt(p, 18f);
        }
        else
        {
            _current = new Stroke { Color = _color, Width = _widthDip, Points = [p] };
            InkCanvas.Invalidate();
        }
        e.Handled = true;
    }

    private void OnCanvasPointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_current is null && !_erasing) return;
        var point = e.GetCurrentPoint(InkCanvas).Position;
        var p = new Vector2((float)point.X, (float)point.Y);
        if (_erasing)
        {
            var dist = Vector2.Distance(_lastErase, p);
            var steps = Math.Max(1, (int)Math.Ceiling(dist / 9f));
            for (var i = 1; i <= steps; i++)
            {
                var t = i / (float)steps;
                EraseAt(Vector2.Lerp(_lastErase, p, t), 18f);
            }
            _lastErase = p;
        }
        else if (_current is not null)
        {
            _current.Points.Add(p);
            InkCanvas.Invalidate();
        }
        e.Handled = true;
    }

    private void OnCanvasPointerReleased(object sender, PointerRoutedEventArgs e)
    {
        if (_current is not null)
        {
            if (_current.Points.Count > 0) _strokes.Add(_current);
            _current = null;
            InkCanvas.Invalidate();
        }
        if (_erasing)
        {
            _erasing = false;
            InkCanvas.Invalidate();
        }
        InkCanvas.ReleasePointerCapture(e.Pointer);
    }

    private void OnCanvasPointerCanceled(object sender, PointerRoutedEventArgs e) => OnCanvasPointerReleased(sender, e);

    private void EraseAt(Vector2 center, float radius)
    {
        var r2 = radius * radius;
        var changed = false;
        var output = new List<Stroke>(_strokes.Count);
        foreach (var stroke in _strokes)
        {
            var piece = new List<Vector2>();
            var removed = false;
            foreach (var p in stroke.Points)
            {
                if (Vector2.DistanceSquared(p, center) <= r2)
                {
                    removed = true;
                    if (piece.Count > 0)
                    {
                        output.Add(new Stroke { Color = stroke.Color, Width = stroke.Width, Points = piece });
                        piece = [];
                    }
                }
                else
                {
                    piece.Add(p);
                }
            }
            if (piece.Count > 0)
            {
                output.Add(new Stroke { Color = stroke.Color, Width = stroke.Width, Points = piece });
            }
            if (removed) changed = true;
        }
        if (changed)
        {
            _strokes.Clear();
            _strokes.AddRange(output);
            InkCanvas.Invalidate();
        }
    }

    // ---------- Clear swipe ----------

    private double TrackPointerX()
    {
        Native.GetCursorPos(out var cur);
        var scale = Math.Max(1.0, Native.GetDpiForWindow(_hwnd) / 96.0);
        var origin = ClearTrack.TransformToVisual(null).TransformPoint(new Point(0, 0));
        return (cur.X - _monitorRect.Left) / scale - origin.X;
    }

    private void OnClearTrackPressed(object sender, PointerRoutedEventArgs e)
    {
        var x = TrackPointerX();
        var knobX = _clearProgress * Math.Max(1, ClearTrack.ActualWidth - 26);
        if (Math.Abs(x - 13 - knobX) > 40) return;
        _draggingClear = true;
        ClearTrack.CapturePointer(e.Pointer);
        UpdateClearFromX(x);
        e.Handled = true;
    }

    private void OnClearTrackMoved(object sender, PointerRoutedEventArgs e)
    {
        if (!_draggingClear) return;
        UpdateClearFromX(TrackPointerX());
        e.Handled = true;
    }

    private void OnClearTrackReleased(object sender, PointerRoutedEventArgs e)
    {
        if (!_draggingClear) return;
        _draggingClear = false;
        ClearTrack.ReleasePointerCapture(e.Pointer);
        if (_clearProgress >= 0.9)
        {
            _strokes.Clear();
            _current = null;
            InkCanvas.Invalidate();
            _tool = ToolMode.Pen;
            ClearPanel.Visibility = Visibility.Collapsed;
            UpdateToolbarVisuals();
            Native.MessageBeep(Native.MB_ICONASTERISK);
        }
        _clearProgress = 0;
        UpdateClearVisual();
        e.Handled = true;
    }

    private void UpdateClearFromX(double x)
    {
        var travel = Math.Max(1, ClearTrack.ActualWidth - 26);
        _clearProgress = Math.Clamp((x - 13) / travel, 0, 1);
        UpdateClearVisual();
    }

    private void UpdateClearVisual()
    {
        var travel = Math.Max(1, ClearTrack.ActualWidth - 26);
        ClearKnob.Margin = new Thickness(_clearProgress * travel, 0, 0, 0);
        ClearFill.Width = Math.Max(0, _clearProgress * travel + 13);
    }

    // ---------- Save ----------

    private async Task SaveAsync()
    {
        if (_background is null || InkCanvas.ActualWidth <= 0) return;
        try
        {
            var device = CanvasDevice.GetSharedDevice();
            using var target = new CanvasRenderTarget(device, _pixelsW, _pixelsH, 96);
            var scale = _pixelsW / (float)InkCanvas.ActualWidth;
            using (var ds = target.CreateDrawingSession())
            {
                ds.DrawImage(_background, new Rect(0, 0, _pixelsW, _pixelsH), new Rect(0, 0, _pixelsW, _pixelsH), 1f, CanvasImageInterpolation.Linear);
                foreach (var stroke in _strokes)
                {
                    DrawStroke(ds, stroke, scale);
                }
            }
            var dir = System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyPictures), "WinSide");
            Directory.CreateDirectory(dir);
            var name = $"鎵规敞_{DateTime.Now:yyyyMMdd_HHmmss}.png";
            var path = System.IO.Path.Combine(dir, name);
            await target.SaveAsync(path, CanvasBitmapFileFormat.Png);
            Native.MessageBeep(Native.MB_ICONASTERISK);
        }
        catch
        {
            // ignore save failures
        }
    }
}

