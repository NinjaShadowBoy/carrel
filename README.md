# Carrel (Rust port)

An early Rust/Axum port of Carrel. The Go application in `../_carrel` is the
behavioural reference; this crate does not replace it yet. The Vue frontend is
reused unchanged and embedded into the binary at build time; `--web-dir` is an
optional disk override. The crate still needs the sibling `../_carrel` sources
to build, so the binary is self-contained at runtime but the source tree is not
yet standalone.

## What works today

- `./scripts/check.ps1` runs the format, build, test, clippy and frontend gates.
- The SPA plus the Go HTTP surface: courses, lessons, content writes, exams,
  packages/offline/import, settings, jobs/SSE, telemetry, tools/providers,
  authoring, multipart scans, optional LAN listener and library switching.
- Offline approximations where the Go app needs external binaries: grading,
  visual/digest helpers, tool installs, provider jobs and Tailscale stubs.
- `carrel-rs doctor` prints Go-shaped config paths and a scrubbed tail of recent
  JSONL warnings/errors; its offline D2/PDFium probes and provider CLI probes
  are SKIPs.
- `carrel-rs search <course> <query> [--k N] [--lessons]` and
  `carrel-rs pages <course> <file.pdf> <from>[-<to>]` expose the same BM25 index
  and digest pages as the Go CLI; restricted courses are refused.

Real provider CLIs and AI execution, async job scheduling, D2/PlantUML
rendering, persistent device state and full Tailscale integration are not
ported. PDF reads and crops use in-process PDFium when its native library
loads, otherwise the external `CARREL_PDFIUM`/Poppler/mutool fallback. See
[docs/engineering-guide.md](docs/engineering-guide.md) for the current gap list.

## Run

Building the crate requires the sibling `../_carrel` checkout; run `bun run build` in
`../_carrel/web` so `web/dist/index.html` exists, while the agent, docs, and atlas assets are embedded too. `build.rs` checks these paths first and panics with a clear message if one is missing.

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
