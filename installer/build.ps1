# 构建 WinSide 安装程序：先 dotnet publish 自包含产物，再用 Inno Setup 打包。
param(
    [string]$Version = "0.3.0",
    [string]$Configuration = "Release"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$publishDir = Join-Path $root "dist\publish"

$dotnet = Join-Path $env:LOCALAPPDATA "Microsoft\dotnet\dotnet.exe"
if (-not (Test-Path $dotnet)) { $dotnet = "dotnet" }

Get-Process -Name "WinSide" -ErrorAction SilentlyContinue | ForEach-Object {
    try { $_.Kill() } catch {}
}
Start-Sleep -Milliseconds 500

if (Test-Path $publishDir) { Remove-Item $publishDir -Recurse -Force }
& $dotnet publish (Join-Path $root "winui3\WinSide\WinSide.csproj") `
    -c $Configuration -r win-x64 --self-contained true `
    -p:WindowsPackageType=None -p:WindowsAppSDKSelfContained=true `
    -o $publishDir -v minimal
if ($LASTEXITCODE -ne 0) { throw "dotnet publish 失败 ($LASTEXITCODE)" }
if (-not (Test-Path (Join-Path $publishDir "winside_core.dll"))) { throw "发布目录缺少 winside_core.dll" }

$iscc = @(
    (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
    "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
    "C:\Program Files\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "未找到 Inno Setup 6（ISCC.exe），请先安装：winget install JRSoftware.InnoSetup" }

& $iscc "/DAppVersion=$Version" (Join-Path $PSScriptRoot "WinSide.iss")
if ($LASTEXITCODE -ne 0) { throw "ISCC 编译失败 ($LASTEXITCODE)" }

$setup = Join-Path $root "dist\WinSideSetup-$Version.exe"
$sizeMb = [math]::Round((Get-Item $setup).Length / 1MB, 1)
Write-Host "生成安装程序：$setup ($sizeMb MB)"
