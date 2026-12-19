#!/usr/bin/env bash
# Build the Nuxt web UI (unless --skip-web) and compile the release binary into dist/carrel-linux-<arch>.
# Usage: scripts/build.sh [--skip-web] [--force-web]
set -euo pipefail

skip_web=0
force_web=0
for arg in "$@"; do
    case "$arg" in
        --skip-web) skip_web=1 ;;
        --force-web) force_web=1 ;;
        -h|--help)
            echo "Usage: scripts/build.sh [--skip-web] [--force-web]"
            exit 0
            ;;
        *)
            echo "ERROR: unknown argument: $arg" >&2
            echo "Usage: scripts/build.sh [--skip-web] [--force-web]" >&2
            exit 1
            ;;
    esac
done

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$script_dir/.." && pwd)"
web_root="$root/web"

export PATH="$HOME/.cargo/bin:$HOME/.bun/bin:$PATH"
export CI="${CI:-1}"
export NUXT_TELEMETRY_DISABLED="${NUXT_TELEMETRY_DISABLED:-1}"

get_web_stamp() {
    local files=()
    for rel in package.json nuxt.config.ts tsconfig.json; do
        [[ -f "$web_root/$rel" ]] && files+=("$web_root/$rel")
    done
    shopt -s nullglob
    for f in "$web_root"/bun.lock*; do
        [[ -f "$f" ]] && files+=("$f")
    done
    shopt -u nullglob
    for dir in app public pwa scripts; do
        if [[ -d "$web_root/$dir" ]]; then
            while IFS= read -r f; do
                files+=("$f")
            done < <(find "$web_root/$dir" -type f)
        fi
    done

    if [[ ${#files[@]} -eq 0 ]]; then
        printf '' | sha256sum | awk '{print $1}'
        return
    fi

    printf '%s\n' "${files[@]}" | LC_ALL=C sort | while IFS= read -r f; do
        rel="${f#"$web_root"/}"
        hash="$(sha256sum "$f" | awk '{print $1}')"
        printf '%s=%s\n' "$rel" "$hash"
    done | sha256sum | awk '{print $1}'
}

dist_web="$web_root/dist"
stamp="$dist_web/.build-stamp"
hash="$(get_web_stamp)"
unchanged=0
if [[ "$force_web" -eq 0 && -f "$stamp" && "$(tr -d '[:space:]' < "$stamp")" == "$hash" ]]; then
    unchanged=1
fi

if [[ "$skip_web" -eq 1 ]]; then
    echo "[skip] web-build (--skip-web)"
elif [[ "$unchanged" -eq 1 && -f "$dist_web/index.html" ]]; then
    echo "[skip] web-build unchanged"
else
    echo "Building web UI in $web_root"
    (
        cd "$web_root"
        bun install --frozen-lockfile
        bun run build
    )
    mkdir -p "$dist_web"
    printf '%s' "$hash" > "$stamp"
fi

cd "$root"
echo "Building carrel-rs release binary..."
cargo build --release

built="$root/target/release/carrel-rs"
if [[ ! -f "$built" ]]; then
    echo "ERROR: Release binary not found at $built" >&2
    exit 1
fi

case "$(uname -m)" in
    x86_64|amd64) arch="amd64" ;;
    aarch64|arm64) arch="arm64" ;;
    *) arch="$(uname -m)" ;;
esac

dist_dir="$root/dist"
mkdir -p "$dist_dir"
out_path="$dist_dir/carrel-linux-$arch"
cp -f "$built" "$out_path"
chmod +x "$out_path"

size_mb="$(awk -v bytes="$(stat -c%s "$out_path")" 'BEGIN { printf "%.2f", bytes / 1048576 }')"
echo "Built $out_path ($size_mb MB)"
