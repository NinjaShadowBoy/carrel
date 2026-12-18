# Task: redraw a lesson diagram

Create a clearer, non-destructive alternative version of an existing lesson
diagram (`params.lesson`, `params.diagram`, `params.preset`, `params.note`,
`params.lang`).

## Presets

- `simplify`: strip secondary clutter and focus strictly on the core mechanism.
- `redraw_clean`: turn a noisy PDF crop or dense figure into a crisp native
  `d2` or `structure` diagram.
- `step_by_step`: annotate numbered causal steps (`1 -> 2 -> 3`); use `d2/steps`
  when the steps should animate into one SVG.
- `custom`: follow `params.note` closely.

## Steps

1. Work from the lesson text, the existing diagram source (`Context.source`),
   the existing variants (`Context.variants`) and the glossary terms already
   provided in `# Input` / `Context`. Do not re-read those files; open course
   pages again only to check a fact or label you cannot resolve from them.
2. Never overwrite the original `<diagram>.*` files. Use `Context.variants` to
   pick the next free `--v<N>` suffix (`<diagram>--v2`, `<diagram>--v3`, ...).
   Open `variants.json` only when you are about to edit it in step 6.
3. Load the relevant visual guide before writing:
   `{{carrel}} visual guide <path>`. Default to D2 (`.d2`) for architectures,
   C4 (`d2/c4`), sequences (`d2/sequence`), ER (`d2/er`), UML (`d2/uml`),
   animated multi-step walkthroughs (`d2/steps`), and comparison/memory grids
   (`d2/grid`); use `structure` for timelines, pyramids, stacks, or strata; use
   `crop` only when keeping an irreplaceable PDF figure. Use semantic colors
   and shapes where they clarify the diagram, add a compact legend on C4
   diagrams, and keep high contrast.
4. Author `<diagram>--v<N>.d2` or `<diagram>--v<N>.fig.json`. Match the course
   languages (`params.lang` and bilingual `labels` when the course has two
   languages).
5. Render with `{{carrel}} render --validate "{{course_dir}}" "<file>"`; add
   `--lang en|fr` when the fallback SVG text language matters. Fix every error
   and every `WARN` about aspect ratio, clipped text, or missing legend. Do not
   read the raw `.svg` — the render diagnostics are the feedback.
6. Create or update `<diagram>.variants.json` in `lessons/<lesson>/diagrams/`:
   keep `"original"` as the first entry, append the new variant (`id`: `"v<N>"`,
   `src`: `"<diagram>--v<N>"`, `preset`, concise `label`, `note`, `created`),
   and set `"active": "v<N>"`. Use an RFC 3339 UTC `created` (for example
   `2026-11-14T12:00:00Z`) and keep the `created` of earlier variants.
7. Run `{{carrel}} validate "{{course_dir}}"` and fix any errors until it
   prints `OK`.
