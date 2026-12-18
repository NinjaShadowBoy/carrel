---
name: architecture-audit
description: "2026-12-18 audit of verified bugs, guest-isolation/XSS leaks, lock/TOCTOU races, SSE/offline flaws, and implicit assumptions; read before triaging fixes or refactoring."
metadata:
  type: note
  status: active
  updated: 2026-12-18
---

# Architecture Audit (`2026-12-18`)

Code-verified bugs, security/isolation flaws, concurrency holes, frontend sync issues, and baked-in assumptions in `_carrel-rs`, audited on `2026-12-18`. For the full state machine map, see .memory/state-machines.md; for day-to-day build/toolchain gotchas, see .memory/gotchas.md.

## High-Severity Backend Bugs

- **Swapped arguments in `collect_job_docs` disable startup context for every production job:** `collect_job_docs(course_dir, primary_lang, kind, params)` [src/agent/prompt.rs:L542-L547] is called as `collect_job_docs(course_dir, &job.kind, &course.primary_language, &job.params)` [src/jobexec.rs:L2046-L2051], so `kind` receives `"en"`/`"fr"` and always returns `Vec::new()`.
- **Multi-batch `materials.digest` follow-up jobs stall in `"queued"` forever:** Continuation batches (>12 figure pages) call `self.queue(...)` instead of `enqueue_async(...)`, never spawning a worker [src/jobexec.rs:L1938-L1952]. Also `digest::status_for`/`ready` reports `"ready"` even when `figures_pending` is non-empty [src/digest.rs:L197-L208].
- **Job cancellation & timeouts broken in production:** No cancellation handle/PID kill exists for running jobs [src/agent/run.rs:L25-L54], [src/api/jobs.rs:L871-L895]; `CliProvider::run` leaves `spec.timeout = None` [src/jobexec.rs:L220-L234]; Unix `kill_tree` runs `kill -9 <pid>` without `setpgid`, orphaning grandchildren that hold pipes open [src/agent/run.rs:L439-L453]; live `job.log` entries are buffered until subprocess exit [src/jobexec.rs:L235-L241].
- **Provider failover model leak & Claude-only flags:** Failover never clears `job.model` when the next provider has default `""`, passing e.g. `-m sonnet` to `codex` [src/jobexec.rs:L934-L941]. 8 of 9 providers drop `spec.system_prompt` and `spec.no_tools` [src/agent/run.rs:L121-L367]. Per-model free-pool failover (`is_free_model_limit`, `mark_model_exhausted`) is unwired [src/agent/fallback.rs:L133-L188].
- **Poppler/Mutool PDF fallback silently disables vision detection:** `ProductionPdfEngine::pages` sets `boxes: []`, `paths: 0`, `images: 0` [src/pdf.rs:L1463-L1478], so `pdf::analyze` never marks figures or scanned `no_text` pages [src/pdf.rs:L171-L180]. `pdf::box_key` concatenates 4 ints with no delimiter, colliding coordinates [src/pdf.rs:L96-L99].
- **Tailscale probe/setup caches `binary: None` forever at boot:** First-time Tailscale install via `/api/remote/tailscale/setup` hangs 600 s and fails because `CliTailscaleProbe` never re-discovers the installed binary [src/remote/cli.rs:L116-L134], [src/remote/setup.rs:L105-L113].
- **Additional backend bugs:**
  - `Library::read_course` overwrites `course.json`'s `restricted: true` with `=` instead of `|=` [src/library.rs:L207].
  - `PlantUML` JAR version probe reads `stderr` and checks for `plantuml.include.path`, neither of which `jar_version_command` emits [src/visual/render.rs:L340-L353], [src/visual/render.rs:L435-L445].
  - `missing_pdfs` creates empty parent dirs in the course folder as a side effect of `jailed_rel` [src/api/packages/import.rs:L262-L277], [src/api/packages/import.rs:L489-L512]; package import doesn't call `search::invalidate` [src/api/package_routes.rs:L219-L247].
  - `PUT /courses/{id}/lessons/{lid}` module change doesn't move the lesson in `syllabus.json` [src/api/lifecycle_routes.rs:L714-L775]; `POST /api/jobs` rejects nested `attach` paths via `valid_name` [src/api/jobs.rs:L705-L715]; `PUT /glossary/terms/{tid}` cannot clear `lessons` to `[]` [src/api/lifecycle_routes.rs:L1323-L1325]; `delete_module` skips job cancel and `tutor::delete` [src/api/lifecycle_routes.rs:L1114-L1188].
  - `exam/store.rs` parses JSON without `fsutil::strip_bom`, and one corrupt attempt aborts `load_attempts()` [src/exam/store.rs:L215-L373].
  - `AppState::new_without_library` opens `std::env::temp_dir()` and reads `/tmp/carrel.json` [src/app.rs:L111-L115].

## Security & Guest-Isolation Leaks

- **Guests can mutate/delete owner diagrams & bypass AI caps:** `Scope::Learn` (which includes guests and Tailscale Funnel) covers diagram `redraw`, `active`, and `DELETE .../variants/{vid}` [src/api/listener.rs:L326-L339], and [src/api/content/diagrams.rs:L419-L451] does not isolate by `learner` or check `guest_daily_ai`.
- **Guest tutor diagrams write into owner library:** `process_tutor_diagrams` writes into `<library>/<course>/study/` [src/jobexec.rs:L1508-L1516]; guest course cards/syllabus leak owner lesson statuses and stats [src/library.rs:L227-L261], [src/api/course_cards.rs:L198-L253].
- **Post-DOMPurify XSS in diagram math hydration:** `DiagramFigure.vue` sanitizes *before* `hydrateDiagramSvg()`, where `upgradeTextWithKatex()` leaves non-`$...$` text unescaped in `div.innerHTML` inside `<foreignObject>` before rendering with `v-html` [web/app/components/lesson/DiagramFigure.vue:L120-L121], [web/app/lib/diagramSvg.ts:L216-L249].
- **Unsanitized `v-html` QR SVGs & unvalidated `href` schemes:** [web/app/components/phone/PhonePairingCard.vue:L29], [web/app/components/phone/TailscaleSetupSection.vue:L52] skip DOMPurify; `primary_source.url` and diagram `credits[].url` bind raw `href` without `^https?:` check [web/app/pages/c/[id]/lessons/[lid].vue:L110], [web/app/components/lesson/DiagramFigure.vue:L595].
- **`--web-dir` host file-existence oracle:** `/%2Fetc%2Fpasswd` decodes to `"/etc/passwd"` after stripping leading `/` and replaces `dir` in `dir.join(&*rel).is_file()` [src/api/static_files.rs:L47-L55].
- **Scope bypass on `POST /api/jobs/{id}/resume`:** Allows `Scope::Study` without checking `DEVICE_JOBS` [src/api/listener.rs:L263-L265].
- **Unsigned tool downloads & dangling-symlink gap:** D2/PlantUML/Poppler installers verify only GitHub API `size` (no SHA-256 pinning/signature) and delete existing tools before replacing [src/pdf.rs:L1021-L1144], [src/visual/render.rs:L236-L286]. `safe_join` lets dangling symlinks pass [src/fsutil.rs:L234-L254].

## Crash-Safety, Locking & Concurrency Flaws

- **Cross-device `trash::move_path` rollback destroys intact data:** Records `MoveBack` before copying; a mid-directory copy failure causes `StagingTx::drop()` to delete intact `src` and move the partial copy over it [src/trash.rs:L160-L175], [src/trash.rs:L248-L262].
- **Unix lockfile unlink race:** `LibraryLock::drop` and `ConfigLock::drop` call `unlock()` then `remove_file()`, allowing split-inode concurrent locks on Unix [src/lock.rs:L190-L196], [src/lock.rs:L225-L230].
- **Systemic `If-Match` TOCTOU & unlocked writes:** All ETag-guarded routes check `If-Match` *before* `with_path_lock` [src/api/lifecycle_routes.rs:L348-L378], [src/api/app.rs:L118-L135]; `Config` mutations call `load_checked()` outside `with_path_lock` [src/config.rs:L321-L478]; `digest::record_pending` writes `digest/index.json` unlocked [src/digest.rs:L533-L536]; `create_record`/`create_reference` and package imports write unlocked.
- **Non-atomic fallback:** `fsutil::write_atomic` falls back to `truncate(true)` in-place write on `PermissionDenied` [src/fsutil.rs:L546-L666].
- **Async blocking & RAM spikes contradicting "streaming" docs:** Package export ([src/api/packages/export.rs:L75-L118]) and import ([src/api/packages/inspect.rs:L262-L299]) buffer up to 300 MiB ZIPs/entries in RAM synchronously on Tokio workers; `GET /file` reads full files into RAM [src/api/courses.rs:L107-L159]; `search.rs` holds global `CACHE` lock during disk indexing and rebuilds postings on every query [src/search.rs:L338-L360], [src/search.rs:L760-L767].

## Frontend Sync, Offline & UI Bugs

- **SSE heartbeat mismatch causes 50–65 s reconnect storms:** Backend sends comment heartbeats (`: ping\n\n`), which never trigger JS `EventSource` `onMsg`; frontend's 50 s watchdog tears down SSE and calls `resyncAfterReconnect()` every minute when idle [web/app/stores/jobs.ts:L180-L228].
- **Incomplete reconnect resync:** `resyncAfterReconnect()` skips `courseStore.byId` invalidation and `changedListeners`; `loadJobs()` bypasses `upsert()`, dropping `jobListeners` and completion toasts [web/app/stores/jobs.ts:L138-L147], [web/app/stores/jobs.ts:L233-L251].
- **Course switching reuses stale child pages:** `<NuxtPage v-if="course" />` lacks `:key="id"`, so direct `/c/A` -> `/c/B` navigation reuses `onMounted`-only child views [web/app/pages/c/[id].vue:L126].
- **Offline cache & mutation lockouts:** `sw.js` `studyData` doesn't throw on Tailscale `502`, breaking offline fallback [web/pwa/sw.js:L92-L102]; `net.offline` never clears on browser `online` event, locking out writes until a GET succeeds [web/app/api/client.ts:L103-L157].
- **Other frontend flaws:** `useAiSetupStore` unregisters its own `onJob` listener on first component unmount [web/app/stores/aiSetup.ts:L18-L25]; `etagKey()` strips query strings so `?lang=en`/`?lang=fr` reference ETags collide [web/app/api/client.ts:L120-L126]; `CarrelMarkdown` `render()` loses component-tree `provide`/`inject` so `DiagramFigure` misses `course.primary_language` [web/app/components/CarrelMarkdown.vue:L97-L105]; `mathStarting` short-circuit skips reading `mathReady` on concurrent math blocks [web/app/lib/markdown.ts:L324-L332]; `web/app/mock/index.ts` is missing ~35+ routes; Tier B SVG disk cache locks bilingual diagrams to the first viewer's language [web/app/components/lesson/DiagramFigure.vue:L148-L216].

## Layering Violations & Baked-In Assumptions

- **Layering violations (vs `AGENTS.md` Rule 3):** `src/jobexec.rs` and `src/analytics.rs` import upward from `crate::api::*` [src/jobexec.rs:L6-L10], [src/analytics.rs:L5-L6]. `jobexec.rs` also swallows `prompt::assemble` errors (unknown `{{...}}`) into a 1-sentence fallback [src/jobexec.rs:L1264-L1265]. `build.rs` watches directories only (misses nested file edits) [build.rs:L23].
- **Baked-in assumptions:**
  1. **Windows-first host:** PowerShell-only `scripts/*.ps1`, Windows-only Poppler auto-install, `is_file()` assumed executable on POSIX [src/procutil.rs:L104-L138], `rel.len() > 240` byte cap instead of full path check.
  2. **Single trusted local user:** Guest isolation is route-table-based rather than type-enforced via a mandatory `Caller` in domain stores; loopback trusts `X-Forwarded-*` / `Tailscale-Funnel-Request` from any local process [src/api/listener.rs:L58-L68].
  3. **Low concurrency & small library:** Process-local mutexes, whole-file `store.json` rewrites on every job change, unrotated `analytics.jsonl`, no cross-tab `localStorage` sync.
  4. **Claude-shaped AI CLIs & native PDFium:** English error substrings for rate-limit/auth detection [src/agent/fallback.rs:L16-L73], exact `## ` heading coupling to `docs/formats.md`, PDFium required for figure/scan analysis.
  5. **Zero clock skew & root `/` hash-mode mount:** `ExamTimer`/QR/job durations compare client `Date.now()` to server ISO timestamps; `API_BASE = 'api'` requires pathname `/`.
- **Intentional tradeoffs (not bugs):** Optional `If-Match` for backward compat, 64-bit truncated SHA-256 ETags, lossy `broadcast::channel(256)` SSE fan-out, no auth on loopback, stat-fingerprinting in `search.rs` instead of an OS file watcher.

