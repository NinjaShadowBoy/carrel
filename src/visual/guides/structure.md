# Visual Guide: structure (.fig.json)
Best for: timelines, Kelsen/trophic pyramids, OSI/memory stacks, geological strata.
Render:   carrel render diagrams/<name>.fig.json  ->  diagrams/<name>.svg

Envelope: {"version": 1, "engine": "structure", "title": {...}, "spec": {...}}
Layouts (spec.layout):
  timeline  items:[{id, date, pos?, label, detail?, lane?}], eras?:[{from, to, label, tone}]
  pyramid   items:[{id, label, detail?, tone?, term?}], brackets?:[{from, to, side, label}]
  stack     items:[{id, label, detail?, width?, tone?}], arrows?:[{from, to, label, side}]
  strata    items:[{id, label, thickness?, pattern?, age?}]
            patterns: sandstone, limestone, shale, granite, basalt, conglomerate, alluvium, clay, coal, metamorphic

Tones: focus, ok, warn, bad, muted, cat-1..cat-6.

Example (Kelsen pyramid):
  {
    "version": 1, "engine": "structure",
    "spec": {
      "layout": "pyramid",
      "items": [
        {"id": "const", "label": {"en": "Constitution", "fr": "Constitution"}, "tone": "focus"},
        {"id": "treaty", "label": {"en": "Treaties", "fr": "Traités"}, "tone": "cat-2"},
        {"id": "statute", "label": {"en": "Statutes", "fr": "Lois"}, "tone": "cat-3"}
      ]
    }
  }
