---
name: roadmap-decisions
description: "Active roadmap guardrails: reject ACP migration, HTTP compiler sandboxes, and heavy WASM bundles; read before planning provider or learning features."
metadata:
  type: decision
  status: active
  updated: 2026-12-18
---

# Roadmap & Provider Decisions (2026-12-18)

Authoritative details live in `docs/roadmap.md` and `docs/DECISIONS.md`; this note highlights traps to avoid in future planning or implementation sessions.

## Provider Layer: Do Not Migrate to ACP

- **Decision (2026-12-18)**: Keep native CLI runners in `src/agent/` for agentic authoring (`course.plan`, `lesson.create`) and add a direct OpenAI-compatible HTTP runner (`ureq`) for `no_tools` single-shot jobs instead of migrating to Agent Client Protocol (ACP) [docs/DECISIONS.md:L28] [docs/roadmap.md:L41-L42].
- **Why**: ACP lacks native standardization for `--tools ""`, strict JSON-schema output, and `--setting-sources ""` (~70k token savings on Claude) and requires external wrapper binaries for Claude Code and Codex. At most add one optional generic `"acp"` custom provider slot later.

## Archived Roadmap Traps (`docs/archive/roadmap-learning-and-programming.md`)

`docs/archive/roadmap-learning-and-programming.md` (2026-11-21, Go-era) is **superseded by `docs/roadmap.md`** as of 2026-12-18. Nearly all its P0 items (`GlossaryDrill.vue`, `closed_only` sprints, `ComputeDailyTarget`, `code_trace`, `parsons`, stripped `.carrel` export) are already shipped in `_carrel-rs` [docs/roadmap.md:L9-L17].

Do **not** implement these archived proposals as written:
- **No HTTP Tier-2 local compiler sandbox (§2.2)**: Executing arbitrary C/Rust/Java/Elixir/Bash behind HTTP routes violates Carrel's LAN/Tailscale/guest security boundary (RCE). Use deterministic CS exam formats + a CLI-first `carrel-rs tp` companion instead [docs/DECISIONS.md:L29] [docs/roadmap.md:L25-L26].
- **No heavy WASM bundles in `web/dist/` (§2.2)**: Pyodide/DuckDB-WASM (15-30+ MB) break single-binary and `bundle-budget.json` constraints; only fetch small runtimes like `sql.js` on demand into `<config>/tools/` if needed [docs/roadmap.md:L27-L28].
- **No weak local models on `exam.grade` (§1.5)**: Keep a model quality floor on rubric grading; route local/cheap fast models to `materials.classify` and `thread.answer` [docs/roadmap.md:L33-L34].
- **No fuzzy keyword-bag auto-grading (§1.2) or 1-variant upfront banks (§1.3)**: Limit deterministic matchers to objective outputs (`numeric_tol`, exact stdout, canonical sets) and generate 2 variants upfront (1 closed + 1 applied) before lapse-triggered `bank.extend` [docs/roadmap.md:L35-L38].

## Priority Direction

- **Phase 1**: Replace fixed Leitner boxes with pure-Rust FSRS-5, add pre-lesson retrieval warm-ups, confident-error antidote cards, objective deterministic matchers, and 2-variant + lapse-triggered `bank.extend` [docs/roadmap.md:L50-L56].
- **Phase 2**: OpenAI-compatible HTTP fast-tier runner + `analytics.jsonl` tokens-per-mastered-concept tracking [docs/roadmap.md:L58-L63].
- **Phase 3**: Bug Hunt + Execution Trace Table exam formats, general-purpose Socratic 3-level hint ladder, and CLI-first `carrel-rs tp hint|sync` [docs/roadmap.md:L65-L74].

Related: see .memory/project-overview.md and .memory/gotchas.md.
