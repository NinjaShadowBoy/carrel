# Visual Guide: scene (.fig.json)
Best for: physics free-body/optics diagrams and IEC electrical/logic circuit schematics.
Render:   carrel render diagrams/<name>.fig.json  ->  diagrams/<name>.svg

Modes (spec.mode):
  physics  width?, height?, bounds? ([xmin, ymin, xmax, ymax], default [0,0,10,6]),
           grid?, axes?, elements: [{id?, type, label_id?, label?, tone?, term?, ...}]
           element types:
             block | rect      (x, y, w, h, rot?, anchor?: center|bottom-left|bottom|top-left)
             image             (x, y, w, h, asset?: illus:set/name | src?: relative.svg, flip?: x, anchor?)
             circle | mass     (x, y, r?)
             incline | polygon (points: [[x,y], ...] >= 3)
             vector            (from: [x,y], to: [x,y], dashed?)
             ray               (points: [[x,y], ...] >= 2, dashed?)
             lens              (x, y, height?, kind?: "convex|concave", focal?)
             mirror            (x, y, height?, kind?: "flat|concave|convex")
             spring            (from: [x,y], to: [x,y], coils?)
             line              (from: [x,y], to: [x,y], dashed?)
             angle             (vertex: [x,y], r?, start_deg, end_deg)
             label             (x, y, label)
  All element labels accept label_pos? (n|ne|e|se|s|sw|w|nw|center) and
  label_dx?/label_dy? (world units) to override automatic placement. Labels
  avoid all geometry and each other; residual collisions print WARN lines
  naming element ids — fix the spec, then re-render.
  circuit  grid_size? (default 64),
           components: [{id?, type, x, y, rot?, value?, label_id?, label?, tone?, term?}]
             16 IEC types: resistor, capacitor, inductor, voltage-source, current-source,
             battery, diode, led, ground, switch, opamp, and-gate, or-gate, not-gate,
             xor-gate, transistor-npn
           wires: [{id?, points: [[x,y], ...], label_id?, label?, tone?}]
           nodes: [{id?, x, y, label_id?, label?, tone?}]

Free-body sample (forces on a 2 kg block at rest on a 30° slope). A vector starts at the block's
centre, its length is in proportion to the force, and it carries its own "label":
  {
    "version": 1, "engine": "scene",
    "title": {"en": "Forces on the 2 kg block"},
    "spec": {"mode": "physics", "bounds": [0, 0, 10, 6], "elements": [
    {"id": "slope", "type": "incline", "points": [[1, 0.8], [9, 0.8], [9, 5.42]]},
    {"id": "a", "type": "angle", "vertex": [1, 0.8], "r": 1, "start_deg": 0, "end_deg": 30, "label": {"en": "30°"}},
    {"id": "block", "type": "block", "x": 4.38, "y": 3.27, "w": 1.3, "h": 0.9, "rot": 30, "tone": "muted"},
    {"id": "w", "type": "vector", "from": [4.38, 3.27], "to": [4.38, 1.27], "tone": "bad", "label": {"en": "Weight 20 N"}},
    {"id": "n", "type": "vector", "from": [4.38, 3.27], "to": [3.51, 4.77], "tone": "focus", "label": {"en": "Normal force 17.3 N"}},
    {"id": "f", "type": "vector", "from": [4.38, 3.27], "to": [5.24, 3.77], "tone": "ok", "label": {"en": "Friction 10 N"}}
  ]}
  }

Example (RC low-pass circuit):
  {
    "version": 1, "engine": "scene",
    "title": {"en": "RC low-pass filter", "fr": "Filtre passe-bas RC"},
    "spec": {
      "mode": "circuit",
      "components": [
        {"id": "vin", "type": "voltage-source", "x": 0, "y": 1, "label": {"en": "$V_{in}$", "fr": "$V_{in}$"}},
        {"id": "r1", "type": "resistor", "x": 2, "y": 0, "value": "1 kΩ", "tone": "focus"},
        {"id": "c1", "type": "capacitor", "x": 4, "y": 1, "rot": 90, "value": "100 nF"},
        {"id": "gnd", "type": "ground", "x": 2, "y": 2}
      ],
      "wires": [
        {"points": [[0, 1], [0, 0], [4, 0], [4, 2], [0, 2], [0, 1]]}
      ],
      "nodes": [
        {"id": "vout", "x": 4, "y": 0, "label": {"en": "$V_{out}$", "fr": "$V_{out}$"}}
      ]
    }
  }
