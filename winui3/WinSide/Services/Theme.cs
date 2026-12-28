using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.UI;

namespace WinSide.Services;

internal static class Theme
{
    public static readonly Color Bg = Color.FromArgb(255, 13, 21, 33);
    public static readonly Color Card = Color.FromArgb(255, 24, 38, 57);
    public static readonly Color CardHover = Color.FromArgb(255, 33, 51, 75);
    public static readonly Color CardActive = Color.FromArgb(255, 40, 63, 92);
    public static readonly Color Border = Color.FromArgb(255, 42, 61, 86);
    public static readonly Color Accent = Color.FromArgb(255, 56, 189, 248);
    public static readonly Color AccentSoft = Color.FromArgb(255, 24, 64, 92);
    public static readonly Color Text = Color.FromArgb(255, 236, 244, 252);
    public static readonly Color Muted = Color.FromArgb(255, 150, 169, 192);
    public static readonly Color Dim = Color.FromArgb(255, 104, 122, 146);
    public static readonly Color Danger = Color.FromArgb(255, 248, 113, 113);

    public static SolidColorBrush Brush(Color c) => new(c);

    public static SolidColorBrush Res(string key) => (SolidColorBrush)Application.Current.Resources[key];
}
