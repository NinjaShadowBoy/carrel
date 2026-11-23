# Cost, speed and relevance of AI jobs

Written 2026-11-16 after friends reported that Carrel uses up free quotas
fast. Figures marked "estimate" are not measured.

Status: A1-A5 and A7 are implemented (see "remarks from friends.md"). A1 now
includes a persistent analytics log and `GET /api/analytics`. A6 was
already in place: `exam.AutoGrade` scores closed items in Go and only items
with a rubric or a contest go to `exam.grade`. B and C are open.

## What Carrel does today

Carrel does not run RAG in the usual sense (index, retrieve, then one model
call). It runs agentic retrieval: each job spawns an agent CLI (`agent.Run`)
with `agent/common.md` + `agent/<job>.md`, and the agent finds its own
context with Grep and Read tool calls.

- `materials.digest`: the model reads each PDF 10 pages at a time as page
  images and writes a verbatim transcription (`agent/materials.digest.md`).
  `internal/pdf` only counts pages; there is no local text extraction.
- `thread.answer`: fast tier. `jobContext` passes the lesson meta, the thread
  and the lesson file path. The agent then Reads the lesson and Greps/Reads
  digests itself. Later questions resume the same session
  (`internal/app/tutor.go`) for up to `maxTutorTurns = 25` questions.
- `common.md` (154 lines) goes to every job, including diagram, icon and
  `sources`-mode rules that answering, grading and digesting never use.
- Token usage is parsed from each AI stream and stored on the job
  (`Job.Usage`, plus per-provider and per-model splits). Finished runs are
  appended to `<jobs dir>/analytics.jsonl` and served by `GET /api/analytics`,
  with token, trip, tool, duration, cost and diagram counters. An event is not
  lost on restart: old jobs are backfilled once from their job files.
- Size check on GDGE: all digests are 148 KB (about 40k tokens), all lessons
  27 KB. A whole course fits in less context than a long agent loop uses.

## Where the quota goes (estimates)

1. **`materials.digest`.** A page image costs roughly 1-1.6k tokens
   (Anthropic's width x height / 750 rule). The conversation keeps every
   earlier batch, so batch k re-sends batches 1..k-1. A 100-page PDF comes
   to the order of 1M input tokens, about 20 requests (one Read and one Edit
   per batch) and 30-40k output tokens, because a verbatim transcription is
   all output. A friend setting up 5 courses on day one digests maybe 20
   PDFs. This is the most likely cause of "quota gone on the first day".
2. **Fixed overhead on every request.** The CLI's own system prompt and tool
   schemas, plus `common.md` (about 2.5k tokens), are re-sent on every turn
   of the tool loop.
3. **Requests per job.** Many free tiers limit requests per minute or per
   day, not only tokens (I have not checked each provider's current terms).
   One tutor answer is typically 3-6 requests: Read the lesson, Grep a
   digest, Read pages, answer.
4. **Tutor session growth.** A resumed session re-sends every earlier answer
   and every page read. Question 20 of a session carries 19 answers.
5. **Output-heavy jobs.** `lesson.create` (lesson + bank variants) and the
   digest. Output tokens cost about 4-5x input on paid APIs.

## A. Quick wins, same architecture

- **A1. Record usage per job — done.** `model.Job` stores input, output,
  cached and thinking tokens, turns, LLM trips, tool calls, duration, cost and
  diagram counts, split by provider and by model. Finished runs are appended
  to `analytics.jsonl`; `GET /api/analytics` aggregates that log by course,
  category, task, provider, model and time bucket. The Analytics page shows one
  `vccs` line chart of the average cost (or minutes, or tokens) per task over
  time, with one line per category, plus a `UTable` of the same per-task
  averages for the selected period. That is the baseline for judging whether a
  change such as A2 or A5 actually reduces what a lesson or answer costs.
- **A2. Split `common.md`.** Keep a short core (role, course, languages,
  final message). Load diagrams, icons, `sources` mode and formats/validate
  only for the jobs that use them. `thread.answer`, `exam.grade` and
  `materials.*` get the short core.
- **A3. Inline what the agent always reads.** Put the lesson text into the
  `thread.answer` context instead of its path (about 1.5k tokens), plus the
  digest pages listed in the syllabus lesson's `sources`. This removes 1-3
  tool turns per question.
- **A4. Shorter tutor sessions.** Drop `maxTutorTurns` to about 8, or roll the
  session over with a deterministic summary (see C1) when it passes a token
  budget. Done with both: 8 questions, and a new session gets `earlier`
  (other threads clipped to question + 240 characters of answer).
- **A5. Prompt order for caching.** Stable text first, changing text last.
  `{{today}}` sits in the course header near the top of `common.md`, so the
  prefix changes every day; move it to the end. Providers bill cached
  prefixes at a fraction of the price, but only for byte-identical prefixes.
- **A6. Grade closed items in Go.** `mcq`, `multi`, `order`, `pick_false`
  have keys; only open answers and paper scans need the model. I did not
  check whether `exam.PendingFor` already filters closed items.
- **A7. Free pools first for the fast tier.** `FallbackOrder` starts with
  `claude` for every tier. For short single-shot jobs with good context, a
  small free model is enough; save subscription quota for `deep` jobs.

## B. Architecture overhaul: Carrel builds the context, the model writes

The model should not search. Carrel can search for free, in Go, in
milliseconds. The model gets one assembled prompt and returns one answer.

### B1. Two kinds of jobs

- **Writer jobs, single-shot, no tools:** `thread.answer`, `exam.grade` on
  typed answers, `lesson.translate`, `materials.classify`, `bank.extend`.
  Carrel assembles the context, calls the model once, writes the files
  itself, runs `validate` itself, and makes one repair call with the errors
  if needed. 1-2 requests instead of 3-15.
- **Explorer jobs, agentic:** `course.plan`, `lesson.create`, `bank.build`.
  They keep tools, but start from a prepared source pack (B3) instead of an
  empty context.
- Diagrams in writer jobs: the model returns the `.puml` text in its answer;
  Carrel renders it and returns render errors in the repair call.
- Calling a model without the agent loop: each CLI has some no-tools or
  max-turns option (to check per CLI). A direct HTTP call to a provider API
  (OpenRouter, Gemini API key) skips the CLI system prompt completely, but
  needs a key, which conflicts with the one-click setup rule. Keep CLIs as
  the default and an API key as an option.

### B2. Local digest, model only for figures

- Extract each page's text layer locally (a Go PDF text library, or a
  bundled `pdftotext`). Free and instant.
- Send a page to a vision model only when it has a figure or almost no text.
  Each call is stateless (one page or a small batch, nothing accumulated) and
  returns only the `> Figure:` lines.
- Keep the digest format (`## p. N`), so nothing downstream changes.
- Estimated saving: over 90% of digest tokens for slide decks that are
  mostly text.
- `digest/index.json` already stores each PDF's SHA-256. A shared cache keyed
  by that hash would let friends with the same Ensimag PDF download a digest
  instead of making it. The same idea works for lessons of a shared course.
  I did not check what `internal/remote` supports.

### B3. Local retrieval index

- Chunk = one digest page (`## p. N` is already the natural unit), plus
  lesson sections.
- BM25 in Go, accents folded, French stemming, query expansion through
  `glossary.json` (both languages: "verrou" and "lock").
- Rank `course` and `exercise` files above `notes`; never index `work`.
- Build it when a digest is recorded; store it backend-owned in
  `study/digest/`.
- Source pack for a tutor question, in order, until the budget is spent:
  1. the anchored passage and the lesson section around it;
  2. the pages in the syllabus lesson's `sources`;
  3. BM25 top-k over the course and exercise digests.
- Small courses: when the whole relevant PDF digest fits the budget (about
  10k tokens for one GDGE PDF), send it whole and skip ranking.
- Embeddings are optional. Course vocabulary is exact technical terms, so
  BM25 plus the glossary probably catches most of it.

### B4. Budgets and an escape hatch

- A token budget per job type (for example 6k for answers), estimated
  pessimistically from bytes. Images count at a fixed allowance.
- The model may answer `NEED: <query>` once. Carrel runs the query and calls
  again. This replaces open-ended browsing with at most one extra request.
- Answers cite page ids from the pack, so the learner can check them and
  Carrel can check that cited pages were in the pack.

## C. What T3 Code does with the same problem

T3 Code (`~/.t3/source`) moves a conversation between providers and keeps
long threads usable. Relevant parts: `docs/internals/context-handoffs.md`,
`docs/orchestration-v2/provider-switching-and-context.md`,
`packages/provider-core/src/server/handoffBudget.ts`.

- **C1. Deterministic summaries, no model call.** `compactText` folds
  whitespace and clips each history item to 240 characters. Handoffs cap at
  16k tokens (`DEFAULT_HANDOFF_TOKEN_CAP`), clamped to the model window and
  the auto-compact threshold. Carrel's `handoffNote` already works this way
  (300-character clips, last 25 steps). Use it for tutor sessions too: a new
  session starts with "earlier questions on this lesson: question + first
  240 characters of the answer" instead of resuming a long conversation.
- **C2. Recent items intact, the rest on demand.** A T3 handoff keeps the
  latest items whole, says how many it omitted, and gives a paginated read
  tool to recover them. Carrel equivalent for explorer jobs: give a page
  index (each `## p. N` with its first heading, about 10 tokens per page) and
  one command such as `carrel pages <file> 24-26`. One cheap command replaces
  a Grep and a Read, and returns only the asked pages.
- **C3. Resume plus delta, not fresh plus full summary.** T3 resumes the
  provider's own thread and injects only what happened since. It starts a
  fresh thread with a full summary only when resuming fails or the context
  is stale. Carrel's tutor drops the session on a provider change
  (`tutorFor` requires the same provider); it could pass a delta instead.
- **C4. Usage telemetry drives budgets.** T3 stores used and max tokens per
  provider turn and sizes handoffs from them. Same as A1.
- **C5. Pessimistic estimates.** T3 counts one byte as one token and a fixed
  8k per image when it has no metadata. Overestimating is cheaper than
  overflowing a context or a quota.

## Language

Keep agent instructions in English: French takes roughly 20-30% more tokens
for the same text. Keep course content, digests and glossary terms in
French, because the exam uses the French terms.

## Suggested order

1. A1: measure usage per job.
2. B2: local digest. Probably the largest single saving.
3. B1 + B3 for `thread.answer`, the most frequent job.
4. A2, A5, A6: cheap and independent.
5. The rest of B1 and C, job by job.
