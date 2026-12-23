![Inference Host — Local inference on Windows and Linux](docs/images/banner.png)

<p align="center">
  <a href="#quickstart"><strong>Quickstart</strong></a> ·
  <a href="#engines">Engines</a> ·
  <a href="#connect-a-client">Connect a client</a> ·
  <a href="docs/README.md">Screenshots</a> ·
  <a href="docs/ENGINES.md">Add an engine</a>
</p>

**Switch inference engines without changing your client’s endpoint.** Run GGUF models with llama.cpp, switch to Basalt for Qwen4, and save a preset for each model and engine.

Inference Host manages one local server at a time on Windows or [Linux (experimental)](docs/README.md#linux-desktop). There’s no fixed limit on library size. Your client connects directly to the active engine at `http://127.0.0.1:8080/v1`.

[![Runtime showing Basalt, Qwen4-35B-A3B and four saved presets](docs/images/runtime.png)](docs/README.md#runtime)

*Example coding preset for [Qwen4-35B-A3B](https://huggingface.co/Qwen/Qwen4-35B-A3B) on Basalt with 128K context and 16K output. [Full Runtime view →](docs/README.md#runtime)*

## Quickstart

This example uses [llama.cpp](https://github.com/ggml-org/llama.cpp/releases) and a GGUF model. Download the server build for your operating system. Docker is optional.

### 1. Build and run

Install Git, Node.js 24 with npm, and Rust. Clone the repository, then follow the steps for your desktop.

```sh
git clone https://github.com/pem-beep/inference-host.git
cd inference-host
```

**Windows** · Use the Rust MSVC toolchain, Visual Studio C++ Build Tools and WebView2. Run in PowerShell.

```powershell
npm.cmd ci
.\build.bat
.\run.bat
```

**Linux (experimental)** · Install the [Linux desktop libraries](docs/README.md#linux-desktop), then run in a terminal.

```sh
npm ci
npm run tauri build -- --no-bundle
./src-tauri/target/release/llm-control-panel
```

### 2. Choose your files

In **Local setup**, choose **llama.cpp**.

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
