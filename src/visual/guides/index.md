Carrel visual guides. Run: carrel visual guide <topic> [<topic>...]

Is it a picture of something real (organ, map, building, machine)?  atlas
Does PlantUML have a diagram for it?  puml, then its leaf:
  puml/class       classes, interfaces, inheritance, composition
  puml/sequence    messages in order: protocols, calls, 2PC, Raft
  puml/usecase     actors and goals, system boundary
  puml/activity    algorithm or process with branches, loops, lanes, parallel work
  puml/state       states and transitions: TCP, locks, life cycles
  puml/component   software parts and their interfaces
  puml/deployment  machines, clouds, what runs where
  puml/object      one concrete situation: instances and their values
  puml/timing      states and signals against a time axis
  puml/c4          C4 context, container and component views
  puml/er          tables, keys, cardinalities
  puml/mindmap     overview of a topic
  puml/wbs         breaking a whole into parts
  puml/gantt       schedule
  puml/nwdiag      subnets, addresses, routers
  puml/json        JSON or YAML data, syntax trees
Is it a quantity, a formula, a subject with its own notation?
  plot             curves: maths, economics, physics, distributions
  chart            measured data: bars, lines, scatter, box plots
  structure        timelines, pyramids, stacks, strata
  scene            forces, optics, mechanics, electrical circuits
  chem             molecules and reactions
  wave             logic timing, registers, packet headers
  geo              countries, borders, routes, choropleths
  crop             a figure of the course that cannot be redrawn
Everything else, in sketch mode:
  d2               concepts with pictures, pathways, cause and effect
  d2/steps         one figure that changes step by step
  d2/grid          layers, memory maps, side-by-side comparisons
  anatomy          quantities or objects that move and change, in lesson text
Logos, icons and pictures for any of them:  assets

Render many files at once: carrel render <files or folders>. It prints the size
and WARN lines for each. Act on those; never read the .svg.
