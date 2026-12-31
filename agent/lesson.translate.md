# Task: translate a lesson

Translate `lessons/<params.lesson>/lesson.<source>.md` (the language that
exists) into `lesson.<params.to>.md` in the same folder. The lesson text and
glossary terms are already in `# Input` / `Context` — do not re-read them.

- Translate meaning, not words. The result must read as if a teacher of the
  subject wrote it in the target language.
- Keep the structure identical: same headings in the same order, same quiz
  and diagram blocks in the same places, same quiz `id`s, same `key`s, same
  `source:` links. Translate the text fields inside quiz blocks,
  including `terms` and `options` in the same order. Keep all numeric fields.
  In `alera` blocks translate the title, element names, arrow labels, `@flow`
  names and `@info` text, but keep aliases and keywords.
  In `anatomy` blocks translate title, unit, labels, details and legend texts,
  and keep ids, kinds, places, values, states and flow.
- Technical terms: use the term the course materials use in that language;
  `glossary.json` gives both. The first time a term appears, put the other
  language's term in parentheses.
- Diagrams stay as they are (do not translate `.puml` files).
- Fill the missing language in `lesson.json` `title` and in this lesson's
  syllabus entry (`title`, `summary`).

Run `validate` until it prints `OK`.
