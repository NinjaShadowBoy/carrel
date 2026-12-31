# Visual Guide: puml/object (.puml) — UML Object & Instance
Best for: M0 instance snapshots, metamodel levels (M0/M1/M2), worked examples,
concrete state of a domain model at a point in time.

Layout: 'left to right direction' for instance chains; group by metalevel with package.
Target ratio 0.75–2.2.

Key constructs:
  object "id : Type" as o1 { attr = val }  — object instance
  map "Name" as m1 { key => value }        — map object (hashtable view)
  diamond                                  — multi-way link anchor
  o1 --> o2 : roleName                     — association link
  o1 ..> o2 : <<instanceOf>>               — metalevel link
  package "M1 — Model" { ... }             — metalevel grouping

Stereotypes: <<focus>> on the instance under discussion; <<muted>> for context objects.

Example:
  @startuml
  ' carrel: legend=focus:Class being instantiated
  !include carrel.iuml
  left to right direction

  package "M1 — Class model" {
    object "Order : Class" as OC <<focus>> {
      status : String
    }
    object "LineItem : Class" as LIC {
      qty : int
    }
  }

  package "M0 — Runtime snapshot" {
    object "o1 : Order" as o1 {
      status = "PENDING"
    }
    object "li1 : LineItem" as li1 {
      qty = 2
    }
    object "li2 : LineItem" as li2 {
      qty = 1
    }
  }

  o1  *--  li1 : items
  o1  *--  li2 : items
  o1  ..>  OC  : <<instanceOf>>
  li1 ..>  LIC : <<instanceOf>>
  @enduml
