# Visual Guide: puml/mindmap (.puml) — MindMap
Best for: concept maps, topic overviews, brainstorming, hierarchical breakdowns.
Render:   carrel render diagrams/<name>.puml  ->  diagrams/<name>.svg

Tags:
  @startmindmap ... @endmindmap
  !include carrel.iuml

Hierarchy: indentation depth = asterisk count.
  *   root node (one only)
  **  second level
  *** third level

Layout direction:
  left side          ' everything that follows grows left; default is right

Boxless leaf (annotation/note, no border):
  **_ free note

Stereotypes (styled by carrel.iuml):
  ** topic <<focus>>   ' orange accent
  ** topic <<ok>>      ' green

Pitfalls:
  - Exactly one * root required; two * roots cause a parse error.
  - Mix left side / (default right) blocks to get balanced horizontal spread;
    an all-right tree gets too tall — target ratio 0.75–2.2.
  - Stereotypes must be on the same line as the node label.

Example (diagrams/consistency.puml):
  @startmindmap
  ' carrel: legend=focus:Strongest guarantee,ok:Good compromise
  !include carrel.iuml
  * Consistency Models
  ** Strong
  *** Linearisability <<focus>>
  *** Sequential
  left side
  ** Weak
  *** Eventual
  ***_ "read your writes"
  ** Session <<ok>>
  *** Monotonic read
  *** Monotonic write
  @endmindmap
