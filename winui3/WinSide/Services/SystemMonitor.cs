namespace WinSide.Services;

internal readonly record struct SystemMetrics(double CpuPercent, double MemoryPercent, double MemoryUsedGb, double MemoryTotalGb, double DiskPercent, double DiskFreeGb, double DiskTotalGb);

/// <summary>Samples CPU / memory / disk through the Rust core library.</summary>
internal sealed class SystemMonitor : IDisposable
{
    private readonly Timer _timer;

    public SystemMetrics Metrics { get; private set; }

    public SystemMonitor()
    {
        Sample();
        _timer = new Timer(_ => Sample(), null, 1000, 1000);
    }

    private void Sample()
    {
        if (!Interop.RustCore.TryGetMetrics(out var m)) return;
        Metrics = new SystemMetrics(
            m.CpuPercent,
            m.MemoryPercent,
            m.MemoryUsedGb,
            m.MemoryTotalGb,
            m.DiskPercent,
            m.DiskFreeGb,
            m.DiskTotalGb);
    }

    public void Dispose() => _timer.Dispose();
}
