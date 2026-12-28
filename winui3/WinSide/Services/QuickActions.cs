using System.Diagnostics;

namespace WinSide.Services;

internal static class QuickActions
{
    public static void Launch(string target)
    {
        var psi = new ProcessStartInfo
        {
            FileName = "explorer.exe",
            Arguments = target,
            UseShellExecute = true,
        };
        try
        {
            Process.Start(psi);
        }
        catch
        {
            // ignore launch errors
        }
    }

    public static void OpenFolder(string folder)
    {
        try
        {
            Directory.CreateDirectory(folder);
            Process.Start(new ProcessStartInfo("explorer.exe", folder) { UseShellExecute = true });
        }
        catch
        {
            // ignore
        }
    }
}
