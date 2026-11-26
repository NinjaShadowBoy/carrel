# Task: sort new course files by role

Files appeared in the course folder. Decide what each one is, so later tasks
know what to build lessons on. Skip the mission, the formats spec and
`validate`: you write no file, you return JSON.

In the context (the input at the end of this prompt), `pending` lists the files to decide, with a guess from their name (folders
with many files are folded: `folder/ (N files: ...)`). `decided` shows the
roles already set, for context; do not change them.

## Roles

- `course`: lecture material from the teacher: slides, handouts, course
  notes, chapters. The source of truth for lessons.
- `exercise`: material the teacher gives to practise or assess: TD/TP/lab
  subjects, starter code and skeletons, Makefiles and data handed out,
  official corrections, past exams.
- `notes`: the learner's own notes on the course (taken in class, summaries,
  cheat sheets).
- `work`: what the learner produced: their answers, code they wrote,
  reports, figures and results of their experiments.
- `ignore`: generated or irrelevant: build output, logs, binaries, archives,
  IDE files, drafts and scratch files, duplicates.

## How

1. Decide from the paths first. Course structure, file names and folders
   usually say enough.
2. When a name is ambiguous (a PDF named after a person, a README in a lab
   folder, a code file that may be starter code or the learner's), look at
   its first lines in `peek` (first page of PDFs, first lines of text and
   code files, for up to 20 files). You cannot open files: decide from the
   paths and `peek`. A report with the learner's
   name on it is `work`; a subject with "TP", "Lab" or questions to answer is
   `exercise`. Starter code is `exercise` only if it is clearly handed out
   (untouched skeleton, `TODO` stubs); code the learner wrote is `work`.
3. Prefer one rule per folder when a whole folder has one role
   (`lab1/build/` -> `ignore`), plus file rules for the exceptions inside it
   (`lab1/README.md` -> `exercise`). A file rule beats a folder rule.
4. Cover every pending file, with a file or a folder rule. Paths are
   relative to the course folder, exactly as listed; folder rules end with
   `/`.

Return the JSON object only: `rules` and a one-sentence `summary` for the
learner (what arrived, e.g. "2 new lecture PDFs and the TP3 subject").
