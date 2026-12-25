# Architecture

## Application boundaries

```text
Runtime -> typed Tauri commands -> model catalog, presets, launch plans
                                -> runtime supervisor -> local engine
                                -> model target configuration
External clients -> active engine at 127.0.0.1:8080/v1
```

React owns the editor and tool screens. Rust discovers models, validates launch plans, manages processes, and updates configured client files when a runtime is ready. See `src-tauri/src/lib.rs` for the command entry points and `src-tauri/src/command_builder.rs` for engine-specific flags.

## Native processes, Docker and WSL 2

[platform.rs](../src-tauri/src/platform.rs) handles executable validation and native process ownership. Windows uses executable paths and process-tree shutdown. Linux checks execute permission and starts each native server in its own process group. Before reconnecting or stopping, it checks the group leader, boot ID and process start time. Native servers should stay in the foreground.

NInfer runs in a Linux container through the Docker CLI. On Windows, Docker Desktop can use its WSL 2 backend. Additional JSON definitions can also run local Docker images with a read-only single-file bind mount. Inference Host manages the container through Docker and reaches it through the published loopback port. Windows users can run Docker engines without installing a separate Ubuntu distribution.

An independently started server in WSL can be used as an external server if its OpenAI-compatible endpoint is reachable from Windows at `127.0.0.1:8080`. Inference Host does not currently start or supervise Linux processes directly through `wsl.exe`.

## Engine extensions

The [registry](../src-tauri/src/engines/registry.rs) loads one immutable snapshot at startup. Each [bundled definition](../engines) supplies an embedded fallback and a separately replaceable file beside the executable. The host resolves those five IDs first, then adds manual definitions and imports. The catalog, preset migration and command builder read the same snapshot that bootstrap sends to React. The browser preview uses only the JSON in the source tree.

The engine modules have distinct responsibilities.

| Change | Start here |
| --- | --- |
| Add a compatible server | One local JSON file based on [the examples](../examples/engines) |
| Update a bundled definition | [Replace one file](ENGINES.md#update-a-bundled-definition) and restart |
| Validate capabilities and resolve an executable | [engines.rs](../src-tauri/src/engines.rs) |
| Add a shared argument token | [arguments.rs](../src-tauri/src/engines/arguments.rs) |
| Expose a single launch flag | [`cli.controls`](ENGINES.md#custom-launch-controls), validated in [controls.rs](../src-tauri/src/engines/controls.rs) |
| Declare a GGUF model and companions | [Model profiles](ENGINES.md#llamacpp-model-profiles), resolved in [profiles.rs](../src-tauri/src/model_catalog/profiles.rs) |
| Change container mounts or flags | [docker.rs](../src-tauri/src/engines/docker.rs) |
| Check how the editor and Rust agree | [check-engines.mjs](../scripts/check-engines.mjs) and [contract.rs](../src-tauri/src/engines/contract.rs) |

Keep companion filenames in profiles and protocol-specific arguments in Rust adapters. Pass each argument directly to the process. Preview and Start must use the same launch planner.

## Configuration domains

Runtime settings select the backend, model, context, concurrency, KV cache, and speculative decoding. Start uses the current editor settings. Inspect validates the same settings and displays the resulting launch command.

Generation settings such as temperature, response length, and reasoning effort apply to compatible server launches or explicitly configured client integrations. A saved preset contains both sets of settings and is identified by its backend and name. Loading a preset populates the editor for subsequent commands and requests.

## Runtime state machine

[RuntimeSupervisor](../src-tauri/src/runtime.rs) owns the server lifecycle. Native launches, container launches and reconnected servers share the same state. Background tasks carry a generation number so a late exit from an earlier process cannot clear the current owner. [useRuntime](../src/useRuntime.ts) connects the UI actions to this supervisor.

| Change | Start here |
| --- | --- |
| Spawn a process or container | [process.rs](../src-tauri/src/runtime/process.rs) |
| Verify ownership, stop a server or change the saved record | [ownership.rs](../src-tauri/src/runtime/ownership.rs) |
| Reconnect after a restart or detect an external server | [reconnect.rs](../src-tauri/src/runtime/reconnect.rs) |
| Capture or suppress server output | [logs.rs](../src-tauri/src/runtime/logs.rs) |
| Subscribe to status and log events during startup | [useRuntimeEvents.ts](../src/useRuntimeEvents.ts) |
| Edit a preset or restore a draft | [usePresetEditor.ts](../src/usePresetEditor.ts) |
| Check launch settings as the user edits | [useLaunchCheck.ts](../src/useLaunchCheck.ts) |

```text
owned runtime:   stopped -> starting -> ready -> stopping -> stopped
failure states:  starting, ready, or stopping -> failed
external server: detected -> connected
```

The supervisor saves the native process identity or Docker container ID locally. Windows verifies creation time and image path before reconnecting or stopping. Linux checks the process group, boot ID and start time. Older Windows records without this identity cannot authorize a stop. A server discovered on port 8080 without a matching ownership record is shown as connected, with read-only runtime controls.

The [readiness probe](../src-tauri/src/runtime/endpoint.rs) checks the model list before marking a launch ready. Native children report exits directly. Docker containers and restored processes share a watcher that runs independently of log capture. A temporary Docker inspection failure leaves ownership intact.

The editor associates its in-memory draft with the supervisor’s launch generation. The draft can refer to a different model from the active one. Reopening the window during the same launch restores those edits without changing the active server or the saved preset.

On Windows, [the desktop layer](../src-tauri/src/desktop.rs) releases the child webview on minimize and recreates it on restore. The native window stays on the taskbar. Tauri gates child webviews behind its `unstable` feature, enabled only on Windows. On Linux the webview stays attached. Both platforms keep the supervisor, engine registry and in-memory preset draft. A second launch activates that instance and ignores the new process’s settings. Closing the window exits the host.

## Monitoring and file discovery

[Monitor](../src/Track.tsx) reads GPU 0 through [NVML](../src-tauri/src/gpu.rs) while visible. The [poller](../src/gpuPolling.ts) waits two seconds between GPU samples and one second between numeric server samples. It pauses when the document is hidden.

Monitor reads numeric counters from supported engines. The host keeps a bounded buffer of recent engine output in memory for diagnostics. Docker, engines and clients may independently persist logs. Client requests go directly to the engine.

[Models](../src/Inventory.tsx) groups files by matching engine. Engines displays file evidence from the [catalog](../src-tauri/src/model_catalog.rs) separately from the [reviewed builds](COMPATIBILITY.md). Hiding an engine changes the visible list without changing the registry or deleting presets.
