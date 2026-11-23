# Documentation index

These docs were transferred verbatim from the Go reference implementation in
`../_carrel`. Go-specific paths and component names describe that app, not the
Rust crate.

## Authoritative contracts

- `api.md` — HTTP API contract.
- `formats.md` — study-data file formats under each course's `study/` folder.
- `visual-engine.md` — visual engine contract.

## Architecture reference

- `design.md` — architecture of the reference app.
- `provider-fallbacks.md` — provider fallback behaviour.

## Contributor guidance

- `engineering-guide.md` — guidance for contributing to this crate.

## Go-era snapshots

- `archive/` — historical docs from the Go implementation, kept for context,
  including `README-go.md`, `web-DESIGN.md`, and `remarks-from-friends.md`.
  Do not treat these as current behaviour for the Rust port.

## Diagrams

- `diagrams/` — C4 diagrams (`c4-1-context`, `c4-2-containers`,
  `c4-3-components-binary`, in `.puml` and `.svg`). They still show Go and
  `net/http`; redraw them once the Rust architecture settles.
