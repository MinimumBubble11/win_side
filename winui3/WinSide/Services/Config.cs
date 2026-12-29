using System.Text.Json;
using System.Text.Json.Serialization;

namespace WinSide.Services;

public sealed class Config
{
    public string Edge { get; set; } = "right";
    public string DockMode { get; set; } = "overlay";
    public double WidthDip { get; set; } = 328.0;
    public double LeftEarY { get; set; } = 0.5;
    public double RightEarY { get; set; } = 0.5;
    public bool StartCollapsed { get; set; } = true;

    [JsonIgnore]
    public bool IsLeft => Edge == "left";
    [JsonIgnore]
    public bool IsAppBar => DockMode == "appbar";

    public void Sanitize()
    {
        if (Edge != "left" && Edge != "right") Edge = "right";
        if (DockMode != "appbar" && DockMode != "overlay") DockMode = "overlay";
        WidthDip = Math.Clamp(double.IsFinite(WidthDip) ? WidthDip : 328, 288, 520);
        LeftEarY = Math.Clamp(double.IsFinite(LeftEarY) ? LeftEarY : 0.5, 0.05, 0.95);
        RightEarY = Math.Clamp(double.IsFinite(RightEarY) ? RightEarY : 0.5, 0.05, 0.95);
    }

    public double EarY(bool left)
    {
        return left ? LeftEarY : RightEarY;
    }

    public void SetEarY(bool left, double y)
    {
        y = Math.Clamp(y, 0.05, 0.95);
        if (left) LeftEarY = y; else RightEarY = y;
    }
}

public sealed class ConfigStore
{
    private static readonly JsonSerializerOptions Options = new()
    {
        WriteIndented = true,
        PropertyNameCaseInsensitive = true,
    };

    public string Dir { get; }
    public string Path { get; }
    public Config Config { get; }

    public ConfigStore()
    {
        Dir = System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "WinSide");
        Path = System.IO.Path.Combine(Dir, "config.json");
        Config = Load();
    }

    private Config Load()
    {
        try
        {
            if (File.Exists(Path))
            {
                var cfg = JsonSerializer.Deserialize<Config>(File.ReadAllText(Path), Options) ?? new Config();
                cfg.Sanitize();
                return cfg;
            }
        }
        catch
        {
            // fall through to defaults
        }
        var def = new Config();
        def.Sanitize();
        return def;
    }

    public void Save()
    {
        try
        {
            Directory.CreateDirectory(Dir);
            File.WriteAllText(Path, JsonSerializer.Serialize(Config, Options));
        }
        catch
        {
            // ignore config save errors
        }
    }
}

