using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using WinSide.Interop;
using WinSide.Services;

namespace WinSide;

public partial class App : Application
{
    // Must match the CMD_* constants in core/src/tray.rs.
    private const int CmdToggle = 1;
    private const int CmdExpand = 2;
    private const int CmdCollapse = 3;
    private const int CmdTimer = 4;
    private const int CmdAnnotate = 5;
    private const int CmdOpenConfig = 6;
    private const int CmdExit = 7;
    private const int CmdActivate = 8;

    public static new App Current => (App)Application.Current;

    public ConfigStore Store { get; private set; } = null!;

    private SidebarWindow? _sidebar;
    private EarHost? _ears;
    private TimerWindow? _timer;
    private AnnotateToolbarWindow? _annotateToolbar;
    private DispatcherQueue? _dispatcher;
    private DispatcherTimer? _annotateWatch;
    private bool _inAnnotation;
    private bool _wasExpandedBeforeAnnotation;
    private bool _annotateLeft;

    public App()
    {
        InitializeComponent();
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        if (!RustCore.SingleInstanceAcquire())
        {
            // Another instance received the activation message instead.
            Exit();
            return;
        }

        _dispatcher = DispatcherQueue.GetForCurrentThread();
        Store = new ConfigStore();
        _sidebar = new SidebarWindow(Store);
        _ears = new EarHost(Store, left => _sidebar?.ShowExpanded(left));
        _sidebar.Closed += (_, _) => Cleanup();

        unsafe
        {
            RustCore.TrayInit((IntPtr)(delegate* unmanaged[Cdecl]<int, void>)&OnTrayCommand);
        }

        if (Store.Config.StartCollapsed)
        {
            UpdateShell();
        }
        else
        {
            _sidebar.ShowExpanded(Store.Config.IsLeft);
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnTrayCommand(int command)
    {
        var dispatcher = Current?._dispatcher;
        dispatcher?.TryEnqueue(() => Current?.HandleTrayCommand(command));
    }

    private void HandleTrayCommand(int command)
    {
        switch (command)
        {
            case CmdToggle:
                if (_sidebar is null) return;
                if (_sidebar.IsExpanded) _sidebar.Collapse();
                else _sidebar.ShowExpanded(Store.Config.IsLeft);
                break;
            case CmdExpand:
            case CmdActivate:
                _sidebar?.ShowExpanded(Store.Config.IsLeft);
                break;
            case CmdCollapse:
                _sidebar?.Collapse();
                break;
            case CmdTimer:
                ShowTimer();
                break;
            case CmdAnnotate:
                _ = StartAnnotationAsync();
                break;
            case CmdOpenConfig:
                QuickActions.OpenFolder(Store.Dir);
                break;
            case CmdExit:
                ExitApplication();
                break;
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

    /// <summary>
    /// Collapses the sidebar and hands over to the transparent annotation overlay
    /// implemented by the Rust core (layered window, live screen stays visible).
    /// </summary>
    public async Task StartAnnotationAsync()
    {
        if (_inAnnotation || _sidebar is null) return;
        _wasExpandedBeforeAnnotation = _sidebar.IsExpanded;
        _annotateLeft = _sidebar.IsLeft;
        _inAnnotation = true;
        if (_sidebar.IsExpanded) _sidebar.Collapse(animate: false);
        UpdateShell();
        await Task.Delay(160);

        if (!RustCore.AnnotateStart(_annotateLeft))
        {
            FinishAnnotation();
            return;
        }
        ShowAnnotateToolbar();
        StartAnnotateWatch();
    }

    private void ShowAnnotateToolbar()
    {
        _annotateToolbar ??= new AnnotateToolbarWindow();
        _annotateToolbar.ShowFor(_annotateLeft);
        _annotateToolbar.ShowWithAnimation();
        _annotateToolbar.Activate();
        // Hand keyboard focus back to the overlay and keep the toolbar on top of it.
        RustCore.AnnotateFocus();
        _annotateToolbar.RaiseAboveOverlay();
    }

    private void StartAnnotateWatch()
    {
        _annotateWatch?.Stop();
        _annotateWatch = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(150) };
        _annotateWatch.Tick += (_, _) =>
        {
            if (RustCore.AnnotateActive()) return;
            _annotateWatch?.Stop();
            FinishAnnotation();
        };
        _annotateWatch.Start();
    }

    private void FinishAnnotation()
    {
        _annotateWatch?.Stop();
        _inAnnotation = false;
        CloseAnnotateToolbar();
        if (_wasExpandedBeforeAnnotation)
        {
            _sidebar?.ShowExpanded(_annotateLeft);
        }
        else
        {
            UpdateShell();
        }
    }

    public void ExitApplication()
    {
        Cleanup();
        Exit();
    }

    private void CloseAnnotateToolbar()
    {
        try
        {
            _annotateToolbar?.Shutdown();
        }
        catch
        {
            // ignore
        }
        _annotateToolbar = null;
    }

    private void Cleanup()
    {
        try
        {
            _annotateWatch?.Stop();
        }
        catch
        {
            // ignore
        }
        if (_inAnnotation)
        {
            RustCore.AnnotateStop();
            _inAnnotation = false;
        }
        CloseAnnotateToolbar();
        try
        {
            _sidebar?.Shutdown();
        }
        catch
        {
            // ignore
        }
        try
        {
            _ears?.Dispose();
            _ears = null;
        }
        catch
        {
            // ignore
        }
        RustCore.TrayShutdown();
    }
}
