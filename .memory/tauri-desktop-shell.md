---
name: tauri-desktop-shell
description: "Tauri 2.13 desktop shell in src-tauri: workspace layout, shared src/server.rs boot, loopback-window rationale, CARREL_LIBRARY, Linux WebKitGTK build needs, verified commands."
metadata:
  type: decision
  status: active
  updated: 2026-12-19
---

# Tauri desktop shell (migration)

Date: 2026-12-19. Scope: `_carrel-rs`.

- Layout: Cargo workspace. Root package is the unchanged headless Carrel crate; `src-tauri/` is the Tauri 2.13 desktop shell (`tauri 2.13`, `tauri-build 2.8`, `wry`/WebKitGTK on Linux).
- Shared boot: `carrel_rs::server::start(StartOptions)` in `src/server.rs` owns instance locks, listener bind, startup recovery, router assembly, LAN controller, and `ServerHandle::shutdown()`. `carrel-rs serve` and the Tauri shell both call it - never duplicate this logic.
- Desktop window loads `http://127.0.0.1:<ephemeral-port>/` (`StartOptions { port: 0, open_browser: false }`). Staying on the loopback origin keeps `api_headers` Host/Origin checks, cookies, and SSE working; do not move the SPA to Tauri's asset protocol and call the API cross-origin without revisiting `src/api/mod.rs`, `docs/api.md`, and CORS.
- `CARREL_LIBRARY=<DIR>` selects the library; otherwise the most recent library is used, matching `serve`.
- Linux build prerequisite: `libwebkit2gtk-4.1-dev`, `pkg-config`, `build-essential`, `libsoup-3.0-dev`, `libjavascriptcoregtk-4.1-dev`. On the migration host these were missing and no sudo was available, so a userland sysroot was assembled under `/tmp/tauri-sysroot` with `apt-get download` + `dpkg-deb -x`; that path is ephemeral and not part of the repo.
- Verified: `cargo check -p carrel-tauri`, `cargo clippy -p carrel-tauri --all-targets -- -D warnings`, `cargo build -p carrel-tauri`, and a headless smoke run (temp `XDG_CONFIG_HOME`, no display) that logged the server listening and the SPA issuing `/api/app`, `/api/jobs`, `/api/remote` requests.
