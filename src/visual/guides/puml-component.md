# Visual Guide: puml/component (.puml) — UML Component
Best for: software architecture, module dependencies, provided/required interfaces.

Layout: 'left to right direction' for layered tiers; 'top to bottom direction' for
vertical stacks. Target ratio 0.75–2.2.

Key constructs:
  component "Name" as C1               — component box
  interface "IName" as I1              — interface (small square)
  portin  "in"  as p_in                — explicit in-port
  portout "out" as p_out               — explicit out-port
  C1 -  ( I1   lollipop (provided)
  C1 -) I1    socket    (required)
  C1 --> C2                            — usage dependency
  C1 ..> C2 : <<use>>                  — dashed dependency
  package "Layer" { ... }              — grouping
  node / database / cloud / folder / queue — deployment shapes

Stereotypes: <<focus>> on the central component; <<external>> on third-party.

Example:
  @startuml
  ' carrel: legend=focus:Core component,external:Third party
  !include carrel.iuml
  left to right direction

  package "Frontend" {
    component "Web App" as WA <<focus>>
  }
  package "Backend" {
    component "API Gateway" as GW
    component "Order Service" as OS
    database  "Orders DB"    as DB
  }
  cloud "Payment Provider" as PP <<external>>

  WA  -->  GW : HTTPS
  GW  -->  OS : gRPC
  OS  *--  DB
  OS  ..>  PP : <<use>>
  @enduml
