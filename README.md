# WinSide

基于 Rust + egui 的 Windows 触控侧边栏小工具。已完成常驻小耳朵、快捷工具、系统监控、独立计时器窗口与随时批注；音量/亮度、截图冻结批注等按里程碑继续接入。

另有一个 WinUI 3 版本在 [`winui3/`](./winui3/README.md)（.NET 8 + Windows App SDK），并已与 Rust 核心库 [`winside-core/`](./winside-core/) 结合：Rust 以 `winside_core.dll`（C ABI）提供系统监控、音量、AppBar 占位、圆角裁剪、托盘/单实例/开机自启与实时透明批注，WinUI 3 通过 P/Invoke 调用，界面仿希沃侧边栏并使用原生触控控件。

## 当前功能

- **左右常驻小耳朵**：收起后屏幕左右边缘各悬浮一个小三角耳朵（默认 28 × 56 dp），像小耳朵一样贴在屏幕边缘，**不占用工作区**，最大化窗口可以铺满。贴屏幕一侧为直角，朝向屏幕中心的一侧为圆角。
- **点击展开**：点击任意一侧小耳朵，侧栏在对应侧展开（默认 360 dp），并注册为该侧 AppBar 占用展开宽度，最大化窗口会自动避让；对侧小耳朵仍悬浮保留。
- **拖动调整位置**：按住小耳朵上下拖动可调整其垂直位置（5%–95%），松手即写入配置；左右两侧位置独立保存。
- **收起**：展开后点击标题栏箭头，侧栏隐藏，恢复两侧悬浮小耳朵，工作区恢复完整。
- **工具页**：展开后默认进入“工具”页，第一屏直接展示带图标的快捷工具、授课工具（计时器 / 随时批注）与系统状态；运行状态等调试信息移到“设置”页底部。
- **快捷工具**：一键启动任务管理器、记事本、计算器、画图、资源管理器、系统设置（六个带图标的大按钮）。
- **系统状态**：CPU、内存、C 盘占用与剩余空间（后台线程 1 秒采样，收起时暂停采样）。
- **独立计时器窗口**：类似希沃白板 5 的独立置顶计时小窗，不遮挡也不抢占侧栏焦点。中部是时 / 分 / 秒滚动选择器（时 0–99，分 / 秒 0–59，可点击上下行、鼠标滚轮或按住拖动滚动），下方水平居中是圆形播放键（运行时显示暂停）。选择时间为 00:00 时按正计时运行，其它时间按倒计时运行；倒计时结束响铃并提示“时间到！”。支持左下角重置、拖动窗口移动、关闭后从工具页或托盘重新打开并保留上次位置。
- **随时批注**：全屏透明覆盖层 + 侧边浮动工具栏，可随时在任意画面上实时书写。工具栏跟随侧边栏所在侧贴在屏幕边缘、垂直居中（不放在屏幕上方，便于大屏触控），每个按钮为圆角矩形并带图标和文字：笔、橡皮、撤销、保存、退出。再次点击“笔”弹出色盘（5 种颜色 + 细 / 中 / 粗三档笔迹）；橡皮模式下拖动可擦除笔迹，再次点击“橡皮”弹出“滑动清屏”面板，向右拖动滑块清空全部笔迹；保存导出 PNG 到 `%USERPROFILE%\Pictures\WinSide\批注_日期_时间.png`（笔迹叠加在当前屏幕画面上）；Esc 或“退出”结束。入口在工具页“授课工具”和托盘菜单。
- **停靠方式**：设置页可切换“占用工作区（AppBar）”与“悬浮覆盖（置顶悬浮）”。
- **设置项**：展开侧（左/右）、展开宽度（288–520 dp）、小三角尺寸（宽 20–48 dp × 高 40–96 dp）、重置两侧小三角到居中、打开配置文件夹。
- **托盘与单实例**：托盘图标左键切换展开/收起，右键菜单可展开、收起、计时器、随时批注、打开配置、退出；重复启动会激活已运行实例并展开侧栏。
- **日志**：写入 `%LOCALAPPDATA%\WinSide\logs`。

## 构建与运行

要求：Rust stable（MSVC 工具链）、Visual Studio 2022 C++ 生成工具。

```powershell
cargo build
.\target\debug\win-side.exe
```

单元测试：

```powershell
cargo test
```

仓库内的 `dist/win-side.exe` 是已构建并签名的 release 编译产物，可直接运行；其余构建中间文件在 `.gitignore` 中排除。

## 配置文件

首次运行会生成 `%APPDATA%\WinSide\config.toml`：

```toml
edge = "right"              # 展开侧：right / left
dock_mode = "appbar"        # appbar：占用工作区；overlay：悬浮覆盖
expanded_width_dp = 360.0
handle_width_dp = 28.0      # 小耳朵宽度
handle_height_dp = 56.0     # 小耳朵高度
left_handle_y = 0.5         # 左侧小三角垂直位置（0.05–0.95）
right_handle_y = 0.5
start_collapsed = true      # 上次收起/展开状态，同时决定下次启动状态
```

## 渲染后端

默认使用 wgpu：启动时探测 DX12，可用则使用 DX12；不可用时回退到 wgpu 的 `PRIMARY | GL`。也可强制指定：

```powershell
$env:WINSIDE_RENDERER = 'glow'   # 强制 OpenGL/glow 后端
$env:WGPU_BACKEND = 'dx12'       # 透传给 wgpu 选择后端
```

## 发布签名

`scripts/sign-release.ps1` 会读取 `-SignDir`（默认 `D:\MyWorking\HeiHaDe_Neo\sign`）下的 `private.pem` / `certificate.pem` 做 Authenticode 签名：

```powershell
cargo build --release
powershell -ExecutionPolicy Bypass -File .\scripts\sign-release.ps1 -Exe .\target\release\win-side.exe
```

注意：原始 `certificate.pem` 是自签名证书且不含 Code Signing EKU，Windows 会拒绝其给 exe 签名，因此脚本会在临时目录用同一身份与私钥派生带 `codeSigning` EKU 的证书完成签名，并在结束后删除临时文件（不会把私钥复制进仓库）。自签名证书不会消除 SmartScreen 的“未知发布者”提示，仅用于带上发布者签名。

## 目录结构

```text
src/
  main.rs                 入口、渲染后端选择
  app.rs                  应用状态、侧栏界面、命令处理
  config.rs               配置读取/保存/校验
  commands.rs             跨线程命令
  features/
    sysmon.rs             系统监控采样（CPU / 内存 / 磁盘）
    launcher.rs           快捷动作启动
  icon_art.rs             图标像素生成
  logging.rs              日志初始化
  platform/
    annotate.rs           随时批注（全屏透明覆盖层、浮动工具栏、笔迹渲染与 PNG 保存）
    dock.rs               AppBar 工作区占位、窗口定位、悬浮小耳朵定位与漂移修正
    gdi_util.rs           GDI 绘制辅助（圆角矩形、圆形、文字、矢量图标）
    handles.rs            两侧原生悬浮小耳朵窗口（GDI 绘制、点击、拖动）
    layout.rs             主显示器/DPI/工作区查询
    single_instance.rs    单实例与激活信号
    timer_window.rs       独立计时器置顶小窗（滚动选择器、播放/暂停、智能正倒计时、拖动、响铃）
    tray.rs               托盘图标与菜单
  ui/
    theme.rs              深色主题
    widgets.rs            触控尺寸控件
    icons.rs              矢量图标
```
