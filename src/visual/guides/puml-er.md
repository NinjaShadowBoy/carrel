# Visual Guide: puml/er (.puml) — Entity-Relationship (Crow's foot)
Best for: relational schemas, FK relationships, conceptual/logical ER models.
Render:   carrel render diagrams/<name>.puml  ->  diagrams/<name>.svg

Setup:
  !include carrel.iuml
  hide circle                      ' cleaner look without the entity circle
  left to right direction          ' keeps a chain of tables wide, not tall

Entity syntax:
  entity "TableName" as alias {
    * id   : INT   <<PK>>
    --
    * fk   : INT   <<FK>>
    col    : TEXT
  }
  ' * = NOT NULL; -- separates key from non-key columns

Crow's foot cardinalities:
  ||--o{   one-to-many (zero or more)
  |o--||   zero-or-one to exactly one
  ||--|{   one to one-or-more
  }o--o{   many (zero+) to many (zero+)

Pitfalls:
  - Keep relationship names short.
  - Avoid deep nesting — keep diagram to 4–8 entities for ratio 0.75–2.2.
  - Quote table names with spaces: entity "Order Line" as ol { ... }

Example (diagrams/schema.puml):
  @startuml
  !include carrel.iuml
  hide circle
  left to right direction

  entity "User" as u {
    * id   : INT   <<PK>>
    --
    * email : TEXT
    * org_id : INT <<FK>>
  }
  entity "Organisation" as o {
    * id   : INT   <<PK>>
    --
    name   : TEXT
  }
  entity "Order" as ord {
    * id      : INT   <<PK>>
    --
    * user_id : INT   <<FK>>
    total     : DECIMAL
  }

  o ||--o{ u   : "has"
  u ||--o{ ord : "places"
  @enduml
