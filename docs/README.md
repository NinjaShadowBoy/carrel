# Documentation Index (Project Memory)

This folder is the persistent filesystem memory for `_carrel-rs`. Each living document owns one domain so facts live in one place instead of drifting across copies.

Before changing code, read the document that owns the area you are touching. Before finishing a task, update the owning document in the same commit if your change alters routes, file layouts, invariants, defaults, or failure behavior (see the Change -> Doc table in [../AGENTS.md](../AGENTS.md#project-memory--living-documentation-auto-maintenance)).

## Living documents (maintained with code)

| Document | Owns | Update when changing... |
|---|---|---|
| [api.md](api.md) | HTTP API, security headers, SSE events (`ping`/`resync`/`job.usage`), LAN `read`/`study` scopes, chat/search/sandbox routes, CLI contracts | Routes, status/error codes, query/body/response types, CORS/Origin/CSP rules, LAN scopes |
| [formats.md](formats.md) | On-disk library and `<config>` files, JSON schemas, FSRS-5, `code_write` & `matcher`, `schema_version`, hidden safety/cache files | File formats, lock/backup/cache files, schema migrations *(preserve `## ` headings: `src/agent/prompt.rs` slices them)* |
| [engineering-guide.md](engineering-guide.md) | Crate module layering (`cli/`, `jobs/`, `sandbox/`, `event_hub.rs`), Rust/Axum + Nuxt 4 patterns, locking/streaming rules, CM6 guard, antipatterns, check gates | [Build variants](engineering-guide.md#build-variants), module boundaries, concurrency/IO patterns, observability, build/check scripts, frontend conventions |
| [DECISIONS.md](DECISIONS.md) | Architecture and implementation decisions ("why X and not Y") | Any non-obvious default, dependency choice, storage layout, or security/concurrency tradeoff |
| [FAILURE_BEHAVIOR.md](FAILURE_BEHAVIOR.md) | Failure, drift, crash, concurrency, and security matrix with covering test names | Error handling, crash recovery, locking, timeouts, sandbox/chat lockdown, or covering contract tests |
| [design.md](design.md) | High-level architecture, learning loop, prompt registry, live streaming, exam engine, app chat | Core architecture, `src/` component map, prompt placeholders, job budgets, packaging |
| [study-engagement.md](study-engagement.md) | Brilliant, Duolingo and retrieval-practice research | Study flow, feedback, and evidence for learning outcomes |
| [visual-engine.md](visual-engine.md) | D2, PDF `crop`, `structure` and interactive Anatomy Vue diagrams, semantic SVG tokens, visual exam formats | Diagram engines, validators, SVG attributes, redraw/drill contracts |
| [provider-fallbacks.md](provider-fallbacks.md) | Native AI CLIs (18 adapters), direct `"http"` `ureq` runner, free pools, tier fallback routing | Provider list, CLI flags, HTTP runner, fallback order, rate-limit detection, [subscription quotas](provider-fallbacks.md#subscription-quotas) |
| [roadmap.md](roadmap.md) | Shipped Phase 0–4 status, measured metrics, architectural guardrails, deferred items | Roadmap status, pedagogy/programming priorities, superseded archive items |

## Frozen historical snapshots (do not edit)

- `archive/` - Go-era reference snapshots kept for context (`README-go.md`, `web-DESIGN.md`, `cost-and-context.md`, `remarks-from-friends.md`, `roadmap-learning-and-programming.md` [superseded by [roadmap.md](roadmap.md)], `visual-architecture-v2.md`). Do not treat these as current behavior for `_carrel-rs`, except CSS design token guidance in `web-DESIGN.md` where still aligned with `web/app/assets/css/tokens.css`.
- `diagrams/` - C4 PlantUML and SVG diagrams (`c4-1-context`, `c4-2-containers`, `c4-3-components-binary`). These still depict the original Go + `net/http` binary; redraw them when updating architecture visuals for Rust + Axum.
