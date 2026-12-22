# Engine compatibility notes

Reviewed 22 December 2026. Compare the **Reference build** on the [Engines page](README.md#engines) with the launch options the host sends. The panel checks configured paths and scans files locally. It does not run version probes on your executables.

Open **Runtime diagnostics → Inspect command** and compare the arguments with the installed server’s help. Verify the model ID after startup and send a short request before saving the preset.

| Reference | What the engine offers | What Inference Host sends |
| --- | --- | --- |
| [Basalt](https://github.com/jesdga95/basalt) 0.10.0, native and serve help | [Supported packs](https://github.com/jesdga95/basalt/blob/main/docs/models/index.md) have different KV requirements. Check for INT8 support before using the built-in definition. The Qwen4 guide describes DFlash2 with a matching section. Native help also describes combined DMTP selection on eligible packs and GPU layouts. | INT8. Leaves `--spec` and `--drafter` unset. Reads the v2/v3 section table for nonempty, in-bounds `dflash2` and `mtp/dense` entries. An unreadable or unfamiliar table gives no evidence. |
| [Infernix](https://github.com/Wallawalla47/Infernix) 2026.12.21, serve help | Explicit off, auto, MTP, DFlash, DFlash2, DSpark and DSpine. Lists BF16, BF16P, INT8, FP8, NVFP4, K8V4, K4V2 and model-specific FP8-blocked. | Off or one of MTP, DFlash and DFlash2 with automatic draft length. VQ2 remains selectable for older configurations with a warning. Its acceptance is unverified on this build. |
| [NInfer schema](https://github.com/Neroued/ninfer/blob/1882c6ad/src/product/config/schema.cpp) 1882c6ad | Source lists BF16, INT8, FP8, NVFP4 and K8V4. This entry covers source only. Check the image you deploy. | BF16 or INT8. Requests 3 MTP or 7 DFlash/DFlash2 tokens. Omits the flag for the engine default. Windows filenames do not establish volume contents. |
| [Strata](https://github.com/Niko1221/Strata/tree/c62d5e3a) source, Python server and native help | FP16, INT8, Q4_0 and K8V4. Suffix drafting can extend an MTP window. | Prepared configuration, one slot, `--spec 4`. Checks required paths at launch. A parsed configuration alone cannot verify the drafter. |
| [llama.cpp server](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md), builds 13548 (18e1bd7e5) and 10615 (f280b2698) | Both list draft-mtp. Only the first lists draft-dflash2 and f8_e4m3 among these builds. | Nine shared KV formats. The Glimmer binding uses draft-dflash2 with a maximum of 7. The separate FastMTP binding uses draft-mtp with a maximum of 3. Both need matching companion files. |

## What a file match tells you

A matching extension makes a file a candidate for an engine. A recognized draft section or companion file adds evidence that drafting is available. Only the running server can confirm what it loaded. See [Monitor](README.md#monitor) for interpreting draft acceptance and throughput.

## Refresh a reference

1. Identify the exact executable or image used by the launch plan. Check its release and help against the maintainer's documentation. For split servers inspect both the wrapper and native engine. Record a source revision when only source is available.
2. Compare accepted values, omission behavior and conditional arguments with `src/engines.json` and the Rust command builder. Preserve existing presets and flag version-specific differences. Update `src/engineAudit.ts` and the review date with the evidence.
3. Distinguish filename matches, companion files and pack metadata. Test missing files and unknown formats. Keep custom definitions usable without a reference entry.
4. Run `npm run check`. To verify a specific deployment, start the intended model and request a response. A positive accepted-token count confirms the server used draft tokens. Identifying the algorithm requires engine-specific runtime evidence.
