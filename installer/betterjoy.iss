#ifndef SourceDir
  #define SourceDir "..\rust\target\package\betterjoy-rust-windows-x64"
#endif
#ifndef OutputDir
  #define OutputDir "..\rust\target\package"
#endif

[Setup]
AppId={{D8D5E351-2044-4BC8-B08E-691203C8549A}
AppName=BetterJoyR
AppVersion=0.2.0
AppPublisher=BetterJoyR
DefaultDirName={autopf}\BetterJoyR
DefaultGroupName=BetterJoyR
UninstallDisplayIcon={app}\betterjoy.exe
ArchitecturesInstallIn64BitMode=x64compatible
ArchitecturesAllowed=x64compatible
PrivilegesRequired=admin
OutputDir={#OutputDir}
OutputBaseFilename=betterjoy-rust-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupLogging=yes

[Languages]
Name: "chinesesimplified"; MessagesFile: "{#SourcePath}\ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "附加快捷方式："; Flags: unchecked
Name: "hidhide"; Description: "安装 HidHide 驱动（自动屏蔽实体手柄，仅安装时需要一次管理员授权）"; GroupDescription: "附加组件："; Check: not WizardSilent

[Files]
Source: "{#SourceDir}\betterjoy.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\betterjoy.toml"; DestDir: "{app}"; Flags: onlyifdoesntexist uninsneveruninstall
Source: "{#SourcePath}\vendor\HidHide_1.5.230_x64.exe"; DestDir: "{app}\vendor"; Flags: ignoreversion
Source: "{#SourcePath}\vendor\HidHide-LICENSE.txt"; DestDir: "{app}\vendor"; Flags: ignoreversion

[Icons]
Name: "{group}\BetterJoyR"; Filename: "{app}\betterjoy.exe"; WorkingDir: "{app}"
Name: "{group}\使用说明"; Filename: "{app}\README.md"
Name: "{autodesktop}\BetterJoyR"; Filename: "{app}\betterjoy.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[InstallDelete]
Type: files; Name: "{app}\betterjoy-settings.exe"
Type: files; Name: "{group}\BetterJoy 设置.lnk"
Type: files; Name: "{group}\BetterJoy Rust.lnk"
Type: files; Name: "{group}\BetterJoy Rust x64.lnk"
Type: files; Name: "{group}\BetterJoy.lnk"
Type: files; Name: "{autodesktop}\BetterJoy-Rust-rewrite.lnk"
Type: files; Name: "{commonprograms}\BetterJoy-Rust-rewrite\BetterJoy-Rust-rewrite.lnk"
Type: files; Name: "{commonprograms}\BetterJoy-Rust-rewrite\使用说明.lnk"
Type: files; Name: "{autodesktop}\HidHide Configuration Client.lnk"

[Run]
Filename: "{app}\vendor\HidHide_1.5.230_x64.exe"; Parameters: "/exenoui /qn /norestart"; StatusMsg: "正在安装 HidHide 驱动..."; Tasks: hidhide; Check: not WizardSilent; Flags: waituntilterminated
