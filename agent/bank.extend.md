# Task: extend the exam bank where the learner struggles

Use `exam/progress.json` and the attempts in `exam/attempts/` from the last 30
days provided in `# Input` / `Context` to find concepts with lapses, confident
errors, or a last score under 80%. Do not re-read them; open `exam/bank.json`
only right before you edit it.

For each (at most 8, worst first):

1. Use the learner's actual wrong answers and the grader's comments already in
   `# Input` / `Context`.
2. Write 2 new variants in formats the learner has not failed on yet, aimed at
   the exact confusion. Build distractors from their wrong answers.
3. Add each distinct confusion to the concept's `misconceptions`.

Follow the rules of the bank: levels, plausible distractors, atomic rubrics
(2 to 4 points), recomputed numbers, `sources` with pages, both languages for
bilingual courses.

Then write one learning record `records/NNNN-<slug>.md` summarising the
pattern you saw across concepts and what the next lesson should address.
On `bank.json` keep every existing `created` and add RFC 3339 UTC
`created`/`updated` (for example `2026-11-14T12:00:00Z`) to new concepts,
variants and updated ones. Run `validate` until it prints `OK`.
