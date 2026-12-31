# Carrel design

Carrel is a local study app. It teaches a course in short lessons, tests it
with timed exams that a strict AI examiner grades, and re-tests weak concepts
on a spaced schedule. The AI work runs through the learner's own Claude Code
or Codex subscription, by calling their CLI in headless mode. Carrel now ships 18 native CLI adapters (see [provider-fallbacks.md](provider-fallbacks.md)) plus a direct OpenAI-compatible HTTP runner.

It replaces two earlier pieces: the `/teach` skill (lessons as loose HTML
files) and the v1 exam app in `_exam/` (Python server + static page). The v1
exam logic in `_exam/exam.py` and its spec `_exam/SPEC.md` are the reference
implementation for the exam engine.

The [build variants](engineering-guide.md#build-variants) share one library format. Lessons use [portable quiz and comparison data](formats.md#lessons). Quick practice reuses the same quiz ids and progress as inline questions. The interactive renderer supports both continuous levels and countable items.

## Goals

1. One app, no commands: create a course, plan it, generate lessons, ask
   questions inside a lesson, take exams, get them graded.
2. Works for any student: sciences, arts, law; with course files or none;
   self-learners; French, English or both.
3. Portable: one executable per OS, data as plain files in a folder.
4. Learning-science grounded (see "Research basis").

Non-goals for now: accounts, sync, multi-user, a hosted version, mobile app.

## C4 views

Sources in `docs/diagrams/` are frozen Go-era C4 snapshots (see
[README.md](README.md)).

**Context.** The learner uses Carrel in their browser. Carrel reads course
files from disk, calls one of 18 native AI CLIs (`claude`, `codex`, `opencode`,
`qwen`, `aider`, `goose`, `crush`, `amp`, `deepseek`, `hermes`, `pi`, `grok`,
`antigravity`, `copilot`, `cursor`, `kiro`, `cline`, `kilo`) or the direct `ureq` OpenAI-compatible HTTP streaming runner (`"http"`), and
renders diagrams locally via **D2**, PDF **`crop`**, and pure-Rust
**`structure`** (with native PDFium and Poppler/mutool fallback; legacy `.svg`
files continue to display). Optional practical exam code runs inside hardened,
localhost-owner ephemeral OCI containers (`src/sandbox/`).

**Containers.**

| Container | Tech | Responsibility |
|---|---|---|
| Carrel binary | Rust (edition 2024) + Axum 0.8 + Tokio, single executable | HTTP API, SSE (`ping`/`resync`/`job.usage`), job queue + `LiveJobBuffer`, exam engine (FSRS-5, matchers, hybrid grading), OCI sandbox runner, D2/`crop`/`structure` + PDFium, `ureq` HTTP runner, `tracing` + JSONL telemetry, CLI for agents, serves embedded SPA |
| Desktop shell | Tauri 2.13 (`src-tauri/`, Wry/WebKitGTK), workspace member | Starts the in-process server on an ephemeral loopback port, hosts the SPA in a resizable native window (`1280×860`, min `320×480`), shuts the server down on exit; no API logic of its own |
| Web UI | Nuxt 4 (`ssr: false`, Pinia, `@nuxt/ui` v4, `@ui-sdk/vue`, lazy CodeMirror 6), embedded by `build.rs` | All screens, `TaskQueueBar.vue`, `AssistantPanel.vue`, `CodeEditor.vue`, `ExecResultsPanel.vue`, semantic SVG hydration; talks only to the API |
| Library | Folder of plain files (`docs/formats.md`) | Course materials and all study data |
| Agent process / HTTP | `claude -p`, `codex exec`, `opencode run`, or `ureq` OpenAI-compatible HTTP | Writes lessons, banks, answers, redraws, grades, and chat turns |
| External tools *(managed / optional)* | `d2`, Poppler/mutool fallback, `podman`/`docker` for opt-in practical exams | `d2`/Poppler auto-install into `<config>/tools/`; OCI preset images are pulled explicitly |

**Components of the binary** (Rust modules under `src/`):

| Module | Role |
|---|---|
| `config`, `event_hub`, `lock`, `schema`, `fsutil`, `procutil`, `timeutil` | OS config dir + portable fallback, broadcast SSE hub (cap 1024, `ping`/`resync`), `.carrel.lock` / `.carrel-cfg.lock` advisory locks, `schema_version` & `.carrel-backups/`, path jail + fsync atomic writes, `CancelToken` + `process_group(0)` subprocess stdio + HTTP retry |
| `telemetry`, `analytics`, `doctor` | `tracing` + 500-entry ring buffer + rotating `logs/carrel.jsonl`, persistent `jobs/analytics.jsonl`, live `carrel-rs doctor` diagnostics (including `Sandbox:`) |
| `library` | Course discovery, `course.json`, syllabus merge, lesson status, glossary, records, validation, exam-bank validation (incl. `code_write` & compiled preset checks) |
| `exam` | Timed/relearn/lesson/sprint exams, pure-Rust FSRS-5 (`fsrs.rs`), `AttemptStatus` allowlist secret stripping, objective matchers (`numeric_tol`, `exact_output`, `canonical_set`), `code_write`, two-stage hybrid grading, export/import |
| `sandbox` | Opt-in localhost-owner OCI preset runner (`mod.rs`, `presets.rs`, `harness.rs`), 6 compiled presets (`python`, `sql`, `c-gcc`, `rust`, `java-jdk`, `elixir`), stdin-tar injection, 128-bit nonce, zero bind mounts, zero host fallback |
| `visual`, `icons` | D2, PDF `crop`, pure-Rust `structure`, SVG validator, course SVG sanitizer (`icons::sanitize_course_svg`) |
| `pdf`, `digest`, `materials` | Native PDFium + Poppler/mutool fallback, text extraction, figure analysis, `crop`, material role rules and classification |
| `search` | Local BM25 retrieval index over digests and lessons (`GET /api/courses/:id/search`, `search` / `pages` + tutor `NEED:` retry) |
| `agent`, `jobs`, `tutor` | Embedded `agent/*.md` + `docs/formats.md` prompt assembly, CLI runners + `agent/http.rs` (`ureq` streaming), typed `ActivityDetail` streaming, fallback chains, `models-cache.json`, `LiveJobBuffer`, `CancelToken`, per-lesson tutor sessions (`ThreadStatus`) |
| `remote` | Single-owner paired devices (`devices.json`, `read`/`study` scopes), live `OsSnapshot` discovery, Tailscale-Serve HTTPS status |
| `app`, `api`, `server`, `cli` | `AppState` snapshot & locking, Axum routes (`chat.rs`, `tools_routes.rs`, `exam_extra_routes.rs`, etc.) + security/LAN gates + streaming `.carrel` packages + `rust-embed` static files, shared serve lifecycle (`server.rs`: locks, bind, recovery, router, `ServerHandle`), `clap` CLI |

## Key decisions

- **Rust/Axum backend, embedded Nuxt 4 SPA.** One standalone executable per OS
  built with Cargo from the selected UI, templates and format guide.
- **Native CLIs + 1 direct HTTP runner.** Learners use an existing agent CLI
  (Claude Code, Codex, OpenCode's free pool, Qwen, Aider, Goose, Crush, Amp,
  DeepSeek Harness, Hermes, Pi, Grok Build, Antigravity, Copilot, Cursor, Kiro,
  Cline, Kilo), or configure a direct
  OpenAI-compatible HTTP endpoint (`"http"` via `ureq`, e.g. Ollama, LM Studio,
  OpenRouter, Groq). When a job's AI runs out of usage or is signed out, the job
  runs again on the next AI of its tier's fallback chain
  (`docs/provider-fallbacks.md`).
- **Agents write files, then validate with the Carrel binary.** The prompt
  gives the agent the absolute path of the running executable. The agent runs
  `"<carrel>" validate "<course dir>"` and `"<carrel>" render <file>` and
  fixes what they report. After the agent exits, the backend validates again
  and fails the job if errors remain.
- **Structured output only for grading.** `exam.grade` returns JSON matching a
  schema; the backend applies it with the same rules as `exam.py grade`
  (awards 0, 0.5, 1; every rubric point present).
- **Lean visual engine (`docs/visual-engine.md`).** Managed/system **D2**, PDF
  **`crop`**, and pure-Rust **`structure`** compile `.d2` / `.fig.json`
  straight to semantic `.svg` files with adaptive `--diag-*` theme tokens and
  `data-*` interactivity attributes. Pre-existing rendered `.svg` files still
  display offline. Viewing never needs Java, Python, or LaTeX.
- **Lessons are Markdown, not HTML.** The UI renders them, which makes
  highlighting, threads, quizzes, theming and language switching possible.
- **Concepts link lessons and exams.** A concept id lives in the exam bank;
  lessons list the concepts they teach; the syllabus lists them per lesson.
  Creating a lesson also writes its exam variants.

## Learning loop

1. **Plan** (`course.plan`): read mission and materials (or find sources),
   write `syllabus.json`, `resources.md`, a first `glossary.json`.
2. **Learn** (`lesson.create`): one short lesson for the next planned item,
   tuned by records, exam progress and recent threads. It writes the lesson
   in the primary language, its diagrams, glossary entries, and two initial
   exam variants per concept. Generation targets a single worked example with
   a boundary case and 5–9 minutes including practice. See the [interactive
   comparison model](visual-engine.md#interactive-lesson-comparisons).
3. **Ask** (`thread.answer`): highlight text and ask, ask for another
   explanation, an example or a diagram. Answers stay attached to the lesson.
   Confusions become `misconceptions` in the bank and notes for the next lesson.
4. **Check**: inline quiz blocks during the lesson; "Test me" at the end
   makes a `kind: "lesson"` exam on the lesson's concepts.
5. **Exam**: timed, interleaved, format-rotating exams on due concepts;
   strict grading (`exam.grade`); relearn session right after.
6. **Adapt**: weak concepts on the course page link back to their lesson and
   offer a focused new lesson (`lesson.create` with `focus_concepts`) or new
   variants (`bank.extend`). Agents write learning records after plans,
   lessons and graded exams.

## Research basis

Carried over from `_exam/SPEC.md`:

| Finding | Source | Feature |
|---|---|---|
| Practice testing and spacing are the two high-utility techniques | Dunlosky et al. 2013 | Exams + spaced boxes |
| Mixed MCQ + recall tests beat restudy | Adesope et al. 2017 | Mixed formats |
| Identical repeats overstate learning; transfer is best across formats and to application | Pan & Rickard 2018 | Concept-level tracking, format rotation, level rises with mastery |
| MCQs help only with competitive distractors | Little, Bjork et al. 2012 | Distractors from misconceptions; pick-the-false + justify |
| High-confidence errors are corrected best | Butterfield & Metcalfe 2001 | Confidence on every answer, confident errors first |
| Successive relearning | Rawson & Dunlosky 2011, 2013 | Relearn mode |
| LLM grading is reliable on checklist rubrics | 2025-26 grading studies | Atomic rubrics, quoted evidence, contest |
| Retrieval during learning, worked examples, dual coding | Dunlosky 2013; Sweller; Mayer | Inline quizzes, worked exercises, diagrams beside text |

## Agent jobs

### Prompt assembly

`agent/common.md` + `agent/<type>.md`, with `{{placeholders}}` replaced,
then an `# Input` section. Instructions come first and everything that
changes from one job to the next comes last, so providers that cache prompt
prefixes reuse the instructions.

`common.md` has optional parts, `<!-- part:NAME -->` ... `<!-- /part -->`:
`formats` (file formats, `validate`, shell rules), `sources`, `writing`
(languages and style) and `diagrams`. `agent.JobParts` lists the parts each
job type gets; the rest of `common.md` (role, course, restricted rules,
final message) always goes in. `thread.answer` adds `diagrams` only for a
`diagram` thread or when the learner asks for a drawing.


| Placeholder | Value |
|---|---|
| `{{carrel}}` | absolute path of the running executable |
| `{{c4_style}}` | absolute path of the extracted `carrel-c4.iuml` PlantUML style |
| `{{library_dir}}`, `{{course_dir}}`, `{{study_dir}}` | absolute paths |
| `{{course_json}}` | contents of `course.json` |
| `{{languages}}`, `{{primary_language}}` | e.g. `fr, en` and `en` |
| `{{mode}}` | `materials` / `sources` / `mixed` |
| `{{restricted_rules}}` | contents of `agent/restricted.md` when the course is `restricted`, else empty |
| `{{formats_doc}}` | the job's sections of `docs/formats.md`, inlined from the binary (Go passes an extracted path instead) |
| `{{formats_spec}}` | the full `docs/formats.md` spec |
| `{{materials}}` | the course's materials list, when the job has one |
| `{{today}}` | `YYYY-MM-DD` (templates do not use it; the date is in the input) |
| `{{ui_lang}}` | learner's UI language |

The `# Input` section holds, in order: documents the backend already loaded
(`agent.Vars.Docs`, each quoted whole in a Markdown fence), the job params
as JSON, the job-specific context JSON (below) and today's date.

Context per job:

- `lesson.create`: the target syllabus entry, list of existing lessons with
  status, exam summary of the related concepts, last 5 records, open threads
  of the previous lesson.
- `thread.answer` (`src/jobs/handlers/tutor_input.rs`): lesson meta, the
  thread with all messages, and `earlier`: up to 8 other answered threads of
  the lesson, each clipped to its question and the first 240 characters of the
  answer. Documents: the mission, the course plan with this lesson marked, the
  lesson text in the thread's language, the digest pages the syllabus lists in
  the lesson's `sources`, and the pages that match the question. It runs
  without tools, so what is missing here is missing from the answer. The prompt
  ends by repeating what to answer and how short. A resumed tutor session
  (`thread.followup`) gets neither, since the session already holds them; a
  session lasts at most 8 questions.
- `exam.grade`: the v1 `pending` output for that attempt (items with prompt,
  options, key, rubric, model answer, sources, answer, contest), plus the
  scans folder if `needs_transcription`.
- others: `{}` (the agent reads files itself).

Any job may carry `params.attach: string[]` (paths relative to the course
folder, chosen by the learner in the UI). The backend appends an
"Attached files" section listing their absolute paths. Restricted courses
rely on it; other courses use it to point the agent at specific files.

`thread.answer` takes the agent's final message as the tutor reply. Every
other job takes it as `result.summary`.

Templates, schemas and `docs/formats.md` are read straight from the binary and
never touch disk.

The assembled prompt is passed on stdin, not argv (Windows argv limits).

### Providers

Claude Code:

```
claude -p --output-format stream-json --verbose
       --permission-mode acceptEdits
       --allowedTools "Read" "Write" "Edit" "Glob" "Grep" "WebSearch" "WebFetch"
                      "Bash(<carrel> *)" "Bash(java *)" "Bash(pdftotext *)"
       --setting-sources "" --strict-mcp-config [--settings <kept>]
       [--model <model>] [--json-schema <schema>]
```

cwd = course folder, `--add-dir <study dir>`. A background task
has nobody to approve a command, so one that no rule covers is refused. With
`settings.agent_commands` = `all` the list also gets a plain `"Bash"`, which
allows every command. Restricted courses never reach this point: they run no
AI jobs.

`--setting-sources ""` and `--strict-mcp-config` keep the learner's own
Claude Code setup (plugins, skills, hooks, MCP servers, CLAUDE.md files,
rules) out of Carrel tasks. Measured on a machine with a few plugins: about
74k prompt tokens for a one-line question with them, 2-6k without.
`--settings` passes on only the user settings that say how Claude reaches its
model (`env`, `apiKeyHelper`, cloud login keys, `model`), so a custom
provider keeps working. A one-call job adds `--tools ""` (no tools) instead of
`--add-dir`/`--allowedTools`, and tutor answers replace the system prompt
(`--system-prompt`).

Codex:

```
codex exec --json -C <course dir> --sandbox workspace-write --skip-git-repo-check
           [-m <model>] [--output-schema <file>] -
```

OpenCode:

```
opencode run [--standalone | --pure] --auto --format json [-m <model>] [-s <session>]
```

Direct HTTP (`"http"` via `src/agent/http.rs`): OpenAI-compatible
`POST /chat/completions` (`stream: true`, `stream_options: { include_usage: true }`)
for single-shot `no_tools` jobs and `POST /api/chat/turn`.

The adapter parses each provider's JSON event stream into `JobLogEntry`
(assistant text → `text`, tool calls → `tool` with a one-line summary such as
`Read 5-DistributedTransactions.pdf`). The final structured result comes from
the result event (Claude: `structured_output` / `result`; Codex:
`--output-last-message` file).

Cancellation kills the process tree. A job times out after 5 minutes (`no_tools`) or 30 minutes otherwise.

### Structured output for `exam.grade`

```json
{
  "answers": {"3": {"choice": 1, "text": "...", "confidence": "sure"}},
  "items": {"3": {"points": [{"id": "r1", "award": 1, "evidence": "...", "comment": "..."}],
                  "feedback": "...", "contest_resolution": "..."}},
  "misconceptions": [{"concept": "2pc-blocking", "text": "..."}],
  "summary": "two sentences for the learner"
}
```

The backend applies `answers` (paper transcription) and `items` exactly like
`exam.py apply_grades`, appends new `misconceptions` to the bank, recomputes
progress and emits `changed: exam`.

### One-call jobs and budgets

Jobs whose input the app can prepare run in one call without tools
(`agent.Spec.NoTools`): the app reads the files and puts them in the
prompt's input, so the job costs one request instead of one per file read.

| Job | What the app puts in the input | Budget |
|---|---|---|
| `thread.answer` | mission, course plan, lesson text, the digest pages of the lesson's syllabus `sources`, the best 3 pages for the question, `earlier` threads | 48,000 characters of lesson, 24 KB of source pages, 6 KB of question pages |
| `materials.classify` | `peek`: first page or first lines of up to 20 pending files | 500 B per file |
| `exam.grade` (typed, no contest) | the digest pages the items cite | 32 KB |

Paper exams (scans to read) and contested items keep their tools: a contest
may need the bank fixed. `lesson.translate`, `course.plan`, `lesson.create`,
`bank.*`, `reference.create` and `resources.find` stay agentic; for them
`carrel search` and `carrel pages` (below) replace Grep and Read of digests.

A tutor answer may ask for more instead of browsing (`agent/thread.answer.md`):

- `NEED: <words>` as the whole reply: the app searches the course and asks
  again with the best pages (14 KB), once per question;
- a ```` ```d2 ```` or ```` ```fig ```` block:
  saved under `lessons/<lesson>/diagrams/<thread>-<n>.*`, rendered via
  `src/visual` and replaced by a `diagram` block; a compile error gets one
  repair call;
- a last line `MISCONCEPTION <concept>: <text>`: removed from the answer and
  added to the exam bank.

`no_tools` is best-effort per CLI (Claude and the HTTP runner enforce it; others get the same prompt and the safest documented mode) - see [provider-fallbacks.md](provider-fallbacks.md).

### Search

`src/search.rs` is a local BM25 index over one course's study material, built
in memory and never written to disk (the B3 retrieval design in
`docs/archive/cost-and-context.md`). The index is cached in memory per course
by source fingerprint (size + mtime) and invalidated on course/lesson writes or
undo restores. It indexes digest pages and lessons, expands glossary terms
across languages, backs the `thread.answer` `NEED:` retry (page-only,
glossary-free, cited blocks up to 14 KB), and backs two CLI commands so agents
can fetch relevant pages without grepping the whole folder:

```
carrel-rs search "<course>" "<query>" [--k N] [--lessons]
carrel-rs pages "<course>" "<pdf>" <from>[-<to>]
```

`search` prints each hit as `<file> p. N (score)` (or `lesson <id> (<lang>)
"<heading>" (score)`), then about 300 characters of its text. `pages` prints
the digest sections of a page range as written.

- Documents: every `## p. N` section of `study/digest/**.md`, and every
  `## ` section of `study/lessons/<id>/lesson.<lang>.md`. Text before a
  lesson's first `## ` is indexed only when it says more than its `# ` title.
- Roles (from `study/materials.json`): `course` and `exercise` pages weigh
  1.0, `notes` 0.6, lessons 0.8. `work` and `ignore` files are never
  indexed.
- Terms: accents folded (é to e, œ to oe), stopwords dropped, light stemming
  (plurals, -tion, -ment, -ing, -ed, final e). Numbers and mixed tokens such as
  `2pc` or `b+tree` stay whole.
- Glossary: when a query contains a `glossary.json` term in one language, the
  same term in the other language joins the query at weight 0.5. The
  parenthetical acronym is left out of the match, so
  "validation à deux phases (2PC)" matches the query "validation à deux phases".
- Restricted courses are refused by both commands before any study file is read.

## Exam engine

Core scheduling uses **pure-Rust FSRS-5** (`src/exam/fsrs.rs`: `stability`,
`difficulty`, `reps`, `exam_date` cap; legacy `box` progress migrates cleanly
on read/recompute). Selection order prioritizes due items with confident errors
first, then new round-robin across topics, then weakest.

- `Text` resolution for every user-visible field; validation accepts both
  forms and checks that every language listed in `course.json` is present for
  banks of bilingual courses (warning, not error, for single-language text).
- `kind: "lesson"` targets the given `concepts`; `kind: "sprint"` (`closed_only`)
  selects rubric-free closed items for zero-token review.
- **Objective matchers** (`numeric_tol`, `exact_output`, `canonical_set`) grade
  offline with zero AI tokens alongside `code_trace` and `parsons`.
- **`code_write` + OCI preset sandboxes:** Focused coding questions edited in
  lazy CodeMirror 6 (`CodeEditor.vue`). When `settings.practical_runner_enabled`
  is `true` on localhost owner, `POST .../attempts/:aid/run` runs public
  `sample_tests` inside hardened ephemeral OCI containers (`src/sandbox/`), and
  submit executes hidden `tests` (0-token pure auto if no rubric, or hybrid
  passing `exec` output into `exam.grade`). Gracefully degrades to rubric
  grading when unavailable (`503 SANDBOX_UNAVAILABLE` on `/run`).
- `AttemptStatus` enum enforces allowlist secret stripping (`key`, `rubric`,
  `model_answer`, `explanation`, `solution_diagram`, `tests`, `matcher`).
- Default `lesson.create` prompt emits 2 diverse variants upfront (1 closed +
  1 applied) before lapse-triggered `bank.extend`.

## UI

- **Theme & Brand**: CSS custom properties (`tokens.css`) using a porcelain
  light (`#f7f8fa` canvas / `#ffffff` surface) and obsidian-zinc dark
  (`#09090b` / `#111113`) neutral system, plus `--diag-*` and `--code-*`
  tokens (see `.memory/design-system.md`). Both `AppSidebar.vue` and
  `AppHeader.vue` render the canonical `CarrelLogo` desk mark from
  `web/app/components/icons.ts` (matching `web/public/favicon.svg` and
  `src-tauri/icons/icon.png`).
- **Shell & Assistant**: Collapsible `AppSidebar.vue` (auto-hidden on focus
  views, with the navigation menu also available on these views at desktop widths).
  The collapsed state and course grid/list preference persist locally as
  `carrel.sidebar.collapsed` and `carrel.dashboard.view`. The library opens with
  a dashboard study prompt and filter/sort controls, lazy-mounted `CommandPalette.vue`
  (`mod+k`), and a compact static `Carrel Assistant` card opening lazy
  `AssistantPanel.vue` (`<=1200px` overlay; backed by `web/app/lib/actions.ts`
  17-tool registry, `proactiveContext.ts`, and streaming `POST /api/chat/turn`
  with `sessionStorage`-only history). The live transcript retains all turns. Browser
  storage retains the conversation with bounded tool previews and falls back
  to a smaller snapshot without reasoning or activity logs on quota pressure.
  Only the request copy is fitted to the [API budget](api.md). Resumable
  sessions send new messages. For oversized requests, Carrel drops historical
  tool exchanges, excerpts current tool data within the untrusted-data fence
  and shortens older replies before selecting recent exchanges. If a single
  request still cannot fit, the question stays visible with a send error.
  Approved actions feed their results back into the assistant automatically.
  Follow-ups wait in memory in FIFO order until the reply and any pending
  approvals finish. Stop or switching threads cancels pending sends. Each loop
  pauses after 16 provider rounds to avoid runaway calls. Press Up in an empty
  composer to recall your last message, or use the copy and edit controls.
  Chat scrolling stays local and pauses auto-follow while reading older turns.
  Layout uses `100dvh` and `overflow-x: clip`;
  `ToastHost.vue` keeps `error` toasts persistent (`duration: 0`) and
  auto-dismisses `ok`/`info` after `4500 ms`. Owner-only **Quit Carrel** is
  exposed via `useQuitApp.ts` in the `AppSidebar.vue` footer, the `<960px`
  `AppHeader.vue` menu (also available in focus mode), and `settings.vue`
  (`!onDevice()`). `SettingsNav.vue` tracks the visible section, moves focus
  on activation and respects reduced motion.
- **Analytics (`/analytics`)**: Two-tab `vccs` dashboard (`web/app/components/analytics/`,
  lazy route only) sharing `.v-charts-theme` tokens: **AI Usage** (`GET /api/analytics`
  with `group_by`, KPI deltas/`Sparkline`, stacked `BarChart`/`AreaChart` with
  cumulative toggle, `CalendarHeatmap`, `Tracker`, Cost vs Tokens `BarList`s,
  and breakdowns table) and **Learning** (`GET /api/learning-analytics`:
  due/overdue/R/S/streak KPIs, 30d review forecast, exam score trajectory with
  `10/20` target, study `CalendarHeatmap`, stability/difficulty histograms,
  confidence calibration, and weak-concept triage).
- **NotebookLM context export**: Owner-only single-file dump
  (`GET /api/courses/:id/export/notebook?format=txt|md`, UI in course header
  popover and course settings with `web/public/icons/notebooklm.svg`) tagging
  every section with provenance tiers (`TIER 1` sources/lessons/glossary,
  `TIER 1B` exam bank, `TIER 2` notes/records, `TIER 3` learner work/attempts/threads).
  Refuses restricted courses (`403`) and redacts `in_progress` attempts plus
  exam bank prompts/secrets while any attempt is in progress.
- **Typography**: Inter for controls and Source Serif 4 for headings and
  reading, with local WOFF2 Latin subsets in `web/public/fonts/` and system
  fallbacks. No runtime font service. The reading column stays centered
  until an anchored discussion needs the wide margin.
- **Language**: UI strings in `fr` and `en` (vue-i18n). Content language
  toggle per course (`FR`, `EN`, `FR | EN`).
- **Lesson reader**: container-aware `ResizeObserver` layout (`tocWide >= 980px`,
  `wide >= 1120px`, mobile TOC `UPopover`), selection toolbar, highlighted
  anchors with margin threads, quiz blocks with instant feedback, "Test me" and
  "Mark as done". [Quick practice](study-engagement.md) offers up to five
  valid questions from the displayed lesson language at a time. It uses
  the same quiz progress as the reader. Letter keys select labeled choices
  while a round has focus. A round starts with unanswered
  questions, then misses, then older successes. It never creates a graded
  attempt, marks the lesson done, or changes the FSRS schedule.
- **Study companion**: Butler is a badger in a tailcoat who does everything
  Carrel does for the learner: he reads, sorts, searches, writes, plans, marks
  and encourages. `ButlerSpot.vue` is the only way to place him. Give it an
  `act`, or a `job` type that `lib/butlerActs.ts` maps to one. Under about
  60 px use `bust` (head and shoulders). Its slot or `icon` shows when he is
  turned off (`settings.show_butler`, falling back to the browser preference
  `carrel.mascot.enabled`, on by default) or left out of the build.
  `ButlerNote.vue` adds a speech bubble and must never hold information found
  nowhere else. He appears in onboarding, the dashboard (doing the running
  task), empty states, quick practice, the task bar, the tasks drawer, the
  sidebar, the assistant and exam results. He stays out of a running exam.
- **Butler's motion** (`web/app/lib/rewards/butler/`): `acts.ts` gives joint
  targets over time, `rig.ts` chases them with springs, `figure.ts` (order),
  `trunk.ts` (coat, hips), `limbs.ts` (arms, legs), `hand.ts`, `head.ts`, `tools.ts` and `effects.ts` paint one frame,
  `sharp.ts` picks the canvas resolution, and `manners.ts` decides how he answers a click or a stroke. The website uses the
  same files. To add an act, extend `ButlerAct` and `ACTS`. Shapes are flat: one
  fill each, no outlines, no gradients, colors from `brush.ts`. He is rigged
  in 2.5D: joints and markings are points in space (`space.ts`), turned and then
  projected, so the coat, face and shoes foreshorten and he can twist or bow
  toward the learner. Never fake a turn by sliding shapes, and
  place whatever hangs from him through `Trunk` so it cannot come loose. Things
  he reads or writes face him; `pose.show` turns them round to the learner. A hand follows its forearm until it holds
  something; then `aim` in `tools.ts` turns it to fit, and the tool alone pops
  in, never the hand. `hand.ts` fills palm, fingers and thumb as one outline, and
  only short creases part the fingers. To close a hand around something, draw the
  whole hand, then the object, then its `front` part, whose thumb carries the ball
  of the palm; a thumb drawn alone looks severed. A sleeve painted over the chest starts on the blue cloth,
  or it looks cut off. The canvas follows browser zoom and pinch zoom, so check
  a change at 1000 px or more: small renders hide seams. The eyes move before the head, and ears, tuft,
  bow tie, tail and coat tails swing on after it. He stops offscreen and in
  hidden tabs. The small idle one repaints only to blink or for a habit. Reduced
  motion shows one key pose per act.
- **Butler's feelings**: every act is a short scene in which he notices, feels,
  then acts. After a mistake he first shares the disappointment and only then
  offers tea or encouragement; he never looks let down by the learner. `cheer`
  and `comfort` have several versions, played in turn. His eyes follow the
  pointer, he brightens when it comes close, a click makes him giggle or
  perform, stroking him earns hearts, and he dozes after 150 seconds without
  input, then wakes with a start and pretends he was not asleep.
- **Navigation motion**: Route changes replace content in place. Course and
  analytics panels use a 90 ms opacity change on the incoming panel alone,
  skipped with reduced motion. Exam and quick-practice questions swap without
  animation. Exam navigation moves focus and resets scroll after the new
  question mounts. Code questions can use a wider sheet immediately.
  The optional rewards feature draws Butler and plays [bundled audio](study-engagement.md#audio) with Web Audio. DailyGoal reads [saved activity](api.md) independently of the analytics dashboard.
- **Live agent activity**: Persistent wrapping `TaskQueueBar.vue`
  (`min-height: 36px; height: auto`) while jobs run
  plus upgraded `JobLog.vue` rendering typed `ActivityDetail` cards, collapsible
  thinking, inline failover notices, modified file badges, and `job.usage`.
- **Exam screens**: setup, runner with timer/confidence and lazy CodeMirror 6
  `CodeEditor.vue` + `ExecResultsPanel.vue`, paper mode with a printable
  question sheet (long course title plus short code, per-question answer
  areas) and camera/file scan upload on desktop and mobile
  (`ScanCamera.vue` falls back to the native camera input), review with
  marking scheme, relearn, contest, mastery dashboard.

## Packaging

- See [build variants](engineering-guide.md#build-variants) for Cargo features, matching Nuxt assets, filenames and version metadata.
- `carrel-rs` with no arguments serves the last library on `127.0.0.1:4517`.
- The Tauri desktop shell (`cargo run -p carrel-tauri`) starts the same server on
  an ephemeral loopback port and points the native window at it; set
  `CARREL_LIBRARY` to choose the library folder. Linux needs the WebKitGTK 4.1
  development packages to build the shell.
- Providers shown in Settings: every native CLI in `PROVIDER_IDS`
  (`claude`, `codex`, `opencode` with one-click install, plus `qwen`, `aider`,
  `goose`, `crush`, `amp`, `deepseek`, `hermes`, `pi`, `grok`, `antigravity`,
  `copilot`, `cursor`, `kiro`, `cline`, `kilo`) plus the direct `"http"`
  OpenAI-compatible runner.
  Managed tools: `d2` and Poppler. Optional OCI sandbox presets are pulled
  explicitly via Settings or `carrel-rs sandbox pull <preset>`.

## Migration from v1

`GDGE/exam/` moves to `GDGE/study/exam/`; `GDGE/study/course.json` and a
syllabus whose modules are the v1 topics are created. `_exam/` and the
`/exam` project skill are retired once Carrel covers them.
