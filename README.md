# Carrel (Rust port)

An early Rust/Axum port of Carrel. The Go application in `../_carrel` is the
behavioural reference; this crate does not replace it yet. The Vue frontend is
reused unchanged and served from `../_carrel/web/dist` — the binary is **not**
standalone.

## What works today

- `./scripts/check.ps1` runs the format, build, test, clippy and frontend gates.
- The SPA plus the Go HTTP surface: courses, lessons, content writes, exams,
  packages/offline/import, settings, jobs/SSE, telemetry, tools/providers,
  authoring, multipart scans, optional LAN listener and library switching.
- Offline approximations where the Go app needs external binaries: grading,
  visual/digest helpers, tool installs, provider jobs and Tailscale stubs.
- `carrel-rs doctor` prints Go-shaped config paths and a scrubbed tail of recent
  JSONL warnings/errors; D2/PDFium checks and provider CLI probes are SKIPs.

Real provider CLIs and AI execution, async job scheduling, PDF/D2/PlantUML
rendering, persistent device state and full Tailscale integration are not
ported. The SPA is served from `../_carrel/web/dist`, so the binary is not
standalone. See [docs/engineering-guide.md](docs/engineering-guide.md) for the
current gap list.

## Run

```sh
cargo run -- serve --library <DIR> [--port 4517] [--web-dir DIR]
cargo run -- doctor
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
