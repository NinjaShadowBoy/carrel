---
name: gotchas
description: "Build, test, toolchain, and runtime traps in _carrel-rs (embedded web/dist, formats.md headings, Windows linker, CM6 guard, pub seams)."
metadata:
  type: note
  status: active
  updated: 2026-12-19
---

# Gotchas

Verified build, toolchain, testing, and runtime traps in `_carrel-rs`. For the full backend/frontend antipattern table, consult `docs/engineering-guide.md` [docs/engineering-guide.md:L169-L195].

## Build & Toolchain Traps

- **Embedded `web/dist/index.html` is required at compile time**: `build.rs` panics if `web/dist/index.html`, `agent/`, or `docs/` is missing (`assets/` and `atlases/` were deleted in Phase 0 `ed1eb4c`). `build.rs` recursively emits `cargo:rerun-if-changed` on nested files. Rebuild with `bun --cwd=web run build` whenever `web/` changes so the embedded SPA matches source and `cargo test` embedded-serving assertions stay valid [build.rs:L5-L56] [scripts/check.ps1:L4-L6].
- **CodeMirror 6 entry-bundle guard**: `web/scripts/check-bundle.ts` blocks `@codemirror|EditorView|lezer` in `entryJsGzip` (`heavyMarkers`). Always lazy-load `CodeEditor.vue` and Lezer language packs via dynamic `import()` so entry bundle stays lean (`0 kB` added to entry).
- **Windows GNU linker config**: `.cargo/config.toml` sets `linker = "x86_64-w64-mingw32-gcc"` only for `[target.x86_64-pc-windows-gnu]`. On MinGW-only Windows hosts, stay on `stable-x86_64-pc-windows-gnu` rather than switching to MSVC to troubleshoot link errors [AGENTS.md:L20] [.cargo/config.toml:L1-L3].
- **Windows release binary integrity level**: `scripts/build.ps1` runs `icacls <exe> /setintegritylevel Medium` on `dist/carrel-windows-amd64.exe` so the binary does not inherit Low Mandatory Level from a sandboxed ancestor folder (which blocks browser launch and `%APPDATA%` writes) [scripts/build.ps1:L71-L75].
- **Bun required for frontend tooling**: Frontend scripts (`build`, `typecheck`, `test`, `check:structure`) use Bun (`bun --cwd=web run ...`); on hosts without `bun` on `PATH`, Rust backend `cargo run -- serve` still serves the prebuilt embedded `web/dist/` [docs/engineering-guide.md:L145] [README.md:L68-L78].

## Prompt & Documentation Couplings

- **Do not rename or break `## ` headings in `docs/formats.md`**: `src/agent/prompt.rs` slices job-specific format sections by `## ` heading (`Shared types`, `Library`, `Lessons`, `Exam`, `Diagrams`). Verify with `cargo test --lib prompt` after editing `docs/formats.md` [src/agent/prompt.rs:L85-L135] [AGENTS.md:L50].
- **Prompt placeholder strictness**: Only placeholders registered in `src/agent/prompt.rs` (documented in `docs/design.md`) are allowed; any unknown `{{...}}` must fail rather than expanding to an empty string [AGENTS.md:L82] [docs/engineering-guide.md:L163].

## Testing & Runtime Traps

- **Integration test seams must stay `pub` without `#[cfg(test)]`**: Files under `tests/*.rs` link the `carrel_rs` library crate without `cfg(test)`, so gating shared test seams behind `#[cfg(test)]` breaks integration tests [docs/engineering-guide.md:L184].
- **Startup recovery order**: `run_startup_recovery` (`cleanup_stale_temps`) must run only after `LibraryLock`, `ConfigLock`, and `TcpListener::bind` succeed, or a second launch will wipe an active instance's in-flight temp files [AGENTS.md:L79] [docs/engineering-guide.md:L111].
- **Module layering (zero upward `crate::api` imports)**: `src/event_hub.rs`, `src/telemetry.rs`, `src/analytics.rs`, `src/tutor.rs`, and `src/jobs/store.rs` live below `api/`. Run `grep -rn "crate::api" src/ --exclude-dir=api` to confirm zero upward imports [AGENTS.md:L68].
- **OpenCode CLI flag**: OpenCode removed `--standalone`; `src/agent/run.rs` passes `--pure` (fixed in `15e2d19`).
- **Sandbox & chat isolation**: `POST /api/courses/{id}/exam/attempts/{aid}/run` is strictly localhost-owner (`Scope::Owner`), opt-in (`settings.practical_runner_enabled: true`), zero host fallback, and zero bind mounts. `POST /api/chat/turn` CLI fallback runs `codex`/`opencode` inside an empty temp `cwd` and caps request bodies at `64 KiB` [src/api/chat.rs:L30] [src/sandbox/mod.rs:L1-L40].
- **Restricted parent folders**: `../SSI` and `../5MMRAS-TP1` in the parent workspace are strictly off limits for autonomous listing, grepping, globbing, or reading [AGENTS.md:L16].
- **App-owned study files**: Never edit `progress.json`, `threads.json`, `materials.json`, `digest/index.json`, or `study/exam/attempts/` by hand; persistent writes go through `fsutil::write_atomic*` with `fsutil::with_path_lock` [AGENTS.md:L67].

Related orientation and commands: see .memory/project-overview.md.
