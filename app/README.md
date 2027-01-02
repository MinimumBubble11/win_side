# WinSide 主程序（WinUI 3）

WinSide 的主实现：原生触控控件 + Fluent 深色界面，系统底层能力由 Rust 核心库提供。

## 技术栈

- .NET 8 + Windows App SDK 1.6（WinUI 3，非打包自包含）
- **Rust 核心库** [`core/`](../core/)（crate `winside-core`，产物 `winside_core.dll`）：系统监控、音量/静音、BitBlt 截屏、AppBar 工作区占位、`SetWindowRgn` 圆角、小耳朵胶囊绘制、托盘/单实例/开机自启、实时透明批注，通过 C ABI + C# P/Invoke 调用
- 其余 Win32 P/Invoke：小耳朵窗口、窗口定位/DPI 查询

## Rust 核心库（DLL 桥接）

`core/`（crate 名 `winside-core`）是独立 Rust `cdylib`，导出稳定 C ABI（见 [winside_core.h](../core/winside_core.h)）：

| 导出函数 | 用途 |
|---|---|
| `winside_version()` | 核心库版本 |
| `winside_get_metrics(out)` | CPU / 内存 / C 盘占用（`GetSystemTimes` + `GlobalMemoryStatusEx` + `GetDiskFreeSpaceExW`） |
| `winside_capture_screen(x,y,w,h,buf,len)` | 冻结截屏 BGRA 像素（`BitBlt(SRCCOPY\|CAPTUREBLT)`） |
| `winside_appbar_register/remove` | `SHAppBarMessage` 工作区占位 |
| `winside_set_panel_region` | 内圆角外直角的 `SetWindowRgn` 裁剪 |
| `winside_paint_ear` | 分层窗口按像素抗锯齿绘制小耳朵胶囊（半透明黑底 + 灰色描边） |
| `winside_get_volume` / `winside_set_volume` | 默认播放设备音量（Core Audio `IAudioEndpointVolume`） |
| `winside_get_mute` / `winside_set_mute` | 默认播放设备静音状态与静音开关 |
| `winside_tray_init/shutdown` | 独立线程托盘图标 + 右键菜单（展开/收起/计时器/批注/配置/退出），命令经回调交给 UI 线程 |
| `winside_single_instance` | 具名互斥量单实例；重复启动时向已运行实例投递激活消息 |
| `winside_set_autostart` / `winside_get_autostart` | `HKCU\...\Run` 开机自启开关 |
| `winside_annotate_start/stop/active` | 实时透明批注覆盖层（免截屏，直接覆盖在桌面上书写） |

> 亮度控制因目标设备（希沃一体机面板）不支持已移除，见 `git log` 历史。

`WinSide.csproj` 里的 `BuildRustCore` / `CopyRustCore` 目标会在 `dotnet build` 前自动执行 `cargo build --release` 并把 `winside_core.dll` 复制到输出目录，因此构建时需要 Rust 工具链与 .NET 8 SDK。

## 已实现

- **侧边栏**（仿希沃侧边栏）：顶部大号时间时钟 + 日期，右上角“设置 / 返回”按钮；快捷工具与授课工具为 4 列网格的“圆角方块图标 + 下方文字”磁贴；底部固定音量滑块；深蓝配色 + 希沃蓝 `#00AEEC`。按参考比例（宽约 21.3% 屏宽，默认 328 dp；高约 54.2% 屏高起；贴边垂直居中，内侧圆角），左侧/右侧展开，支持占用工作区（AppBar）与悬浮覆盖两种模式。高度会按内容自动加高（至少保证“授课工具 + 快捷工具”两张卡片完整显示，解决 1920×1080 @150% 这类 DIP 高度偏小的屏幕上快捷工具第二行被裁掉的问题，其余卡片继续滚动）；侧栏收起后再次展开会回到默认的“工具”页并滚到顶部。系统状态、AppBar、圆角、音量、截屏均由 Rust 核心库提供。
- **两侧小耳朵**：Win32 分层悬浮窗口，半透明黑色胶囊 + 灰色描边（无三角箭头，距屏幕边缘 3 dp，宽约 6.4 dp、高约 47 dp）；点击展开、上下拖动调整位置（拖动使用窗口消息自带的坐标，触屏同样可用），不抢焦点；左右两侧小耳朵共用同一个垂直位置，拖动任意一侧时另一侧同步移动；窗口点击区域向外各延伸一个胶囊尺寸（总大小为胶囊的 3 倍，125% 下约 24×174 px，透明区域用 alpha=1 保证可点击）。窗口尺寸按 `GetDpiForMonitor` 的显示器 DPI 计算（此前按前台窗口 DPI，前台是 DPI-unaware 进程时会取到 96 dpi 导致胶囊偶发缩小）。
- **快捷工具**：任务管理器 / 记事本 / 计算器 / 画图 / 资源管理器 / 系统设置（直接 ShellExecute 目标，不再经 `explorer.exe` 打开文档文件夹），以及“虚拟键盘”磁贴调用系统触摸键盘 TabTip（`ITipInvocation.Toggle`，失败时回退启动 `TabTip.exe`）。
- **默认停靠方式**：默认“悬浮覆盖”（可在设置里切换为占用工作区 AppBar）；右上角按钮顺序为“设置”在左、收起箭头在右。
- **独立计时器**：时/分/秒三列滚动选择器（整个数字显示区域（含列间隙与两侧空白）都可拖动，也支持点击上下行、滚轮、惯性吸附，选中数字无边框；拖动按 XAML 指针 Y 坐标计算，鼠标与触屏都可用），下方居中圆形播放/暂停键；`00:00` 正计时，其它时间倒计时；**开始后只放大显示当前计数并隐藏其它数字**（运行中高亮蓝、暂停白、结束红色“时间到！”）；结束时循环播放 `C:\Windows\Media\Alarm02.wav`（winmm `PlaySound`，`SND_LOOP`），30 秒后自动停止，重置/关闭/重新开始也会立即停止；窗口可拖动：顶部标题区域（关闭按钮以左）通过 `InputNonClientPointerSource` 标成系统原生标题区（Caption），由系统直接拖动窗口（触屏/鼠标都顺滑、无跟随计算），不可用时回退为 XAML 指针拖动 + 同步 `SetWindowPos`。
- **随时批注（实时透明覆盖层）**：先收起侧栏并隐藏耳朵，随后由 Rust 创建全屏分层透明覆盖层（只负责笔迹渲染，`winside_annotate_*` 导出工具/颜色/笔宽/撤销/清屏/聚焦），工具栏为独立的 WinUI 窗口 `AnnotateToolbarWindow`（顶部居中置顶、按住按钮或工具栏空白处都可拖动到屏幕任意位置、不进任务栏；整窗（含按钮）都标记为系统 Caption 区域，窗口拖动全部交给系统原生移动循环；按钮点击改由窗口子类（`SetWindowSubclass`）从 `WM_NCLBUTTONDOWN/UP` 等非客户区鼠标消息识别：按在按钮上且位移未超过系统拖动阈值时算点击，超过阈值则把按下交回 `WM_NCLBUTTONDOWN + HTCAPTION` 进入原生移动循环，因此按住按钮拖动与按住边距拖动完全一致；原来的 XAML 指针拖动/`Passthrough` 方案已移除）。按钮为紧邻排列的正方形单元格（44 dp，单元格之间 1 dp 细竖线分隔、上下各留 10 dp 空隙；窗口 224 × 44 dp，无逐按钮描边），选中/按下/悬浮用内缩 3 dp、圆角 9 dp 的方块填充（选中为 `AccentSoft` 填充 + 强调色文字，无描边）；图标 13 dp、文字 6.5 dp，`Segoe MDL2 Assets` 图标字体：选择 / 笔 / 橡皮 / 撤销 / 退出；“选择”让覆盖层点击穿透，可正常操作下层窗口而不书写，切回“笔 / 橡皮”恢复书写；默认细笔（3 dp）；再次点击“笔”弹出 WinUI 色盘（5 色 + 3 档粗细，弹层可超出工具栏窗口），再次点击“橡皮”弹出“滑动清屏”（原生 WinUI `Slider`：拖到右侧 ≥90% 松手清空笔迹并切回“笔”，松手/关闭面板都会归零）；“撤销”按动作回退（Rust 侧快照栈，最多 32 步）：写下一笔后撤销删除这一笔，橡皮擦除（整笔或局部拆分）后撤销还原被擦除的原始笔迹，清屏后撤销还原清屏前的全部笔迹，一次橡皮拖动只算一步，历史为空时撤销无效果；Esc 或“退出”结束并恢复侧栏展开状态（原“保存 PNG”按钮有问题，已整体移除，Rust 侧 `winside_annotate_save` 与 `png` 依赖一并删除）。书写时笔迹按 12 ms 合帧刷新，并且只通过 `UpdateLayeredWindowIndirect` 的脏矩形提交变化区域（笔迹为胶囊体逐像素光栅化）。覆盖层对 `WM_MOUSEACTIVATE` 返回 `MA_NOACTIVATE`（书写/擦除不会激活覆盖层），并在激活（改为 `PostMessage` 延后抬升）与按下时重新抬升工具栏，避免全屏覆盖层跳到工具栏上层吞掉按钮点击。
- **音量与静音**：底部滑块调节系统音量，点击左侧音量图标切换静音（图标变为带叉的静音图标并高亮为红色，拖动滑块会解除静音，启动时读取系统静音状态）。拖动（或点击轨道）松开滑块后，若音量确实发生变化，会用 `PlaySound` 播放系统提示音 `C:\Windows\Media\Windows Background.wav`（与 Windows 音量面板调节后的反馈音一致，按新音量播放）。
- **窗口动画**：侧边栏自制从停靠屏幕边缘弹出的滑动动画——展开时先把窗口放到屏幕外侧、等首帧渲染（`CompositionTarget.Rendering` 两帧）后再滑入，避免滑动时先出现一帧黑色空窗口；收起时反向滑出后再隐藏并释放 AppBar；时长为 200 ms、缓出曲线（`1-(1-t)³`）、15 ms 一步 `SetWindowPos`，纯位移不淡入淡出；从批注返回恢复侧栏时同样播放滑入；批注启动时侧栏直接收起（`Collapse(animate: false)`）不播放动画；系统关闭“显示动画”时（`SPI_GETCLIENTAREAANIMATION`）跳过全部动画。计时器窗口与批注工具栏显示/隐藏使用 `WindowFade` 淡入淡出（180 ms、缓出、15 ms 一步）：显示时先加 `WS_EX_LAYERED` 并把窗口 alpha 设为 0 后 `ShowWindow`，等 `CompositionTarget.Rendering` 两帧确认 WinUI 已渲染内容再把 alpha 从 0 动画到 255，完成后移除分层样式；隐藏时先把 alpha 动画到 0，再 `ShowWindow(SW_HIDE)` 并移除分层样式（批注工具栏淡出完成后再 `Close`）；系统关闭“显示动画”时直接显示/隐藏。不使用 `AnimateWindow(AW_BLEND)`：它会在 WinUI 组合器绘制内容之前把窗口临时切成黑色分层表面，实测只能看到黑色矩形淡入淡出而不是内容淡入。
- **托盘 / 单实例 / 开机自启**：托盘图标左键切换侧栏展开收起，右键菜单可展开侧栏、收起侧栏、计时器、随时批注、打开配置文件夹、退出（退出会移除 AppBar 与托盘图标）；重复启动第二个实例会唤起已有实例并展开侧栏；设置页新增“开机自启”开关（写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`）。

## 构建

需要 .NET 8 SDK（`dotnet --version` 可用）。本机若没有全局 SDK，可用 `dotnet-install.ps1` 安装到用户目录。

```powershell
cd app
dotnet build WinSide\WinSide.csproj -c Debug
.\WinSide\bin\x64\Debug\net8.0-windows10.0.19041.0\win-x64\WinSide.exe
```

说明：

- `WinSide.csproj` 设置了 `EnableMsixTooling=true` + `WindowsAppSDKSelfContained=true` + `WindowsPackageType=None`，确保只装 .NET SDK（没有 Visual Studio UWP 工作负载）时也能生成 `resources.pri` 并自包含运行。
- `app/NuGet.Config` 显式指向 nuget.org（本机全局 NuGet 源为空）。
- 仓库根目录的 `WinSide.sln` 直接引用 `app/WinSide/WinSide.csproj`，可在 Visual Studio / VS Code 中打开。

## 已知问题与处理

- **侧边栏/计时器窗口四周有一圈 1px 白边**：WinUI 3 的无边框窗口在系统浅色主题下仍会保留系统绘制的浅色边框，且 `SetWindowRgn` 圆角裁剪切边会露出窗口默认白色背景。修复：`App.xaml` 设置 `RequestedTheme="Dark"`；窗口创建后调用 `WindowHelper.ApplyBorderlessDarkFrame(hwnd)`（`DwmSetWindowAttribute` 开启深色框架 + 去掉 `WS_CAPTION/WS_THICKFRAME/WS_BORDER/WS_DLGFRAME` 等边框样式 + `SWP_FRAMECHANGED`）。
- **按钮出现白色焦点框**：`App.xaml` 里覆盖了全局 `Button` 样式，设置 `UseSystemFocusVisuals=False` 与 `IsTabStop=False`（触屏界面不需要键盘焦点视觉）。
- **窗口圆角镂空/锯齿**：之前用 `SetWindowRgn` 裁圆角，与 Windows 11 DWM 自带的圆角半径不一致，边角会露出一弯桌面。现在四角全圆的窗口（计时器、批注工具栏）在 Win11 上改用 `DWMWA_WINDOW_CORNER_PREFERENCE=DWMWCP_ROUND` 由 DWM 平滑绘制并清掉窗口区域；只能单侧圆角的侧栏关闭 DWM 圆角（`DWMWCP_DONOTROUND`）后继续用区域裁剪，Windows 10 上自动回退为区域裁剪；小耳朵改为分层窗口按像素抗锯齿绘制，不再需要裁剪区域。

## 安装程序

[`installer/`](../installer/) 使用 Inno Setup 6 打包自包含安装包（无需预装 .NET 或 Windows App SDK 运行时）：

```powershell
winget install JRSoftware.InnoSetup   # 首次需要安装 Inno Setup 6
powershell -ExecutionPolicy Bypass -File installer\build.ps1   # 默认版本 0.3.0，可用 -Version 覆盖
```

脚本会先 `dotnet publish -c Release -r win-x64 --self-contained` 到 `dist\publish`（含 `WinSide.exe`、`winside_core.dll` 与 Windows App SDK 自包含文件），再编译 `installer\WinSide.iss` 生成 `dist\WinSideSetup-<版本>.exe`。

安装包行为（按用户安装，无需管理员权限）：

- 安装到 `%LOCALAPPDATA%\Programs\WinSide`，创建开始菜单快捷方式、“启动 WinSide”完成页选项
- 任务页可勾选“创建桌面快捷方式”“开机自动启动 WinSide”（开机自启写入与程序内开关相同的 `HKCU\...\Run\WinSide`，卸载时自动清除）
- 安装/卸载前通过互斥量 `Local\WinSideSingleInstance` 检测并请求关闭正在运行的 WinSide
- 卸载时删除安装目录、开始菜单快捷方式与开机自启注册表值，保留 `%APPDATA%\WinSide` 配置

## 尚未完成（后续）

- 希沃 H08EB 真机（触屏 / 125% 缩放 / Win10 1809）实测
- 代码签名（当前 exe 与安装包均未签名，SmartScreen 会提示未知发布者）
