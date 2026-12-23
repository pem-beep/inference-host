# Adding an inference engine

For a native server that accepts command-line arguments, start with [example.json](../examples/engines/example.json). One local JSON file supplies the engine entry, model file matching, preset grouping, defaults, supported controls and launch arguments. Restart the desktop app to reread local files. No rebuild is needed for those changes.

See the [compatibility guide](COMPATIBILITY.md) for the evidence behind built-in controls and the checks to run when adding one.

## Try the example

1. Save [example.json](../examples/engines/example.json). Stop the runtime and choose **Engines → Add engine → Choose JSON file**.
2. Review the sample launch, optional arguments and original JSON. A definition can tell a server to open files or listen on the network. Select **Trust and add** only if you trust it.
3. Restart Inference Host. In **Local setup**, select **Example**, choose a compatible `llama-server` executable and save its path. For the [Docker example](../examples/engines/docker.json), supply a trusted local image in the JSON before import.
4. Select a GGUF model. Check **Runtime diagnostics → Inspect command**, start the server, confirm the model ID and request a reply from your client.

**Manage engines** hides engines immediately. To uninstall an import, select its trash icon, confirm **Remove definition** and restart. Your presets, executable paths, models and original JSON stay in place. To replace a definition, remove it, restart, then import the updated file with the same case-sensitive ID.

The app copies imports to `installed-engines.local.json` beside `settings.local.toml`. Editing the original JSON has no effect. Built-ins take precedence, followed by manual definitions and then imports. Use a unique `cli.env` for each executable. Two definitions using the same setting share a path.

## Manual folder setup

Use this method for v0.2.0, for an explicit custom settings filename, or when you want to edit definitions in place. Choose one method per engine. With the [quickstart layout](../README.md#quickstart), close the app and run these commands from the repository root. Adjust the executable location to match your installation.

```powershell
$env:LLM_ENGINE_DIR = (Resolve-Path .\examples\engines).Path
$env:EXAMPLE_SERVER = (Resolve-Path .\bin\llama.cpp\llama-server.exe).Path
npm.cmd run check:engines -- $env:LLM_ENGINE_DIR
.\run.bat
```

For a [Linux desktop build](README.md#linux-desktop), run the equivalent commands in a shell. Adjust the server path for your installation.

```sh
export LLM_ENGINE_DIR="$PWD/examples/engines"
export EXAMPLE_SERVER="$PWD/bin/llama.cpp/llama-server"
npm run check:engines -- "$LLM_ENGINE_DIR"
./src-tauri/target/release/inference-host
```

The environment variables apply to this shell and its children. The validation command checks definitions without starting any server or requiring a GPU or model. A missing executable is reported separately when you select the engine. The browser preview only shows built-ins.

1. For a permanent addition, copy the sample into a dedicated trusted directory, give it a unique filename and set `LLM_ENGINE_DIR` to that directory's absolute path. The panel reads top-level JSON files in filename order. It never searches the model folder for definitions.
2. Edit `id`, `engine.summary`, capabilities, `cli.env`, `cli.extension` and `cli.args`. Set the named environment variable to your server’s full executable path or use its lowercase name in `settings.local.toml` (for example `example_server = "bin/server.exe"`). Relative paths resolve beside the settings file. Environment variables win. Review the arguments as carefully as a launch script. A definition can instruct a process to read or write files or listen on the network.
3. Validate again. Select the engine under Runtime. Check **Engine setup issues** if its entry is missing. Invalid files are skipped individually. IDs are case-insensitively unique and the first definition wins. Built-ins always take precedence.
4. Use a matching model in the configured model folder. Inspect the command, start the server, verify the alias at `GET http://127.0.0.1:8080/v1/models`, and generate a reply from your preferred OpenAI-compatible client. Save a preset, restart and reload it. A successful dry run alone cannot establish model compatibility.
5. To disable a definition, move its JSON file out of the configured directory or unset `LLM_ENGINE_DIR` and restart. Existing presets stay on disk. Keep the same case-sensitive ID when restoring a definition.

## Version 1 reference

For editor suggestions and inline errors, associate your JSON file with the [v1 schema](../schema/engine-v1.schema.json). In a definition under `engines.local/` in this checkout, add `"$schema": "../schema/engine-v1.schema.json"` next to `"version": 1`. The app ignores this editor hint. Omit it when sharing with v0.2.0 or earlier. The host also checks relationships such as whether a default belongs to its list of choices.

The outer object contains `version` (1), `id` and `engine`. Start IDs with an ASCII letter and use letters, digits, dots, hyphens or underscores. The inner object has the same shape as one entry in [the built-in registry](../src/engines.json).

| Field | Meaning |
| --- | --- |
| `summary` | Short description for the engine card |
| `kvTypes`, `defaultKvType` | Nonempty list of unique KV types and one default from that list |
| `specOptions`, `defaultSpec` | Speculation choices and default. Use `["none"]` and `"none"` for a server without speculation |
| `defaultContext`, `defaultConcurrency` | Optional positive values. Defaults are 65536 tokens per slot and one slot |
| `generationEfforts` | Reasoning choices for the editor. Defaults to `low`, `medium`, `high`, `xhigh`. Bind `{reasoningEffort}` to pass a choice to the server. Include `none` only when the server accepts it as a literal value. |
| `cli.extension` | One lowercase file extension without a dot. File matching ignores case |
| `cli.env` | Uppercase executable environment variable ending in `_SERVER` |
| `cli.workingDir` | Optional `bin` for the executable directory or `parent` for its parent. Otherwise inherit the panel's working directory |
| `cli.metrics` | Optional numeric metrics format, `llama.cpp` or `basalt`. Omit for engines without a compatible endpoint. |
| `cli.args` | An array of individual arguments. Include `{model}` and use a separate string for each flag and value |
| `cli.optionalArgs` | Optional list of flag and generation token pairs. The host omits each pair until the user sets a value in **Generation defaults**. |
| `cli.kvPoolFlag` | Optional flag for a shared KV reservation, such as Basalt’s `--kv-pool`. Use only for servers that accept a positive token count or `full` and allocate dynamically when omitted. |

The metrics format selects a built-in parser and a fixed endpoint on the managed loopback server. It accepts no custom URLs. For llama-server use `"metrics": "llama.cpp"` and include `"--metrics"` in the argument list, as in both examples. Remove both for servers without that option. Basalt uses `/metrics?format=prometheus`. Check Monitor during a request to confirm token speed. The engine ID has no effect on metrics selection.

Each string is one argument. Use a whole token for each substitution. Rust supplies the path, so leave off any shell quotes. The alias defaults to the file stem.

- Runtime tokens are `{model}`, `{alias}`, `{context}` (per slot), `{totalContext}` (all slots), `{concurrency}`, `{kv}` and `{spec}`.
- Generation tokens are `{maxTokens}`, `{temperature}`, `{topK}`, `{topP}`, `{minP}`, `{presencePenalty}`, `{frequencyPenalty}`, `{repeatPenalty}` and `{reasoningEffort}`.

For example, a server that accepts temperature and reasoning defaults can use this fragment inside `cli`.

```json
"optionalArgs": [
  ["--temperature", "{temperature}"],
  ["--reasoning-effort", "{reasoningEffort}"]
]
```

Choose `args` for values that must always be sent. Use `optionalArgs` to preserve a server default until a user selects an override. Each enabled pair adds two arguments after `args`, in definition order. Use each optional token and flag once, and keep it out of `args`. Existing presets select no overrides. Check **Inspect command** for both states.

## Test a definition without a server

Use the desktop executable to check a single UTF-8 definition up to 256 KiB. This works offline without a source checkout, Node.js, Rust, a GPU or any installed engine.

**Windows · PowerShell**

```powershell
.\inference-host.exe --check-engine .\llama-alt.json | Out-Host
```

**Linux**

```sh
./inference-host --check-engine ./llama-alt.json
```

Success prints JSON with the engine ID, capabilities, sample launch plan and warnings. The exit code is 0 on success, 1 for a file or validation error and 2 for incorrect usage. The sample uses example paths and the editor defaults. Optional flags stay out of the command until you enable their settings. The check compares IDs with built-ins only. Import also checks your local definitions. Neither operation runs the server or verifies its flags.

### Check a whole folder from source

From the source checkout with Node 24, Rust and the platform build tools installed, run the first command for the bundled examples or the second for your own folder.

```sh
npm run check:engines
npm run check:engines -- ./engines.local
```

The check reads every top-level JSON definition, builds a preset with the editor defaults and loads it through the Rust preset store. It discovers an empty model with an uppercase extension and spaces in its path. It prepares launch plans with and without output capture using a placeholder executable or a Docker command. It also checks that each optional flag can be added independently. It never starts either process. Temporary files are removed after the check.

- If a diagnostic mentions `cli.args[3]`, inspect the fourth element. Each placeholder occupies an entire argument.
- If you declare multiple KV or speculation choices, include `{kv}` or `{spec}` in the corresponding argument position. For a fixed setting, declare one choice.
- Passing confirms the host can prepare the definition. Verify the actual flags, model support, server readiness and generated output separately.

## Contributor checks

```sh
npm run check
npm run check:source
```

The Rust round-trip test loads the example in an isolated child, discovers a dummy model, saves and restores a preset, and checks the argument vector without running the executable. The UI tests reuse that same file. Keep it working when changing the format. Build desktop changes with `build.bat` on Windows or `npm run tauri build -- --no-bundle` on Linux.

## Scope

Version 1 targets a single server serving an OpenAI-compatible API on loopback port 8080. Multiple engines can match the same extension. The panel cannot tell whether every file with that extension will load. Check the engine's logging behavior independently.

Basalt uses the generic launcher. llama.cpp uses registry arguments plus its existing executable settings, FastMTP and Glimmer handling. NInfer, Infernix and Strata retain custom launch and discovery code. New protocols, custom preparation, arbitrary new controls and engine-specific log parsing still require code.

## Docker servers

[The Docker example](../examples/engines/docker.json) uses the same template fields. Replace `cli.env` with `cli.docker`, set `image` to a trusted locally installed image and optionally set `gpu` to true for `--gpus all`. Supply the container command in `args` if the image has no server entrypoint. Inside the container, listen on `0.0.0.0:8080`. The host publishes the port only on `127.0.0.1`.

The adapter uses `--pull=never`, mounts the selected file read-only under `/models` and resolves `{model}` to that Linux path. Multi-file bundles need a dedicated adapter. Docker owns the ephemeral container and the supervisor tracks its full ID for logs, reconnection and stop. NInfer uses a [configured named volume](README.md#docker-and-strata) and a separate local Python helper for storage operations.

## Native servers, Docker and WSL 2

Use `cli.env` for a native executable on the same operating system as the host. Point it to a Windows `.exe` or a Linux binary with execute permission. If an engine supports both platforms with the same arguments, share the JSON definition and configure the path on each machine.

Use `cli.docker` for a container. On Windows, Docker Desktop can use WSL 2 without a separate Ubuntu installation. The Windows app cannot launch a native Linux binary through `wsl.exe`. See [execution environments](ARCHITECTURE.md#native-processes-docker-and-wsl-2).
