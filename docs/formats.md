# On-disk formats

Carrel stores everything as plain files so a library can be copied, synced,
versioned or zipped. The backend is the only writer of `attempts/`,
`progress.json` and `threads.json`. Agents write lessons, banks, glossary,
syllabus, records and diagrams, then run `carrel validate`.

## Shared types

```ts
type Lang = "fr" | "en";
// A user-visible string. A plain string is in the course's primary language.
type Text = string | Partial<Record<Lang, string>>;
type ISO = string; // RFC 3339 with offset, e.g. "2026-11-14T13:02:47+01:00"
```

Resolving a `Text` for language `L`: if string, return it; else `t[L]`, else
`t[primary_language]`, else the first value. The UI marks text shown in a
fallback language with a small language tag.

### Schema version & compatibility

Persisted JSON files written by Carrel (`config.json`, `devices.json`,
`jobs/store.json`, `study/course.json`, `study/syllabus.json`,
`study/glossary.json`, `study/skipped.json`, `study/lessons/<id>/lesson.json`,
`study/digest/index.json`, `study/exam/attempts/<id>.json`) carry an optional
integer `"schema_version": 1`:

- **Absent (`0`)**: legacy/Go-compatible file. Read transparently; when Carrel
  writes or migrates it, a timestamped backup is saved under
  `<dir>/.carrel-backups/` before stamping `"schema_version": 1`.
- **Current (`1`)**: read and written normally.
- **Newer (`> 1`)**: rejected with `409 SCHEMA_TOO_NEW` and left untouched on
  disk so an older binary never corrupts newer data.
- **Corrupt JSON**: backed up to `<dir>/.carrel-backups/<name>.corrupt-<ts>.bak`
  and recovered cleanly without panicking.

### External quota snapshots

With the `quotas` feature, `CARREL_QUOTA_FILE` may point to an absolute path
to a regular JSON file up to 64 KiB. An external tool owns and updates it.
Carrel only reads it. Use [registered CLI IDs](provider-fallbacks.md) as keys.

```json
{"cursor":[{"id":"monthly","name":"Pro","remaining_percent":72,"observed_at":1797811200,"resets_at":1798761600}]}
```

Each window requires a unique nonblank `id` (up to 80 bytes), a percentage
from 0 to 100 and a positive observation time no later than now. Optional
fields are `name` (up to 120 bytes), positive integer `duration_minutes` and
`resets_at` after observation. Times are integer Unix seconds. Replace sample
times with the provider's timestamps. Expired windows disappear. Omit
unsupported windows instead of estimating from token counts.

### Runtime state & safety files

Carrel keeps transient crash-safety state in hidden dotfiles that are excluded
from course scans and `.carrel` exports:

- `<library>/.carrel.lock` + `<library>/.carrel.instance.json`: OS advisory
  single-instance lock held while a library is open, plus `{pid, port, url, version, started}`
  metadata so a second launch redirects to the running instance.
- `<config>/.carrel-cfg.lock`: non-blocking OS advisory lock protecting shared
  `<config>` startup cleanup when multiple Carrel instances open different
  libraries simultaneously.
- `<dir>/.carrel-backups/`: automatic pre-migration, pre-delete snapshot, and corrupt-file backups (replacing the removed `.carrel-staged/` 15 s staged undo dir).
- `<config>/jobs/store.json`: persisted background job history (`schema_version: 1`,
  capped at 500 finished jobs plus active jobs; live activity deltas stay in memory
  in `LiveJobBuffer` and terminal logs cap at 250 entries / 2 KiB previews on flush).
  Any job still `queued` or `running` on restart is marked `failed` with `"app restarted"`.
- `<config>/models-cache.json`: disk-persisted provider model catalog (`opencode`) keyed by
  provider id and binary fingerprint (size + mtime), refreshed automatically
  when a CLI binary changes.

### Timestamps

Carrel stamps the files it writes with `created` and `updated` RFC 3339 UTC
strings (`timeutil::now_iso`). All timestamp fields are
optional on read: files written before this convention stay valid, and a
missing `created` is set on the next write while an existing one is preserved.

| Artifact | Fields |
|---|---|
| `study/course.json` | `created`, `updated` |
| `study/syllabus.json` | `created`, `updated`; each lesson `created` |
| `study/glossary.json` | `created`, `updated`; each term `created`, `updated` |
| `study/skipped.json` | `updated` |
| `study/lessons/<id>/lesson.json` | `created`, `updated`, `generated_by` |
| `study/exam/bank.json` | `created`, `updated`; each concept and variant `created`, `updated` |
| `study/lessons/<id>/diagrams/<name>.variants.json` | root `updated`; each variant `created` |
| `<config>/config.json` | `updated` |
| `share/syllabus-entry.json`, `share/glossary-part.json`, `share/bank-part.json` | `exported` |

Carrel-written Markdown (`mission.md`, `notes.md`, `resources.md`,
`records/*.md`, `digest/*.md`) ends with a hidden HTML comment holding
`carrel:created=... updated=...`; generated `.svg` files contain a hidden
`carrel:generated=...` comment just before `</svg>`. Do not remove those
comments: the backend refreshes the footer in place instead of duplicating it.

## Library

A library is any folder. Each direct subfolder that contains
`study/course.json` is a course. The folder name is the course id (it may
contain spaces; URLs encode it).

```
<library>/
  carrel.json                    optional library settings
  <Course>/                      course materials live here, untouched by Carrel
    study/
      course.json
      mission.md
      resources.md
      notes.md
      glossary.json
      syllabus.json
      records/0001-<slug>.md
      lessons/<lesson-id>/
        lesson.json
        lesson.en.md | lesson.fr.md   (one or both)
        diagrams/<name>.{d2|fig.json|puml} + <name>.svg
        diagrams/<name>.variants.json (optional redraw versions)
        diagrams/assets/<pack>-<slug>.svg
        threads.json             backend-owned
        progress.json            backend-owned
      reference/<slug>.<lang>.md
      digest/<path of a course PDF>.md   one-time transcription (agent)
      digest/index.json        backend-owned: sha256 and pages per PDF
      materials.json           backend-owned: file roles and what is new
      exam/
        bank.json
        diagrams/<name>.{d2|fig.json|puml} + <name>.svg
        progress.json            backend-owned, derived from attempts
        attempts/<id>.json       backend-owned
        scans/<attempt-id>/*     uploaded photos
      scenarios/<id>/            optional multi-file interview workspaces
        scenario.json            public manifest (preset, mode, stages, preview)
        ticket.md | ticket.<lang>.md
        repo/                    baseline starter repository
        public_tests/            learner-visible tests
        attachments/             optional public attachments
        private/                 never mounted, materialized, or served
          hidden_tests/
          oracle.patch
          grading.json
          solution_notes.md
```

### `carrel.json` (library root, optional)

```json
{ "restricted_folders": [] }
```

A course whose folder is listed is created with `restricted: true`.

### `course.json`

```json
{
  "title": "Gestion de données à grande échelle",
  "short": "GDGE",
  "color": "#2E6BD6",
  "languages": ["fr", "en"],
  "primary_language": "en",
  "mode": "materials",
  "materials": ["*.pdf"],
  "restricted": false,
  "level": "Master 1 engineering student",
  "exam_date": "2027-01-20",
  "created": "2026-11-14T12:00:00Z",
  "updated": "2026-11-14T12:00:00Z"
}
```

- `languages`: content languages. `["fr"]`, `["en"]` or both (bilingual).
- `primary_language`: the language lessons are written in first.
- `mode`:
  - `materials`: course files exist; they are the source of truth.
  - `sources`: no files; the agent finds official documentation and
    high-trust sources and lists them in `resources.md`.
  - `mixed`: course files first, outside sources to fill gaps.
- `materials`: globs relative to the course folder. Empty means "everything
  except `study/` and build or dependency folders".
- `restricted: true`: agents may only read files the learner attaches to a
  request. The backend never passes `Glob`, `Grep` or `Bash` to such jobs.

### `mission.md`

Free Markdown with these headings: `## Why`, `## Goal`, `## Constraints`
(deadline, exam format, time per week), `## Level`.

### `glossary.json`

```json
{ "terms": [
  { "id": "2pc", "term": {"fr": "validation à deux phases", "en": "two-phase commit"},
    "definition": {"fr": "...", "en": "..."}, "lessons": ["0004-two-phase-commit"],
    "source": "GDGE/5-DistributedTransactions.pdf p.24",
    "created": "2026-11-14T12:00:00Z", "updated": "2026-11-14T12:00:00Z" } ],
  "created": "2026-11-14T12:00:00Z", "updated": "2026-11-14T12:00:00Z" }
```

### `syllabus.json`

The plan of the course. Lessons appear here before they exist on disk.

```json
{
  "created": "2026-11-14T12:00:00Z", "updated": "2026-11-14T12:00:00Z",
  "modules": [
    { "id": "tx", "title": {"en": "Distributed transactions", "fr": "Transactions distribuées"},
      "lessons": [
        { "id": "0004-two-phase-commit",
          "created": "2026-11-14T12:00:00Z",
          "title": {"en": "Two-phase commit", "fr": "Validation à deux phases"},
          "summary": {"en": "...", "fr": "..."},
          "concepts": ["two-phase-commit", "2pc-blocking"],
          "sources": ["GDGE/5-DistributedTransactions.pdf p.24-27"] } ] } ]
}
```

Lesson status is not stored here. It is derived: `planned` (no folder),
`ready` (folder with at least one `lesson.<lang>.md`), `reading` or `done`
(from the lesson's `progress.json`). Module ids are also the exam bank's
topic ids.

### `skipped.json` (app-owned)

Lessons the learner chose to skip: Carrel does not write them as the next
lesson, and the syllabus shows them with `"skipped": true`. A placement test
on the module checks those concepts instead. Agents do not edit this file.

```json
{ "lessons": ["0005-three-phase-commit", "0006-semantic-caching"],
  "updated": "2026-11-14T12:00:00Z" }
```

### `records/NNNN-<slug>.md`

Learning records, as in the teach skill: short notes of what the learner now
knows, what they struggle with, and decisions that change the plan.

```markdown
# 0003 Confuses blocking with independent recovery
Date: 2026-11-20 · Source: exam 20261120-1802-ab12

Context, observation, consequence for the next lessons.
```

### `materials.json` (backend-owned)

The course files and the role of each, so agents know what lessons are
built on. Course material arrives week by week: the app rescans every
course each minute and when a course is opened.

```json
{ "version": 1,
  "rules": [
    {"path": "TD/", "role": "exercise", "by": "ai", "why": "TP subjects"},
    {"path": "tp2-rendu/", "role": "work", "by": "learner"} ],
  "files": {
    "4-QueryCaching.pdf": {"size": 812345, "mtime": "...", "first_seen": "...", "planned": true} },
  "scanned": "..." }
```

- Roles: `course` (lecture material, the source of truth), `exercise`
  (subjects, starter code, corrections, past exams), `notes` (the learner's
  notes: hints, never a source against course files), `work` (the learner's
  answers, code, reports: never a source), `ignore` (generated files, logs,
  drafts: never read).
- A rule names a file, or a folder with a trailing `/` (everything below).
  The most specific path wins; on the same path `learner` beats `ai`. Files
  no rule covers get a role guessed from their name (`by: "auto"`).
- New files are sorted by a `materials.classify` job (fast model), then
  the `course`, `exercise` and `notes` PDFs are digested. Restricted courses
  keep guessed roles: no AI reads their files.
- `planned`: the file existed when the syllabus was last planned. New
  `course` and `exercise` files are offered to "Update the plan"
  (`course.plan` with `{"update": true}`), which extends the syllabus without
  touching written lessons.
- `course.json` `materials` globs, when set, limit which files are tracked.
- Older Go-era files may carry explicit JSON `null` for `rules`, `files`, or
  `scanned`; `MaterialsState` deserializes `null` as empty via
  `fsutil::null_default`.

### `digest/<file>.md`

A faithful per-page transcription of one course PDF, written once by a
`materials.digest` job so other jobs read text instead of PDF pages. The
backend reads each page's text layer itself (PDFium, no AI), drops lines
repeated on at least half of the pages (running headers, footers, page
numbers) and writes the digest at once. Pages with a figure of their own or
without a text layer are then rendered as images for a vision model (fast
tier), which adds the `> Figure:` lines and, for scans, the text. Digests
written before this change by an AI alone keep Markdown titles and bullets;
local ones hold the plain text lines. `digest/5-Tx.pdf.md` transcribes
`5-Tx.pdf`:

```markdown
# 5-Tx.pdf

## p. 24

### Commit protocols
- text exactly as on the slide, in its language

> Figure: one to three sentences, precise enough to redraw it.
```

Every page N of the PDF has a `## p. N` heading (the backend checks it). A
page without a text layer reads `(no text layer)` until the vision model
has read it.
`digest/index.json` records the PDF's SHA-256, size, page count, `model`
(`local`, or `local + <model>` once figures are described) and
`figures_pending`: pages still waiting for the vision model (a job reads at
most 12 page images and queues the next batch). A PDF whose hash changed is
digested again. Jobs that read course files widely
(plan, lesson, bank, reference) wait for missing digests. Restricted courses
are never digested. Citations always point at the PDF page, not the digest.

## Lessons

### `lesson.json`

```json
{
  "id": "0004-two-phase-commit",
  "module": "tx",
  "title": {"en": "Two-phase commit", "fr": "Validation à deux phases"},
  "concepts": ["two-phase-commit", "2pc-blocking"],
  "minutes": 15,
  "primary_source": {"title": "Özsu & Valduriez, ch. 10", "url": "source:5-DistributedTransactions.pdf#page=24"},
  "created": "2026-11-14T12:00:00Z",
  "updated": "2026-11-14T12:00:00Z",
  "generated_by": {"provider": "claude", "model": "opus"}
}
```

### `lesson.<lang>.md` (Carrel Markdown)

GitHub-flavoured Markdown plus:

1. **Math**: `$inline$` and `$$display$$` (KaTeX).
2. **Alerts**: `> [!NOTE]`, `> [!TIP]`, `> [!WARNING]`, `> [!EXAM]` (what the
   exam asks about this), `> [!SOURCE]` (where to read more).
3. **Source links**: `[slide 24](source:5-DistributedTransactions.pdf#page=24)`.
   `source:` paths are relative to the course folder. The UI opens them through
   `GET /api/courses/:id/file`.
4. **Diagram blocks**, rendered from `diagrams/<name>.svg`:

   ````markdown
   ```diagram
   {"src": "c4-container", "caption": "Containers of a distributed DBMS", "kind": "c4-container"}
   ```
   ````

   `kind`: `d2`, `puml`, `timeline`, `pyramid`, `stack`, `strata`, `crop`,
   `atlas`, `plot`, `scene`, `chem`, `chart`, `geo`, `wave`, plus the
   existing D2/UML diagram kinds (`c4-context`, `c4-container`, `c4-component`,
   `sequence`, `activity`, `state`, `class`, `mindmap`, `other`). `caption` may
   be a plain string or a `Text`. Optional `mask: string[]` hides listed
   `data-label-id`s initially.

5. **Quiz blocks**, inline retrieval practice:

   ````markdown
   ```quiz
   {"id": "q1", "concept": "2pc-blocking", "format": "mcq",
    "prompt": "...", "options": ["...", "..."], "key": 1,
    "explanation": "..."}
   ```
   ````

   Formats: `mcq`, `multi`, `truefalse` (key is boolean), `short` (no key;
   `model_answer` instead, the learner reveals it and rates themself, or asks
   the AI to check). Every quiz has `explanation` or `model_answer`.

   Additional automatically scored lesson formats (examples omit common fields):
   - `order` uses 2–8 scrambled text `options`. The `key` lists every zero-based
     index once, in correct order, e.g. `"options":["send","build"],"key":[1,0]`.
   - `match` adds one `terms` entry per option. The permutation maps term
     position to option index, e.g. `"terms":["FIFO","LIFO"],"options":["stack","queue"],"key":[1,0]`.
   - `estimate` uses safe integers `min < max`, an in-range integer `key` and
     optional integer `tolerance` from zero (default) to less than the range.
     Accept an absolute error at most that tolerance. Put units in the prompt.
   Save the submitted index array or integer in the existing quiz answer field.
   Prompts, options and explanations support Markdown, fenced code, tables and
   KaTeX. Escape backslashes and newlines in JSON. Put citations in explanations.

6. **3D system diagrams** use an `alera` fence in lesson Markdown. Its content
   is the diagram itself, PlantUML (component, deployment, use case, C4,
   sequence) or Mermaid (`flowchart`, C4, `architecture-beta`,
   `sequenceDiagram`). Class, state and activity diagrams have no 3D view. Use 4
   to 15 elements with clear names ("Redis cache", "Order service"), which pick
   the 3D models, and a few words on each arrow. Optional comment lines:
   `' @flow Name: a -> b -> c` adds a walkthrough (short names, joined by
   arrows), `' @info a Text` explains an element on click, `' @model a gateway`
   forces a model, `' @layout tree` (or `radial`, `free`) changes the arrangement.
   In Mermaid they start with `%%`.

   ````markdown
   ```alera
   @startuml
   title Signing in
   actor "User" as user
   participant "Web app" as web
   database "User database" as db
   user -> web : Types the password
   web -> db : Finds the user
   db --> web : User found
   web --> user : Welcome page
   @enduml
   ```
   ````

7. **Anatomy figures** use an `anatomy` fence holding JSON: a mechanism shown as
   solid objects on one floor that the reader steps through. The objects are the
   lesson's own things, never generic channels.
   - `title`, and `unit` when something is counted.
   - `parts` (2 to 8): `id`, `label`, `kind` (`stack`, `queue`, `tank`, `disk`,
     `server`, `chip`, `block`), optional `at: [column, row]` (0 to 7) and `max`
     (full level of a tank; default: the largest value of any step). `stack` and
     `queue` hold whole numbers from 0 to 12.
   - `links` (up to 14, optional): `id`, `from`, `to`, `label`.
   - `steps` (2 to 12): `label`, `detail` (Markdown), and what changes: `values`
     by part id (parts left out keep theirs), `states` by part id (`focus`, `ok`,
     `warn`, `danger`, `off`; they last one step), `flow` (ids of active links).
   - `legend` (optional) says what each state means here.

   Example: `carrel visual guide anatomy`. `carrel validate` checks ids, places
   and values, and rejects a step that shows nothing new. Blocks of the first
   version (`channels` with one value each) are still drawn.

8. **Lesson end**: the last section is `## Check yourself` with 2 to 4 quiz
   blocks, then `## Next` with one sentence and the primary source.

Quiz ids are unique within a lesson and identical across language files, so
progress is shared between languages.

### `threads.json` (backend-owned)

Learner questions and highlights on a lesson.

```json
{ "threads": [ {
  "id": "t-20261114-1305-3f2a",
  "kind": "ask",
  "lang": "en",
  "anchor": {"quote": "the coordinator fails", "prefix": "If ", "suffix": " after"},
  "status": "answered",
  "messages": [
    {"role": "learner", "text": "Why can't the participants just abort?", "at": "..."},
    {"role": "tutor", "text": "Markdown answer, may contain a diagram block", "at": "...", "job": "j-..."}
  ],
  "created": "..."
} ] }
```

- `kind`: `ask` (free question), `explain` ("I don't get this": explain
  differently), `diagram` (draw it), `example` (give a concrete example).
- `anchor`: null for a question about the whole lesson.
- `status`: `pending`, `answered`, `error`.
- Diagrams drawn for a thread are saved in the lesson's `diagrams/` folder as
  `<thread-id>-<n>.{d2|fig.json|puml}` + `.svg` and referenced from the message
  with a `diagram` block.

### `progress.json` (backend-owned)

```json
{ "status": "done", "opened": "...", "completed": "...",
  "quiz": {"q1": {"answer": 1, "correct": true, "at": "..."}} }
```

Quiz entries may include `prior_days`, a sorted array of distinct earlier UTC answer dates (`YYYY-MM-DD`). A retry keeps the latest answer and timestamp and retains earlier dates only. The optional field is shared across builds, including those without rewards. Switching masks requires no migration. Partial settings updates preserve other keys, including `daily_goal` (default 3) and `study_sounds` (default off) in `<config>/config.json`.

## Exam

`exam/bank.json`, `exam/attempts/*.json` and `exam/progress.json` keep the
format of the v1 exam app (see `docs/design.md`, section "Exam engine") with
these changes:

- Every user-visible bank field (`title`, `prompt`, `options[]`,
  `model_answer`, rubric `point`, topic `title`) is a `Text`.
- Topics are the syllabus modules: a bank topic id equals a module id.
- `bank.json` carries root `created`/`updated`; each concept and each variant
  may carry its own `created`/`updated` (all optional on read).
- A concept may list `lessons: ["0004-two-phase-commit"]`.
- An attempt has `lang: "fr" | "en" | "both"` (display language chosen at
  creation) and `kind: "exam" | "relearn" | "lesson" | "sprint"`.
- An attempt item may have `grading.status: "error"` with `grading.error`.
- Exam variants may attach optional `diagram` (visual stimulus) and
  `solution_diagram` (shown on review; stripped while `in_progress`) objects
  (`{src, caption?, mask?, highlight?}`), referencing either
  `exam/diagrams/<name>` (stored in `study/exam/diagrams/`) or
  `lesson:<lesson-id>/<name>`.
- `label_diagram` is an auto-gradable level-1 format that masks `diagram.mask`
  label IDs as numbered pins `1..k` and matches each pin against `options`
  using `key: number[]` (indices into `options`).
- `hotspot` is an auto-gradable level-1 click-the-region format that uses
  `diagram` (typically with `mask: ["*"]` to hide all labels), `targets:
  string[]` (candidate `data-region` IDs, also rendered as lettered markers
  `A..Z` on paper exams), and `key: string` (the target region ID). See
  [visual-engine.md](visual-engine.md) for full schemas.
- `code_trace` is a zero-token closed format: `code` is the snippet to trace,
  `language` is optional, `match` is `""`/`trimmed` (default), `exact`,
  `collapsed` or `case_insensitive`, and `key` is one accepted trace string or
  an array of them. Carrel normalizes CRLF and compares the typed answer (from
  `choice`, or `text` as fallback) to each accepted key. `options` are unused;
  `choice_points` is required and `rubric` stays empty.
- `parsons` is a zero-token closed ordering format: `options` are the lines
  (at least 2), and `key` is an ordered array of option indices, or, with
  `"indent": true`, `{line, indent}` objects (`indent` in `0..6`). Indices are
  unique and may omit distractors; extra learner lines are penalized.
- A sprint attempt (`"kind": "sprint"`, or `"closed_only": true` when creating
  an attempt) selects only concepts with a rubric-free closed variant, applies
  the same due → new → later ordering as an exam, and defaults to 5 items in 5
  minutes. AutoGrade finishes every item with no AI tokens;
  `Summary.closed_concepts` reports how many concepts qualify.
- **FSRS-5 spaced repetition (`exam/progress.json`):** `Store::recompute` uses
  pure-Rust FSRS-5 (`src/exam/fsrs.rs`) storing `stability` (days), `difficulty`
  (`1.0..=10.0`), and `reps` alongside legacy `box` / `interval` / `lapses` /
  `due`. Existing progress files without FSRS fields migrate transparently from
  `box` on read/recompute. When `course.exam_date` is set, intervals are capped
  to remain due before the exam date.
- **Objective matchers (`matcher` on question variants):** Optional tagged union
  `Matcher` (`src/exam/types.rs`) graded offline with zero AI tokens (stripped
  from `public_attempt()` while `in_progress`):
  - `{"kind": "numeric_tol", "expected": number, "abs_tol"?: number, "rel_tol"?: number}`
  - `{"kind": "exact_output", "expected": string, "normalize"?: ...}`
  - `{"kind": "canonical_set", "expected": string[], "case_sensitive"?: boolean}`
- **`code_write` format:** Focused single-file practical coding question variant
  edited in lazy CodeMirror 6 (`CodeEditor.vue`):
  - `language`: language pack id (e.g. `"python"`, `"c"`, `"cpp"`, `"rust"`, `"java"`, `"sql"`, `"elixir"`, `"javascript"`).
  - `filename`: target source filename inside the ephemeral container `/work/`.
  - `starter_code`: initial buffer content (ignored as unanswered if unmodified).
  - `env` *(optional)*: compiled OCI preset ID only (14 presets across 11 unique images — Tier 1: `"python"`, `"sql"`, `"c-gcc"`, `"rust"`, `"java-jdk"`, `"elixir"`, `"cpp"`, `"javascript"`, `"typescript"`, `"go"`, `"bash"`; Tier 2: `"php"`, `"ruby"`, `"csharp"`; `"sql-postgres"` is deferred). Unknown presets fail bank validation.
  - `sample_tests` *(optional)*: public test cases runnable during `in_progress` via `POST /api/courses/:id/exam/attempts/:aid/run` when `settings.practical_runner_enabled` is `true` on localhost owner.
  - `tests` *(optional, stripped while `in_progress`)*: hidden test cases executed post-submit into `item.auto` + `item.exec` (0-token pure auto if `rubric` is empty, or hybrid passing real `exec` output into `exam.grade` if `rubric` is present).
  - `oracle` *(optional, stripped while `in_progress`)*: standalone executable reference implementation used to verify solvability against both `sample_tests` and `tests` inside the OCI sandbox (post-generation during `bank.build`/`bank.extend` when `practical_runner_enabled` is `true`, degrading gracefully to `skipped` when the runtime/image is unavailable). Bank validation warns when `env` + tests are present without `oracle`.
  - `rubric`, `model_answer`, `choice_points`: standard grading fields. `public_attempt()` sets `has_text: has_rubric || format == "code_write"`.

### Scenarios (`study/scenarios/<id>/`)

Approach F hybrid interview coding/debugging workspaces live under `<course>/study/scenarios/<id>/` (`src/scenario/` + `src/workspace/`). Carrel bundles zero VS Code/sshd; instead, learners edit a materialized host workspace outside the library and run an optional loopback-only dev-server container plus clean-room stdin-tar grading:

- **`scenario.json` (`ScenarioMeta`):** public manifest with `id`, `title` (`Biling`: string or `{"en": ..., "fr": ...}`), `preset` (one of the 14 compiled OCI presets), `mode` (`"debug" | "feature" | "refactor"`), `time_limit_min`, optional `preview` (`{command, port, health_path?, startup_timeout_secs?, dev_url_path?}`), `stages[]`, `difficulty`, `tags[]`, optional `dep_volume_path`, and `allow_network_for_setup`.
- **Public tree (materialized to `<config_dir>/carrel-workspaces/<session_id>/`):** `ticket.md` / `ticket.<lang>.md`, `repo/`, `public_tests/`, and `attachments/`.
- **`private/` (never mounted, materialized, or served to the learner):**
  - `hidden_tests/`: private test suite executed during clean-room grading.
  - `oracle.patch`: unified diff validated and applied by the pure-Rust patcher (`src/scenario/patch.rs`), which rejects absolute paths, `..`/backslash traversal, binary diffs, symlink/submodule modes (`120000`/`160000`), and case-insensitive edits to `public_tests/`, `hidden_tests/`, or `private/`.
  - `grading.json` (`GradingSpec`): `fail_to_pass` / `pass_to_pass` test IDs and rubric criteria.
  - `solution_notes.md`: author explanation/reference notes.
- **Load & snapshot guards:** IDs pass `fsutil::valid_name` + `safe_join`; all symlinks are rejected via `symlink_metadata`; forbidden directories (`.git`, `node_modules`, `target`, `.venv`) are rejected on load; total scenario size is capped at `10 MiB` (`MAX_SCENARIO_BYTES`). Tar snapshots (`src/workspace/snapshot.rs`, deterministic headers via `tar`) also exclude `__pycache__` and `private/` (and optionally `public_tests/`), with a `64 KiB` cap on compact diff summaries.
- **Two-phase oracle gate (`ScenarioOracleReport`):** Phase 1 (`Baseline`) runs `repo/ + public_tests/ + private/hidden_tests/` and requires every `fail_to_pass` test to fail and every `pass_to_pass` test to pass; Phase 2 (`Oracle`) applies `private/oracle.patch` and requires 100% pass (plus optional preview healthcheck).
- **Attempt secret stripping:** `SECRET_FIELDS` in `src/exam/types.rs` strips `key`, `rubric`, `model_answer`, `oracle`, `explanation`, `solution_diagram`, `tests`, `matcher`, `oracle_patch`, `hidden_tests`, `solution_notes`, and `grading` while an attempt is not finished.

## Diagrams

Carrel supports Tier A (backend-rendered) and Tier B (browser-rendered) visual primitives
(see [visual-engine.md](visual-engine.md) for full schemas and tokens):

- **`puml`** (`<name>.puml`): PlantUML, the default for UML, C4, ER, networks,
  mindmaps, WBS, Gantt and JSON, in Carrel's own style.
- **`d2`** (`<name>.d2`, optional `<name>.labels.json`): D2 in sketch mode, for
  concepts, pathways, grids and animated steps PlantUML has no diagram for.
- **`plot`** (`<name>.fig.json`): pure-Rust analytical curves, equilibria and
  shaded regions.
- **`structure`** (`<name>.fig.json`): `timeline`, `pyramid`, `stack` and
  `strata` (with USGS rock patterns).
- **`crop`** (`<name>.fig.json` + `<name>.crop.png`): cropped PDF figures
  (`carrel crop`) with vector callout pins.
- **`atlas`** (`<name>.fig.json`): pure-Rust curated biology, medicine and
  anatomy SVG plates with semantic region highlights and callouts.
- **`scene`** (`<name>.fig.json`): pure-Rust 2D physics (free-body forces,
  incline, springs, optics) and IEC electrical/logic circuit schematics.
- **`chem`** (`<name>.fig.json`, Tier B): SMILES molecules and reaction schemes
  rendered lazily via SmilesDrawer in the browser.
- **`chart`** (`<name>.fig.json`, Tier B): Vega-Lite empirical and statistical
  charts with inline `data.values`, rendered lazily in the browser.
- **`geo`** (`<name>.fig.json`, Tier B): `d3-geo` + Natural Earth TopoJSON
  choropleth and geopolitical maps with ISO region codes, markers and routes.
- **`wave`** (`<name>.fig.json`, Tier B): WaveDrom digital timing waveforms and
  register/packet header bitfields.

For Tier B engines (`chem`, `chart`, `geo`, `wave`), `carrel render <file>`
validates the JSON schema and domain syntax (such as SMILES grammar, inline
data, ISO codes and WaveDrom structure) and prints `VALID` without needing a
browser. When the UI renders a Tier B `.fig.json`, it serializes the resulting
`<svg>` and caches it on disk as `<name>.svg` via
`PUT /api/courses/:id/diagrams/cache` (for owner/study sessions) so print views,
paper exams and `.carrel` exports always have self-contained static SVGs.

Inline `alera` blocks ([Lessons](#lessons)) are not files here: readers draw
them as 3D scenes. The biology and anatomy plates ship inside the app
(`atlases/`).

Fetched multi-domain SVG icons (`carrel asset fetch`) live in
`diagrams/assets/<pack>-<slug>.svg` and are embedded into the rendered
`<name>.svg` by `carrel render <file>`. Student-requested redraws are stored
non-destructively as `<name>--v<N>.{d2|fig.json}` + `.svg` and tracked in
`<name>.variants.json` (`{active, updated?, variants: [{id, src, preset?, label, note?, created?}]}`).
Legacy `.puml` sources (with `carrel-c4.iuml` / `carrel.iuml` and
`diagrams/icons/`) remain supported. Lessons and exams only need the rendered
`.svg` to display offline.

## `.carrel` packages

A `.carrel` file is a zip of study files that a friend can import. It holds
no learner progress, and no course PDFs. The backend writes it with
`GET /api/courses/:id/export` and reads it with the import endpoints (see
[api.md](api.md#packages-carrel)). The reader accepts format 1 only.

```
carrel-package.json          manifest, required
study/...                    allowlisted study files, same paths as in the course
share/syllabus-entry.json    lesson packages only
share/glossary-part.json     lesson packages only
share/bank-part.json         lesson packages only
```

### Manifest (`carrel-package.json`)

```json
{
  "format": 1,
  "kind": "lesson",
  "carrel_version": "0.2.0",
  "created": "2026-11-16T10:00:00+01:00",
  "course": {"title": "Gestion de données à grande échelle", "short": "GDGE",
             "languages": ["fr", "en"], "primary_language": "fr", "mode": "materials",
             "color": "#1f7a8c", "icon": "database"},
  "lesson": "0001-data-at-scale",
  "files": [{"path": "study/course.json", "sha256": "…64 hex…", "size": 386}],
  "pdfs": [{"path": "1-Intro-2026bis.pdf", "sha256": "…64 hex…", "pages": 19}]
}
```

- `kind`: `course`, `lesson` or `exam`. `lesson` is set only for lesson
  packages.
- `short`, `color` and `icon` are omitted when `course.json` lacks them.
- `files` lists every other entry of the zip, with its size and SHA-256 in hex.
- `pdfs` comes from `study/digest/index.json`. The receiver matches its own
  PDFs to these by SHA-256. The PDFs are not in the package.

### What goes in

| Kind | Study files |
|---|---|
| `course` | `course.json`, `mission.md`, `syllabus.json`, `glossary.json`, `resources.md`, `materials.json`, `reference/**`, `digest/**`, `exam/bank.json`, `exam/diagrams/**`, `lessons/<id>/{lesson.json, lesson.<lang>.md, diagrams/**}` |
| `lesson` | `lessons/<id>/{lesson.json, lesson.<lang>.md, diagrams/**}` and the three `share/` files |
| `exam` | `exam/bank.json`, `exam/diagrams/**`, `syllabus.json` (context only) |

Never included: `progress.json` (any), `threads.json`, `exam/attempts/**`,
`exam/progress.json`, `records/**`, `notes.md`, `skipped.json`, any file
outside `study/`, the course PDFs, and any name starting with a dot.
Thread diagrams (`t-<thread>-<n>.*`) are excluded from shared packages;
lesson redraw variants (`<name>--v<N>.*`, `<name>.variants.json`) and
`diagrams/assets/**` are included with the lesson.

The `share/` files carry only what the lesson needs from shared files:

- `syllabus-entry.json`: `{"module": {"id", "title"}, "lesson": <the lesson's
  syllabus entry, as written>}`. A lesson that is on disk only, and not in
  the syllabus, gets an entry built from its `lesson.json`.
- `glossary-part.json`: `{"terms": [...]}`, the terms whose `lessons` list
  the lesson. When no term lists it, the whole glossary.
- `bank-part.json`: `{"course", "version", "topics": [...], "concepts": [...]}`,
  the bank concepts named in the lesson's `concepts`, and the topics they use.

### Checks on read

`Inspect` rejects a package when any of these fail:

- the file is not a zip, or the manifest is missing or has `format` other than 1;
- an entry name is absolute, has `..`, `.` or empty segments, a backslash, a
  colon or a control character, or ends in `/`;
- an entry is a directory, a symlink or any other non-regular file;
- an entry is not on the allowlist for the kind, or the manifest lists a file
  the zip lacks, or the zip holds a file the manifest does not list;
- a file's size or SHA-256 differs from the manifest;
- the uncompressed total is over 300 MB, or there are more than 20000 entries;
- a required file is missing: `study/course.json` (course),
  `study/lessons/<id>/lesson.json` and `share/syllabus-entry.json` (lesson),
  `study/exam/bank.json` (exam).

### Import

- **Course** (`target` `new` or a folder that is not a course yet). A new course
  folder takes the course title, made unique (`Name (2)`). The package is
  built in a hidden folder and renamed into place. The course folder gets the
  study files, and `course.json` is written last. A folder that `carrel.json`
  lists in `restricted_folders` gets `"restricted": true` in `course.json`.
- **Lesson or exam** (`target` an existing course). Items the course already
  has keep their text.
  - Lesson: when the id is taken (a folder, or a syllabus entry), the lesson
    is imported as `<id>-shared`, or `<id>-shared-2` and so on. The new id is
    written to `lesson.json` and to the syllabus entry. With `overwrite`, the
    lesson keeps its id and the package's files replace files of the same
    name. `progress.json` and `threads.json` are never touched.
  - Lesson: the syllabus entry joins the module with the same id, or a module
    is appended. A lesson with the same id is replaced in place.
  - Glossary and bank: terms and concepts that the course lacks are added.
    Bank topics the course lacks are added too. A term or concept the course
    already has keeps its content. When it lists the imported lesson, it gains
    the new id in its `lessons` list.
- **PDFs.** `missing_pdfs` lists the manifest PDFs with no file of the same
  SHA-256 in the course folder. `found_pdfs` lists the ones that exist. The
  search covers the course folder and its subfolders, except `study/`, hidden
  folders and the folders the library skips (`node_modules`, `.git` and so
  on). Import never copies a PDF.
- **Validation.** After the import, the course gets the `carrel validate`
  checks. Errors and warnings come back in `validation`. The import is kept
  either way. A missing PDF shows as a source-link error until the learner
  adds the file.

### Pending packages

A `*.carrel` file in the library root, or one folder below it, is pending. The
app lists those and offers to import them. Folders the library skips, hidden
folders and restricted folders are not searched. After a successful import,
the file is renamed to `<name>.carrel.imported`. If that name is taken, the
new name is `<name>-2.carrel.imported`, then `-3`, and so on. The file is
never deleted.

### Isolated chat session runtime dirs

Per-thread empty working directories for resumable assistant CLI sessions live
outside the learner's library under `<config>/runtime/chat/<owner>/<thread_id>/`
(`<owner>` is `owner` or `dev-<sanitized-device-id>`). Per-turn scratch files
(`prompt.md`, `schema.json`, `last-message.txt`) are written to a separate
ephemeral tempdir and removed when the turn ends. `DELETE /api/chat/threads/:id`
removes the thread's runtime dir, and startup recovery (`run_startup_recovery`
when holding the config lock) removes entries older than 7 days.
