# Inference Host

A Windows desktop host for local inference. Select a model and a compatible engine, inspect the command, start a server and monitor it from one place. Connect your preferred client to `http://127.0.0.1:8080/v1`. One server owns the endpoint at a time.

## First run

1. Install a compatible engine and obtain its model files separately. For example, use llama-server with a GGUF file.
2. Copy [settings.toml](settings.toml) to `settings.local.toml`. Set `model_dir` and the relevant executable path. Forward slashes work in Windows paths. Relative paths resolve beside the settings file. Keep the data folder writable.
3. Launch the desktop app. In **Models**, choose the engine next to your file. In **Runtime**, review the context and cache settings, inspect the command under diagnostics and start the server.
4. **Test endpoint** requests the model list. Send a generation request from your client to verify inference. **Monitor** shows GPU telemetry. With **No logs** enabled, managed engines with a configured metrics endpoint can still report token speed without sending log text to the dashboard.

```toml
model_dir = "models"
data_dir = "data"
llama_server = "bin/llama-server.exe"
```

## Connect a coding client

With a server ready, open **Runtime → Connect client**. Pick **Any agent** to copy a JSON summary for a coding assistant. For a specific client, choose Pi, Hermes, OpenCode v1 or v2, Codex CLI, Continue or DeepSeek Harness. The dialog reads the model list on demand. Context and output limits come from the running preset when its alias matches. Select the right ID if the server lists multiple models.

Review the snippet and merge only the indicated section. Keep unrelated providers and credentials. The value `local` is a placeholder for a keyless local endpoint. The dialog never writes a file. Existing opt-in updates for Pi, Hermes and DeepSeek operate separately. Verify the client with a short response and a tool call. Model discovery alone cannot establish protocol support.

## Engine support

| Runtime | Model source |
| --- | --- |
| Native llama.cpp, Infernix and Basalt | Top-level files in the configured folder |
| Strata | Prepared configurations in `strata_dir` |
| NInfer | Existing `ninfer:local` Docker image and `ninfer-models` volume with matching Windows filenames |
| Additional native servers | A trusted local executable and a [JSON definition](examples/engines/example.json) |
| Additional Docker servers | A trusted local image and a [JSON definition](examples/engines/docker.json) mounting one model file read-only |

To test an engine definition, run `npm.cmd run check:engines -- .\engines.local` from a development checkout. Omit the folder to exercise the shipped examples. The check needs no GPU, Docker daemon, server executable or downloaded model.

The desktop host reads reviewed JSON files from the absolute directory named by `LLM_ENGINE_DIR` at startup. Docker Desktop with WSL 2 is one way to run Linux containers. Direct WSL process supervision is outside this version. See [engine setup](docs/ENGINES.md) and [architecture](docs/ARCHITECTURE.md).

## Development on Windows

Use Node.js 24 with npm, Rust with the MSVC toolchain, Visual Studio C++ build tools and WebView2. Docker is optional for native hosting.

```powershell
npm.cmd ci
npm.cmd run check
.\build.bat
.\run.bat
```

Use `dev.bat` for Tauri development. The Vite browser preview uses sample data. The build helper discovers Cargo's release directory. Optional toolchain overrides belong in `scripts/env.local.ps1`. The launcher accepts an explicit executable path.

The bundled fonts include [license notices](src/fonts/NOTICES.txt).

## Local data and integrations

Presets, logging preferences and process ownership live under `data_dir`. Environment variables take precedence over settings. The panel only updates Pi, Hermes or DeepSeek configuration when you supply a corresponding path. Leave those keys empty to disable the integrations. No logs controls panel logging and supported launch options. Check external clients and server-side logs separately.

See [AGENTS.md](AGENTS.md) for a step-by-step engine setup. Read [CONTRIBUTING.md](CONTRIBUTING.md) before changing the host. Keep local settings, models, credentials, personal logs and build output out of commits.

## Strata

Set `strata_dir` in `settings.local.toml` to a prepared Strata repository, or use
the `STRATA_DIR` environment variable. The panel discovers its `strata-*.json`
engine configurations. Select **Strata** and the prepared model / memory mode,
then use **Start** and **Stop**. A full-RAM configuration keeps the whole expert
arena in system RAM; a low-RAM configuration keeps the configured fallback.

Strata serves one text request at a time on localhost port 8080. Context and KV
precision are applied to a generated configuration under the panel's data
directory; the original Strata configuration and model packs remain reusable.
The native supervisor stops the server and its engine process together, and can
reconnect after the panel is reopened. External clients use the same local API.
Download and pack another quantization with Strata's compatibility instructions
before adding its configuration; a GGUF download alone is not a prepared model.
