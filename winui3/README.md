# WinSide（WinUI 3 试验版）

Rust 版之外的 WinUI 3 版本：原生触控控件 + Fluent 深色界面，核心能力由 Rust 库提供。

## 技术栈

- .NET 8 + Windows App SDK 1.6（WinUI 3，非打包自包含）
- **Rust 核心库** [`winside-core`](../winside-core/)（`winside_core.dll`）：系统监控、音量、BitBlt 截屏、AppBar 工作区占位、`SetWindowRgn` 圆角、托盘/单实例/开机自启、实时透明批注，通过 C ABI + C# P/Invoke 调用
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
| `winside_get_mute` / `winside_set_mute` | 默认播放设备静音状态与静音开关 |
| `winside_tray_init/shutdown` | 独立线程托盘图标 + 右键菜单（展开/收起/计时器/批注/配置/退出），命令经回调交给 UI 线程 |
| `winside_single_instance` | 具名互斥量单实例；重复启动时向已运行实例投递激活消息 |
| `winside_set_autostart` / `winside_get_autostart` | `HKCU\...\Run` 开机自启开关 |
| `winside_annotate_start/stop/active` | 实时透明批注覆盖层（免截屏，直接覆盖在桌面上书写） |

> 亮度控制因目标设备（希沃一体机面板）不支持已移除，见 `git log` 历史。

`WinSide.csproj` 里的 `BuildRustCore` / `CopyRustCore` 目标会在 `dotnet build` 前自动执行 `cargo build --release` 并把 `winside_core.dll` 复制到输出目录，因此构建时需要 Rust 工具链与 .NET 8 SDK。

## 已实现

- **侧边栏**（仿希沃侧边栏）：顶部大号时间时钟 + 日期，右上角“设置 / 返回”按钮；快捷工具与授课工具为 4 列网格的“圆角方块图标 + 下方文字”磁贴；底部固定音量滑块；深蓝配色 + 希沃蓝 `#00AEEC`。按参考比例（宽约 21.3% 屏宽，默认 328 dp；高约 54.2% 屏高；贴边垂直居中，内侧圆角），左侧/右侧展开，支持占用工作区（AppBar）与悬浮覆盖两种模式。系统状态、AppBar、圆角、音量、截屏均由 Rust 核心库提供。
- **两侧小耳朵**：Win32 原生悬浮窗口，点击展开、上下拖动调整位置，不抢焦点。
- **独立计时器**：时/分/秒三列滚动选择器（点击上下行、滚轮、触控拖动 + 惯性吸附），下方居中圆形播放/暂停键；`00:00` 正计时，其它时间倒计时；**开始后只放大显示当前计数并隐藏其它数字**（运行中高亮蓝、暂停白、结束红色“时间到！”）；结束时响铃；可拖动窗口。
- **随时批注（实时透明覆盖层）**：先收起侧栏并隐藏耳朵，随后由 Rust 创建全屏分层透明窗口 + 侧边工具栏，桌面上实时书写（不冻结画面）；工具栏按钮为 60 dp 圆角正方形，图标在上、文字在下（10 dp 小字），图标取自 `Segoe MDL2 Assets` 图标字体（与侧栏 `FontIcon` 同款，圆润平滑）：选择 / 笔 / 橡皮 / 撤销 / 保存 / 退出；“选择”让覆盖层点击穿透，可正常操作下层窗口而不书写，切回“笔 / 橡皮”恢复书写；默认细笔（3 dp）；再次点击“笔”弹出色盘（5 色 + 3 档粗细），再次点击“橡皮”弹出“滑动清屏”；保存时短暂隐藏覆盖层与工具栏再截屏合成笔迹，导出 PNG 到“图片\WinSide\批注_日期_时间.png”；Esc 或“退出”结束并恢复侧栏展开状态。书写时笔迹按 12 ms 合帧刷新，并且只通过 `UpdateLayeredWindowIndirect` 的脏矩形提交变化区域（笔迹为胶囊体逐像素光栅化）。
- **音量与静音**：底部滑块调节系统音量，点击左侧音量图标切换静音（图标变为带叉的静音图标并高亮为红色，拖动滑块会解除静音，启动时读取系统静音状态）。
- **托盘 / 单实例 / 开机自启**：托盘图标左键切换侧栏展开收起，右键菜单可展开侧栏、收起侧栏、计时器、随时批注、打开配置文件夹、退出（退出会移除 AppBar 与托盘图标）；重复启动第二个实例会唤起已有实例并展开侧栏；设置页新增“开机自启”开关（写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`）。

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

- 希沃 H08EB 真机（触屏 / 125% 缩放 / Win10 1809）实测
- 打包发布与签名流程
