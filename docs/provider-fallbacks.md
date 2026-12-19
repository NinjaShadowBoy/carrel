# Provider Fallbacks, Free Pools & Direct HTTP Runner

Carrel keeps its AI provider layer lean and reliable: **3 native headless CLIs** (`claude`, `codex`, `opencode`) for agentic authoring plus **1 direct OpenAI-compatible HTTP streaming runner** (`"http"` via `ureq`) for fast, zero-tool single-shot jobs.

Five legacy CLI adapters (`cursor`, `copilot`, `kiro`, `cline`, `kilo`) were removed in Phase 0 (`15e2d19`), `antigravity` (`agy` CLI) was restored as a 4th native headless CLI with live `agy models` discovery and `stream-json` parsing, and the direct `ureq` HTTP runner shipped in Phase 1 (`dce3f9c`). See [DECISIONS.md](DECISIONS.md) for why Carrel does not migrate core runners to ACP.

## Providers

| Id | Transport | Account | Free use | Notes |
|---|---|---|---|---|
| `claude` | `claude` CLI | Claude subscription | no | Supports `--tools ""`, `--setting-sources ""`, `--include-partial-messages`, paired `tool_use`/`tool_result` durations |
| `codex` | `codex` CLI | ChatGPT plan | no | Parses `reasoning`, `todo_list`, `item.id` lifecycle, `file_change` `target_ref`, and checks `exit_code != 0` |
| `opencode` | `opencode` CLI | none required | free pool (`opencode/*-free`) | One-click install into `<config>/tools/opencode/`; uses `--pure` (replacing removed `--standalone`), `--thinking`/`--variant`, `--auto`, `callID` dedup, and per-model free-pool rotation |
| `http` | `ureq` streaming HTTP (`src/agent/http.rs`) | API key or local endpoint | Ollama, LM Studio, `llama.cpp`, OpenRouter, Groq | OpenAI-compatible `POST /chat/completions` (`stream: true`, `stream_options: { include_usage: true }`), JSON-schema fallback, `CancelToken` mid-stream stop, secret redaction (`http_has_key` in `GET /api/app`) |

## Direct HTTP Runner (`src/agent/http.rs`)

- Used for single-shot `no_tools` jobs (`thread.answer`, `materials.classify`, `text.polish`, typed `exam.grade` when explicitly routed) and as the primary transport for `POST /api/chat/turn`.
- Enforces risk-split routing (`jobs::store` policy): never silently routes agentic authoring jobs (`course.plan`, `lesson.create`, `bank.build`, `bank.extend`) or high-stakes rubric grading onto unconfigured/weak HTTP endpoints.
- Streams `reasoning_content`, `content`, and usage frames live; falls back cleanly if an endpoint rejects `response_format: json_schema`.
- Redacts the configured API key from logs and error strings (`agent::http::redact_secret`). `GET /api/app` never exposes the raw key and reports `http_has_key: boolean`.

## Fallback Chain

### Settings

```ts
interface FallbackStep {
  provider: ProviderId; // "claude" | "codex" | "opencode" | "http"
  model: string;        // "" = that provider's model for the tier
}
interface Settings {
  fallbacks?: Partial<Record<"fast" | "balanced" | "deep", FallbackStep[]>>;
  no_fallbacks?: boolean; // true: never switch AI
  tier_providers?: Partial<Record<"fast" | "balanced" | "deep", ProviderId>>;
}
```

`tier_providers` lets the learner route a tier (for example `fast`) to `opencode` or `http` so subscription quota goes to deep lessons. A job started with an explicit provider (Resume) ignores `tier_providers`.

### Automatic Order

`claude`, `codex`, `opencode` (with `http` used where configured via `provider`/`tier_providers`/`fallbacks`).

### Run-Time Behavior

`run_with_failover` (`src/jobs/failover.rs`, `src/agent/fallback.rs`):

1. Skips steps whose CLI is not installed (or HTTP endpoint is not configured).
2. Re-checks `CancelToken` before each step so a cancelled job is never resurrected on failover.
3. Skips providers paused by an earlier job, unless every step is paused.
4. Clears `job.model` when switching to a provider whose step specifies `""` (never leaks e.g. `sonnet` to `codex`).
5. Within `opencode`, rotates free models via `opencode::next_free` / `mark_model_exhausted` (`7200s` per-model exhaustion) before pausing the whole provider.
6. On `FailKind::Limit` pauses the provider for `3600s`; on `FailKind::Auth` pauses for `900s`; emits `ActivityDetail::Failover` in the live job stream.
7. Any other error fails the job immediately.
8. Passing **Test** in Settings > AI unpauses the provider.

Model catalogs for `opencode` are persisted in `<config>/models-cache.json` keyed by binary fingerprint `(path, size, mtime_secs)` and invalidated automatically on binary change or uninstall.

## Settings UI

Settings > AI / Models exposes:

- Provider detection & Test button (`claude`, `codex`, `opencode`).
- Direct HTTP endpoint configuration (`endpoint`, `model`, masked API key with `http_has_key`).
- One-click `opencode` install/uninstall.
- Fallback toggle (`no_fallbacks`) and per-tier ordered step lists (`fast`, `balanced`, `deep`).
