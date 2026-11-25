# AGENTS.md — Carrel Rust Port Contributor Guide

Read this file and [docs/engineering-guide.md](docs/engineering-guide.md) before making any changes in `_carrel-rs`.

## What Carrel Is

Carrel is a local-first, single-binary study app. Plain files in the learner's
library folder are truth ([docs/formats.md](docs/formats.md)): course and
exercise files feed lessons, notes are hints, learner answers/code/reports are
never a source. Explain in English but keep French technical terms: Ensimag
exams target the slides and TPs.

- **This port:** Rust (edition 2024) + Axum 0.8 + Tokio; SPA static serving,
  course/lesson reads, path-jailed course files, exam attempt lifecycle with
  in-progress secret stripping and derived summaries, settings persistence,
  job queue routes, SSE framing, usage/analytics/changelog readouts, course
  content and lesson reads/writes (diagrams, progress, threads, redraw jobs and
  drill attempts), exam asset/contest/grade/export, zip packages with offline
  manifests, folder picker/report/debug readouts, course authoring with file
  roles and digest/icon/polish job enqueueing, multipart exam scan uploads, an
  in-memory remote device/pairing/invite/guest protocol with Tailscale stubs,
  material rescans, merged-syllabus validation, tool/provider route stubs, and
  live SSE job events, library switching with persisted recent libraries, an
  offline provider-backed job runtime seam, visual/digest domain helpers,
  live SSE heartbeat/changed/guest filtering, JSONL activity logging, counted
  lesson imports, PDF reads/crops via in-process native PDFium (with the
  external `CARREL_PDFIUM`/Poppler/mutool engine as fallback), and an optional
  LAN listener with a device-scope gate. Real provider CLIs, async scheduling,
  Tailscale/funnel integration, persistent device state, D2/PlantUML rendering
  and real AI execution are still unported.
- **Reference:** sibling `_carrel/` (Go app) defines behaviour; match it and
  `docs/api.md` on any unclear status or shape. Never edit `_carrel/`.
- **Frontend:** Nuxt 4 static SPA (`ssr: false`, hash mode, Pinia, Nuxt UI v4, `@ui-sdk/vue`) in `_carrel-rs/web/`, embedded from `web/dist` into the Rust binary; use Bun.

## Restricted Folders

`../SSI` and `../5MMRAS-TP1` are off limits for autonomous exploration. Never
list, grep, glob or read inside them, and exclude them from every recursive
search of the workspace. Read a file there only when the user names that exact
file, then only that file.

## Toolchain and Mandatory Commands

`rust-toolchain.toml` pins `stable-x86_64-pc-windows-gnu`; `.cargo/config.toml`
sets the GNU linker. This host has no MSVC linker — do not switch targets or
"fix" link errors by editing those files.

```powershell
./scripts/check.ps1
cargo run -- serve --library <DIR> [--port N] [--web-dir DIR]
```

All Cargo builds embed `web/dist` (built via `bun run build` in `_carrel-rs/web`) and sibling assets from `../_carrel/{agent,docs,internal/visual/atlases}`. `build.rs` checks these directories before compiling and panics with the missing path if one is absent.

The script checks that the sibling SPA build exists, then runs the format check,
`cargo check`, tests, strict clippy and `bun run typecheck` in order, stopping at
the first failure.

## Non-Negotiable Rules

1. **Never write app-owned files by hand.** `progress.json`, `threads.json`,
   `materials.json`, `digest/index.json` and `study/exam/attempts/` belong to
   the app. When writes land, use one library path with atomic temp-file +
   rename writes and per-path locks.
2. **Respect module layering.** `main` (entry) → `api` (transport) → `app`
   (orchestration) → `library`, `model`, `config`, `fsutil` (domain/foundation).
   Lower modules never use upper ones. See section 1 of the engineering guide.
3. **Path-jail every untrusted id.** Only `fsutil::valid_name`, `check_rel` and
   `safe_join` (canonicalize + prefix check) may turn URL, JSON or markdown
   input into a path. Normalize separators at the boundary; never join raw
   params.
4. **Typed errors, mapped centrally.** Crate-local error enums per layer and
   `?` with context; `ApiError` (`src/api/mod.rs`) alone maps errors to HTTP
   statuses and `{"error": ...}` bodies. Never discard write/parse errors.
5. **Structured observability.** Use `tracing` events with fields and a request
   ID on every `/api` request; no `println!`/`eprintln!` for runtime diagnostics.
   Never log tokens, cookies, pairing codes, raw student answers or PDF dumps.
6. **Security and privacy.** Restricted courses never allow autonomous reads,
   searches or crops of their PDFs. Exam secret fields (`key`, `rubric`,
   `model_answer`, `explanation`, `solution_diagram`) stay hidden while an
   attempt is `in_progress`. All SVG/HTML injected with `v-html` goes through
   DOMPurify in the frontend.
7. **Theme and i18n parity.** Use `docs/archive/web-DESIGN.md` tokens
   (`--surface`, `--ink`, `--diag-*`), never light-only colors; add every new
   UI string to both locales (`en` and `fr`) in the same change.
8. **Offline, deterministic tests.** `cargo test` uses temp dirs and in-process
   router calls (`oneshot`): no live network, no writes to the user's library.
9. **Prompt placeholder safety when prompts are ported.** Only use registered
   placeholders (see `docs/design.md` and section 5 of the engineering guide);
   an unknown `{{...}}` is a failure, never a silent empty string.
10. **Compose existing UI; no separate UI in Rust.** This crate reuses the
    sibling `_carrel/web/` frontend unchanged, so all UI work happens there and
    follows that frontend's rule: inspect `web/package.json` and
    `web/src/components` first, compose Nuxt UI widgets and the installed chart
    library (`vccs`) instead of hand-rolling controls or SVG charts; write custom
    markup only when no installed component fits, matching the incumbent design
    system. Never start a separate UI here.

## Where Contracts Live

- `docs/api.md` — HTTP routes, request rules, response shapes (wins over code).
- `docs/formats.md` — on-disk library formats.
- `docs/design.md` — architecture, learning loop, agent jobs and prompts.
- `docs/visual-engine.md` — Tier A/B diagrams, semantic SVG, visual exams.

These docs were transferred from the Go implementation. Paths such as
`internal/api` or `internal/visual` describe the reference app, not Rust modules
in this crate; the Go `carrel doctor` is ported as `carrel-rs doctor`, with
honest SKIPs for the unported D2 engine, the offline PDFium probe, provider
probes and the ring fallback. When
they disagree with this port's current state, the Go app is the behaviour to
reproduce.

See [docs/engineering-guide.md](docs/engineering-guide.md) for conventions,
patterns and explicit antipatterns.
