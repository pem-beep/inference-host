![Inference Host — Local inference on Windows and Linux](docs/images/banner.png)

<p align="center">
  <a href="#quickstart"><strong>Quickstart</strong></a> ·
  <a href="#engines">Engines</a> ·
  <a href="#connect-a-client">Connect a client</a> ·
  <a href="docs/README.md">Screenshots</a> ·
  <a href="docs/ENGINES.md">Add an engine</a>
</p>

**Switch inference engines without changing your client’s endpoint.** Run GGUF models with llama.cpp, switch to Basalt for Qwen4, and save a preset for each model and engine.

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

1. For **Model folder**, choose the folder containing your GGUF file. The host scans only the top level.
2. For **Server executable**, choose `llama-server.exe` on Windows or `llama-server` on Linux.
3. Select **Save paths**. The host saves your choices in `settings.local.toml` and scans the folder.

You can reopen **Local setup** from **Runtime** or **Engines** while the server is stopped.

### 3. Start a model

1. In **Runtime**, select your model and start with one slot.
2. Resolve any launch warnings, then select **Start runtime** and wait for **Ready**.
3. Select **Test endpoint** to check the model ID. Name the preset and select **Save current**.

## Connect a client

Open **Runtime → Connect client** and select the served model. Copy a snippet for Pi, Hermes, OpenCode or Continue, or choose **Any agent** for JSON connection details.

[Merge the snippet into your client configuration](docs/README.md#connect-a-client) and send a short prompt. Check the model ID whenever you switch models.

## Engines

Use **Engines → Manage engines** to choose which engines appear. Hiding an engine preserves its presets and files.

| Engine | Files | Local settings |
| --- | --- | --- |
| [llama.cpp](https://github.com/ggml-org/llama.cpp) | GGUF | `llama_server` |
| [Basalt](https://github.com/jesdga95/basalt) | `.basalt` | `basalt_server` |
| [Infernix](https://github.com/Wallawalla47/Infernix) | `.infernix`, `.ninfer` | `infernix_server` |
| [Strata](https://github.com/Niko1221/Strata) | [Configs](docs/README.md#docker-and-strata) | `strata_dir` |
| [NInfer](https://github.com/Neroued/ninfer) | `.ninfer` | [Docker setup](docs/README.md#docker-and-strata) |

[Check model compatibility](docs/COMPATIBILITY.md) or [add a compatible server with JSON](docs/ENGINES.md). Start with the [native](examples/engines/example.json) or [Docker](examples/engines/docker.json) example. No rebuild is required.

## Monitoring

[![Monitor showing live Basalt throughput, draft acceptance and NVIDIA GPU readings](docs/images/monitor.jpg)](docs/README.md#monitor)

*Live measurements from local Qwen4 requests on Basalt. [How to read the charts →](docs/README.md#monitor)*

## Contributing

[Contribution guide](CONTRIBUTING.md) · [Architecture](docs/ARCHITECTURE.md) · [Instructions for coding agents](AGENTS.md)

Thank you to the inference engine developers who write kernels, support new model architectures and find ways to fit larger models into limited memory.

## License

[![MIT license](https://img.shields.io/badge/license-MIT-f97336?style=flat-square)](LICENSE) &nbsp; Copyright © 2026 pem-beep

Bundled fonts retain their [original licenses](src/fonts/NOTICES.txt). Engines and models are distributed separately under their own terms.
