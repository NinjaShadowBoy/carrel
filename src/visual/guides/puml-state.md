# Visual Guide: puml/state (.puml) — UML State Machine
Best for: protocol state machines, entity lifecycle, concurrent regions, history.

Layout: default (top to bottom) for most; 'left to right direction' for a short chain only.
Target ratio 0.75–2.2.

Key constructs:
  [*] --> S1                           — initial pseudostate
  S1 --> [*]                           — final state
  state "Label" as S1                  — named state
  S1 : entry / action                  — entry action
  S1 : exit  / action                  — exit action
  S1 : do    / activity                — do activity
  S1 --> S2 : Event [guard] / action   — guarded transition
  state Composite { S1 --> S2 }        — composite state
  state Composite { S1 \n -- \n S3 }   — concurrent regions (-- separator)
  state c <<choice>>                   — choice pseudostate
  state f <<fork>>  / state j <<join>> — fork / join
  S1 --> [H]                           — shallow history
  S1 --> [H*]                          — deep history

Stereotypes: put <<focus>> on a state declaration, e.g. state Shipped <<focus>>.
Mark the initial [*] once: declare the first transition first.

Example:
  @startuml
  ' carrel: legend=focus:Goal state
  !include carrel.iuml
  state Shipped <<focus>>
  [*]      --> Idle
  Idle     --> Processing : submit [valid] / log
  Idle     --> Rejected   : submit [invalid]
  Processing --> Shipped  : fulfil
  Processing --> Failed   : timeout / notify

  state Processing {
    [*]        --> Reserving
    Reserving  --> Charging
    Charging   --> Dispatching
    Dispatching --> [*]
  }

  Shipped  --> [*]
  Rejected --> [*]
  Failed   --> Idle : retry [attempt < 3]
  Failed   --> [*]  : retry [attempt >= 3]
  @enduml
