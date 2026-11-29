# Carrel

[![CI](https://github.com/NinjaShadowBoy/carrel/actions/workflows/ci.yml/badge.svg)](https://github.com/NinjaShadowBoy/carrel/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/NinjaShadowBoy/carrel)](https://github.com/NinjaShadowBoy/carrel/releases/latest)

Carrel is a local-first, single-binary Rust/Axum study app with an embedded Nuxt 4 SPA. Plain files in your library folder store courses, lessons, exam banks, and study history—no cloud account, no database server, and zero runtime install required.

## Download & Install

Prebuilt standalone binaries for **Windows**, **macOS**, and **Linux** are published on the [GitHub Releases](https://github.com/NinjaShadowBoy/carrel/releases/latest) page:

| Platform | Architecture | Archive |
|---|---|---|
| **Windows** | x86_64 | `carrel-vX.Y.Z-windows-x86_64.zip` |
| **macOS** | Apple Silicon (M1–M4) | `carrel-vX.Y.Z-macos-aarch64.tar.gz` |
| **macOS** | Intel (x86_64) | `carrel-vX.Y.Z-macos-x86_64.tar.gz` |
| **Linux** | x86_64 | `carrel-vX.Y.Z-linux-x86_64.tar.gz` |
| **Linux** | ARM64 (aarch64) | `carrel-vX.Y.Z-linux-aarch64.tar.gz` |

### Quick start

- **Windows:** Extract the `.zip` archive and double-click `carrel.exe` (or run `.\carrel.exe serve --library <DIR>` in PowerShell).
- **Linux:**
  ```bash
  tar -xzf carrel-v*-linux-*.tar.gz
  cd carrel-v*-linux-*
  ./carrel
  ```
- **macOS:**
  ```bash
  tar -xzf carrel-v*-macos-*.tar.gz
  cd carrel-v*-macos-*
  xattr -d com.apple.quarantine ./carrel
  ./carrel
  ```

Running `carrel` with no arguments starts the local server on `http://127.0.0.1:4517` and opens it in your browser. Verify checksums with `SHA256SUMS.txt` attached to each release.

## Capabilities

- **Library & lifecycle CRUD:** Full create/read/update/delete for courses, lessons, syllabus modules, glossary terms, resources, learning records, reference sheets, digests, exam attempts/scans, pending packages, and jobs, with `ETag`/`If-Match` optimistic concurrency, `409 HAS_DEPENDENTS` cascade checks, 15 s server-side staged undo (`.carrel-staged/`), schema versioning (`.carrel-backups/`), atomic fsync'd writes, single-instance locking (`.carrel.lock`, `.carrel-cfg.lock`), and resilient SSE sync.
- **AI jobs & providers:** Headless CLI execution (`claude`, `codex`, `antigravity`, `cursor`, `copilot`, `kiro`, `cline`, `opencode`, `kilo`) with tier routing, automatic fallback chains, structured grading output, per-lesson tutor sessions, and a disk-persisted provider model cache (`models-cache.json`) invalidated by binary fingerprint.
- **Visual & PDF engines:** Pure-Rust Tier A renderers (`plot`, `structure`, `crop`, `atlas`, `scene`), managed D2/PlantUML rendering, Tier B browser engine validators (`chem`, `chart`, `geo`, `wave`), multi-domain SVG asset/icon resolution, and native PDFium with Poppler/mutool fallback.
- **Remote & guest access:** Optional paired-device LAN/Tailscale listener (`--lan`) with scoped permissions, persistent hashed device/invite storage (`devices.json`), and isolated guest progress/exams under `<config>/guests/<learner>/`.
- **Diagnostics & retrieval:** Live `carrel doctor` health checks, rotating JSONL telemetry (`logs/carrel.jsonl`), usage analytics (`jobs/analytics.jsonl`), and local BM25 retrieval (`search` and `pages`, refusing restricted courses).

## CLI Commands

```bash
carrel serve [--library <DIR>] [--port 4517] [--web-dir <DIR>] [--no-browser] [--lan]
carrel doctor
carrel validate <COURSE_DIR>
carrel search <COURSE_DIR> <QUERY> [--k 5] [--lessons]
carrel pages <COURSE_DIR> <FILE.pdf> <FROM>[-<TO>]
carrel render [--validate <FILE>] [--lang en|fr] <FILES...>
carrel crop [--box <BOX> | --auto] [--dpi 200] <COURSE_DIR> <PDF_REL> <PAGE> <OUT_BASE>
carrel recompute <COURSE_DIR>
carrel pending <COURSE_DIR>
carrel grade <COURSE_DIR> <ATTEMPT_ID> <GRADES_JSON>
carrel tools status | install <TARGETS...>
carrel version
```

Running the binary with no subcommand defaults to `serve`. Additional helper subcommands exist for agents: `asset`, `icon`, `guide`, `visual guide`, `glossary add`, and `bank add`.

## Build from Source

Requires **Rust 1.95+** (edition 2024) and **[Bun](https://bun.sh)**. `build.rs` verifies `web/dist/index.html`, `agent/`, `docs/`, `assets/`, and `atlases/` before compiling and embeds them into the single binary via `rust-embed` (`--web-dir` remains an optional disk override).

```bash
# 1. Build the embedded Nuxt 4 SPA
bun --cwd=web install --frozen-lockfile
bun --cwd=web run build

# 2. Build the standalone release binary
cargo build --release
# Output: target/release/carrel-rs (or target/release/carrel-rs.exe on Windows)
```

On Windows PowerShell, helper scripts run the full verification gate and package the release binary:

```powershell
# Full verification gate (fmt, check, test, strict clippy, frontend typecheck + tests)
./scripts/check.ps1

# Build standalone Windows release binary into dist/carrel-windows-amd64.exe
./scripts/build.ps1 [-SkipWeb] [-ForceWeb]
```

## Releases

Tagged releases (`v*`) automatically trigger [`.github/workflows/release.yml`](.github/workflows/release.yml), which verifies and builds the embedded SPA once, compiles native release binaries for Windows (`x86_64`), Linux (`x86_64`, `aarch64`), and macOS (`aarch64`, `x86_64`), generates `SHA256SUMS.txt`, and publishes the GitHub Release.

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
