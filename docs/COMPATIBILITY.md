# Engine compatibility notes

Reviewed 23 December 2026. **Reference build** on the [Engines page](README.md#engines) identifies the version checked here. The host checks local paths and files without probing your executable for its version.

Open **Runtime diagnostics → Inspect command** and compare the arguments with the installed server’s help. Verify the model ID after startup and send a short request before saving the preset.

## Generation settings

Existing presets keep their launch arguments. **Generation defaults → Add setting** adds an optional flag on the next launch. Choose **Remove** to omit that flag.

All five reviewed servers accept `temperature` on chat completion requests. A client can send a different value on each request while the model stays loaded. For example, with a [Basalt server default](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/configuration/sampling.md) of 0.7, a request specifying 0.2 uses 0.2. The next request that omits temperature still uses 0.7. Inference Host connects clients directly to the engine and cannot change an answer already streaming.

The seven sampling controls are temperature, Top K, Top P, Min P and the presence, frequency and repeat penalties. For Basalt and Strata, **Maximum response** is a client limit only.

| Reference | What the host sends | Limits and defaults |
| --- | --- | --- |
| [Basalt 0.11.0](https://github.com/jesdga95/basalt/releases/tag/v0.11.0), native and server help | All seven controls and `--reasoning-effort` are optional server defaults. Repeat uses `--repetition-penalty`. | Top P must be above zero. `--fit-max-tokens` clamps a request to the remaining context. |
| [Infernix](https://github.com/Wallawalla47/Infernix) 2026.12.21, server help | Six controls and `--default-max-tokens`. Omits repeat and reasoning effort. | Top K accepts 0–20 for most models and 0–64 for Muse. |
| [NInfer schema](https://github.com/Neroued/ninfer/blob/1882c6ad/src/product/config/schema.cpp) 1882c6ad | Six controls and `--max-tokens`. Omits repeat and reasoning effort. | Top K accepts 0–20. Zero selects 20. The reviewed flags also appeared in the unversioned Docker image’s help. |
| [Strata](https://github.com/Niko1221/Strata/tree/c62d5e3a) c62d5e3a, Python server and native help | All seven controls in the generated configuration. | Top K accepts 1–64. Top P and repeat must be positive. Presence and frequency penalties must be nonnegative. |
| [llama.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md) 13548 (18e1bd7e5) and 10615 (f280b2698) | All seven controls and `--n-predict`. Repeat uses `--repeat-penalty`. | Both builds accept optional `--reasoning-effort`. The chat template determines its effect. |

## KV cache and drafting

For [Basalt models with a KV pool](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/running.md#concurrent-requests), **Dynamic** omits `--kv-pool`. **Reserve tokens** passes an exact shared minimum, which can be smaller than a single session. **Reserve all** sends `--kv-pool full` for all requested slots at their full context. A large reservation can reduce memory for experts or prevent startup.

Infernix accepts `--kv-capacity auto` or a token count at least as large as one session. NInfer accepts `--context-capacity auto` or a shared GiB budget. Existing presets without a budget keep 6 GiB. The llama.cpp and Strata bindings expose no separate capacity setting.

- **Basalt 0.11.0** defaults to INT8 in the host. FP16 and NVFP4 are optional. Check [the model’s supported formats](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/models/index.md) and GPU requirements. Automatic omits `--drafter`. Off sends `--spec 0`. Manual DFlash2 or MTP requires [Qwen4-Exp](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/models/qwen4-35b-a3b.md#drafting) metadata in the first 64 KiB of the pack’s metadata section and both draft sections in the selected v2/v3 file. A custom `--spec` window includes the accepted token. The host allows 2–32, and the server may impose a lower model or slot limit.
  - Vision defaults to off. Dynamic uses GPU memory on demand. CPU requires a compatible vision encoder and the `basalt-vision` executable.
  - A blank reasoning budget leaves the server default unchanged. Zero removes the budget cap. A positive `--reasoning-budget-tokens` sets a thinking budget, which clients can override. Allow room in the response for the final answer.
- **Infernix** uses `--spec off` to disable drafting. For MTP, DFlash and DFlash2 the host requests automatic draft length. Older presets can retain VQ2 with a warning. This build's help omits VQ2.
- **NInfer** uses BF16 or INT8 and requests 3 MTP or 7 DFlash/DFlash2 tokens. Engine default omits `--spec`. Check the model inside the Docker volume.
- **Strata** uses one slot and `--spec 4`. The host offers FP16, INT8, Q4_0 and K8V4. Suffix drafting can extend the MTP window.
- **llama.cpp** uses nine shared KV formats. Glimmer requests `draft-dflash2` with up to 7 drafts on build 13548. FastMTP requests `draft-mtp` with up to 3 on build 10615. Both require matching companion files.

## What a file match tells you

A matching extension makes a file a candidate for an engine. A recognized draft section or companion file adds evidence that drafting is available. Only the running server can confirm what it loaded. See [Monitor](README.md#monitor) for interpreting draft acceptance and throughput.

## Refresh a reference

1. Identify the exact executable or image used by the launch plan. Check its release and help against the maintainer's documentation. For split servers inspect both the wrapper and native engine. Record a source revision when only source is available.
2. Compare accepted values, omission behavior and conditional arguments with the matching [engine definition](../engines) and the Rust command builder. Preserve existing presets and flag version-specific differences. Update `src/engineAudit.ts` and the review date with the evidence.
3. Distinguish filename matches, companion files and pack metadata. Test missing files and unknown formats. Keep custom definitions usable without a reference entry.
4. Run `npm run check`. To verify a specific deployment, start the intended model and request a response. A positive accepted-token count confirms the server used draft tokens. Identifying the algorithm requires engine-specific runtime evidence.
