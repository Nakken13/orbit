$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release --bin orbit --bin orbit-hook
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\orbit.exe, target\release\orbit-hook.exe, README.md, LICENSE dist -Force
Get-ChildItem dist | Select-Object Name, Length
