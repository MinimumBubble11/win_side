using System.Diagnostics;
using System.Runtime.InteropServices;
using WinSide.Interop;

namespace WinSide.Services;

internal static class QuickActions
{
    public static void Launch(string target)
    {
        try
        {
            // ShellExecute the target directly: wrapping it in "explorer.exe <target>"
            // makes Explorer treat unknown names as paths and fall back to Documents.
            Process.Start(new ProcessStartInfo
            {
                FileName = target,
                UseShellExecute = true,
            });
        }
        catch
        {
            // ignore launch errors
        }
    }

    /// <summary>
    /// Toggles the Windows touch keyboard (TabTip), not the accessibility OSK.
    /// Uses the shell's ITipInvocation toggle and falls back to starting TabTip.exe.
    /// </summary>
    public static void ToggleTouchKeyboard()
    {
        try
        {
            var tip = (ITipInvocation)new TipInvocation();
            tip.Toggle(Native.GetForegroundWindow());
            return;
        }
        catch
        {
            // fall through to launching TabTip.exe
        }
        try
        {
            var path = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.CommonProgramFiles),
                "microsoft shared",
                "ink",
                "TabTip.exe");
            if (File.Exists(path))
            {
                Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
            }
        }
        catch
        {
            // ignore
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

[ComImport]
[Guid("4ce576fa-83dc-4f88-951c-9d0782b4e376")]
internal class TipInvocation
{
}

[ComImport]
[Guid("37c994e7-432b-4834-a2f7-dce1f13b834b")]
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface ITipInvocation
{
    void Toggle(IntPtr hwnd);
}
