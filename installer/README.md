# Windows installer

The per-user installer puts Amvelt Chats under `%LOCALAPPDATA%\Programs\Amvelt Chats`, adds a Start menu shortcut, and selects the desktop shortcut by default. Both use the branded ICO. Windows Installed Apps can uninstall it. Uninstall leaves chats and settings in the user profile.

Amvelt Chats uses a separately installed Ollama runtime and your existing models. Setup does not download Ollama or a model.

Build with Inno Setup 7 and the Rust Windows GNU toolchain:

```powershell
.\installer\build.ps1 -Compiler 'C:\Program Files\Inno Setup 7\ISCC.exe'
```

The result is `dist\Amvelt-Chats-Setup.exe`. The project does not currently sign its binaries.
