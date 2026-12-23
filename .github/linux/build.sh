#!/usr/bin/env bash
set -euo pipefail

# Keep toolchains and source out of the cached desktop image. Both Cargo and
# rust-cache use the runner's registry and the same workspace target directory.
node_root=$(dirname "$(dirname "$(node -p process.execPath)")")
cargo_home=${CARGO_HOME:-$HOME/.cargo}
mkdir -p "$cargo_home"
docker run --rm --user "$(id -u):$(id -g)" \
  --volume "$PWD:$PWD" --workdir "$PWD" \
  --volume "$node_root:/opt/node:ro" \
  --volume "$(rustc --print sysroot):/opt/rust:ro" \
  --volume "$cargo_home:/cargo" \
  --env HOME=/tmp --env CARGO_HOME=/cargo \
  --env PATH=/opt/rust/bin:/opt/node/bin:/usr/local/bin:/usr/bin:/bin \
  --env CI --env CARGO_PROFILE_TEST_DEBUG --env GITHUB_REF_TYPE --env GITHUB_REF_NAME \
  ih-ci-desktop:local bash -ec '
    npm run tauri build -- --no-bundle
    npm run check:rust
    npm run package:release
  '
