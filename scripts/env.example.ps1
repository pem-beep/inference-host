# Copy to env.local.ps1 (gitignored) and adjust for your machine.
# dev.ps1 / build.ps1 dot-source it when present. Without it, they use
# whatever Rust and npm toolchain is already on PATH.
$env:CARGO_HOME = "C:/path/to/cargo-home"
$env:RUSTUP_HOME = "C:/path/to/rustup-home"
$env:CARGO_TARGET_DIR = "C:/path/to/rust-build-output"
$env:npm_config_cache = "C:/path/to/npm-cache"
$env:Path = "$env:CARGO_HOME\bin;$env:Path"
