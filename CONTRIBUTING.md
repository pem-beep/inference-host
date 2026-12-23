# Contributing

Use a short-lived branch for each coherent change, for example `feat/docker-launch` or `fix/preset-recovery`. Keep executable paths and personal configuration in ignored files. For a new server, start with [the engine guide](docs/ENGINES.md). Use a JSON definition when it can express the complete launch.

## Change and verification

- Keep one behavior and its regression test together. Separate independent cleanup, formatting and generated artifacts.
- Run `npm.cmd run check` for the UI tests, TypeScript check, Rust library tests and all bundled engine examples. Run `npm.cmd run check:engines -- .\engines.local` to test a private folder. On Windows, build with `build.bat` and launch with `run.bat`. On Linux, use `npm` in place of `npm.cmd` and follow the [Linux build instructions](docs/README.md#linux-desktop). Use `git diff --check` before staging.
- For a real engine or model update, verify startup, a generated response, stop and restart on compatible hardware. Report any skipped checks. The synthetic tests do not launch engines.
- Before staging, run `npm.cmd run check:source`. It compares tracked and nonignored untracked paths with [the source manifest](scripts/source-files.json) and checks for common credential and machine path patterns. Review unexpected files individually. Keep private files ignored. Add only intended public files to the manifest.
- After committing, `npm.cmd run export:source` builds a history-free ZIP and checksum from HEAD under `public-export/`. Inspect the extracted files, perform a separate secret scan, review licenses and test the extracted archive before distributing it.

## Documentation

Keep the [quickstart](README.md#quickstart) short. Put page walkthroughs in the [illustrated guide](docs/README.md) and version-specific evidence in the [compatibility notes](docs/COMPATIBILITY.md). Use repository-relative paths in examples and sample data in setup screenshots. Keep machine-specific notes and unreviewed captures in the ignored `docs/local/` directory. Review hardware details before sharing a live capture. Keep private model names, prompts and personal paths out of public images.

## Commits

Use an imperative Conventional Commit subject such as `feat(engines): accept local Docker definitions`. Choose `feat`, `fix`, `perf`, `style`, `revert`, `refactor`, `test`, `docs`, `build`, `ci` or `chore`. Describe the reason, compatibility implications and migration in the body when useful. Include a `BREAKING CHANGE` footer for incompatible behavior.

```powershell
git status --short
git add -- path/to/change path/to/test
git diff --cached --check
git diff --cached
git commit
```

For pull requests, summarize user-visible behavior and verification. Include screenshots for interface changes after redacting private filenames and paths. Never commit local data, model binaries or credentials.

## Release notes

Use the same format for PR titles. Keep each commit focused and independently reviewable, with regression tests alongside the change. Prefer rebase merges to preserve those commits on main. Fold fixups into the relevant commit before review and preserve migration footers. CI checks the PR title or the tip of a push. Run `npm.cmd run check:commit` locally for HEAD or pass a quoted subject after `--`.

Run `npm.cmd run release:notes` with full Git history and tags. This prints a Markdown draft from non-merge commits since the highest reachable stable `vMAJOR.MINOR.PATCH` tag, including all history before the first tag. Use `!` before the colon or a separate `BREAKING CHANGE: ...` footer to flag migrations. Review the draft against the full commits, especially multiline migration instructions. Pick the version manually and align the package, Tauri and Cargo versions and lockfiles in a `chore(release)` commit. Tag and publish only with explicit approval.

## Portable builds

After a desktop build, run `npm run package:release` with the same Cargo target directory. The archive in `release/` contains only the executable and license notices. Extract each archive to an empty directory and check first launch, saving paths, reopening and model discovery.

Documentation-only changes skip CI. Pull requests limited to `index.html`, CSS or TSX under `src/` and optional documentation run frontend tests and builds on Windows and Linux. Other pull requests and pushes to `main` also run Rust tests, check engine definitions and save both portable builds for seven days.

Linux CI caches the [Ubuntu desktop libraries](.github/linux/Dockerfile) separately from Rust dependencies. The image refreshes monthly or when its Dockerfile changes. Building locally on Linux still works [without Docker](docs/README.md#linux-desktop).

An approved version tag can reuse both archives from a successful `main` push at the exact tagged commit. If that run is still building, the workflow waits up to five minutes. If either archive is unavailable, it builds and checks both platforms again. Pull request archives never qualify. The tag must match the app version, and packaging checks the package, lockfiles and Tauri versions. Only the final job can publish both archives and `SHA256SUMS`.
