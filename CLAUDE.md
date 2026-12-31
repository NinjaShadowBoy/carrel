# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

@AGENTS.md

The guide above is shared with other agents and owns the rules. Edit it there; this file only adds what it leaves out.

## Running one test

```bash
cargo test --test version_contract                # one integration suite: tests/<name>.rs
cargo test --test version_contract manifests      # tests in that suite whose name matches
cargo test --lib fsrs                             # unit tests in src/ whose path matches
bun --cwd=web run test tests/i18n-parity.test.ts  # one frontend file
bun --cwd=web run typecheck
cargo clippy --all-targets -- -D warnings         # warnings fail the gate
bun --cwd=web run check:structure                 # DOMPurify and console.log ratchet
```

`build.rs` needs `web/dist/index.html`, so on a fresh clone run `bun --cwd=web install --frozen-lockfile` and `bun --cwd=web run build` before any `cargo` command.

## Hot reload

`./scripts/dev.sh [--library <DIR> | --no-library]` rebuilds and swaps the Rust server (port 4517) and runs Nuxt HMR (port 5173). Without `--library` it opens the parent folder if that contains `carrel.json`, which here is the user's real study library. Use a scratch library or `--no-library` when trying out changes.

## How an AI job flows

AI features share one path through the layers:

1. `POST /api/jobs` (`src/api/jobs.rs`) checks the kind against `JOB_TYPES` (`src/model.rs`) and hands the job to a `JobExecutor`.
2. `JobRuntime` (`src/jobs/queue.rs`) runs it. The server uses `enqueue_async`: a blocking worker, limited by `settings.max_parallel_jobs`, that waits for the jobs listed in `after`. The inline `enqueue`, which finishes before it returns, is there for deterministic contract tests.
3. `src/jobs/handlers.rs` gathers inputs, builds the prompt, calls the provider and applies the result. Tutor and grading steps are in `src/jobs/handlers/`.
4. `src/agent/prompt.rs` assembles `agent/<kind>.md`, the matching `docs/formats.md` sections and the course context. Both sources are compiled into the binary, so a template edit needs a Rust rebuild.
5. `src/jobs/failover.rs` works through the provider steps, and `src/agent/run.rs` or `src/agent/http.rs` makes the call.
6. The agent usually writes the study files itself. The server applies structured results, such as grades and material roles.
7. `publish_changed` turns the changed paths into SSE `changed` events. `web/app/stores/jobs.ts` holds the only `EventSource`: it invalidates the Pinia caches and tells the open pages to reload.

A new job kind touches at least `JobKind` and `JOB_TYPES`, `prompt_for` in `handlers.rs`, `job_parts` and `formats_sections_for` in `prompt.rs`, and a template in `agent/`. If a page stays stale after a write, check `changed_parts` (`src/jobs/store.rs`) first.

Contract tests build a throwaway library and router with `tests/support/mod.rs` (`build_library`, `app_state`, `router`, `request`). Start new API tests from those.

## Contracts that span several files

- **Wire types:** `docs/api.md` is the contract, `src/model.rs` holds the Rust types, and `web/app/api/{types,client}.ts` mirror them (analytics and package types have their own files there). Change them together. Components go through the client, never raw `fetch('/api/...')`.
- **Module graph:** `tests/module_graph_contract.rs` fails on any import cycle between top-level `src/` modules. The layer diagram is in `docs/engineering-guide.md`, section 1.
- **Feature slices:** nine optional features, with permanent bit numbers in `slices.txt`, are mirrored in both Cargo manifests. Conditional frontend code sits between `#slice name` and `#end name` comments. Cargo rejects a `web/dist` built for a different slice set, so build the UI with the matching `CARREL_SLICES`, never run two UI builds at once, and finish with a full `bun --cwd=web run build`. See "Build variants" in `docs/engineering-guide.md`.
