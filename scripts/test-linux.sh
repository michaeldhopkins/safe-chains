#!/usr/bin/env bash
# Run the test suite on Linux as CI does: paths, temporary roots and installed files differ from
# macOS, so a `cargo test` that passes there can fail, or approve something else, here.
# The build folder is inside the home folder, as on the runner: tests that make projects in it
# otherwise see different answers. Needs Docker. Build caches stay in two named volumes.
set -euo pipefail

cd "$(dirname "$0")/.."
version=$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)
# The runner's own layout.
home=/home/runner
work=$home/work/safe-chains/safe-chains

# The runner has a current Node, which the plugin tests run; Debian's is too old for them.
docker build -q -t safe-chains-linux-test - >/dev/null <<EOF
FROM node:22-bookworm-slim AS node
FROM rust:${version}-bookworm
COPY --from=node /usr/local/bin/node /usr/local/bin/node
EOF

docker run --rm -i \
    -v "$PWD":/src:ro \
    -v safe-chains-linux-ci-target:"$work/target" \
    -v safe-chains-linux-cargo:/cargo \
    -e home="$home" -e work="$work" \
    safe-chains-linux-test bash -s <<'EOF'
set -euo pipefail
useradd -m -u 1001 -d "$home" runner
mkdir -p "$work" /opt/hostedtoolcache/safe-chains-outside
tar -C /src --exclude ./target --exclude ./.jj --exclude ./mutants.out -cf - . | tar -C "$work" -xf -
chown -R runner "$home" /opt/hostedtoolcache /cargo
cd "$work"
exec setpriv --reuid=1001 --regid=1001 --clear-groups env \
    HOME="$home" \
    CARGO_HOME=/cargo \
    CARGO_TARGET_DIR="$work/target" \
    PATH=/usr/local/cargo/bin:/usr/local/bin:/usr/bin:/bin \
    SAFE_CHAINS_TEST_OUTSIDE_DIR=/opt/hostedtoolcache/safe-chains-outside \
    SAFE_CHAINS_REQUIRE_OUTSIDE=1 \
    cargo test --locked --no-fail-fast
EOF
