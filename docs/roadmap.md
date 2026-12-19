# Carrel Roadmap (`_carrel-rs`)

> **Shipped Status (`2026-12-19`):** All five phases (**Phase 0 → Phase 4**) are **shipped on `main`** across commits `ed1eb4c`..`8fcb7bb`.
>
> **Measured final metrics vs pre-Phase-0 baseline:** `src/` **53,879 LOC** (`-12.1%`), `web/app/` **29,548 LOC** (`-4.8%`), `web/dist/` **5.6M** (`-53.3%`), **581 Rust tests**, **51 Vitest tests**, **0 warnings**, **0 upward `crate::api` imports**, **0 unsanitized `v-html`**, **0 `console.log`**.
>
> | Phase | Commit | Summary |
> |---|---|---|
> | Phase 0 Wave 1 | `ed1eb4c` | Cut mascot, mock server, 7 Tier-B npm deps, non-CS visual engines, `atlases/`, `assets/`, PlantUML, remote icon scrapers; fixed web P0s (`now.ts`, post-hydration KaTeX sanitize, `<NuxtPage :key="id">`, SW `502`, `net.offline`, `jobs.ts`, `ExamRunner` draft hydration) |
> | Phase 0 Wave 2 | `be83111` | Cut guests/Funnel/invites/`src/remote/setup.rs`, 15 s staged undo (`src/trash.rs`), `ETag`/`If-Match` theater (`useLifecycle.ts`); fixed `.carrel` ZIP streaming, `missing_pdfs`, Unix lock Drop, `--web-dir` traversal, Poppler scanned detection, `restricted \|=`, `Config` RMW lock, BOM-safe `exam/store.rs` |
> | Phase 0 Wave 3a | `15e2d19` | Collapsed 9 CLIs → 3 (`claude`, `codex`, `opencode` `--pure`), fixed Codex `exit_code != 0`, `collect_job_docs`, `materials.digest` continuation, `GET /api/jobs` log strip, `LiveJobBuffer`, `CancelToken` + `process_group(0)` + timeouts, SSE `event: ping` + `resync`, `DetectCache` drop guard |
> | Phase 0 Wave 3b | `11cbf15` | Typed Rust enums (`AttemptStatus`, `GradingStatus`, `JobStatus`, `ThreadStatus`, `JobKind`), inverted upward `crate::api` imports (`event_hub.rs`, `telemetry.rs`, `analytics.rs`, `tutor.rs`, `jobs/store.rs`), split `src/jobexec.rs` → `src/jobs/` and `src/main.rs` → `src/cli/` |
> | Phase 1 | `dce3f9c` | Direct `ureq` streaming OpenAI-compatible HTTP runner (`src/agent/http.rs`, `"http"` provider, `http_has_key`), typed `ActivityDetail` + `job.usage` live streaming, `TaskQueueBar.vue`, upgraded `JobLog.vue` |
> | Phase 2 | `ad5d480` | Pure-Rust FSRS-5 (`src/exam/fsrs.rs`) with `exam_date` scheduling, 3 objective matchers (`numeric_tol`, `exact_output`, `canonical_set`), `code_write` format + lazy CodeMirror 6 `CodeEditor.vue` (`check-bundle.ts` `codemirror` guard), 2-variant default prompt |
> | Phase 3 | `248f177` | `GET /api/courses/{id}/search`, `PUT /api/courses/{id}/syllabus/order`, streaming `POST /api/chat/turn` (HTTP + empty-tempdir CLI fallback + 17-tool allowlist + 64 KiB cap), `web/app/lib/actions.ts`, `proactiveContext.ts`, lazy `AssistantPanel.vue`, `AppSidebar.vue` + static `Carrel Assistant` card + dashboard KPI/filter/sort polish |
> | Phase 4 | `8fcb7bb` | Hardened localhost-owner OCI preset practical exams (`src/sandbox/{mod,presets,harness}.rs`, 6 compiled presets `python`/`sql`/`c-gcc`/`rust`/`java-jdk`/`elixir`, stdin-tar, 128-bit nonce, `POST .../exam/attempts/{aid}/run`, `POST /api/tools/sandbox/pull`, `carrel-rs sandbox`, `doctor` `Sandbox:`, two-stage hybrid grading, `ExecResultsPanel.vue`, Settings opt-in card) |

Living roadmap for `_carrel-rs` (updated `2026-12-19`), superseding the frozen Go-era snapshot in [archive/roadmap-learning-and-programming.md](archive/roadmap-learning-and-programming.md).

Following the `2026-12-18` architectural audit (`85,883` prod LOC = `54,720` Rust + `31,163` Web; Core Learning Loop = `24.0%` of prod code and `19.5%` of Rust prod; `20+` verified backend/frontend bugs), Carrel adopted **Option 1 (Surgical De-Gulag & Core Hardening)** as a mandatory **Phase 0 gate** before landing new capabilities. All five phases are now shipped and verified.

---

## 1. Status of the Archived Roadmap & Guardrails

Roughly 40% of [archive/roadmap-learning-and-programming.md](archive/roadmap-learning-and-programming.md) (nearly all P0 items) is already shipped in `_carrel-rs`:

| Archived item | Current `_carrel-rs` status | Source |
|---|---|---|
| §1.1 Glossary recall drills (term/def, EN/FR flip, cloze) | **Shipped** | `web/app/components/glossary/GlossaryDrill.vue` |
| §1.1 Zero-token closed-item sprints (`closed_only`) | **Shipped** | `src/exam/types.rs`, `src/exam/grading.rs` |
| §1.6 Deterministic exam-date daily target (`ComputeDailyTarget`) | **Shipped** | `src/api/course_cards.rs` |
| §2.1 `code_trace` & `parsons` validation + offline grading | **Shipped** | `src/exam/grading.rs`, `src/library/exam_bank.rs`, `agent/lesson.create.md` |
| §1.4 Stripped `.carrel` export (no personal progress/attempts) | **Shipped** *(streaming RAM fix in Phase 0)* | `src/api/packages/export.rs` |

### Non-Negotiable Architectural Guardrails (Do Not Build)

1. **No ACP migration for core provider runners:** Carrel's highest-frequency jobs need `--tools ""`, strict JSON schemas, and `--setting-sources ""` (~70k token savings on Claude). ACP targets interactive IDE sessions and requires external bridges for Claude Code and Codex. Keep 3 native CLIs (`claude`, `codex`, `opencode`) + 1 direct OpenAI-compatible `ureq` HTTP runner (see [DECISIONS.md](DECISIONS.md)).
2. **No unsandboxed host-OS compiler execution over HTTP:** Never run host `gcc`, `rustc`, `javac`, `python3`, or `bash` behind HTTP routes or over Tailscale. Practical code execution (Phase 4) runs strictly inside hardened, localhost-owner-only ephemeral OCI containers (`podman`/`docker`) with zero host fallback and zero host bind-mounts.
3. **No heavy WASM runtimes or custom tool downloaders:** Do not bundle Pyodide (~15+ MB) or DuckDB-WASM (~30+ MB) in `web/dist/`, and do not add an on-demand `sql.js` downloader — Phase 4's `sql` preset reuses `python:3.12-slim` + stdlib `sqlite3`.
4. **No mini-IDE, persistent devcontainers, PTY shell, or LSP:** Keep exams scoped to focused single-file/module tasks; real multi-file TPs stay in the student's own IDE and terminal. Do not build a `carrel-rs tp` CLI coding tutor when students already run Claude Code/Codex directly in their TP repos.
5. **No weak local models on `exam.grade`, no fuzzy keyword-bag grading, no 1-variant upfront banks:** Keep a model quality floor on rubric grading; limit deterministic matchers to objective outputs (`numeric_tol`, exact stdout, canonical sets, container test suites); generate 2 diverse variants upfront (1 closed + 1 applied) before lapse-triggered `bank.extend`.
6. **No parallel backend RPC layer or shell/file tools in App Chat:** In-app chat invokes the exact same Axum `/api/*` endpoints through one declarative frontend action registry, keeping `listener.rs` scopes, `fsutil`, and restricted-folder walls single-sourced.

---

## 2. Anti-Gulag Budget Balance Sheet

| Phase | Est. Prod LOC Delta | Binary / Bundle Impact | New Crates / npm Pkgs |
|---|---:|---|---|
| **Phase 0: Option 1 De-Gulag & Core Hardening** | **~-22,100** | **-3.6 MB** embedded SVGs, **-634 kB gz** web (`7` Tier-B pkgs + mock) | `-7` npm pkgs, `0` new crates |
| **Phase 1: `ureq` HTTP Runner + Native Live Agent Queue** | **~+1,420** *(net `-815` in `src/agent/` after 6-CLI cut)* | `+3–4 kB gz` | `0` crates, `0` npm pkgs |
| **Phase 2: Pure-Rust FSRS-5 + Stage A Exam Code Editor** | **~+630** | `0 kB` entry, `+160–195 kB` lazy gz (`CodeMirror 6` + Lezer) | `0` crates, CM6 lazy packs only |
| **Phase 3: Proactive Do-Everything In-App Chat + Dashboard Polish** | **~+1,180** *(net after `-195L` `CommandPalette` slimming)* | `0 kB` entry, `+10 kB` lazy gz | `0` crates, `0` npm pkgs |
| **Phase 4: Stage B Controlled Preset Practical Envs** | **~+750** | `0 kB` | `0` crates (`tar`/`getrandom` already present), `0` npm pkgs |
| **Net End-to-End Change vs `2026-12-18` Baseline** | **~-18,120 (-21.1%)** | **-3.6 MB binary, ~-425 kB gz smaller SPA** | **0 new Cargo crates** |

---

## 3. Prioritized Execution Plan

### Phase 0 — Surgical De-Gulag & Core Hardening *(Mandatory Gate — Freeze New Features Until Shipped)*

**1. Delete pure YAGNI & non-goal bloat (~-22.1k prod LOC, -3.6 MB binary, -634 kB gz):**
- **Decorative Mascot (`-2,854L`):** Remove `web/app/components/ui/butler/{ButlerFigure.vue,poses.ts}`, `Mascot.vue`, `lib/mascotJelly.ts`, `stores/mascot.ts`, and `ButlerFigure` usage in `JobsDrawer.vue` (already hidden on every study screen).
- **Drifting Mock Server (`-1,505L`, `-24.1 kB gz`):** Remove `web/app/mock/{index.ts,fixtures.ts}` and `dev:mock` (missing 35+ live routes).
- **Non-CS Visual Studio, Biology Atlases, Asset Scrapers, Tier B JS & PlantUML (`~-12,158 prod LOC`, `-2,916 embedded LOC / -3.6 MB`, `-7 npm deps / -610.3 kB gz`):** Remove `src/visual/{scene,labelplace,atlas,plot,layout}.rs`, `atlases/` (101 SVGs), `assets/` (`.iuml`), `src/assets.rs`, remote pack scrapers in `src/icons.rs` (retain a ~150L SVG sanitizer for `icons::sanitize_course_svg`), legacy PlantUML runner/probe (existing rendered `.svg`s still display), `assets::fetch` call in `src/visual/render.rs`, dead `render_unported`/`crop_unported` stubs in `src/visual.rs`, `web/app/lib/engines/*` (`d3-geo`, `topojson-client`, `world-atlas`, `smiles-drawer`, `vega`, `vega-lite`, `wavedrom`), and remote icon-picker plumbing. **Keep D2, PDF `crop`, and `structure`.**
- **Collapse 9-CLI Provider Zoo -> 3 CLIs (`claude`, `codex`, `opencode`) (`~-1,800 prod LOC`):** Delete `src/agent/kilo.rs` and strip `antigravity`, `cursor`, `copilot`, `cline`, and `kiro` from `stream.rs`, `detect.rs`, `run.rs`, and `FallbackChain.vue`.
- **Cut Multi-User Guests, Tailscale Funnel & Tailscale Auto-Installer (`~-2,200 prod LOC`):** Delete `src/remote/setup.rs` (521L), Funnel routing, and guest isolation branches across `remote.rs`, `listener.rs`, `exam/store.rs`, `library.rs`, `course_cards.rs`, `diagrams.rs`, and `jobexec.rs`. **Keep single-owner Tailscale-Serve HTTPS + simple pairing + phone PWA** (`window.isSecureContext` requires HTTPS on phones) and **keep `.carrel` stripped peer sharing** (fixing synchronous 300 MiB RAM buffering in `src/api/packages/{export,inspect}.rs` and missing `search::invalidate`).
- **Collapse 15 s Staged Undo & Universal ETag Theater (`~-1,750 prod LOC`):** Delete `src/trash.rs` (cross-device data-loss rollback bug), `web/app/composables/useLifecycle.ts`, and `StagingTx`/`If-Match` TOCTOU choreography from `src/api/lifecycle_routes.rs` and `web/app/api/client.ts`; replace destructive deletes with simple confirm modals + `.carrel-backups/` pre-delete snapshots.

**2. Fix verified P0 correctness, security & structural bugs:**
- **Job execution & provider wiring:** Fix swapped `collect_job_docs` args (`src/jobexec.rs:L2046-L2051`), fix `materials.digest` continuation (`enqueue_async`), strip `job.log` in `GET /api/jobs` (`src/api/jobs.rs:L395-L403`), clear `job.model` on failover and wire `opencode::next_free` / `mark_model_exhausted`, fix live `opencode` CLI crash caused by removed `--standalone` flag (`src/agent/run.rs:L261` -> use `--pure`, plus `--thinking`/`--variant` while keeping `--auto`), fix Codex `exit_code != 0` check (`src/agent/stream.rs:L746`), and stop swallowing `prompt::assemble` errors.
- **True cancel, process-group kill & timeouts:** Add `CancelToken` (`src/procutil.rs`), Unix `std::os::unix::process::CommandExt::process_group(0)` (`TERM` -> 300 ms -> `KILL` on `-pgid`, zero `unsafe` / zero `libc`), Windows `taskkill /T /F`, and default timeouts (`5 min` fast/no-tools, `30 min` agentic). Re-check cancel after semaphore acquire and before failover; mark cancelled `thread.answer` threads cleanly.
- **SSE & frontend correctness:** Change SSE heartbeat from `: ping\n\n` to `event: ping\ndata: {}\n\n`, raise `EventHub` capacity `256 -> 1024` with explicit `{"type":"resync"}` on lag, decouple live job logs into an in-memory `LiveJobBuffer` (persist `store.json` on lifecycle transitions only), consolidate `web/app/lib/now.ts` to 1 shared refcounted timer (`0` timers idle), sanitize *after* KaTeX hydration in `DiagramFigure.vue`, add `<NuxtPage :key="id">`, fix `02.boot.client.ts` double-`allow`, fix `sw.js` `502` fallback and `net.offline` recovery, and route `loadJobs()` through `upsert()`.
- **Desktop safety & module hygiene:** Fix Unix `LibraryLock::drop`/`ConfigLock::drop` unlink race, fix `--web-dir` traversal (`src/api/static_files.rs:L47`), fix Poppler fallback empty `boxes` (`src/pdf.rs:L1463-L1478`), add `strip_bom` + fault-tolerant attempt loading in `src/exam/store.rs`, convert raw `String` states to Rust enums (`AttemptStatus` allowlist secret stripping, `GradingStatus`, `JobStatus`, `JobKind`, `Lang`, `ThreadStatus`), split `src/jobexec.rs` into `src/jobs/` and `src/main.rs` into `src/cli/`, invert the 3 upward `crate::api::*` imports (`jobexec.rs`, `analytics.rs`, `telemetry.rs`), and add Vitest tests for `stores/jobs.ts` and `DiagramFigure.vue`.

---

### Phase 1 — Direct `ureq` HTTP Runner & Native Live Agent Task Queue

- **Direct OpenAI-compatible HTTP runner (`src/agent/http.rs`, ~200L, 0 new crates):** Lightweight `ureq` streaming client (`stream: true`, `stream_options: { include_usage: true }`) for `no_tools` single-shot jobs (`thread.answer`, typed `exam.grade`, `materials.classify`, `text.polish`) covering Ollama, LM Studio, `llama.cpp`, OpenRouter, Groq, or direct API keys with native JSON-schema enforcement, clean socket timeouts/cancellation, and `<300 ms` time-to-first-token. Keep native `claude`/`codex`/`opencode` CLIs for agentic authoring (`course.plan`, `lesson.create`, `bank.build`). Enforce risk-split routing (fast/local models for classify/tutor, quality floor preserved on `exam.grade`).
- **Typed Live Agent Activity Stream (`src/agent/stream.rs`, `src/jobs/`, `EventHub`):**
  - Upgrade `claude` (`--include-partial-messages` + `stream_event` with `streamed_in_turn` dedup + paired `tool_use`/`tool_result` duration), `codex` (`reasoning`, `todo_list`, `item.id` lifecycle, `file_change` `target_ref`), `opencode` (`callID` dedup + `time.start/end` ms + `reasoning` + `patch` files + `diff`/`output` preview), and `http` (`reasoning_content`, `content`, usage) to push `AgentEvent` live through `RunContext { cancel, emit }`.
  - Keep `job.log` SSE frame backward-compatible via `#[serde(flatten, default, skip_serializing_if = "Option::is_none")] detail: Option<ActivityDetail>` (`Thinking`, `Text`, `Tool` [Start/Update/End + `call_id` + `duration_ms` + `<=2 KiB` preview + `parent_call_id`], `FileChanged`, `Substep`/checklist, `Failover`) plus a dedicated `{"type":"job.usage",...}` SSE frame.
  - Coalesce `Thinking`/`Text` deltas in `LiveJobBuffer` (`60 ms / 256 B`), flush terminal compacted logs (capped at 250 entries / 2 KiB previews) to `store.json` **once** on job completion/cancel, and serve merged live entries from `GET /api/jobs/:jid`.
- **Native Task Queue Bar & Activity Feed (`TaskQueueBar.vue` + upgraded `JobLog.vue`, 0 new deps, 0 `v-html`):**
  - Persistent 36 px editorial strip under `<AppHeader />` rendered only while jobs are active (plus an 8 s auto-dismiss "Done — Open ->" banner): course color dot, spinner, job title, `<ProviderIcon /> provider · model` (with amber failover pill), live step summary, tabular `elapsed · ↑in ↓out` counter, multi-job pill switcher, instant **Stop** button (kills process tree immediately), **Expand** toggle, and instant deep-link.
  - Upgraded `JobLog.vue` composing `@nuxt/ui` + `Disclosure.vue` (`@ui-sdk/vue/collapsible`): collapsible Thinking section, inline Failover notice, pinned checklist, in-place `call_id` Tool Cards with expandable 2 KiB output/diff preview, clickable modified file badges, and smart auto-scroll (`<=32 px` from bottom).

---

### Phase 2 — High-ROI Pedagogy & Stage A Exam Code Editor

- **Pure-Rust FSRS-5, Objective Matchers & 2-Variant Default (~250L in `src/exam/` + prompt):**
  - Replace fixed Leitner boxes (`1, 2, 5, 12, 30, 60` d) with pure-Rust FSRS-5 (`stability`, `difficulty`) migrating existing `box` progress cleanly and modeling `exam_date` target retention.
  - Extend `src/exam/grading.rs` with objective deterministic matchers (`numeric_tol`, exact normalized output, canonical sets — never fuzzy keyword bags).
  - Update `agent/lesson.create.md` to emit 2 diverse variants upfront (1 closed + 1 applied) and trigger `bank.extend` on lapses or confident errors.
- **Stage A — Syntax-Highlighted Exam Code Editor (`code_write`, ~380L):**
  - **Editor:** Lazy-loaded **CodeMirror 6** core (`@codemirror/{state,view,commands,language}`, `@lezer/highlight`) + dynamic `import()` Lezer language packs (`python`, `cpp`, `rust`, `java`, `sql`, `javascript`) + lazy `@codemirror/legacy-modes` (Elixir, Shell, Makefile, YAML). **0.0 kB added to `entryJsGzip`**, **~160–195 kB lazy gz** (leaving SPA **~440 kB gz smaller** than pre-Phase-0 baseline). Add `codemirror: /@codemirror|EditorView|lezer/i` to `heavyMarkers` in `web/scripts/check-bundle.ts` to enforce zero entry leakage.
  - **UX & Theme Parity:** Add 6 semantic `--code-*` tokens to `web/app/assets/css/tokens.css` (light, dark, print); Tab/Shift+Tab + `Esc`->`Tab` a11y escape, bracket matching/closing, `Mod+/` comments, line numbers, "Reset starter" confirm; guard `ExamRunner.vue`'s `Alt+ArrowLeft/Right` global nav inside `.cm-editor`; mobile wrapping (`16px` font to block iOS zoom), compact symbol bar (`Tab`, `{}`, `()`, `[]`, `;`), and 1-tap plain-text `<UTextarea>` fallback.
  - **Schema (`exam/bank.json`):** Add `code_write` format with `language`, `filename`, `starter_code`, optional `env`, `sample_tests`, `tests` (hidden in `SECRET_FIELDS`), `choice_points`, `rubric`, `model_answer`. Keep `answer.text` as payload (zero change to `CODEX_GRADE_SCHEMA`, drafts, or paper mode); update `public_attempt()` `has_text` to `has_rubric || format == "code_write"`, update `isAnswered` to ignore unmodified `starter_code`, render highlighted read-only code in `ItemReview.vue` (and `code_trace` snippets), and optionally enable `CodeEditor.vue` on existing `open`/`exercise`/`spot_error` items with `q.language`. Stage A grades via existing `exam.grade` rubric (zero compiler bloat).

---

### Phase 3 — Proactive Do-Everything In-App Chat & Dashboard Shell Polish

- **Dashboard & Static Assistant Shell Polish (~150L in `web/app/pages/index.vue` + shell, 0 new deps):**
  - **Adopt (using existing `@nuxt/ui` v4 + `tokens.css` warm paper/ink light & dark palette):** Collapsible desktop sidebar on dashboard (auto-hidden on lesson/exam focus views so 68ch reading stays clean), 1-click **"Review now ->"** KPI strip (`due` count, avg progress, last score derived from existing `library.cards`), course filter tabs (`All / Due / In progress / Completed`) + sort (`Due descending`) + grid/list toggle, `Next lesson ->` direct card CTA + `N new files` badge, and a **compact bottom-left static `Carrel Assistant` proactive launcher card** (tiny static avatar + live nudge e.g. *"44 concepts to review!"* opening `AssistantPanel.vue`, directly replacing the 2,854L animated Butler mascot and pairing cleanly with Phase 1's `TaskQueueBar.vue`).
  - **Reject (anti-bloat):** No duplicate library switchers (keep one), no overlapping nav tabs (`Dashboard` / `My courses` / `Library` collapse to **Courses**, **Due Reviews**, **Analytics**, **Settings**), no fake `Étudiant` multi-user account footer (show device mode badge only on a paired phone), and no generic light-only SaaS blue rewrite.

- **Unified Frontend Action Registry (`web/app/lib/actions.ts`, ~260L, 0 new deps):**
  - Single source of truth for **~17 coarse typed domain tools** (`navigate`, `inspect_app`, `inspect_course`, `search_course`, `inspect_usage`, `inspect_jobs`, `update_settings`, `set_lesson_state`, `set_file_role`, `create_course`, `update_course`, `manage_syllabus`, `manage_study_items`, `start_exam`, `run_ai_job`, `delete_entity`, optional `ui_control`) serving the In-App Assistant, slimmed `Cmd/Ctrl+K` `CommandPalette.vue` (`-195L`), and optional WebMCP.
  - Executes client-side through existing `web/app/api/client.ts` + Pinia stores + router so `src/api/listener.rs` phone scopes, `fsutil`, `course.restricted`, and SSE `changed` broadcasts apply automatically with zero parallel backend RPC surface.
  - Adds only 2 thin backend endpoints (~65L): `GET /api/courses/{id}/search?q=&k=` (wrapping `src/search.rs` with `search::restricted_error()` returning `403` on restricted courses) and `PUT /api/courses/{id}/syllabus/order` (atomic ID-permutation reorder).
- **Streaming Transport & Safe CLI Fallback (`POST /api/chat/turn` in `src/api/chat.rs`, ~300L, 0 new crates):**
  - Primary path streams via Phase 1's `ureq` HTTP runner (`delta`, `tool_call`, `usage`, `done`, `error` SSE frames; 64 KiB body cap; server-owned `agent/app.chat.md` + static tool allowlist; max 5 auto tool hops + Stop).
  - Zero-config CLI fallback when no HTTP endpoint is configured: routes to `claude` (`--tools "" --setting-sources "" --strict-mcp-config --json-schema`), or `codex`/`opencode` executed strictly inside an **empty temporary `cwd`** with read-only sandbox so prompt injection cannot read/write `<library>` or `<course_dir>` even when a CLI ignores `no_tools`.
- **Zero-Token Proactive Objective Engine (`web/app/lib/proactiveContext.ts`, ~140L):**
  - Never polls an LLM on page load. Surfaces deterministic ranked 1-click chips on drawer open (exam urgency / overdue confident errors, submitted ungraded attempts, failed jobs, new undigested PDFs on non-restricted courses, next planned lesson) and injects a compact ~400–550 token `<carrel_context>` snapshot per turn (for `restricted: true` courses, emits only `{ id, restricted: true }`).
- **Safety, Integrity & Anti-Bloat Invariants:**
  - **3 Confirmation Tiers** enforced in `actions.ts`: **Tier 0** (read/nav: auto), **Tier 1** (reversible UI/settings/progress: auto + 1-click `[Undo]` pill), **Tier 2** (file/syllabus writes, AI job launches, deletes: pauses loop and renders an inline Action Proposal Card with per-step checkboxes + `[Approve]`/`[Cancel]`, never auto-`force`).
  - **Active Exam Integrity Guard:** Hard-disables `search_course` and lesson-reading tools while an `in_progress` attempt is open.
  - **Tailscale Phone Scopes:** `POST /api/chat/turn` at `Scope::Study`, `GET /api/courses/{id}/search` at `Scope::LearnRead`; owner routes fail closed with `403`.
  - **Prompt-Injection & Storage Rules:** Wrap all retrieved course text in `<untrusted_course_data>...</untrusted_course_data>`; zero shell/file tools; keep chat history strictly ephemeral in browser `sessionStorage` (capped at 24 messages / 50 KB — never written into `<library>`).

---

### Phase 4 — Stage B Controlled Preset Practical Exam Environments

- **Strict Localhost-Owner Security Boundary (`src/sandbox/`, ~750 prod LOC total, 0 new crates):**
  - `POST /api/courses/{id}/exam/attempts/{aid}/run` is strictly **`ListenerMode::Owner` localhost-only** (Tailscale phone receives `403 FORBIDDEN`), requires `X-Carrel: 1`, loopback `Origin`/`Host`/`Sec-Fetch-Site`, and explicit opt-in `settings.practical_runner_enabled: bool` (default `false`). **Zero host-OS fallback execution.**
  - **Hardened Ephemeral OCI Containers (`podman` preferred rootless, `docker` fallback):** Executed via argv arrays (never shell) with `--rm --name carrel-run-<uuid> --network=none --read-only --cap-drop=ALL --security-opt=no-new-privileges:true --user=65534:65534 --pids-limit --memory --memory-swap --cpus=1.0 --tmpfs /work:rw,nosuid,nodev,size=128m` and explicit minimal env (never inheriting host API keys).
  - **Zero Host Bind-Mounts (Stdin-Tar Injection):** Packs student code + harness into an in-memory tar using the existing `tar` crate and pipes over stdin via `src/procutil.rs` — physically isolating `<library>`, `$HOME`, and `bank.json`, and working cleanly across Snap Docker, SELinux rootless Podman, and Windows Docker Desktop.
  - **Anti-Spoof & Resource Caps:** 128-bit `getrandom` hex nonce prefixes harness JSON (`__CARREL_RESULT_<nonce>__:{...}`), global semaphore (max `1–2` concurrent runs), `64 KiB` code and output caps, and Rust watchdog invoking `<runtime> kill` + `rm -f` on timeout.
- **6 Compiled Stock Presets (Zero Custom Dockerfiles, `--network=none` Safe):**
  `bank.json` may only name compiled preset IDs (safe for classmate `.carrel` zips; images pulled explicitly via Settings or `carrel sandbox pull`, never silently mid-exam):
  - `python` (`python:3.12-slim` — stdlib `unittest` / stdio)
  - `sql` (`python:3.12-slim` — stdlib `sqlite3` schema + seed + ordered/unordered row-set match)
  - `c-gcc` (`gcc:14-bookworm` — `gcc -std=c11 -Wall -Wextra -O1 -fsanitize=undefined`)
  - `rust` (`rust:1.85-slim` — `rustc --test` single-file crate)
  - `java-jdk` (`eclipse-temurin:21-jdk-alpine` — `javac`/`java` + tiny assert runner)
  - `elixir` (`elixir:1.17-alpine` — `elixir` + built-in `ExUnit` `.exs`)
- **Two-Stage Hybrid Grading, Graceful Degradation & `doctor`:**
  - `/run` during `in_progress` executes only public `q.sample_tests`; hidden `q.tests` execute post-submit into `item.auto` + `item.exec` (0-token pure auto when `rubric` is empty, or hybrid passing real `exec` results into `exam.grade` for complexity/invariant grading).
  - If Docker/Podman or the preset image is unavailable, `/run` returns `503 SANDBOX_UNAVAILABLE` and submission degrades cleanly to rubric grading when a rubric exists. Expose `Sandbox:` in `carrel-rs doctor` and `tools.sandbox` in `GET /api/app` (stripping binary paths on paired devices).

---

## 4. Deferred / Re-Evaluate Only After Core Is Proven Lean

- **Pre-lesson retrieval warm-ups, `prereqs` DAG, Antidote cards & blur-to-recall:** Re-evaluate only after Phase 2 FSRS-5 ships cleanly.
- **Additional CS formats (`Bug Hunt`, `Execution Trace Table`) & Socratic hint ladder:** Evaluate only after Phase 2 `code_write` and Phase 4 prove real exam ROI (each new format fans out across 6+ backend/frontend/prompt files).
- **Optional custom `"acp"` provider slot:** Defer indefinitely unless concrete demand emerges.
