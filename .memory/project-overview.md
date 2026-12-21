---
name: project-overview
description: "Carrel (_carrel-rs) Rust/Axum + Nuxt 4 stack, top-level map, verified build/test/dev commands, and living docs index; read first for orientation."
metadata:
  type: index
  status: active
  updated: 2026-12-21
---

# Project Overview

## Stack & Runtime

- **Backend**: Standalone single-binary Rust crate (`carrel-rs` v0.2.0, Rust `1.95+`, edition `2024`, `53,879` LOC in `src/`) built on Axum `0.8`, Tokio `1`, `clap` `4`, `thiserror` `2`, `tracing`, `rust-embed` `8`, `ureq`, `tar`, `getrandom`, and `pdfium` `0.10.5` [Cargo.toml:L1-L48].
- **Frontend**: Embedded Nuxt `4.7.0` static SPA (`ssr: false`, hash router, `29,548` LOC in `web/app/`, `5.6M` `web/dist/`) using Vue `3.5.46`, Pinia, `@nuxt/ui` `4.13.1`, `@ui-sdk/vue`, `vccs`, Tailwind CSS `4`, `vue-i18n`, `dompurify`, lazy CodeMirror 6 + Lezer language packs, and Bun [web/package.json:L1-L42] [web/nuxt.config.ts:L150-L232].
- **Packaging**: `build.rs` verifies `web/dist/index.html`, `agent/`, and `docs/`, and `rust-embed` bundles them into the binary (`--web-dir` overrides at runtime) [build.rs:L5-L56] [README.md:L68].
- **Historical sibling**: `../_carrel` is the retired Go app (optional behavioral reference only; never edit it) [AGENTS.md:L13].

## Top-Level Layout

- `src/` — Rust crate with acyclic layering: `cli/` (CLI/server entry, `serve`, `sandbox`, `doctor`) -> `api/` (HTTP routes, SSE, `chat.rs`, `scenarios.rs`, `listener.rs`, `static_files.rs`, `packages/`) -> `app.rs` & `jobs/` (orchestration, `LiveJobBuffer`, `queue.rs`, `store.rs`, `failover.rs`, `digest.rs`, `handlers.rs`, `installer.rs`, `provider.rs`) -> domain modules (`library` [incl. `notebook_export.rs`], `exam` [with pure-Rust `fsrs.rs`], `remote`, `agent` [`claude`/`codex`/`opencode` + `http.rs`], `sandbox` [Kiri/Podman/Docker, 14 presets across 11 images], `scenario` [multi-file workspaces, pure-Rust diff, oracle gate], `workspace` [host materialization, `EditorKind` argv, devcontainer, tar snapshot], `visual` [D2, `crop`, `structure`], `pdf`, `search`, `tutor`, `materials`, `digest`, `icons`, `analytics`, `telemetry`, `doctor`) -> foundation (`model`, `config`, `event_hub`, `fsutil`, `lock`, `schema`, `procutil`, `timeutil`) [docs/engineering-guide.md:L7-L60].
- `tests/` — Rust integration contract tests including `sandbox_contract.rs`, `chat_contract.rs`, `jobs_live_contract.rs`, `sse_contract.rs`, and `robustness_contract.rs` (581 total Rust tests across unit + integration suites) [docs/roadmap.md:L1-L20].
- `src-tauri/` — Tauri 2.13 desktop shell calling `carrel_rs::server::start` on an ephemeral loopback port (`min_inner_size(320.0, 480.0)`, `resizable(true)`).
- `web/` — Nuxt 4 SPA source (`web/app/`) and built static output (`web/dist/`), plus 15 Vitest suites (`78` tests) under `web/tests/` including `app-chat.test.ts`, `code-editor.test.ts`, `jobs-store.test.ts`, `diagram-figure.test.ts`, `sandbox-ui.test.ts`, and `sandbox-setup-guide.test.ts`.
- `agent/` — Embedded agent job prompts (including `agent/app.chat.md` and 2-variant `agent/lesson.create.md`) [build.rs:L5-L6].
- `docs/` — Authoritative living documentation (see index below) [docs/README.md:L1-L24].
- `scripts/` — verification and packaging scripts for Windows (`check.ps1`, `build.ps1`) and Linux/macOS (`check.sh`, `build.sh`, `dev.sh`) [scripts/check.ps1:L1-L32] [scripts/build.ps1:L1-L77].

## Verified Commands

Run from `_carrel-rs/`:

```bash
# Run local server (API + embedded SPA on http://127.0.0.1:4517)
cargo run -- serve --library <DIR> [--port 4517] [--web-dir <DIR>]
cargo run -- doctor
cargo run -- sandbox status | pull <PRESET>

# Rust checks (also run in scripts/check.ps1)
cargo fmt --all -- --check
cargo check --all-targets
cargo test
cargo clippy --all-targets -- -D warnings

# Frontend (Bun) — dev server proxies /api to CARREL_API (default http://127.0.0.1:4517) on port 5173
bun --cwd=web install --frozen-lockfile
bun --cwd=web run dev
bun --cwd=web run build          # nuxt generate && build-sw.ts && check-bundle.ts
bun --cwd=web run typecheck      # nuxt typecheck
bun --cwd=web run test           # vitest run
bun --cwd=web run check:structure
```

Sources: [AGENTS.md:L20-L35], [README.md:L50-L92], [scripts/check.ps1:L8-L29], [web/package.json:L6-L16], [web/nuxt.config.ts:L6-L266].

On Linux/macOS, `./scripts/check.sh` runs the same gate. On Windows PowerShell, `./scripts/check.ps1` runs the full mandatory gate and `./scripts/build.ps1 [-SkipWeb] [-ForceWeb]` builds `dist/carrel-windows-amd64.exe` [scripts/check.ps1:L1-L32] [scripts/build.ps1:L1-L77].

## Existing Living Documentation (Do Not Duplicate)

`_carrel-rs` maintains domain-owned living docs under `docs/`; read the owning doc before changing a subsystem and update it in the same commit [AGENTS.md:L37-L63] [docs/README.md:L7-L18]:

- `AGENTS.md` — Contributor rules, non-negotiable invariants, Change -> Doc update matrix.
- `docs/README.md` — Master index of living docs vs frozen Go-era `docs/archive/` and `docs/diagrams/`.
- `docs/api.md` — HTTP routes (incl. `/chat/turn`, `/search`, `/syllabus/order`, `/learning-analytics`, `/courses/:id/export/notebook`, `/exam/attempts/{aid}/run`, `/tools/sandbox/pull`), headers, error codes, SSE `ping`/`resync`/`job.usage`, LAN scopes.
- `docs/formats.md` — On-disk library/`<config>` JSON schemas, FSRS-5 progress, `code_write` & `matcher`, `schema_version`, lock/backup/cache files.
- `docs/engineering-guide.md` — Module DAG, locking/concurrency, `LiveJobBuffer`/`CancelToken`, observability, streaming uploads, CM6 lazy guard, sandbox boundary, check gates.
- `docs/DECISIONS.md` — Architecture and default tradeoffs.
- `docs/FAILURE_BEHAVIOR.md` — Failure/recovery/security matrix mapped to automated test names.
- `docs/design.md`, `docs/visual-engine.md`, `docs/provider-fallbacks.md`, `docs/roadmap.md` — Core learning loop, D2/`crop`/`structure` diagrams, native CLIs + `ureq` HTTP runner, and shipped Phase 0–4 roadmap.

## Memory Store Notes

- Read trap and build notes before modifying core or build paths: see .memory/gotchas.md.
- Read Tauri desktop shell sizing, loopback rationale, and persistent Linux WebKitGTK sysroot setup: see .memory/tauri-desktop-shell.md.
- Read data visualization principles, `vccs` 1.1.0 capabilities, real data audit, and analytics dashboard blueprint: see .memory/data-viz-design.md.
- Read canonical `CarrelLogo` desk mark, porcelain/obsidian-zinc `tokens.css` palette, and WCAG AA+ contrast ratios: see .memory/design-system.md.
- Read provider/roadmap guardrails before planning AI transport or learning/programming features: see .memory/roadmap-decisions.md.
- Read the backend/frontend lifecycle map before changing job, exam, remote, digest, sandbox, chat, or SSE states: see .memory/state-machines.md.
- Read the resolved `2026-12-18` audit ledger (all Phase 0–4 fixes shipped in `ed1eb4c`..`8fcb7bb`): see .memory/architecture-audit.md.
- Keep `.memory/` focused on operational discoveries, cross-cutting traps, and validated workflows rather than copying `docs/` specifications [AGENTS.md:L60].
