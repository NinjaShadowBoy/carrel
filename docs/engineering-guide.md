# Carrel Rust Engineering Guide: Architecture, Best Practices & Antipatterns

This handbook describes how `_carrel-rs` is structured and what every contributor and agent must follow. Keep it updated whenever module boundaries, locking rules, error contracts, or check gates change (see [../AGENTS.md](../AGENTS.md#project-memory--living-documentation-auto-maintenance)).

---

## 1. Crate/Module Architecture & Dependency Rules

One Cargo workspace: the headless Carrel crate at the root (`src/lib.rs` + `src/main.rs`) plus the Tauri desktop shell in `src-tauri/`. The root crate keeps an acyclic dependency DAG; a module may use modules in the same or a lower layer, never upward (`grep -rn "crate::api" src/ --exclude-dir=api` returns 0 hits). `src-tauri` depends only on the root crate's public library API and Tauri.

```
Layer 4 (Entry):         src/main.rs + src/cli/{mod,commands,serve}.rs  CLI (clap), serve wiring,
                                                                        sandbox/tools cmds, shutdown
                         src-tauri/src/main.rs                          Tauri 2.13 window + desktop lifecycle
                         src/server.rs                                  shared serve lifecycle: locks, bind,
                                                                        recovery, router, LAN gate, handle
                               |
Layer 3 (Transport):     src/api/{mod,app,chat,courses,lessons,         HTTP routes, middleware, headers,
                                  lesson_detail,course_cards,           ApiError, SSE events, LAN gate,
                                  content_routes,authoring_routes,      streaming uploads & packages
                                  lifecycle_routes,exam,
                                  exam_extra_routes,jobs,
                                  package_routes,remote_routes,
                                  scenarios,
                                  system_routes,tools_routes,
                                  analytics,usage,changelog,
                                  events,event_hub,http_util,
                                  listener,static_files,upload}.rs
                               |
Layer 2 (Orchestration): src/app.rs                                     AppState, library snapshot & lock
                         src/jobs/{mod,store,queue,handlers,            JobStore, LiveJobBuffer, CancelToken,
                                   failover,digest,installer,           failover, async worker queue
                                   provider}.rs
                               |
Layer 1 (Domain):        src/library.rs (+ library/)                    course/lesson reads, merge, validation
                         src/exam/{mod,types,store,summary,             attempt allowlist, FSRS-5, matchers,
                                   fsrs,grade,grading}.rs               hybrid grading
                         src/sandbox/{mod,presets,harness}.rs           Kiri/Podman/Docker OCI presets, stdin-tar, nonce
                         src/scenario/{mod,types,loader,patch,oracle}.rs multi-file interview scenarios, pure-Rust diff, oracle gate
                         src/workspace/{mod,editors,mount,snapshot}.rs  hybrid host workspace, editor argv, devcontainer, tar snapshot
                         src/remote.rs (+ remote/{cli,controller}.rs)   single-owner devices & Tailscale-Serve
                         src/agent/{mod,prompt,run,stream,detect,       CLI adapters + ureq HTTP runner,
                                    fallback,opencode,http}.rs          ActivityDetail, model cache
                         src/visual.rs (+ visual/)                      D2, PDF crop, structure, validate
                         src/pdf.rs (+ pdf/)                            native PDFium + Poppler/mutool fallback
                         src/search.rs                                  in-memory BM25 course index
                         src/tutor.rs                                   per-lesson tutor sessions, ThreadStatus
                         src/materials.rs, src/digest.rs                role classification, PDF digests
                         src/icons.rs                                   course SVG sanitizer
                         src/analytics.rs, src/telemetry.rs             JSONL usage analytics & diagnostics
                         src/doctor.rs                                  live `carrel-rs doctor` health probes
                               |
Layer 0 (Foundation):    src/model.rs                                   wire types & JobKind enum
                         src/config.rs                                  OS config dir & portable fallback
                         src/event_hub.rs                               broadcast SSE hub (cap 1024, ping/resync)
                         src/fsutil.rs                                  path jail, fsync atomic IO, path locks
                         src/lock.rs                                    LibraryLock + ConfigLock OS locks
                         src/schema.rs                                  schema_version checks & backups
                         src/procutil.rs                                CancelToken, process_group(0), HTTP retry
                         src/timeutil.rs                                RFC 3339 timestamps & parsing
```

- **Hard boundary:** Foundation modules (`model`, `config`, `event_hub`, `fsutil`, `lock`, `schema`, `procutil`, `timeutil`) and domain modules never import `app`, `api`, or `cli`. Only `api` knows HTTP; `cli` owns clap parsing and `server` owns listener lifecycle.
- **Shared serve lifecycle:** `src/server.rs` is the single boot implementation (`start(StartOptions) -> StartOutcome`, `ServerHandle::shutdown`, `init_tracing`, browser opener). `carrel-rs serve` and `src-tauri` must both call it instead of duplicating lock/bind/recovery/router code.
- **Tauri shell:** `src-tauri/` is a thin desktop crate (`tauri 2.13` + `tauri-build`) that depends on the root crate, starts the server on an ephemeral loopback port (`port: 0`), and loads `http://127.0.0.1:<port>/` in a native resizable window (`inner_size(1280.0, 860.0)`, `min_inner_size(320.0, 480.0)`, `resizable(true)`). It must not reimplement API or storage logic, and it must keep the loopback origin so `api_headers`, cookies, and SSE keep working unchanged.
- **Handlers stay thin:** Decode and validate extractors, call domain/orchestration helpers, and encode the response. Keep `src/api/mod.rs` to router assembly, `ApiError` mapping, and shared middleware (`api_headers`, `require_library`).
- **One responsibility per module:** A file `x.rs` keeps the public types and entry points and re-exports the rest from private submodules in `x/`, so callers never depend on the split. Examples: `agent/stream/` has one parser per provider, `agent/run/command.rs` one function per provider CLI, `library/exam_bank/` one file per kind of check, and `jobs/handlers/` keeps tutor and grading steps out of the main job flow. Split route groups by feature (`chat.rs`, `lifecycle_routes.rs`, `exam_extra_routes.rs`, `package_routes.rs`, `tools_routes.rs`, etc.).
- **Frontend mirrors the backend:** `web/app/api/types.ts` and `web/app/api/client.ts` implement the contract in `docs/api.md`; components never call raw `fetch('/api/...')` except for static asset text. `src/model.rs` mirrors those wire types.
- **Shared state is passed, not global:** `AppState` holds an `RwLock<LibrarySnapshot>`, `loaded` flag, `LibraryLock`, sandbox handle, and detector seams. Clone its `Arc`s on request paths, never the underlying library data.

---

## 2. Observability & Debugging Contract

Plain `println!`/`eprintln!` disappear on Windows or corrupt stdout that AI agents parse. Use `tracing` events with structured fields everywhere in runtime code.

1. **Tracing setup:** `cli` installs a `tracing_subscriber` registry combining the fmt layer with `TraceRingLayer`.
2. **Request correlation:** `api_headers` accepts a validated inbound `X-Request-Id` or generates `req-<hex>`, echoes it in the response header, wraps the handler in an `api_request` span carrying `request_id`, and emits one `http request` event with `component = "http"`, `method`, `path`, `status`, and `duration_ms`.
3. **Ring buffer, JSONL telemetry, and analytics:**
   - `POST /api/debug/client-error` writes scrubbed browser/Vue errors into the 500-entry ring buffer and appends them to `<configDir>/logs/carrel.jsonl` (`src/telemetry.rs`, 5 MB rotation, 3 backups).
   - `TraceRingLayer` mirrors `WARN`/`ERROR` events and `INFO` `http request` events into the same ring and JSONL sink using `sink = "jsonl"` / `sink = "client_error"` markers to prevent recursion.
   - `GET /api/debug/logs` returns `log_file` and filters by `level`, `component`, `request_id`, and `limit`.
   - Finished jobs append structured events to `<configDir>/jobs/analytics.jsonl` (`src/analytics.rs`), feeding `GET /api/analytics` (with `group_by`, `daily_activity`, `prompt_cache_hit_ratio`, `prev_totals`, `by_status`, `by_tier`, and optional `usage_by_provider`/`usage_by_model`). `serve` runs `startup_backfill` once on startup. `GET /api/learning-analytics` aggregates non-restricted `study/` metadata read-only with zero secret fields.
4. **Live diagnostics (`carrel-rs doctor`):** `doctor::command` reports config/log/tool/runtime paths, live D2, PDF tool, AI CLI probes, `Sandbox:` runtime + cached presets status, JSON `schema_version` health, library lock status, backups, and the last 5 scrubbed `WARN+` JSONL entries.
5. **Privacy:** Log IDs, counts, durations, status codes, and concise errors only. Never log tokens, cookies, pairing codes, HTTP API keys, raw student answers, or PDF dumps; redact before emitting (`agent::http::redact_secret`).

---

## 3. Rust Backend Best Practices

### 3.1 Error model

- Define typed crate-local error enums with `thiserror` (`FsError`, `LibraryLockError`, `PackageError`, `SandboxError`) and wrap them at the transport boundary in `ApiError` (`src/api/mod.rs`).
- Propagate with `?` and path/operation context. Never use `.unwrap()`, `.expect()`, or `panic!` in non-test runtime paths.
- `ApiError::into_response` maps errors centrally to HTTP status and `{"error", "code", "message", "hint"}` (plus `dependents` + `count` on `409 HAS_DEPENDENTS`), including `503 SANDBOX_UNAVAILABLE` when Docker/Podman or a required preset image is missing.
- Never discard write, close-after-write, or parse errors.

### 3.2 Async, Tokio, Live Streaming & Lock Ordering

- Never block Tokio worker threads with slow subprocesses or long IO, and never hold a `std::sync::Mutex` across `.await`, network calls, or subprocess spawns.
- **Job execution & cancellation:**
  - `src/jobs/queue.rs` runs provider jobs via `spawn_blocking`, bounded by `settings.max_parallel_jobs` (default 2, clamped `1..=8`).
  - `CancelToken` (`src/procutil.rs`) kills active subprocess trees (`std::os::unix::process::CommandExt::process_group(0)` sending `TERM` -> 300 ms -> `KILL` on `-pgid` with zero `unsafe`; `taskkill /T /F` on Windows) and is re-checked after semaphore acquire and before failover. Default timeouts: `5 min` fast/`no_tools`, `30 min` agentic.
  - `LiveJobBuffer` (`src/jobs/store.rs`) buffers live `ActivityDetail` deltas in memory (`MAX_LIVE_LOG_ENTRIES = 2000`, coalesced at `60 ms / 256 B`). `jobs/store.json` persists on lifecycle transitions only (capped at `MAX_PERSISTED_LOG_ENTRIES = 250`, `<=2 KiB` previews). `GET /api/jobs` strips `job.log`; `GET /api/jobs/{id}` merges live buffered entries.
  - `materials.digest` continuation batches dispatch through `enqueue_async`.
- **Subprocess & probe isolation:**
  - `RemoteState` (`src/remote.rs`) runs `CliTailscaleProbe::detect` and `OsSnapshot::collect` outside `self.inner` behind dedicated single-flight locks (`ts_probe_lock`, `os_refresh_lock` -> `self.inner`).
  - `agent::detect` guards `DetectCache::in_flight` with a Drop guard so panics or spawn failures never deadlock waiters.
  - `procutil::SystemCommandRunner::run` and `agent::run` write `stdin` on a concurrent thread while draining `stdout`/`stderr`.
- **Lock hierarchies (strictly acyclic):**
  - `RemoteState`: `ts_probe_lock` / `os_refresh_lock` -> `self.inner`.
  - `JobStore`: `persist_lock` -> `self.jobs`.
  - `Config` RMW mutations lock the config path before read-modify-write.
- **Bounded memory:** `JobStore` caps finished jobs in memory at `MAX_PERSISTED_JOBS` (500) while retaining all active jobs. `fsutil::path_lock` stores `Weak<Mutex<()>>` with dead-entry pruning.

### 3.3 Filesystem, Locking, and Crash Safety

- Every untrusted ID or relative path passes through `fsutil::valid_name` and `fsutil::safe_join` (normalizes separators, rejects drive prefixes and `..`, canonicalizes existing prefix, checks containment).
- JSON reads are UTF-8 BOM-tolerant (`0xEF 0xBB 0xBF`, including `exam/store.rs`). Persisted JSON files carry optional `schema_version: 1` (`src/schema.rs`); corrupted JSON backs up to `.carrel-backups/<file>.corrupt-<ts>.bak`. Pre-delete snapshots live in `.carrel-backups/` (no `.carrel-staged/` or 15 s staged undo).
- **Atomic durable writes:** `fsutil::write_atomic`, `write_json_atomic`, and `write_atomic_from_reader` write a same-directory temp file, call `sync_all()`, and atomically replace the target with bounded backoff retries on Windows sharing violations.
- **Single-instance locks & startup recovery order:** `LibraryLock::acquire` holds `<library>/.carrel.lock` (metadata in `.carrel.instance.json`); `ConfigLock::try_acquire` holds `<config>/.carrel-cfg.lock`. On Unix, `Drop` releases the lock without unlinking the file. In `serve`, `run_startup_recovery` runs ONLY after locks and `TcpListener::bind` succeed.
- **App-owned files:** Never write `progress.json`, `threads.json`, `materials.json`, `digest/index.json`, or `study/exam/attempts/` by hand.

### 3.4 Boundaries, Security, Sandbox & Streaming

- **Localhost & LAN gates:**
  - `api_headers` (`src/api/mod.rs`) enforces loopback `Host`, rejects non-loopback `Origin`, `Origin: null`, and `Sec-Fetch-Site: cross-site`, enforces `Content-Type: application/json` on JSON writes, and adds `Cache-Control: no-store` and `X-Content-Type-Options: nosniff`.
  - Optional `--lan` listener (`src/api/listener.rs`) wraps the same router for single-owner paired phones (`read`/`study` scopes, no guests/invites/Funnel). `POST /api/chat/turn` is `Scope::Study`; `GET /api/courses/:id/search` is `Scope::Read`; `POST .../exam/attempts/:aid/run` and `POST /api/tools/sandbox/pull` are strictly `Scope::Owner`.
- **Practical Exam Sandbox (`src/sandbox/`):**
  - Runtime detection (`RuntimeInvocation`) supports `kiri` CLI, `docker --context kiri`, `podman`, and `docker`, preferring a running daemon (`kiri` -> `podman` -> `docker`). Host runtime invocations preserve `HOME`, `XDG_RUNTIME_DIR`, `DOCKER_HOST`, `DOCKER_CONTEXT`, and `DOCKER_CONFIG` (no `env_clear()` on the client process); container isolation stays strictly via `--env`.
  - Zero bind mounts: student code and harness are packed via the `tar` crate in memory and piped over stdin via `procutil`.
  - Zero host-OS fallback: returns `503 SANDBOX_UNAVAILABLE` if `kiri`/`podman`/`docker` or the preset image is absent. `POST /api/sandbox/recheck` (Owner-only, library-free) busts the 30 s cache and returns enriched `SandboxStatus` (`context`, `os`, `reason`, `error_detail`, `detected_runtimes`, `preset_details`; binary paths omitted).
  - Lockdown flags: `--rm --name carrel-run-<uuid> --network=none --read-only --cap-drop=ALL --security-opt=no-new-privileges:true --user=65534:65534 --pids-limit --memory --memory-swap --cpus=1.0 --tmpfs /work:rw,nosuid,nodev,size=128m`. On unknown-flag rejection (e.g. Kiri), retries once dropping **only** `--memory-swap=...`; core security flags are never dropped.
  - 14 compiled stock presets across 11 unique images (deduplicated `image inspect`; `TODO(digest-pinning)` until multi-arch digests are fetched on a networked host): existing 6 (`python`, `sql`, `c-gcc`, `rust`, `java-jdk`, `elixir`), Tier 1 (`cpp`, `javascript`, `typescript`, `go`, `bash`), Tier 2 (`php`, `ruby`, `csharp`); `sql-postgres` deferred. Every bootstrap sets `TMPDIR=/work/tmp`; JVM sets `-XX:-UsePerfData -XX:+UseSerialGC -XX:MaxRAMPercentage=75.0`; Node sets `NODE_OPTIONS=--max-old-space-size=192`; Go/Ruby/.NET set offline writable `/work/*` caches. `64 KiB` code/output cap, 128-bit `getrandom` anti-spoof nonce, global concurrency semaphore, opt-in `settings.practical_runner_enabled` (default `false`).
- **Approach F Interview Workspaces (`src/scenario/` + `src/workspace/`):**
  - Materializes only public files (`repo/`, `public_tests/`, `ticket*.md`, `attachments/`) outside `<library>` and `study/`, validating IDs via `fsutil::valid_name` + `safe_join`, rejecting all symlinks and forbidden dirs (`.git`, `node_modules`, `target`, `.venv`), and never reading or mounting `private/`.
  - Optional dev-server container args bind-mount only the materialized workspace (optional `:Z` + `--userns=keep-id`), expose loopback-only `-p 127.0.0.1:<host>:<container>`, set `--cap-drop=ALL --security-opt=no-new-privileges:true --pids-limit --memory --cpus HOME=/work TMPDIR=/work/tmp` (optional `CHOKIDAR_USEPOLLING=true`), default to `--network=none` unless `allow_network_for_setup`, and never pass `--network=host`.
  - `EditorKind` (`vscode`, `cursor`, `zed`, `neovim`, `sublime`, `intellij`, `pycharm`, `webstorm`, `emacs`) spawns detected binaries directly via argv (never arbitrary shell commands); `generate_devcontainer_json` emits `.devcontainer/devcontainer.json`.
  - `oracle.patch` validation rejects traversal, binary diffs, symlink/submodule modes, and case-insensitive edits to `public_tests/`/`hidden_tests/`/`private/`; `verify_scenario_oracle` runs the two-phase Baseline + Oracle solvability gate. `SECRET_FIELDS` strips `oracle_patch`, `hidden_tests`, `solution_notes`, and `grading` while attempts are unfinished.
- **Chat Turn Boundary (`src/api/chat.rs`):**
  - `64 KiB` body limit, static 17-tool `ALLOWED_TOOLS` allowlist, rejects client `system` role, blocks restricted-course search (`403`).
  - Streams via `src/agent/http.rs` when configured; CLI fallback routes `claude --tools ""` or runs `codex`/`opencode` inside an empty temporary `cwd` with read-only sandbox.
- **Course file & asset boundaries:** `GET /api/courses/:id/file` blocks top-level `study/`; lesson `/asset` blocks `progress.json` and `threads.json`; inline `.svg`/`.xml` responses set restrictive CSP headers (`default-src 'none'; sandbox` on `.xml`). `--web-dir` rejects encoded absolute and traversal paths.
- **Streaming uploads, packages & NotebookLM export:** `/import` and `/import/inspect` stream up to 300 MiB via `TempUploadSpill` and single-pass SHA-256 verification; `export.rs` streams `.carrel` ZIPs without 300 MiB RAM buffering; package import invalidates the `search` cache. `src/library/notebook_export.rs` (`GET /api/courses/:id/export/notebook?format=txt|md`, `Scope::Owner`) emits a trust-tiered single-file context dump, refusing restricted courses (`403`) and redacting `in_progress` attempts plus bank prompts/secrets during active exams.
- **SSE (`GET /api/events`):** `src/event_hub.rs` (capacity `1024`) emits `: connected`, 20 s `event: ping\ndata: {}\n\n`, live `job`, `job.log` (with `ActivityDetail`), `job.usage`, `changed`, and explicit `{"type":"resync"}` on subscriber lag. `EventHub::close()` signals a `tokio::sync::watch` channel during graceful shutdown so open SSE streams end immediately instead of hanging `axum::serve`.
- **Embedded assets:** `build.rs` sorts selected SPA files into one byte array with an offset table and compresses text if gzip saves space. See [build variants](#build-variants). Agent templates are selected separately. Rust includes `docs/formats.md` for prompt assembly.
- **CLI retrieval & tools:** `src/cli/` exposes `serve` (default; supports `--library`, `--no-library`, `--port`, `--web-dir`, `--no-browser`, `--lan`), `doctor`, `validate`, `search`, `pages`, `recompute`, `pending`, `grade`, `render`, `crop`, `guide`, `visual guide`, `glossary add`, `bank add`, `tools status|install`, `sandbox status|pull`, and `version`.

---

## 4. Nuxt 4, Vue 3 & TypeScript Best Practices

The frontend is a standalone Nuxt 4 SPA (`ssr: false`, hash mode, Pinia, `@nuxt/ui` v4, `@ui-sdk/vue`, `vccs`) under `./web/app/`, embedded from `./web/dist/`. Design tokens live in `web/app/assets/css/tokens.css`.

1. **Tooling:** Bun only (`bun --cwd=web install --frozen-lockfile`, `build`, `typecheck`, `test`, `check:bundle`, `check:structure`).
2. **Structure & lazy loading:** `<script setup lang="ts">`, typed props/emits; keep pure helpers in `web/app/lib/`, API client/types in `web/app/api/`, state in `web/app/stores/`. Lazy-load `CodeEditor.vue` (CodeMirror 6 + Lezer/`@codemirror/legacy-modes` packs incl. `go`, `ruby`, `csharp`, `php`), `AssistantPanel.vue`, and `CommandPalette.vue` (keep `mod+j` and `mod+k` registered in `app.vue`), serve `TechIcon.vue` icons lazily from `web/public/tech/*.svg` (18 official SVGs — Devicon `-original.svg` + `libracoder/kiri` mark, zero eager glob / zero `v-html`), and keep `vccs` imports strictly inside lazy route components under `web/app/components/analytics/`; `web/scripts/check-bundle.ts` enforces zero `@codemirror|EditorView|lezer` leakage and tracks `entryJsGzip` against `web/bundle-budget.json`.
3. **Responsive layout & shell feedback:** Use `min-height: 100dvh` (after `100vh` fallback) and `overflow-x: clip` on `body` (`base.css`) so sticky elements keep working. Measure the lesson container `<main>` via `ResizeObserver` (`tocWide >= 980px`, `wide >= 1120px`, mobile TOC `UPopover`) instead of `useMediaQuery` to avoid sidebar + assistant squeeze and `max-width` feedback loops. `AppHeader.vue` exposes a `<960px` mobile nav `UPopover`, `AssistantPanel.vue` overlays at `<=1200px`, `TaskQueueBar.vue` wraps (`min-height: 36px; height: auto`), and `ToastHost.vue` keeps `error` toasts persistent (`duration: 0`) while auto-dismissing `ok`/`info` after `4500 ms`.
4. **Unified Action Registry:** `web/app/lib/actions.ts` defines the single declarative registry of 17 domain tools shared by In-App Chat, `CommandPalette.vue`, and WebMCP, executing through `web/app/api/client.ts` and Pinia stores with 3 confirmation tiers (Tier 0 auto, Tier 1 auto + Undo pill, Tier 2 Proposal Card) and active-exam lockout.
5. **Shared timer & XSS:** Use the refcounted `web/app/lib/now.ts` timer (0 timers idle). Every `v-html` SVG/HTML passes DOMPurify (sanitizing *after* KaTeX hydration in `DiagramFigure.vue`), enforced by `bun --cwd=web run check:structure`.
6. **Theme & i18n parity:** Use semantic tokens (`--surface`, `--ink`, `--rule`, `--primary`, `--diag-*`, `--code-*`) only; add every new UI string to both `web/app/i18n/en.ts` and `web/app/i18n/fr.ts`.
7. **Exam integrity:** While an attempt is `in_progress`, disable glossary popovers, redraw, variant switching, and chat `search_course`/lesson-reading tools. Guard `Alt+ArrowLeft/Right` inside `.cm-editor`.
8. **Contract sync:** Updating `src/model.rs` or any route requires updating `docs/api.md` and `web/app/api/types.ts` in the same change.
9. **Compose first:** Compose `@nuxt/ui`, `@ui-sdk/vue`, and `vccs` before writing custom markup.

---

## 5. Visual Engine & Agent Prompts

1. **Lean visual pipeline ([docs/visual-engine.md](visual-engine.md)):**
   - `.d2`, `.puml` and Tier A `.fig.json` (`atlas`, `plot`, `scene`, `structure`, `crop`) compile to semantic `.svg` files on the server. Tier B (`chem`, `chart`, `geo`, `wave`) is validated by `carrel render` and drawn lazily in the browser (`web/app/lib/engines/`). Each browser library stays in its own chunk. PlantUML needs Java; when Graphviz is missing (except on Windows) Carrel passes `-Playout=smetana`, PlantUML's built-in layout.
   - PDF extraction/cropping uses `pdf::production_engine(root)` (native PDFium first, falling back to Poppler/mutool).
2. **SVG contract:** Adaptive `var(--diag-*, #fallback)` colors and semantic `data-label-id`, `data-region`, `data-term`, `data-math` attributes.
3. **Prompt registry (`src/agent/prompt.rs`):** Embeds local `./agent` and `./docs`. Only registered placeholders are allowed; unknown `{{...}}` placeholders fail loudly. Preserve `## ` headings in `docs/formats.md` because `prompt.rs` slices job sections by heading.
4. **Restricted courses:** No autonomous read, search, or crop of restricted PDFs; `course.restricted` combines with `|=`. Exam secrets stay stripped via `AttemptStatus` allowlist guard.

---

## 6. Explicit Antipatterns ("Never Do This")

| Antipattern | Why It Hurts | Do This Instead |
|---|---|---|
| `Path::join` on a raw `:id` or `?path=` | Path traversal / escape outside library or course | `fsutil::valid_name` + `safe_join` + canonical prefix check |
| Raw `fs::write` for persistent JSON/SVG/scans | Partial files on crash; Windows lock contention | `fsutil::write_atomic` / `write_json_atomic` / `write_atomic_from_reader` + `with_path_lock` |
| Upward `crate::api` imports from domain/foundation | Breaks acyclic DAG and couples core to HTTP | Put shared types/hubs in `src/event_hub.rs` or lower modules |
| Running host compilers behind HTTP routes | Arbitrary code execution on host OS | Run inside `src/sandbox/` hardened OCI containers with stdin-tar and zero fallback |
| Bind-mounting host dirs into sandbox containers | Risks exposing `<library>`, `$HOME`, or `bank.json` | Pack code + harness into stdin-tar in memory |
| `println!`/`dbg!` in backend modules | Unstructured, pollutes CLI stdout, invisible in telemetry | `tracing::info!/warn!/error!` with structured fields |
| `.unwrap()`/`.expect()`/`panic!` in runtime handlers | Crashes the request with no JSON error | Return `Result<_, ApiError>` with typed context |
| Holding `std::sync::Mutex` across `.await`, network, or subprocesses | Deadlocks or freezes all LAN/HTTP callers | Drop guard first, use outer single-flight locks + `spawn_blocking` |
| Unlinking lock files inside Unix `Drop` | Split-inode concurrent lock race | Release flock/advisory lock without unlinking |
| Importing CodeMirror 6 eagerly | Bloats `entryJsGzip` | Lazy-load via dynamic `import()` (enforced by `check-bundle.ts`) |
| Sanitizing SVG before KaTeX hydration | Reopens post-DOMPurify XSS inside `<foreignObject>` | Run DOMPurify *after* KaTeX hydration |
| Leaving docs out of sync after changes | Next agent acts on stale memory | Update the owning doc in the same commit |

---

### Build variants

`slices.txt` assigns permanent bit numbers. Bits 0 through 7 select `assistant`, `analytics`, `packages`, `notebook`, `changelog`, `rewards`, `quotas` and `rounds` respectively. Bit 8 belonged to the removed `anatomy` figures; never reuse it. A reader without `rounds` (quick practice) still renders quizzes inline. Append new bits and mirror them in both Cargo manifests. The study reader, quizzes, exams, progress, provider execution and offline reader remain shared.

The [build scripts](../README.md#choose-a-build) accept `all` (default), `none`, comma-separated names or a hex mask. They pass matching Cargo features to the server and shell. For direct builds, generate the matching UI first. For example, on Linux:

```sh
CARREL_SLICES=rewards,assistant bun --cwd=web run build
cargo test --no-default-features --features rewards,assistant --test slice_contract
CARREL_SLICES=none bun --cwd=web run build
cargo test --no-default-features --test slice_contract
bun --cwd=web run build
```

Full output lives in `web/dist/`. For a subset, Nuxt prepares `web/.variants/<mask>/app/` before discovery. The `includeSource` filter in `web/scripts/slices.ts` excludes disabled modules from typechecking and auto-imports. Paired, standalone `#slice name` and `#end name` comments delimit conditional TypeScript, template and CSS sections. The service worker builder writes the mask into the selected `dist/slices.txt`. Cargo rejects a missing or mismatched stamp. Run builds sequentially because Nuxt shares intermediate caches.

Local packages include the mask after the platform. Release CI reads the built UI stamp and places the mask before the platform suffix in CLI archives so existing updaters can still match them. Signed Tauri installers retain their platform naming and use the full build.

Development builds report `<workspace version>+git.<short HEAD>` through the CLI and app. With changelog enabled, the build prepends up to 30 non-merge commit subjects since the matching version tag, or recent history if that tag is unavailable. A matching tag at HEAD or an export without Git uses the workspace version and checked-in notes. No build rewrites manifests, creates tags or edits library data. The signed updater uses the release version.

### Releasing Carrel

Choose a fresh workspace version and align the web manifest, Cargo lockfile and changelog. Increment the patch number for follow-up fixes. Changelog entries are read by students after an update: one short line for each thing they will notice, with no drawing details, internals or file formats. Run the verification gate and commit the changes. Build the matching release locally with `./scripts/build.sh --all` on Linux or `./scripts/build.ps1 -All` on Windows. Push the branch and its matching `v<version>` tag. The branch triggers CI on main. The tag starts the release workflow.

The Tauri jobs attach signed desktop builds to a draft. The publish job checksums the final desktop filenames together with the masked CLI archives, uploads the archives and checksum list, then publishes the draft. Check the workflow result, updater metadata, asset digests and platform downloads before reporting success. Keep GitHub Actions pinned to full commit hashes and use supported hosted runners. Linux binaries are built inside an `ubuntu:22.04` container and checked by `scripts/check-glibc.sh` ([why](DECISIONS.md)); keep both when changing the workflow.

Prefer a new version: installed apps are never offered a rebuilt one under the same number. To replace a release anyway, back up its files, return it to draft (`gh release edit <tag> --draft=true`), then force-push the tag. If it stays public, each desktop job creates its own draft.

If the publish job is skipped solely because macOS jobs failed or were cancelled, follow the platform policy in [AGENTS.md](../AGENTS.md#finishing-changes). Download the signed draft assets and successful standalone archives from the same tag run. Verify Linux and Windows installers, updater entries and signatures. Use the publish job’s checksum and release notes steps with the available archives, omit unavailable downloads from the notes, upload the archives and checksum list, then publish the draft and verify the downloads. When retrying other failures, target the individual Linux or Windows job ID.

Source is MIT and binaries are GPL-3.0-only ([why](DECISIONS.md)). Archives and installers must carry both license texts, `THIRD_PARTY_NOTICES.md` and `THIRD_PARTY_LICENSES.txt`, and the release tag must stay public: it is the source offered for that binary. After changing dependencies, run `python3 scripts/third_party_licenses.py` and commit the result.

### The landing page

`site/` is the website at <https://carrel.alexabena.space/>: `page.html`, its words in `text/<language>.ts`, `style.css`, and `main.ts`, which draws Butler with the app's own rig and figure. `site/publish.sh --build` writes the site to `site/dist/` for a local look (`python3 -m http.server -d site/dist`); `site/publish.sh` also pushes it to the `gh-pages` branch, which GitHub Pages serves.

- Each language is its own page (`/` in English, `/fr/`, `/es/`...), so search engines and link previews see it. `/` sends visitors to the first of their browser's languages the site has, unless they chose one from the menu. The other pages never redirect.
- `text/en.ts` is the original. Change a sentence in every language in the same commit; `web/tests/site-languages.test.ts` catches missing ones. To add a language, translate that file and list it in `build.ts`.
- For search engines, `build.ts` writes each page's canonical address, translations and [schema.org](https://schema.org) facts, plus `sitemap.xml`, `robots.txt` and `404.html`. `title` and `description` in `text/` are what search results show: at most 60 and 160 characters, in words students search for. `shareTitle` is the line shown for shared links. Only claim what the page says: no invented ratings.
- `style.css` is written into every page, so there is no separate file to wait for. After replacing the film, update its date and length in `facts()`.
- `site/publish.sh` waits until the new pages are up, then sends their addresses to IndexNow, which Bing, Yandex and others read. Google finds changes through the sitemap.
- `bun site/share.ts` redraws the pictures shown for shared links. Run it after changing Butler or the top of the page, then build again.
- `site/CNAME` holds the custom domain. Publishing replaces everything on `gh-pages`, so without that file GitHub drops the domain. Change the domain there, not only in the GitHub settings.
- Download links are written into the page and refreshed from the latest GitHub release by file name ending. Keep those endings stable. After a release, update `RELEASE` in `site/build.ts` too, for visitors whose browser cannot reach the GitHub API.
- Screenshots and the film show an invented demo course. Never use a real library or real course slides there.
- The film uses the app's piano track, so keep its [credit](study-engagement.md#audio) on the page.

## 7. Health Checks / Ratchets

`./scripts/check.ps1` (Windows) and `./scripts/check.sh` (Linux) run the mandatory gate (stopping at first failure); `./scripts/build.ps1` / `./scripts/build.sh` build release binaries and `./scripts/dev.sh` runs full-stack hot reload (compile-then-swap Rust + Nuxt HMR):

1. `cargo fmt --all -- --check`
2. `cargo check`
3. `cargo test` (unit + all integration contract suites)
4. `cargo clippy --all-targets -- -D warnings`
5. `cargo check -p carrel-tauri` (desktop shell; `check.sh` auto-skips when WebKitGTK dev packages are absent, `check.ps1 -SkipTauri` skips it on Windows)
6. `bun --cwd=web run typecheck` (`nuxt typecheck`)
7. `bun --cwd=web run test` (`vitest run`)

Frontend builds (`bun --cwd=web run build`) also run `bun scripts/check-bundle.ts` against `web/bundle-budget.json` (including the `codemirror` entry-bundle guard), and `bun --cwd=web run check:structure` enforces DOMPurify and zero `console.log`. Keep all checks offline and deterministic using temp dirs, `tower::ServiceExt::oneshot`, and injected seams.
