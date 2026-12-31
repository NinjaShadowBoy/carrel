# Visual Guide: puml/timing (.puml) — UML Timing
Best for: protocol timing, state durations, concurrent lifecycle, real-time constraints.

Layout: timing diagrams are always horizontal; keep ≤5 participants for readability.
Target ratio 0.75–2.2 — add more participants over shrinking the time axis.

Participant types:
  robust   "Name" as P   — multi-state lane (box segments)
  concise  "Name" as P   — compact value-change lane
  clock    "CLK"  as C   — periodic clock signal
  binary   "IRQ"  as B   — 0/1 signal

Time axis:
  @0  @+50  @100          — absolute / relative timestamps
  Web is Idle             — state change at current time
  Web -> App : req        — message between participants

Constraints:
  @100 <-> @+50 : {50 ms} — timing constraint annotation
  highlight 100 to 200    — shaded region

Stereotypes: declare with 'robust' participant; use <<focus>> on the critical lane.

Example:
  @startuml
  !include carrel.iuml

  robust  "Web Browser"  as Web
  concise "App Server"   as App
  binary  "DB busy"      as DB

  @0
  Web is Idle
  App is Idle
  DB  is 0

  @50
  Web is Waiting
  Web -> App
  App is Handling

  @75
  DB  is 1

  @125
  DB  is 0
  App -> Web
  App is Idle

  @150
  Web is Idle

  highlight 75 to 125
  @enduml
