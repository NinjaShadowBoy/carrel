# Carrel (Rust port)

An early Rust/Axum port of Carrel. The Go application in `../_carrel` is the
behavioural reference; this crate does not replace it yet. The Vue frontend is
reused unchanged and served from `../_carrel/web/dist` — the binary is **not**
standalone.

## What works today

- `cargo check` and `cargo test` pass; `./scripts/check.ps1` runs all gates.
- A read-only slice: the SPA plus `GET /api/app`, `GET /api/courses`,
  `GET /api/courses/{id}`, and lesson GET.
- Boot stubs for the remaining API surface (routes exist, behaviour does not).

Known gaps: no writes, no exam-derived stats, no jobs/SSE/AI/remote support.
Because the SPA is served from `../_carrel/web/dist`, the binary is not
standalone.

## Run

```sh
cargo run -- serve --library <DIR> [--port 4517] [--web-dir DIR]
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
