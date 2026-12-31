# Visual Guide: puml/usecase (.puml) — UML Use Case
Best for: system boundaries, actor/use-case relationships, include/extend, top-level requirements.

Layout: 'left to right direction' when actors flank a wide system boundary.
Target ratio 0.75–2.2.

Primitives:
  actor "Name" as A                    — human or system actor
  rectangle "System" { ... }          — system boundary
  usecase "Do X" as UC1               — use case oval
  A --> UC1                           — association
  UC1 ..> UC2 : <<include>>           — mandatory inclusion
  UC3 ..> UC2 : <<extend>>            — conditional extension
  A2 <|-- A1                          — actor generalization

Stereotypes: <<focus>> on the primary use case; <<external>> on external actors.

Example:
  @startuml
  ' carrel: legend=focus:Main goal,external:Outside the system
  !include carrel.iuml
  left to right direction

  actor "Customer"      as C
  actor "Support Agent" as SA <<external>>

  rectangle "Order System" {
    usecase "Place Order"     as UC1 <<focus>>
    usecase "Validate Payment" as UC2
    usecase "Apply Coupon"     as UC3
    usecase "Handle Dispute"   as UC4
  }

  C  -->  UC1
  C  -->  UC4
  SA -->  UC4
  UC1 ..> UC2 : <<include>>
  UC3 ..> UC1 : <<extend>>
  @enduml
