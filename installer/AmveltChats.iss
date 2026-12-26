#ifndef AppVersion
  #define AppVersion "0.2.0"
#endif

[Setup]
AppId={{9E2BC54E-11AA-489A-94AC-DFDA2C193FC1}
AppName=Amvelt Chats
AppVersion={#AppVersion}
AppPublisher=Amvelt Chats
AppPublisherURL=https://github.com/anubhav-n-mishra/Amvelt-Chat
AppSupportURL=https://github.com/anubhav-n-mishra/Amvelt-Chat/issues
AppUpdatesURL=https://github.com/anubhav-n-mishra/Amvelt-Chat/releases
DefaultDirName={localappdata}\Programs\Amvelt Chats
DefaultGroupName=Amvelt Chats
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
SetupIconFile=..\assets\amvelt.ico
UninstallDisplayIcon={app}\Amvelt Chats.exe
OutputDir=..\dist
OutputBaseFilename=Amvelt-Chats-Setup

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"

[Files]
Source: "..\target\engine\release\amvelt-chats.exe"; DestDir: "{app}"; DestName: "Amvelt Chats.exe"; Flags: ignoreversion
Source: "..\assets\amvelt.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Amvelt Chats"; Filename: "{app}\Amvelt Chats.exe"; WorkingDir: "{app}"; IconFilename: "{app}\amvelt.ico"
Name: "{userdesktop}\Amvelt Chats"; Filename: "{app}\Amvelt Chats.exe"; WorkingDir: "{app}"; IconFilename: "{app}\amvelt.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\Amvelt Chats.exe"; Description: "Launch Amvelt Chats"; Flags: nowait postinstall skipifsilent
