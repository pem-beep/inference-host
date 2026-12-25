# Inference Host guide

[Quickstart](../README.md#quickstart) · [Linux desktop](#linux-desktop) · [Engine setup](ENGINES.md) · [Compatibility notes](COMPATIBILITY.md) · [Architecture](ARCHITECTURE.md)

[Runtime](#runtime) · [Engines](#engines) · [Models](#models) · [Connect a client](#connect-a-client) · [Monitor](#monitor) · [Help](#help)

The screenshots use an example library of 31 files across five engines. Filenames, sizes and presets are illustrative. Monitor shows live measurements from a local Basalt session. Check [engine compatibility](COMPATIBILITY.md) before choosing a model.

## Verify a download

Get the archive and `SHA256SUMS` from the [same release](https://github.com/pem-beep/inference-host/releases/latest). Compare the Windows hash from `Get-FileHash .\inference-host-windows-x86_64.zip` in PowerShell with its entry. On Linux, run `sha256sum --check --ignore-missing SHA256SUMS` in the download directory and check for `inference-host-linux-x86_64.tar.gz: OK`.

Extract the whole archive. If it includes `engines/`, keep that folder beside the executable. To upgrade, quit the host and back up edited definitions before copying the new release files. Preserve your local settings, imports and data folder. Compare your edits with the new definitions before reapplying them.

## Linux desktop

The experimental x86-64 build targets Ubuntu 24.04 with a graphical desktop. The archive includes the app, notices and [engine setup skill](ENGINES.md#set-up-with-an-agent). On Ubuntu 24.04, install the runtime libraries, extract the archive and launch it as your desktop user.

```sh
sudo apt-get update
sudo apt-get install libwebkit2gtk-4.1-0 libayatana-appindicator3-1 librsvg2-2 libxdo3
mkdir -p inference-host
tar -xzf inference-host-linux-x86_64.tar.gz -C inference-host
./inference-host/inference-host
```

Linux keeps settings in `~/.config/inference-host/settings.local.toml` and presets and runtime state in `~/.local/share/inference-host/`. It honors `XDG_CONFIG_HOME` and `XDG_DATA_HOME`. Windows paths and Linux paths differ, so keep separate settings for each OS.

## Path overrides

| Environment variable | Selects |
| --- | --- |
| `INFERENCE_HOST_SETTINGS` | Settings file |
| `INFERENCE_HOST_DATA_DIR` | Directory for presets and runtime state |
| `INFERENCE_HOST_MODEL_DIR` | Shared model folder |
| `INFERENCE_HOST_MODEL_PROFILES` | Local llama.cpp profile file |
| `INFERENCE_HOST_ENGINE_DIR` | Trusted directory for additional engines with unique IDs |

Existing launchers can keep using the previous variable names. If both names are set, the `INFERENCE_HOST_*` value takes precedence. Empty path overrides are ignored. Settings keys, preset IDs and data locations are unchanged.

## Build from source

Install Git, Node.js 24 with npm and Rust stable. Clone the repository and follow the steps for your desktop.

```sh
git clone https://github.com/pem-beep/inference-host.git
cd inference-host
```

**Windows** · Install the Rust MSVC toolchain, Visual Studio C++ Build Tools and WebView2. Run in PowerShell.

```powershell
npm.cmd ci
.\build.bat
.\run.bat
```

**Linux** · Install the [Tauri Linux prerequisites](https://v2.tauri.app/start/prerequisites/#linux). On Ubuntu 24.04, run the following from the repository root.

```sh
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libwebkit2gtk-4.1-dev \
  libayatana-appindicator3-dev librsvg2-dev libssl-dev libxdo-dev
npm ci
npm run tauri build -- --no-bundle
./src-tauri/target/release/inference-host
```

If you set `CARGO_TARGET_DIR`, run the executable from its `release` subdirectory. Open the app as your desktop user. In **Local setup**, choose a folder with a GGUF file and select a Linux build of `llama-server` with execute permission. Save the paths and start the model in **Runtime**. Check the model ID with **Test endpoint**, then send a short request from a client.

The desktop app and native engines can run without Docker. NInfer uses a separate container and mounts an existing named volume read-only for inference. Select the Docker context that owns that volume and keep matching local files available for discovery. A separate Docker daemon has its own storage even if a volume has the same name.

## System tray

**Minimize** keeps the window on the taskbar. Inference Host keeps supervising the server, and clients can keep sending requests. On Windows the host releases WebView2 while minimized and recreates it when you restore the window.

- Restore the window from the taskbar or launch the app again. If you have a tray icon, its menu shows the runtime status and lets you choose **Open Inference Host**. Unsaved changes in the preset editor stay in memory until you quit.
- Choose **Stop runtime** in the window to unload a model you started.
- Click **X** or choose **Quit Inference Host** in the tray to exit the host. This ends supervision without sending a stop request. Quit and relaunch after editing settings by hand, changing engine definitions or switching launch environments.

On Linux, the tray icon requires a running StatusNotifier host. The window minimizes normally with or without the icon.

## Runtime

Open **Local setup** while the server is stopped to change the shared model folder or configure another engine. **Save paths** updates `settings.local.toml` and rescans immediately. It leaves your presets and client settings in place.

The Windows portable app keeps `settings.local.toml` and the default `data/inference-host` folder beside the executable. The source launchers use the checkout instead.

For manual setup, copy [settings.toml](../settings.toml) to `settings.local.toml` if the local file is missing. Relative paths resolve beside the settings file. Environment variables take precedence and lock the corresponding fields. If `INFERENCE_HOST_SETTINGS` selects a file with a different name, edit that file directly. Restart after manual edits.

Before launch, the host checks the selected settings and required local files, including supported split models and draft companions. If you restore a missing file, select **Check again**. Only the running engine can confirm model compatibility.

The top panel shows the running server. The editor below holds the settings for your next launch. **Reconnect** refreshes the server status and keeps your edits. Use **Runtime diagnostics → Inspect command** to review what the host will send before starting.

**Ready** means the server returned a model list at `/v1/models`. When the host sets a model ID, it waits up to two minutes for that ID to appear. If the server is still loading after a timeout, select **Reconnect** to verify the original process or container and retry without launching another copy. Custom servers that choose their own ID can still become ready. Automatic client configuration updates require a matching ID. Send a short request from your client to verify generation.

To update an existing preset, load it first. Selecting another file clears the name. If the preset changed on disk, save your edits under a new name or reload the original. If the host skips unsupported entries, they stay in `presets.json`. Back up that file before repairing it.

For Basalt, leave **KV reservation** on **Dynamic** to let the cache grow with conversations. **Reserve tokens** sets the minimum allocation shared across slots. **Reserve all** allocates the entire pool at launch. **Context per session** still sets the limit for each conversation. Infernix takes a capacity in tokens and NInfer takes a shared budget in GiB. Clear either numeric field for automatic sizing.

Open **Generation defaults** and choose **Add setting** to specify an optional value such as temperature. **Remove** returns that setting to the engine. The host applies changes on the next launch. To change temperature without restarting, set it in your client for the next request.

In preset details, **Server** values go into the launch command and **Config** values go into Strata’s generated configuration. **Client limit** supplies output limits to compatible client configurations. The optional Pi writer also copies the saved temperature, even when the server uses its default. See [generation settings by engine](COMPATIBILITY.md#generation-settings) for supported ranges.

In this example, the Coding preset gives Basalt a 128K context and a 16K output limit. **Automatic** (shown as Engine default below) lets Basalt choose the drafter. To compare modes on a compatible pack, choose DFlash2, MTP or Off and restart. Off keeps your saved draft window for the next time you enable drafting.

**KV cache precision** is separate from the model’s weight format. Start with INT8 and try NVFP4 for a smaller cache on compatible hardware. Check [Basalt compatibility](COMPATIBILITY.md#kv-cache-and-drafting) before enabling vision or changing memory settings.

![Full Runtime page showing the running model, engine settings, saved presets and generation controls](images/runtime-full.png)

## Engines

For a bundled engine, **Engines** shows the active definition. You can [update one definition](ENGINES.md#update-a-bundled-definition) without rebuilding the app or migrating presets.

To import a [trusted JSON definition](ENGINES.md#try-the-example), stop the runtime and select **Add engine**. Review the sample command, select **Trust and add**, then restart. **Manage engines** lets you hide an entry or remove an import without deleting presets.

Select an engine, then choose a matching file. **Inference Host controls** lists the settings the host can send. **Reference build** describes a particular engine version. Expand **Setup and launch options** to check a path or argument template.

![Basalt details showing INT8, engine-managed speculation and two draft components in the selected file](images/engines.png)

### Docker and Strata

Deleting a model from Docker permanently removes the volume file. Verify that you have a backup before typing the filename to confirm. The host checks that the selected volume file still matches its listed size and timestamp. It cannot guarantee that another copy exists.

- **NInfer** is hidden on first use unless a saved NInfer preset exists. Enable it under **Manage engines**. In `settings.local.toml`, set `ninfer_image` to your local server image, `ninfer_volume` to an existing named volume and `ninfer_helper_image` to a trusted local image with Python 3. Restart the app. Use **Manage Docker storage** to check that filenames match the local discovery files. The host does not pull images or provision storage.
- **Other Docker engines** can use a [single-file, read-only mount](ENGINES.md#docker-servers). Docker Desktop can use WSL 2. The host does not launch processes directly in a WSL distribution.
- **Strata** needs a prepared repository with its Python environment, engine, packs and configurations. Set `strata_dir` and choose the memory mode in Runtime. The host writes a generated configuration under `data_dir` and preserves the source configuration. This adapter serves one text request at a time.

## Models

Search by filename or engine. Here, **Qwen** matches 13 of 31 files. Each file appears once, even when both NInfer and Infernix recognize it. Select an engine beside a file to open Runtime without starting a server. After adding files, select **Rescan files**.

![Qwen search results with all five engines, shared NInfer and Infernix files, and the running Basalt pack](images/models.png)

## Connect a client

Once the server is ready, open **Runtime → Connect client**. The dialog reads model IDs from `/v1/models`. It includes limits only when the ID matches the running preset and the launch specifies a per-session context. Output is capped at that context size. You can also query the endpoint from a terminal.

```powershell
(Invoke-RestMethod http://127.0.0.1:8080/v1/models).data.id
```

```sh
curl -fsS http://127.0.0.1:8080/v1/models
```

<p align="center">
  <img src="images/connect.png" width="620" alt="Any agent connection details with the local endpoint, served model ID and token limits" />
</p>

| Client | Where to merge the snippet |
| --- | --- |
| Pi | Add the provider to `~/.pi/agent/models.json`. Select Inference Host with `/model`. |
| Hermes | Add the provider under `providers` in `~/.hermes/config.yaml`. |
| OpenCode | Choose the recipe for your version. v1 uses `provider` and v2 uses `providers`. |
| Continue | Add the entry to `models` in `~/.continue/config.yaml`. |
| DeepSeek Harness | Merge the local provider fragment into the existing Cordis configuration. |
| Any agent | Use the JSON values to configure an OpenAI-compatible endpoint. |

The `local` key in some examples is a placeholder for a keyless server. Keep your other providers. To prevent automatic file updates after startup, leave `pi_models`, `hermes_config` and `deepseek_config` empty in the [settings file](../settings.toml).

If you enable Pi updates, the host selects the local `inference-host` or legacy `llamacpp` provider and updates Pi’s default model. Hermes can use the provider above or a local custom provider. For DeepSeek, use a single local model entry or include the exact model ID in a longer list. Host warnings appear in Runtime even with server logs disabled.

## Monitor

Open **Monitor** while a client is generating a response. Supported engines report token throughput, cache hits and time to first token. On supported NVIDIA systems, the GPU section shows memory use, utilization, temperature and power.

**Avg decode** divides the session’s generated tokens by the time Basalt spent decoding. **Decode** shows the latest rate reported by the engine. The graph’s average includes idle samples. To measure throughput from the client’s perspective, divide the total output tokens by elapsed time across requests, including prompt processing.

Monitor uses numeric counters from Basalt and llama.cpp when configured, independently of server logs. GPU samples come from NVML. The draft acceptance rate shows how many proposals the server accepted. It cannot identify the drafter.

![Monitor showing live Basalt throughput, draft acceptance and GPU readings](images/monitor.jpg)

*Basalt served a local Qwen4 pack under the alias `Qwen4-35B-A3B`. The charts show a series of synthetic coding requests. Results vary with the model build, hardware and workload.*

## Help

Search for a task or symptom. Each guide links back to the relevant page. Start with **Find missing files** if a model is absent or **Fix a failed launch** if a server exits before it becomes ready.

![Help showing the Start a model guide and a shortcut to Models](images/help.png)
