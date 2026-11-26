# Carrel Rust Engineering Guide: Architecture, Best Practices & Antipatterns

This handbook defines how the Rust port is structured and what every contributor
must follow. It rewrites the Go engineering guide for Rust + Axum: invariants
carry over, Go syntax does not. Features this slice lacks are labelled
**not ported yet** — rules without implementations yet.

---

## 1. Crate/Module Architecture & Dependency Rules

One binary crate with an acyclic dependency DAG. A module may only use modules
in the same or a lower layer — never upward.

```
Layer 4 (Entry):      src/main.rs                         CLI, server boot
                            │
Layer 3 (Transport):  src/api/{mod,app,courses,lessons,authoring_routes,
                              content_routes,exam_extra_routes,package_routes,
                              remote_routes,system_routes,tools_routes,
                              static_files}.rs             HTTP, headers, errors
                            │
Layer 2 (Orchestration): src/app.rs                       AppState, composition
                            │
Layer 1 (Domain):     src/library.rs                      course/lesson reads
                      src/remote.rs                       in-memory devices/guests
                      src/model.rs                        wire types
                            │
Layer 0 (Foundation): src/config.rs                       OS config dir reads
                      src/fsutil.rs                       path jail, errors
```

- **Hard boundary:** `fsutil`, `config`, `model` and `library` never reference
  `app`, `api` or `main`. `library` uses `fsutil` + `model`; `app` composes
  `config`, `fsutil`, `library` and `model`; only `api` knows HTTP; `main` owns
  CLI parsing (`clap`) and listener setup.
- **Handlers stay thin:** decode/validate extractors, call one `AppState` method,
  encode the response; business rules belong in `app` or `library`. See
  `api/courses.rs` and `api/lessons.rs`.
- **One responsibility per module.** Split by feature as routes grow
  (`api/exam.rs`, `api/jobs.rs`), not into a 3,000-line file. Keep `api/mod.rs`
  to router assembly, error mapping and shared middleware.
- **Frontend mirrors the backend.** `web/src/api/types.ts` and `client.ts` are
  the contract with `docs/api.md`; components never call raw `fetch('/api/...')`
  except for static asset text. `src/model.rs` mirrors those types — when the
  two disagree, `docs/api.md` wins.
- **Shared state is passed, not found.** `AppState` holds a library snapshot,
  a `loaded` flag and the `/app` detector seams. It is cloned into `State`
  extractors; clone the `Arc`s, never the underlying library, on a request path.

---

## 2. Observability & Debugging Contract

Plain `println!`/`eprintln!` disappear on Windows or pollute the stdout that AI
agents parse. Use `tracing` events with structured fields everywhere.

1. **Current shape.** `main` installs a `tracing_subscriber` registry combining
   the fmt layer with `TraceRingLayer`; events use `tracing::{info, warn}` with
   fields. The fmt layer colours only when `fsutil::enable_ansi_console` agrees:
   stdout must be a console, `NO_COLOR` must be unset, and Windows must accept
   `ENABLE_VIRTUAL_TERMINAL_PROCESSING` — a console opened by a double-click
   starts without VT, and emitting escapes into it would print them literally. `api_headers` generates a
   `req-<hex>` ID (atomic + timestamp), echoes it in `X-Request-Id` and accepts
   a validated inbound one.
2. **Request correlation.** `api_headers` wraps request handling in an
   `api_request` span carrying the `request_id` field, so default formatter
   events show the ID.
3. **Ported:** `POST /api/debug/client-error` writes scrubbed entries to a
   process-local 500-entry ring and `GET /api/debug/logs` reads it. The reused
   Vue client installs the bridge (`app.config.errorHandler`, `window.error`,
   `unhandledrejection`), so Vue, window, API and diagram errors reach this
   route. The same redacted entry is appended to `<configDir>/logs/carrel.jsonl`
   by `src/telemetry.rs` (5 MB rotation, 3 backups; startup calls
   `telemetry_domain::init_default()`, tests use `CARREL_CONFIG_DIR`).
   `GET /api/debug/logs` reports that path in `log_file` when logging is
   initialised (empty otherwise) and filters by `level`, `component` and
   `request_id` beside `limit`. `carrel-rs doctor` prints the Go-shaped header,
   config/log/tool/runtime dirs and the last five warn+ JSONL entries (scrubbed;
   attrs and request IDs are never printed). It runs offline, so its D2 check,
   PDFium probe, provider CLI probes and process-wide ring fallback remain
   honest SKIPs (the PDFium SKIP means "not probed offline", not "unported");
   injected scripted seams in contract tests report
   `INJECTED (scripted test double only)` instead. Production `serve` uses the
   real detectors and engines described in sections 3.5 and 5.
   In `serve`, `TraceRingLayer` captures WARN/ERROR events and INFO
   `http request` events into the shared process ring and the JSONL sink with
   Go-shaped `level`, `component` and `request_id` fields (from the
   `api_request` span), an allowlist of scalar attrs, and `sink = "jsonl"` /
   `sink = "client_error"` markers that stop the sink from logging itself;
   paths are collected only for `component = "http"`. A per-request
   `http request` event is emitted by `api_headers` per `/api` call with
   Go's level rules and `method`, `path`, `status` and `duration_ms` fields,
   except successful SSE stream opens; optional sidecar (`.fig.json` /
   `.labels.json`) 404s and fast GETs stay at DEBUG, below the default serve
   level. JSONL is shape-compatible but not byte-compatible with Go.
   Finished jobs append Go-shaped events to `<configDir>/jobs/analytics.jsonl`
   (`src/analytics.rs`), feeding `/api/analytics` with filters, buckets and facets.
   `bucket=week` snaps to Monday; provider price estimation is ported.
   `AnalyticsStore::backfill` records finished or usage-bearing jobs from a
   supplied snapshot, deduped by event id, and `serve` calls
   `startup_backfill` on startup (warnings on failure). Production
   `CliProvider` records the token/cost fields reported by the provider CLIs;
   CLIs without counts contribute a run only.
4. **Privacy.** Log IDs, counts, durations, status codes and concise errors
   only. Never log tokens, cookies, pairing codes, raw student answers or PDF
   dumps — redact before emitting, not after storing.

---

## 3. Rust Backend Best Practices

### 3.1 Error model

- Crate-local error enum per layer (`FsError` in `fsutil.rs`), wrapped above
  (`ApiError` in `api/mod.rs`). If a context crate is added later, use
  `thiserror`-style derived context rather than hand-written `Display`/`Error`.
- Use `?` with context at boundaries. Never `unwrap`, `expect` or `panic!` in a
  request path; only tests and provably constant conversions may unwrap.
- `ApiError::into_response` is the single mapping point from errors to HTTP
  status plus `{"error": "message"}` with `application/json; charset=utf-8`.
  `BadRequest` → 400, `Conflict` → 409 (`no library open` included),
  `TooLarge` → 413, `NotFound` → 404, `Fs::UnsafePath` → 400, missing files →
  404, other filesystem errors → 500. The remaining `FsError::Invalid`
  string-sniffing fallback is a shortcut to replace with typed variants.
- Never discard a write, close-after-write or parse error. Ignoring temp-file
  cleanup or a non-critical cache write is the only acceptable `_ = ...`.

### 3.2 Async and Tokio

From the current Tokio docs:

- Tokio switches tasks only at `.await` points. Blocking IO or CPU-heavy work in
  an async task (even a destructor) stalls the runtime thread. Offload sync IO
  and heavy parsing/rendering to `tokio::task::spawn_blocking`; use
  `block_in_place` only on the multi-thread runtime when the call must stay on
  the current task, never in `current_thread`. Bound CPU fans with a semaphore
  or rayon pool.
- Prefer `std::sync::Mutex` for plain data; drop the guard before any `.await`.
  Use `tokio::sync::Mutex` only for IO resources held across awaits (its Send
  guard costs more). A std Mutex guard held across `.await` risks deadlock and
  the compiler may not catch it; message-passing to a task that owns the
  resource is often better.
- **Current shortcut:** tiny synchronous `std::fs` reads in `library.rs`/
  `config.rs` run inline in handlers. Package export/import builds and parses
  zip bytes in memory. Multipart file parts spill to temp files
  (`src/api/upload.rs`: 1 MiB for packages, 32 MiB for scans; the temp file is
  removed on drop). Production job execution already offloads each provider
  run to `spawn_blocking`, bounded by `max_parallel_jobs`; provider probes and
  Tailscale/engine subprocesses are short-lived. Larger archives, PDF digests
  and renders still run inline, so move them to `spawn_blocking` under load.
  Never hold a lock across a network call or subprocess spawn.

### 3.3 Filesystem

- Every id from a URL, JSON body or markdown goes through `fsutil::valid_name`
  (single segment) and `fsutil::safe_join` (normalize `\` to `/`, reject
  absolute/drive/parent paths, canonicalize, check prefix).
  `canonicalize_existing` handles a missing tail; never use raw `Path::join`.
- JSON reads are BOM-tolerant (`0xEF 0xBB 0xBF`) and missing files fall back to
  defaults; keep that in new readers.
- **Atomic temp+rename writes exist** for settings (`config.json`) and exam
  attempts (`study/exam/attempts/*.json`); a per-directory lock guards attempt
  writes. New persistent writes must use the same pattern (temp file in the same
  directory, then rename, with a lock so concurrent requests cannot interleave).
  `fsutil::write_atomic` retries a transient Windows `PermissionDenied` at every
  stage (temp-file creation, write, rename) and falls back to an in-place
  rewrite whenever the destination is an existing regular file; warn logs carry
  a `stage` field. This fallback is not crash-atomic. Job work dirs prefer
  `<config-dir>/runtime/jobs` and fall back to the OS temp dir (and vice versa).
  `config_dir` probes the OS config folder with a real file create at first use:
  when creation is denied (sandboxed or application-controlled binaries), it
  falls back to a portable `<exe dir>/carrel-data` and copies an existing
  `config.json` into it so settings survive; `CARREL_CONFIG_DIR` always wins.
  fsync is still open on the normal path. The API router applies Go's 32 MiB
  `maxBody` as the default JSON body limit; route-specific multipart caps
  override it. Never
  write `progress.json`, `threads.json`, `materials.json`, `digest/index.json`
  or `study/exam/attempts/` by hand — the app owns them.

### 3.4 Serde and wire types

- Wire types in `src/model.rs` mirror `docs/api.md` exactly; reuse them rather
  than building ad-hoc JSON in handlers. Use `#[serde(default)]` for optional
  input objects, `skip_serializing_if = "Option::is_none"` for absent fields,
  and empty vectors rather than `null`.
- `serde_json::Value` is only for genuinely flexible payloads (`settings`,
  `providers`, `routing`, localized `Text`, lesson `content`); known optional
  fields get `Option<T>`. Timestamps stay ISO strings, never numeric epochs.

### 3.5 Boundaries and protocol

- `api_headers` enforces loopback `Host` (`127.0.0.1`, `localhost`, `[::1]`) and
  loopback `Origin` when present (else 403) on the owner listener. `--lan`
  optional second listener (`src/api/listener.rs`) clones the same stateful
  router and adds an outer gate: Host allowlist, Origin == Host, `X-Carrel: 1`
  on writes, device cookie for every `/api` route except pairing, and Go-shaped
  device scopes (paired study devices cannot reach owner routes). The owner path
  is unchanged except that pairing from the PC is rejected. LAN bodies for job
  creation are read once with a 32 MiB cap and fail closed.
- `AppState` holds one `RwLock`-protected library snapshot; `POST /app/library`
  validates and opens the new root before persisting it and swapping the
  snapshot, and failures leave the old library active. Package callers still
  intern one `&Path` per distinct root (one bounded leak per library switch).
- Remote devices and invites persist in `<config>/devices.json` with SHA-256-only
  secret storage (`src/remote.rs`); QR pairings stay process-local. Load tolerates
  a missing file and BOM, fails closed on malformed data, and saves atomically on
  pair/invite/revoke/prune and throttled `last_seen`. Forwarded-IP trust is
  ported (loopback peer, exact funnel marker, feeding `last_ip` and Secure
  cookies); codes and device secrets use OS randomness (`RemoteError::Entropy`
  on failure) and tests inject deterministic codes through `set_codes`.
  Production `serve` installs `CliTailscaleProbe`, `CliTailscaleSetup` and
  `LiveListenerController`: `status --json`/`serve status --json` are parsed
  with a 30 s cache, `GET /remote?refresh=1` bypasses the cache, setup/funnel
  run real CLI commands with browser consent hooks, and `PUT /api/remote`
  starts/stops the live phone listener. Saved `enabled` or `--lan` starts it at
  boot. The production LAN Host allowlist covers loopback, live `remote.hosts`
  re-read on every request and one startup primary local IP. `OsSnapshot`
  covers every interface address, host name (`.local` too) and MagicDNS name
  for address ranking and the host gate, but that seam is not installed in
  `serve`, so production `RemoteStatus.addresses` lists configured hosts and
  Tailscale URLs rather than all interfaces. Tailscale installation still opens
  the vendor download page and waits instead of downloading and checking the
  Authenticode signature.
- `GET /api/app` is unchanged for the PC owner; an authenticated device gets
  Go's `appInfo` view (public `device`, `guest_ai_left` derived from
  `settings.guest_daily_ai` minus today's jobs for that learner, name-only
  library, no recent libraries or provider paths) and a slid device cookie.
  Production detectors are real: `?refresh=1` re-probes provider CLIs, Java and
  `plantuml.jar`; device requests always call them with `false`.
  The guest cap is enforced at all `thread.answer`/`exam.grade` enqueue sites
  (threads, direct jobs, submit, contest, explicit grade and resume) with Go's
  error text; only nonempty `params.learner` is gated.
  Course-file and shared asset responses share one MIME/CSP helper with Go's
  RFC 5987 `Content-Disposition`; no range or `Last-Modified` handling.
- `docs/api.md` requires strict JSON `Content-Type` on POST/PUT, body limits,
  `no-store` on `/api` and `nosniff`. Header middleware and Axum's `Json`
  content check exist; `/import`, `/import/inspect` and paths ending in `/scans`
  are exempted for raw zip and multipart uploads. Package imports accept raw
  zip/octet-stream bodies or the multipart `file` field plus form options, and
  enforce Go's 300 MB cap with a 413. Multipart file parts over 1 MiB spill to
  temp files removed on drop (`src/api/upload.rs`); scan parts use a 32 MiB
  in-memory budget and `files[]` parts are grouped before `files`. Repeated form
  options use their first value, a course package into an existing course
  returns 409, and `module_added: false` is omitted. Exam scan uploads use
  Axum's `Multipart` extractor with a 200 MiB route limit and course-content
  routes keep a 4 MiB cap. The API router applies Go's `maxBody = 32 << 20`
  (32 MiB) as the default via `DefaultBodyLimit::max(32 * 1024 * 1024)` on
  `/api`; inner route layers override it, so the caps above stay intact. An
  over-limit JSON body differs from Go: Axum rejects it before the handler with
  a plain-text 413, while Go returns a truncated-JSON 400. That status and
  body-shape gap is accepted for this port.
- SSE (`GET /api/events`) emits `: connected`, a 20 s `: ping` heartbeat (started
  once in `main` via `EventHub::spawn_heartbeat`), then live `data: <json>` frames
  from an in-process broadcast hub. `job` frames are published by the executor
  (enqueue and runtime status transitions) and by the cancel route, `job.log`
  only by `JobRuntime`, and `changed` events by package import, exam scan,
  lesson-open, exam-submit, course create/update and finished-job handlers
  (provider-reported study paths plus Go's job-kind overlay).
  Guests see all `changed` events and only their own jobs; revoked devices lose
  their stream on the next tick. The first lesson open stamps progress and
  publishes `lesson`; exam submit publishes `exam` and, when `auto_grade` is on
  (Go's default), enqueues one `exam.grade` job unless an active matching grade
  job already exists. Lesson imports emit
  `glossary`/`exam` events when their counts are positive; `changed(what: "devices")`
  is published after a successful pair, self session revoke or guest-device revoke
  (one event per revoked device id). Tests drive the hub manually (no live
  timer). Production shares one hub, store, runtime and remote state through
  `api::app_with_shared_parts`; `app_with_events` and `app_with_job_parts` remain
  queue-only/injected test constructors.
- Content gaps: `/files` rescans and refreshes `materials.json`, then uses
  `AppState::material_preparer` to queue `materials.classify` while roles are
  guessed, or `materials.digest` for PDFs with a course/exercise/notes role;
  restricted, `sources` and manual-material courses skip preparation. No
  engine reads a PDF here. Automatic digest enqueueing suppresses a recent
  failure until the PDF changes. Diagram drill uses Go's exact seeded
  PCG-DXSM shuffle and insertion-ordered entries. Closed formats
  (including `code_trace` and `parsons`) grade offline with Go's rules; rubric
  points stay provider-only and `/grade` returns 400 with a retry job when they
  are pending. Icon generation and text polish enqueue jobs rather than
  returning synchronous AI results. `POST /courses/:id/digests` reuses an
  active (`queued`/`running`) per-file `materials.digest` job instead of
  enqueueing a duplicate; failed jobs are retried as Go does. Course reads now
  add Go's derived trailing `other` module for on-disk lesson folders, and
  `/skipped` validates against that merged set and publishes `changed(syllabus)`.
- Validation (`src/library/validate.rs`) mirrors Go's course, syllabus,
  glossary, reference-sheet and lesson rules (RFC 3339 timestamps, `source:`
  link jail and existence, diagram source lookup and unrendered `.svg`
  warnings, bilingual text checks, module/quiz-concept and unknown-lesson
  warnings). Imports surface the shared `Validation` shape, lesson details
  surface the error list, and `carrel-rs validate <course-dir>` prints
  warnings, errors and `OK` with Go's exit flag. Exam-bank validation is ported
  in `src/library/exam_bank.rs` (topics/modules parity, timestamps, concepts,
  variants, closed-format keys, rubrics, duplicate ids, bilingual warnings,
  diagram source/label checks and the rune-counted option-length heuristic).
- Tutor sessions (`src/tutor.rs`) persist in `<config>/tutor-sessions.json`, use
  Go's `lang:modTime:size` lesson stamp and eight-turn freshness rule, and are
  shown on lesson detail when fresh. Offline `thread.answer` appends the reply
  to `threads.json`, sets the thread status and advances that local session;
  `DELETE .../tutor` removes one session and emits `changed(what: "threads")`.
  Offline tutor replies also get one bounded retry for a whole-line `NEED:`:
  the cached search index is ranked with lessons loaded, ranked results are
  filtered to page hits (course/exercise 1.0, notes 0.6) and glossary expansion
  is skipped, with Go's cited blocks and 14 KB budget. Inline `NEED:` text is
  no longer a fresh request. `MISCONCEPTION <concept>: <text>` lines are
  stripped into the exam bank (with an extra `changed(what: "exam")`); guest
  devices get `|learner` session keys and personal progress/thread paths.
  Production `CliProvider` creation/resume uses the detected provider CLI;
  offline tests keep the deterministic session stub.
- Agent prompts & job execution (`Wave 7`): `src/agent/prompt.rs` embeds `../_carrel/agent`
  and `../_carrel/docs` via `rust-embed`, assembling prompts for all 14 job
  kinds, extracting relevant `docs/formats.md` sections, collecting bounded
  startup docs (`collect_job_docs`), and building `icon.generate`/`text.polish`
  prompts. `JobRuntime` (`src/jobexec.rs`) wires those assembled prompts, JSON
  schemas (including Codex's `CODEX_GRADE_SCHEMA`), `model::fallback_chain` +
  `agent::fallback` failover, `materials.digest` stage-2 figure vision batches,
  structured post-handlers (`materials.classify`, `course.plan`, `exam.grade`,
  `icon.generate`, `text.polish`), and `AsyncJobExecutor` bounded workers
  (`settings.max_parallel_jobs`, default 2, clamped 1..=8), while `OfflineProvider`
  keeps deterministic offline tests intact. Provider spawns all use
   `procutil::hide_window()` (`CREATE_NO_WINDOW`), and jobs set
   `CLINE_NO_AUTO_UPDATE=1` / `DISABLE_AUTOUPDATER=1` so a provider's own
   updater cannot spawn a detached console window.
- Visual/digest & assets domain (`Wave 7`): `src/visual.rs` and `src/visual/`
  now render all Tier A engines in pure Rust (`atlas`, `crop`, `plot`,
  `scene`, `structure`) plus label placement (`layout`, `labelplace`), D2/PlantUML
  external engines, Tier B (`chart`, `chem`, `geo`, `wave`) validators, engine
  guides, `AnalyzeSVG` quality checks, and `ProductionDiagramEngine::resolve_asset`
  / `atlas` / `scene` wiring into `src/assets.rs` and `src/icons.rs`. `carrel
  asset` (`search`, `fetch`, `resolve`) and `carrel icon` manage multi-pack and
  icon downloads into `study/` folders. `serve` defaults when no subcommand is
  passed (with `--no-browser` and a 60s library rescan watcher).
- CLI retrieval: `carrel-rs search` and `carrel-rs pages` (`src/main.rs` plus
   the self-contained `src/search.rs`) print Go's hit/range line shapes and
   refuse restricted courses before reading study files. `search` adds lesson
   sections and glossary expansion; the NEED retry ranks the same cached index
   (lessons loaded), keeps page hits and skips glossary expansion.
   `carrel-rs recompute` accepts the same course/study path shapes and
   rebuilds `study/exam/progress.json` through the shared exam store.
   `carrel-rs pending` uses the same store to emit Go's submitted-attempt
   grading context: typed field order, 2-space JSON with a trailing newline,
   `item_done`/unresolved-contest filtering, and fail-soft diagram sources from
   `.d2`/`.fig.json`/`.puml` capped at 8 KiB. `sources` is always `[]` here;
   Go can emit `null` for older attempts with absent sources. The search index is
   cached per course by source fingerprint, and `pages` resolves Go's `relFile` forms and
   role gate before slicing a digest. `carrel-rs grade` applies validated manual
   grades and misconceptions through the shared exam store and prints Go's
   report line with space-separated skipped ids after `not graded: `;
   `glossary add` and `bank add` merge ordered study files with rollback on
   validation failure. `carrel-rs version` and its `--version`/`-v` aliases
   print the crate version. `serve --library` is optional: an explicit path
   wins, otherwise the first recent library that opens; when neither exists,
   `serve` boots with no library. Launching also opens the app page in the
    default browser (`ShellExecuteW`, falling back to `cmd /c start` and
    `rundll32`; `--no-browser` keeps it closed), and when the port already
    serves the Carrel shell a second launch opens that instance and exits
    instead of dying on "address already in use". `GET /api/app` returns
    `library: null` and
   library-dependent routes answer `409 {"error":"no library open"}` until
   `POST /api/app/library` opens a root. Clap's argument diagnostics replace
   Go's interleaved flag parser and bad-argument text; that exact text is a gap.
- **Static files & release bundle (`Wave 6+`):** `rust-embed` embeds `./web/dist`, `./agent`, `./docs`, `./assets`, and `./atlases` directly inside this crate (`build.rs` panics with a clear path message if any required directory is missing). The crate builds standalone without requiring `../_carrel`. `--web-dir` remains an explicit disk override, GET/HEAD only, `/assets/` immutable, others `no-cache`. `_carrel-rs/scripts/build.ps1` builds `dist/carrel-windows-amd64.exe`.
- Tool installers, auth handoff & live OS discovery (`Wave 6`): `JobRuntime`
  runs `tools.plantuml`, `tools.opencode`, `tools.kilo`, and local
  `materials.digest` via `ToolInstaller` / `PdfFactory` seams wired in `serve`,
  while reading jobs wait on implicit `materials.classify`/`materials.digest`
  `after` dependencies. `POST /providers/:id/signin` supports `SignInLauncher`
  terminal handoff, `CliTailscaleSetup` downloads + Authenticode-verifies the
  Windows installer, `OsSnapshot::collect()` (`if-addrs` + `hostname`, 30s TTL)
  populates live LAN addresses and Host checks, and `visual::atlas` embeds
  `../_carrel/internal/visual/atlases` with `carrel render --validate` support.
- Shared utilities & workspace crates (`Waves 1–5`): `src/lib.rs` exposes the
  domain and route modules to integration tests directly (no `#[path]` shims in
  `tests/`). Shared helpers live in `timeutil` (`now_iso`, `now_unix_secs`,
  `parse_rfc3339_unix` via `time`), `procutil` (subprocess PATH resolution and
  stdio capture), `fsutil` (`safe_join`, atomic temp-file writes via
  `tempfile`, path locks), `materials` (`ROLES`, rule matching, role guessing,
  globbing), `model` (shared `TIERS`, `PROVIDER_MODELS`, `JOB_TYPES`,
  routing defaults), and `api::http_util` (cookie parsing/formatting via
  `cookie`, `Origin` authority extraction via `url`, shared with `api::ApiError::message`).
  Lockfile crates replace hand-rolled code across modules (`indexmap`,
  `tempfile`, `time`, `getrandom`, `subtle`, `base64`, `percent-encoding`,
  `httpdate`, `http-range-header`, `cookie`, `url`, `rust-embed`, `flate2`,
  `tar`, `if-addrs`, `hostname`, zero `unsafe` in `src/`).

---

## 4. Vue 3 & TypeScript Best Practices

The frontend is a standalone Nuxt 4 (`ssr: false`, hash mode, Pinia, `@nuxt/ui` v4,
`@ui-sdk/vue`) SPA living in `./web/` and embedded from `./web/dist`. The design
system is documented in `docs/archive/web-DESIGN.md` and `web/app/assets/css/tokens.css`.

1. **Tooling:** Bun only (`bun install`, `bun add`, `bun run build`,
   `bun run typecheck`); build runs `vue-tsc -b && vite build` with zero errors.
2. **Components:** `<script setup lang="ts">`, typed props/emits; extract
   DOM/SVG logic into `web/src/lib/`, lazy-load Tier B engines (`SmilesDrawer`,
   Vega-Lite, d3-geo, WaveDrom).
3. **XSS:** every `v-html` SVG/HTML passes DOMPurify with an explicit allowlist
   (`web/src/lib/diagramSvg.ts`).
4. **Theme/print:** semantic tokens (`--surface`, `--ink`, `--rule`,
   `--primary`, `--diag-*`) only; no hardcoded `#fff`/`#000` outside print.
5. **i18n parity:** `$t('...')` for every visible string, added to both `en`
   and `fr` in the same change.
6. **Exam integrity:** while an attempt is active, disable glossary popovers,
   redraw and variant switching so no answer can leak.
7. **Main risk: API contract drift.** Changing `src/model.rs` or a route without
   updating `docs/api.md` and `web/src/api/types.ts` breaks the reused client.
8. **Compose first — never build UI from scratch.** Follow this lookup order
   before writing any markup:
   (a) installed deps in `web/package.json` (`@nuxt/ui`, `vccs`, `motion-v`,
   Tailwind, `@lucide/vue`);
   (b) existing components in `web/src/components`;
   (c) the installed libraries' docs/components (Nuxt UI, `vccs` for charts).
   Write custom markup only as a last resort when nothing installed fits, and
   match the incumbent design system (`docs/archive/web-DESIGN.md`). If no
   installed chart component fits, evaluate adding one rather than hand-drawing
   SVG.

---

## 5. Visual Engine & Agent Prompts

Runtime D2/PlantUML rendering uses the real `Production*` engines; PDF uses
`pdf::production_engine(root)`, which prefers in-process PDFium and falls back
to `ProductionPdfEngine` (`CARREL_PDFIUM`/Poppler/mutool). Offline helpers and
scripted seams keep contract tests deterministic. D2/PlantUML and the PDF
fallback delegate to external tools, so those tools are deployment prerequisites
only when the native PDFium library is absent. Keep validators and prompt
contracts independent of whichever engine runs.

1. **Two-tier contract** (`docs/visual-engine.md`): Tier A (`d2`, `plot`,
   `structure`, `crop`, `atlas`, `scene`, legacy `puml`) compiles to self-contained
   semantic `.svg` files. Tier B (`chem`, `chart`, `geo`, `wave`) is validated
   on the backend by `carrel render`, rendered lazily in Vue, cached as
   `<name>.svg` for print/export. Keep SMILES/ISO/Vega-Lite/WaveDrom checks
   server-side.
2. **SVG contract:** adaptive `var(--diag-*, #fallback)` colors and semantic
   `data-label-id`, `data-region`, `data-term`, `data-math` attributes. Sanitize
   inline SVG with DOMPurify before `v-html`; keep the `data-*` allowlist.
   Redraw variants are non-destructive (`--v<N>`); originals are never overwritten.
3. **Prompt registry:** only registered placeholders: `{{carrel}}`,
   `{{library_dir}}`, `{{course_dir}}`, `{{study_dir}}`, `{{course_json}}`,
   `{{languages}}`, `{{primary_language}}`, `{{mode}}`, `{{restricted_rules}}`,
   `{{formats_doc}}`, `{{materials}}`, `{{c4_style}}`, `{{ui_lang}}`, `{{today}}`.
   Unknown placeholders must fail a test; engine syntax lives in on-demand guides.
4. **Restricted courses:** no autonomous read/search/crop of their PDFs; the
   narrow tool list and `{{restricted_rules}}` apply to every agent path.
   Exam secrets (`key`, `rubric`, `model_answer`, `explanation`,
   `solution_diagram`) are stripped while an attempt is `in_progress`; add any
   new secret field to that registry with a test. `Store::export` excludes
   `in_progress` attempts entirely so their answers never leave the library
   mid-exam.
5. **Visual assets & PDF figure batches (`Wave 7`):** `plot`, `structure`,
   `scene`, `atlas` and `crop` render pure-Rust semantic SVGs via
   `src/visual/`, calling `src/assets.rs` and `src/icons.rs` (`carrel asset` /
   `carrel icon`) for remote/pack SVGs and attribution credits. `materials.digest`
   transcribes text locally (`pdf::strip_repeated` + `pdf::analyze`) and hands
   figure/no-text pages to a vision model in bounded 12-page @ 100 DPI batches.
   `thread.answer` extracts fenced diagram blocks (`d2`, `fig`, `fig.json`,
   `plantuml`), compiles them to `study/lessons/<lesson>/diagrams/`, runs at
   most one provider repair call on render failure, and replaces valid blocks
   with ```` ```diagram ``` ```` references.
6. **Automatic & 1-click tool management (`d2`, `plantuml`, `pdf`):** Missing
   `d2`, `plantuml.jar` (when Java is present), and Windows Poppler binaries
   auto-install on first production use into `<configDir>/tools/` (unless
   `CARREL_NO_AUTO_INSTALL=1`), or explicitly via `carrel tools install`,
   `POST /api/tools/{d2,plantuml,pdf}/install`, and Settings (`tools` in
   `GET /api/app`).

---

## 6. Explicit Antipatterns ("Never Do This")

| Antipattern | Why It Hurts | Do This Instead |
|---|---|---|
| `Path::join` on a raw `:id` or `?path=` | Path traversal / escape from `study/` | `fsutil::valid_name` + `safe_join` + canonicalize |
| Raw `fs::write` for JSON or SVG | Partial files on crash; Windows lock contention | One atomic temp-file + rename helper (when writes land) |
| `println!`/`dbg!` in backend modules | Unstructured, pollutes CLI stdout, invisible in reports | `tracing::info!/warn!/error!` with fields and request ID |
| `unwrap`/`expect`/`panic!` in a handler | Takes down a request with no JSON error | Return `Result<_, ApiError>` with typed context |
| `std::sync::Mutex` guard across `.await` | Deadlocks; compiler may not catch it | `drop(guard)` first, or `tokio::sync::Mutex` for IO, or message passing |
| Blocking IO / CPU work inline in async code | Starves the Tokio runtime | `spawn_blocking` / `block_in_place`; semaphore or rayon for CPU fans |
| Adding a dependency for a few lines | Build weight and audit surface for no gain | Use `std` / crates already in `Cargo.toml` |
| `serde_json::json!` for a documented shape | Drift from `docs/api.md` and the Vue client | Add a typed struct in `src/model.rs` |
| Ignoring `Err` from write/close/parse | Silent corruption | Propagate with `?`; only best-effort cleanup may be ignored |
| Embedding the SPA before the contract is stable | Freezes a stale client into the binary | Serve `web/dist` via `--web-dir` / fallback until routes settle |
| Answering the SPA shell for a missing asset | The browser parses HTML as JSON/JS, the caller swallows it and a feature silently disappears | 404 extension-bearing paths the build did not emit; keep the shell for hash routes |
| Copying a Go doc verbatim as if it described Rust | Invented modules and commands | State the Go path as reference; describe what this crate has |
| Hardcoded light colors or untranslated UI strings | Breaks dark mode and French parity | CSS tokens; both i18n locales in the same change |
| `v-html` without DOMPurify, or exposing exam secrets | Stored XSS / answer leaks | Sanitize; keep server-side secret-field stripping |
| Hand-rolled SVG chart or bespoke form control when an installed component exists | Rebuilds the design system; extra code and drift | Compose the installed component (`vccs`, Nuxt UI) instead |

---

## 7. Health Checks / Ratchets

`./scripts/check.ps1` is the single gate command: it checks that the sibling
`_carrel/web/dist/index.html` exists, then runs `cargo fmt --all -- --check`,
`cargo check`, `cargo test`, strict clippy (`cargo clippy --all-targets --
-D warnings`) and the frontend `bun run typecheck`, stopping at the first
failure. All pass today; `cargo fmt --all` and `cargo clippy --fix` are the
local fix-up commands.

These are gates, not baselines: no line-count budgets, architecture baselines or
timing baselines exist in this crate yet, so do not invent numbers or claim the
Go app's `scripts/check.ps1` gates apply here. Add ratchets as features land:

1. Add every new mandatory check to `./scripts/check.ps1`, never as a separate
   CI-only step.
2. An architecture test asserting the layering in section 1 (no upward `use`
   edges) and a check for `unwrap`/`expect` outside tests.
3. Contract tests per route comparing responses with `docs/api.md` (the
   frontend typecheck is already in the gate).
4. Structure budgets and build-time baselines only when there is a real
   baseline to freeze; regenerate deliberately, never to hide a new violation.
   Every failure must name the file, the fix and the reason.

Keep checks offline and deterministic: temp dirs, `tower::ServiceExt::oneshot`
router calls, and injected paths — never the user's real library or the network.
