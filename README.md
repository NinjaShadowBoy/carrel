# Carrel (Rust port)

A local-first Rust/Axum port of Carrel with a standalone source tree. The Go
application in `../_carrel` serves only as an optional behavioural reference.
The Nuxt 4 / Vue 3 SPA (`./web/`) and all embedded assets (`./agent/`,
`./docs/`, `./assets/`, `./atlases/`) live inside this crate and are embedded
into the single release binary at build time (`--web-dir` is an optional disk
override).

## What works today

- `./scripts/check.ps1` runs the format, build, test, clippy and frontend gates.
- Full lifecycle CRUD (create, read, update, delete with server-side undo and
  dependency checks), optimistic concurrency (`ETag`/`If-Match`), single-instance
  library locking, schema versioning, atomic fsync'd writes, crash recovery,
  and resilient SSE reconnection.
- The SPA plus the HTTP surface: courses, lessons, content writes, exams,
  packages/offline/import, settings, jobs/SSE, telemetry, tools/providers,
  authoring, multipart scans, optional LAN listener and library switching.
- `carrel-rs doctor` prints config paths, library lock status, schema checks,
  staged-delete status, tool probes, and a scrubbed tail of recent JSONL
  warnings/errors.
- `carrel-rs search <course> <query> [--k N] [--lessons]` and
  `carrel-rs pages <course> <file.pdf> <from>[-<to>]` expose the BM25 index and
  digest pages; restricted courses are refused.

See [docs/engineering-guide.md](docs/engineering-guide.md),
[docs/DECISIONS.md](docs/DECISIONS.md), and
[docs/FAILURE_BEHAVIOR.md](docs/FAILURE_BEHAVIOR.md) for architecture,
decisions, and failure-mode contracts.

## Run

Build the SPA once in `./web` (`bun install && bun run build`) so
`web/dist/index.html` exists. `build.rs` verifies `web/dist`, `agent`, `docs`,
`assets`, and `atlases` before compiling and panics with a clear message if one
is absent.

```sh
cargo run -- serve --library <DIR> [--port 4517] [--web-dir DIR]
cargo run -- doctor
cargo run -- search <COURSE_DIR> <QUERY> [--k 5] [--lessons]
cargo run -- pages <COURSE_DIR> <FILE.pdf> <FROM>[-<TO>]
```

## Toolchain

`rust-toolchain.toml` pins the GNU target (`stable-x86_64-pc-windows-gnu`)
because this host lacks the MSVC linker.

## Docs map

| Path | What it is |
|---|---|
| `docs/api.md` | HTTP API contract |
| `docs/formats.md` | Study-data file formats |
| `docs/design.md` | Architecture reference |
| `docs/visual-engine.md` | Visual engine contract |
| `docs/provider-fallbacks.md` | Provider fallback reference |
| `docs/engineering-guide.md` | Contributor guidance for this crate |
| `docs/archive/` | Go-era snapshots |
| `docs/diagrams/` | C4 diagrams (see note in `docs/README.md`) |

The docs were transferred verbatim from the Go reference implementation.
Go-specific paths and component names in them describe `../_carrel`, **not**
this crate.
