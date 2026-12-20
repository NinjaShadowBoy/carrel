---
name: tauri-desktop-shell
description: "Tauri 2.13 desktop shell in src-tauri: workspace layout, shared src/server.rs boot, loopback-window rationale, CARREL_LIBRARY, Linux WebKitGTK build needs, verified commands."
metadata:
  type: decision
  status: active
  updated: 2026-12-20
---

# Tauri desktop shell (migration)

Date: 2026-12-19 (updated 2026-12-20). Scope: `_carrel-rs`.

- Layout: Cargo workspace. Root package is the unchanged headless Carrel crate; `src-tauri/` is the Tauri 2.13 desktop shell (`tauri 2.13`, `tauri-build 2.8`, `wry`/WebKitGTK on Linux).
- Shared boot: `carrel_rs::server::start(StartOptions)` in `src/server.rs` owns instance locks, listener bind, startup recovery, router assembly, LAN controller, and `ServerHandle::shutdown()`. `carrel-rs serve` and the Tauri shell both call it - never duplicate this logic.
- Desktop window loads `http://127.0.0.1:<ephemeral-port>/` (`StartOptions { port: 0, open_browser: false }`). Staying on the loopback origin keeps `api_headers` Host/Origin checks, cookies, and SSE working; do not move the SPA to Tauri's asset protocol and call the API cross-origin without revisiting `src/api/mod.rs`, `docs/api.md`, and CORS.
- Window sizing (`src-tauri/src/main.rs`): initial `inner_size(1280.0, 860.0)`, `min_inner_size(320.0, 480.0)`, explicit `resizable(true)` so the desktop window can shrink down to WCAG 320px reflow and mobile phone widths (360×640, 375×667, 390×844).
- `CARREL_LIBRARY=<DIR>` selects the library; otherwise the most recent library is used, matching `serve`.
- Linux build prerequisite: `libwebkit2gtk-4.1-dev`, `pkg-config`, `build-essential`, `libsoup-3.0-dev`, `libjavascriptcoregtk-4.1-dev`. On the local host (no sudo), the extracted sysroot lives persistently at `~/.local/share/carrel-tauri-sysroot` (copied from ephemeral `/tmp/tauri-sysroot` with all 163 `.pc` file prefixes rewritten):
  - `~/.local/share/carrel-tauri-sysroot/bin/pkg-config` wraps `usr/bin/pkgconf` with `LD_LIBRARY_PATH` scoped only to that invocation (for `libpkgconf.so.7`) and appends the sysroot `pkgconfig` dirs to `PKG_CONFIG_PATH`.
  - `~/.local/bin/pkg-config` symlinks to that wrapper so shells and `scripts/check.sh` detect `webkit2gtk-4.1`.
  - `~/.cargo/config.toml` sets `[env]` `PKG_CONFIG` and `PKG_CONFIG_PATH` (user-home only, never committed to repo) so `cargo build --release -p carrel-tauri` works with zero extra flags from any shell. Remove those three paths once system `pkg-config` and `libwebkit2gtk-4.1-dev` are installed.
- Verified:
  - `cargo build --release -p carrel-tauri` in a clean `env -i` fresh `bash -lc` shell (exit 0, 28 MB binary, `ldd` shows 124 runtime libs resolved from system paths with zero sysroot/`/tmp` or `not found` entries).
  - `cargo check -p carrel-tauri`, `cargo clippy -p carrel-tauri --all-targets -- -D warnings`, `scripts/check.sh` `pkg-config --exists webkit2gtk-4.1` detection, and headless smoke run (temp `XDG_CONFIG_HOME`, no display).
