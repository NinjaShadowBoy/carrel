# Visual Guide: puml/sequence (.puml) — UML Sequence
Best for: protocols, RPC flows, distributed algorithms (2PC, Raft), API contracts.

Layout: 'left to right direction' rarely needed; keep ≤8 participants; use
'== Phase label ==' dividers to break long flows.

Participant types: actor  participant  boundary  control  entity  database  collections  queue
Arrows: ->  sync    ->>  async   -->  reply   ->x  lost   ->o  short
Activation: activate A / deactivate A / return msg  (or ++ / -- shorthand)
Autonumber: autonumber  (or autonumber "<b>[0]</b>" for styled)

Combined fragments (strict UML):
  alt/else   opt   loop   par/else   break   critical   group   ref over

Notes: note left of A  |  note right of A  |  note over A,B
Box:   box "Title" #LightBlue ... end box

Example:
  @startuml
  ' carrel: legend=focus:Who starts the exchange
  !include carrel.iuml
  autonumber
  actor       Client   <<focus>>
  participant Service
  database    DB

  Client  ->  Service : POST /order
  activate Service
    Service ->  DB      : INSERT order
    activate DB
    DB      --> Service : ok
    deactivate DB
    alt order valid
      Service --> Client : 201 Created
    else validation error
      Service --> Client : 400 Bad Request
    end
  deactivate Service

  loop heartbeat every 30 s
    Service -> DB : SELECT 1
  end
  @enduml
