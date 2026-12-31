# Visual Guide: assets — real logos, icons, pictures and plates
Name an asset in the diagram and Carrel downloads, checks and embeds it:
  PlantUML:  "$logo("tech:kubernetes")\nCluster"   C4: $sprite=$logo("tech:go")
  D2:        icon: tech:kubernetes                  (quote it when it has a #colour)
  scene:     "asset": "illus:car"                   atlas: "source": "wiki:Body_cavities.svg"
A missing asset is left out with a WARN; the diagram is still drawn.

Packs:
  logo:    Official logo of any product, company, institution or project, e.g.
           logo:docker, logo:postgresql, "logo:CERN", "logo:World Health Organization".
           Looks in tech brand sets first, then the official logo on Wikidata.
  tech:    Languages, databases, tools (Devicon, Simple Icons)
  infra:   AWS, GCP, Azure and Kubernetes service icons
  ui:      Roles and generic ideas (Lucide): user, server, scale, gavel, lock, leaf
  illus:   Coloured pictures of things: car, train, planet, heart, tree, bank, factory
  bio:     Cells, molecules, organisms (Bioicons)      servier: medical art (CC BY)
  med:     Clinical symbols                            elec: IEC electrical symbols
  geo:     Weather and map symbols                     wiki: any Wikimedia Commons file

Find several at once (one line per word, best match first):
  carrel asset find kubernetes postgresql "message queue" kidney supreme-court
Look inside one pack: carrel asset search --pack bio mitochondria
Colour a one-colour icon: ui:server#2563eb. Never recolour a logo.
Use a logo only for the product the lesson names. Put credits that render
prints ("credit the icon ...") in the figure's caption.
