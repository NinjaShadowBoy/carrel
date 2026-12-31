# Visual Guide: puml/c4 (.puml) — C4-PlantUML architecture
Best for: system context (C1), container (C2), component (C3) views with Font Awesome
sprites, varied shapes, and a hand-written legend.
Render:   carrel render diagrams/<name>.puml  ->  diagrams/<name>.svg

Include & layout:
  !include carrel-c4.iuml          ' always first; sets colours, tags, $ico(), $key_*
  LAYOUT_LEFT_RIGHT()              ' or LAYOUT_TOP_DOWN() — keep ratio 0.75–2.2

Elements:
  Person(alias, "Label", "Desc", $sprite=$ico("user", $C_PERSON))
  System(alias, "Label", "Desc", $sprite=$ico("server", $C_SYSTEM))
  System_Ext(alias, "Label", "Desc")                     ' grey external
  Container(alias, "Label", "Tech", "Desc", $sprite=$ico("server", $C_CONTAINER))
  ContainerDb(alias, "Label", "Tech", "Desc", $sprite=$ico("database", $C_CONTAINER))
  ContainerQueue(alias, "Label", "Tech", "Desc", $sprite=$ico("stream", $C_CONTAINER))
  Component(alias, "Label", "Tech", "Desc")

Shapes & tags (optional extras):
  $baseShape="cloud"               ' on Container/System: renders as cloud outline
  $baseShape="folder"              ' renders as folder
  $tags="focus"                    ' orange accent — use on 1–2 elements
  $tags="optional"                 ' dashed border + dashed relations

Boundaries:
  System_Boundary(alias, "Label") { ... }
  Container_Boundary(alias, "Label") { ... }

Relations:
  Rel(from, to, "label")           ' default direction
  Rel_D(from, to, "label")         ' force down
  Rel_R(from, to, "label")         ' force right
  Rel(from, to, "label", $tags="optional")

Legend (NEVER use SHOW_LEGEND() — it uses missing glyphs):
  legend right
    $key_title("Key")
    $key_section("Borders")
    $key_colour($C_PERSON,    "Person")
    $key_colour($C_CONTAINER, "Container")
    $key_colour($C_FOCUS,     "Focus")
    $key_icon("database",     $C_CONTAINER, "Database")
    $key_line("- - -",        "Optional")
  endlegend

Real logos: $sprite=$logo("tech:postgresql") fetches the official logo (see puml).

Pitfalls: !pragma layout smetana already set by carrel-c4.iuml — do not repeat it.
Ratio fix: use LAYOUT_LEFT_RIGHT() or add Rel_R() to widen a tall diagram.

Legend: made for you when you write none. Write your own, as below, to say what
the focus tag or a dashed line means in this lesson.

Example (diagrams/arch.puml):
  @startuml
  !include carrel-c4.iuml
  LAYOUT_LEFT_RIGHT()
  Person(dev, "Developer", "Uses CLI", $sprite=$ico("user", $C_PERSON))
  System_Boundary(svc, "My Service") {
    Container(api, "API Server", "Go", "REST", $sprite=$ico("server", $C_FOCUS), $tags="focus")
    ContainerDb(db, "Postgres", "SQL", "Stores data", $sprite=$logo("tech:postgresql"))
  }
  System_Ext(ext, "Auth Provider", "OAuth 2.0")
  Rel_R(dev, api, "HTTPS")
  Rel_D(api, db,  "SQL")
  Rel_R(api, ext, "JWT verify", $tags="optional")
  legend right
    $key_title("Key")
    $key_colour($C_FOCUS,     "Core focus")
    $key_colour($C_CONTAINER, "Container")
    $key_line("- - -",        "Optional")
  endlegend
  @enduml
