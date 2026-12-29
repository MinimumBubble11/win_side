; WinSide 安装程序脚本（Inno Setup 6.5+）
; 先运行 installer\build.ps1 发布自包含产物，再用 ISCC 编译本脚本。

#define AppName "WinSide"
#ifndef AppVersion
  #define AppVersion "0.3.0"
#endif
#define AppPublisher "WinSide"
#define AppExeName "WinSide.exe"

[Setup]
AppId={{8E3B5C1A-4F62-4D8E-9B7A-2C6D1F0E5A93}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
VersionInfoVersion={#AppVersion}.0
DefaultDirName={autopf}\WinSide
DefaultGroupName=WinSide
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=WinSideSetup-{#AppVersion}
SetupIconFile=..\winui3\WinSide\Assets\win-side.ico
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName} {#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
AppMutex=Local\WinSideSingleInstance
CloseApplications=yes
SetupLogging=yes

[Languages]
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startup"; Description: "开机自动启动 WinSide"; GroupDescription: "其他选项："

[Files]
Source: "..\dist\publish\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\WinSide"; Filename: "{app}\{#AppExeName}"; Comment: "WinSide 触控侧边栏"
Name: "{autodesktop}\WinSide"; Filename: "{app}\{#AppExeName}"; Comment: "WinSide 触控侧边栏"; Tasks: desktopicon

[Registry]
; 与程序内“开机自启”开关使用同一个 Run 值，互不冲突。
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "WinSide"; ValueData: """{app}\{#AppExeName}"""; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "{app}\{#AppExeName}"; Description: "启动 WinSide"; Flags: nowait postinstall skipifsilent
