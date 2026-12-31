# Visual Guide: puml (.puml) — the default for every diagram PlantUML has
Best for: ALL UML 2.x (class, sequence, use case, activity, state, component,
deployment, object, timing), C4, ER, mindmap, WBS, Gantt, network, JSON/YAML.
Render:   carrel render diagrams/<name>.puml  ->  diagrams/<name>.svg + WARN lines

What Carrel adds for you:
  - Its style (clean slate ink on white). Do not write skinparam or colours.
  - A colour legend. Name each colour you use, in the lesson's words:
      ' carrel: legend=focus:Elected leader,danger:Crashed node
    Without this line the legend only says "Main idea", and render WARNs.
    Write your own "legend right ... endlegend" to explain arrows or line styles.
Colours, on any element, when they mean something:
  <<focus>> orange | <<primary>> blue | <<ok>> green | <<warn>> amber |
  <<danger>> red | <<muted>> <<external>> grey

Real logos and icons, anywhere text goes:
  component "$logo("tech:kubernetes")\nCluster" as k8s
  database  "$logo("tech:postgresql", 48)\nOrders" as db        ' size in pixels
  Container(api, "API", "Go", "", $sprite=$logo("tech:go"))      ' in C4
  Carrel downloads and embeds them. Packs and search: carrel visual guide assets.
  Use a logo when the lesson names that product, an icon for a role (ui:user).

Make it explain, not decorate:
  - One question per figure. About 12 boxes at most; split a bigger one.
  - Every box and arrow uses a term of the lesson. Label arrows with what moves
    or happens ("vote", "SQL", "ack"), not "uses".
  - Show the worked example of the lesson (same names, same numbers).
  - Aim for a width/height ratio of 0.75 to 2.2 ('left to right direction').
  - Crossing lines on a nested diagram: use the other layout engine, with
      !$CARREL_LAYOUT = "elk"
      !include carrel.iuml

Then load ONE leaf: carrel visual guide puml/<leaf>
  UML:    puml/class | puml/sequence | puml/usecase | puml/activity | puml/state |
          puml/component | puml/deployment | puml/object | puml/timing
  Others: puml/c4 | puml/er | puml/mindmap | puml/wbs | puml/gantt | puml/nwdiag | puml/json
