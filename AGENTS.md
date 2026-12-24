# Inference Host

Read `AGENTS.local.md` if present before editing. Preserve user edits, local settings, presets, model volumes and rollback data. Commit, push, tag or publish only when explicitly requested.

The host supervises one local server. Clients send requests directly to `http://127.0.0.1:8080/v1`. Keep prompts and generated text out of the panel. Keep client configuration writes opt-in and secrets out of launch arguments.

## Engine changes

- Start with a trusted [JSON definition](docs/ENGINES.md) and a [working example](examples/engines/example.json). Add Rust code only when the format cannot express the launch. Never load definitions automatically from model folders.
- Keep engine and control IDs stable for saved presets. Test both a fresh selection and an older preset. Discovery, **Inspect command** and the actual launch must agree.
- Check the [compatibility notes](docs/COMPATIBILITY.md) before changing a built-in binding. Update the reference and regression tests when verified behavior changes.

## Before changing a model preset

1. Verify the exact artifact, quantization, hardware and server build. Inspect the pack and companion files. Check the publisher’s model card and checksum for that revision when available. Keep private details out of searches.
2. Compare **Inspect command** with the installed server’s help. An omitted flag uses the engine default. If evidence conflicts, preserve the working preset.
3. Check the running server’s status or metrics without enabling raw logs. Report separately what the file contains, what the command requests and what the server confirms. Mark unknowns explicitly.

## Verification

Run `npm run check` and `npm run check:source` (`npm.cmd` on Windows). For desktop changes, build and launch with `build.bat` and `run.bat` on Windows or follow the [Linux instructions](docs/README.md#build-from-source). Report skipped checks. See [Contributing](CONTRIBUTING.md) for commits and releases.
