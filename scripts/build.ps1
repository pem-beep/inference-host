# Personal toolchain locations are in env.local.ps1 (gitignored).
# Copy env.example.ps1 to env.local.ps1 and adjust. Without it, these
# scripts use whatever Rust and npm toolchain is already on PATH.
$envFile = Join-Path $PSScriptRoot "env.local.ps1"
if (Test-Path $envFile) {
  . $envFile
}

Set-Location (Split-Path -Parent $PSScriptRoot)

$ErrorActionPreference = 'Stop'
$metadata = cargo metadata --format-version 1 --no-deps --manifest-path src-tauri/Cargo.toml | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
npm.cmd run tauri build
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$release = Join-Path $metadata.target_directory 'release'
$app = Join-Path $release 'llm-control-panel.exe'
if (!(Test-Path -LiteralPath $app -PathType Leaf)) { throw "Missing build output $app" }

# Keep the developer's local settings in the checkout. Never overwrite settings
# in an existing installation. Distribute only the executable and neutral template.
$template = Join-Path $release 'settings.toml'
if (!(Test-Path -LiteralPath $template)) {
  Copy-Item -LiteralPath 'settings.toml' -Destination $template
}
[IO.File]::WriteAllText((Join-Path (Get-Location).Path '.local-build-path'), $app)
Write-Output "Run with run.bat or open $app"
