param([string]$Compiler = "ISCC.exe")
$ErrorActionPreference = "Stop"
Push-Location (Join-Path $PSScriptRoot "..")
try {
  cargo +stable-x86_64-pc-windows-gnu build --locked --release --target-dir target/engine
  if ($LASTEXITCODE -ne 0) { throw "Release build failed." }
  $version = (Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
  & $Compiler "/DAppVersion=$version" (Join-Path $PSScriptRoot "AmveltChats.iss")
  if ($LASTEXITCODE -ne 0) { throw "Installer compilation failed." }
} finally {
  Pop-Location
}
