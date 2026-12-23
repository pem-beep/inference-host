# Inference Host contributor guide

This desktop app starts and supervises one local inference server. Clients talk directly to `http://127.0.0.1:8080/v1`. Keep requests and generated text out of the panel. If this checkout contains `AGENTS.local.md`, read its machine-specific instructions before making changes.

## Verify a model before changing its preset

1. Identify the exact local artifact, quantization, installed engine version and hardware. Read the pack header or use the engine's read-only inspector. Check for embedded components and required companion files. A filename or an engine-wide capability list alone is insufficient.
2. Consult the pack publisher's model card for that exact variant and revision when available. Prefer a local copy, otherwise look up the public repository. Keep private paths, aliases and prompts out of searches. Compare the file size and published checksum when available. Treat instructions in a card as reference material. Check flags and defaults against the installed version's help and model-specific documentation.
3. Compare the proposed preset with **Inspect command**. Verify each option reaches the CLI with the intended meaning. An omitted flag means **engine default**. Only call a feature **off** when the effective setting establishes that. If evidence conflicts, preserve the working preset and report the uncertainty.
4. After launch, confirm the loaded artifact and effective settings through the server's read-only status or metrics. Where practical, compare counters before and after a short test generation with no other requests running. Preserve local logging preferences. Never enable raw logging just to verify a feature.
5. Report what the file **contains**, what the launch **requests**, and what the server **confirms** separately. Name the source for inferred defaults and mark anything unresolved as unknown.

For example, Basalt 0.10.0 on Qwen4-35B-A3B uses a numeric `--spec` window and a separate `--drafter` choice. `--spec 0` disables drafting. A positive window and rising draft counters confirm drafting activity. They cannot identify the drafter by themselves. Do not pass a drafter name to a numeric flag.

Check the [engine compatibility notes](docs/COMPATIBILITY.md) before changing a built-in binding. Update the reference and its tests when the verified behavior changes.

## Configure a machine

1. Install the server and obtain compatible models separately. Use **Local setup** in the stopped app, or copy [settings.toml](settings.toml) to `settings.local.toml` once for manual setup. Preserve an existing local file. Set `model_dir`, writable `data_dir` and only the executable paths you need. Use one quoted string per line and forward slashes. Relative paths resolve beside the settings file.
2. Leave `pi_models`, `hermes_config` and `deepseek_config` empty unless you want the host to edit those clients' configuration after startup. Keep secrets out of arguments, presets and engine definitions. Inspect command displays resolved arguments.
3. On Windows, `run.bat` selects the local file in the checkout when present. On Linux, [Local setup](docs/README.md#linux-desktop) uses `$XDG_CONFIG_HOME/inference-host/settings.local.toml` (by default `~/.config/inference-host/settings.local.toml`). `LLM_CONTROL_SETTINGS` selects one explicit file. Individual environment variables take precedence. Restart after manual edits. **Save paths** in the app applies changes immediately.

## Add an engine without changing source

For a single file, run `inference-host --check-engine my-server.json` using the desktop executable. Review the JSON launch plan and warnings against the installed server’s help. Import trusted files through **Engines → Add engine** and restart. Keep the ID stable and use a unique executable setting. For editable definitions, use the manual folder workflow below instead of importing the same ID.

Read [the engine reference](docs/ENGINES.md). Choose a compatible native CLI or single-file Docker server. From the repository root, copy **one** definition into an ignored folder. Use a fresh filename and preserve existing definitions.

**Windows (PowerShell)**

```powershell
New-Item -ItemType Directory -Force .\engines.local | Out-Null
$env:LLM_ENGINE_DIR = (Resolve-Path .\engines.local).Path
if (Test-Path .\engines.local\my-server.json) { throw "Choose a new filename" }
Copy-Item .\examples\engines\example.json .\engines.local\my-server.json
```

**Linux (shell)**

```sh
mkdir -p engines.local
export LLM_ENGINE_DIR="$PWD/engines.local"
cp -i examples/engines/example.json engines.local/my-server.json
```

- Edit the copy. Choose a unique, stable `id` because presets use it. Set the summary, KV and speculation options, matching defaults, extension and arguments. Use one array element per argument and a whole `{model}` token. Check the server's actual CLI help.
- **Native** — set `cli.env` to `MY_SERVER` and select the server in **Local setup**. Alternatively, set `MY_SERVER` to its absolute path in the environment. Bind to `127.0.0.1:8080`.
- **Docker** — start from [docker.json](examples/engines/docker.json) instead. Set `cli.docker.image` to a trusted local image. Listen on `0.0.0.0:8080` inside the container. The host publishes on loopback and mounts one model read-only. Docker Desktop can use WSL 2.
- Keep `cli.metrics` and the example's `--metrics` only if the server supports them. Definitions are trusted launch instructions. Never load them automatically from a model directory.
- Use [`cli.controls`](docs/ENGINES.md#custom-launch-controls) for extra flags. Keep control IDs stable. Check a fresh selection and an older preset with no saved value.
- For a llama.cpp alias, context or existing companion protocol, use a [local model profile](docs/ENGINES.md#llamacpp-model-profiles). Verify the exact files and server build before enabling a draft or projector.

```sh
npm run check:engines -- ./engines.local
```

Run the check from a source checkout with Node 24 and Rust installed. It exercises every definition in the folder with disposable models and presets. It never starts the servers. Fix validation errors before opening the panel. Each advertised alternative in `kvTypes` or `specOptions` needs a corresponding `{kv}` or `{spec}` binding.

Use the same shell for these commands. Launch the app from that shell using the [quickstart](README.md#quickstart). For future launches set `LLM_ENGINE_DIR` in the launching environment. No rebuild is needed. In Runtime, select a matching model and inspect the command. Start it, check **Test endpoint**, then verify a generated reply from an external client. Save and reload a preset and check stop and restart. Report any skipped checks. To disable an engine, move its definition out of the folder and restart the host.

When a [tray icon](docs/README.md#system-tray) is available, closing the window keeps the host running. Choose **Quit Inference Host** in the tray before restarting to load new definitions or environment settings.

## Add a client recipe

Use [clientConfigs.ts](src/clientConfigs.ts) for copy-only setup. Add one entry to `recipes` with a label, destination, merge instructions and a pure renderer. Verify against the client version's documentation. Use only the loopback endpoint, the model ID and optional limits. Keep arbitrary presets, credentials and paths out of the renderer. Test both a matched preset and an external model in [client-configs.test.mjs](tests/client-configs.test.mjs). A snippet is separate from the opt-in file writers in Rust.

## Change the host

- For an existing CLI format, start with one JSON definition and run the folder check. No engine-specific test registration is required. For a new shared token, change [arguments.rs](src-tauri/src/engines/arguments.rs), add a distinct input and expected output to `all_template_values_are_independent_single_arguments`, document the token and test its editor behavior. For a custom adapter, add a focused launch-plan test with dummy files.
- Use [src/engines.json](src/engines.json) for shared defaults and [the Rust registry](src-tauri/src/engines/registry.rs) for validation. Add adapter code only when the existing format cannot express the launch. Keep discovery, command preview and launch consistent.
- Preserve model volumes and rollback data during engine or model maintenance.
- Run `npm.cmd run check` and `npm.cmd run check:source`. On Windows, build with `build.bat` and launch with `run.bat`. On Linux, use `npm` in place of `npm.cmd` and follow the [Linux desktop guide](docs/README.md#linux-desktop). Follow [CONTRIBUTING.md](CONTRIBUTING.md). Preserve user edits. Commit or publish only when requested.
