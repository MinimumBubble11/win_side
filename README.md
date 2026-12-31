# WinSide

Windows 触屏侧边栏小工具（目标设备：希沃 H08EB 触控一体机，1920×1080 @125%）。WinUI 3 主程序 + Rust 核心库：仿希沃侧边栏展开/收起、两侧常驻小耳朵、快捷工具、系统状态、独立计时器、随时批注、音量控制等。

## 技术栈

- **主程序** [`app/`](./app/)：WinUI 3（.NET 8 + Windows App SDK 1.6，非打包自包含），原生触控控件 + Fluent 深色界面
- **核心库** [`core/`](./core/)：Rust `cdylib`（crate `winside-core` → `winside_core.dll`），通过 C ABI 提供系统监控、音量/静音、BitBlt 截屏、AppBar 工作区占位、圆角裁剪、小耳朵胶囊绘制、托盘/单实例/开机自启、实时透明批注
- **安装包** [`installer/`](./installer/)：Inno Setup 6 脚本，产物输出到 `dist/`

## 目录结构

```text
app/                          WinUI 3 主程序
  WinSide/                    项目与源码
    App.xaml(.cs)             应用入口、单实例/托盘命令、批注启动流程
    SidebarWindow.xaml(.cs)   侧栏（时钟、工具页、设置页、音量）
    TimerWindow.xaml(.cs)     独立计时器窗口
    AnnotateToolbarWindow.*   批注浮动工具栏
    Controls/ Interop/ Services/ Assets/
  NuGet.Config
  README.md                   功能清单、实现细节与已知问题（主文档）
core/                         Rust 核心库（crate winside-core）
  src/lib.rs                  系统监控 / 音量 / AppBar / 圆角 / 小耳朵绘制 / 截屏
  src/annotate.rs             实时透明批注覆盖层（笔迹、橡皮、撤销、清屏）
  src/tray.rs                 托盘图标与菜单
  src/layout.rs, gdi_util.rs
  winside_core.h              C ABI 导出声明
installer/                    安装包（build.ps1 / WinSide.iss / ChineseSimplified.isl）
scripts/                      发布签名脚本（sign-release.ps1）
dist/                         已打包的安装程序（WinSideSetup-<版本>.exe）
WinSide.sln                   解决方案（引用 app/WinSide/WinSide.csproj）
```

> 早期基于 Rust + egui 的实现已从当前代码树移除，需要时可在 `git log` 历史中找回。

## 开发

要求：.NET 8 SDK、Rust stable（MSVC 工具链）。

```powershell
# 构建并运行主程序（dotnet build 会自动 cargo build --release 并复制 winside_core.dll）
cd app
dotnet build WinSide\WinSide.csproj -c Debug
.\WinSide\bin\x64\Debug\net8.0-windows10.0.19041.0\win-x64\WinSide.exe

# Rust 核心库测试与 lint
cd ..\core
cargo test
cargo clippy --all-targets -- -D warnings
```

## 安装包

```powershell
winget install JRSoftware.InnoSetup   # 首次需要
powershell -ExecutionPolicy Bypass -File installer\build.ps1   # 生成 dist\WinSideSetup-0.3.0.exe
```

## 发布签名

`scripts/sign-release.ps1 -Exe <exe 路径>` 会用本地私钥在临时目录派生带 Code Signing EKU 的证书完成 Authenticode 签名（默认签名目录 `D:\MyWorking\HeiHaDe_Neo\sign`，可用 `-SignDir` 覆盖；不会把私钥写入仓库）。自签名证书不会消除 SmartScreen 提示。

功能清单、实现细节与已知问题见 [`app/README.md`](./app/README.md)。