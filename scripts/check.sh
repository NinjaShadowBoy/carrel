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

# The Tauri shell needs the platform webview toolchain; skip it when absent so
# headless/CI Linux boxes can still run the rest of the gate.
if command -v pkg-config >/dev/null 2>&1 && pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
    echo "Running Tauri shell check: cargo check -p carrel-tauri"
    cargo check -p carrel-tauri
else
    echo "Skipping Tauri shell check (webkit2gtk-4.1 dev packages / pkg-config not installed)"
fi

echo "Running frontend typecheck, tests & structure ratchet"
bun --cwd="$web" run typecheck
bun --cwd="$web" run test
bun --cwd="$web" run check:structure

echo "all checks passed"
