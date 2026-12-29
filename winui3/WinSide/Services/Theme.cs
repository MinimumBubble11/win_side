using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.UI;

namespace WinSide.Services;

/// <summary>Seewo-like navy palette with the #00AEEC accent.</summary>
internal static class Theme
{
    public static readonly Color Bg = Color.FromArgb(255, 30, 42, 68);
    public static readonly Color Elevated = Color.FromArgb(255, 36, 50, 79);
    public static readonly Color Card = Color.FromArgb(255, 42, 58, 92);
    public static readonly Color CardHover = Color.FromArgb(255, 51, 70, 108);
    public static readonly Color CardActive = Color.FromArgb(255, 60, 83, 127);
    public static readonly Color Border = Color.FromArgb(255, 58, 78, 117);
    public static readonly Color Accent = Color.FromArgb(255, 0, 174, 236);
    public static readonly Color AccentSoft = Color.FromArgb(255, 20, 64, 94);
    public static readonly Color Text = Color.FromArgb(255, 243, 247, 255);
    public static readonly Color Muted = Color.FromArgb(255, 171, 187, 216);
    public static readonly Color Dim = Color.FromArgb(255, 127, 145, 176);
    public static readonly Color Danger = Color.FromArgb(255, 248, 113, 113);

    public static SolidColorBrush Brush(Color c) => new(c);

    public static SolidColorBrush Res(string key) => (SolidColorBrush)Application.Current.Resources[key];
}
