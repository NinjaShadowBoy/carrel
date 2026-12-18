---
name: roadmap-decisions
description: "Option 1 de-gulag gate and 2026-12-18 roadmap guardrails: 3 CLIs + ureq HTTP (no ACP), live agent queue, CM6 + OCI presets, and unified app chat."
metadata:
  type: decision
  status: active
  updated: 2026-12-18
---

# Roadmap & Architectural Decisions (2026-12-18)

Authoritative details live in `docs/roadmap.md` and `docs/DECISIONS.md`; this note captures settled decisions and traps to avoid before planning or building new features.

## Phase 0 Gate: Option 1 Surgical De-Gulag First

- **Decision (2026-12-18):** Freeze all new features until **Phase 0 (Option 1 Surgical De-Gulag & Core Hardening)** lands [docs/roadmap.md:L47-L61] [docs/DECISIONS.md:L29].
- **Cuts (~-22.1k prod LOC, -3.6 MB binary, -634 kB gz):** Delete Butler/Mascot (`-2,854L`), drifting `web/app/mock/` (`-1,505L`), non-CS visual engines (`scene`, `labelplace`, `atlas`, `plot`, `layout`, `atlases/` 3.6 MB, `assets.rs` scraper, remote `icons.rs` scrapers, legacy PlantUML runner, 7 Tier-B npm deps `-610.3 kB gz`), 6 flaky CLI adapters (`kilo`, `antigravity`, `cursor`, `copilot`, `cline`, `kiro`), multi-user Guests + Tailscale Funnel + 521L Tailscale installer, and `trash.rs` 15 s staged undo + TOCTOU ETag theater.
- **Keep:** D2, PDF `crop`, `structure`, `.carrel` stripped peer sharing (fix 300 MiB sync RAM buffering), and **single-owner Tailscale-Serve HTTPS + simple pairing + phone PWA** (`window.isSecureContext` requires HTTPS on phones — plain LAN HTTP disables Service Workers).
- **Mandatory P0 fixes in Phase 0:** Fix swapped `collect_job_docs` args (`src/jobexec.rs:L2046-L2051`), live `opencode` CLI crash from removed `--standalone` flag (`src/agent/run.rs:L261` -> `--pure`), Codex `exit_code != 0` (`src/agent/stream.rs:L746`), `GET /api/jobs` log stripping (`src/api/jobs.rs:L395-L403`), SSE `event: ping`, `CancelToken` + Unix `CommandExt::process_group(0)` / Windows `taskkill /T`, post-DOMPurify KaTeX XSS, `02.boot.client.ts` double-`allow`, stringly-typed state enums, `jobexec.rs`/`main.rs` splits, and 3 upward `crate::api::*` violations (`jobexec.rs`, `analytics.rs`, `telemetry.rs`).

## Provider Layer & Live Agent Streaming

- **Do not migrate to ACP (2026-12-18):** Keep **3 native CLIs** (`claude`, `codex`, `opencode`) for agentic authoring + add **1 direct OpenAI-compatible `ureq` HTTP runner** for `no_tools` single-shot jobs [docs/DECISIONS.md:L28] [docs/roadmap.md:L23,L67]. ACP lacks native `--tools ""`, strict JSON-schema, and `--setting-sources ""` (~70k token savings on Claude) and needs external bridges for Claude Code/Codex.
- **Decouple live streaming from `store.json`:** Stream typed `ActivityDetail` + separate `job.usage` SSE frames through an in-memory `LiveJobBuffer` (60 ms / 256 B delta coalescing; persist `store.json` on lifecycle transitions only) powering a 36 px `TaskQueueBar.vue` + upgraded `JobLog.vue` (zero new deps, zero `v-html`) [docs/DECISIONS.md:L30] [docs/roadmap.md:L68-L74].

## Programming Exams (Stage A Editor -> Stage B Preset OCI Containers)

- **Stage A (`code_write` + lazy CodeMirror 6):** Add lazy CM6 + Lezer packs (`0 kB` entry, ~160–195 kB lazy gz — well inside the 610.3 kB freed by cutting Tier B; enforce zero entry leak via `heavyMarkers` in `web/scripts/check-bundle.ts`), `--code-*` theme tokens, `ExamRunner.vue` `Alt+Arrow` guard, and `public_attempt()` `has_text` update [docs/DECISIONS.md:L31] [docs/roadmap.md:L84-L87].
- **Stage B (Hardened OCI presets, localhost-owner opt-in only):** `POST .../run` is strictly `ListenerMode::Owner` (Tailscale phone = `403`), `settings.practical_runner_enabled` default `false`, **zero host-OS fallback**, **zero `-v` bind mounts** (stdin-tar via `tar` crate + `procutil.rs`), `--network=none --read-only --cap-drop=ALL --security-opt=no-new-privileges:true --user=65534:65534`, 128-bit `getrandom` anti-spoof nonce, and 6 compiled stock presets (`python`, `sql` via `python:3.12-slim` `sqlite3`, `c-gcc`, `rust`, `java-jdk`, `elixir`) [docs/DECISIONS.md:L31] [docs/roadmap.md:L114-L131].
- **Explicitly rejected:** No unsandboxed host compiler execution, no `sql.js`/Pyodide/DuckDB-WASM bundles or downloaders, no mini-IDE/devcontainers/PTY/LSP, and no `carrel-rs tp` CLI coding tutor [docs/roadmap.md:L24-L26].

## Proactive In-App Chat & Dashboard Shell

- **Unified frontend Action Registry (`web/app/lib/actions.ts`):** Expose ~17 coarse typed domain tools wrapping existing `client.ts` + Pinia stores (shared by In-App Chat, slimmed `CommandPalette.vue`, and WebMCP) instead of building a parallel Rust RPC layer or puppeting `@nuxt/ui` DOM clicks via `@ui-sdk/vue` [docs/DECISIONS.md:L32] [docs/roadmap.md:L97-L110].
- **Safety boundaries:** Primary path streams via `POST /api/chat/turn` on `ureq` HTTP; CLI fallback MUST use `claude --tools ""` or run `codex`/`opencode` in an **empty temp `cwd`** with read-only sandbox. Enforce 3 confirmation tiers (Tier 2 human Proposal Card), active-exam search/read lockout, `<untrusted_course_data>` fencing, zero shell/file tools, and `sessionStorage`-only history [docs/roadmap.md:L101-L110].
- **Dashboard shell polish:** Keep `tokens.css` warm paper/ink light & dark theme (`@nuxt/ui` v4); adopt collapsible sidebar (auto-hidden on focus views), 1-click "Review now" KPI strip, due-first course filter/sort + `Next lesson ->` CTA, and a compact bottom-left static `Carrel Assistant` proactive launcher replacing the 2,854L Butler mascot; reject duplicate library switchers, overlapping nav tabs, fake `Étudiant` account footer, and generic blue light-only styling [docs/DECISIONS.md:L33] [docs/roadmap.md:L93-L95].

## Priority Order (Net ~-18.1k Prod LOC vs 2026-12-18 Baseline)

- **Phase 0:** Option 1 Surgical De-Gulag + P0 bugs + typed state enums + `jobexec.rs`/`main.rs` splits [docs/roadmap.md:L47-L61].
- **Phase 1:** Direct `ureq` HTTP runner + Typed Live Agent Activity Stream & `TaskQueueBar.vue` [docs/roadmap.md:L65-L74].
- **Phase 2:** Pure-Rust FSRS-5 + objective matchers + 2-variant prompt + Stage A CM6 `code_write` editor [docs/roadmap.md:L78-L87].
- **Phase 3:** Proactive Do-Everything In-App Chat + Dashboard Shell & Static Assistant Launcher polish [docs/roadmap.md:L91-L110].
- **Phase 4:** Stage B Controlled Preset Practical Exam Environments (`src/sandbox/`) [docs/roadmap.md:L114-L131].

Related: see .memory/architecture-audit.md, .memory/state-machines.md, .memory/project-overview.md, and .memory/gotchas.md.
