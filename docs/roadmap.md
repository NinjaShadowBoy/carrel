# Carrel Roadmap (`_carrel-rs`)

Living roadmap for `_carrel-rs`, superseding the frozen Go-era snapshot in [archive/roadmap-learning-and-programming.md](archive/roadmap-learning-and-programming.md) (written 2026-11-21).

---

## 1. Status of the Archived Roadmap

Roughly 40% of [archive/roadmap-learning-and-programming.md](archive/roadmap-learning-and-programming.md) (nearly all P0 items) is already shipped in `_carrel-rs`:

| Archived item | Current `_carrel-rs` status | Source |
|---|---|---|
| §1.1 Glossary recall drills (term/def, EN/FR flip, cloze) | **Shipped** | `web/app/components/glossary/GlossaryDrill.vue` |
| §1.1 Zero-token closed-item sprints (`closed_only`) | **Shipped** | `src/exam/types.rs`, `src/exam/grading.rs` |
| §1.6 Deterministic exam-date daily target (`ComputeDailyTarget`) | **Shipped** | `src/api/course_cards.rs` |
| §2.1 `code_trace` & `parsons` validation + offline grading | **Shipped** | `src/exam/grading.rs`, `src/library/exam_bank.rs`, `agent/lesson.create.md` |
| §1.4 Stripped `.carrel` export (no personal progress/attempts) | **Shipped** (hash-keyed shared digest cache not built) | `src/api/packages/export.rs` |

---

## 2. What Is Wrong With the Archived Roadmap

Before building remaining items, the archived plan has concrete architectural, security, and pedagogical flaws that must not be implemented as written:

1. **Tier-2 local compiler execution over HTTP (§2.2) is an RCE boundary violation.**
   Carrel serves over LAN/Tailscale to paired devices and guests. Running arbitrary C/C++, Rust, Java, Elixir, or Bash behind an HTTP route with only a temp dir + CPU/memory cap is not a sandbox: a 3-line program can read `~/.ssh`, `<library>`, or `exam/bank.json` answers. Cross-platform OS containment (`bwrap`/containers/AppContainer) plus 7+ toolchain adapters (Maven, Mix, Cargo, GCC/MSVC) is a huge maintenance sink for an IDE experience students already have in their own terminal/editor.
2. **Bundling heavy WASM runtimes (§2.2 Tier 1) clashes with single-binary offline-first design.**
   Pyodide (~15+ MB) and DuckDB-WASM (~30+ MB) blow past `web/scripts/check-bundle.ts` if embedded in `web/dist/` and break offline-first unless Carrel adds another managed-tool download/cache layer under `<config>/tools/`.
3. **Misaligned with how CS exams and TPs actually work.**
   Written CS exams (e.g. Ensimag) test mental tracing, invariants, protocol execution, complexity, SQL/query plans, and spotting subtle bugs — not fighting an embedded browser runtime. Real TPs already live in the student's IDE and shell; pulling them into a mini-IDE inside Carrel adds friction.
4. **Hardcoded Leitner boxes (`1, 2, 5, 12, 30, 60` days) are left untouched.**
   The archived roadmap misses the highest-ROI 0-token pedagogical upgrade available: replacing fixed Leitner boxes with **FSRS** (~100 lines of pure Rust), which reduces review load by ~20–30% at equal retention and models `exam_date` targets directly.
5. **Routing `exam.grade` to small local models (§1.5) undermines grading trust.**
   Local 7B–14B models on student laptops are fine for `materials.classify`, but unreliable on strict atomic rubric grading and Socratic debugging (false diagnoses, leaking solutions). Grading accuracy is Carrel's core promise; keep a quality floor on `exam.grade`.
6. **Fuzzy keyword/regex deterministic grading (§1.2) backfires.**
   Keyword-bag matchers reward buzzword stuffing and produce false negatives on valid EN/FR paraphrases. Deterministic pre-grading should be limited strictly to objective outputs (numeric with tolerance, exact stdout, canonical sets, SQL result equivalence).
7. **Generating only 1 variant upfront (§1.3) hurts transfer.**
   A single initial variant makes the first spaced review repeat the exact same wording, testing recognition rather than transfer (contradicting Pan & Rickard 2018 cited in [design.md](design.md)). Keep **2** upfront (1 closed for 0-token sprints + 1 applied/open) and expand to 3–4 on demand after a lapse or confident error.
8. **Missing prerequisite graph (§1.1) and missing measurement metrics.**
   `syllabus.json` orders lessons linearly rather than via a concept DAG, so pre-lesson warm-ups need either an explicit `prereqs` field or prior-lesson fallback. The archived roadmap also defines no target metric (such as *tokens per mastered concept* or *calibration error*) even though `analytics.jsonl` and exam calibration already exist.
9. **Provider layer should not migrate to ACP (Agent Client Protocol).**
   Carrel's highest-frequency jobs are single-shot `no_tools` calls with strict JSON schemas and stripped user plugins (`--setting-sources ""`, saving ~70k prompt tokens on Claude). ACP is built for interactive IDE agent sessions, lacks native standardization for `no_tools` / JSON-schema / plugin stripping, and would require external bridge wrappers for Claude Code and Codex. See [DECISIONS.md](DECISIONS.md).

---

## 3. Improved Prioritized Roadmap

Every phase prioritizes **learning per token**, **zero unnecessary security surface**, and **plain-file portability**.

### Phase 1 — Pure-Rust Pedagogy Upgrades (0 tokens, highest ROI)

- **Upgrade Leitner scheduler to FSRS** in `src/exam/`: pure-Rust FSRS-5 state (`stability`, `difficulty`) with backward-compatible migration from existing `box` progress and `exam_date`-aware retention targeting.
- **Pre-lesson retrieval warm-up:** before opening lesson $N$, surface 2–3 due closed items from earlier lessons in the same module (or explicit `prereqs` when present).
- **Confident-error "Antidote" cards & blur-to-recall checkpoints:** optional collapsible recall prompt in `CarrelMarkdown.vue`, plus a short *"Why my intuition was wrong"* note pinned on high-confidence errors and resurfaced 24 h later.
- **Objective-only two-stage grading:** extend `src/exam/grading.rs` with `numeric_tol`, exact normalized output, and canonical set matchers (never fuzzy keyword bags).
- **2-variant default + lapse-triggered `bank.extend`:** update `agent/lesson.create.md` to generate 2 diverse variants per concept (1 closed + 1 applied) and prompt/enqueue `bank.extend` when a concept lapses or records a confident error.

### Phase 2 — Clean Low-Cost AI Layer & Measurement

- **Direct OpenAI-compatible HTTP provider** in `src/agent/`: one lightweight `ureq`-based runner for `no_tools` single-shot jobs (covering Ollama, LM Studio, `llama.cpp`, OpenRouter, Groq, or direct API keys) with zero CLI startup/system-prompt overhead and native JSON-schema output. Keep native CLIs for agentic authoring (`course.plan`, `lesson.create`).
- **Risk-split fast-tier routing:** allow local/free fast models for `materials.classify` and `thread.answer`, while preserving a minimum model quality floor for `exam.grade`.
- **Outcome metrics in Analytics:** track *tokens per mastered concept* and *confidence calibration drift* alongside existing `analytics.jsonl` cost charts so every optimization is verified empirically.
- *(Optional escape hatch)* **Generic custom ACP provider:** only if demand grows for third-party ACP-native CLIs, add a single `"acp"` provider slot without replacing native Claude/Codex adapters.

### Phase 3 — Exam-Faithful CS Practice Without Building an IDE

- **Two more 0-token, phone-friendly CS exam formats** (alongside existing `code_trace` and `parsons`):
  - **Bug Hunt:** select the buggy line(s) and identify the failure mode or minimal fix.
  - **Execution / State Trace Table:** fill in variable values, stack frames, or protocol states step by step (100% deterministic Rust grading; directly matches written CS exams).
- **General-purpose Socratic 3-level hint ladder** (`NoTools`, `TierFast`): works across code, proofs, SQL, and distributed-systems exercises (Level 1 conceptual nudge → Level 2 targeted diagnosis → Level 3 structural scaffold without copy-paste solutions).
- **CLI-first TP companion (inverting archived §2.4):**
  - `carrel-rs tp hint <course>` — run from the student's real repo/terminal; reads `git diff` + piped failing test output (`cargo test`, `mvn test`, `mix test`, `pytest`) and returns a Level 1/2/3 Socratic hint.
  - `carrel-rs tp sync <course>` — parses standard test reports (e.g., JUnit XML / exit results mapped to concepts in `study/tp-map.json`) to update concept mastery in Carrel.
  - Zero RCE/sandbox surface, zero multi-language runner maintenance, meets students in their actual IDE/shell.

### Phase 4 — Selective On-Demand WASM (Only Where Needed)

- If interactive SQL execution delivers clear value (e.g. database courses like `GDGE`), fetch **`sql.js` (~600 KB)** on demand into `<config>/tools/` for in-browser SQL playgrounds and query-result-equivalence grading — avoiding 30+ MB multi-language WASM bundles in the SPA.
