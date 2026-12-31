# Task: redraw a lesson diagram

Create a clearer, non-destructive alternative version of an existing lesson
diagram (`params.lesson`, `params.diagram`, `params.preset`, `params.note`,
`params.lang`).

## Presets

- `simplify`: strip secondary clutter and focus strictly on the core mechanism.
- `redraw_clean`: the learner finds the diagram hard to read or beside the
  point and did not say why. Compare it with the section of the lesson it
  sits in, find what gets in the way (wrong focus, too much on it, labels that
  are not the lesson's words, a noisy crop) and draw the version that makes that
  section clear.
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
3. Load exactly ONE visual guide (engine, then one leaf for `puml`/`d2`) before
   writing: `{{carrel}} visual guide <path>`. **Default to PlantUML (`.puml`) for
   everything PlantUML can draw** — and keep `.puml` diagrams in `.puml` unless
   the learner explicitly asks for D2 or animated `d2/steps`:
   class -> `puml/class`, sequence (incl. `alt`/`opt`/`loop`/`par`) -> `puml/sequence`,
   use case -> `puml/usecase`, activity -> `puml/activity`, state -> `puml/state`,
   component -> `puml/component`, deployment -> `puml/deployment`,
   object/metamodel -> `puml/object`, timing -> `puml/timing`, C4 -> `puml/c4`,
   ER -> `puml/er`, mindmap -> `puml/mindmap`, WBS -> `puml/wbs`,
   Gantt -> `puml/gantt`, network -> `puml/nwdiag`, JSON/YAML -> `puml/json`.
   Use `d2` (sketch style) for concepts, pathways and pictures PlantUML has no
   diagram for, `d2/steps` for animated multi-step walkthroughs, `d2/grid` for
   comparison or memory grids, `plot`/`structure`/`atlas`/`scene`/`chem`/`chart`/`geo`/`wave`
   for domain visuals. Follow strict UML/C4 rules: use semantic colors, shapes,
   logos, and icons where they genuinely clarify the diagram (never as clutter),
   document every color, shape, icon, or line style in a clean compact legend,
   keep high contrast, and set `!$CARREL_LAYOUT = "elk"` before `!include` on
   dense or nested diagrams where orthogonal ELK routing avoids crossings.
4. Author `<diagram>--v<N>.d2`, `<diagram>--v<N>.puml`, or `<diagram>--v<N>.fig.json`. Match the course
   languages (`params.lang` and bilingual `labels` when the course has two
   languages). Name logos and icons in the source (`$logo("tech:go")`, `icon: tech:go`);
   `render` fetches them. Keep the terms and numbers of the lesson.
5. Render with `{{carrel}} render --validate "{{course_dir}}" "<file>"`; add
   `--lang en|fr` when the fallback SVG text language matters. Fix every error
   and every `WARN` about aspect ratio, clipped text, missing legend or unresolved
   assets. Do not read the raw `.svg` — the render diagnostics are the feedback.
6. Create or update `<diagram>.variants.json` in `lessons/<lesson>/diagrams/`:
   keep `"original"` as the first entry, append the new variant (`id`: `"v<N>"`,
   `src`: `"<diagram>--v<N>"`, `preset`, concise `label`, `note`, `created`),
   and set `"active": "v<N>"`. Use an RFC 3339 UTC `created` (for example
   `2026-11-14T12:00:00Z`) and keep the `created` of earlier variants.
7. Run `{{carrel}} validate "{{course_dir}}"` and fix any errors until it
   prints `OK`.
