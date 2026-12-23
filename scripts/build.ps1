# Personal toolchain locations are in env.local.ps1 (gitignored).
# Copy env.example.ps1 to env.local.ps1 and adjust. Without it, these
# scripts use whatever Rust and npm toolchain is already on PATH.
$UpdateLocalApp = $false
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
$app = Join-Path $release 'inference-host.exe'
if (!(Test-Path -LiteralPath $app -PathType Leaf)) { throw "Missing build output $app" }

# Keep the developer's local settings in the checkout. Never overwrite settings
# in an existing installation. Release packages use an explicit file list.
$template = Join-Path $release 'settings.toml'
if (!(Test-Path -LiteralPath $template)) {
  Copy-Item -LiteralPath 'settings.toml' -Destination $template
}

# A Windows taskbar pin can point at the checkout beside settings.local.toml.
# Stage on the same volume so a failed copy never leaves a partial executable.
if ($UpdateLocalApp) {
  $localApp = Join-Path (Get-Location).Path 'inference-host.exe'
  $installed = Test-Path -LiteralPath $localApp -PathType Leaf
  if (!$installed -or ![System.Linq.Enumerable]::SequenceEqual(
      [IO.File]::ReadAllBytes($app), [IO.File]::ReadAllBytes($localApp))) {
    $bin = [IO.Directory]::CreateDirectory((Join-Path (Get-Location).Path 'bin')).FullName
    $staged = Join-Path $bin "inference-host-$([guid]::NewGuid()).exe"
    try {
      [IO.File]::Copy($app, $staged)
      if ($installed) {
        [IO.File]::Replace($staged, $localApp, (Join-Path $bin 'inference-host.previous.exe'))
      } else {
        [IO.File]::Move($staged, $localApp)
      }
    } finally {
      [IO.File]::Delete($staged)
    }
  }
  $app = $localApp
}
[IO.File]::WriteAllText((Join-Path (Get-Location).Path '.local-build-path'), $app)
Write-Output "Run with run.bat or open $app"
