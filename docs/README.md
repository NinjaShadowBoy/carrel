# Documentation Index (Project Memory)

This folder is the persistent filesystem memory for `_carrel-rs`. Each living document owns one domain so facts live in one place instead of drifting across copies.

Before changing code, read the document that owns the area you are touching. Before finishing a task, update the owning document in the same commit if your change alters routes, file layouts, invariants, defaults, or failure behavior (see the Change -> Doc table in [../AGENTS.md](../AGENTS.md#project-memory--living-documentation-auto-maintenance)).

## Living documents (maintained with code)

| Document | Owns | Update when changing... |
|---|---|---|
| [api.md](api.md) | HTTP API, security headers, SSE events, LAN/guest scopes, CLI output contracts | Routes, status/error codes, query/body/response types, CORS/Origin/CSP rules, guest isolation |
| [formats.md](formats.md) | On-disk library and `<config>` files, JSON schemas, `schema_version`, hidden safety/cache files | File formats, lock/staging/cache files, schema migrations *(preserve `## ` headings: `src/agent/prompt.rs` slices them)* |
| [engineering-guide.md](engineering-guide.md) | Crate module layering, Rust/Axum + Nuxt 4 patterns, locking/streaming rules, antipatterns, check gates | Module boundaries, concurrency/IO patterns, observability, build/check scripts, frontend conventions |
| [DECISIONS.md](DECISIONS.md) | Architecture and implementation decisions ("why X and not Y") | Any non-obvious default, dependency choice, storage layout, or security/concurrency tradeoff |
| [FAILURE_BEHAVIOR.md](FAILURE_BEHAVIOR.md) | Failure, drift, crash, concurrency, and security matrix with covering test names | Error handling, crash recovery, locking, timeouts, offline/retry behavior, or covering contract tests |
| [design.md](design.md) | High-level architecture, learning loop, prompt registry, provider invocation, exam engine | Core architecture, `src/` component map, prompt placeholders, job budgets, packaging |
| [visual-engine.md](visual-engine.md) | Two-tier visual engine, diagram schemas, semantic SVG tokens, visual exam formats | Diagram engines, validators, SVG attributes, redraw/drill contracts |
| [provider-fallbacks.md](provider-fallbacks.md) | Supported AI CLIs, free pools, tier fallback routing | Provider list, CLI flags, fallback order, rate-limit detection |
| [roadmap.md](roadmap.md) | Active `_carrel-rs` roadmap, critique of archived roadmap, phased priorities | Roadmap status, pedagogy/programming priorities, superseded archive items |

## Frozen historical snapshots (do not edit)

- `archive/` - Go-era reference snapshots kept for context (`README-go.md`, `web-DESIGN.md`, `cost-and-context.md`, `remarks-from-friends.md`, `roadmap-learning-and-programming.md` [superseded by [roadmap.md](roadmap.md)], `visual-architecture-v2.md`). Do not treat these as current behavior for `_carrel-rs`, except CSS design token guidance in `web-DESIGN.md` where still aligned with `web/app/assets/css/tokens.css`.
- `diagrams/` - C4 PlantUML and SVG diagrams (`c4-1-context`, `c4-2-containers`, `c4-3-components-binary`). These still depict the original Go + `net/http` binary; redraw them when updating architecture visuals for Rust + Axum.
