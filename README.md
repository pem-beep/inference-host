![Inference Host — Local inference on Windows and Linux](docs/images/banner.png)

<p align="center">
  <a href="#quickstart"><strong>Quickstart</strong></a> ·
  <a href="#add-your-own-engine">Add your own engine</a> ·
  <a href="#engines">Engines</a> ·
  <a href="#connect-a-client">Connect a client</a> ·
  <a href="docs/README.md">Screenshots</a>
</p>

**Switch inference engines without changing your client’s endpoint.** Choose a built-in engine or [add your own with one JSON file](#add-your-own-engine). Save presets for each model and engine.

Inference Host manages one local server at a time on Windows or [Linux (experimental)](docs/README.md#linux-desktop). Your client connects directly to the active engine at `http://127.0.0.1:8080/v1`.

[Download for Windows](https://github.com/pem-beep/inference-host/releases/latest/download/inference-host-windows-x86_64.zip) · [Download for Linux](https://github.com/pem-beep/inference-host/releases/latest/download/inference-host-linux-x86_64.tar.gz) · [Releases and checksums](https://github.com/pem-beep/inference-host/releases/latest)

[![Runtime showing Basalt, Qwen4-35B-A3B and four saved presets](docs/images/runtime.png)](docs/README.md#runtime)

*Example coding preset for [Qwen4-35B-A3B](https://huggingface.co/Qwen/Qwen4-35B-A3B) on Basalt with 128K context and 16K output. [Full Runtime view →](docs/README.md#runtime)*

## Quickstart

### 1. Open Inference Host

Download the x86-64 archive for your desktop and extract it into a writable folder. No Rust or Node.js installation is required.

| Desktop | Start the app |
| --- | --- |
| Windows | Run `inference-host.exe`. Requires [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/). |
| Linux (experimental) | Install the [desktop libraries](docs/README.md#linux-desktop) and run `./inference-host` from the extracted folder. Built on Ubuntu 24.04. |

Development focuses on NVIDIA systems, including the RTX 5090. Your engine and model determine the GPU and memory requirements. NVIDIA monitoring is optional.

See the guide to [verify a download](docs/README.md#verify-a-download) or [build from source](docs/README.md#build-from-source).

### 2. Choose a server and model

Engines and models are separate downloads. For a first run, extract a [llama.cpp server build](https://github.com/ggml-org/llama.cpp/releases) for your hardware and get a compatible GGUF model. Keep the server’s libraries beside it. Choose **llama.cpp** in **Local setup**.

1. For **Model folder**, choose the folder containing your GGUF file. The host scans the top level and any files named in [llama.cpp model profiles](docs/ENGINES.md#llamacpp-model-profiles).
2. For **Server executable**, choose `llama-server.exe` on Windows or `llama-server` on Linux.
3. Select **Save paths**. The host saves your choices in `settings.local.toml` and scans the folder.

You can reopen **Local setup** from **Runtime** or **Engines** while the server is stopped.

### 3. Start a model

1. In **Runtime**, select your model and start with one slot.
2. Resolve any launch warnings, then select **Start runtime** and wait for **Ready**.
3. Select **Test endpoint** to check the model ID. Name the preset and select **Save current**.

**Minimize** keeps Inference Host on the taskbar and the server running. On Windows it also [releases the webview](docs/README.md#system-tray). **X** exits Inference Host. To unload the model, choose **Stop runtime** first.

## Connect a client

Open **Runtime → Connect client** and select the served model. Copy a snippet for Pi, Hermes, OpenCode or Continue, or choose **Any agent** for JSON connection details.

[Merge the snippet into your client configuration](docs/README.md#connect-a-client) and send a short prompt. Check the model ID whenever you switch models.

## Add your own engine

**One shareable JSON file, no rebuild.** The JSON defines which model files to show and how to launch the server. You can share it across machines without including any local paths.

1. Stop the runtime and open **Engines → Add engine**. Choose a JSON definition.
2. Review the sample command and optional arguments. If you trust the source, select **Trust and add** and restart Inference Host.
3. In **Local setup**, choose the engine and browse to the server executable on this machine. Select **Save paths**. The path stays in `settings.local.toml`. For Docker, have the specified image available locally.

You can also add [custom launch controls](docs/ENGINES.md#custom-launch-controls) such as a CPU thread count. Each preset remembers your choices.

Using v0.2.0 or an earlier release? Follow the [manual folder setup](docs/ENGINES.md#manual-folder-setup). Custom controls and local model profiles require a newer build.

The server must accept command-line arguments and expose an OpenAI-compatible API at `http://127.0.0.1:8080/v1`.

<details>
<summary><strong>Try it with a second llama-server build</strong> · Full JSON example</summary>

Save this as `llama-alt.json` and import it with **Add engine**.

```json
{
  "version": 1,
  "id": "LlamaAlt",
  "engine": {
    "summary": "Native / GGUF",
    "defaultContext": 8192,
    "generationEfforts": ["none"],
    "kvTypes": ["f16"], "defaultKvType": "f16",
    "specOptions": ["none"], "defaultSpec": "none",
    "cli": {
      "extension": "gguf",
      "env": "LLAMA_ALT_SERVER",
      "args": [
        "--model", "{model}", "--alias", "{alias}",
        "--host", "127.0.0.1", "--port", "8080",
        "--ctx-size", "{totalContext}", "--parallel", "{concurrency}"
      ]
    }
  }
}
```

1. After restarting, choose **LlamaAlt** in **Local setup** and browse to the second `llama-server` executable. Both builds share the model folder. Select **Save paths**.
2. Pick a GGUF model in **Runtime**. Open **Runtime diagnostics → Inspect command** to see its path in place of `{model}`.

`LLAMA_ALT_SERVER` names the setting that holds the executable path. You can leave the environment variable unset when you use **Local setup**.

For a different server, choose a unique `id` and `cli.env`, then match the extension, options and flags to its CLI. For example, if the server expects `--weights` instead of `--model`, use `["--weights", "{model}"]` in `args`.

</details>

[Definition guide](docs/ENGINES.md) · [Validate a definition](docs/ENGINES.md#test-a-definition-without-a-server) · [Native example with metrics](examples/engines/example.json) · [Docker example](examples/engines/docker.json)

## Engines

Use **Manage engines** on the [Engines page](docs/README.md#engines) to choose which engines appear. Hiding an engine preserves its presets and files.

| Engine | Files | Local settings |
| --- | --- | --- |
| [llama.cpp](https://github.com/ggml-org/llama.cpp) | GGUF | `llama_server` |
| [Basalt](https://github.com/jesdga95/basalt) | `.basalt` | `basalt_server` |
| [Infernix](https://github.com/Wallawalla47/Infernix) | `.infernix`, `.ninfer` | `infernix_server` |
| [Strata](https://github.com/Niko1221/Strata) | [Configs](docs/README.md#docker-and-strata) | `strata_dir` |
| [NInfer](https://github.com/Neroued/ninfer) | `.ninfer` | [Docker setup](docs/README.md#docker-and-strata) |

[Check model and engine compatibility](docs/COMPATIBILITY.md).

## Monitoring

[![Monitor showing live Basalt throughput, draft acceptance and NVIDIA GPU readings](docs/images/monitor.jpg)](docs/README.md#monitor)

*Live measurements from local Qwen4 requests on Basalt. [How to read the charts →](docs/README.md#monitor)*

## Contributing

[Contribution guide](CONTRIBUTING.md) · [Architecture](docs/ARCHITECTURE.md) · [Instructions for coding agents](AGENTS.md)

Thank you to the inference engine developers who write kernels, support new model architectures and find ways to fit larger models into limited memory.

## License

[![MIT license](https://img.shields.io/badge/license-MIT-f97336?style=flat-square)](LICENSE) &nbsp; Copyright © 2026 pem-beep

Bundled fonts retain their [original licenses](src/fonts/NOTICES.txt). Engines and models are distributed separately under their own terms.
