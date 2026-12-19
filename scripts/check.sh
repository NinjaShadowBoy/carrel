#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$script_dir/.." && pwd)"
web="$root/web"

export PATH="$HOME/.cargo/bin:$HOME/.bun/bin:$PATH"
export CI="${CI:-1}"
export NUXT_TELEMETRY_DISABLED="${NUXT_TELEMETRY_DISABLED:-1}"

cd "$root"

# The server embeds web/dist; cargo test checks embedded serving directly.
if [[ ! -f "$web/dist/index.html" ]]; then
    echo "ERROR: web UI not built (run bun run build in web/)" >&2
    exit 1
fi

echo "Running format check: cargo fmt --all -- --check"
cargo fmt --all -- --check

echo "Running cargo check"
cargo check

echo "Running cargo test"
cargo test

echo "Running strict clippy: cargo clippy --all-targets -- -D warnings"
cargo clippy --all-targets -- -D warnings

echo "Running frontend typecheck & tests: bun run typecheck && bun run test"
bun --cwd="$web" run typecheck
bun --cwd="$web" run test

echo "all checks passed"
