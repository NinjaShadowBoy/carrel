# Visual Guide: puml/wbs (.puml) — Work Breakdown Structure
Best for: project decomposition, task trees, hierarchical deliverable maps.
Render:   carrel render diagrams/<name>.puml  ->  diagrams/<name>.svg

Tags:
  @startwbs ... @endwbs
  !include carrel.iuml

Hierarchy: same asterisk-depth rule as MindMap.
  *   root (one only)
  **  workpackage
  *** task / deliverable

Leaf direction (compact layout):
  ***< item          ' hangs on the left of its parent
  ***> item          ' hangs on the right of its parent (default)
  The arrow goes right after the stars, before the space.

Boxless node (no border):
  **_ label

Stereotypes:
  ** item <<focus>>  ' orange
  ** item <<ok>>     ' green (done)

Pitfalls:
  - WBS trees grow wide fast; keep depth ≤ 4 and use ***< / ***> leaves
    to balance left/right, keeping ratio 0.75–2.2.
  - Unlike MindMap, WBS has no 'left side' keyword — use ***< / ***> on leaves instead.

Example (diagrams/project-wbs.puml):
  @startwbs
  ' carrel: legend=focus:In progress,ok:Done
  !include carrel.iuml
  * Distributed DB Project
  ** Design <<focus>>
  ***< Schema
  ***> API contract
  ** Implementation
  *** Query engine
  *** Replication
  ** Testing <<ok>>
  ***_ unit suites
  ***_ integration
  ** Release
  @endwbs
