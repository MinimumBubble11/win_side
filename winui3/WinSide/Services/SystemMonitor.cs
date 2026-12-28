using System.Diagnostics;
using System.Runtime.InteropServices;

namespace WinSide.Services;

internal readonly record struct SystemMetrics(double CpuPercent, double MemoryPercent, double MemoryUsedGb, double MemoryTotalGb, double DiskPercent, double DiskFreeGb, double DiskTotalGb);

internal sealed class SystemMonitor : IDisposable
{
    [StructLayout(LayoutKind.Sequential)]
    private struct FILETIME
    {
        public uint Low;
        public uint High;
        public ulong Value => ((ulong)High << 32) | Low;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MEMORYSTATUSEX
    {
        public uint dwLength;
        public uint dwMemoryLoad;
        public ulong ullTotalPhys;
        public ulong ullAvailPhys;
        public ulong ullTotalPageFile;
        public ulong ullAvailPageFile;
        public ulong ullTotalVirtual;
        public ulong ullAvailVirtual;
        public ulong ullAvailExtendedVirtual;
    }

    [DllImport("kernel32.dll")]
    private static extern bool GetSystemTimes(out FILETIME idle, out FILETIME kernel, out FILETIME user);

    [DllImport("kernel32.dll")]
    private static extern bool GlobalMemoryStatusEx(ref MEMORYSTATUSEX status);

    private ulong _prevIdle, _prevKernel, _prevUser;
    private bool _hasPrev;
    private double _cpu;
    private readonly Timer _timer;

    public SystemMetrics Metrics { get; private set; }

    public SystemMonitor()
    {
        _timer = new Timer(_ => Sample(), null, 0, 1000);
    }

    private void Sample()
    {
        if (GetSystemTimes(out var idle, out var kernel, out var user))
        {
            ulong i = idle.Value, k = kernel.Value, u = user.Value;
            if (_hasPrev)
            {
                var di = i - _prevIdle;
                var dk = k - _prevKernel;
                var du = u - _prevUser;
                var total = dk + du;
                if (total > 0)
                {
                    _cpu = Math.Clamp(100.0 * (total - di) / total, 0, 100);
                }
            }
            _prevIdle = i;
            _prevKernel = k;
            _prevUser = u;
            _hasPrev = true;
        }

        double memPercent = 0, usedGb = 0, totalGb = 0;
        var mem = new MEMORYSTATUSEX { dwLength = (uint)Marshal.SizeOf<MEMORYSTATUSEX>() };
        if (GlobalMemoryStatusEx(ref mem))
        {
            totalGb = mem.ullTotalPhys / 1024.0 / 1024.0 / 1024.0;
            usedGb = (mem.ullTotalPhys - mem.ullAvailPhys) / 1024.0 / 1024.0 / 1024.0;
            memPercent = totalGb > 0 ? usedGb / totalGb * 100.0 : 0;
        }

        double diskPercent = 0, diskFreeGb = 0, diskTotalGb = 0;
        try
        {
            var drive = new DriveInfo("C");
            if (drive.IsReady)
            {
                diskTotalGb = drive.TotalSize / 1024.0 / 1024.0 / 1024.0;
                diskFreeGb = drive.AvailableFreeSpace / 1024.0 / 1024.0 / 1024.0;
                diskPercent = diskTotalGb > 0 ? (1 - diskFreeGb / diskTotalGb) * 100.0 : 0;
            }
        }
        catch
        {
            // ignore disk errors
        }

        Metrics = new SystemMetrics(_cpu, memPercent, usedGb, totalGb, diskPercent, diskFreeGb, diskTotalGb);
    }

    public void Dispose() => _timer.Dispose();
}
