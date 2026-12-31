# Visual Guide: puml/gantt (.puml) — Gantt / project schedule
Best for: project timelines, sprint plans, critical paths, milestone charts.
Render:   carrel render diagrams/<name>.puml  ->  diagrams/<name>.svg

Tags:
  @startgantt ... @endgantt
  !include carrel.iuml

Core directives:
  Project starts 2024-09-02
  [Task name] lasts 5 days
  then [Next task] lasts 3 days        ' sequential shorthand
  [Task2] starts at [Task1]'s end
  [Task2] starts 2024-09-10

Milestones:
  [Release v1] happens at [Final task]'s end
  [Kickoff] happens 2024-09-02

Phase separators:
  -- Phase 1 --                        ' horizontal divider between task groups

Colour:
  [Task name] is colored in #A9DCF0
  [Critical task] is colored in #FFB347

Pitfalls:
  - Avoid >15 tasks without phase separators — the chart becomes unreadable.
  - 'then' chains break if the previous task name has a typo; check exact names.
  - Target ratio 0.75–2.2: more than ~8 weeks wide or ~12 tasks tall needs scaling.
  - No !include before @startgantt — place !include on the first line inside the block.

Example (diagrams/sprint.puml):
  @startgantt
  !include carrel.iuml
  Project starts 2024-10-01
  -- Design --
  [Requirements] lasts 3 days
  then [Architecture] lasts 4 days
  [Kickoff] happens 2024-10-01
  -- Implementation --
  [Backend API] starts at [Architecture]'s end
  [Backend API] lasts 7 days
  [Frontend] starts at [Architecture]'s end
  [Frontend] lasts 6 days
  [Backend API] is colored in #A9DCF0
  -- Release --
  [Integration] starts at [Backend API]'s end
  [Integration] lasts 3 days
  [v1.0] happens at [Integration]'s end
  @endgantt
