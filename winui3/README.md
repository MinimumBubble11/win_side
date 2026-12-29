# WinSide（WinUI 3 试验版）

Rust 版之外的 WinUI 3 原型，用来验证原生触控控件、Win2D 批注和 Fluent 深色界面。

## 技术栈

- .NET 8 + Windows App SDK 1.6（WinUI 3，非打包自包含）
- Win2D 1.3.2（批注墨迹）
- **Rust 核心库** [`winside-core`](../winside-core/)（`winside_core.dll`）：系统监控、音量、BitBlt 截屏、AppBar 工作区占位、`SetWindowRgn` 圆角，通过 C ABI + C# P/Invoke 调用
- 其余 Win32 P/Invoke：小耳朵窗口、窗口定位/DPI 查询

## Rust 核心库（方案 A：DLL 桥接）

`winside-core` 是独立 Rust `cdylib`，导出稳定 C ABI（见 [winside_core.h](../winside-core/winside_core.h)）：

| 导出函数 | 用途 |
|---|---|
| `winside_version()` | 核心库版本 |
| `winside_get_metrics(out)` | CPU / 内存 / C 盘占用（`GetSystemTimes` + `GlobalMemoryStatusEx` + `GetDiskFreeSpaceExW`） |
| `winside_capture_screen(x,y,w,h,buf,len)` | 冻结截屏 BGRA 像素（`BitBlt(SRCCOPY\|CAPTUREBLT)`） |
| `winside_appbar_register/remove` | `SHAppBarMessage` 工作区占位 |
| `winside_set_panel_region` | 内圆角外直角的 `SetWindowRgn` 裁剪 |
| `winside_get_volume` / `winside_set_volume` | 默认播放设备音量（Core Audio `IAudioEndpointVolume`） |

> 亮度控制因目标设备（希沃一体机面板）不支持已移除，见 `git log` 历史。

`WinSide.csproj` 里的 `BuildRustCore` / `CopyRustCore` 目标会在 `dotnet build` 前自动执行 `cargo build --release` 并把 `winside_core.dll` 复制到输出目录，因此构建时需要 Rust 工具链与 .NET 8 SDK。

## 已实现

- **侧边栏**（仿希沃侧边栏）：顶部大号时间时钟 + 日期，右上角“设置 / 返回”按钮；快捷工具与授课工具为 4 列网格的“圆角方块图标 + 下方文字”磁贴；底部固定音量滑块；深蓝配色 + 希沃蓝 `#00AEEC`。按参考比例（宽约 21.3% 屏宽，默认 328 dp；高约 45.2% 屏高；贴边垂直居中，内侧圆角），左侧/右侧展开，支持占用工作区（AppBar）与悬浮覆盖两种模式。系统状态、AppBar、圆角、音量、截屏均由 Rust 核心库提供。
- **两侧小耳朵**：Win32 原生悬浮窗口，点击展开、上下拖动调整位置，不抢焦点。
- **独立计时器**：时/分/秒三列滚动选择器（点击上下行、滚轮、触控拖动 + 惯性吸附），下方居中圆形播放/暂停键；`00:00` 正计时，其它时间倒计时；**开始后只放大显示当前计数并隐藏其它数字**（运行中高亮蓝、暂停白、结束红色“时间到！”）；结束时响铃；可拖动窗口。
- **随时批注**：启动时先收起侧栏并隐藏耳朵，冻结截屏后进入全屏 Win2D 批注窗口；侧边垂直居中工具栏（图标 + 文字：笔 / 橡皮 / 撤销 / 保存 / 退出）；再次点击“笔”弹出色盘（5 色 + 3 档粗细）；橡皮拖动擦除、再次点击“橡皮”弹出“滑动清屏”；保存 PNG 到“图片\WinSide\批注_日期_时间.png”；Esc 或退出返回并恢复侧栏展开。

## 构建

需要 .NET 8 SDK（`dotnet --version` 可用）。本机若没有全局 SDK，可用 `dotnet-install.ps1` 安装到用户目录。

```powershell
cd winui3
dotnet build WinSide\WinSide.csproj -c Debug
.\WinSide\bin\x64\Debug\net8.0-windows10.0.19041.0\win-x64\WinSide.exe
```

说明：

- `WinSide.csproj` 设置了 `EnableMsixTooling=true` + `WindowsAppSDKSelfContained=true` + `WindowsPackageType=None`，确保只装 .NET SDK（没有 Visual Studio UWP 工作负载）时也能生成 `resources.pri` 并自包含运行。
- `winui3/NuGet.Config` 显式指向 nuget.org（本机全局 NuGet 源为空）。

## 已知问题与处理

- **侧边栏/计时器窗口四周有一圈 1px 白边**：WinUI 3 的无边框窗口在系统浅色主题下仍会保留系统绘制的浅色边框，且 `SetWindowRgn` 圆角裁剪切边会露出窗口默认白色背景。修复：`App.xaml` 设置 `RequestedTheme="Dark"`；窗口创建后调用 `WindowHelper.ApplyBorderlessDarkFrame(hwnd)`（`DwmSetWindowAttribute` 开启深色框架 + 去掉 `WS_CAPTION/WS_THICKFRAME/WS_BORDER/WS_DLGFRAME` 等边框样式 + `SWP_FRAMECHANGED`）。
- **按钮出现白色焦点框**：`App.xaml` 里覆盖了全局 `Button` 样式，设置 `UseSystemFocusVisuals=False` 与 `IsTabStop=False`（触屏界面不需要键盘焦点视觉）。

## 尚未完成（后续）

- 托盘图标与单实例唤醒
- 实时透明批注（当前为冻结截图批注）
- 打包发布与签名流程
