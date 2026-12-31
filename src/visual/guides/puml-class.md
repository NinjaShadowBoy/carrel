# Visual Guide: puml/class (.puml) — UML Class & Interface
Best for: OOP domain models, metamodels (M0/M1/M2), design patterns, package structure.

Layout: 'left to right direction' for wide hierarchies; 'top to bottom direction' (default)
for shallow trees. Target aspect ratio 0.75–2.2.

Relationships (left side is source):
  <|--   inheritance (extends)       <|..   realization (implements)
  *--    composition                  o--    aggregation
  -->    directed association         ..>    dependency
Multiplicity: "1" *-- "*"  (quote if numeric)
Visibility:   + public  - private  # protected  ~ package

Stereotypes: <<focus>> <<ok>> <<warn>> <<danger>> <<external>>
Modifiers:   {abstract}  {static}  {readOnly}
Generics:    class Stack<T>

Example:
  @startuml
  ' carrel: legend=focus:Core abstraction
  !include carrel.iuml
  left to right direction

  package "collections" {
    abstract class Container<T> <<focus>> {
      {abstract} +size() : int
      {static}   +empty() : bool
    }
    interface Iterable<T> {
      +iterator() : Iterator<T>
    }
    class Stack<T> {
      -data : T[]
      +push(item : T) : void
      +pop() : T
    }
    enum Status {
      EMPTY
      PARTIAL
      FULL
    }
  }

  Container   <|--  Stack         : extends
  Iterable    <|..  Stack         : implements
  Container   *--   "1..*" Status : contains
  @enduml
