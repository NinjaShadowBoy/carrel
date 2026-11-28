# Carrel design

Carrel is a local study app. It teaches a course in short lessons, tests it
with timed exams that a strict AI examiner grades, and re-tests weak concepts
on a spaced schedule. The AI work runs through the learner's own Claude Code
or Codex subscription, by calling their CLI in headless mode.

It replaces two earlier pieces: the `/teach` skill (lessons as loose HTML
files) and the v1 exam app in `_exam/` (Python server + static page). The v1
exam logic in `_exam/exam.py` and its spec `_exam/SPEC.md` are the reference
implementation for the exam engine.

## Goals

1. One app, no commands: create a course, plan it, generate lessons, ask
   questions inside a lesson, take exams, get them graded.
2. Works for any student: sciences, arts, law; with course files or none;
   self-learners; French, English or both.
3. Portable: one executable per OS, data as plain files in a folder.
4. Learning-science grounded (see "Research basis").

Non-goals for now: accounts, sync, multi-user, a hosted version, mobile app.

## C4 views

Sources in `docs/diagrams/` (PlantUML, rendered by Carrel's own renderer).

**Context.** The learner uses Carrel in their browser. Carrel reads course
files from disk, calls an AI CLI (Claude Code, Codex, Antigravity, OpenCode,
Kilo, Cursor, Copilot, Cline, or Kiro) under the learner's subscription or free
pool, and renders diagrams locally via its visual engine (pure-Rust Tier A
primitives, managed/system D2, native PDFium with Poppler/mutool fallback, and
lazy-loaded browser engines; Java + PlantUML remains an optional legacy
fallback). The AI CLI reaches the model provider and, for `sources` courses,
the web.

**Containers.**

| Container | Tech | Responsibility |
|---|---|---|
| Carrel binary | Rust (edition 2024) + Axum 0.8 + Tokio, single executable | HTTP API, SSE, job queue, exam engine, file store, Tier A visual renderers + native PDFium, structured `tracing` + JSONL diagnostics, CLI for agents, serves the embedded SPA |
| Web UI | Nuxt 4 (`ssr: false`, Pinia, `@nuxt/ui` v4, `@ui-sdk/vue`), embedded from `web/dist/` via `rust-embed` | All screens, semantic SVG hydration, lazy-loaded Tier B visual engines (`chem`, `chart`, `geo`, `wave`); talks only to the API |
| Library | Folder of plain files (`docs/formats.md`) | Course materials and all study data |
| Agent process | `claude -p`, `codex exec`, `opencode`, etc., spawned per job | Writes lessons, banks, answers, redraws, grades |
| External tools *(managed / optional)* | `d2`, `plantuml.jar` on a local JRE, Poppler/mutool fallback | Auto-installed into `<config>/tools/` on first use when needed |

**Components of the binary** (Rust modules under `src/`):

| Module | Role |
|---|---|
| `config`, `lock`, `schema`, `trash`, `fsutil`, `procutil`, `timeutil` | OS config dir + portable fallback, `.carrel.lock` / `.carrel-cfg.lock` advisory locks, `schema_version` backups, 15 s staged undo, path jail + fsync atomic writes, subprocess stdio + HTTP retries |
| `telemetry`, `analytics`, `doctor` | `tracing` + 500-entry ring buffer + rotating `logs/carrel.jsonl`, persistent `jobs/analytics.jsonl`, live `carrel-rs doctor` diagnostics |
| `library` | Course discovery, `course.json`, syllabus merge, lesson status, glossary, records, validation, exam-bank validation |
| `exam` | Timed/relearn/lesson/sprint exams, visual exams (`label_diagram`, `hotspot`), zero-token diagram drills, auto-grading, `apply_grades`, recompute, guest isolation (`bank_dir` vs `<config>/guests/<learner>/`), export/import |
| `visual`, `assets`, `icons` | Unified multi-domain diagram dispatcher: pure-Rust `plot`, `structure`, `crop`, `atlas` (embedded plates), `scene`, managed/system D2 + PlantUML, Tier B validators (`chem`, `chart`, `geo`, `wave`), multi-domain SVG assets |
| `pdf`, `digest`, `materials` | Native PDFium + Poppler/mutool fallback, text extraction, figure analysis, `crop`, material role rules and classification |
| `search` | Local BM25 retrieval index over digests and lessons (`search` / `pages` + tutor `NEED:` retry) |
| `agent`, `jobexec`, `tutor` | Embedded `agent/*.md` + `docs/formats.md` prompt assembly, provider CLIs, stream parsing, fallback chains, disk model cache (`models-cache.json`), bounded parallel worker pool, per-lesson tutor sessions |
| `remote` | Paired devices, invites, guests (`devices.json`), live `OsSnapshot` discovery, Tailscale status/serve/funnel CLI integration |
| `app`, `api`, `main` | `AppState` snapshot & locking, Axum routes + security/LAN gates + SSE hub + streaming uploads/packages + `rust-embed` static files, `clap` CLI |

## Key decisions

- **Rust/Axum backend, embedded Nuxt 4 SPA.** One standalone executable per OS
  built with Cargo and `rust-embed` (bundling local `web/dist`, `agent`,
  `docs`, `assets`, and `atlases`).
- **AI through the CLIs, not the API.** Learners use the subscription they
  already pay for and nothing is configured in Carrel. Claude Code is the
  default provider; Codex is the alternative. Both support headless runs with
  tool use and JSON-schema output (`claude -p --json-schema`,
  `codex exec --output-schema`). OpenCode and Kilo Code add free pools
  with no account; Antigravity, Cursor, GitHub Copilot, Cline, and Kiro use the
  learner's account. When a job's AI runs out of usage or is signed out, the job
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
- **Multi-domain visual engine (`docs/visual-engine.md`).** Pure-Rust Tier A
  engines (`plot`, `structure`, `crop`, `atlas`, `scene`) plus managed/system
  D2 compile `.d2` / `.fig.json` straight to semantic `.svg` files with
  adaptive `--diag-*` theme tokens and `data-*` interactivity attributes.
  Specialized Tier B engines (`chem`, `chart`, `geo`, `wave`) validate in Rust
  and render lazily in Vue with SVG snapshot caching. PlantUML (`.puml`) stays
  as an optional legacy fallback. Viewing never needs Java, Python, or LaTeX.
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
   in the primary language, its diagrams, glossary entries, and 3+ exam
   variants per concept.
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
| `{{library_dir}}`, `{{course_dir}}`, `{{study_dir}}` | absolute paths |
| `{{course_json}}` | contents of `course.json` |
| `{{languages}}`, `{{primary_language}}` | e.g. `fr, en` and `en` |
| `{{mode}}` | `materials` / `sources` / `mixed` |
| `{{restricted_rules}}` | contents of `agent/restricted.md` when the course is `restricted`, else empty |
| `{{formats_doc}}` | the job's sections of `docs/formats.md`, inlined from the binary (Go passes an extracted path instead) |
| `{{today}}` | `YYYY-MM-DD` (templates do not use it; the date is in the input) |
| `{{ui_lang}}` | learner's UI language |
| `{{c4_style}}` | absolute path of the extracted `carrel-c4.iuml` |

The `# Input` section holds, in order: documents the backend already loaded
(`agent.Vars.Docs`, each quoted whole in a Markdown fence), the job params
as JSON, the job-specific context JSON (below) and today's date.

Context per job:

- `lesson.create`: the target syllabus entry, list of existing lessons with
  status, exam summary of the related concepts, last 5 records, open threads
  of the previous lesson.
- `thread.answer`: lesson meta, the thread with all messages, the lesson file
  path for the thread's language, and `earlier`: up to 8 other answered
  threads of the lesson, each clipped to its question and the first 240
  characters of the answer. Documents: the lesson text and the digest pages
  the syllabus lists in the lesson's `sources` (up to 24 KB). The agent
  answers without reading them again. A resumed tutor session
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
never touch disk. The PlantUML styles (`assets/carrel-c4.iuml`,
`assets/carrel.iuml`) are extracted on first use to
`<config dir>/carrel/runtime/<version>/assets/`, which is also PlantUML's
include path, so `!include carrel-c4.iuml` works and `{{c4_style}}` can name
the file by absolute path.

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

cwd = course folder, `--add-dir <study dir>`. For restricted courses the list
drops `Glob`, `Grep` and `Bash(...)`, except `Bash(<carrel> *)`.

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

Cursor (`cursor-agent -p --output-format stream-json --force --trust
--workspace <course dir>`) and Cline (`cline --json --cwd <course dir>`)
take the prompt as an argument, so Carrel writes it to a file in the job's
temp folder and passes a one-line prompt that points to it. Kilo is an
OpenCode fork (`kilo run --format json --auto`, same event stream). Kiro
(`kiro-cli chat --no-interactive --trust-all-tools`) reads the prompt on
stdin and answers in plain text. Every run gets `PWD=<course dir>`: Kilo
takes its project folder from `PWD`, not from its working directory.

The adapter parses each provider's JSON event stream into `JobLogEntry`
(assistant text → `text`, tool calls → `tool` with a one-line summary such as
`Read 5-DistributedTransactions.pdf`). The final structured result comes from
the result event (Claude: `structured_output` / `result`; Codex:
`--output-last-message` file).

Cancellation kills the process tree. A job times out after 30 minutes.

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
| `thread.answer` | lesson text, the digest pages of the lesson's syllabus `sources`, the best search hits for the question, `earlier` threads | 24 KB of source pages, 10 KB of search hits |
| `materials.classify` | `peek`: first page or first lines of up to 20 pending files | 500 B per file |
| `exam.grade` (typed, no contest) | the digest pages the items cite | 32 KB |

Paper exams (scans to read) and contested items keep their tools: a contest
may need the bank fixed. `lesson.translate`, `course.plan`, `lesson.create`,
`bank.*`, `reference.create` and `resources.find` stay agentic; for them
`carrel search` and `carrel pages` (below) replace Grep and Read of digests.

A tutor answer may ask for more instead of browsing (`agent/thread.answer.md`):

- `NEED: <words>` as the whole reply: the app searches the course and asks
  again with the best pages (14 KB), once per question;
- a ```` ```d2 ````, ```` ```fig ```` or legacy ```` ```plantuml ```` block:
  saved under `lessons/<lesson>/diagrams/<thread>-<n>.*`, rendered via
  `internal/visual` and replaced by a `diagram` block; a compile error gets one
  repair call;
- a last line `MISCONCEPTION <concept>: <text>`: removed from the answer and
  added to the exam bank.

Codex and the other CLIs cannot turn their tools off; they get the same
prompt, which says the task has no tools.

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

Port `_exam/exam.py` faithfully: box scheduling (intervals 1, 2, 5, 12, 30,
60 days), selection order (due with confident errors first, new round-robin
across topics, then weakest), variant choice cost function, auto-grading per
format, status and score rules, validation rules. Add:

- `Text` resolution for every user-visible field; validation accepts both
  forms and checks that every language listed in `course.json` is present for
  banks of bilingual courses (warning, not error, for single-language text).
- `kind: "lesson"`: exactly the given `concepts`, variant chosen by the same
  cost function.
- Attempt `lang`.
- Go unit tests that mirror the v1 behaviour (scheduler, selection,
  auto-grade, apply grades, validate).

## UI

- **Theme**: CSS custom properties. Neutral paper and ink tokens for light and
  dark; `--primary` comes from the course colour and is adjusted for contrast
  in dark mode (`color-mix` with white or black, checked against the
  background). Theme follows the system unless set. The library home uses a
  neutral accent; inside a course everything takes the course colour.
- **Typography**: serif for reading (lessons, questions), sans for UI chrome.
  Reading column about 68ch.
- **Language**: UI strings in `fr` and `en` (vue-i18n). Content language
  toggle per course (`FR`, `EN`, `FR | EN` side by side for bilingual
  courses), remembered per course. Missing translation shows the other
  language with a "Translate" button that starts `lesson.translate`.
- **Lesson reader**: selection toolbar (Ask, Explain differently, Diagram,
  Example), highlighted anchors with margin threads (inline under the
  paragraph on narrow screens), quiz blocks with instant feedback, "Test me"
  and "Mark as done" at the end, a lesson-level question box.
- **Jobs**: a drawer showing running and recent jobs with live logs; toasts on
  completion; buttons that start jobs show their running state.
- **Exam screens**: port of the v1 app (setup, runner with timer and
  confidence, paper mode with print and scan upload, review with marking
  scheme, relearn, contest, dashboard with mastery, calibration, history).

## Packaging

- `scripts/build.ps1 [-SkipWeb] [-ForceWeb]` hashes `web/` inputs into
  `web/dist/.build-stamp`, runs `bun install --frozen-lockfile && bun run build`
  only when changed, compiles `cargo build --release` (GNU target), copies the
  binary to `dist/carrel-windows-amd64.exe`, and sets Windows Medium integrity
  level via `icacls` so browser launch and `%APPDATA%` writes work.
- `carrel-rs` with no arguments serves the last library (or shows the library
  picker) on `127.0.0.1`, port 4517 (falling back across `+1..=+20` then an
  ephemeral port if occupied by another process, or reusing the existing URL if
  the same Carrel library already answers), and opens the browser.
- Requirements shown in Settings, each with a fix-it hint: an AI CLI (OpenCode
  / Kilo Code can be installed in one click; Claude Code, Codex, Antigravity,
  Cursor, Copilot, Cline, and Kiro use the learner's account). Managed tools
  (`d2`, `plantuml.jar`, Poppler) auto-install on first use or from Settings.

## Migration from v1

`GDGE/exam/` moves to `GDGE/study/exam/`; `GDGE/study/course.json` and a
syllabus whose modules are the v1 topics are created. `_exam/` and the
`/exam` project skill are retired once Carrel covers them.
