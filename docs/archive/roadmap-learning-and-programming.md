# Roadmap: Learning Effectiveness, Low-Cost AI, and Programming Courses

Written 2026-11-21. Builds on [design.md](design.md) and [cost-and-context.md](cost-and-context.md).

## Guiding principles

1. **Maximize learning per token.** Carrel runs a local Go binary over plain files. Anything deterministic (scheduling, closed-item grading, code execution, test suites, glossary drills, exam pacing) should run locally for **0 tokens**. Reserve AI calls for work only a model can do: writing explanations, grading genuinely open answers, and giving Socratic hints.
2. **Evidence-based pedagogy over chat.** Retrieval practice, spacing, interleaving, confidence calibration, and worked examples beat open-ended AI chat — and cost a fraction of the tokens.
3. **Plain files, offline-first, phone-friendly.** Every new format should live cleanly in `study/`, export inside `.carrel` packages, and degrade gracefully on paired phones.

---

## 1. Effective Learning at Minimal AI Cost

### 1.1 Zero-token study loops (built on existing data)

`glossary.json`, `exam/bank.json`, and lesson `concepts` already contain enough structure to run high-retention micro-sessions without any AI call:

- **Glossary recall drills:** term ↔ definition, EN ↔ FR bilingual flip, and cloze deletion over `glossary.json`.
- **Quick closed-item sprints:** 5-minute due-concept review using only `mcq`, `multi`, `order`, and `pick_false`, graded 100% in Go (`exam.AutoGrade`).
- **Pre-lesson retrieval warm-up:** before opening lesson $N$, surface 2–3 due questions on its prerequisite concepts so the learner activates prior knowledge before reading.

### 1.2 Two-stage grading (Go pre-check → AI only on ambiguity)

- Extend short-answer / formula / numeric / code-output items with optional deterministic matchers in `exam/bank.json` (`exact`, `regex`, `numeric_tol`, or normalized keyword set).
- `exam.AutoGrade` scores clean matches immediately at 0 tokens; only ambiguous or genuinely open-ended answers go to `exam.grade`.

### 1.3 Demand-driven variant generation

- Generating 3–4 exam variants per concept upfront in `lesson.create` spends output tokens on concepts the learner may master on the first try.
- Generate 1–2 strong initial variants per concept during `lesson.create`, and trigger `bank.extend` (on `TierFast` / `TierBalanced`) only when a concept lapses or shows a confident error.

### 1.4 Cross-student deduplication (shared digests & course packs)

- `digest/index.json` already hashes each source PDF by SHA-256.
- Add a one-click **"Export study pack"** (digests + base lessons + exam bank, stripped of personal progress, threads, and attempts) and optional hash-keyed digest sharing across a shared folder or Git repository.
- In a class of 50 students using the same lecture PDFs, 1 student pays the digest and base-course AI cost once; the other 49 study for near \$0 (paying only for personal tutor questions and open-answer grading).

### 1.5 Local / hybrid fast-tier models

- Add an optional local OpenAI-compatible provider (Ollama, LM Studio, `llama.cpp` server) for `TierFast` jobs (`thread.answer`, `materials.classify`, `exam.grade` on simple rubrics, `icons/generate`).
- Day-to-day studying runs at **\$0**, keeping cloud subscriptions exclusively for `TierDeep` (`course.plan`, `lesson.create`).

### 1.6 Higher-retention reading and scheduling (0–low tokens)

- **Blur-to-recall / Feynman checkpoints:** optional collapsible *"Explain this section in 2 sentences from memory"* prompt at the end of a lesson section, self-checked against revealed key points (0 tokens) or checked by a single `NoTools` `TierFast` call.
- **Confident-error "Antidote" cards:** when a learner records a high-confidence error, pin a short *"Why my intuition was wrong"* card to the concept and resurface it 24 hours later. Higher ROI than regenerating a full lesson.
- **Deterministic exam-date pacing:** compute a daily study target in Go from `exam_date`, remaining `lessons_planned`, and `due` concepts (e.g., *"12 days left · 4 lessons to finish · 18 concepts due → today's 25-minute target"*), removing planning friction at 0 tokens.

---

## 2. Learning Programming in Carrel

Reading about code does not teach students to write, trace, or debug code. At the same time, **a compiler and a test suite are a free, instant, 100%-accurate grader** — making programming an ideal fit for Carrel's cheap-AI model.

### 2.1 Programming-native exercise & exam formats

1. **Code execution + unit tests (0-token grading)**
   - Item stores a language, starter stub, visible sample tests, and hidden edge-case tests.
   - Grading flow:
     1. Run tests locally → instant pass/fail, diff, and stderr (**0 tokens**, < 1s).
     2. Optional **Socratic hint** (see §2.3) if stuck.
     3. Optional **Post-pass review** (1 short `NoTools` `TierFast` call) checking complexity, edge cases, and idiomatic style, recording any `misconceptions`.
2. **Code tracing / "Predict the output" (0-token grading)**
   - Short 10–15 line snippet (pointers, recursion, closures, SQL joins, concurrency) asking for exact stdout, final variable state, or call-stack order. Graded deterministically in Go.
3. **Parsons problems (0-token grading, phone-friendly)**
   - Reorder (and optionally indent) scrambled code lines, with optional buggy distractor lines.
   - Extends Carrel's existing `order` item format; teaches syntax and algorithmic structure faster for beginners and works smoothly on paired phones where typing code is awkward.
4. **Bug hunt / minimal-diff fix**
   - Present a short realistic function containing 1–2 subtle bugs (off-by-one, race condition, memory leak, SQL injection, wrong base case). The learner identifies the buggy line(s) or submits a minimal fix, verified by local tests (0 tokens) or rubric.
5. **Inline runnable code playgrounds in lessons**
   - Runnable code blocks inside `LessonReader.vue` so students can tweak parameters on worked examples and observe the output immediately.

### 2.2 Execution architecture (two-tier sandbox)

| Tier | Runtime | Languages | Properties |
|---|---|---|---|
| **Tier 1 (Browser WASM)** | In-browser (Pyodide, `sql.js` / DuckDB-WASM, sandboxed JS/TS iframe) | Python, SQL, JavaScript/TypeScript, HTML/CSS | Zero setup, 100% sandboxed, works offline and on paired phones |
| **Tier 2 (Local PC toolchain)** | Auto-detected by Go backend (like Java/PlantUML) | C/C++ (`gcc`/`clang`), Rust (`cargo`/`rustc`), Go (`go`), Java (`javac`/`java`), OCaml, Elixir, Bash | Runs in an isolated temp dir with strict CPU timeout and output/memory caps; optional Docker isolation when available |

### 2.3 Anti-spoiler Socratic 3-level hint ladder

Programming AI tutors fail students when they dump complete solutions. Carrel's single-shot `NoTools` hint prompt can enforce a **3-level ladder** (~300 tokens per hint, passing only the problem statement, learner code, and failing test output):

1. **Level 1 — Conceptual nudge:** points to the concept or invariant involved without mentioning specific lines.
2. **Level 2 — Targeted diagnosis:** points to the region/edge case failing in the learner's code and asks a guiding question.
3. **Level 3 — Structural scaffold:** outlines the missing step or pseudocode structure without writing copy-pasteable final code.

### 2.4 Real-repo / TP companion mode

Programming courses often come with lab starter repos (`Makefile`, `src/`, `tests/`) rather than only PDFs:

- Detect project test runners (`pytest`, `cargo test`, `go test`, `make test`, `ctest`, `bun test`) in the course folder.
- Link lab test suites to course concepts so passing real TP tests updates concept mastery in Carrel.
- **Socratic debug tutor:** feeds only `git diff` + the latest failing test output (~1–2 KB instead of full source files) into a single-shot `NoTools` `TierFast` call, guiding the student without solving the TP for them.

### 2.5 Spaced repetition for code patterns ("Katacode")

- Store parameterized or multi-variant coding katas tied to concepts (e.g., binary search invariant, Dijkstra, SQL window functions, Rust borrowing) in the existing Leitner box schedule so learners re-implement patterns across spaced intervals without memorizing a single static prompt.

---

## 3. Suggested Rollout Order

| Priority | Feature | Token impact | Learning impact | Effort |
|---|---|---|---|---|
| **P0** | Zero-token glossary drills + closed-item sprints + exam-date daily target | 0 tokens | High (daily habit & spacing) | Small |
| **P0** | Code tracing & Parsons problems (extending `order` + exact-output items) | 0 tokens | High (CS foundations + phone-ready) | Small |
| **P1** | Tier 1 in-browser runnable code + unit tests (JS/TS, SQL, Python via WASM) | Eliminates grading tokens | Very high (active coding) | Medium |
| **P1** | Socratic 3-level hint ladder (`NoTools`, `TierFast`) | ~300 tokens/hint | High (unblocks without spoiling) | Small |
| **P1** | Local fast-tier provider (Ollama / OpenAI-compatible HTTP endpoint) | Near-\$0 daily use | Enables guilt-free practice | Medium |
| **P2** | Tier 2 local toolchain runner + TP companion mode (`git diff` + test output) | Tiny context vs full files | Very high for real CS labs | Medium–Large |
| **P2** | One-click study-pack export & hash-keyed digest sharing | Amortizes cost $1/N$ across classmates | High for university cohorts | Medium |
| **P2** | Confident-error antidote cards & blur-to-recall checkpoints | 0–minimal tokens | High retention | Small |
