# Task: write a reference sheet

Write `reference/<slug>.{{primary_language}}.md`: a one-page cheat sheet on
`params.topic`, built from the lessons that cover it and their sources. Those
lessons and the glossary terms are already in `# Input` / `Context` — do not
re-read them.

A reference sheet is what the learner opens the night before the exam:
definitions, rules, formulas, algorithms as numbered steps, tables that
compare close concepts, one small diagram if it saves words, and common traps.
For that diagram, use `puml` by default for anything PlantUML can draw (all UML
2.x diagrams, C4, ER, mindmap, WBS, Gantt, network, JSON/YAML); use `d2` only
for comparison/memory grids or animated walkthroughs. No narrative, no quizzes. Every item cites its
lesson or source page. Use the glossary terms exactly.

Run `validate` until it prints `OK`.
