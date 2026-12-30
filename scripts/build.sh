#!/usr/bin/env bash
# Build the Nuxt web UI (unless --skip-web) and compile release binary/binaries into dist/.
# Usage: scripts/build.sh [--skip-web] [--force-web] [--tauri] [--all] [--slices=LIST]
set -euo pipefail

skip_web=0
force_web=0
build_headless=1
build_tauri=0
selected_target=0

usage() {
    cat <<'EOF'
Usage: scripts/build.sh [--skip-web] [--force-web] [--tauri] [--all] [--slices=LIST]

Options:
  --slices=LIST  all (default), none, 0xNNNN, or comma-separated names from slices.txt.
  --skip-web   Reuse the selected web build without rebuilding the Nuxt SPA.
  --force-web  Rebuild the selected web UI even if the input hash is unchanged.
  --tauri      Build only the Tauri desktop shell (dist/carrel-desktop-v<version>-linux-<arch>-<mask>).
  --all        Build both the headless server (carrel-rs) and Tauri desktop shell (carrel-tauri).
  -h, --help   Show this help message.
EOF
}

for arg in "$@"; do
    case "$arg" in
        --slices=*) export CARREL_SLICES="${arg#*=}" ;;
        --skip-web) skip_web=1 ;;
        --force-web) force_web=1 ;;
        --tauri)
            if [[ "$selected_target" -eq 0 ]]; then
                build_headless=0
                selected_target=1
            fi
            build_tauri=1
            ;;
        --all)
            build_headless=1
            build_tauri=1
            selected_target=1
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "ERROR: unknown argument: $arg" >&2
            usage >&2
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
    local files=("$root/slices.txt")
    for rel in package.json nuxt.config.ts tsconfig.json; do
        [[ -f "$web_root/$rel" ]] && files+=("$web_root/$rel")
    done
    shopt -s nullglob
    for f in "$web_root"/bun.lock*; do
        [[ -f "$f" ]] && files+=("$f")
    done
    shopt -u nullglob
    for dir in alera app public pwa scripts; do
        if [[ -d "$web_root/$dir" ]]; then
            while IFS= read -r f; do
                files+=("$f")
            done < <(find "$web_root/$dir" -type f -not -path "$web_root/public/alera/*")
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

variant="$(bun "$root/scripts/slices.ts")"
read -r mask features web_path <<< "$variant"
dist_web="$web_root/$web_path"
stamp="$dist_web/.build-stamp"
hash="$mask-$(get_web_stamp)"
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
cargo_pkgs=()
if [[ "$build_headless" -eq 1 ]]; then
    cargo_pkgs+=(-p carrel-rs)
fi
if [[ "$build_tauri" -eq 1 ]]; then
    cargo_pkgs+=(-p carrel-tauri)
fi

echo "Building release target(s): ${cargo_pkgs[*]}"
feature_args=(--no-default-features)
if [[ $features != "-" ]]; then feature_args+=(--features "$features"); fi
cargo build --release "${cargo_pkgs[@]}" "${feature_args[@]}"

case "$(uname -m)" in
    x86_64|amd64) arch="amd64" ;;
    aarch64|arm64) arch="arm64" ;;
    *) arch="$(uname -m)" ;;
esac

dist_dir="$root/dist"
mkdir -p "$dist_dir"

copy_bin() {
    local bin_name="$1"
    local out_name="$2"
    local built="$root/target/release/$bin_name"
    if [[ ! -f "$built" ]]; then
        echo "ERROR: Release binary not found at $built" >&2
        exit 1
    fi
    local out_path="$dist_dir/$out_name"
    cp -f "$built" "$out_path"
    chmod +x "$out_path"
    local size_mb
    size_mb="$(awk -v bytes="$(stat -c%s "$out_path")" 'BEGIN { printf "%.2f", bytes / 1048576 }')"
    echo "Built $out_path ($size_mb MB)"
}

version="$(awk -F'"' '/^version = "/ { print $2; exit }' "$root/Cargo.toml")"
if [[ -z "$version" ]]; then
    echo "ERROR: could not read version from $root/Cargo.toml" >&2
    exit 1
fi

if [[ "$build_headless" -eq 1 ]]; then
    copy_bin "carrel-rs" "carrel-v${version}-linux-${arch}-${mask}"
fi
if [[ "$build_tauri" -eq 1 ]]; then
    copy_bin "carrel-tauri" "carrel-desktop-v${version}-linux-${arch}-${mask}"
fi
