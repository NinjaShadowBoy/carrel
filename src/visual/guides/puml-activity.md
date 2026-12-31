# Visual Guide: puml/activity (.puml) — UML Activity (modern beta syntax)
Best for: algorithms, business processes, concurrent flows, swimlane workflows.
NEVER use legacy (*) syntax — always use the modern beta syntax below.

Layout: default top-to-bottom is usually fine; use swimlanes to widen wide flows.
Target ratio 0.75–2.2.

Key constructs:
  start / stop / end / kill / detach
  :Action label;                              — action node
  if (condition?) then (yes) ... else (no) ... endif
  switch (x?) / case (val) ... endswitch
  while (cond?) is (yes) ... endwhile (no)
  repeat ... repeat while (cond?) is (yes) not (no)
  fork ... fork again ... end fork            — parallel split/join
  |Swimlane Name|                             — partition by role; the first one goes BEFORE start
  partition "Phase" { ... }
  note right / note left

Stereotypes: <<focus>> on the critical path action.

Example:
  @startuml
  ' carrel: legend=focus:Critical step,warn:Refused
  !include carrel.iuml
  |Client|
  start
  :Submit Order;

  |Server|
  if (Cart empty?) then (yes)
    :Return 400; <<warn>>
    stop
  else (no)
  endif

  fork
    :Reserve inventory;
  fork again
    :Charge payment; <<focus>>
  end fork

  while (retry < 3?) is (yes)
    :Confirm with warehouse;
  endwhile (no)

  repeat
    :Send notification;
  repeat while (ack received?) is (no) not (yes)

  |Client|
  :Display confirmation;
  stop
  @enduml
