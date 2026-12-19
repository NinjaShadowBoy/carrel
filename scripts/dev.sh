#!/usr/bin/env bash
# Full-stack dev server with hot reload for both Rust backend (compile-then-swap)
# and Nuxt 4 frontend (Vite HMR).
#
# Usage:
#   scripts/dev.sh [options]
#
# Options:
#   --library <DIR>    Library folder to open (default: parent dir if carrel.json exists)
#   --no-library       Start without opening a library (skips recent_libraries fallback)
#   --api-port <PORT>  Backend API port (default: 4517, env: CARREL_API_PORT)
#   --web-port <PORT>  Frontend dev server port (default: 5173, env: CARREL_WEB_PORT)
#   --replace          Stop stale Carrel/this-repo Nuxt processes holding those ports/lock
#   --open             Open the HMR UI URL in the default browser once ready
#   --lan              Enable the optional paired-device LAN listener on the backend
#   --no-watch         Disable Rust file watching (manual rebuild with 'r' still works)
#   -h, --help         Show this help
# --- end usage ---
set -euo pipefail
set +m

if [[ "${BASH_SOURCE[0]:-}" == "" ]]; then
    echo "[dev] ERROR: run this script directly (./scripts/dev.sh), not via stdin" >&2
    exit 1
fi
if [[ "${BASH_SOURCE[0]}" != "$0" ]]; then
    echo "[dev] ERROR: run ./scripts/dev.sh instead of sourcing it" >&2
    return 1 2>/dev/null || exit 1
fi

ORIG_PWD="$PWD"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$script_dir/.." && pwd)"
web_root="$root/web"

# Ensure user-local toolchains are discoverable even from minimal shells.
export PATH="${HOME:+$HOME/.cargo/bin:$HOME/.bun/bin:}$PATH"
export NUXT_TELEMETRY_DISABLED="${NUXT_TELEMETRY_DISABLED:-1}"
export RUST_LOG="${RUST_LOG:-info,carrel_rs=debug}"

# ---------------------------------------------------------------------------
# Color / logging helpers (respect NO_COLOR and non-TTY stdout)
# ---------------------------------------------------------------------------
USE_COLOR=0
if [[ -t 1 && -z "${NO_COLOR:-}" ]]; then
    USE_COLOR=1
fi

if [[ "$USE_COLOR" -eq 1 ]]; then
    C_RESET=$'\033[0m'
    C_BOLD=$'\033[1m'
    C_DIM=$'\033[2m'
    C_RED=$'\033[31m'
    C_GREEN=$'\033[32m'
    C_YELLOW=$'\033[33m'
    C_CYAN=$'\033[36m'
    C_MAGENTA=$'\033[35m'
else
    C_RESET='' C_BOLD='' C_DIM='' C_RED='' C_GREEN='' C_YELLOW='' C_CYAN='' C_MAGENTA=''
fi

TAG_DEV="${C_BOLD}[dev]${C_RESET}"
TAG_API="${C_CYAN}[api]${C_RESET}"
TAG_WEB="${C_MAGENTA}[web]${C_RESET}"

log_dev()  { printf '%s %s\n' "$TAG_DEV" "$*"; }
log_ok()   { printf '%s %s%s%s\n' "$TAG_DEV" "$C_GREEN" "$*" "$C_RESET"; }
log_warn() { printf '%s %sWARN:%s %s\n' "$TAG_DEV" "$C_YELLOW" "$C_RESET" "$*" >&2; }
log_err()  { printf '%s %sERROR:%s %s\n' "$TAG_DEV" "$C_RED" "$C_RESET" "$*" >&2; }

prefix_stream() {
    local tag="$1"
    local line
    while IFS= read -r line || [[ -n "$line" ]]; do
        printf '%s %s\n' "$tag" "$line"
    done
}

# ---------------------------------------------------------------------------
# CLI parsing
# ---------------------------------------------------------------------------
usage() {
    sed -n '/^# --- end usage ---/q;2,$p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

library=""
library_explicit=0
no_library=0
api_port="${CARREL_API_PORT:-4517}"
web_port="${CARREL_WEB_PORT:-5173}"
replace_stale=0
open_browser=0
enable_lan=0
watch_rust=1

resolve_path_from_orig() {
    local raw="$1"
    if [[ "$raw" == /* ]]; then
        printf '%s' "$raw"
    else
        printf '%s/%s' "$ORIG_PWD" "$raw"
    fi
}

require_value() {
    local flag="$1"
    local count="$2"
    if [[ "$count" -lt 2 ]]; then
        log_err "missing value for $flag"
        usage >&2
        exit 1
    fi
}

validate_port() {
    local name="$1"
    local val="$2"
    if [[ ! "$val" =~ ^[1-9][0-9]{0,4}$ ]] || (( 10#$val < 1 || 10#$val > 65535 )); then
        log_err "invalid $name '$val' (expected a decimal integer between 1 and 65535)"
        exit 1
    fi
    PORT_PARSED=$((10#$val))
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --library)
            require_value "$1" "$#"
            library="$2"
            library_explicit=1
            shift 2
            ;;
        --library=*)
            library="${1#*=}"
            library_explicit=1
            shift
            ;;
        --no-library)
            no_library=1
            shift
            ;;
        --api-port)
            require_value "$1" "$#"
            api_port="$2"
            shift 2
            ;;
        --api-port=*)
            api_port="${1#*=}"
            shift
            ;;
        --web-port)
            require_value "$1" "$#"
            web_port="$2"
            shift 2
            ;;
        --web-port=*)
            web_port="${1#*=}"
            shift
            ;;
        --replace)
            replace_stale=1
            shift
            ;;
        --open)
            open_browser=1
            shift
            ;;
        --lan)
            enable_lan=1
            shift
            ;;
        --no-watch)
            watch_rust=0
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            log_err "unknown argument: $1"
            usage >&2
            exit 1
            ;;
    esac
done

if [[ "$no_library" -eq 1 && "$library_explicit" -eq 1 ]]; then
    log_err "cannot combine --library and --no-library"
    exit 1
fi

validate_port "--api-port" "$api_port"
api_port="$PORT_PARSED"
validate_port "--web-port" "$web_port"
web_port="$PORT_PARSED"
if [[ "$api_port" -eq "$web_port" ]]; then
    log_err "--api-port and --web-port cannot both be $api_port"
    exit 1
fi

# Resolve library before changing directories so relative paths match caller cwd.
if [[ "$library_explicit" -eq 1 ]]; then
    if [[ -z "$library" ]]; then
        log_err "--library path cannot be empty"
        exit 1
    fi
    library="$(resolve_path_from_orig "$library")"
    if [[ ! -d "$library" ]]; then
        log_err "library directory does not exist: $library"
        exit 1
    fi
    if ! library="$(cd "$library" && pwd)"; then
        log_err "cannot access library directory (check permissions): $library"
        exit 1
    fi
elif [[ "$no_library" -eq 0 ]]; then
    parent_dir="$(dirname "$root")"
    if [[ -f "$parent_dir/carrel.json" ]]; then
        library="$parent_dir"
    fi
fi

cd "$root"

# ---------------------------------------------------------------------------
# Pre-flight checks
# ---------------------------------------------------------------------------
if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
    log_warn "running as root — build artifacts in target/ and web/node_modules/ may become root-owned"
fi

missing_tools=()
for cmd in cargo bun python3 curl; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        missing_tools+=("$cmd")
    fi
done
if [[ ${#missing_tools[@]} -gt 0 ]]; then
    log_err "missing required tools: ${missing_tools[*]}"
    log_dev "hint: install Rust (https://rustup.rs), Bun (https://bun.sh), python3, and curl"
    exit 1
fi

# Resolve Cargo target directory (respects CARGO_TARGET_DIR and .cargo/config.toml).
resolve_api_bin() {
    local target_dir=""
    if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
        target_dir="$CARGO_TARGET_DIR"
    else
        target_dir="$(cargo metadata --no-deps --format-version=1 2>/dev/null \
            | python3 -c 'import json,sys; print(json.load(sys.stdin).get("target_directory",""))' 2>/dev/null || true)"
    fi
    if [[ -z "$target_dir" ]]; then
        target_dir="$root/target"
    fi
    printf '%s/debug/carrel-rs' "$target_dir"
}

API_BIN="$(resolve_api_bin)"

HAS_SETSID=0
if command -v setsid >/dev/null 2>&1; then
    HAS_SETSID=1
fi

# Always use `exec` so `$!` is the actual session/PGID leader (never a wrapper subshell).
spawn_group() {
    if [[ "$HAS_SETSID" -eq 1 ]]; then
        exec setsid "$@"
    else
        exec "$@"
    fi
}

kill_tree() {
    local pid="$1"
    local label="${2:-process}"
    [[ -z "$pid" ]] && return 0
    if ! kill -0 "$pid" 2>/dev/null; then
        wait "$pid" 2>/dev/null || true
        return 0
    fi

    if [[ "$HAS_SETSID" -eq 1 ]]; then
        kill -TERM -- "-$pid" 2>/dev/null || kill -TERM "$pid" 2>/dev/null || true
    else
        kill -TERM "$pid" 2>/dev/null || true
    fi

    local waited=0
    while kill -0 "$pid" 2>/dev/null && (( waited < 50 )); do
        sleep 0.1
        waited=$((waited + 1))
    done

    if kill -0 "$pid" 2>/dev/null; then
        log_warn "$label (PID $pid) did not exit after 5s; sending SIGKILL"
        if [[ "$HAS_SETSID" -eq 1 ]]; then
            kill -KILL -- "-$pid" 2>/dev/null || kill -KILL "$pid" 2>/dev/null || true
        else
            kill -KILL "$pid" 2>/dev/null || true
        fi
    fi
    wait "$pid" 2>/dev/null || true
}

ensure_web_deps() {
    # Catches fresh clones and copied Windows .exe shims.
    if [[ ! -x "$web_root/node_modules/.bin/nuxt" ]]; then
        log_dev "web dependencies missing or non-executable; running bun install --frozen-lockfile..."
        (
            cd "$web_root"
            CI=1 NUXT_TELEMETRY_DISABLED=1 bun install --frozen-lockfile
        )
    elif [[ -f "$web_root/bun.lock" && "$web_root/bun.lock" -nt "$web_root/node_modules/.bin/nuxt" ]]; then
        log_warn "web/bun.lock is newer than node_modules; run 'bun --cwd=web install --frozen-lockfile' if imports fail"
    fi
}

ensure_web_dist() {
    # build.rs requires web/dist/index.html even during Nuxt HMR dev mode.
    # Use `generate` (not `build`) so check-bundle.ts does not block WIP refactors.
    if [[ ! -f "$web_root/dist/index.html" ]]; then
        log_dev "web/dist/index.html is missing (required by build.rs); running bun run generate..."
        (
            cd "$web_root"
            CI=1 NUXT_TELEMETRY_DISABLED=1 bun run generate
        )
    fi
}

ensure_web_deps
ensure_web_dist

# ---------------------------------------------------------------------------
# Conflict detection: library lock & ports (strict matching; never kill unrelated apps)
# ---------------------------------------------------------------------------
is_tty=0
if [[ -t 0 && -t 1 && -r /dev/tty ]]; then
    is_tty=1
fi

confirm_action() {
    local prompt="$1"
    if [[ "$replace_stale" -eq 1 ]]; then
        return 0
    fi
    if [[ "$is_tty" -eq 0 ]]; then
        return 1
    fi
    local ans=""
    printf '%s %s [y/N] ' "$TAG_DEV" "$prompt"
    IFS= read -r ans < /dev/tty || true
    [[ "$ans" =~ ^[Yy]([Ee][Ss])?$ ]]
}

read_proc_cmdline() {
    local pid="$1"
    tr '\0' ' ' < "/proc/$pid/cmdline" 2>/dev/null | sed 's/[[:space:]]*$//' || true
}

is_carrel_pid() {
    local pid="$1"
    local exe=""
    exe="$(readlink -f "/proc/$pid/exe" 2>/dev/null || true)"
    local base="${exe##*/}"
    base="${base% (deleted)}"
    [[ "$base" == "carrel-rs" || "$base" == carrel-linux-* || "$base" == "carrel" ]]
}

is_this_web_pid() {
    local pid="$1"
    local cwd="" cmd=""
    cwd="$(readlink -f "/proc/$pid/cwd" 2>/dev/null || true)"
    cmd="$(read_proc_cmdline "$pid")"
    local is_js_server=0
    [[ "$cmd" == *nuxt* || "$cmd" == *vite* || "$cmd" == *bun* ]] && is_js_server=1
    [[ "$is_js_server" -eq 1 ]] || return 1
    # Only match servers belonging to this repo's web/ directory.
    [[ "$cwd" == "$web_root" || "$cwd" == "$web_root/"* || "$cmd" == *"$web_root"* ]]
}

probe_library_lock() {
    local lib="$1"
    python3 - "$lib" <<'PY'
import fcntl, json, os, sys
lib = sys.argv[1]
lock_path = os.path.join(lib, ".carrel.lock")
inst_path = os.path.join(lib, ".carrel.instance.json")
if not os.path.exists(lock_path):
    sys.exit(0)
try:
    f = open(lock_path, "r+")
except OSError as exc:
    print(f"ERROR|||{exc}")
    sys.exit(0)
try:
    fcntl.flock(f.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
    fcntl.flock(f.fileno(), fcntl.LOCK_UN)
    sys.exit(0)
except BlockingIOError:
    meta = {}
    if os.path.exists(inst_path):
        try:
            with open(inst_path, "r") as mf:
                meta = json.load(mf)
        except Exception:
            meta = {}
    print(f"LOCKED|{meta.get('pid', '')}|{meta.get('port', '')}|{meta.get('url', '')}")
finally:
    f.close()
PY
}

check_library_lock() {
    [[ -z "$library" ]] && return 0
    local info
    info="$(probe_library_lock "$library")"
    [[ -z "$info" ]] && return 0

    local status pid port url
    IFS='|' read -r status pid port url <<< "$info"
    if [[ "$status" == "ERROR" ]]; then
        log_err "cannot open library lock in $library: $url"
        exit 1
    fi

    local desc="another Carrel instance"
    [[ -n "$pid" ]] && desc="PID $pid"
    [[ -n "$url" ]] && desc="$desc at $url"

    if [[ -n "$pid" ]] && is_carrel_pid "$pid"; then
        log_warn "library lock is held by $desc ($library)"
        if confirm_action "Stop Carrel PID $pid and take over?"; then
            kill -TERM "$pid" 2>/dev/null || true
            local waited=0
            while [[ -n "$(probe_library_lock "$library")" ]] && (( waited < 50 )); do
                sleep 0.1
                waited=$((waited + 1))
            done
            if [[ -n "$(probe_library_lock "$library")" ]]; then
                kill -KILL "$pid" 2>/dev/null || true
                local kw=0
                while [[ -n "$(probe_library_lock "$library")" ]] && (( kw < 20 )); do
                    sleep 0.1
                    kw=$((kw + 1))
                done
            fi
            if [[ -n "$(probe_library_lock "$library")" ]]; then
                log_err "library lock in $library is still held after stopping PID $pid"
                exit 1
            fi
            return 0
        fi
        log_err "stop PID $pid first, re-run with --replace, or pass --no-library"
        exit 1
    fi

    log_err "library $library is locked by $desc"
    log_dev "hint: stop that Carrel instance or pass --no-library / --library <other>"
    exit 1
}

port_in_use_v4() {
    local port="$1"
    python3 - "$port" <<'PY'
import socket, sys
s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
s.settimeout(0.3)
try:
    s.connect(("127.0.0.1", int(sys.argv[1])))
    sys.exit(0)
except OSError:
    sys.exit(1)
finally:
    s.close()
PY
}

port_in_use_v6() {
    local port="$1"
    python3 - "$port" <<'PY'
import socket, sys
if not socket.has_ipv6:
    sys.exit(1)
s = socket.socket(socket.AF_INET6, socket.SOCK_STREAM)
s.settimeout(0.3)
try:
    s.connect(("::1", int(sys.argv[1])))
    sys.exit(0)
except OSError:
    sys.exit(1)
finally:
    s.close()
PY
}

find_port_pids() {
    local port="$1"
    if command -v lsof >/dev/null 2>&1; then
        lsof -nP -iTCP:"$port" -sTCP:LISTEN -t 2>/dev/null | sort -u || true
        return
    fi
    if command -v ss >/dev/null 2>&1; then
        ss -ltnp "sport = :$port" 2>/dev/null | grep -oE 'pid=[0-9]+' | cut -d= -f2 | sort -u || true
        return
    fi
}

check_port_conflict() {
    local port="$1"
    local role="$2"
    local flag="$3"

    if ! port_in_use_v4 "$port"; then
        if port_in_use_v6 "$port"; then
            log_warn "port $port ($role) has an IPv6 [::1] listener; dev.sh binds 127.0.0.1 so open http://127.0.0.1:$port/ (not localhost if it resolves to ::1)"
        fi
        return 0
    fi

    local pids=()
    while IFS= read -r p; do
        [[ -n "$p" ]] && pids+=("$p")
    done < <(find_port_pids "$port")

    if [[ ${#pids[@]} -eq 0 ]]; then
        log_err "port $port ($role) is already in use by another process"
        log_dev "hint: stop it or pass $flag <other-port>"
        exit 1
    fi

    local can_replace=1
    local summary=""
    for p in "${pids[@]}"; do
        local cmdline
        cmdline="$(read_proc_cmdline "$p")"
        summary="${summary}PID $p (${cmdline:-unknown}); "
        if [[ "$role" == "api" ]]; then
            is_carrel_pid "$p" || can_replace=0
        else
            is_this_web_pid "$p" || can_replace=0
        fi
    done

    log_warn "port $port ($role) is already in use: ${summary%; }"
    if [[ "$can_replace" -eq 1 ]]; then
        if confirm_action "Stop stale $role process(es) on port $port?"; then
            for p in "${pids[@]}"; do
                kill -TERM "$p" 2>/dev/null || true
            done
            local waited=0
            while port_in_use_v4 "$port" && (( waited < 50 )); do
                sleep 0.1
                waited=$((waited + 1))
            done
            if port_in_use_v4 "$port"; then
                for p in "${pids[@]}"; do
                    kill -KILL "$p" 2>/dev/null || true
                done
                sleep 0.2
            fi
            if port_in_use_v4 "$port"; then
                log_err "port $port is still in use after stopping stale process(es)"
                exit 1
            fi
            return 0
        fi
        log_err "stop the existing $role server, pass --replace, or choose another port with $flag <other-port>"
        exit 1
    fi

    log_err "refusing to kill unrelated process on port $port"
    log_dev "hint: choose another port with $flag <other-port>"
    exit 1
}

check_library_lock
check_port_conflict "$api_port" "api" "--api-port"
check_port_conflict "$web_port" "web" "--web-port"

# ---------------------------------------------------------------------------
# Runtime state & clean shutdown (register trap immediately after mktemp)
# ---------------------------------------------------------------------------
BUILD_PID=""
BUILD_STARTED_AT=0
REBUILD_PENDING=0
API_PID=""
WEB_PID=""
WATCHER_PID=""
KEY_PID=""
CLEANING_UP=0
WEB_CRASH_TIMES=()
SAVED_STTY=""
BROWSER_OPENED=0
runtime_dir=""
ctrl_fifo=""
BUILD_RESULT_FILE=""

cleanup() {
    local code=$?
    if [[ "$CLEANING_UP" -eq 1 ]]; then
        return
    fi
    CLEANING_UP=1
    trap - EXIT INT TERM HUP

    [[ "$is_tty" -eq 1 ]] && printf '\n'
    log_dev "shutting down..."

    if [[ -n "$KEY_PID" ]]; then
        kill "$KEY_PID" 2>/dev/null || true
        wait "$KEY_PID" 2>/dev/null || true
    fi
    if [[ -n "$SAVED_STTY" ]]; then
        stty "$SAVED_STTY" 2>/dev/null || true
    fi
    if [[ -n "$WATCHER_PID" ]]; then
        kill_tree "$WATCHER_PID" "watcher"
    fi
    if [[ -n "$BUILD_PID" ]]; then
        kill_tree "$BUILD_PID" "cargo build"
    fi
    # Stop web before API so proxied SSE streams drop immediately.
    if [[ -n "$WEB_PID" ]]; then
        kill_tree "$WEB_PID" "web dev server"
    fi
    if [[ -n "$API_PID" ]]; then
        kill_tree "$API_PID" "api server"
    fi

    exec 3>&- 2>/dev/null || true
    [[ -n "$runtime_dir" ]] && rm -rf "$runtime_dir"
    # Tiny pause so piped prefix_stream readers flush final lines before prompt returns.
    sleep 0.05
    log_ok "stopped cleanly"
    exit "$code"
}

trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

runtime_dir="$(mktemp -d "${TMPDIR:-/tmp}/carrel-dev.XXXXXX")"
ctrl_fifo="$runtime_dir/ctrl.fifo"
BUILD_RESULT_FILE="$runtime_dir/build.rc"
mkfifo "$ctrl_fifo"
exec 3<>"$ctrl_fifo"

if [[ "$is_tty" -eq 1 ]]; then
    SAVED_STTY="$(stty -g 2>/dev/null || true)"
fi

# ---------------------------------------------------------------------------
# Backend build & lifecycle helpers
# ---------------------------------------------------------------------------
wait_for_http() {
    local url="$1"
    local pid="$2"
    local timeout_s="$3"
    local expect_text="${4:-}"
    local deadline=$(( $(date +%s) + timeout_s ))
    while (( $(date +%s) < deadline )); do
        if [[ -n "$pid" ]] && ! kill -0 "$pid" 2>/dev/null; then
            return 1
        fi
        local body=""
        if body="$(curl -sf --noproxy '*' --max-time 1 "$url" 2>/dev/null)"; then
            if [[ -z "$expect_text" || "$body" == *"$expect_text"* ]]; then
                return 0
            fi
        fi
        sleep 0.2
    done
    return 1
}

verify_api_instance() {
    [[ -z "$library" ]] && return 0
    local inst="$library/.carrel.instance.json"
    [[ -f "$inst" ]] || return 0
    python3 - "$inst" "$API_PID" "$api_port" <<'PY'
import json, sys
path, want_pid, want_port = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
try:
    with open(path, "r") as f:
        meta = json.load(f)
except Exception:
    sys.exit(0)
got_pid = meta.get("pid")
got_port = meta.get("port")
if got_pid == want_pid and got_port == want_port:
    sys.exit(0)
print(f"instance mismatch: expected PID {want_pid} port {want_port}, got PID {got_pid} port {got_port}")
sys.exit(1)
PY
}

open_ui_browser() {
    local url="http://127.0.0.1:$web_port/"
    if [[ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]]; then
        log_dev "open $url in your browser (no display detected)"
        return
    fi
    if command -v xdg-open >/dev/null 2>&1; then
        (xdg-open "$url" >/dev/null 2>&1 &)
        log_dev "opened $url"
    else
        log_dev "open $url in your browser (xdg-open not found)"
    fi
}

start_api() {
    if [[ ! -x "$API_BIN" ]]; then
        log_err "expected binary not found at $API_BIN"
        return 1
    fi

    local args=(serve --port "$api_port" --no-browser)
    if [[ "$no_library" -eq 1 ]]; then
        args+=(--no-library)
    elif [[ -n "$library" ]]; then
        args+=(--library "$library")
    fi
    if [[ "$enable_lan" -eq 1 ]]; then
        args+=(--lan)
    fi

    if port_in_use_v4 "$api_port"; then
        log_err "port $api_port became occupied before launching backend; aborting to avoid proxy mismatch"
        return 1
    fi

    spawn_group "$API_BIN" "${args[@]}" < /dev/null 3>&- > >(prefix_stream "$TAG_API") 2>&1 &
    API_PID=$!

    if wait_for_http "http://127.0.0.1:$api_port/" "$API_PID" 25 "<title>Carrel</title>"; then
        local mismatch=""
        if ! mismatch="$(verify_api_instance)"; then
            log_err "backend hit a port/lock race ($mismatch)"
            kill_tree "$API_PID" "api server"
            API_PID=""
            return 1
        fi
        return 0
    fi

    if ! kill -0 "$API_PID" 2>/dev/null; then
        log_err "backend exited before answering on http://127.0.0.1:$api_port/"
    else
        log_err "backend did not respond on http://127.0.0.1:$api_port/ within 25s (possible port or library lock conflict)"
    fi
    kill_tree "$API_PID" "api server"
    API_PID=""
    return 1
}

start_api_build() {
    local reason="$1"
    if [[ -n "$BUILD_PID" ]]; then
        REBUILD_PENDING=1
        log_dev "build already running; queued rebuild ($reason)"
        return 0
    fi

    rm -f "$BUILD_RESULT_FILE"
    BUILD_STARTED_AT=$(date +%s)
    REBUILD_PENDING=0
    log_dev "building Rust backend ($reason)..."

    local color_flag=()
    if [[ "$USE_COLOR" -eq 1 ]]; then
        color_flag=(CARGO_TERM_COLOR=always)
    fi

    spawn_group env "${color_flag[@]+"${color_flag[@]}"}" bash -c '
        set -o pipefail
        res_file="$1"
        web_root="$2"
        if [[ ! -f "$web_root/dist/index.html" ]]; then
            echo "web/dist/index.html is missing (required by build.rs); running bun run generate..."
            if ! (cd "$web_root" && CI=1 NUXT_TELEMETRY_DISABLED=1 bun run generate); then
                printf "1" > "$res_file"
                exit 1
            fi
        fi
        cargo build
        rc=$?
        printf "%d" "$rc" > "$res_file"
        exit "$rc"
    ' _ "$BUILD_RESULT_FILE" "$web_root" < /dev/null 3>&- > >(prefix_stream "$TAG_API") 2>&1 &
    BUILD_PID=$!
}

finish_api_build() {
    local rc=""
    wait "$BUILD_PID" 2>/dev/null || true
    BUILD_PID=""
    if [[ -f "$BUILD_RESULT_FILE" ]]; then
        rc="$(cat "$BUILD_RESULT_FILE" 2>/dev/null || true)"
    fi
    local elapsed=$(( $(date +%s) - BUILD_STARTED_AT ))

    if [[ ! "$rc" =~ ^[0-9]+$ || "$rc" -ne 0 ]]; then
        if [[ -n "$API_PID" ]] && kill -0 "$API_PID" 2>/dev/null; then
            log_warn "Rust build failed after ${elapsed}s — keeping previous backend running (fix & save to reload)"
        else
            log_warn "Rust build failed after ${elapsed}s — waiting for next change (or press 'r' to retry)"
        fi
        return 1
    fi

    # Re-resolve in case .cargo/config.toml target-dir changed mid-session.
    API_BIN="$(resolve_api_bin)"

    if [[ -n "$API_PID" ]]; then
        log_dev "build succeeded in ${elapsed}s — swapping backend..."
        kill_tree "$API_PID" "api server"
        API_PID=""
        local waited=0
        while port_in_use_v4 "$api_port" && (( waited < 30 )); do
            sleep 0.1
            waited=$((waited + 1))
        done
    fi

    if start_api; then
        log_ok "backend ready on http://127.0.0.1:$api_port/ (${elapsed}s)"
        return 0
    fi
    return 1
}

# ---------------------------------------------------------------------------
# Frontend dev server lifecycle
# ---------------------------------------------------------------------------
start_web() {
    if [[ -n "$WEB_PID" ]]; then
        kill_tree "$WEB_PID" "web dev server"
        WEB_PID=""
    fi

    local color_env=()
    if [[ "$USE_COLOR" -eq 1 ]]; then
        color_env=(FORCE_COLOR=1)
    fi

    spawn_group env \
        "${color_env[@]+"${color_env[@]}"}" \
        "CARREL_API=http://127.0.0.1:$api_port" \
        "NUXT_TELEMETRY_DISABLED=1" \
        bun --cwd="$web_root" run dev -- --no-tui --strictPort --no-takeover --host 127.0.0.1 --port "$web_port" \
        < /dev/null 3>&- > >(prefix_stream "$TAG_WEB") 2>&1 &
    WEB_PID=$!

    if wait_for_http "http://127.0.0.1:$web_port/" "$WEB_PID" 40 ""; then
        log_ok "frontend ready on http://127.0.0.1:$web_port/"
        return 0
    fi

    if ! kill -0 "$WEB_PID" 2>/dev/null; then
        wait "$WEB_PID" 2>/dev/null || true
        WEB_PID=""
        log_warn "frontend exited during startup (if imports failed, try 'bun --cwd=web install --frozen-lockfile')"
    else
        log_warn "frontend did not respond on http://127.0.0.1:$web_port/ within 40s (still watching logs)"
    fi
    return 1
}

# ---------------------------------------------------------------------------
# Banner
# ---------------------------------------------------------------------------
print_banner() {
    printf '\n'
    printf '%s %sCarrel full-stack dev server%s\n' "$TAG_DEV" "$C_BOLD" "$C_RESET"
    printf '%s   UI (HMR):  %shttp://127.0.0.1:%s/%s  %s<-- open this one%s\n' "$TAG_DEV" "$C_BOLD" "$web_port" "$C_RESET" "$C_DIM" "$C_RESET"
    printf '%s   API:       http://127.0.0.1:%s/\n' "$TAG_DEV" "$api_port"
    if [[ "$no_library" -eq 1 ]]; then
        printf '%s   Library:   %s(none — --no-library)%s\n' "$TAG_DEV" "$C_DIM" "$C_RESET"
    elif [[ -n "$library" ]]; then
        printf '%s   Library:   %s\n' "$TAG_DEV" "$library"
    else
        printf '%s   Library:   %s(Carrel recent_libraries fallback)%s\n' "$TAG_DEV" "$C_DIM" "$C_RESET"
    fi
    if [[ "$watch_rust" -eq 1 ]]; then
        printf '%s   Watch:     Rust (compile-then-swap) + Nuxt/Vite HMR\n' "$TAG_DEV"
    else
        printf '%s   Watch:     Nuxt/Vite HMR only (--no-watch)\n' "$TAG_DEV"
    fi
    if [[ "$is_tty" -eq 1 ]]; then
        printf '%s   Keys:      %sr%s rebuild API  ·  %sR%s restart web  ·  %so%s open browser  ·  %sc%s clear  ·  %sq%s quit\n' \
            "$TAG_DEV" "$C_BOLD" "$C_RESET" "$C_BOLD" "$C_RESET" "$C_BOLD" "$C_RESET" "$C_BOLD" "$C_RESET" "$C_BOLD" "$C_RESET"
    fi
    printf '\n'
}

# ---------------------------------------------------------------------------
# Rust file watcher (zero extra installs; debounced stat snapshot + ppid guard)
# ---------------------------------------------------------------------------
start_watcher() {
    [[ "$watch_rust" -eq 0 ]] && return 0
    spawn_group python3 - "$root" "$ctrl_fifo" "$$" 3>&- <<'PY' &
import errno, os, sys, time

root = sys.argv[1]
fifo = sys.argv[2]
parent_pid = int(sys.argv[3])

WATCH_DIRS = ["src", "agent", "docs"]
WATCH_FILES = ["Cargo.toml", "Cargo.lock", "build.rs", os.path.join(".cargo", "config.toml")]
SKIP_DIRS = {"archive", "target", ".git", "node_modules", "dist"}
SKIP_SUFFIXES = (".swp", ".swo", ".tmp", "~", ".bak", ".orig")

def snapshot():
    snap = {}
    for rel in WATCH_FILES:
        path = os.path.join(root, rel)
        try:
            st = os.stat(path)
            if os.path.isfile(path):
                snap[rel] = (st.st_mtime_ns, st.st_size)
        except OSError:
            pass
    for d in WATCH_DIRS:
        base = os.path.join(root, d)
        if not os.path.isdir(base):
            continue
        for cur, dirs, files in os.walk(base):
            dirs[:] = [x for x in dirs if x not in SKIP_DIRS and not x.startswith(".")]
            for f in files:
                if f.startswith(".") or f.startswith("#") or f.endswith(SKIP_SUFFIXES):
                    continue
                path = os.path.join(cur, f)
                rel = os.path.relpath(path, root)
                try:
                    st = os.stat(path)
                    snap[rel] = (st.st_mtime_ns, st.st_size)
                except OSError:
                    pass
    return snap

def first_diff(old, new):
    for k, v in new.items():
        if old.get(k) != v:
            return k
    for k in old:
        if k not in new:
            return k
    return None

last = snapshot()
pending_rel = None
last_change = 0.0
DEBOUNCE = 0.3
POLL = 0.4

while True:
    time.sleep(POLL)
    if os.getppid() != parent_pid:
        sys.exit(0)
    cur = snapshot()
    if cur != last:
        diff = first_diff(last, cur)
        last = cur
        if diff:
            pending_rel = diff.replace("\n", " ").replace("\r", " ")
            last_change = time.monotonic()
    elif pending_rel is not None and (time.monotonic() - last_change) >= DEBOUNCE:
        try:
            fd = os.open(fifo, os.O_WRONLY | os.O_NONBLOCK)
            try:
                os.write(fd, f"api_changed:{pending_rel}\n".encode("utf-8"))
                pending_rel = None
            finally:
                os.close(fd)
        except OSError as exc:
            if exc.errno in (errno.ENXIO, errno.EPIPE, errno.ENOENT):
                sys.exit(0)
            if exc.errno not in (errno.EAGAIN, errno.EWOULDBLOCK):
                pending_rel = None
PY
    WATCHER_PID=$!
}

# ---------------------------------------------------------------------------
# Interactive keyboard shortcuts (read from /dev/tty so async & doesn't get /dev/null)
# ---------------------------------------------------------------------------
start_key_reader() {
    [[ "$is_tty" -eq 0 ]] && return 0
    (
        while IFS= read -rsn1 key; do
            case "$key" in
                r) printf 'cmd:rebuild_api\n' >&3 ;;
                R) printf 'cmd:restart_web\n' >&3 ;;
                o) printf 'cmd:open\n' >&3 ;;
                c) printf 'cmd:clear\n' >&3 ;;
                q) printf 'cmd:quit\n' >&3; break ;;
                h|'?') printf 'cmd:help\n' >&3 ;;
            esac
        done < /dev/tty
    ) 2>/dev/null &
    KEY_PID=$!
}

# ---------------------------------------------------------------------------
# Initial startup: start watcher first so edits during cold compile aren't missed
# ---------------------------------------------------------------------------
print_banner
start_watcher
start_api_build "initial build"

while [[ -n "$BUILD_PID" ]]; do
    if ! kill -0 "$BUILD_PID" 2>/dev/null; then
        finish_api_build || true
        break
    fi
    sleep 0.15
done

if [[ -z "$API_PID" ]]; then
    log_warn "starting frontend anyway — fix the Rust error and save to bring the backend online"
fi

start_web || true

if [[ "$open_browser" -eq 1 && "$BROWSER_OPENED" -eq 0 ]]; then
    BROWSER_OPENED=1
    open_ui_browser
fi

start_key_reader

# ---------------------------------------------------------------------------
handle_web_crash() {
    local now recent=() t
    now=$(date +%s)
    for t in "${WEB_CRASH_TIMES[@]+"${WEB_CRASH_TIMES[@]}"}"; do
        (( now - t < 15 )) && recent+=("$t")
    done
    recent+=("$now")
    WEB_CRASH_TIMES=("${recent[@]}")
    if (( ${#WEB_CRASH_TIMES[@]} >= 3 )); then
        log_err "frontend crashed 3 times in 15s — stopping dev server to avoid a spin loop"
        exit 1
    fi
    log_warn "frontend exited unexpectedly; restarting..."
    if ! start_web; then
        # Count immediate startup failures too so we don't silently stay down or loop.
        [[ -z "$WEB_PID" ]] && handle_web_crash
    fi
}

# Main supervisor loop
# ---------------------------------------------------------------------------
api_crash_notified=0
while true; do
    # 1. Check finished Rust build and swap cleanly.
    if [[ -n "$BUILD_PID" ]] && ! kill -0 "$BUILD_PID" 2>/dev/null; then
        finish_api_build || true
        api_crash_notified=0
        if [[ "$REBUILD_PENDING" -eq 1 ]]; then
            start_api_build "queued changes"
        fi
    fi

    # 2. Notice unexpected backend runtime crashes (stay alive for hot-reload fix).
    if [[ -n "$API_PID" ]] && ! kill -0 "$API_PID" 2>/dev/null; then
        wait "$API_PID" 2>/dev/null || true
        API_PID=""
        if [[ "$api_crash_notified" -eq 0 && -z "$BUILD_PID" ]]; then
            api_crash_notified=1
            log_warn "backend exited unexpectedly — waiting for next change (or press 'r' to rebuild & restart)"
        fi
    fi

    # 3. Auto-restart frontend once if it crashes, with rapid-crash loop guard.
    if [[ -n "$WEB_PID" ]] && ! kill -0 "$WEB_PID" 2>/dev/null; then
        wait "$WEB_PID" 2>/dev/null || true
        WEB_PID=""
        handle_web_crash
    fi

    # 4. Wait briefly for a watcher event or hotkey.
    event=""
    if IFS= read -r -t 0.4 event <&3; then
        case "$event" in
            api_changed:*)
                rel="${event#api_changed:}"
                start_api_build "$rel"
                ;;
            cmd:rebuild_api)
                start_api_build "manual trigger"
                ;;
            cmd:restart_web)
                log_dev "restarting frontend..."
                WEB_CRASH_TIMES=()
                start_web || true
                ;;
            cmd:open)
                open_ui_browser
                ;;
            cmd:clear)
                [[ "$is_tty" -eq 1 ]] && clear
                print_banner
                ;;
            cmd:help)
                print_banner
                ;;
            cmd:quit)
                exit 0
                ;;
        esac
    fi
done
