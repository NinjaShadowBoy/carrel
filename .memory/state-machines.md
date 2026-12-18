---
name: state-machines
description: "Complete inventory of all 13 backend and 7 frontend state machines in _carrel-rs (types, states, persistence, and stuck/illegal states); read before changing lifecycles."
metadata:
  type: fact
  status: active
  updated: 2026-12-18
---

# State Machines in `_carrel-rs`

Verified inventory of backend (`src/`) and frontend (`web/`) state machines as of `2026-12-18`. Almost all core Rust domain lifecycles are **stringly-typed `String` fields** rather than Rust enums, which allows illegal transitions and denylist bypasses. For the full bug and assumption audit, see .memory/architecture-audit.md.

## Backend State Machines (`src/`)

### 1. Job Lifecycle
- **Location & typing:** `Job.status: String` [src/api/jobs.rs:L196], transitions in [src/api/jobs.rs:L340-L347], [src/api/jobs.rs:L430-L465], [src/api/jobs.rs:L871-L895], [src/jobexec.rs:L483-L607].
- **States & persistence:** `"queued"` -> `"running"` -> `"done"` | `"failed"` | `"cancelled"`. Persisted in `<config>/jobs/store.json` (caps finished jobs at `MAX_PERSISTED_JOBS = 500`, retains all active). On startup, `JobStore::open` flips leftover `"queued"`/`"running"` jobs to `"failed"` (`"app restarted"`).
- **Known gaps:**
  - `materials.digest` continuation batches call `self.queue(...)` instead of `enqueue_async(...)` and stay permanently stuck in `"queued"` [src/jobexec.rs:L1938-L1952].
  - `enqueue_async` does not re-check `"cancelled"` after acquiring the `permits` semaphore, resurrecting cancelled jobs to `"running"` [src/jobexec.rs:L510-L516].
  - Failover step `idx > 0` overwrites concurrent `"cancelled"` back to `"running"` [src/jobexec.rs:L934-L941].
  - Cancelling a `"running"` job does not terminate the subprocess or stop disk mutations [src/agent/run.rs:L482-L646].
  - Failed/cancelled `after` dependencies do not block dependent jobs [src/jobexec.rs:L489-L509].
  - `max_parallel_jobs` semaphore is constructed once at startup and ignores runtime settings updates [src/jobexec.rs:L464].

### 2. Provider Failover, Pause & Model Exhaustion
- **Location & typing:** `FailKind` Rust enum (`Other`, `Limit`, `Auth`) + in-memory `PAUSES` `HashMap<String, Instant>` [src/agent/fallback.rs:L10-L188], `run_with_failover` [src/jobexec.rs:L902-L1002].
- **States & persistence:** Memory-only. Per-provider `"{provider}|*"`: active <-> paused (`3600s` on `Limit`, `900s` on `Auth`, cleared on success). Per-model `"{provider}|{model}"`: exhausted (`7200s`).
- **Known gaps:** Per-model free-pool failover (`is_free_model_limit`, `mark_model_exhausted`, `opencode::next_free`, `kilo::next_free`) is completely unwired in `jobexec.rs`/`run.rs`; one free-model limit pauses the entire provider for 1 h [src/jobexec.rs:L267], [src/jobexec.rs:L972]. Failed fallback attempts discard partial usage [src/jobexec.rs:L991-L992].

### 3. Provider Detect Cache & Live Model Cache
- **Location & typing:** `DetectCache` implicit fields (`snapshot: Option<(Instant, Vec<ProviderInfo>)>`, `in_flight: bool`, `in_flight_forced: bool`) with `Condvar` [src/agent/detect.rs:L754-L912]; `CachedModels` + `<config>/models-cache.json` keyed by binary `(path, size, mtime_secs)` [src/agent/opencode.rs:L60-L236].
- **States:** `cold` / `fresh` (`<60s` detect, `<30m` models) / `stale`.
- **Known gaps:** If `thread::Builder::spawn` fails or `probe_all` panics inside `finish_real_refresh`, `in_flight` stays `true` permanently and deadlocks `detect(true)` waiters [src/agent/detect.rs:L854-L911].

### 4. Exam Attempt, Grading, Contest & Spaced-Repetition Lifecycles
- **Location & typing:** Stringly-typed `Attempt.status` (`"in_progress"` | `"submitted"` | `"graded"`), `Grading.status` (`None` | `"pending"` | `"graded"` | `"error"`), `Contest` (`None` | open `resolution: ""` | resolved), `needs_transcription: bool` [src/exam/types.rs:L90-L162], [src/exam/store.rs:L305-L688], [src/exam/grade.rs:L147-L258].
- **Spaced repetition:** `ConceptState` (`box_index: 0..=5`, intervals `[1, 2, 5, 12, 30, 60]` d, `lapses`, `confident_error`, `due`) fully derived into `progress.json` by `Store::recompute` [src/exam/summary.rs:L29-L42], [src/exam/store.rs:L728-L806].
- **Persistence:** `<course>/study/exam/attempts/<aid>.json` (owner) or `<config>/guests/<learner>/<course>/exam/attempts/<aid>.json` (guest).
- **Known gaps:**
  - `apply_grades`, `start`, and `mark_grading_error` all accept `"in_progress"` attempts without rejecting [src/exam/grade.rs:L147-L151], [src/exam/store.rs:L565-L578], [src/exam/store.rs:L672-L688].
  - `public_attempt` strips secrets via denylist `a.status == "in_progress"`, and `Store::import` does not validate `status` (empty/unknown status bypasses secret stripping) [src/exam/types.rs:L230-L257], [src/exam/store.rs:L711-L725].
  - `apply_grades` clears `needs_transcription = false` as soon as `>= 1` answer is transcribed, even if other paper items were skipped [src/exam/grade.rs:L242-L244].
  - `abandon()` deletes the attempt JSON but orphans `<dir>/scans/<aid>/` [src/exam/store.rs:L623-L632]; scan upload/delete routes ignore attempt mode and status [src/api/exam_extra_routes.rs:L277-L428].
  - `fail_grade` / partial `apply_grades` return `Err` without publishing SSE `changed(exam)` [src/jobexec.rs:L1554-L1586].

### 5. Staged Delete / Undo (`StagingTx`)
- **Location & typing:** `UndoManifest.state: String` [src/trash.rs:L47-L417].
- **States & persistence:** `"staging"` -> `"staged"` (15 s TTL, `DEFAULT_UNDO_TTL_SECS`) -> `"restoring"` | `"finalizing"` -> directory removed. Persisted in `<root>/.carrel-staged/<token>/meta.json` + `payload/`. Periodic reaper runs every 5 s (`reconcile(root, false)`), startup crash recovery runs `reconcile(root, true)` [src/main.rs:L800], [src/main.rs:L1078-L1097].
- **Known gaps:**
  - Failed cross-device `copy_recursive` inside `move_path` leaves a partial payload while original `src` is intact; `Drop` rollback then deletes intact `src` and replaces it with the partial copy [src/trash.rs:L160-L175], [src/trash.rs:L248-L262].
  - Transient error during `apply_restore_ops` leaves entry stuck in `"restoring"` until restart (`restore()` returns 404, `finalize()` refuses, periodic reaper ignores) [src/trash.rs:L300-L390].
  - `RestoreSettings` and `RestoreJob` delete the staging dir before `post_undo` applies them (non-crash-safe) [src/api/lifecycle_routes.rs:L215-L228].

### 6. OS Advisory Locks & Schema Versioning
- **Location & typing:** `LockStatus` Rust enum (`Free`, `Locked(Option<LockMetadata>)`, `StaleMetadata`, `Unavailable`) [src/lock.rs:L47-L52]; `SchemaCheck` Rust enum (`Missing`, `Current(u32)`, `Legacy(u32)`, `TooNew`, `Corrupt`) [src/schema.rs:L19-L25].
- **Persistence:** `<library>/.carrel.lock` + `.carrel.instance.json`, `<config>/.carrel-cfg.lock`, `.carrel-backups/`.
- **Known gaps:** Unix `Drop` calls `unlock()` then `remove_file()`, enabling a split-inode mutual-exclusion race [src/lock.rs:L190-L196], [src/lock.rs:L225-L230]. Schema migration discards backup errors (`let _ = backup_before_migration(...)`) before overwriting v0 files [src/schema.rs:L96], [src/config.rs:L311].

### 7. Remote Pairing, Invites, Devices, LAN Listener & Tailscale
- **Location & typing:** `RemoteInner` (`scope: String`: `"read"` | `"study"` | `"guest"`; fail-closed `error: Option<String>`; single in-memory `pairing` slot with 5 m TTL; in-memory `failures` lockout: 10 fails / 10 m) [src/remote.rs:L347-L1215]; `ListenerControl` enum + `LiveListenerController::State` [src/remote/controller.rs:L22-L170]; `TailscaleStatus` + `CliTailscaleSetup` [src/remote/setup.rs:L81-L378].
- **Persistence:** Hashed invites (max 20, 7 d TTL) and devices (max 20, 30 d idle expiry) in `<config>/devices.json`.
- **Known gaps:**
  - `pair()` does not check `inner.runtime.enabled`, and disabling remote or `delete_guest()` does not clear `inner.pairing` [src/remote.rs:L972-L1069], [src/remote.rs:L1181-L1214].
  - Lockout clears `inner.pairing` on the 11th failure instead of the 10th [src/remote.rs:L987-L1020].
  - `LiveListenerController::start` binds synchronously right after `stop_locked()` without awaiting old socket close, racing `AddrInUse` on `local_only` toggle [src/remote/controller.rs:L88-L104].
  - `CliTailscaleProbe`/`CliTailscaleSetup` snapshot `find_tailscale_binary()` once at boot, breaking first-time Tailscale installation via `/api/remote/tailscale/setup` [src/remote/cli.rs:L116-L134], [src/remote/setup.rs:L105-L113].

### 8. AppState Library, Lessons, Threads, Tutor, Materials & Digests
- **AppState library:** `loaded: AtomicBool` + `library_status` (`"ok"` | `"unavailable"` -> 409 `NO_LIBRARY` / 503 `LIBRARY_UNAVAILABLE`) [src/app.rs:L75-L305]. Concurrent `set_library` can desync `self.current` vs `self.lock` [src/app.rs:L253-L302].
- **Lesson & DailyTarget:** `LessonProgress.status` (`"new"` | `"reading"` | `"done"`), derived status (`"planned"` | `"ready"` | `"reading"` | `"done"` + `skipped.json`), `DailyTarget.status` (`"past"` | `"complete"` | `"exam_day"` | `"tight"` | `"on_track"`) [src/library.rs:L425-L445], [src/api/course_cards.rs:L55-L80].
- **Threads:** `Thread.status` (`"pending"` | `"answered"` | `"error"`) in `threads.json` [src/api/content/interactions.rs:L116]. Cancelled/restarted `thread.answer` jobs leave threads stuck in `"pending"` forever; `post_message` does not dedupe concurrent pending jobs [src/api/content/interactions.rs:L646-L693].
- **Tutor sessions:** Absent / fresh (`provider` & lesson stamp match, `turns < 8`) / stale in `<config>/tutor-sessions.json` [src/tutor.rs:L41-L148]. Empty real-provider session ID saves `"offline-{job_id}"` causing `--resume` failure every turn [src/api/content/interactions.rs:L553-L556]; `delete_tutor` lacks `with_tutor_lock` [src/api/content/interactions.rs:L857-L878]; `restart_tutor` bypasses failover/pause [src/jobexec.rs:L1051-L1076].
- **Materials & Digests:** `role` (`"course"` | `"exercise"` | `"notes"` | `"work"` | `"ignore"`), `by` (`"auto"` -> `"ai"` -> `"learner"`), `MaterialPlan` enum (`Skip` | `Classify` | `Digests`), `digest::File.state` (`"missing"` | `"stale"` | `"ready"`) + `figures_pending` [src/app.rs:L49-L53], [src/materials.rs:L31-L57], [src/digest.rs:L73-L84]. `rescan_materials` drops non-truth files from `materials.json` [src/api/content/course.rs:L281-L303]; failing/incomplete `Classify` starves auto-digesting indefinitely [src/app.rs:L63-L71].

## Frontend State Machines (`web/`)

1. **Exam Flow** ([web/app/pages/c/[id]/exam/[aid].vue:L43-L49], [web/app/components/exam/ExamRunner.vue], [web/app/components/exam/ExamReview.vue]): `loading` -> `start` -> `runner` | `paper` -> `review` (`submitted` + active grade job / scan upload queue <-> `graded` via `contest`). Gaps: ignores server drafts on load, `@expire` races manual submit, scan filename collision after delete, `preparing` counter can get stuck.
2. **SSE & Job Store** ([web/app/stores/jobs.ts:L55-L231]): `disconnected` -> `connected` <-> `reconnecting` (exponential backoff `1s..30s` + jitter, 50 s watchdog). Gaps: backend `: ping` comment heartbeats never fire `onMsg` (causing 50–65 s reconnect storms), `resyncAfterReconnect` skips `courseStore` invalidation and `jobListeners`, unpaired phones loop 401 reconnects.
3. **Destructive Delete + Undo** ([web/app/composables/useLifecycle.ts:L39-L108], [web/app/stores/ui.ts:L56-L67]): optional confirm -> optimistic apply -> `HAS_DEPENDENTS` cascade confirm -> `undo_token` 14 s toast -> Undo | expire. Gaps: max-4 toast queue can evict an active Undo toast; `api.finalizeUndo` is never called.
4. **Lesson Selection & Threads** ([web/app/pages/c/[id]/lessons/[lid].vue], [web/app/composables/useLessonAnchors.ts]): selection -> `SelectionToolbar` -> thread `pending` -> `answered` | `error`, rendered in margin / `<Teleport>` inline / unanchored list. Gaps: `ThreadCard.send()` clears draft synchronously before API call; edit/delete/redraw controls aren't gated by `canStudy()`.
5. **Boot, Auth & Library Gate** ([web/app/middleware/auth-library.global.ts:L17-L43], [web/app/stores/app.ts]): boot -> `unpaired` (`/pair`) | `no library` (`/library-picker` or `/welcome`) | `ready` (`owner` / `study` / `read` / `guest`). Gaps: `setNoLibraryHandler` is dead (never registered); `setInfo` compares `library` by object reference and skips `clearEtags()`/`clearPrefetchCache()`.
6. **Service Worker & Offline Sync** ([web/pwa/sw.js:L13-L129], [web/app/stores/offline.ts:L31-L108], [web/app/api/client.ts:L100-L203]): `online` <-> `net.offline` / `net.browserOffline`; per-course `idle` -> `saving` -> `kept` (6 h auto-refresh). Gaps: `studyData` doesn't fall back on Tailscale `502`; `net.offline` never clears on `online` event (locking out writes); `pwa.ts` never resets `registered` on unpair.
7. **Phone Pairing Lifecycle** ([web/app/components/PhoneAccess.vue], [web/app/pages/pair.vue]): PC `disabled` -> `enabled` -> 5 m auto-rotating QR -> `justPaired`; Phone `?code=` -> HttpOnly cookie -> reload -> 401 wipe & redirect. Gaps: failed `api.unpair()` skips `onUnpairedDevice()` cleanup; `pairedBefore` is non-reactive.

