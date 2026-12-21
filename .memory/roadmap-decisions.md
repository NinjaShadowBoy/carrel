---
name: roadmap-decisions
description: "Shipped Phase 0-4 decisions (2026-12-19) and enduring guardrails: native CLI adapters + ureq HTTP (no ACP), live agent queue, FSRS-5 + CM6, unified app chat, and hardened OCI presets."
metadata:
  type: decision
  status: active
  updated: 2026-12-21
---

# Roadmap & Architectural Decisions (Phases 0–4 Shipped `2026-12-19`)

Authoritative details live in `docs/roadmap.md` and `docs/DECISIONS.md`. All five phases (`ed1eb4c`..`8fcb7bb`) shipped on `main` (`src/` `53,879` LOC `-12.1%`, `web/app/` `29,548` LOC `-4.8%`, `web/dist/` `5.6M` `-53.3%`, `581` Rust tests, `51` Vitest tests, `0` warnings).

## Shipped Phases (`ed1eb4c`..`8fcb7bb`)

- **Phase 0 Wave 1 (`ed1eb4c`):** Cut Mascot, mock server, 7 Tier-B npm deps, non-CS visual engines (`scene`/`labelplace`/`atlas`/`plot`/`layout`), `atlases/`, `assets/`, `src/assets.rs`, PlantUML, remote icon scrapers; fixed web P0s (`now.ts`, post-hydration KaTeX sanitize, `<NuxtPage :key="id">`, SW `502`, `net.offline`, `jobs.ts` ping/resync/upsert, `ExamRunner` draft hydration).
- **Phase 0 Wave 2 (`be83111`):** Cut Guests/Funnel/Invites/`src/remote/setup.rs`, 15 s staged undo (`src/trash.rs`), and `ETag`/`If-Match` theater (`useLifecycle.ts`); fixed `.carrel` ZIP streaming, `missing_pdfs`, Unix lock Drop, `--web-dir` traversal, Poppler scanned detection, `restricted |=`, `Config` RMW lock, BOM-safe `exam/store.rs`.
- **Phase 0 Wave 3a (`15e2d19`):** Collapsed 9 CLIs -> 3 (`claude`, `codex`, `opencode` with `--pure`), fixed Codex `exit_code != 0`, swapped `collect_job_docs`, `materials.digest` continuation, `GET /api/jobs` log strip, `LiveJobBuffer`, `CancelToken` + `process_group(0)` + timeouts, SSE `event: ping` + `resync`, `DetectCache` drop guard.
- **Phase 0 Wave 3b (`11cbf15`):** Typed Rust enums (`AttemptStatus`, `GradingStatus`, `JobStatus`, `ThreadStatus`, `JobKind`), inverted upward `crate::api` imports (`src/event_hub.rs`, `telemetry.rs`, `analytics.rs`, `tutor.rs`, `jobs/store.rs`), split `src/jobexec.rs` -> `src/jobs/` and `src/main.rs` -> `src/cli/`.
- **Phase 1 (`dce3f9c`):** Direct `ureq` streaming OpenAI-compatible HTTP runner (`src/agent/http.rs`, `"http"` provider, `http_has_key`), typed `ActivityDetail` + `job.usage` live streaming, `TaskQueueBar.vue`, upgraded `JobLog.vue`.
- **Phase 2 (`ad5d480`):** Pure-Rust FSRS-5 (`src/exam/fsrs.rs`) with `exam_date` scheduling, 3 objective matchers (`numeric_tol`, `exact_output`, `canonical_set`), `code_write` format + lazy CodeMirror 6 `CodeEditor.vue` (`check-bundle.ts` `codemirror` guard), 2-variant default prompt.
- **Phase 3 (`248f177`):** `GET /api/courses/{id}/search`, `PUT /api/courses/{id}/syllabus/order`, streaming `POST /api/chat/turn` (HTTP + empty-tempdir CLI fallback + 17-tool allowlist + 64 KiB cap), `web/app/lib/actions.ts`, `proactiveContext.ts`, lazy `AssistantPanel.vue`, `AppSidebar.vue` + static `Carrel Assistant` card + dashboard KPI/filter/sort polish.
- **Phase 4 (`8fcb7bb`):** Hardened localhost-owner OCI preset practical exams (`src/sandbox/{mod,presets,harness}.rs`, 6 compiled presets `python`/`sql`/`c-gcc`/`rust`/`java-jdk`/`elixir`, stdin-tar, 128-bit nonce, `POST .../exam/attempts/{aid}/run`, `POST /api/tools/sandbox/pull`, `carrel-rs sandbox`, `doctor` `Sandbox:`, two-stage hybrid grading, `ExecResultsPanel.vue`, Settings opt-in card).

- **Post-Phase 4 Wave (2026-12-21):**
  - **Kiri runtime & 14 presets (`src/sandbox/`):** Added `kiri` CLI + `docker --context kiri` detection (prefers running daemon `kiri` -> `podman` -> `docker`), fixed `env_clear()` host-env bug, deduplicated `image inspect` (11 checks for 14 presets), added `--memory-swap`-only unknown-flag fallback, `POST /api/sandbox/recheck` (Owner-only, library-free), enriched `SandboxStatus`, `SandboxSetupGuide.vue` OS-tabbed copyable commands + inline `/settings#sec-sandbox` exam links, `TMPDIR=/work/tmp`, JVM/Node/Go/Ruby/.NET offline env flags, and Tier 1 (`cpp`, `javascript`, `typescript`, `go`, `bash`) + Tier 2 (`php`, `ruby`, `csharp`) presets (`TODO(digest-pinning)`, `sql-postgres` deferred).
  - **Lazy `TechIcon.vue` & CM6 grammars:** Moved 6 SVGs from `web/app/assets/tech/` to `web/public/tech/` (15 lazy SVGs total) and added lazy CM6 `go`, `ruby`, `csharp`, `php` via `@codemirror/legacy-modes` / `simpleMode` (`entryJsGzip` 395.9 kB / 97%, `totalGzip` 1420.9 kB / 99%).
  - **Approach F interview workspaces (`src/scenario/`, `src/workspace/`, `src/api/scenarios.rs`):** Hybrid host workspace + optional loopback-only dev-server container + clean-room stdin-tar grader (zero bundled VS Code/sshd), pure-Rust `oracle.patch` validator, two-phase Baseline+Oracle gate, `EditorKind` argv launcher, `.devcontainer/devcontainer.json` generator, and `SECRET_FIELDS` extension (`oracle_patch`, `hidden_tests`, `solution_notes`, `grading`).

## Enduring Guardrails (Do Not Violate)

- **No ACP migration for core runners:** Keep native CLI adapters + 1 `ureq` HTTP runner (`src/agent/http.rs`). ACP lacks native `--tools ""`, strict JSON-schema, and `--setting-sources ""` (~70k token savings on Claude) [docs/DECISIONS.md:L28].
- **No unsandboxed host compiler execution over HTTP:** `POST .../run` stays `Scope::Owner`, opt-in (`practical_runner_enabled: false`), zero host fallback, zero `-v` bind mounts (stdin-tar), hardened OCI flags, 128-bit nonce.
- **No heavy WASM runtimes or custom tool downloaders:** Do not bundle Pyodide/DuckDB-WASM or `sql.js`; `sql` reuses `python:3.12-slim` + stdlib `sqlite3`.
- **No bundled VS Code Server / `sshd` / PTY shell / LSP / `carrel-rs tp` CLI tutor:** Approach F interview workspaces launch the learner's local host editor via argv and never mount `<library>` or `private/` into dev-server containers.
- **No fuzzy keyword-bag grading or weak local models on `exam.grade`:** Enforce risk-split HTTP routing and limit deterministic matchers to objective outputs or container test suites.
- **No parallel backend RPC layer or shell/file tools in App Chat:** Keep the unified declarative `web/app/lib/actions.ts` registry executing through existing `/api/*` routes, 3 confirmation tiers, active-exam lockout, `<untrusted_course_data>` fencing, and `sessionStorage`-only history.

Related: see .memory/architecture-audit.md, .memory/state-machines.md, .memory/project-overview.md, and .memory/gotchas.md.
