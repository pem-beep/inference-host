# Adding an inference engine

For a native server that accepts command-line arguments, start with [example.json](../examples/engines/example.json). One local JSON file supplies the engine entry, model file matching, preset grouping, defaults, supported controls and launch arguments. No rebuild is needed for those changes.

Restart the host to reread local files. Close the window with **X** or choose **Quit Inference Host** in the [tray](README.md#system-tray), then launch the app again. Minimizing keeps the current definitions loaded.

See the [compatibility guide](COMPATIBILITY.md) for the evidence behind built-in controls and the checks to run when adding one.

## Update a bundled definition

The desktop app reads five [bundled definitions](../engines) from `engines/` beside the running executable. It looks for `basalt.json`, `infernix.json`, `llama.cpp.json`, `ninfer.json` and `strata.json`. Other filenames are ignored. To add a new ID, use [Add engine](#try-the-example) or a [separate trusted folder](#manual-folder-setup).

For a source build, copy `engines/` beside the binary you launch if you want to edit definitions in place. The v0.4.0 release still uses embedded definitions only for these five IDs.

1. Quit Inference Host and back up the file you plan to replace. Trust a definition as you would an executable. Review its arguments against your server's help.
2. Replace just that file, keeping its exact filename, case-sensitive ID and `version: 1`. For example, edit [`engines/basalt.json`](../engines/basalt.json) to add a [launch control](#custom-launch-controls). No rebuild or preset migration is required.
3. Relaunch and check **Engines** for the active definition. A missing file uses the copy embedded in the app. If the host rejects a file, it falls back for that engine and reports the issue under **Engine setup issues**.
4. Check **Runtime diagnostics → Inspect command** for a fresh selection and an existing preset. Start the model and test a request. To roll back, quit, restore the backup and relaunch.

You can rename server flags, add supported KV formats and add optional controls to CLI definitions. Keep the executable key, model extension, loopback endpoint, metrics adapter, generation bindings, reasoning levels and speculation modes. Preserve existing control IDs, types, conditions and choices. Numeric ranges can widen. The host checks compatibility against its embedded copy. Review any settings added by a previous local edit separately.

[Specialized adapters](#scope) still require code for engine-specific behavior. The `--check-engine` command checks new IDs and rejects bundled IDs.

## Set up with an agent

Give your coding agent the bundled [Inference Host skill](../skills/inference-host/SKILL.md) or copy the `skills/inference-host` folder into its skills directory. The agent needs access to the installed app and your server. For example, ask it to “Add my second llama-server build as Nova and create a preset for my GGUF with 8192 context and one slot. Leave the server stopped.”

The desktop executable supports four one-shot commands. Use `inference-host.exe` on Windows or `./inference-host` on Linux.

| Command | Effect |
| --- | --- |
| `--engine-template Nova` | Print editable JSON for a native server. Append `--docker` for a container. Both start with llama-server flags. |
| `--check-engine Nova.json` | Preview the command and get a starter `preset` object. |
| `--add-engine Nova.json` | Install the reviewed definition locally. Use **Local setup** for the executable path. |
| `--add-preset Nova-preset.json` | Check the selected file and local launch plan, then save a new preset. An existing name for that engine is preserved. |

Quit the desktop before either import. Each write is independent. Set the executable path and model folder before adding the preset. Reopen the app to see the new engine, its controls and presets. These commands never start an inference server.

For split GGUF models, select the first shard and keep every part in the same folder. The single-file Docker adapter cannot mount a split model. In a new preset, use `generationOverrides` only for tokens in `cli.optionalArgs`. If the server takes a reasoning effort, choose a supported level.

**Linux example** · From the extracted Linux folder, run each step separately. Use fresh filenames.

```sh
./inference-host --engine-template Nova > Nova.json
# Adapt the flags to your server and review the definition.
./inference-host --check-engine Nova.json > Nova-preview.json
cat Nova-preview.json
# Once reviewed, import the engine.
./inference-host --add-engine Nova.json
# Configure the native executable and model folder. Quit the app again.
# Save only the preview's preset object as Nova-preset.json and edit its
# name, runtime.model (filename) and runtime.modelId (filename without extension).
./inference-host --add-preset Nova-preset.json
```

The `./` prefix runs the binary in the current folder. Use a Linux server binary with execute permission. By default, settings live in `~/.config/inference-host/settings.local.toml` under the user's XDG configuration directory.

## Try the example

1. Save [example.json](../examples/engines/example.json). Stop the runtime and choose **Engines → Add engine → Choose JSON file**.
2. Review the sample launch, optional arguments and original JSON. A definition can tell a server to open files or listen on the network. Select **Trust and add** only if you trust it.
3. Restart Inference Host. In **Local setup**, select **Example**, choose a compatible `llama-server` executable and save its path. For the [Docker example](../examples/engines/docker.json), supply a trusted local image in the JSON before import.
4. Select the main GGUF weights. Draft models and vision projectors can share the same extension and appear in the list. Check **Runtime diagnostics → Inspect command**, start the server, confirm the model ID and request a reply from your client.

**Manage engines** hides engines immediately. To uninstall an import, select its trash icon, confirm **Remove definition** and restart. Your presets, executable paths, models and original JSON stay in place. To replace a definition, remove it, restart, then import the updated file with the same case-sensitive ID.

The app copies imports to `installed-engines.local.json` beside `settings.local.toml`. Editing the original JSON has no effect. Built-ins take precedence, followed by manual definitions and then imports. Use a unique `cli.env` for each executable. Two definitions using the same setting share a path.

## Manual folder setup

**For v0.2.0 and v0.3.0** replace `INFERENCE_HOST_ENGINE_DIR` with `LLM_ENGINE_DIR` in the commands below. Newer builds accept either name.

Use this method for v0.2.0, for an explicit custom settings filename, or when you want to edit definitions in place. For v0.2.0, use [that release’s example](https://github.com/pem-beep/inference-host/blob/v0.2.0/examples/engines/example.json) or remove `cli.controls` from the current example. Choose one method per engine. With the [quickstart layout](../README.md#quickstart), quit the host and run these commands from the repository root. Adjust the executable location to match your installation.

```powershell
$env:INFERENCE_HOST_ENGINE_DIR = (Resolve-Path .\examples\engines).Path
$env:EXAMPLE_SERVER = (Resolve-Path .\bin\llama.cpp\llama-server.exe).Path
npm.cmd run check:engines -- $env:INFERENCE_HOST_ENGINE_DIR
.\run.bat
```

For a [Linux desktop build](README.md#linux-desktop), run the equivalent commands in a shell. Adjust the server path for your installation.

```sh
export INFERENCE_HOST_ENGINE_DIR="$PWD/examples/engines"
export EXAMPLE_SERVER="$PWD/bin/llama.cpp/llama-server"
npm run check:engines -- "$INFERENCE_HOST_ENGINE_DIR"
./src-tauri/target/release/inference-host
```

The environment variables apply to this shell and its children. The validation command checks definitions without starting any server or requiring a GPU or model. A missing executable is reported separately when you select the engine. The browser preview only shows built-ins.

1. For a permanent addition, copy the sample into a dedicated trusted directory, give it a unique filename and set `INFERENCE_HOST_ENGINE_DIR` to that directory's absolute path. Inference Host reads top-level JSON files in filename order. It never searches the model folder for definitions.
2. Edit `id`, `engine.summary`, capabilities, `cli.env`, `cli.extension` and `cli.args`. Set the named environment variable to your server’s full executable path or use its lowercase name in `settings.local.toml` (for example `example_server = "bin/server.exe"`). Relative paths resolve beside the settings file. Environment variables win. Review the arguments as carefully as a launch script. A definition can instruct a process to read or write files or listen on the network.
3. Validate again. Select the engine under Runtime. Check **Engine setup issues** if its entry is missing. Invalid files are skipped individually. IDs are case-insensitively unique and the first definition wins. Built-ins always take precedence.
4. Use a matching model in the configured model folder. Inspect the command, start the server, verify the alias at `GET http://127.0.0.1:8080/v1/models`, and generate a reply from your preferred OpenAI-compatible client. Save a preset, restart and reload it. A successful dry run alone cannot establish model compatibility.
5. To disable a definition, move its JSON file out of the configured directory or unset `INFERENCE_HOST_ENGINE_DIR` and restart. Existing presets stay on disk. Keep the same case-sensitive ID when restoring a definition.

## Version 1 reference

For editor suggestions and inline errors, associate your JSON file with the [v1 schema](../schema/engine-v1.schema.json). In a definition under `engines.local/` in this checkout, add `"$schema": "../schema/engine-v1.schema.json"` next to `"version": 1`. The app ignores this editor hint. Omit it when sharing with v0.2.0 or earlier. The host also checks relationships such as whether a default belongs to its list of choices.

The outer object contains `version` (1), `id` and `engine`. Start IDs with an ASCII letter and use letters, digits, dots, hyphens or underscores. See the [native CLI example](../examples/engines/example.json) for the full structure.

| Field | Meaning |
| --- | --- |
| `summary` | Short description for the engine card |
| `kvTypes`, `defaultKvType` | Nonempty list of unique KV types and one default from that list |
| `specOptions`, `defaultSpec` | Speculation choices and default. Use `["none"]` and `"none"` for a server without speculation |
| `defaultContext`, `defaultConcurrency` | Optional positive values. Defaults are 65536 tokens per slot and one slot |
| `generationEfforts` | Reasoning choices for the editor. Defaults to `low`, `medium`, `high`, `xhigh`. Bind `{reasoningEffort}` to pass a choice to the server. Include `none` only when the server accepts it as a literal value. |
| `cli.extension` | One lowercase file extension without a dot. File matching ignores case |
| `cli.env` | Uppercase executable environment variable ending in `_SERVER` |
| `cli.workingDir` | Optional `bin` for the executable directory or `parent` for its parent. Otherwise inherit the host's working directory |
| `cli.metrics` | Optional numeric metrics format, `llama.cpp` or `basalt`. Omit for engines without a compatible endpoint. |
| `cli.args` | An array of individual arguments. Include `{model}` and use a separate string for each flag and value |
| `cli.optionalArgs` | Optional list of flag and generation token pairs. The host omits each pair until the user sets a value in **Generation defaults**. |
| `cli.controls` | Extra [launch controls](#custom-launch-controls) shown under **Engine settings**. Each uses a unique ID and flag. |
| `cli.kvPoolFlag` | Optional flag for a shared KV reservation, such as Basalt’s `--kv-pool`. Use only for servers that accept a positive token count or `full` and allocate dynamically when omitted. |

The metrics format selects a built-in parser and a fixed endpoint on the managed loopback server. It accepts no custom URLs. For llama-server use `"metrics": "llama.cpp"` and include `"--metrics"` in the argument list, as in both examples. Remove both for servers without that option. Basalt uses `/metrics?format=prometheus`. Check Monitor during a request to confirm token speed. The engine ID has no effect on metrics selection.

Each string is one argument. Use a whole token for each substitution. Rust supplies the path, so leave off any shell quotes. The alias defaults to the file stem.

- Runtime tokens are `{model}`, `{alias}`, `{context}` (per slot), `{totalContext}` (all slots), `{concurrency}`, `{kv}` and `{spec}`.
- Generation tokens are `{maxTokens}`, `{temperature}`, `{topK}`, `{topP}`, `{minP}`, `{presencePenalty}`, `{frequencyPenalty}`, `{repeatPenalty}` and `{reasoningEffort}`.

Use `{context}` for an engine that accepts a per-session size. If the server divides a shared context across slots, pass both `{totalContext}` and `{concurrency}`. A fixed number in the template or a total without a slot count leaves the per-session limit unknown to the host. In that case client snippets omit the limits. Saved values remain available if you add bindings later.

For example, a server that accepts temperature and reasoning defaults can use this fragment inside `cli`.

```json
"optionalArgs": [
  ["--temperature", "{temperature}"],
  ["--reasoning-effort", "{reasoningEffort}"]
]
```

Choose `args` for values that must always be sent. Use `optionalArgs` to preserve a server default until a user selects an override. Each enabled pair adds two arguments after `args`, in definition order. Use each optional token and flag once, and keep it out of `args`. Existing presets select no overrides. Check **Inspect command** for both states.

## Custom launch controls

To make a server flag editable, add a control inside `engine.cli`. The [native example](../examples/engines/example.json) includes this field.

```json
"controls": [
  { "id": "threads", "label": "CPU threads", "type": "integer", "min": 1, "flag": "--threads" }
]
```

Enter **8** and check **Inspect command** for `--threads 8`. Clear the field to omit both arguments. Changes take effect at the next start.

| Type | Behavior |
| --- | --- |
| `integer` or `number` | Sends the flag and a number. Optional `min` and `max` are inclusive. |
| `choice` | Sends the flag and one string from `options`, for example `["auto", "on", "off"]`. |
| `boolean` | Sends the flag alone when true. False omits it, so the server decides what happens. |

The optional `default` seeds a fresh selection and the import preview. Loading a preset uses only the values it saved. Keep each ID stable and reserve its flag for one control. If a definition changes, reset or remove any unsupported values before starting. Saving the updated preset is a separate action.

### Conditional controls

Use `when` to activate a control based on an earlier, unconditional `choice` or `boolean`. Give its ID in `control` and use exactly one comparison, either `equals` or `notEquals`. Compare a choice with one of its listed strings and a boolean with `true` or `false`. For example, `"when": { "control": "enabled", "equals": true }` requires an explicit true value. An unset control matches no value, so `notEquals` passes even when the preset has no entry for it.

For a server that disables drafting with `--spec 0`, put this fragment in `cli`.

```json
"controls": [
  {
    "id": "drafter", "label": "Drafter", "type": "choice", "flag": "--drafter",
    "options": ["off", "dflash2", "mtp"], "omit": "off"
  },
  {
    "id": "draftWindow", "label": "Draft window", "type": "integer", "flag": "--spec",
    "min": 2, "when": { "control": "drafter", "notEquals": "off" }, "inactiveValue": 0
  }
]
```

Select `mtp`, enter a window of `4` and check **Inspect command** for `--drafter mtp --spec 4`. Select `off` and only `--spec 0` remains. Switch back to `mtp` to reuse the saved window. An older preset with neither value sends neither flag. With just a window of `4`, it sends `--spec 4` and leaves the drafter choice to the server.

- `omit` names one listed choice that suppresses its own flag and value. Other controls can still compare against that choice.
- An inactive control keeps its saved value and omits its arguments by default. Only an `integer` or `number` with `notEquals` can supply an `inactiveValue`. When the comparison fails, the host sends the flag with that literal even if the field is empty. The literal must be a safe integer or finite number of the declared type and can fall outside the active `min` and `max`.

## llama.cpp model profiles

Use a profile to give a GGUF file an alias, context size or companion files. Profiles apply to the built-in **llama.cpp** engine. They cannot add flags or choose arbitrary executables.

1. Save a file such as `model-profiles.local.json` beside `settings.local.toml`. Start with the example below and replace the filenames. Only `file` is required for each model.
2. Set `model_profiles = "model-profiles.local.json"` in `settings.local.toml`. Alternatively, set `INFERENCE_HOST_MODEL_PROFILES` to the absolute path of the JSON file.
3. Restart Inference Host. Select the model in **Runtime**, check the draft and projector status in **Engines**, then verify the launch in **Inspect command**.

```json
{
  "version": 1,
  "models": [
    {
      "file": "bundle/model.gguf",
      "alias": "local-vision",
      "label": "Vision model",
      "context": 8192,
      "draft": { "kind": "dflash2", "file": "bundle/draft.gguf" },
      "projector": "bundle/mmproj.gguf"
    }
  ]
}
```

All paths start at the shared model folder. Use forward slashes, even on Windows. The host checks only the named files below the top level and hides declared companions from the picker. A conflicting or invalid document produces a setup warning and leaves the [built-in profiles](../src/modelProfiles.json) intact.

Use `dflash2` with a compatible standard server or `fastMtp` with the separate FastMTP executable. A new selection enables DFlash2 and vision only when their respective files are present. FastMTP requires its draft. A saved request for a missing companion blocks launch. Changing profiles preserves saved aliases and prompts you to review a changed FastMTP server choice.

[Profile schema](../schema/model-profiles-v1.schema.json) · [Verified server flags](COMPATIBILITY.md#kv-cache-and-drafting)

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

Version 1 targets a single server serving an OpenAI-compatible API on loopback port 8080. Multiple engines can match the same extension. Inference Host cannot tell whether every file with that extension will load. Check the engine's logging behavior independently.

Basalt uses the generic launcher. llama.cpp adds the companion protocols above. NInfer, Infernix and Strata retain custom launch and discovery code. New protocols, custom preparation, other control types and engine-specific log parsing still require code.

## Docker servers

[The Docker example](../examples/engines/docker.json) uses the same template fields. Replace `cli.env` with `cli.docker`, set `image` to a trusted locally installed image and optionally set `gpu` to true for `--gpus all`. Supply the container command in `args` if the image has no server entrypoint. Inside the container, listen on `0.0.0.0:8080`. The host publishes the port only on `127.0.0.1`.

The adapter uses `--pull=never`, mounts the selected file read-only under `/models` and resolves `{model}` to that Linux path. Multi-file bundles need a dedicated adapter. Docker owns the ephemeral container and the supervisor tracks its full ID for logs, reconnection and stop. NInfer uses a [configured named volume](README.md#docker-and-strata) and a separate local Python helper for storage operations.

## Native servers, Docker and WSL 2

Use `cli.env` for a native executable on the same operating system as the host. Point it to a Windows `.exe` or a Linux binary with execute permission. If an engine supports both platforms with the same arguments, share the JSON definition and configure the path on each machine.

Use `cli.docker` for a container. On Windows, Docker Desktop can use WSL 2 without a separate Ubuntu installation. The Windows app cannot launch a native Linux binary through `wsl.exe`. See [execution environments](ARCHITECTURE.md#native-processes-docker-and-wsl-2).
