# Carrel

[![CI](https://github.com/NinjaShadowBoy/carrel/actions/workflows/ci.yml/badge.svg)](https://github.com/NinjaShadowBoy/carrel/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/NinjaShadowBoy/carrel)](https://github.com/NinjaShadowBoy/carrel/releases/latest)

I built Carrel to study my courses (especially at Ensimag) without tying my notes, exam banks, or progress to a cloud service or database server. It compiles to one Rust/Axum binary with an embedded Nuxt 4 SPA, and everything in your library stays as plain files on disk.

**[See it and download it](https://carrel.alexabena.space/)** on the website.

## Download and run

**On Windows, use the installer:** download `Carrel_X.Y.Z_x64-setup.exe` from [GitHub Releases](https://github.com/NinjaShadowBoy/carrel/releases/latest). It installs the desktop app, which has its own window, no terminal and in-app updates.

The standalone binaries below run Carrel in your browser instead. Check them against `SHA256SUMS.txt`:

| Platform | Architecture | Archive |
| --- | --- | --- |
| Windows | x86_64 | `carrel-vX.Y.Z-0x01ff-windows-x86_64.zip` |
| macOS | Apple Silicon | `carrel-vX.Y.Z-0x01ff-macos-aarch64.tar.gz` |
| macOS | Intel | `carrel-vX.Y.Z-0x01ff-macos-x86_64.tar.gz` |
| Linux | x86_64 | `carrel-vX.Y.Z-0x01ff-linux-x86_64.tar.gz` |
| Linux | ARM64 | `carrel-vX.Y.Z-0x01ff-linux-aarch64.tar.gz` |

- **Windows:** unzip and run `carrel.exe` (or `.\carrel.exe serve --library <DIR>`). A double-click closes its terminal window at once and leaves Carrel running: stop it with Quit in the app.
- **Linux** (Ubuntu 22.04, Debian 12 or newer)**:** `tar -xzf carrel-v*-linux-*.tar.gz && cd carrel-v*-linux-* && ./carrel`
- **macOS:** `tar -xzf carrel-v*-macos-*.tar.gz && cd carrel-v*-macos-* && xattr -d com.apple.quarantine ./carrel && ./carrel`

Running `carrel` with no arguments starts the server on `http://127.0.0.1:4517` and opens it in your browser.

## Desktop app (Tauri)

This folder is the Tauri migration of Carrel. `src-tauri/` is a Tauri 2.13 desktop shell (Wry/WebKitGTK) that boots the same Axum server in-process on an ephemeral loopback port and points a resizable native window (`1280×860`, min `320×480`) at it, so the API, cookies, SSE, and loopback security checks are unchanged.

```bash
cargo run -p carrel-tauri                      # uses the most recent library
CARREL_LIBRARY=/path/to/library cargo run -p carrel-tauri
cargo build -p carrel-tauri                    # target/debug/carrel-tauri
```

On Linux the Tauri crate needs the WebKitGTK 4.1 development packages (`libwebkit2gtk-4.1-dev`, `pkg-config`, `build-essential`); on Windows it needs the WebView2 runtime and MSVC build tools. `cargo check -p carrel-tauri` is the compile gate for the shell.

## What it does

- **Plain-file library & CRUD:** courses, lessons, syllabi (including atomic reordering via `PUT /api/courses/:id/syllabus/order`), glossaries, resources, reference sheets, digests, and exam attempts live as readable files on disk. Writes are atomic with `409 HAS_DEPENDENTS` checks, `.carrel-backups/` pre-delete snapshots, schema versioning, single-instance locks (`.carrel.lock`, `.carrel-cfg.lock`), and SSE sync (`event: ping`, `resync`, `job.usage`).
- **AI jobs, HTTP runner & live streaming:** 18 native headless CLIs (`claude`, `codex`, `opencode`, `qwen`, `aider`, `goose`, `crush`, `amp`, `deepseek`, `hermes`, `pi`, `grok`, `antigravity`, `copilot`, `cursor`, `kiro`, `cline`, `kilo`) plus a direct `ureq` OpenAI-compatible HTTP streaming runner (`"http"` provider, `http_has_key` redaction), tier/risk-split fallback chains, `CancelToken` process-group cancellation, in-memory `LiveJobBuffer` with typed `ActivityDetail` streaming (`TaskQueueBar.vue` + `JobLog.vue`), per-lesson tutor sessions, and `models-cache.json`.
- **Exams, FSRS-5 & practical OCI sandboxes:** pure-Rust FSRS-5 spaced repetition with `exam_date` caps, objective matchers (`numeric_tol`, `exact_output`, `canonical_set`), `code_write` format with lazy CodeMirror 6 editing (`CodeEditor.vue`), 2-variant bank generation, opt-in localhost-owner hardened OCI presets (`kiri`/`podman`/`docker`; 14 presets across 11 unique images: `python`, `sql`, `c-gcc`, `rust`, `java-jdk`, `elixir`, `cpp`, `javascript`, `typescript`, `go`, `bash`, `php`, `ruby`, `csharp`) via stdin-tar injection and 128-bit anti-spoof nonces (`src/sandbox/`), plus Approach F hybrid interview workspaces (`src/scenario/`, `src/workspace/`).
- **Proactive in-app chat & dashboard:** streaming `POST /api/chat/turn` (HTTP streaming + isolated empty-tempdir CLI fallback, static 17-tool allowlist), unified frontend action registry (`web/app/lib/actions.ts`), queued follow-ups, automatic continuation after approval, zero-token proactive chips (`proactiveContext.ts`), lazy `AssistantPanel.vue` and `CommandPalette.vue`, collapsible `AppSidebar.vue` (`<960px` `AppHeader.vue` mobile nav menu) with static `Carrel Assistant` card, and dashboard KPI/filter/sort controls.
- **Diagrams and PDFs:** animated 3D system diagrams, PlantUML and D2, biology and anatomy plates, plots, physics and circuit schematics, molecules, charts, maps, timing waveforms, `structure` timelines and layers, PDF `crop`, and an asset and logo search, SVG sanitization (`icons::sanitize_course_svg`), and native PDFium (with Poppler/mutool fallback).
- **Single-owner phone access:** a QR code or copyable one-time link for the optional paired-device LAN/Tailscale-Serve listener (`--lan`) with `read`/`study` scopes and persistent hashed device storage (`devices.json`).
- **Diagnostics, analytics and search:** `carrel doctor` (including `Sandbox:` status), rotating JSONL logs (`logs/carrel.jsonl`), two-tab `/analytics` dashboard (**AI Usage** from `jobs/analytics.jsonl` + **Learning & FSRS** from `GET /api/learning-analytics`), single-file Gemini Notebook / NotebookLM course context export (`GET /api/courses/:id/export/notebook?format=txt|md`, trust-tiered, owner-only, active-exam safe), and local BM25 search (`GET /api/courses/:id/search`, `search`, `pages`, refusing restricted courses).

## CLI commands

```bash
carrel serve [--library <DIR> | --no-library] [--port 4517] [--web-dir <DIR>] [--no-browser] [--lan] [--lan-port PORT] [--lan-bind ADDR]
carrel doctor
carrel validate <COURSE_DIR>
carrel search <COURSE_DIR> <QUERY> [--k 5] [--lessons]
carrel pages <COURSE_DIR> <FILE.pdf> <FROM>[-<TO>]
carrel render [--validate <FILE>] [--lang en|fr] <FILES...>
carrel crop [--box <BOX> | --auto] [--dpi 200] <COURSE_DIR> <PDF_REL> <PAGE> <OUT_BASE>
carrel recompute <COURSE_DIR>
carrel pending <COURSE_DIR>
carrel grade <COURSE_DIR> <ATTEMPT_ID> <GRADES_FILE>
carrel tools status | install <TARGETS...>
carrel sandbox status | pull <PRESET>
carrel version
```

There are also helper subcommands used by agents: `guide`, `visual guide`, `glossary add`, and `bank add`.

## Build from source

You need **Rust 1.95+** (edition 2024) and **[Bun](https://bun.sh)**. The binary embeds the selected SPA, agent templates and format guide (`--web-dir` overrides the UI on disk).

```bash
bun --cwd=web install --frozen-lockfile
bun --cwd=web run build
cargo build --release                    # target/release/carrel-rs (.exe on Windows)
cargo build --release -p carrel-tauri    # Tauri desktop binary
```

The workspace has two members: the headless Carrel crate at the root and `src-tauri` (Tauri desktop shell). `src/server.rs` owns the shared server lifecycle used by both `carrel-rs serve` and the desktop shell.

Run `./scripts/check.sh` on Linux or `./scripts/check.ps1` on Windows. Use `./scripts/dev.sh` for combined Rust and Nuxt hot reload.

### Choose a build

The default build includes all nine optional features (`0x01ff`). Select a subset by name or hexadecimal mask. Both scripts put versioned binaries in `dist/` with the mask at the end of the name. For example, `carrel-v0.3.0-linux-amd64-0x0021` includes the assistant and rewards.

```sh
./scripts/build.sh --slices=assistant,rewards
./scripts/build.sh --slices=none --tauri
./scripts/build.ps1 -Slices 0x0021 -All
```

See [build variants](docs/engineering-guide.md#build-variants) for bit assignments, compatibility and verification. Close the running app before opening the same library with another build.

Tagged `v*` releases trigger [`.github/workflows/release.yml`](.github/workflows/release.yml) to build and publish all five CLI/server archives plus signed desktop installers (`.exe`/`.msi`, `.AppImage`/`.deb`, `.dmg`) and `latest.json` for in-app updates (disable the desktop startup check with `CARREL_NO_AUTO_UPDATE=1`).

## Documentation

The repo keeps its design memory in `docs/` and [AGENTS.md](AGENTS.md). If you change behavior, update the owning doc in the same commit. Start at [docs/README.md](docs/README.md) for the full map:

| Path | Owns |
| --- | --- |
| [AGENTS.md](AGENTS.md) | Contributor rules, toolchain constraints, doc-maintenance contract |
| [docs/README.md](docs/README.md) | Index of living docs vs frozen Go-era snapshots |
| [docs/api.md](docs/api.md) | HTTP routes, security rules, response shapes, SSE events, CLI contracts |
| [docs/formats.md](docs/formats.md) | On-disk library formats, FSRS-5, `code_write`/`matcher`, schema versioning, cache/safety files |
| [docs/design.md](docs/design.md) | Architecture, learning loop, agent prompts, exam engine, app chat |
| [docs/engineering-guide.md](docs/engineering-guide.md) | Rust/Axum and Nuxt 4 conventions, layering, sandbox boundary, check gates |
| [docs/DECISIONS.md](docs/DECISIONS.md) | Design decisions, tradeoffs, non-obvious defaults |
| [docs/FAILURE_BEHAVIOR.md](docs/FAILURE_BEHAVIOR.md) | Failure/recovery matrix mapped to tests |
| [docs/visual-engine.md](docs/visual-engine.md) | Diagram engines, semantic SVG contract, visual exams |
| [docs/provider-fallbacks.md](docs/provider-fallbacks.md) | Native AI CLIs + direct `"http"` `ureq` runner, free pools, fallback chains |
| [docs/roadmap.md](docs/roadmap.md) | Shipped Phase 0–4 status, guardrails, metrics, and deferred items |
| `docs/archive/` | Frozen Go-era snapshots (read-only) |
| `docs/diagrams/` | Historical Go-era C4 diagrams |

## License

- **Source code:** [MIT](LICENSE).
- **Downloads (standalone binaries and desktop installers):** [GPL-3.0-only](licenses/GPL-3.0.txt), because they include the GPL-3.0 `pdfium` Rust crate. The source for each download is the matching `vX.Y.Z` tag of <https://github.com/NinjaShadowBoy/carrel>. The same applies to binaries you build and share yourself.

Other components keep their own licenses: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
