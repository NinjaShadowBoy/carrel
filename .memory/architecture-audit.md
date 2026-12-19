---
name: architecture-audit
description: "2026-12-18 audit ledger resolved across Phase 0-4 commits (ed1eb4c..8fcb7bb); read for fixed bug context and intentional tradeoffs."
metadata:
  type: note
  status: active
  updated: 2026-12-19
---

# Architecture Audit Ledger (`2026-12-18`, Resolved `2026-12-19`)

All high-severity backend bugs, security/isolation flaws, locking/streaming races, frontend sync bugs, and layering violations identified in the `2026-12-18` audit were resolved across Phases 0–4 (`ed1eb4c`..`8fcb7bb`). For the current lifecycle map, see .memory/state-machines.md; for build/toolchain traps, see .memory/gotchas.md.

## Resolved High-Severity Backend Bugs

- **Swapped `collect_job_docs` args** -> **RESOLVED (`15e2d19`)**: Fixed argument order in `src/jobs/` (covered by `jobs_live_contract::p0_collect_job_docs_includes_mission_and_syllabus`).
- **Stalled `materials.digest` continuation batches** -> **RESOLVED (`15e2d19`)**: Continuation batches now call `enqueue_async` under locks (covered by `jobs_live_contract::p0_materials_digest_continues_multi_batch_via_enqueue_async`).
- **Broken job cancellation, timeouts, process-group kill & buffered live logs** -> **RESOLVED (`15e2d19`, `dce3f9c`)**: Added `CancelToken`, Unix `CommandExt::process_group(0)` (`TERM` -> 300 ms -> `KILL` on `-pgid`, zero `unsafe`), Windows `taskkill /T /F`, default timeouts, `LiveJobBuffer` (2000 live / 250 persisted entries, 2 KiB previews), and `GET /api/jobs` log stripping.
- **Provider failover model leak, 9-CLI sprawl & `opencode --standalone` crash** -> **RESOLVED (`15e2d19`, `dce3f9c`)**: Collapsed 9 CLIs to 3 (`claude`, `codex`, `opencode`), switched `opencode` to `--pure`, fixed Codex `exit_code != 0`, cleared `job.model` on failover, wired free-pool exhaustion rotation, stopped swallowing `prompt::assemble` errors, and added direct `ureq` OpenAI-compatible HTTP runner (`src/agent/http.rs`).
- **Poppler/Mutool PDF fallback silent vision disable** -> **RESOLVED (`be83111`)**: Fixed Poppler scanned detection and `box_key` delimiter collision.
- **Tailscale auto-installer / Funnel probe bug** -> **RESOLVED (`be83111`)**: Deleted `src/remote/setup.rs` (521L) and Tailscale Funnel routing; kept single-owner Tailscale-Serve HTTPS + simple pairing + phone PWA.
- **Additional backend bugs** -> **RESOLVED (`be83111`, `ed1eb4c`, `11cbf15`)**:
  - `Library::read_course` now uses `restricted |=` instead of `=`.
  - PlantUML runner/probe deleted (`ed1eb4c`); legacy `.svg` files still display.
  - `missing_pdfs` no longer creates empty parent dirs; package import invalidates `search` cache; `.carrel` ZIP export/import streams cleanly.
  - `exam/store.rs` strips UTF-8 BOM and tolerates corrupt attempts without aborting `load_attempts()`.
  - `AppState` and `Config` RMW paths use proper locking.

## Resolved Security & Isolation Leaks

- **Multi-user guest isolation & Funnel leaks** -> **RESOLVED (`be83111`)**: Removed multi-user guest accounts, invites, and Funnel routing; Carrel is single-owner (library + optional single-owner Tailscale-Serve paired phone).
- **Post-DOMPurify KaTeX XSS in `DiagramFigure.vue`** -> **RESOLVED (`ed1eb4c`)**: Sanitizes *after* KaTeX hydration (covered by `web/tests/diagram-figure.test.ts` and `check:structure`).
- **`--web-dir` host file-existence oracle** -> **RESOLVED (`be83111`)**: Fixed encoded absolute and traversal path blocking (covered by `api::static_files::tests::explicit_web_dir_blocks_encoded_absolute_and_traversal_paths`).
- **Exam secret stripping denylist gap** -> **RESOLVED (`11cbf15`)**: Converted `AttemptStatus` to a typed Rust enum with allowlist secret stripping (covered by `exam::store::tests::attempt_status_allowlist_strips_secrets_and_guards_transitions`).
- **HTTP API key exposure** -> **RESOLVED (`dce3f9c`)**: `GET /api/app` redacts the HTTP API key and exposes `http_has_key: bool` (covered by `jobs_live_contract::get_app_redacts_http_api_key_and_exposes_has_key`).
- **In-app chat prompt-injection / tool exposure** -> **RESOLVED (`248f177`)**: `POST /api/chat/turn` enforces a static 17-tool allowlist, 64 KiB body cap, `<untrusted_course_data>` fencing, active-exam lockout, and empty-tempdir read-only CLI fallback (`tests/chat_contract.rs`).
- **Practical code execution boundary** -> **RESOLVED (`8fcb7bb`)**: `POST /api/courses/{id}/exam/attempts/{aid}/run` is strictly localhost-owner (`Scope::Owner`), opt-in (`practical_runner_enabled: false` default), zero host fallback, zero bind mounts (stdin-tar), hardened OCI flags, and 128-bit nonce (`tests/sandbox_contract.rs`).

## Resolved Crash-Safety, Locking & Concurrency Flaws

- **Cross-device `trash::move_path` rollback bug & `If-Match` TOCTOU theater** -> **RESOLVED (`be83111`)**: Deleted `src/trash.rs`, `.carrel-staged/`, `web/app/composables/useLifecycle.ts`, and `ETag`/`If-Match` choreography; replaced destructive deletes with confirm modals + `.carrel-backups/` pre-delete snapshots.
- **Unix lockfile unlink race** -> **RESOLVED (`be83111`)**: Fixed `LibraryLock::drop` and `ConfigLock::drop` not to unlink the lock file on Unix.
- **`DetectCache` panic/spawn deadlock** -> **RESOLVED (`15e2d19`)**: Guarded `in_flight` flag with a Drop guard.

## Resolved Frontend Sync, Offline & UI Bugs

- **SSE heartbeat mismatch & reconnect storms** -> **RESOLVED (`15e2d19`, `ed1eb4c`)**: Backend emits `event: ping\ndata: {}\n\n`, `EventHub` buffer raised to `1024` with explicit `{"type":"resync"}` on lag; `stores/jobs.ts` routes `loadJobs()` through `upsert()` and handles `resync` (covered by `tests/sse_contract.rs` and `web/tests/jobs-store.test.ts`).
- **Timer sprawl, stale child pages, SW `502`, `net.offline` lockout** -> **RESOLVED (`ed1eb4c`)**: Shared refcounted `web/app/lib/now.ts` timer, `<NuxtPage :key="id">`, SW `502` throw fallback, and `online` recovery clearing `net.offline`.
- **Mascot bloat & drifting mock server** -> **RESOLVED (`ed1eb4c`)**: Deleted decorative Butler mascot (`-2,854L`), `web/app/mock/`, and 7 Tier-B npm packages; replaced mascot with compact static `Carrel Assistant` card in `AppSidebar.vue` (`248f177`).

## Resolved Layering Violations & Remaining Intentional Tradeoffs

- **Upward `crate::api` imports** -> **RESOLVED (`11cbf15`)**: Extracted `src/event_hub.rs`, inverted `telemetry.rs`, `analytics.rs`, `tutor.rs`, and `jobs/store.rs`, split `src/jobexec.rs` -> `src/jobs/` and `src/main.rs` -> `src/cli/`. Zero hits for `grep -rn "crate::api" src/ --exclude-dir=api`.
- **Remaining intentional tradeoffs (not bugs):**
  1. Single-owner local-first desktop model (no multi-user accounts or Funnel).
  2. In-memory `LiveJobBuffer` + whole-file `store.json` persistence on job lifecycle transitions only.
  3. Stat-fingerprinting in `src/search.rs` instead of an OS file watcher.
  4. Root `/` hash-mode SPA mount (`API_BASE = 'api'`).
  5. English substring classification in `src/agent/fallback.rs` for CLI quota/auth detection.
  6. Unrotated `jobs/analytics.jsonl` (lightweight append-only per-job events).
