---
name: state-machines
description: "Complete inventory of backend and frontend state machines in _carrel-rs after Phases 0-4 (typed Rust enums, HTTP/live-stream, FSRS-5, chat, OCI sandbox, and SSE)."
metadata:
  type: fact
  status: active
  updated: 2026-12-23
---

# State Machines in `_carrel-rs`

Current inventory of backend (`src/`) and frontend (`web/`) state machines after Phases 0–4 (`ed1eb4c`..`8fcb7bb`). Core Rust domain lifecycles now use typed enums instead of raw strings. Removed in Phase 0: `StagingTx`/15 s staged undo (`src/trash.rs`), multi-user guests/invites/Funnel (`src/remote/setup.rs`), and 6 deleted CLI adapters. For the resolved bug ledger, see .memory/architecture-audit.md.

## Backend State Machines (`src/`)

### 1. Job Lifecycle & Live Streaming
- **Location & typing:** `JobStatus` enum (`Queued`, `Running`, `Done`, `Failed`, `Cancelled`) in `src/jobs/store.rs`, `JobKind` enum in `src/model.rs`, `CancelToken` in `src/procutil.rs`, `ActivityDetail` enum (`Thinking`, `Text`, `Tool`, `FileChanged`, `Substep`, `Failover`) in `src/agent/stream.rs`.
- **States & persistence:** `queued` -> `running` -> `done` | `failed` | `cancelled`. Live activity deltas coalesce in memory inside `LiveJobBuffer` (`MAX_LIVE_LOG_ENTRIES = 2000`, `60 ms / 256 B` coalescing) and emit `job.log` + `job.usage` SSE frames. `jobs/store.json` persists on lifecycle transitions only (caps finished jobs at `MAX_PERSISTED_JOBS = 500` and terminal logs at `MAX_PERSISTED_LOG_ENTRIES = 250` with `<=2 KiB` previews). `GET /api/jobs` strips `job.log`; `GET /api/jobs/{id}` merges live buffered entries.
- **Cancel & recovery:** `CancelToken` kills process trees (`process_group(0)` `TERM` -> 300 ms -> `KILL` on Unix, `taskkill /T /F` on Windows) and is re-checked after semaphore acquire and before failover. Default timeouts apply (`5 min` fast/`no_tools`, `30 min` agentic). Startup flips leftover `queued`/`running` jobs to `failed` (`"app restarted"`). Multi-batch `materials.digest` continuations dispatch via `enqueue_async`.

### 2. Provider Routing, Failover & HTTP Runner
- **Location & typing:** `FailKind` enum (`Other`, `Limit`, `Auth`) in `src/agent/fallback.rs`, native CLI adapters (18, e.g. `claude`, `codex`, `opencode --pure`), direct OpenAI-compatible HTTP runner (`src/agent/http.rs`, provider `"http"`), `ChatStreamEvent` enum for chat SSE.
- **States & persistence:** Memory-only pause map `"{provider}|*"` (`3600s` on `Limit`, `900s` on `Auth`, cleared on success) and free-pool exhaustion `"{provider}|{model}"` (`7200s`, wired for `opencode` rotation). Failover clears `job.model` when switching providers and emits `ActivityDetail::Failover`. HTTP runner enforces risk-split routing (never silently downgrading agentic or `exam.grade` jobs to unconfigured local endpoints) and redacts API keys (`http_has_key`).

### 3. Provider Detect Cache & Live Model Cache
- **Location & typing:** `DetectCache` with Drop guard on `in_flight` in `src/agent/detect.rs`; `<config>/models-cache.json` keyed by binary `(path, size, mtime_secs)` in `src/agent/opencode.rs`.
- **States:** `cold` / `fresh` (`<60s` detect, `<30m` models) / `stale`. Drop guard prevents permanent deadlock if thread spawn fails or probing panics.

### 4. Exam Attempt, Grading, FSRS-5 & Objective Matchers
- **Location & typing:** `AttemptStatus` enum (`InProgress`, `Submitted`, `Graded`) and `GradingStatus` enum (`Pending`, `Graded`, `Error`) in `src/exam/types.rs`; `Matcher` enum (`NumericTol`, `ExactOutput`, `CanonicalSet`) in `src/exam/types.rs`; `Rating` enum and pure-Rust FSRS-5 scheduler (`stability`, `difficulty`, `reps`, `interval`, `box_index`, `exam_date` cap) in `src/exam/fsrs.rs`.
- **Secret stripping:** `public_attempt()` uses an allowlist guard on `AttemptStatus` so unknown/corrupt statuses never leak `key`, `rubric`, `model_answer`, `explanation`, `solution_diagram`, or `code_write` `tests`/`matcher`. `has_text` is `has_rubric || format == "code_write"`.
- **Persistence:** `<course>/study/exam/attempts/<aid>.json` (UTF-8 BOM-tolerant, fault-tolerant `load_attempts()`). Legacy `box` progress migrates cleanly into FSRS-5 fields on `recompute`.

### 5. Practical Exam Sandbox (`src/sandbox/`)
- **Location & typing:** `SandboxError` enum, `SandboxStatus`, `ExecRequest`, `ExecResult`, `PullResult` in `src/sandbox/mod.rs`; 6 compiled presets (`python`, `sql`, `c-gcc`, `rust`, `java-jdk`, `elixir`) in `src/sandbox/presets.rs`; stdin-tar + 128-bit nonce harness in `src/sandbox/harness.rs`.
- **States & gates:** Disabled by default (`settings.practical_runner_enabled: false`). `POST /api/courses/{id}/exam/attempts/{aid}/run` is strictly `Scope::Owner` (localhost only; Tailscale returns `403`). Runs public `sample_tests` only during `in_progress`, hidden `tests` post-submit into `item.auto` + `item.exec` (0-token pure auto if no rubric; hybrid passing `exec` into `exam.grade` if rubric exists). If runtime or image is unavailable, returns `503 SANDBOX_UNAVAILABLE` and degrades gracefully on submit when a rubric exists. Zero host fallback, zero bind mounts.

### 6. In-App Chat Turn (`POST /api/chat/turn`)
- **Location & typing:** `src/api/chat.rs`, static 17-tool `ALLOWED_TOOLS` allowlist, `64 KiB` body limit, `Scope::Study` on paired phones.
- **Flow:** Primary path streams via `ureq` HTTP (`delta`, `tool_call`, `usage`, `done`, `error` SSE frames). Fallback when no HTTP endpoint is configured runs `claude --tools ""` or `codex`/`opencode` inside an isolated empty temporary `cwd` with read-only sandbox. Server rejects `system` role from client messages and filters tool definitions against `ALLOWED_TOOLS`.

### 7. OS Advisory Locks & Schema Versioning
- **Location & typing:** `LockStatus` enum in `src/lock.rs`; `SchemaCheck` enum in `src/schema.rs`.
- **Persistence:** `<library>/.carrel.lock` + `.carrel.instance.json`, `<config>/.carrel-cfg.lock`, `.carrel-backups/` (also holds pre-delete snapshots replacing `.carrel-staged/`). Unix `Drop` releases the lock without unlinking the file.

### 8. Remote Pairing, Devices & LAN Listener
- **Location & typing:** Single-owner `RemoteInner` (`scope`: `"read"` | `"study"` — no `"guest"`, no invites, no Funnel) in `src/remote.rs`; `LiveListenerController` in `src/remote/controller.rs`.
- **Persistence:** Hashed devices in `<config>/devices.json` (max 20, 30 d idle expiry). Paired devices see redacted `info.providers` and stripped `tools.sandbox` paths.

### 9. AppState Library, Lessons, Threads, Tutor, Materials & Digests
- **AppState library:** `loaded: AtomicBool` + `library_status` (`ok` | `unavailable` -> `409 NO_LIBRARY` / `503 LIBRARY_UNAVAILABLE`).
- **Lesson & DailyTarget:** `LessonProgress.status` (`new` | `reading` | `done`), `DailyTarget.status` (`past` | `complete` | `exam_day` | `tight` | `on_track`).
- **Threads:** `ThreadStatus` enum (`Pending`, `Answered`, `Error`) in `src/tutor.rs`. Cancelled/failed `thread.answer` jobs mark the thread `error` instead of leaving it stuck `pending`.
- **Materials & Digests:** `role` (`course` | `exercise` | `notes` | `work` | `ignore`), `digest::File.state` (`missing` | `stale` | `ready`) + `figures_pending`.

## Frontend State Machines (`web/`)

1. **Exam Flow & Code Editor** (`ExamRunner.vue`, `CodeEditor.vue`, `ExecResultsPanel.vue`, `ExamReview.vue`): `loading` -> `start` -> `runner` | `paper` -> `review` (`submitted` <-> `graded`). Hydrates server drafts on load, ignores unmodified `starter_code` for `isAnswered`, guards `Alt+Arrow` inside `.cm-editor`, shows sample test runs via `ExecResultsPanel.vue`.
2. **SSE, Job Store & TaskQueueBar** (`web/app/stores/jobs.ts`, `TaskQueueBar.vue`, `JobLog.vue`): `disconnected` -> `connected` <-> `reconnecting` (`1s..30s` + jitter). Server sends `event: ping\ndata: {}\n\n` every 20 s and `{"type":"resync"}` on lag (1024-cap `EventHub`). `loadJobs()` routes through `upsert()`; `job.usage` streams live token/elapsed metrics into `TaskQueueBar.vue`.
3. **Destructive Deletes** (`ConfirmHost.vue`): Simple confirm modal + `HAS_DEPENDENTS` cascade confirm (no 15 s staged undo toast queue, no `useLifecycle.ts`).
4. **In-App Assistant & Proactive Context** (`web/app/stores/chat.ts`, `AssistantPanel.vue`, `web/app/lib/actions.ts`, `proactiveContext.ts`): Ephemeral `sessionStorage` history with separate outgoing request budgeting in `web/app/lib/chatHistory.ts` and queued sends after approvals. 3 confirmation tiers: Tier 0 (auto read/nav), Tier 1 (auto reversible + undo pill), Tier 2 (Proposal Card requiring explicit `[Approve]`). Hard-disables `search_course`/lesson-reading while an `in_progress` exam is active.
5. **Lesson Selection & Threads** (`useLessonAnchors.ts`, `DiagramFigure.vue`): Sanitizes SVG *after* KaTeX hydration; shared refcounted timer in `web/app/lib/now.ts`.
6. **Boot, Auth & Library Gate** (`auth-library.global.ts`, `stores/app.ts`, `02.boot.client.ts`): boot -> `unpaired` (`/pair`) | `no library` (`/welcome`) | `ready` (`owner` / `study` / `read`). `ensureApp()` joins a load in progress and a superseded `loadApp()` resolves with the newest one; the backend always publishes a settings event after its first provider probe, so boot regularly has two loads (2026-12-24, `web/tests/first-run.test.ts`). `<NuxtPage :key="id">` prevents stale child views when switching courses.
7. **Service Worker & Offline Sync** (`web/pwa/sw.js`, `stores/offline.ts`, `api/client.ts`): SW throws on `502` so offline cache fallback works; browser `online` event clears `net.offline`.
