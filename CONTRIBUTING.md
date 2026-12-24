# Contributing

Use a short-lived branch and keep each change with its regression test. Adding a server? Try a [JSON engine definition](docs/ENGINES.md) first. Most servers with a compatible CLI need no app changes.

## Verify your change

Follow the [build guide](docs/README.md#build-from-source) for prerequisites. From the repository root, run the following with Node.js 24 and Rust. Use `npm.cmd` in Windows PowerShell.

```sh
npm ci
npm run check
npm run check:source
git diff --check
```

- **Desktop changes** — Build and launch the app on your platform.
- **Engine changes** — The tests use disposable files. On compatible hardware, start the server, generate a reply from a client, then stop and restart it. Report any skipped steps.
- **New files** — Review the [source manifest](scripts/source-files.json). Add only public files. Keep settings, model files, credentials and personal paths out of commits and screenshots.

## Commits and pull requests

Use Conventional Commits for subjects and PR titles, such as `fix(runtime): preserve presets on reconnect`. Explain migrations in a `BREAKING CHANGE` footer. Stage specific files and review `git diff --cached`.

Describe what changed and how you tested it. Include a redacted screenshot for UI changes. Prefer rebase merges to keep focused commits on `main`.

## Releases

Run `npm run release:notes` with full history and tags. Review the draft and align the package, Tauri, Cargo and lockfile versions in a `chore(release)` commit.

Tag and publish only with explicit approval. Tag the tested `main` commit as `vMAJOR.MINOR.PATCH`. [CI](.github/workflows/check.yml) publishes both portable archives and `SHA256SUMS`. Verify both downloads against the checksums.
