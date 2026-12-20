---
name: gotchas
description: "Build, test, toolchain, and runtime traps in _carrel-rs (embedded web/dist, formats.md headings, Windows linker, CM6 guard, pub seams)."
metadata:
  type: note
  status: active
  updated: 2026-12-20
---

# Gotchas

Verified build, toolchain, testing, and runtime traps in `_carrel-rs`. For the full backend/frontend antipattern table, consult `docs/engineering-guide.md` [docs/engineering-guide.md:L169-L195].

## Build & Toolchain Traps

- **Embedded `web/dist/index.html` is required at compile time**: `build.rs` panics if `web/dist/index.html`, `agent/`, or `docs/` is missing (`assets/` and `atlases/` were deleted in Phase 0 `ed1eb4c`). `build.rs` recursively emits `cargo:rerun-if-changed` on nested files. Rebuild with `bun --cwd=web run build` whenever `web/` changes so the embedded SPA matches source and `cargo test` embedded-serving assertions stay valid [build.rs:L5-L56] [scripts/check.ps1:L4-L6].
- **CodeMirror 6 entry-bundle guard**: `web/scripts/check-bundle.ts` blocks `@codemirror|EditorView|lezer` in `entryJsGzip` (`heavyMarkers`). Always lazy-load `CodeEditor.vue` and Lezer language packs via dynamic `import()` so entry bundle stays lean (`0 kB` added to entry).
- **Lazy-mount shell modals (`CommandPalette.vue`, `AssistantPanel.vue`)**: Keep `CommandPalette.vue` behind `defineAsyncComponent` + `v-if="commandMounted"` in `web/app/app.vue` with `mod+k` registered in `app.vue` so the shortcut works before mount. Keeps `entryJsGzip` at `386.5 kB` (`95%` of the `408.2 kB` / `418000 B` budget) [web/app/app.vue:L19-L93] [web/bundle-budget.json:L1-L6].
- **Linux Tauri build without `sudo`**: See `.memory/tauri-desktop-shell.md` for the persistent userland WebKitGTK sysroot (`~/.local/share/carrel-tauri-sysroot`), `pkg-config` wrapper, and `~/.cargo/config.toml` `[env]` setup.
- **Windows GNU linker config**: `.cargo/config.toml` sets `linker = "x86_64-w64-mingw32-gcc"` only for `[target.x86_64-pc-windows-gnu]`. On MinGW-only Windows hosts, stay on `stable-x86_64-pc-windows-gnu` rather than switching to MSVC to troubleshoot link errors [AGENTS.md:L20] [.cargo/config.toml:L1-L3].
- **Windows release binary integrity level**: `scripts/build.ps1` runs `icacls <exe> /setintegritylevel Medium` on `dist/carrel-windows-amd64.exe` so the binary does not inherit Low Mandatory Level from a sandboxed ancestor folder (which blocks browser launch and `%APPDATA%` writes) [scripts/build.ps1:L71-L75].
- **Bun required for frontend tooling**: Frontend scripts (`build`, `typecheck`, `test`, `check:structure`) use Bun (`bun --cwd=web run ...`); on hosts without `bun` on `PATH`, Rust backend `cargo run -- serve` still serves the prebuilt embedded `web/dist/` [docs/engineering-guide.md:L145] [README.md:L68-L78].

## Prompt & Documentation Couplings

- **Do not rename or break `## ` headings in `docs/formats.md`**: `src/agent/prompt.rs` slices job-specific format sections by `## ` heading (`Shared types`, `Library`, `Lessons`, `Exam`, `Diagrams`). Verify with `cargo test --lib prompt` after editing `docs/formats.md` [src/agent/prompt.rs:L85-L135] [AGENTS.md:L50].
- **Prompt placeholder strictness**: Only placeholders registered in `src/agent/prompt.rs` (documented in `docs/design.md`) are allowed; any unknown `{{...}}` must fail rather than expanding to an empty string [AGENTS.md:L82] [docs/engineering-guide.md:L163].

## Frontend Layout Traps

- **Container-aware lesson layout (`ResizeObserver`, not `useMediaQuery`)**: `web/app/pages/c/[id]/lessons/[lid].vue` observes `lessonPageEl.value?.parentElement` (`<main>`) for `tocWide` (`>= 980px`) and `wide` (`>= 1120px`) instead of `useMediaQuery`. This avoids `max-width` feedback loops and handles the sidebar + assistant squeeze zone cleanly [web/app/pages/c/[id]/lessons/[lid].vue:L194-L200,L483-L500].
- **`100dvh` + `overflow-x: clip` (not `hidden`)**: `web/app/assets/css/base.css` uses `min-height: 100dvh` (after `100vh` fallback) and `overflow-x: clip`; using `overflow-x: hidden` on `body` breaks `position: sticky` in Chromium/WebKit [web/app/assets/css/base.css:L13-L25].
- **Snappy Nuxt 4 + Pinia navigation (SWR + `KeepAlive` + `shallowRef`)**: Never reset course tab data on unmount or call `loadApp(true)` on every `settings.vue` mount (which re-probes 19 CLI providers). Use `useDataCacheStore` (`web/app/stores/cache.ts`, `shallowRef`, in-flight dedup, `inflight.get(key) === p` race guard, invalidated via SSE `changed` and library switch), keep `useCourseStore.byId` and `useLibraryStore.cards` as `shallowRef` with immutable updates, wrap course tabs (`pages/c/[id].vue` `:keepalive="{ max: 8 }"`) and analytics tabs (`pages/analytics.vue` `<KeepAlive>`) in `KeepAlive`, and prefetch course tabs on hover/focus.
- **Unlayered `motion.css` & non-blocking FLIP**: Import `web/app/assets/css/motion.css` unlayered so Reka popper animations override Nuxt UI utilities; never block `router.beforeResolve` on `document.startViewTransition` (freezes clicks in Firefox) or enable `experimental.viewTransition: true` (sluggish on WebKitGTK). Use GPU-only (`transform` + `opacity`) `crl-page`/`crl-tab` enter transitions with `display: none` exits (zero `out-in` delay), `220ms` `useCourseMorph.ts` FLIP, and avoid sticky/full-viewport `backdrop-filter: blur(...)` which causes frame drops on Linux WebKitGTK (Tauri). Use `experimental.defaults.nuxtLink.prefetchOn: { interaction: true }` in `nuxt.config.ts` and `useDataCacheStore().optimistic(...)` for rollback-safe mutations.

## Testing & Runtime Traps

- **Integration test seams must stay `pub` without `#[cfg(test)]`**: Files under `tests/*.rs` link the `carrel_rs` library crate without `cfg(test)`, so gating shared test seams behind `#[cfg(test)]` breaks integration tests [docs/engineering-guide.md:L184].
- **Startup recovery order**: `run_startup_recovery` (`cleanup_stale_temps`) must run only after `LibraryLock`, `ConfigLock`, and `TcpListener::bind` succeed, or a second launch will wipe an active instance's in-flight temp files [AGENTS.md:L79] [docs/engineering-guide.md:L111].
- **Module layering (zero upward `crate::api` imports)**: `src/event_hub.rs`, `src/telemetry.rs`, `src/analytics.rs`, `src/tutor.rs`, and `src/jobs/store.rs` live below `api/`. Run `grep -rn "crate::api" src/ --exclude-dir=api` to confirm zero upward imports [AGENTS.md:L68].
- **OpenCode CLI flag & `yargs` help dumps**: OpenCode 1.19.6 removed `--standalone` (fixed in `15e2d19` with `--pure`); when given an unknown/removed flag, `yargs` exits `1` after printing 35 lines of `--help` to stderr with no error line. `src/agent/run.rs` (`stderr_tail`, `looks_like_usage_help`) now detects usage dumps, preserves any `Error:`/`Unknown argument:` line (or explains that the CLI rejected its flags), keeps the *tail* of long non-help stderr (not the head), and prioritizes non-zero exit status over the generic `"ended without an answer"` error. Also note that on 2026-12-20, `opencode/glm-5.3-flash-free` returned `Unexpected server error` and `big-pickle`/`hy4-flash-free`/`deepseek-v4.1-flash-free` timed out (>8s), while `opencode/subq-savant-1.4-free` responded cleanly.
- **Sandbox & chat isolation**: `POST /api/courses/{id}/exam/attempts/{aid}/run` is strictly localhost-owner (`Scope::Owner`), opt-in (`settings.practical_runner_enabled: true`), zero host fallback, and zero bind mounts. `POST /api/chat/turn` CLI fallback runs `codex`/`opencode` inside an empty temp `cwd` and caps request bodies at `64 KiB` [src/api/chat.rs:L30] [src/sandbox/mod.rs:L1-L40].
- **Restricted parent folders**: `../SSI` and `../5MMRAS-TP1` in the parent workspace are strictly off limits for autonomous listing, grepping, globbing, or reading [AGENTS.md:L16].
- **App-owned study files**: Never edit `progress.json`, `threads.json`, `materials.json`, `digest/index.json`, or `study/exam/attempts/` by hand; persistent writes go through `fsutil::write_atomic*` with `fsutil::with_path_lock` [AGENTS.md:L67].

Related orientation and commands: see .memory/project-overview.md.
