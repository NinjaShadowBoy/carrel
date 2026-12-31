# Provider Fallbacks, Free Pools & Direct HTTP Runner

Carrel keeps its AI provider layer broad but uniform: **18 native headless CLIs** (`claude`, `codex`, `opencode`, `qwen`, `aider`, `goose`, `crush`, `amp`, `deepseek`, `hermes`, `pi`, `grok`, `antigravity`, `copilot`, `cursor`, `kiro`, `cline`, `kilo`) for agentic authoring plus **1 direct OpenAI-compatible HTTP streaming runner** (`"http"` via `ureq`) for fast, zero-tool single-shot jobs.

All 18 native coding-agent CLI adapters are declared once in `model::PROVIDER_IDS` and detected through the same `detect`/`run`/`stream` seams. The original nine (`claude`, `codex`, `antigravity`/`agy`, `copilot`, `cursor`/`cursor-agent`, `kiro`/`kiro-cli`, `cline`, `opencode`, `kilo`) ship official SVG logos under `web/app/assets/providers/`; newer adapters (`qwen`, `aider`, `goose`, `crush`, `amp`, `deepseek`, `hermes`, `pi`, `grok`) fall back to a neutral bot icon until a logo is added. The direct `ureq` HTTP runner (`dce3f9c`) sits alongside them. See [DECISIONS.md](DECISIONS.md) for why Carrel does not migrate core runners to ACP.

## Providers

| Id | Transport | Account | Free use | Notes |
|---|---|---|---|---|
| `claude` | `claude` CLI | Claude subscription | no | Supports `--tools ""`, `--setting-sources ""`, `--include-partial-messages`, paired `tool_use`/`tool_result` durations |
| `codex` | `codex` CLI | ChatGPT plan | no | Parses `reasoning`, `todo_list`, `item.id` lifecycle, `file_change` `target_ref`, and checks `exit_code != 0` |
| `opencode` | `opencode` CLI | none required | free pool (`opencode/*-free`) | One-click install into `<config>/tools/opencode/`; asks the installed CLI for its isolation flag (`--standalone` in version 2, `--pure` in version 1), `--thinking`/`--variant`, `--auto`, `callID` dedup, and per-model free-pool rotation |
| `antigravity` | `agy` CLI | Google account | no | `--input-format/--output-format stream-json`, `--sandbox` when `no_tools` else `--mode accept-edits --dangerously-skip-permissions`; `--json-schema`, `--conversation <id>` resume, prompt as a JSON event on stdin |
| `copilot` | `copilot` CLI | GitHub Copilot | no | `--output-format json --allow-all-tools --allow-all-urls --no-ask-user --disable-builtin-mcps --add-dir <dir>`; `--resume=<id>` |
| `cursor` | `cursor-agent` CLI | Cursor account | no | `-p --output-format stream-json --force --trust --workspace <course>`; prompt written to `prompt.md`, `--resume <id>` |
| `kiro` | `kiro-cli` | Kiro account | no | `chat --no-interactive --trust-all-tools [--model] [--resume-id <id>]` |
| `cline` | `cline` CLI | Cline account | no | `--json --cwd <course>`; prompt written to `prompt.md`, `-m`, `--id <session>` |
| `kilo` | `kilo` CLI | Kilo account | free pool (`kilo/kilo-auto/free`) | OpenCode-compatible `run --format json --auto -m <model> -s <session>` |
| `qwen` | `qwen` CLI | Qwen account / API key | free quota | `-p --output-format json`, `--permission-mode dont_ask` + `--tools ""` when `no_tools` else `bypass_permissions`, `--resume <session>` (else `--no-session-persistence`), `--add-dir`; the prompt (with any system prompt) goes over stdin |
| `aider` | `aider` CLI | API key (litellm) | no | Prompt written to `aider-message.md` and passed via `--message-file` (avoids argv limits); `--no-auto-commits --no-stream --no-pretty`; `--dry-run` when `no_tools`, else `--yes-always`; plain-text output, no session resume |
| `goose` | `goose` CLI | provider account | no | `goose run -i - --output-format text --no-session` with the prompt (and any system prompt) on stdin; `--model` |
| `crush` | `crush` CLI | provider account | no | `crush [-y] run --quiet` with the prompt on stdin; `-m`, `--reasoning-effort`, `-s <session>` resume |
| `amp` | `amp` CLI | Amp account or `AMP_API_KEY` | no | `amp -x` execute mode with the prompt on stdin; `--dangerously-allow-all` only when tools are allowed; plain-text output |
| `deepseek` | `dsh --profile headless` (DeepSeek Harness) | DeepSeek account | no | Task on stdin, `--approval-policy never`, `--session-id <id>` resume, `--permission-mode workspace-write --add-dir <study>` when tools are allowed; plain-text final answer |
| `hermes` | `hermes` CLI (Hermes Agent) | Nous Portal / provider | no | `hermes [--resume <id>] chat --query-file - -Q` with the prompt on stdin; `--model`; `--yolo` only when tools are allowed |
| `pi` | `pi` CLI (Earendil) | provider account | no | `pi --print` with the prompt on stdin (piped stdin is prepended to the first prompt); `--model`; print mode auto-saves sessions but resume is by `--continue`, not id |
| `grok` | `grok` CLI (Grok Build) | xAI account or `XAI_API_KEY` | no | `grok -p <prompt> --output-format json --no-auto-update`; `-m`, `--effort`, `-r <session>` resume; `--max-turns 1` when `no_tools`, else `--always-approve` |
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
  provider: ProviderId; // any id from PROVIDER_IDS, e.g. "claude" | "grok" | "opencode" | "http"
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

Every CLI provider listed in `PROVIDER_MODELS`, in that order; `http` is used only where configured via `provider`/`tier_providers`/`fallbacks`. A step whose CLI is not installed returns a `"<name> CLI not found"` error from that step; only paused providers are skipped automatically.

### `no_tools` and resume limits

`no_tools` is best-effort per CLI. Qwen uses `--permission-mode dont_ask --tools ""`, Aider uses `--dry-run`, Grok gets `--max-turns 1` without `--always-approve`, and Goose/Crush/Amp/Hermes/Pi have no documented tool-free mode (Goose runs with its configured mode, Crush auto-approves in non-interactive runs, Amp and Hermes execute tools without prompting, Pi keeps its tools). Jobs that must not run tools should prefer Claude/Codex/OpenCode/Qwen/HTTP. Session resume is only advertised by `api::chat::supports_cli_resume` for providers whose adapter accepts a resume flag and whose parser round-trips a session id (Claude, Codex, Antigravity, Copilot, Cursor, Cline, OpenCode, Kilo, Qwen, Grok); Aider, Goose, Crush, Amp, DeepSeek, Hermes, Pi and Kiro stay stateless.

### Subscription quotas

**Settings → AI** shows the provider-reported percentage remaining for each finite subscription window, its observation time, and the reset time when supplied. Codex and GitHub Copilot query the signed-in account on **Check quota** using the CLI's read-only stdio RPC. These checks time out after 10 seconds and do not send a model prompt. [Codex App Server](https://learn.chatgpt.com/docs/app-server#6-rate-limits-chatgpt) · [GitHub Copilot account quota](https://docs.github.com/en/copilot/how-tos/copilot-sdk/features/usage-and-billing#account-quota-and-premium-interactions)

**Check Go quota** calls the [OpenCode Go usage API](https://opencode.ai/docs/console/go) only on request, using `CARREL_OPENCODE_GO_API_KEY` from the server environment. It never launches OpenCode. The fixed HTTPS request disables redirects and has a ten-second timeout. Rolling, weekly and monthly usage percentages are converted to remaining percentages. Other OpenCode plans may use different limits.

For any registered coding agent, a local exporter can supply [quota windows](formats.md#external-quota-snapshots) through `CARREL_QUOTA_FILE`. The app reads that file on opening the provider list or reloading observations. It never runs the exporter. Keep exports free of credentials. A fresh in-memory window takes precedence over an export with the same provider and id.

Claude Code quota is displayed when a regular Carrel job or chat receives a subscription `rate_limit_event` with utilization. **Reload quota** reads the latest observation from Carrel. A provider with missing data, an incompatible CLI, or no supported quota interface shows an unavailable or pending state. Carrel keeps these observations in memory and leaves authentication to the provider CLI. [Claude Agent SDK rate-limit events](https://code.claude.com/docs/en/agent-sdk/python)

### Runtime safety, Node.js shims, and actionable errors

- **`RealProbe::test(id)` model scoping (`src/agent/detect.rs`):** passes `settings.model` only when `settings.provider == id` so testing another provider never leaks a foreign model id (e.g. `opencode/...` sent to `kiro-cli`).
- **Node.js shims (`uses_env_node`, `find_node_dir`, `managed_path_for`):** `find_binary` prefers Carrel's standalone managed binary (`<config>/tools/<id>/bin/<id>[.exe]`, e.g. `kilo`) over a `#!/usr/bin/env node` wrapper when `node` is missing. `provider_env` prepends `node` from common version managers (`~/.nvm/versions/node/*/bin`, `~/.fnm`, `~/.asdf/shims`, `~/.local/share/mise/shims`, `~/.volta/bin`, `%NVM_SYMLINK%`, etc.) onto child `PATH`; if no `node` exists, `RealRunner` fails fast with an actionable install message instead of exit 127.
- **Actionable errors (`run::humanize_provider_error`):** all CLI errors (missing `node`, missing binary, auth/sign-in, rate/usage limits, unknown flags, rejected/disabled models, `unexpected server error`, timeout) are normalized and stripped of ANSI, `[sandbox]` preamble, `env: use -[v]S` noise, and JSON request-ID dumps into concise, actionable messages while keeping `fallback::classify` and OpenCode free-model failover keywords (`not signed in`, `rate limit`, `usage limit`, `workspace usage limit`, `unexpected server error`) intact. `JsonAgentParser` also extracts Qwen's `errors: [...]` array when `result` is empty.
- **Installed-only backup ordering (`jobs/failover.rs`, `FallbackChain.vue`):** runtime failover drops any backup step (`idx > 0`) that is not installed, not configured (`http`), or uses a `#!/usr/bin/env node` wrapper with no `node` binary (always keeping `idx == 0` so primary errors surface). `FallbackChain.vue` hides unavailable providers and failed in-session tests from both the ordering list and the "Add" picker.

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

Provider detection runs OpenCode metadata commands only on the Carrel-managed CLI. External OpenCode installations use the bundled model list or a cached catalog during detection, so startup and Settings refresh cannot launch the desktop application through an ambiguous PATH entry. Known desktop launchers are excluded during binary discovery. A configured external CLI can still run when the user requests work.

OpenCode model catalogs are persisted in `<config>/models-cache.json` keyed by binary fingerprint `(path, size, mtime_secs)` and invalidated automatically on binary change or uninstall.

## Settings UI

Settings > AI / Models exposes:

- Provider detection & Test button for every id in `PROVIDER_IDS`.
- Direct HTTP endpoint configuration (`endpoint`, `model`, masked API key with `http_has_key`).
- One-click `opencode` install/uninstall.
- Fallback toggle (`no_fallbacks`) and per-tier ordered step lists (`fast`, `balanced`, `deep`).
