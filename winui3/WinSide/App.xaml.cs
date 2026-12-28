using Microsoft.UI.Xaml;
using WinSide.Interop;
using WinSide.Services;

namespace WinSide;

public partial class App : Application
{
    public static new App Current => (App)Application.Current;

    public ConfigStore Store { get; private set; } = null!;

    private SidebarWindow? _sidebar;
    private EarHost? _ears;
    private TimerWindow? _timer;
    private AnnotationWindow? _annotation;
    private bool _inAnnotation;

    public App()
    {
        InitializeComponent();
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        Store = new ConfigStore();
        _sidebar = new SidebarWindow(Store);
        _ears = new EarHost(Store, left => _sidebar?.ShowExpanded(left));
        if (Store.Config.StartCollapsed)
        {
            UpdateShell();
        }
        else
        {
            _sidebar.ShowExpanded(Store.Config.IsLeft);
        }
    }

    public void UpdateShell()
    {
        if (_ears is null) return;
        var monitor = MonitorHelper.Primary();
        if (_inAnnotation)
        {
            _ears.Update(monitor, false, false);
            return;
        }
        var expanded = _sidebar?.IsExpanded == true;
        var left = _sidebar?.IsLeft ?? Store.Config.IsLeft;
        if (!expanded)
        {
            _ears.Update(monitor, true, true);
        }
        else if (left)
        {
            _ears.Update(monitor, false, true);
        }
        else
        {
            _ears.Update(monitor, true, false);
        }
    }

    public void ShowTimer()
    {
        _timer ??= new TimerWindow();
        _timer.Show();
    }

    public void ToggleTimer()
    {
        _timer ??= new TimerWindow();
        _timer.Toggle();
    }

    public async Task StartAnnotationAsync()
    {
        if (_inAnnotation || _annotation is not null || _sidebar is null) return;
        var wasExpanded = _sidebar.IsExpanded;
        var left = _sidebar.IsLeft;
        _inAnnotation = true;
        if (wasExpanded) _sidebar.Collapse();
        UpdateShell();
        await Task.Delay(160);

        MonitorInfo monitor;
        byte[] bgra;
        try
        {
            monitor = MonitorHelper.Primary();
            bgra = ScreenCapture.Capture(monitor.Monitor);
        }
        catch
        {
            _inAnnotation = false;
            if (wasExpanded) _sidebar.ShowExpanded(left);
            else UpdateShell();
            return;
        }

        var window = new AnnotationWindow(monitor, bgra, left);
        _annotation = window;
        window.Closed += (_, _) =>
        {
            _annotation = null;
            _inAnnotation = false;
            if (wasExpanded) _sidebar?.ShowExpanded(left);
            else UpdateShell();
        };
        window.ShowOverlay();
    }
}
