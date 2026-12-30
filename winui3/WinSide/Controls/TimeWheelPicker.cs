using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using WinSide.Services;
using Windows.Foundation;

namespace WinSide.Controls;

/// <summary>Three-column scroll wheel picker (hours / minutes / seconds) with touch drag, wheel and tap support.</summary>
public sealed class TimeWheelPicker : Grid
{
    private const int RowHeight = 36;
    private const int ColumnWidth = 80;
    private const int ColumnGap = 12;
    private const int VisibleRows = 3;

    private sealed class Column
    {
        public required Grid Root;
        public required Canvas Canvas;
        public required Border Highlight;
        public required TextBlock[] Labels;
        public int Value;
        public int Modulus;
        public double Offset;
        public double AnimTarget;
        public bool Dragging;
        public bool Pressed;
        public double PressStartY;
        public double PressOffset;
        public uint PointerId;
    }

    private const double CompactCenterFontSize = 42;

    private readonly Column[] _columns = new Column[3];
    private readonly Grid _grid;
    private readonly DispatcherTimer _animTimer;
    private int _activeColumn = -1;
    private bool _locked;
    private bool _compact;
    private Windows.UI.Color _centerColor = Theme.Text;

    public event EventHandler? SelectionChanged;

    public TimeWheelPicker()
    {
        // The whole picker surface (including the gaps between columns) is draggable.
        Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        _grid = new Grid
        {
            Width = ColumnWidth * 3 + ColumnGap * 2,
            Height = RowHeight * VisibleRows,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        _grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(ColumnWidth) });
        _grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(ColumnGap) });
        _grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(ColumnWidth) });
        _grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(ColumnGap) });
        _grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(ColumnWidth) });

        int[] mods = [100, 60, 60];
        for (var i = 0; i < 3; i++)
        {
            var col = new Column
            {
                Root = new Grid
                {
                    Width = ColumnWidth,
                    Height = RowHeight * VisibleRows,
                    Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
                    Clip = new RectangleGeometry { Rect = new Rect(0, 0, ColumnWidth, RowHeight * VisibleRows) },
                },
                Canvas = new Canvas { Width = ColumnWidth, Height = RowHeight * VisibleRows },
                Labels = new TextBlock[5],
                Modulus = mods[i],
                Highlight = new Border
                {
                    Width = ColumnWidth - 4,
                    Height = RowHeight - 4,
                    CornerRadius = new CornerRadius(10),
                    Background = Theme.Brush(Theme.Card),
                    BorderThickness = new Thickness(0),
                    HorizontalAlignment = HorizontalAlignment.Center,
                    VerticalAlignment = VerticalAlignment.Center,
                    IsHitTestVisible = false,
                },
            };
            var highlight = col.Highlight;
            for (var o = 0; o < 5; o++)
            {
                var tb = new TextBlock
                {
                    Width = ColumnWidth,
                    TextAlignment = TextAlignment.Center,
                    FontFamily = new FontFamily("Microsoft YaHei UI"),
                    IsHitTestVisible = false,
                };
                col.Labels[o] = tb;
                col.Canvas.Children.Add(tb);
            }
            col.Root.Children.Add(highlight);
            col.Root.Children.Add(col.Canvas);
            SetColumn(col.Root, i * 2);
            _grid.Children.Add(col.Root);
            _columns[i] = col;
        }
        Children.Add(_grid);

        PointerPressed += OnPressed;
        PointerMoved += OnMoved;
        PointerReleased += OnReleased;
        PointerCanceled += OnCanceled;
        PointerCaptureLost += OnCanceled;
        PointerWheelChanged += OnWheel;

        _animTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(15) };
        _animTimer.Tick += (_, _) => Animate();
        RefreshAll();
    }

    /// <summary>Maps a horizontal position in the picker to the nearest column.</summary>
    private static int ColumnIndexAt(double x)
    {
        var step = ColumnWidth + ColumnGap;
        if (x <= 0) return 0;
        if (x >= step * 2 + ColumnWidth) return 2;
        var index = (int)(x / step);
        var inColumn = x - index * step;
        if (inColumn <= ColumnWidth) return Math.Min(index, 2);
        return inColumn - ColumnWidth < ColumnGap / 2.0 ? Math.Min(index, 2) : Math.Min(index + 1, 2);
    }

    public int Hours { get => _columns[0].Value; set { _columns[0].Value = Wrap(value, 100); RefreshColumn(0); } }
    public int Minutes { get => _columns[1].Value; set { _columns[1].Value = Wrap(value, 60); RefreshColumn(1); } }
    public int Seconds { get => _columns[2].Value; set { _columns[2].Value = Wrap(value, 60); RefreshColumn(2); } }

    public TimeSpan Selection => new(Hours, Minutes, Seconds);

    /// <summary>
    /// Shows the given values. In compact mode only the current values stay visible
    /// (enlarged), used once the timer is running/paused/finished.
    /// </summary>
    public void SetDisplay(int h, int m, int s, bool compact, Windows.UI.Color? centerColor = null)
    {
        var modeChanged = _locked != compact || _compact != compact || (_centerColor != (centerColor ?? Theme.Text));
        _locked = compact;
        _compact = compact;
        _centerColor = centerColor ?? Theme.Text;
        var changed = Hours != Wrap(h, 100) || Minutes != Wrap(m, 60) || Seconds != Wrap(s, 60);
        _columns[0].Value = Wrap(h, 100);
        _columns[1].Value = Wrap(m, 60);
        _columns[2].Value = Wrap(s, 60);
        if (changed || modeChanged) RefreshAll();
    }

    public void SetSelection(int h, int m, int s)
    {
        _columns[0].Value = Wrap(h, 100);
        _columns[1].Value = Wrap(m, 60);
        _columns[2].Value = Wrap(s, 60);
        RefreshAll();
    }

    private static int Wrap(int v, int mod) => ((v % mod) + mod) % mod;

    private void OnPressed(object sender, PointerRoutedEventArgs e)
    {
        if (_locked || _activeColumn >= 0) return;
        var pt = e.GetCurrentPoint(_grid);
        var index = ColumnIndexAt(pt.Position.X);
        var col = _columns[index];
        col.Pressed = true;
        col.Dragging = false;
        col.PointerId = e.Pointer.PointerId;
        col.PressStartY = pt.Position.Y;
        col.PressOffset = col.Offset;
        col.AnimTarget = 0;
        _activeColumn = index;
        CapturePointer(e.Pointer);
        e.Handled = true;
    }

    private void OnMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_locked || _activeColumn < 0) return;
        var index = _activeColumn;
        var col = _columns[index];
        if (!col.Pressed || e.Pointer.PointerId != col.PointerId) return;
        var pt = e.GetCurrentPoint(_grid);
        // Ignore stale moves that arrive without a pressed contact (they can carry
        // a bogus position and would make the wheel jump).
        if (!pt.IsInContact && !pt.Properties.IsLeftButtonPressed) return;
        // Use the XAML pointer position (relative to the picker) instead of the
        // mouse cursor so dragging also works with touch and pen.
        var dy = pt.Position.Y - col.PressStartY;
        if (!col.Dragging && Math.Abs(dy) > 4) col.Dragging = true;
        if (col.Dragging)
        {
            var limit = RowHeight * 1.1;
            col.Offset = Math.Clamp(col.PressOffset + dy, -limit, limit);
            RefreshColumn(index);
        }
        e.Handled = true;
    }

    private void OnReleased(object sender, PointerRoutedEventArgs e)
    {
        var index = _activeColumn;
        if (index < 0) return;
        var col = _columns[index];
        _activeColumn = -1;
        if (!col.Pressed) return;
        var wasDragging = col.Dragging;
        var offset = col.Offset;
        var pressY = col.PressStartY;
        col.Pressed = false;
        col.Dragging = false;
        ReleasePointerCapture(e.Pointer);
        if (_locked) return;
        int steps;
        if (wasDragging)
        {
            steps = (int)Math.Round(-offset / RowHeight);
            col.Offset = 0;
        }
        else
        {
            var baseY = RowHeight * VisibleRows / 2.0 - RowHeight * 1.5;
            var row = (int)Math.Floor((pressY - baseY) / RowHeight);
            steps = Math.Clamp(row - 1, -1, 1);
        }
        if (steps != 0) Step(index, steps);
        else
        {
            col.Offset = 0;
            RefreshColumn(index);
        }
        e.Handled = true;
    }

    private void OnCanceled(object sender, PointerRoutedEventArgs e)
    {
        var index = _activeColumn;
        if (index < 0) return;
        _activeColumn = -1;
        var col = _columns[index];
        col.Pressed = false;
        col.Dragging = false;
        col.Offset = 0;
        RefreshColumn(index);
    }

    private void OnWheel(object sender, PointerRoutedEventArgs e)
    {
        if (_locked) return;
        var delta = e.GetCurrentPoint(this).Properties.MouseWheelDelta / 120;
        if (delta != 0) Step(ColumnIndexAt(e.GetCurrentPoint(_grid).Position.X), delta);
        e.Handled = true;
    }

    private void Step(int index, int delta)
    {
        if (_locked || delta == 0) return;
        var col = _columns[index];
        col.Value = Wrap(col.Value + delta, col.Modulus);
        col.AnimTarget = RowHeight * delta;
        col.Offset = col.AnimTarget;
        if (!_animTimer.IsEnabled) _animTimer.Start();
        RefreshAll();
        if (_locked) return;
        SelectionChanged?.Invoke(this, EventArgs.Empty);
    }

    private void Animate()
    {
        var alive = false;
        for (var i = 0; i < 3; i++)
        {
            var col = _columns[i];
            if (col.Dragging || !col.Pressed && Math.Abs(col.Offset) < 0.01)
            {
                continue;
            }
            col.AnimTarget = 0;
            col.Offset *= 0.55;
            if (Math.Abs(col.Offset) < 0.6) col.Offset = 0;
            else alive = true;
            RefreshColumn(i);
        }
        if (!alive) _animTimer.Stop();
    }

    private void RefreshAll()
    {
        for (var i = 0; i < 3; i++) RefreshColumn(i);
    }

    private void RefreshColumn(int index)
    {
        var col = _columns[index];
        var centerY = RowHeight * VisibleRows / 2.0;
        col.Highlight.Visibility = _compact ? Visibility.Collapsed : Visibility.Visible;
        for (var i = 0; i < 5; i++)
        {
            var o = i - 2;
            var tb = col.Labels[i];
            var value = Wrap(col.Value + o, col.Modulus);
            tb.Text = value.ToString("00");
            if (_compact && o != 0)
            {
                tb.Visibility = Visibility.Collapsed;
                continue;
            }
            tb.Visibility = Visibility.Visible;
            double fontSize;
            Windows.UI.Color color;
            Windows.UI.Text.FontWeight weight;
            if (o == 0)
            {
                fontSize = _compact ? CompactCenterFontSize : 30;
                color = _compact ? _centerColor : Theme.Text;
                weight = Microsoft.UI.Text.FontWeights.SemiBold;
            }
            else if (Math.Abs(o) == 1)
            {
                fontSize = 20;
                color = Theme.Dim;
                weight = Microsoft.UI.Text.FontWeights.Normal;
            }
            else
            {
                fontSize = 15;
                color = Windows.UI.Color.FromArgb(255, 86, 104, 138);
                weight = Microsoft.UI.Text.FontWeights.Normal;
            }
            tb.FontSize = fontSize;
            tb.Foreground = Theme.Brush(color);
            tb.FontWeight = weight;
            var top = centerY + o * RowHeight + col.Offset - fontSize * 0.72;
            Canvas.SetTop(tb, top);
            Canvas.SetLeft(tb, 0);
        }
    }
}

