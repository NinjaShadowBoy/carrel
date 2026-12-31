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
`# Input` / `Context`. Work from them; submit `terms.json` with `{{carrel}} glossary add "{{course_dir}}" terms.json` and `concepts.json` with `{{carrel}} bank add "{{course_dir}}" concepts.json` (use `-` for stdin), never read or rewrite those files. `terms.json` holds `{"terms": [...]}` and `concepts.json` holds `{"concepts": [...]}`, each entry as in File formats above; the app adds the bank's topics from the syllabus. Both commands say exactly what is wrong when they refuse. Everything you need is in this prompt and in `visual guide`: do not search the `carrel` program itself.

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

Aim for one useful decision, calculation or explanation in 5 to 9 minutes,
including practice. Set `minutes` accordingly. Usually 350–650 words of
prose suffice. Stop earlier when the skill is secure. Split a broader scope
in the syllabus and write the first part. Preserve the reasoning and sources.

1. Open with `# Title` and a concrete puzzle from the mission. Give the
   learner a reason to predict an outcome in the first two sentences.
2. Use two or three short, descriptive sections. Carry one worked example
   through them. Show the decisive steps, units and assumptions. State the
   general rule, then change one input to show where it stops applying.
   Define technical terms once, including the French exam term. Cite source
   pages beside the claims they support. Use a table for a close comparison,
   math for equations and fenced code for runnable snippets. Keep paragraphs
   short. Cut repeated definitions, warm-up chatter and recap paragraphs.
3. Put a diagram beside any mechanism, structure, flow or key slide it makes
   easier to understand. Pick the engine by subject (guides under Diagrams):
   - All UML, C4, ER, protocol and request sequences, networks, mindmap, WBS,
     Gantt and JSON/YAML: `puml`. It is the default for software and systems.
   - A mechanism where something is held, moved or lost step by step (jobs,
     memory, votes, money, glucose): an inline `anatomy` block whose parts are
     the things this lesson names, with the numbers of its worked example.
   - An `alera` 3D scene only when the learner asked for a 3D view.
   - Anything real and spatial (biology, anatomy, relief or climate geography,
     geology, astronomy, art, historical maps, mechanical cutaways): `atlas`
     with a real plate (`wiki:`, `servier:`, `bio:`). Never stand a grid of
     text boxes in for a picture.
   - Curves and functions: `plot`. Data charts: `chart`. Molecules and
     reactions: `chem`. Forces, optics and circuits: `scene`. Border, route and
     choropleth maps: `geo`. Waveforms and packet fields: `wave`.
   - Timelines, pyramids, stacks and strata: `structure`. A figure that cannot
     be redrawn: `crop`. Everything else (concepts with pictures, pathways, cause
     and effect, comparison grids, step animations): `d2`, in sketch style.

   Each figure answers one question you have just raised, with the terms and
   numbers of this lesson, and carries a legend. Use official logos for the
   products you name. Give colors consistent meanings. Point out exactly what to follow.
4. Insert one `quiz` after the decisive idea. End with `## Check yourself`
   and 2–3 short quizzes that apply it to fresh cases. Mix interactions to
   suit the skill. Use `order` for a procedure, `match` for distinctions,
   `estimate` for a bounded integer prediction. Scramble options, recompute
   keys, and use plausible distractors of similar length. Explain the
   deciding clue and the likely mistake in one or two sentences. Each
   question must stand alone in quick practice. These three new interaction
   names apply to lesson quizzes only. Follow the exam spec for the bank.
5. Where evidence shows a common exam trap, add one `> [!EXAM]` alert
   beside the relevant step.
6. Close with `## Next`, one sentence linking the skill to the next task and
   the primary source with pages.

## Connect it to exams

For every concept the lesson teaches, make sure `exam/bank.json` has the
concept (topic = the lesson's module, `lessons` includes this lesson id) with
2 diverse variants upfront in 2 different formats: one auto-gradable closed
variant (level 1, for 0-token sprints) and one applied/open or `code_write`
variant (level 2 or 3: `exercise`, `spot_error`, `justify_options`, `open`, or
`code_write` where the topic involves writing code). Additional variants are
added lazily via `bank.extend` when the learner has a lapse or a
confident error on that concept. Follow the bank rules: atomic rubric points
(2 to 4, each one checkable fact or step), plausible distractors, numbers
recomputed, `sources` with pages, model answers a top student would write in
the time given. Do not copy the lesson's quiz blocks into the bank: the exam
must test the concept with new wording. For bilingual courses, bank `Text`
fields carry both languages. Where the topic fits, make the closed variant a
rubric-free `code_trace` (trace a snippet), `parsons` (order code lines), or
an objective `matcher` variant (`numeric_tol`, `exact_output`, `canonical_set`):
sprints pick only such auto-gradable closed variants and grade them instantly,
with no AI job.

Also submit new glossary terms (with `lessons` including this lesson) through the merge command above.

On JSON files you write (`lesson.json`, `syllabus.json`, `glossary.json`,
`bank.json`), add `created`/`updated` as RFC 3339 UTC strings (for example
`2026-11-14T12:00:00Z`) when absent, and never change an existing `created`.
Leave hidden `carrel:...` Markdown footers and generated SVG comments in place.

## Finish

1. When needed, run independent WebSearches in parallel in one turn. Load all needed visual guides in one `{{carrel}} visual guide <path>...` call.
2. Render file-based diagrams (skip inline `anatomy` and `alera` blocks) with one `{{carrel}} render --validate "{{course_dir}}" lessons/<id>/diagrams` call; fix every WARN.
3. Write a learning record only if this lesson changed the plan (for example
   you split a planned lesson in two, or found a prerequisite gap).
