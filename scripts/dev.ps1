# Personal toolchain locations are in env.local.ps1 (gitignored).
# Copy env.example.ps1 to env.local.ps1 and adjust. Without it, these
# scripts use whatever Rust and npm toolchain is already on PATH.
$envFile = Join-Path $PSScriptRoot "env.local.ps1"
if (Test-Path $envFile) {
  . $envFile
}

Set-Location (Split-Path -Parent $PSScriptRoot)

if (!$env:INFERENCE_HOST_SETTINGS -and !$env:LLM_CONTROL_SETTINGS) {
  $env:INFERENCE_HOST_SETTINGS = Join-Path (Get-Location).Path 'settings.local.toml'
}
npm.cmd run tauri dev
