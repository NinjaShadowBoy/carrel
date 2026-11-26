# Task: write a lesson

## Choose what to teach

- If `params.lesson` is set, write that planned lesson from `syllabus.json`.
- If `params.topic` is set, add a new lesson for it to the right module in
  `syllabus.json` (next free number), then write it.
- If `params.focus_concepts` is set, the lesson re-teaches those concepts for
  a learner who failed them. Use their exam history in the context and the
  misconceptions provided for those concepts, and teach against those exact
  mistakes, from a different angle than the first lesson. Add it to the syllabus after
  the lesson that first taught the concepts.
- Otherwise take the first `planned` lesson in the syllabus that is not
  `skipped` (the context's lesson list marks lessons the learner chose to
  skip; never write those unless `params.lesson` names one).

`mission.md`, `notes.md`, `resources.md`, the syllabus and target (`Context`),
glossary terms and the bank's existing concept and variant ids are already in
`# Input` / `Context`. Work from them; submit `terms.json` with `{{carrel}} glossary add "{{course_dir}}" terms.json` and `concepts.json` with `{{carrel}} bank add "{{course_dir}}" concepts.json` (use `-` for stdin), never read or rewrite those files.

## Finish a lesson that stopped partway

If `params.repair` is true, `lessons/<params.lesson>/` already exists: an
earlier run stopped while writing it (usage limit, app closed). The context's
`lesson_problems` lists what `validate` finds wrong (for example a quiz block
without an `id` or `prompt`, an unterminated block, a missing diagram).

- Read the lesson files first. Keep every part that is correct.
- Fix the broken blocks and write the parts that are missing, following the
  lesson shape below. Do not rewrite the lesson from scratch.
- Then check the bank and glossary steps below for this lesson's concepts,
  and finish as usual.

Read the last learning records and the recent threads in the context. They
tell you what the learner already knows, what confused them, and how they like
to be taught (from `notes.md`, already in `# Input`). Stay in their zone of
proximal development: build on what they know, one step further.

## Write it

Create `lessons/<id>/lesson.json` and `lessons/<id>/lesson.{{primary_language}}.md`.

A lesson gives one tangible win in 10 to 20 minutes. Its shape:

1. `# Title`, then two or three sentences: what you will be able to do after
   this lesson, and why it matters for the mission.
2. The knowledge, kept to what the skill needs. Short sections. Concrete
   before abstract: start from an example or a scenario, then name the
   concept. Use a worked example for every procedure or calculation, with the
   steps shown. Cite the source page for every claim that comes from the
   course or a reference.
3. At least one diagram when the topic has structure, flow, curves, timelines or
   key slides (see Diagrams). Pick the visual primitive that fits the course
   domain: `puml` by default for everything PlantUML can draw — ALL UML 2.x
   (class, sequence, activity, state, use case, component, deployment, object,
   timing), C4 architecture, ER, mindmap, WBS, Gantt, network and JSON/YAML;
   `d2` only for comparison/memory grids (`d2/grid`) and animated step
   walkthroughs (`d2/steps`), `plot` for curves, functions
   or equilibria, `structure` for timelines, pyramids, stacks or strata, `atlas`
   for ANY real-world spatial plate (biology/medicine/anatomy, physical/relief/climate
   geography, geology/astronomy, art/architecture/history, mechanical cutaways via
   `wiki:` / `servier:` / `bio:`), `chem` for SMILES molecules and
   reaction schemes, `chart` for Vega-Lite empirical/statistical charts, `scene`
   for physics forces/optics and IEC circuits, `geo` for geopolitical/border/corridor/choropleth
   maps (`scope: "custom"` for a country + neighbors), `wave` for timing waveforms and packet bitfields, and `crop` for
   irreplaceable PDF figures. Put the diagram next to the text that explains it.
4. One or two `quiz` blocks in the middle, right after the idea they test
   (retrieval while learning). Then `## Check yourself` with 2 to 4 quiz
   blocks that mix formats and require telling close ideas apart, not
   recognising a sentence from the text. MCQ distractors are real
   misconceptions; options have similar length; wording does not give the
   answer away. Each quiz has an `explanation` that says why the right answer
   is right and why the tempting wrong one is wrong.
5. `> [!EXAM]` alert when the course materials or past threads show how this
   is examined.
6. `## Next`: one sentence on what comes next, and the primary source to read
   or watch (the best one you found, with pages).

Keep it short: 800 to 1400 words of prose plus diagrams and quizzes. Working
memory is small: no tangents. If the planned scope needs more, split it into
two lessons in the syllabus and write the first.

## Connect it to exams

For every concept the lesson teaches, make sure `exam/bank.json` has the
concept (topic = the lesson's module, `lessons` includes this lesson id) with
at least 3 variants in at least 2 formats: one level-1 recall, one level-2
explain or discriminate, one level-3 application (exercise, spot_error, or
justify_options on a scenario) where the material allows. Follow the bank
rules: atomic rubric points (2 to 4, each one checkable fact or step),
plausible distractors, numbers recomputed, `sources` with pages, model answers
a top student would write in the time given. Do not copy the lesson's quiz
blocks into the bank: the exam must test the concept with new wording. For
bilingual courses, bank `Text` fields carry both languages. Where the topic
fits, add a rubric-free `code_trace` (trace a snippet) or `parsons` (order code
lines) variant: sprints pick only such auto-gradable closed variants and grade
them instantly, with no AI job.

Also submit new glossary terms (with `lessons` including this lesson) through the merge command above.

On JSON files you write (`lesson.json`, `syllabus.json`, `glossary.json`,
`bank.json`), add `created`/`updated` as RFC 3339 UTC strings (for example
`2026-11-14T12:00:00Z`) when absent, and never change an existing `created`.
Leave hidden `carrel:...` Markdown footers and generated SVG comments in place.

## Finish

1. When needed, run independent WebSearches in parallel in one turn. Load all needed visual guides in one `{{carrel}} visual guide <path>...` call.
2. Render all diagrams with one `{{carrel}} render --validate "{{course_dir}}" lessons/<id>/diagrams` call; fix every WARN.
3. Write a learning record only if this lesson changed the plan (for example
   you split a planned lesson in two, or found a prerequisite gap).
