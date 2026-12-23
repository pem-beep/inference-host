# Optional toolchain overrides. Copy this file to env.local.ps1 and uncomment
# only the settings you need. The default build uses the tools on PATH.
# $env:CARGO_HOME = Join-Path $HOME '.cargo'
# $env:RUSTUP_HOME = Join-Path $HOME '.rustup'
# $env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot '../src-tauri/target'
# $env:npm_config_cache = Join-Path $env:LOCALAPPDATA 'npm-cache'
# $env:Path = "$env:CARGO_HOME\bin;$env:Path"

# Refresh the checkout's inference-host.exe after build.bat succeeds. Pin it
# once and restart the app to use each new build. The last copy stays in bin/.
# $UpdateLocalApp = $true
