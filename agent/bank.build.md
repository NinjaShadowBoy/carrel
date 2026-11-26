# Task: build exam questions

Build or extend `exam/bank.json` for the scope in params: one lesson
(`params.lesson`: its `concepts`), one module (`params.module`: every lesson's
concepts in it), or the whole syllabus when params are empty. Create the file
if it does not exist (topics = syllabus modules). Do not re-read files already
provided in `# Input` / `Context`; open `exam/bank.json` only right before you
edit it.

For each concept in scope, use the lesson text and cited course pages already
provided in `# Input` / `Context`, then make sure the concept has at least 3
variants in at least 2 formats, spanning levels. A concept whose lesson was never written
(the learner skipped that part, or it is still planned) is built from the
syllabus lesson's `sources` and the course files (their digests) directly:
the questions then serve as a placement test, so cover the whole concept as
the course teaches it, not only its basics. The levels:

- level 1, recall: `mcq`, `short`, `multi`, `label_diagram`, `hotspot`,
  `code_trace` (trace a short snippet), `parsons` (order its lines)
- level 2, explain or discriminate: `pick_false`, `justify_options`, `open`
- level 3, apply: `exercise`, `spot_error`, `order`, `justify_options` on a
  scenario

Rules:

- Test the concept, not a sentence from the lesson. Rephrase, invert, change
  the scenario and its numbers.
- Visual exam questions: concepts with central structure, flow, curves,
  timelines, hierarchies, anatomy, molecules, data charts, circuits, maps,
  waveforms or slides should include at least one visual variant using `diagram`
  (and optionally `solution_diagram`). Reuse a lesson diagram
  (`"src": "lesson:<lesson-id>/<name>"`) with `"mask": ["id1", "id2", ...]` for
  an auto-gradable `label_diagram` question (level 1; `atlas` is ideal for
  zero-token `label_diagram` bio/anatomy questions), or with `"mask": ["*"]`,
  `"targets": ["id1", "id2", ...]` and `"key": "<region-id>"` for an
  auto-gradable click-the-region `hotspot` question (level 1; ideal on `atlas`,
  `geo`, `scene`, `structure`, `d2` or `puml` diagrams). For `spot_error`, `exercise`,
  `mcq` or `open` (levels 2–3), author a novel or modified exam diagram in
  `study/exam/diagrams/<name>.{puml|d2|fig.json}` (`puml` default for anything
   PlantUML can draw: UML 2.x class/sequence/activity/state/use case/component/
   deployment/object/timing, C4, ER, mindmap, WBS, Gantt, network; `d2` only for
   comparison/memory grids or animated steps; `plot`, `structure`,
  `atlas`, `chem`, `chart`, `scene`, `geo`, `wave`, `crop`, rendered with
  `{{carrel}} render`).
- For zero-token grading include a `code_trace` variant (`code`, optional
  `language` and `match`: `""`/`trimmed`, `exact`, `collapsed`,
  `case_insensitive`; `key` is one accepted trace or an array of them) or a
  `parsons` variant (`options` are the lines, `key` is an ordered index array,
  or `{line, indent}` objects when `indent: true`; distractors may be left out
  of the key). Keep their `rubric` empty: a rubric-free closed variant makes the
  concept eligible for an instant, 0-token `sprint` and counts in
  `closed_concepts`.
- Distractors are plausible: real misconceptions (see the concept's
  `misconceptions`), near-miss rules, confusion with a neighbouring concept.
  Options have the same length and grammar. No "all of the above".
- Exercises use concrete values; the model answer shows the working.
  Recompute every number.
- Rubric points are atomic and checkable (2 to 4 per variant), each one fact
  or step the answer must state.
- `model_answer` is what a top student writes in the time given.
- `sources` cite pages. `minutes` is a realistic exam time.
- Bilingual courses: every `Text` field has both languages.

Keep existing variant ids; never delete a variant that attempts reference.

On `bank.json` add root `created`/`updated` and `created`/`updated` on each
concept and variant as RFC 3339 UTC strings (for example
`2026-11-14T12:00:00Z`) when absent; never change an existing `created`.
Run `validate` until it prints `OK`.
