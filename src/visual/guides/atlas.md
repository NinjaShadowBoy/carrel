# Visual Guide: atlas (.fig.json)
Best for ANY real-world spatial, natural, scientific, cartographic, historical,
artistic, or engineering plate (with optional normalized [0..1] callout pins):
  - Biology, Medicine & Anatomy (organs, body cavities, cells, histology, botany, zoology)
  - Physical Geography & Earth Science (topography, relief, river basins, Köppen climate,
    plate tectonics, volcanoes, rock/water cycles, sub-national maps)
  - Astronomy & Space (H-R diagram, solar system, lunar phases, orbital mechanics, galaxies)
  - Art History, Architecture & History (paintings, cathedral plans/cutaways, historical
    maps, archaeological artifacts, battle maps)
  - Mechanical / Civil Engineering (cutaways: 4-stroke engine, jet turbine, trusses, bridges)
NEVER substitute a box-tree (puml/wbs) or text grid (d2/grid) for ANY real-world
spatial diagram, relief map, anatomical structure, or physical cutaway!
Render:   carrel render diagrams/<name>.fig.json  ->  diagrams/<name>.svg 

3-step workflow for ANY spatial / real-world plate:
  1. Find a real open-licensed plate or map FIRST:
     - Wikimedia Commons open-licensed diagrams, maps, artworks & cutaways:
         carrel asset search --pack wiki "<topic>"
       Sample queries:
         carrel asset search --pack wiki "Cameroon physical map"
         carrel asset search --pack wiki "body cavities"
         carrel asset search --pack wiki "plate tectonics subduction"
         carrel asset search --pack wiki "Gothic cathedral cross section"
         carrel asset search --pack wiki "Hertzsprung Russell diagram"
         carrel asset search --pack wiki "four stroke engine diagram"
       Returns open-licensed Wikimedia Commons SVGs/PNGs/JPEGs (`wiki:<Filename>`).
       (Large SVGs >1 MB are auto-fetched as crisp 1200px PNGs.)
     - Individual organs, cells, immunology, microbiology (Servier Medical Art / Bioicons):
         carrel asset search --pack servier "<organ>"
         carrel asset search --pack bio "<structure>"
     - Or pick one of the 100 bundled bio plates (15 anchored templates below + 85 real
       Servier/Bioicons plates like bio-brain, bio-heart, bio-lung, bio-kidney,
       bio-liver, bio-stomach, bio-intestine, bio-musculature, bio-mitosis,
       bio-meiosis, bio-antibody, bio-cell-complete, bio-neurons, bio-skin).
     A photo shows a thing, not how it works: for forces, flow or structure search for a
     "cross section", "cutaway" or "diagram", and pin the path in numbered order.
  2. Embed it in an atlas .fig.json using "source" (accepts a local .svg/.png/.jpg
     OR directly a "wiki:...", "servier:...", "bio:...", "med:...", or "https://..."
     spec, which carrel render auto-downloads and caches into diagrams/assets/!).
     For example, inside spec: "source": "wiki:Cameroon_physical_map.svg" or
     "source": "wiki:Cameroon_map_Lambert-AEA_topographic_with_regions-blank.svg" with "pins": [...].
  3. Add normalized [0..1] callout "pins" on BLANK/unlabeled maps & plates (pins
     map directly onto the image's exact aspect-fitted rectangle, origin top-left),
     OR omit pins when the Wikimedia plate is already cleanly labeled. Always
     record the license credit in "credits", next to "spec":
       "credits": [{"asset": "wiki:File.svg", "author": "...", "license": "CC BY-SA 4.0", "url": "https://..."}]
     (a downloaded wiki:/servier:/bio: plate is credited for you).

Pins & callouts use NORMALIZED [0..1] coordinates, origin top-left, so you never
guess raw SVG pixels: 'pins: [{"id":"p1","at":[0.62,0.34],"label":{...}}]'
and 'callouts[].target / .anchor' are normalized the same way.

Spec keys:
  template:   any of the 100 bundled plate IDs (15 anchored below + 85 bio-* plates)
  source:     custom plate: local .svg/.png/.jpg OR auto-resolved wiki:/servier:/bio:/med:/https:// spec
  pins:       [{"id": "p1", "at": [x, y], "label": {...}, "tone": "focus", "side?": "left|right"}]
  dim_others: true (optional; dims non-highlighted regions on anchored templates)
  highlights: [{"region": "<region-id>", "tone": "focus|ok|warn|bad|cat-1..cat-6"}]
  callouts:   [{"id": "c1", "region": "<region-id>", "label": {"en":"...","fr":"..."}, "tone": "focus", "term?": "..."}]

15 region-annotated templates & exact region IDs:
  animal-cell:        plasma-membrane, cytoplasm, nucleus, nucleolus, mitochondria, rough-er, smooth-er, golgi, lysosome, ribosome, centrosome
  plant-cell:         cell-wall, plasma-membrane, central-vacuole, chloroplast, nucleus, mitochondria, golgi, er, plasmodesmata
  prokaryote-cell:    capsule, cell-wall, plasma-membrane, nucleoid, plasmid, ribosome, flagellum, pili
  human-heart:        right-atrium, right-ventricle, left-atrium, left-ventricle, aorta, vena-cava, pulmonary-artery, pulmonary-vein, septum, tricuspid-valve, mitral-valve
  human-brain:        frontal-lobe, parietal-lobe, temporal-lobe, occipital-lobe, cerebellum, brainstem, corpus-callosum, thalamus, hypothalamus, hippocampus
  neuron:             dendrites, soma, nucleus, axon-hillock, axon, myelin-sheath, nodes-of-ranvier, schwann-cell, axon-terminals
  nephron:            glomerulus, bowman-capsule, proximal-tubule, loop-of-henle, distal-tubule, collecting-duct, afferent-arteriole, efferent-arteriole
  respiratory-system: nasal-cavity, pharynx, larynx, trachea, bronchi, bronchioles, alveoli, right-lung, left-lung, diaphragm
  digestive-system:   esophagus, stomach, liver, gallbladder, pancreas, small-intestine, large-intestine, rectum
  dna-structure:      sugar-phosphate-backbone, adenine, thymine, guanine, cytosine, hydrogen-bonds, five-prime, three-prime, major-groove, minor-groove
  cell-membrane:      phospholipid-bilayer, hydrophilic-head, hydrophobic-tail, integral-protein, channel-protein, peripheral-protein, cholesterol, glycoprotein, glycolipid
  mitochondrion:      outer-membrane, inner-membrane, cristae, matrix, intermembrane-space, atp-synthase, mitochondrial-dna, ribosomes
  chloroplast:        outer-membrane, inner-membrane, stroma, thylakoid, granum, lamella, starch-granule, chloroplast-dna
  synapse:            presynaptic-terminal, synaptic-vesicles, neurotransmitter, synaptic-cleft, postsynaptic-membrane, receptors, calcium-channels, reuptake-transporter
  sarcomere:          z-disc, a-band, i-band, h-zone, m-line, actin-thin, myosin-thick, titin

The templates are clean cutaways, already coloured, and human-heart shows the direction
of the blood. Give callouts for the parts the lesson explains, in its own words and
numbered when the lesson follows a path ("1 Vena cava"); "detail" adds a short second
line. Without callouts every part gets its plain English name and a warning.

Example (diagrams/cell-energy.fig.json):
  {
    "version": 1, "engine": "atlas",
    "title": {"en": "Mitochondria in an animal cell", "fr": "Mitochondries dans une cellule animale"},
    "spec": {
      "template": "animal-cell", "dim_others": true,
      "highlights": [{"region": "mitochondria", "tone": "focus"}],
      "callouts": [{"id": "c-mito", "region": "mitochondria", "label": {"en": "Mitochondria", "fr": "Mitochondrie"}, "tone": "focus"}]
    }
  }
