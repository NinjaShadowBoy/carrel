---
name: project-overview
description: "Carrel (_carrel-rs) Rust/Axum + Nuxt 4 stack, top-level map, verified build/test/dev commands, and living docs index; read first for orientation."
metadata:
  type: index
  status: active
  updated: 2026-12-18
---

# Project Overview

## Stack & Runtime

- **Backend**: Standalone single-binary Rust crate (`carrel-rs` v0.2.0, Rust `1.95+`, edition `2024`) built on Axum `0.8`, Tokio `1`, `clap` `4`, `thiserror` `2`, `tracing`, `rust-embed` `8`, and `pdfium` `0.10.5` [Cargo.toml:L1-L48].
- **Frontend**: Embedded Nuxt `4.7.0` static SPA (`ssr: false`, hash router) using Vue `3.5.46`, Pinia, `@nuxt/ui` `4.13.1`, `@ui-sdk/vue`, `vccs`, Tailwind CSS `4`, `vue-i18n`, `dompurify`, and Bun [web/package.json:L1-L42] [web/nuxt.config.ts:L150-L232].
- **Packaging**: `build.rs` verifies `web/dist/index.html`, `agent/`, `docs/`, `assets/`, and `atlases/`, and `rust-embed` bundles them into the binary (`--web-dir` overrides at runtime) [build.rs:L3-L31] [README.md:L68].
- **Historical sibling**: `../_carrel` is the retired Go app (optional behavioral reference only; never edit it) [AGENTS.md:L13].

## Top-Level Layout

- `src/` — Rust crate (`main.rs` CLI/server entry -> `api/` transport -> `app.rs` & `jobexec.rs` orchestration -> domain modules `library`, `exam`, `remote`, `agent`, `visual`, `pdf`, `search`, `tutor`, `materials`, `digest`, `assets`, `icons`, `analytics`, `telemetry`, `doctor` -> foundation `model`, `config`, `fsutil`, `lock`, `schema`, `trash`, `procutil`, `timeutil`) [docs/engineering-guide.md:L11-L51].
- `tests/` — Rust integration contract tests [README.md:L83] [docs/engineering-guide.md:L184].
- `web/` — Nuxt 4 SPA source (`web/app/`) and built static output (`web/dist/`) [web/nuxt.config.ts:L217-L232].
- `agent/`, `assets/`, `atlases/` — Embedded agent job prompts, SVG assets, and diagram atlases [build.rs:L3-L9].
- `docs/` — Authoritative living documentation (see index below) [docs/README.md:L1-L23].
- `scripts/` — Windows PowerShell verification (`check.ps1`) and release packaging (`build.ps1`) scripts [scripts/check.ps1:L1-L32] [scripts/build.ps1:L1-L77].

## Verified Commands

Run from `_carrel-rs/`:

```bash
# Run local server (API + embedded SPA on http://127.0.0.1:4517)
cargo run -- serve --library <DIR> [--port 4517] [--web-dir <DIR>]
cargo run -- doctor

# Rust checks (also run in scripts/check.ps1)
cargo fmt --all -- --check
cargo check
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

Sources: [AGENTS.md:L23-L34], [README.md:L50-L88], [scripts/check.ps1:L8-L29], [web/package.json:L6-L16], [web/nuxt.config.ts:L6-L266].

On Windows PowerShell, `./scripts/check.ps1` runs the full mandatory gate and `./scripts/build.ps1 [-SkipWeb] [-ForceWeb]` builds `dist/carrel-windows-amd64.exe` [scripts/check.ps1:L1-L32] [scripts/build.ps1:L1-L77].

## Existing Living Documentation (Do Not Duplicate)

`_carrel-rs` maintains domain-owned living docs under `docs/`; read the owning doc before changing a subsystem and update it in the same commit [AGENTS.md:L37-L63] [docs/README.md:L7-L18]:

- `AGENTS.md` — Contributor rules, non-negotiable invariants, Change -> Doc update matrix.
- `docs/README.md` — Master index of living docs vs frozen Go-era `docs/archive/` and `docs/diagrams/`.
- `docs/api.md` — HTTP routes, headers, status/error codes, SSE events, LAN/guest scopes.
- `docs/formats.md` — On-disk library/`<config>` JSON schemas, `schema_version`, lock/staging/cache files.
- `docs/engineering-guide.md` — Module DAG, locking/concurrency, observability, streaming uploads, antipatterns, check gates.
- `docs/DECISIONS.md` — Architecture and default tradeoffs.
- `docs/FAILURE_BEHAVIOR.md` — Failure/recovery/security matrix mapped to automated test names.
- `docs/design.md`, `docs/visual-engine.md`, `docs/provider-fallbacks.md`, `docs/roadmap.md` — Core learning loop, Tier A/B diagrams, AI provider CLIs, and active phased roadmap.

## Memory Store Notes

- Read trap and build notes before modifying core or build paths: see .memory/gotchas.md.
- Read provider/roadmap guardrails before planning AI transport or learning/programming features: see .memory/roadmap-decisions.md.
- Read the backend/frontend lifecycle map before changing job, exam, undo, remote, digest, or SSE states: see .memory/state-machines.md.
- Read the 2026-12-18 verified bug, security, concurrency, and assumption audit before triaging fixes or refactoring: see .memory/architecture-audit.md.
- Keep `.memory/` focused on operational discoveries, cross-cutting traps, and validated workflows rather than copying `docs/` specifications [AGENTS.md:L60].

