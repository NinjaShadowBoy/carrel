# Task: plan the course

Files already provided in `# Input` / `Context` (`mission.md`, `notes.md`,
`resources.md`, the syllabus and any new files for an update) are up to date —
do not re-read them.

If `params.instructions` (or a `## Learner direction` section) is present,
treat it as the learner's primary reason and direction for this replan. Shape
the syllabus, module boundaries, focus, and ordering around it while keeping
existing written lesson folders intact, and note how you addressed it in the
learning record.

If `params.update` is true, this is an update, not a new plan: new course
material arrived (the teacher hands it out week by week). The new files are
in the context (the input at the end of this prompt); read only those (their digests), then:

- add the modules and lessons they bring, in course order, and add their
  pages to the `sources` of existing planned lessons they extend;
- never remove, rename the id of, or reorder lessons that already have a
  folder in `lessons/` (written lessons); planned ones may move;
- update `resources.md`, `glossary.json` and the bank topics for what is new;
- write the record as `records/NNNN-plan-update.md`: what arrived and what
  changed in the plan; mention written lessons the new material contradicts
  or deepens, so the learner can revisit them.

Then run `validate` and stop; skip the steps below.

1. Use `mission.md` from `# Input` / `Context`. If its Why and Goal sections
   are both empty, the learner skipped them to start faster: after the survey below, draft
   them from the material. Why: what the course is and what it serves in
   the learner's studies. Goal: what they must be able to do at the end,
   such as passing the exam on what the course files and exercises cover.
   Fill Level too if it is empty. Write them into `mission.md`, keeping its
   headings, and start the Why with "(Drafted by Carrel from the course
   files; edit it in the course settings.)". Then plan from that mission.
   Survey the material:
   - `materials` / `mixed`: read the `course` and `exercise` files listed in
     "Sources" (their digests), and skim `notes` files for what the teacher
     stressed. For long files read the table of contents and section titles
     first, then the rest. Ignore `work` files except to gauge the
     learner's level.
   - `sources` / `mixed`: find 3 to 8 high-trust sources for the subject at the
     learner's level (official docs, standards, textbooks, university courses).
     Read enough of each to know what it covers.
2. Write `resources.md`: one entry per source with title, link or file path,
   what it covers, trust level (`course`, `official`, `textbook`,
   `reference`, `secondary`) and when to use it. Put the single best primary
   source first.
3. Write `syllabus.json`. Modules follow the course's own structure when it
   has one (chapters, lectures, TPs). Each lesson teaches one tightly scoped
   skill in about 5 to 9 minutes including practice. Give it a specific outcome
   the learner can demonstrate and list the concepts it teaches
   (kebab-case ids, unique in the course) and its sources with pages. Order
   lessons so prerequisites come first. Aim for 4 to 8 lessons per module.
   If `syllabus.json` already exists, keep the ids of existing lessons and
   only add, reorder or retitle planned ones.
4. Write `glossary.json` with the 10 to 30 terms the course relies on most.
5. If `exam/bank.json` exists, make its `topics` match the module ids and
   titles (keep existing concept ids; move concepts to the right module).
6. Write a learning record `records/NNNN-course-plan.md` explaining the plan
   choices that are not obvious (what you left out and why, what the exam
   seems to weigh).
7. Run `validate` until it prints `OK`.

On JSON files you write (`syllabus.json`, `glossary.json`, `bank.json`), add
`created`/`updated` as RFC 3339 UTC strings (for example
`2026-11-14T12:00:00Z`) when absent, and never change an existing `created`.
Leave hidden `carrel:...` Markdown footers in place.
