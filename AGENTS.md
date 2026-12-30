# AGENTS.md - Carrel (`_carrel-rs`) Contributor Guide

Read this file, [docs/README.md](docs/README.md), and [docs/engineering-guide.md](docs/engineering-guide.md) before changing code in `_carrel-rs`.

`_carrel-rs` is the Tauri migration of `_carrel-rs`: the headless Carrel crate stays at the repository root and `src-tauri/` is a Tauri 2.13 desktop shell in the same Cargo workspace.

## What Carrel Is

Carrel is a local-first, single-binary study app built with Rust (edition 2024), Axum 0.8, Tokio, and an embedded Nuxt 4 SPA. Plain files in the learner's library folder are the source of truth ([docs/formats.md](docs/formats.md)): `course` and `exercise` files feed lessons, `notes` are hints, and learner `work` (answers, code, reports) is never a source. Explain in English while keeping French technical terms alongside them because Ensimag exams target the French slides and TPs.

- **Standalone workspace:** `_carrel-rs` compiles and runs on its own without `../_carrel` or `../_carrel-rs`. The root crate is the headless server/CLI; `src-tauri/` (Tauri 2.13, Wry/WebKitGTK) is the desktop shell. `build.rs` verifies the [selected SPA](docs/engineering-guide.md#build-variants) and embeds it alongside selected agent files. Rust includes the format guide directly (`--web-dir` is an optional disk override).
- **Shared server lifecycle (`src/server.rs`):** `carrel_rs::server::start(StartOptions)` performs instance locking, listener bind (ephemeral port `0` for the desktop shell), startup recovery, router assembly, and LAN controller setup, returning a `ServerHandle` with graceful `shutdown()`. `carrel-rs serve` and the Tauri shell both call it; do not duplicate boot logic in either entry point.
- **Backend (`src/`):** HTTP API and SSE event hub (`event: ping`, `resync`, `job.usage`), full CRUD lifecycle with `409 HAS_DEPENDENTS` checks and `.carrel-backups/` snapshots, single-instance library and config advisory locks (`.carrel.lock`, `.carrel-cfg.lock`), schema versioning, exam engine with `AttemptStatus` allowlist secret stripping, pure-Rust FSRS-5 (`src/exam/fsrs.rs`), objective matchers (`numeric_tol`, `exact_output`, `canonical_set`), `code_write` format, opt-in localhost-owner OCI practical exam sandboxes (`src/sandbox/`, Kiri/Podman/Docker, 14 presets across 11 unique images), Approach F interview workspaces (`src/scenario/`, `src/workspace/`), streaming `.carrel` zip packages and multipart uploads, BM25 course search (`GET /api/courses/{id}/search`, `search`, `pages`), native PDFium with Poppler/mutool fallback, diagram engines (`alera`, PlantUML, D2, `atlas`, `plot`, `scene`, `structure`, PDF `crop`, browser `chem`/`chart`/`geo`/`wave`), 18 native headless CLIs (`claude`, `codex`, `opencode`, `qwen`, `aider`, `goose`, `crush`, `amp`, `deepseek`, `hermes`, `pi`, `grok`, `antigravity`, `copilot`, `cursor`, `kiro`, `cline`, `kilo`) + direct `ureq` OpenAI-compatible HTTP runner (`src/agent/http.rs`), `LiveJobBuffer` + `CancelToken` process-group cancellation, streaming `POST /api/chat/turn` (HTTP + isolated empty-tempdir CLI fallback), structured `tracing` + JSONL telemetry, `carrel-rs doctor` live probes (including `Sandbox:`), and an optional single-owner paired-device LAN/Tailscale-Serve listener.
- **Frontend (`web/`):** Standalone Nuxt 4 static SPA (`ssr: false`, hash mode, Pinia, `@nuxt/ui` v4, `@ui-sdk/vue`, `vccs`, lazy CodeMirror 6 + Lezer packs) under `web/app/`, built into `web/dist/` with Bun.
- **Historical reference:** Sibling `../_carrel` (the original Go app) is optional behavioral reference only. Never edit `../_carrel/`.

## Restricted Folders

`../SSI` and `../5MMRAS-TP1` are off limits for autonomous exploration. Never list, grep, glob, or read inside them, and exclude them from every recursive search of the workspace. Read a file there only when the user names that exact file, then read only that file.

## Toolchain and Mandatory Commands

The app version lives once in `[workspace.package]` (`Cargo.toml`); both crates inherit it and `tests/version_contract.rs` fails if `web/package.json` or `tauri.conf.json` drift. CI (`.github/workflows/ci.yml`) pins every action by commit SHA and Bun to the version that generated `web/bun.lock`; update both deliberately.

Requires Rust 1.95+ (`edition = "2024"`) and Bun. `.cargo/config.toml` sets `linker = "x86_64-w64-mingw32-gcc"` specifically for `[target.x86_64-pc-windows-gnu]` so Windows hosts without MSVC (using `rustup default stable-x86_64-pc-windows-gnu`) link with MinGW while Linux, macOS, and Windows MSVC hosts build natively with their own stable toolchain. On a MinGW-only Windows host, keep `rustup default stable-x86_64-pc-windows-gnu` and do not switch targets to MSVC to "fix" link errors.

```powershell
# Full verification gate (fmt, check, test, strict clippy, Tauri shell check, frontend typecheck + vitest)
./scripts/check.ps1            # add -SkipTauri for headless-only checks
./scripts/check.sh             # auto-skips the Tauri check when WebKitGTK dev packages are absent

# Build standalone release binary/binaries into dist/ (builds web/ when changed; --tauri / --all on Linux)
./scripts/build.ps1 [-SkipWeb] [-ForceWeb] [-Tauri] [-All] [-Slices LIST]
./scripts/build.sh [--skip-web] [--force-web] [--tauri] [--all] [--slices=LIST]

# Run locally
cargo run -- serve --library <DIR> [--port 4517] [--web-dir DIR]
cargo run -- doctor
cargo run -- sandbox status

# Tauri desktop shell (Linux needs libwebkit2gtk-4.1-dev + pkg-config; Windows needs WebView2 + MSVC)
cargo run -p carrel-tauri
CARREL_LIBRARY=<DIR> cargo run -p carrel-tauri
cargo check -p carrel-tauri
```

Run `cargo fmt --all` before `./scripts/check.ps1`. If you edit `web/`, rebuild `web/dist` with `bun --cwd=web run build` (or `./scripts/build.ps1`) so the embedded SPA matches the source. The Tauri shell serves `web/dist` from the in-process server, so a rebuilt SPA is picked up by both entry points.

## Finishing changes

For completed Carrel changes, commit the work, build the release binaries, push the branch, and publish the versioned GitHub release unless the user directs otherwise. Follow the [release workflow](docs/engineering-guide.md#releasing-carrel) and verify the downloads. Linux and Windows are sufficient for publication. Never retry macOS jobs. If only macOS jobs fail, use the successful build artifacts as described in the release guide.

## Project Memory & Living Documentation (Auto-Maintenance)

The Markdown files in this repo are the project's persistent filesystem memory for both humans and future agents. Keep them accurate so the next agent does not repeat investigations or violate settled invariants.

**Read before editing:**
1. Check [docs/README.md](docs/README.md) to find the doc that owns the subsystem you are touching.
2. Read that owning doc (and [docs/DECISIONS.md](docs/DECISIONS.md) when changing architecture, defaults, or libraries) before writing code.

**Update in the same change before finishing:**
Whenever a change alters behavior, contracts, file layouts, error codes, security gates, concurrency rules, CLI commands, or build steps, update the owning doc in the same task (never leave doc updates for later):

| What changed | Update this doc |
|---|---|
| HTTP routes, query/body/response shapes, status/error codes, headers, SSE events, LAN scopes | [docs/api.md](docs/api.md) |
| On-disk library or `<config>` files, JSON schemas, `schema_version`, hidden lock/backup/cache files | [docs/formats.md](docs/formats.md) *(preserve `## ` headings: `src/agent/prompt.rs` slices by heading)* |
| Module layers, concurrency/locking rules, observability, upload/streaming patterns, antipatterns, check gates | [docs/engineering-guide.md](docs/engineering-guide.md) |
| Architectural choices, non-obvious defaults, tradeoffs ("why X and not Y") | [docs/DECISIONS.md](docs/DECISIONS.md) |
| Error/crash/drift/concurrency/security failure scenarios and their covering test names | [docs/FAILURE_BEHAVIOR.md](docs/FAILURE_BEHAVIOR.md) |
| Visual engines, diagram schemas, SVG semantic/theme contract | [docs/visual-engine.md](docs/visual-engine.md) |
| AI provider CLIs, HTTP runner, fallback chains, free pools | [docs/provider-fallbacks.md](docs/provider-fallbacks.md) |
| Top-level architecture, learning loop, prompt placeholders, component map | [docs/design.md](docs/design.md) |
| CLI commands, build/run commands, high-level capabilities, doc index, contributor rules | [README.md](README.md), [docs/README.md](docs/README.md), [AGENTS.md](AGENTS.md) |

**Memory hygiene rules:**
- **One owner per fact:** Write a rule or schema once in its owning doc and link to it from elsewhere instead of duplicating paragraphs that drift apart.
- **Fix stale docs on sight:** If you spot a doc claim that contradicts the code you just read, correct it while you are there.
- **Leave `docs/archive/` frozen:** Files under `docs/archive/` are historical Go-era snapshots; do not edit them or treat them as current Rust behavior.

## Non-Negotiable Rules

1. **Keep project memory in sync with code.** Apply the Change -> Doc table above in every non-trivial change; if no doc needed an update, verify the owning doc still matches the code.
2. **Never write app-owned files by hand.** `progress.json`, `threads.json`, `materials.json`, `digest/index.json`, and `study/exam/attempts/` belong to the app. Persistent writes must use `fsutil::write_atomic` / `write_json_atomic` / `write_atomic_from_reader` (temp file + `sync_all` + rename) with `fsutil::with_path_lock`.
3. **Respect module layering.** `cli` (entry) -> `api` (transport) -> `app` / `jobs` (orchestration) -> domain modules (`library`, `exam`, `remote`, `agent`, `sandbox`, `visual`, `pdf`, `search`, `tutor`, `materials`, `digest`, `icons`, `analytics`, `telemetry`, `doctor`) -> foundation (`model`, `config`, `event_hub`, `fsutil`, `lock`, `schema`, `procutil`, `timeutil`). Lower modules never import upper ones (`grep -rn "crate::api" src/ --exclude-dir=api` must return 0 hits). See [docs/engineering-guide.md](docs/engineering-guide.md#1-cratemodule-architecture--dependency-rules).
4. **Path-jail every untrusted id.** Only `fsutil::valid_name`, `check_rel`, and `safe_join` (canonicalize + prefix check) may turn URL, JSON, or Markdown input into a path. Normalize separators at the boundary; never join raw params.
5. **Typed errors, mapped centrally.** Use crate-local error enums (`thiserror`) per layer and propagate with `?`; `ApiError` (`src/api/mod.rs`) alone maps errors to HTTP statuses and `{"error", "code", "message", "hint"}` bodies. Never use `.unwrap()`/`.expect()` in non-test runtime code, and never discard write or parse errors.
6. **Structured observability.** Use `tracing` events with structured fields and a request ID on every `/api` request; never use `println!`/`eprintln!` for runtime diagnostics. Never log tokens, cookies, pairing codes, raw student answers, or PDF dumps.
7. **Security and privacy invariants.**
   - Restricted courses never allow autonomous reads, searches, or crops of their PDFs.
   - Exam secret fields (`key`, `rubric`, `model_answer`, `explanation`, `solution_diagram`, `code_write` `tests`/`matcher`, and scenario fields `oracle_patch`/`hidden_tests`/`solution_notes`/`grading`) stay hidden via `AttemptStatus` allowlist stripping while an attempt is not finished, and `/exam/export` excludes `in_progress` attempts.
   - `GET /api/courses/{id}/file` blocks top-level `study/` (preserving course source-material links outside `study/`); `GET /api/courses/{id}/lessons/{lid}/asset` blocks `progress.json` and `threads.json`.
   - Localhost `api_headers` rejects non-loopback `Origin`, `Origin: null`, and `Sec-Fetch-Site: cross-site`. Inline `.svg` and `.xml` file responses carry restrictive CSP headers (`default-src 'none'; sandbox` on `.xml`).
   - Practical exam execution (`POST /api/courses/{id}/exam/attempts/{aid}/run`) is strictly localhost-owner (`Scope::Owner`), opt-in (`settings.practical_runner_enabled: true`), zero host fallback, zero bind mounts (stdin-tar), hardened OCI flags, and 128-bit anti-spoof nonces.
   - Chat (`POST /api/chat/turn`) enforces the static 17-tool allowlist, 64 KiB body limit, `<untrusted_course_data>` fencing, active-exam lockout, and empty-tempdir read-only CLI fallback.
   - Every `v-html` SVG/HTML in `web/` passes through DOMPurify (post-KaTeX hydration in `DiagramFigure.vue`).
8. **Lock ordering and crash safety.** Startup temp cleanup (`run_startup_recovery`) runs only after library/config locks and the HTTP listener bind succeed. Never hold `RemoteState::inner` or any `std::sync::Mutex` across subprocess spawns, network calls, or `.await`. Unix `LibraryLock::drop` / `ConfigLock::drop` release advisory locks without unlinking lock files.
9. **Theme and i18n parity.** Use `web/app/assets/css/tokens.css` (`--surface`, `--ink`, `--diag-*`, `--code-*`), never light-only colors; add every new UI string to both locales (`en` and `fr`) in `web/app/i18n/` in the same change.
10. **Offline, deterministic tests.** `cargo test` uses temp dirs, injected seams, and `tower::ServiceExt::oneshot`: no live network, no writes to the user's real library or config dir.
11. **Prompt placeholder safety.** Only use placeholders registered in `src/agent/prompt.rs` (listed in [docs/design.md](docs/design.md#prompt-assembly)); an unknown `{{...}}` must fail, never expand silently to an empty string.
12. **Compose existing UI first.** Inspect `web/package.json` and `web/app/components/` before writing UI. Compose `@nuxt/ui`, `@ui-sdk/vue`, and `vccs` charts instead of hand-rolling controls or SVG charts; write custom markup only when nothing installed fits, matching `tokens.css` and `docs/archive/web-DESIGN.md`.

See [docs/engineering-guide.md](docs/engineering-guide.md) for implementation details, patterns, and explicit antipatterns.

<!-- agent-memory:start -->
## Project Agent Memory (`.memory/`)

This project maintains a filesystem-based agent memory in `.memory/` holding declarative knowledge (facts, decisions, traps) and validated procedures (skills).

- **Retrieve before non-trivial work**: Run `python3 .memory/_tools/mem.py survey` once to see the map and one-line descriptions, then use `grep`, `search`, `toc`, or `section` to read only what applies. Prioritize trap/warning notes (`type: note`) over assumptions.
- **Curate durable discoveries**: When you uncover non-obvious invariants, make architectural decisions, hit a subtle trap, or validate a reusable workflow, update `.memory/` (use `mem.py create` / `mem.py rename`, keep YAML frontmatter accurate, anchor dates to `YYYY-MM-DD`, and include source locators). Never dump raw transcripts.
- **Hard skill rule**: Only *verified successful* workflows may create or extend `type: skill` entries. Failed attempts may only add a `type: note` (what-to-avoid) or fix a faulty step in place.
- **Prevent drift**: Never leave superseded facts in present tense alongside updates. Periodically run `python3 .memory/_tools/mem.py check` and follow `.memory/_protocols/consolidate.md` without dropping concrete facts.
<!-- agent-memory:end -->
