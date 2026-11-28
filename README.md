# Carrel (`_carrel-rs`)

Carrel is a local-first, single-binary Rust/Axum study app with an embedded Nuxt 4 SPA. Plain files in the learner's library folder store courses, lessons, exam banks, and study history. All embedded assets (`web/dist/`, `agent/`, `docs/`, `assets/`, `atlases/`) live in this crate so it builds and runs standalone without `../_carrel` (`--web-dir` remains an optional disk override).

## Capabilities

- **Library & lifecycle CRUD:** Full create/read/update/delete for courses, lessons, syllabus modules, glossary terms, resources, learning records, reference sheets, digests, exam attempts/scans, pending packages, and jobs, with `ETag`/`If-Match` optimistic concurrency, `409 HAS_DEPENDENTS` cascade checks, 15 s server-side staged undo (`.carrel-staged/`), schema versioning (`.carrel-backups/`), atomic fsync'd writes, single-instance locking (`.carrel.lock`, `.carrel-cfg.lock`), and resilient SSE sync.
- **AI jobs & providers:** Headless CLI execution (`claude`, `codex`, `antigravity`, `cursor`, `copilot`, `kiro`, `cline`, `opencode`, `kilo`) with tier routing, automatic fallback chains, structured grading output, per-lesson tutor sessions, and a disk-persisted provider model cache (`models-cache.json`) invalidated by binary fingerprint.
- **Visual & PDF engines:** Pure-Rust Tier A renderers (`plot`, `structure`, `crop`, `atlas`, `scene`), managed D2/PlantUML rendering, Tier B browser engine validators (`chem`, `chart`, `geo`, `wave`), multi-domain SVG asset/icon resolution, and native PDFium with Poppler/mutool fallback.
- **Remote & guest access:** Optional paired-device LAN/Tailscale listener (`--lan`) with scoped permissions, persistent hashed device/invite storage (`devices.json`), and isolated guest progress/exams under `<config>/guests/<learner>/`.
- **Diagnostics & retrieval:** Live `carrel-rs doctor` health checks, rotating JSONL telemetry (`logs/carrel.jsonl`), usage analytics (`jobs/analytics.jsonl`), and local BM25 retrieval (`search` and `pages`, refusing restricted courses).

## Build and Run

`rust-toolchain.toml` pins `stable-x86_64-pc-windows-gnu` because this host lacks the MSVC linker. `build.rs` verifies `web/dist/index.html`, `agent/`, `docs/`, `assets/`, and `atlases/` before compiling.

```powershell
# Build the SPA once (or whenever web/ changes)
bun --cwd=web install --frozen-lockfile
bun --cwd=web run build

# Run the full verification gate (fmt, check, test, strict clippy, frontend typecheck + tests)
./scripts/check.ps1

# Build the standalone Windows release binary into dist/carrel-windows-amd64.exe
./scripts/build.ps1 [-SkipWeb] [-ForceWeb]
```

Common CLI commands:

```powershell
cargo run -- serve [--library <DIR>] [--port 4517] [--web-dir <DIR>] [--no-browser] [--lan]
cargo run -- doctor
cargo run -- validate <COURSE_DIR>
cargo run -- search <COURSE_DIR> <QUERY> [--k 5] [--lessons]
cargo run -- pages <COURSE_DIR> <FILE.pdf> <FROM>[-<TO>]
cargo run -- render [--validate <FILE>] [--lang en|fr] <FILES...>
cargo run -- crop [--box <BOX> | --auto] [--dpi 200] <COURSE_DIR> <PDF_REL> <PAGE> <OUT_BASE>
cargo run -- recompute <COURSE_DIR>
cargo run -- pending <COURSE_DIR>
cargo run -- grade <COURSE_DIR> <ATTEMPT_ID> <GRADES_JSON>
cargo run -- tools status | install <TARGETS...>
cargo run -- version
```

Running the binary with no subcommand defaults to `serve`. Additional helper subcommands exist for agents: `asset`, `icon`, `guide`, `visual guide`, `glossary add`, and `bank add`.

## Living Documentation (Project Memory)

The files in `docs/` plus [AGENTS.md](AGENTS.md) serve as the repository's filesystem memory. Every living doc has a clear scope, and contributors and coding agents are required by [AGENTS.md](AGENTS.md#project-memory--living-documentation-auto-maintenance) to read the owning doc before changing a subsystem and update it in the same commit when behavior, contracts, or decisions change.

Start with [docs/README.md](docs/README.md) for the full ownership map. Quick reference:

| Path | Owns |
|---|---|
| [AGENTS.md](AGENTS.md) | Contributor rules, toolchain constraints, Change -> Doc auto-maintenance contract |
| [docs/README.md](docs/README.md) | Master index of living docs vs frozen Go-era snapshots |
| [docs/api.md](docs/api.md) | HTTP API routes, request/security rules, response shapes, SSE events, CLI contracts |
| [docs/formats.md](docs/formats.md) | On-disk library formats, schema versioning, runtime safety/cache files |
| [docs/design.md](docs/design.md) | System architecture, learning loop, agent prompt assembly, exam engine |
| [docs/engineering-guide.md](docs/engineering-guide.md) | Rust/Axum and Nuxt 4 conventions, module layering, concurrency, antipatterns, check gates |
| [docs/DECISIONS.md](docs/DECISIONS.md) | Architectural choices, tradeoffs, and non-obvious defaults |
| [docs/FAILURE_BEHAVIOR.md](docs/FAILURE_BEHAVIOR.md) | Failure/recovery matrix mapped to automated tests |
| [docs/visual-engine.md](docs/visual-engine.md) | Tier A/B diagram engines, semantic SVG contract, visual exams |
| [docs/provider-fallbacks.md](docs/provider-fallbacks.md) | AI provider CLIs, free pools, tier fallback chains |
| `docs/archive/` | Frozen Go-era historical snapshots (read-only context, not current behavior) |
| `docs/diagrams/` | C4 PlantUML/SVG diagrams (historical Go-era views until redrawn for Rust) |
