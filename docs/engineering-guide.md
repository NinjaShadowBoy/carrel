# Carrel Rust Engineering Guide: Architecture, Best Practices & Antipatterns

This handbook describes how `_carrel-rs` is structured and what every contributor and agent must follow. Keep it updated whenever module boundaries, locking rules, error contracts, or check gates change (see [../AGENTS.md](../AGENTS.md#project-memory--living-documentation-auto-maintenance)).

---

## 1. Crate/Module Architecture & Dependency Rules

One standalone Rust crate (`src/lib.rs` + `src/main.rs`) with an acyclic dependency DAG. A module may use modules in the same or a lower layer, never upward.

```
Layer 4 (Entry):         src/main.rs                              CLI (clap), server boot, locks,
                                                                  startup recovery, graceful shutdown
                               |
Layer 3 (Transport):     src/api/{mod,app,courses,lessons,        HTTP routes, middleware, headers,
                                  lesson_detail,course_cards,     ETag/If-Match, ApiError, SSE hub,
                                  content_routes,authoring_routes,LAN gate, streaming uploads
                                  lifecycle_routes,exam,
                                  exam_extra_routes,jobs,
                                  package_routes,remote_routes,
                                  system_routes,tools_routes,
                                  analytics,usage,changelog,
                                  events,event_hub,http_util,
                                  listener,static_files,upload}.rs
                               |
Layer 2 (Orchestration): src/app.rs                               AppState, library snapshot & lock
                         src/jobexec.rs                           AsyncJobExecutor, JobRuntime, CliProvider
                               |
Layer 1 (Domain):        src/library.rs (+ library/)              course/lesson reads, merge, validation
                         src/exam/                                attempt store, grading, summary, types
                         src/remote.rs (+ remote/)                devices, invites, guests, Tailscale CLI
                         src/agent/                               prompt assembly, provider CLIs, streams,
                                                                  fallback chains, model cache
                         src/visual.rs (+ visual/)                Tier A/B renderers, layout, validators
                         src/pdf.rs (+ pdf/native.rs)             native PDFium + Poppler/mutool fallback
                         src/search.rs                            in-memory BM25 course index
                         src/tutor.rs                             per-lesson tutor sessions
                         src/materials.rs, src/digest.rs          role classification, PDF digests
                         src/assets.rs, src/icons.rs              multi-domain SVG asset/icon resolution
                         src/analytics.rs, src/telemetry.rs       JSONL usage analytics & diagnostics
                         src/doctor.rs                            live `carrel-rs doctor` health probes
                               |
Layer 0 (Foundation):    src/model.rs                             wire types mirroring docs/api.md
                         src/config.rs                            OS config dir, portable fallback, assets
                         src/fsutil.rs                            path jail, fsync atomic IO, path locks
                         src/lock.rs                              LibraryLock + ConfigLock OS locks
                         src/schema.rs                            schema_version checks & backups
                         src/trash.rs                             15 s staged undo & crash reconciliation
                         src/procutil.rs                          subprocess stdio, hide_window, HTTP retry
                         src/timeutil.rs                          RFC 3339 timestamps & parsing
```

- **Hard boundary:** Foundation modules (`model`, `config`, `fsutil`, `lock`, `schema`, `trash`, `procutil`, `timeutil`) and domain modules never import `app`, `api`, or `main` (except `jobexec`, which orchestrates jobs using `AppState` and `JobStore`). Only `api` knows HTTP; `main` owns CLI parsing and listener lifecycle.
- **Handlers stay thin:** Decode and validate extractors, call domain/orchestration helpers, and encode the response. Keep `src/api/mod.rs` to router assembly, `ApiError` mapping, and shared middleware (`api_headers`, `require_library`).
- **One responsibility per module:** Split route groups by feature (`lifecycle_routes.rs`, `exam_extra_routes.rs`, `package_routes.rs`, etc.).
- **Frontend mirrors the backend:** `web/app/api/types.ts` and `web/app/api/client.ts` implement the contract in `docs/api.md`; components never call raw `fetch('/api/...')` except for static asset text. `src/model.rs` mirrors those wire types. When code and `docs/api.md` disagree, check intent and align both in the same change.
- **Shared state is passed, not global:** `AppState` holds an `RwLock<LibrarySnapshot>`, `loaded` flag, `LibraryLock`, and detector seams. Clone its `Arc`s on request paths, never the underlying library data.

---

## 2. Observability & Debugging Contract

Plain `println!`/`eprintln!` disappear on Windows or corrupt stdout that AI agents parse. Use `tracing` events with structured fields everywhere in runtime code.

1. **Tracing setup:** `main` installs a `tracing_subscriber` registry combining the fmt layer with `TraceRingLayer`. ANSI color is enabled only when `fsutil::enable_ansi_console` succeeds (real console, `NO_COLOR` unset, and Windows accepts `ENABLE_VIRTUAL_TERMINAL_PROCESSING`).
2. **Request correlation:** `api_headers` accepts a validated inbound `X-Request-Id` or generates `req-<hex>`, echoes it in the response header, wraps the handler in an `api_request` span carrying `request_id`, and emits one `http request` event with `component = "http"`, `method`, `path`, `status`, and `duration_ms` (skipping successful SSE stream opens; optional `.fig.json`/`.labels.json` 404s and fast GETs stay at `DEBUG`).
3. **Ring buffer, JSONL telemetry, and analytics:**
   - `POST /api/debug/client-error` writes scrubbed browser/Vue errors into the 500-entry ring buffer and appends them to `<configDir>/logs/carrel.jsonl` (`src/telemetry.rs`, 5 MB rotation, 3 backups).
   - `TraceRingLayer` mirrors `WARN`/`ERROR` events and `INFO` `http request` events into the same ring and JSONL sink using `sink = "jsonl"` / `sink = "client_error"` markers to prevent recursion.
   - `GET /api/debug/logs` returns `log_file` and filters by `level`, `component`, `request_id`, and `limit`.
   - Finished jobs append structured events to `<configDir>/jobs/analytics.jsonl` (`src/analytics.rs`), feeding `/api/analytics` with filters, buckets (`run`, `day`, `week` snapped to Monday), facets, and provider price estimates. `serve` runs `startup_backfill` once on startup.
4. **Live diagnostics (`carrel-rs doctor`):** `doctor::command` (`render_live_for`) reports config/log/tool/runtime paths, live D2, PlantUML/Java, PDF tool, and AI CLI probes, JSON `schema_version` health, library lock status, pending staged deletes, backups, and the last 5 scrubbed `WARN+` JSONL entries. The offline helper (`render_offline`) exists only for deterministic contract tests.
5. **Privacy:** Log IDs, counts, durations, status codes, and concise errors only. Never log tokens, cookies, pairing codes, raw student answers, or PDF dumps; redact before emitting.

---

## 3. Rust Backend Best Practices

### 3.1 Error model

- Define typed crate-local error enums with `thiserror` (`FsError` in `fsutil.rs`, `LibraryLockError` in `lock.rs`, `PackageError` in `api/packages/mod.rs`) and wrap them at the transport boundary in `ApiError` (`src/api/mod.rs`).
- Propagate with `?` and path/operation context. Never use `.unwrap()`, `.expect()`, or `panic!` in non-test runtime paths.
- `ApiError::into_response` is the single mapping point to HTTP status and `{"error", "code", "message", "hint"}` (`application/json; charset=utf-8`), plus `current_etag` on `409 STALE_VERSION` and `dependents` + `count` on `409 HAS_DEPENDENTS`.
  - Key mappings: `BadRequest` -> `400 BAD_REQUEST`, `Fs::UnsafePath` -> `400 UNSAFE_PATH`, `Fs::ReservedName` -> `400 RESERVED_NAME`, `Fs::PathTooLong` -> `400 PATH_TOO_LONG`, `Fs::PermissionDenied` -> `403 PERMISSION_DENIED`, `Fs::ReadOnlyFs` -> `403 READ_ONLY_FS`, `NotFound` / `Fs::NotFound` -> `404 NOT_FOUND`, `Conflict` -> `409 CONFLICT`, `NoLibrary` -> `409 NO_LIBRARY`, `StaleVersion` -> `409 STALE_VERSION`, `HasDependents` -> `409 HAS_DEPENDENTS`, `Fs::CaseCollision` -> `409 CASE_COLLISION`, `Fs::Locked` -> `409 FILE_LOCKED`, `Fs::NewerSchema` -> `409 SCHEMA_TOO_NEW`, `TooLarge` -> `413 PAYLOAD_TOO_LARGE`, `UnsupportedMedia` -> `415 UNSUPPORTED_MEDIA_TYPE`, `Fs::DiskFull` -> `507 DISK_FULL`, `LibraryUnavailable` -> `503 LIBRARY_UNAVAILABLE`, `Fs::CorruptedJson` -> `500 CORRUPTED_FILE`, other IO -> `500 INTERNAL_ERROR`.
- Never discard write, close-after-write, or parse errors. Best-effort cleanup of temp files or non-critical cache writes are the only acceptable ignored results.

### 3.2 Async, Tokio, and Lock Ordering

- Never block Tokio worker threads with slow subprocesses or long IO, and never hold a `std::sync::Mutex` across `.await`, network calls, or subprocess spawns.
- **Subprocess and probe isolation:**
  - `AsyncJobExecutor` runs provider jobs via `spawn_blocking`, bounded by `settings.max_parallel_jobs` (default 2, clamped `1..=8`).
  - `RemoteState` (`src/remote.rs`) runs `CliTailscaleProbe::detect` and `OsSnapshot::collect` outside `self.inner` behind dedicated single-flight locks (`ts_probe_lock` and `os_refresh_lock`, always acquired BEFORE `self.inner`). `lan_gate`, `get_remote`, and `post_tailscale_funnel` check the fast-path cache first and offload misses to `tokio::task::spawn_blocking`.
  - `procutil::SystemCommandRunner::run` and `agent::run::RealRunner::run` write `stdin` on a concurrent thread while draining `stdout`/`stderr`, preventing 4 KiB Windows pipe deadlocks and preserving child `stderr` on early `BrokenPipe`.
  - `agent::detect::version` runs CLI `--version` checks with a 10 s tree-kill watchdog (`kill_tree`) and a 3-worker pool so wedged `.cmd` shims cannot stall startup.
- **Lock hierarchies (strictly acyclic):**
  - `RemoteState`: `ts_probe_lock` / `os_refresh_lock` -> `self.inner` (never reverse).
  - `JobStore`: `persist_lock` -> `self.jobs` (serialize JSON directly from borrowed `&[Job]` under `jobs`, drop `jobs`, write atomically while holding `persist_lock`).
  - `trash::reconcile`: acquires `fsutil::with_path_lock(&meta_path, ...)` per entry using canonical `staged_root(root)` + validated `token`. `StagingTx` does not hold `meta_path` across its lifetime because callers already hold outer entity locks.
- **Bounded memory:**
  - `JobStore` prunes finished jobs in memory to `MAX_PERSISTED_JOBS` (500) while retaining all active (`queued`/`running`) jobs.
  - `fsutil::path_lock` stores `Weak<Mutex<()>>`, prunes dead entries past 256 keys, and eagerly removes unreferenced entries when `with_path_lock` exits.

### 3.3 Filesystem, Locking, and Crash Safety

- Every untrusted ID or relative path passes through `fsutil::valid_name` (single segment, rejects Windows reserved names and trailing dots/spaces) and `fsutil::safe_join` (normalizes `\` to `/`, rejects drive prefixes and `..`, canonicalizes existing prefix, checks containment). Never join raw params with `Path::join`.
- JSON reads are UTF-8 BOM-tolerant (`0xEF 0xBB 0xBF`). Persisted JSON files carry optional `schema_version: 1` (`src/schema.rs`): missing/v0 migrates after backing up to `.carrel-backups/`; `> 1` fails with `409 SCHEMA_TOO_NEW` untouched; corrupted JSON backs up to `.carrel-backups/<file>.corrupt-<ts>.bak`.
- **Atomic durable writes:** `fsutil::write_atomic`, `write_json_atomic`, and `write_atomic_from_reader` write a same-directory temp file via `tempfile`, call `sync_all()`, and atomically replace the target with bounded backoff retries on Windows sharing/AV contention (`rename_retry`, `remove_file_retry`, `remove_dir_all_retry`).
- **Single-instance locks & startup recovery order:**
  - `LibraryLock::acquire` holds an OS advisory lock on `<library>/.carrel.lock` with PID/port/URL metadata in `<library>/.carrel.instance.json`.
  - `ConfigLock::try_acquire` holds a non-blocking OS advisory lock on `<config>/.carrel-cfg.lock`.
  - In `serve`, `run_startup_recovery` (`cleanup_stale_temps` + `trash::reconcile(..., true)`) runs ONLY after `state.enable_instance_lock(port)` AND `TcpListener::bind` succeed, so a second launch can never delete an active instance's temp or undo files.
- **Portable config fallback:** `config_dir()` honors `CARREL_CONFIG_DIR`, otherwise probes the OS config folder with a real `create_new` file test and falls back to `<exe dir>/carrel-data` (copying existing `config.json`) if the OS folder denies writes.
- **App-owned files:** Never write `progress.json`, `threads.json`, `materials.json`, `digest/index.json`, or `study/exam/attempts/` by hand.

### 3.4 Serde and wire types

- Wire types in `src/model.rs` mirror `docs/api.md`. Use `#[serde(default)]` for optional inputs, `skip_serializing_if = "Option::is_none"` for absent fields, and empty arrays rather than `null`.
- Reserve `serde_json::Value` for genuinely flexible payloads (`settings`, `providers`, `routing`, localized `Text`, lesson `content`). Timestamps are RFC 3339 ISO strings (`src/timeutil.rs`).

### 3.5 Boundaries, Security, and Streaming

- **Localhost & LAN gates:**
  - `api_headers` (`src/api/mod.rs`) enforces loopback `Host` (`127.0.0.1`, `localhost`, `::1`, `[::1]` via shared `http_util::host_name`), rejects non-loopback `Origin`, rejects `Origin: null` and `Sec-Fetch-Site: cross-site` (stopping sandboxed-iframe CSRF on multipart uploads), enforces `Content-Type: application/json` on POST/PUT/PATCH (exempting `/import`, `/import/inspect`, and `.../scans`), and adds `Cache-Control: no-store` and `X-Content-Type-Options: nosniff`.
  - Optional `--lan` listener (`src/api/listener.rs`) wraps the same router with Host allowlist (loopback + `remote.hosts` + live `OsSnapshot` interfaces/hostname + Tailscale MagicDNS), `Origin == Host`, `X-Carrel: 1` on writes, `carrel_device` cookie authentication, Funnel guest-only enforcement, and route scopes (`Public`, `Read`, `Study`, `LearnRead`, `Learn`, `Owner`).
- **Course file & asset boundaries:**
  - `GET /api/courses/:id/file?path=` serves course source material outside top-level `study/` (inline PDFs, slides, code, images) and rejects canonicalized paths whose top-level segment is `study` (case-insensitive) so exam answers and app-owned study files cannot leak.
  - `GET /api/courses/:id/lessons/:lid/asset?path=` rejects `progress.json` and `threads.json`; `GET /api/courses/:id/exam/asset?path=` restricts to `diagrams/`.
  - `courses::file_headers` neutralizes `.html`/`.htm` to `text/plain`, applies `default-src 'none'; style-src 'unsafe-inline'; img-src data:` on `.svg`, and applies `default-src 'none'; sandbox` on inline `.xml`.
- **Guest isolation:** Guest lesson progress, threads, tutor sessions (`|learner` key), exam attempts, scans, and diagram drills live strictly under `<config>/guests/<learner>/<course>/` (never in the library). `exam::Store::new_for_guest` reads shared `bank.json` from `bank_dir` and makes `add_misconceptions` a no-op so guests never mutate library files.
- **Streaming uploads & packages:**
  - API default body cap is 32 MiB (`DefaultBodyLimit::max`); `/import` and `/import/inspect` allow 300 MiB, `.../scans` allows 200 MiB, and course-content routes keep 4 MiB.
  - Multipart parts over 1 MiB (packages) or 32 MiB budget (scans) spill to owner-only temp files via `upload::TempUploadSpill` and stream via `PartReader` (`Read + Seek`) without reloading into RAM. Raw package uploads over 1 MiB also spill through `spill.begin("body", 1 << 20)`.
  - `packages::inspect::verify_manifest_only` verifies zip manifests and SHA-256 hashes in one O(1)-RAM pass; `open_package` verifies and reads entries in a single pass; `Store::save_scan_reader` streams scans through `fsutil::write_atomic_from_reader`.
- **SSE (`GET /api/events`):** Emits `: connected`, 20 s `: ping` heartbeats (`EventHub::spawn_heartbeat`), and live `job`, `job.log`, and `changed` events. Guests receive all `changed` events and only their own jobs; revoked devices disconnect on the next tick.
- **Embedded assets & release builds:** `rust-embed` embeds `./web/dist`, `./agent`, `./docs`, `./assets`, and `./atlases` directly from this crate (`build.rs` fails fast if any is absent). `./scripts/build.ps1` builds `web/` when its content hash stamp changes, compiles `cargo build --release`, copies `dist/carrel-windows-amd64.exe`, and sets Windows Medium integrity level via `icacls`. Tagged GitHub releases (`v*`) run `.github/workflows/release.yml` to build `web/dist` once and publish signed-checksum archives for Windows (`x86_64-pc-windows-msvc`), Linux (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`), and macOS (`aarch64-apple-darwin`, `x86_64-apple-darwin`), while `.github/workflows/ci.yml` runs web + Rust checks on Linux, macOS, and Windows.
- **Provider detection & model cache:** `src/agent/opencode.rs` persists discovered provider model catalogs in `<config>/models-cache.json` keyed by binary fingerprint (size + mtime), refreshing automatically when a CLI updates and clearing on `opencode`/`kilo` uninstall.
- **CLI retrieval & tools:** `src/main.rs` exposes `serve` (default), `doctor`, `validate`, `search`, `pages`, `recompute`, `pending`, `grade`, `render`, `crop`, `guide`, `visual guide`, `asset`, `icon`, `glossary add`, `bank add`, `tools status|install`, and `version`. `search` and `pages` refuse restricted courses before reading study files.

---

## 4. Nuxt 4, Vue 3 & TypeScript Best Practices

The frontend is a standalone Nuxt 4 SPA (`ssr: false`, hash mode, Pinia, `@nuxt/ui` v4, `@ui-sdk/vue`, `vccs`) under `./web/app/`, embedded from `./web/dist/`. Design tokens live in `web/app/assets/css/tokens.css` (and `docs/archive/web-DESIGN.md`).

1. **Tooling:** Bun only (`bun --cwd=web install --frozen-lockfile`, `bun --cwd=web run build`, `typecheck`, `test`, `check:bundle`, `check:structure`). `build` runs `nuxt generate && bun scripts/build-sw.ts && bun scripts/check-bundle.ts`; `typecheck` runs `nuxt typecheck`; `test` runs `vitest run`.
2. **Structure:** `<script setup lang="ts">`, typed props/emits; keep pure DOM/SVG/Markdown helpers in `web/app/lib/`, API client/types in `web/app/api/`, state in `web/app/stores/`, and lazy-load Tier B engines (`smiles-drawer`, `vega-lite`, `d3-geo`, `wavedrom`).
3. **XSS:** Every `v-html` SVG/HTML passes DOMPurify with an explicit allowlist (`web/app/lib/diagramSvg.ts`), enforced by `bun --cwd=web run check:structure`.
4. **Theme & print:** Use semantic tokens (`--surface`, `--ink`, `--rule`, `--primary`, `--diag-*`) only; no hardcoded `#fff`/`#000` outside print styles.
5. **i18n parity:** Use `$t('...')` for every visible string and add keys to both `web/app/i18n/en.ts` and `web/app/i18n/fr.ts` in the same change.
6. **Exam integrity:** While an attempt is `in_progress`, disable glossary popovers, redraw, and variant switching so no answer can leak.
7. **Contract sync:** Updating `src/model.rs` or any route requires updating `docs/api.md` and `web/app/api/types.ts` in the same change.
8. **Compose first:** Inspect `web/package.json` and `web/app/components/` before writing new UI. Compose `@nuxt/ui`, `@ui-sdk/vue`, and `vccs` instead of hand-rolling controls or SVG charts; write custom markup only when nothing installed fits.

---

## 5. Visual Engine & Agent Prompts

1. **Two-tier contract ([docs/visual-engine.md](docs/visual-engine.md)):**
   - Tier A (`plot`, `structure`, `crop`, `atlas`, `scene` in pure Rust; `d2` and legacy `puml` via managed/system CLIs) compiles to self-contained semantic `.svg` files.
   - Tier B (`chem`, `chart`, `geo`, `wave`) is validated server-side by `carrel-rs render`, rendered lazily in Vue, and cached as `<name>.svg` via `PUT /api/courses/:id/diagrams/cache` for print and `.carrel` export.
   - PDF extraction/cropping uses `pdf::production_engine(root)` (in-process native PDFium first, falling back to `CARREL_PDFIUM`/Poppler/mutool).
2. **SVG contract:** Adaptive `var(--diag-*, #fallback)` colors and semantic `data-label-id`, `data-region`, `data-term`, `data-math` attributes. Redraw variants are non-destructive (`--v<N>`); originals are never overwritten.
3. **Prompt registry (`src/agent/prompt.rs`):** Embeds local `./agent` and `./docs`. Only registered placeholders are allowed (`{{carrel}}`, `{{library_dir}}`, `{{course_dir}}`, `{{study_dir}}`, `{{course_json}}`, `{{languages}}`, `{{primary_language}}`, `{{mode}}`, `{{restricted_rules}}`, `{{formats_doc}}`, `{{materials}}`, `{{c4_style}}`, `{{ui_lang}}`, `{{today}}`); unknown `{{...}}` placeholders must fail. Preserve `## ` headings in `docs/formats.md` because `prompt.rs` slices job sections by heading.
4. **Restricted courses:** No autonomous read, search, or crop of restricted PDFs; the narrow tool list and `{{restricted_rules}}` apply on every agent path. Exam secrets (`key`, `rubric`, `model_answer`, `explanation`, `solution_diagram`) stay stripped while `in_progress`, and `Store::export` excludes `in_progress` attempts.
5. **Automatic & 1-click tool management:** Missing `d2`, `plantuml.jar` (when Java is present), and Windows Poppler binaries auto-install into `<configDir>/tools/` on first production use (unless `CARREL_NO_AUTO_INSTALL=1`), or explicitly via `carrel-rs tools install`, `POST /api/tools/{d2,plantuml,pdf}/install`, and Settings.

---

## 6. Explicit Antipatterns ("Never Do This")

| Antipattern | Why It Hurts | Do This Instead |
|---|---|---|
| `Path::join` on a raw `:id` or `?path=` | Path traversal / escape outside library or course | `fsutil::valid_name` + `safe_join` + canonical prefix check |
| Raw `fs::write` for persistent JSON/SVG/scans | Partial files on crash; Windows lock contention | `fsutil::write_atomic` / `write_json_atomic` / `write_atomic_from_reader` + `with_path_lock` |
| `println!`/`dbg!` in backend modules | Unstructured, pollutes CLI stdout, invisible in telemetry | `tracing::info!/warn!/error!` with structured fields |
| `.unwrap()`/`.expect()`/`panic!` in runtime handlers | Crashes the request with no JSON error | Return `Result<_, ApiError>` with typed context |
| Holding `std::sync::Mutex` across `.await`, network, or subprocesses | Deadlocks or freezes all LAN/HTTP callers | Drop guard first, use outer single-flight locks + `spawn_blocking` |
| Writing large subprocess `stdin` before reading `stdout`/`stderr` | Deadlocks on 4 KiB Windows pipes and drops `stderr` on `BrokenPipe` | Write `stdin` on a concurrent thread (`std::thread::scope`) |
| Reloading spilled multipart files with `fs::read` or decompressing zips twice | Doubles CPU and spikes RAM on 300 MiB uploads | Stream via `PartReader` (`Read + Seek`) and single-pass verification |
| Running startup temp/trash cleanup before acquiring locks and binding port | Second launch wipes an active instance's in-flight files or undo staging | Call `run_startup_recovery` only after `LibraryLock`, `ConfigLock`, and bind succeed |
| Serving `study/` from `/courses/:id/file` or un-sandboxed `.xml` | Leaks exam answer keys / allows inline XML script execution | Reject top-level `study/` on `/file`; set `default-src 'none'; sandbox` CSP on `.xml` |
| Allowing `Origin: null` on localhost | Enables sandboxed-iframe CSRF against multipart upload routes | Reject `Origin: null` and `Sec-Fetch-Site: cross-site` in `api_headers` |
| Leaving docs out of sync after changing routes, formats, or invariants | Next agent acts on stale memory and reintroduces bugs | Update the owning doc in `docs/` (and `AGENTS.md` if rules changed) in the same commit |
| Gating `pub` integration-test seams behind `#[cfg(test)]` | Breaks `tests/*.rs` compilation (integration tests link `lib` without `cfg(test)`) | Keep shared test seams `pub` on `carrel_rs` |
| Answering the SPA shell for a missing static asset | Browser parses HTML as JS/JSON and features silently vanish | 404 extension-bearing paths absent from `web/dist`; keep fallback for hash routes |
| Hardcoded light colors, untranslated strings, or un-sanitized `v-html` | Breaks dark mode, French parity, or opens XSS | Use `tokens.css`, update both `en`/`fr` locales, sanitize with DOMPurify |
| Hand-rolled SVG charts or bespoke controls when an installed component fits | Rebuilds the design system and adds bloat | Compose `@nuxt/ui`, `@ui-sdk/vue`, and `vccs` |

---

## 7. Health Checks / Ratchets

`./scripts/check.ps1` is the single mandatory gate command. It checks that local `web/dist/index.html` exists, then runs in order (stopping at first failure):

1. `cargo fmt --all -- --check`
2. `cargo check`
3. `cargo test` (unit + all integration contract suites)
4. `cargo clippy --all-targets -- -D warnings`
5. `bun --cwd=web run typecheck` (`nuxt typecheck`)
6. `bun --cwd=web run test` (`vitest run`)

Frontend builds (`bun --cwd=web run build`) also run `bun scripts/check-bundle.ts` against `web/bundle-budget.json`, and `bun --cwd=web run check:structure` enforces DOMPurify and zero `console.log`.

Add any new mandatory verification check to `./scripts/check.ps1`, never as a CI-only step. Keep all checks offline and deterministic using temp dirs, `tower::ServiceExt::oneshot`, and injected seams.
