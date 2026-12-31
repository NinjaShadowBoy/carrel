# Visual Guide: puml/deployment (.puml) — UML Deployment
Best for: physical/cloud topology, execution environments, artifact placement, network links.

Layout: 'left to right direction' for wide topologies; nest execution environments
to show containment. Target ratio 0.75–2.2.

Key constructs:
  node     "Name" as N1               — execution environment / host
  device   "Name" as D1               — physical device
  artifact "app.jar" as A1            — deployable artifact
  cloud / database / frame / folder / storage / queue / stack — topology shapes
  N1 --> N2 : <<HTTPS>>               — communication link with stereotype
  N1 --> N2 : <<TCP/5432>>
  node "Host" { artifact "app.jar" }  — artifact inside node (containment)

Stereotypes: <<focus>> on the primary runtime node; <<external>> on external services.

Example:
  @startuml
  ' carrel: legend=focus:Main tier,external:Outside the data centre
  !include carrel.iuml
  left to right direction

  cloud "Internet" as NET <<external>> {
    node "CDN" as CDN
  }

  node "Data Centre" <<focus>> {
    node "Web Tier" {
      artifact "nginx.conf" as NGX
    }
    node "App Tier" {
      artifact "api-server.jar" as API
    }
    database "PostgreSQL" as PG
  }

  CDN --> NGX : <<HTTPS>>
  NGX --> API : <<HTTP/8080>>
  API --> PG  : <<TCP/5432>>
  @enduml
