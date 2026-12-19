# Carrel

[![CI](https://github.com/NinjaShadowBoy/carrel/actions/workflows/ci.yml/badge.svg)](https://github.com/NinjaShadowBoy/carrel/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/NinjaShadowBoy/carrel)](https://github.com/NinjaShadowBoy/carrel/releases/latest)

I built Carrel to study my courses (especially at Ensimag) without tying my notes, exam banks, or progress to a cloud service or database server. It compiles to one Rust/Axum binary with an embedded Nuxt 4 SPA, and everything in your library stays as plain files on disk.

## Download and run

Grab a standalone binary from [GitHub Releases](https://github.com/NinjaShadowBoy/carrel/releases/latest) and check it against `SHA256SUMS.txt`:

| Platform | Architecture | Archive |
| --- | --- | --- |
| Windows | x86_64 | `carrel-vX.Y.Z-windows-x86_64.zip` |
| macOS | Apple Silicon | `carrel-vX.Y.Z-macos-aarch64.tar.gz` |
| macOS | Intel | `carrel-vX.Y.Z-macos-x86_64.tar.gz` |
| Linux | x86_64 | `carrel-vX.Y.Z-linux-x86_64.tar.gz` |
| Linux | ARM64 | `carrel-vX.Y.Z-linux-aarch64.tar.gz` |

- **Windows:** unzip and run `carrel.exe` (or `.\carrel.exe serve --library <DIR>`).
- **Linux:** `tar -xzf carrel-v*-linux-*.tar.gz && cd carrel-v*-linux-* && ./carrel`
- **macOS:** `tar -xzf carrel-v*-macos-*.tar.gz && cd carrel-v*-macos-* && xattr -d com.apple.quarantine ./carrel && ./carrel`

Running `carrel` with no arguments starts the server on `http://127.0.0.1:4517` and opens it in your browser.

## What it does

- **Plain-file library:** courses, lessons, syllabi, glossaries, resources, reference sheets, digests, and exam attempts live as readable files on disk. Writes are atomic with `ETag`/`If-Match` checks, 15s staged undo (`.carrel-staged/`), schema backups (`.carrel-backups/`), single-instance locks, and SSE sync.
- **AI jobs and tutoring:** runs headless provider CLIs (`claude`, `codex`, `antigravity`, `cursor`, `copilot`, `kiro`, `cline`, `opencode`, `kilo`) with fallback chains, strict exam grading, per-lesson tutor sessions, and a local model cache (`models-cache.json`).
- **Diagrams and PDFs:** pure-Rust renderers (`plot`, `structure`, `crop`, `atlas`, `scene`), managed D2/PlantUML rendering, browser validators (`chem`, `chart`, `geo`, `wave`), SVG icon/asset lookup, and PDFium (with Poppler/mutool fallback).
- **Optional LAN / guest mode:** `--lan` exposes a paired-device listener with scoped permissions, hashed invites (`devices.json`), and isolated guest progress under `<config>/guests/<learner>/`.
- **Diagnostics and search:** `carrel doctor` for environment checks, rotating JSONL logs (`logs/carrel.jsonl`), job analytics, and local BM25 search over allowed courses.

## CLI commands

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

There are also helper subcommands used by agents: `asset`, `icon`, `guide`, `visual guide`, `glossary add`, and `bank add`.

## Build from source

You need **Rust 1.95+** (edition 2024) and **[Bun](https://bun.sh)**. `build.rs` embeds `web/dist/`, `agent/`, `docs/`, `assets/`, and `atlases/` into the binary (`--web-dir` overrides the UI on disk).

```bash
bun --cwd=web install --frozen-lockfile
bun --cwd=web run build
cargo build --release     # target/release/carrel-rs (.exe on Windows)
```

On Windows, `./scripts/check.ps1` runs the full gate (fmt, check, test, clippy, frontend typecheck + tests) and `./scripts/build.ps1 [-SkipWeb] [-ForceWeb]` builds `dist/carrel-windows-amd64.exe`. Tagged `v*` releases trigger [`.github/workflows/release.yml`](.github/workflows/release.yml) to build and publish all five archives.

## Documentation

The repo keeps its design memory in `docs/` and [AGENTS.md](AGENTS.md). If you change behavior, update the owning doc in the same commit. Start at [docs/README.md](docs/README.md) for the full map:

| Path | Owns |
| --- | --- |
| [AGENTS.md](AGENTS.md) | Contributor rules, toolchain constraints, doc-maintenance contract |
| [docs/README.md](docs/README.md) | Index of living docs vs frozen Go-era snapshots |
| [docs/api.md](docs/api.md) | HTTP routes, security rules, response shapes, SSE events, CLI contracts |
| [docs/formats.md](docs/formats.md) | On-disk library formats, schema versioning, cache/safety files |
| [docs/design.md](docs/design.md) | Architecture, learning loop, agent prompts, exam engine |
| [docs/engineering-guide.md](docs/engineering-guide.md) | Rust/Axum and Nuxt 4 conventions, layering, check gates |
| [docs/DECISIONS.md](docs/DECISIONS.md) | Design decisions, tradeoffs, non-obvious defaults |
| [docs/FAILURE_BEHAVIOR.md](docs/FAILURE_BEHAVIOR.md) | Failure/recovery matrix mapped to tests |
| [docs/visual-engine.md](docs/visual-engine.md) | Diagram engines, semantic SVG contract, visual exams |
| [docs/provider-fallbacks.md](docs/provider-fallbacks.md) | AI provider CLIs, free pools, fallback chains |
| `docs/archive/` | Frozen Go-era snapshots (read-only) |
| `docs/diagrams/` | Historical Go-era C4 diagrams |
