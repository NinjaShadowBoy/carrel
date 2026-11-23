# Provider fallbacks and multi-provider pools

Friends asked Carrel to integrate more AI CLIs (Kilo, Cursor, Cline, Kiro),
set up each one's free model pool automatically, and move across models and
providers when usage runs out, with an ordered fallback list per tier
(fast, balanced, deep) or automatic defaults.

## Providers

| Id | CLI | Account | Free use | Set up by |
|---|---|---|---|---|
| `claude` | `claude` | Claude subscription | no | learner (install, sign in) |
| `codex` | `codex` | ChatGPT plan | no | learner |
| `antigravity` | `agy` | Google | yes, with limits | learner |
| `cursor` | `cursor-agent` | Cursor | small monthly allowance | learner |
| `copilot` | `copilot` | GitHub | free plan (GPT-4.1) | learner |
| `kiro` | `kiro-cli` | Kiro (Google, GitHub, AWS Builder ID) | monthly credits | learner |
| `cline` | `cline` | Cline | free models, but they need a credit balance above $0 | learner |
| `kilo` | `kilo` | none | free pool (`kilo/kilo-auto/free`, `kilo/*:free`) | **Carrel** (one click) |
| `opencode` | `opencode` | none | free pool (`opencode/*-free`) | **Carrel** (one click) |

"Free pool set up automatically" holds only where the product allows it
without an account: OpenCode and Kilo. Cursor, Cline and Kiro need an
account; Carrel shows the install command and opens their sign-in in a
terminal, the same as Claude or Codex.

Checked on 2026-11-16 on Windows:

- **Kilo 7.8.27**: signed out, `kilo/kilo-auto/free` answered and wrote a
  file. Carrel's own install (npm platform package, 87 MB) works.
- **Cursor 2026.11.13**: signed in, wrote a file; `cursor-agent models`
  lists `auto` first.
- **Kiro 3.3.0**: signed in with Google, no `KIRO_API_KEY`, wrote a file.
  Kiro's docs say headless runs need an API key (paid plans only), but a
  sign-in session was enough here.
- **Cline 3.0.74**: signed in, balance $0.00: the free model
  `recursive/flint-v1.0:free` answers "Insufficient balance". Carrel treats
  that as a usage limit and moves on. A successful Cline run was not tested.

## Fallback chain

### Settings

```ts
interface FallbackStep {
  provider: ProviderId;
  model: string; // "" = that provider's model for the tier
}
interface Settings {
  // tier -> ordered steps. Omit or [] = automatic.
  fallbacks?: Partial<Record<"fast" | "balanced" | "deep", FallbackStep[]>>;
  no_fallbacks?: boolean; // true: never switch AI
  // tier -> provider that runs it first. Missing = settings.provider.
  tier_providers?: Partial<Record<"fast" | "balanced" | "deep", ProviderId>>;
}
```

`tier_providers` lets the learner send a tier to another AI, typically the
`fast` tier (answers, grading, transcriptions, sorting) to a free OpenCode
or Kilo model, so the main AI's usage goes to lessons. The tier then uses
that provider's model for the tier, and its fallback chain as usual. A job
started with an explicit AI (Resume) ignores it.

`NormalizeRouting` drops unknown providers, invalid tiers and empty lists.
`AppInfo.routing.default_fallbacks` gives the UI the automatic chain.

### Automatic order

`model.FallbackOrder`, strongest agent for tutoring first, then accounts with
small free allowances, then the no-account free pools as the last resort:

claude, codex, antigravity, cursor, copilot, kiro, cline, kilo, opencode

Automatic steps use each provider's model for the tier, including the
learner's `tier_models` overrides. A chain the learner wrote keeps its own
models; `""` still means the tier's model.

### Run time

`Settings.Chain(first, tier)` builds the steps of one job: the job's own
provider and model first, then the tier's chain, without repeats. A single
model for every task (`settings.model`), `no_fallbacks`, or a job without a
tier keep the first step only.

`agent.RunChain` (`internal/agent/fallback.go`) then:

1. Skips steps whose CLI is not installed.
2. Skips providers paused by an earlier job, unless every step is paused
   (the pauses may be stale).
3. Runs the step. Within OpenCode and Kilo, a free model at its limit first
   hands over to the next free model (`RunRotatingFree`). A paid model the
   learner picked is never swapped for another model of the same provider.
4. On a usage limit (`FailLimit`) the provider is paused for an hour; on a
   missing or expired sign-in (`FailAuth`), for 15 minutes. The job log says
   "X ran out of usage (...); switching to Y" and the next step runs. Other
   steps of the same provider are skipped: one account shares the limit.
5. Any other error ends the job: another AI would fail the same way.
6. When no step is left, the job fails with "every AI that is set up is out
   of usage or signed out".

A provider whose check passes in Settings > AI (Test) is unpaused.

The step that takes over gets the same task prompt, built again for its
provider (the Codex grade schema differs). If the first AI changed study
files before it stopped, the prompt gains an "Earlier attempt" note: keep
what is correct and complete the rest. The job's `provider` and `model`
switch to the AI that ran it, so the jobs list and `exam.grade` (which
decodes Codex's grade encoding) use the right one.

`Classify` matches error texts. The lists in `fallback.go` cover the texts
seen from each CLI (for example Claude "usage limit reached", Codex "You've
hit your usage limit", Antigravity `RESOURCE_EXHAUSTED`, Cline
"Insufficient balance", HTTP 429 and 402). A CLI that reports a limit in
other words fails the job instead of switching; add the text to the list.

## Adapters

| Provider | Command line | Prompt | Output |
|---|---|---|---|
| Kilo | `kilo run --format json --auto [-m] [-s]` | stdin | OpenCode's JSON events |
| Cursor | `cursor-agent -p --output-format stream-json --force --trust --workspace <course>` | file + one-line argument | `system`, `assistant`, `tool_call`, `result` |
| Cline | `cline --json --cwd <course> [-m] [--id]` | file + one-line argument | `run_start`, `agent_event`, `run_result`, `error` |
| Kiro | `kiro-cli chat --no-interactive --trust-all-tools [--model]` | stdin | plain text |

Cursor and Cline take the prompt as an argument, which would hit the
Windows command-line limit (32 767 characters). Cline also rejects stdin on
Windows (its pipe check fails). Both get the prompt in `prompt.md` in the
job's temp folder and an argument that points to it.

Kiro's `--output-format stream-json` has no documented event schema, so
Carrel reads plain text: lines with "Using tool:" go to the log, the rest is
the answer. Kiro returns no session id, so lesson tutor sessions are not
resumed on Kiro (each question starts a new session).

Every run gets `PWD=<course folder>`. Kilo takes its project folder from
`PWD`, not from its working directory: with an inherited `PWD` (Carrel
started from a shell), Kilo wrote into Carrel's own folder. OpenCode does
not have this problem.

Carrel's Kilo lives in `<config dir>/tools/kilo/bin` with a private
`home/` (`XDG_*` variables), like its OpenCode. A Kilo the learner installed
is used as is, with their settings.

## Settings UI

Settings > Models, under "Pick the model for each task":

- A switch "Switch to another AI" (`no_fallbacks`).
- Per size (fast, balanced, deep): the chosen AI first, then the ordered
  list. Rows move up and down or are removed; "Add" appends a provider and
  an optional model. The first edit turns the automatic list into the
  learner's list; "Back to automatic" sends `[]`.
- AIs that are not installed stay in the list, dimmed, and are skipped.

## Not done

- No live test of a successful Cline run (no credit balance).
- No limit texts captured from Cursor, Copilot or Kiro at their real limits;
  the classifier uses generic words (quota, usage limit, 429, credits).
