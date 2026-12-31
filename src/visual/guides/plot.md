# Visual Guide: plot (.fig.json)
Best for: math f(x), econ supply/demand & DWL, physics cycles, stats distributions.
Render:   carrel render diagrams/<name>.fig.json  ->  diagrams/<name>.svg

Envelope: {"version": 1, "engine": "plot", "title": {"en":"...","fr":"..."}, "spec": {...}}
Spec keys:
  x, y:    {"min": 0, "max": 10, "label": {"en":"Q","fr":"Q"}, "ticks": [0,5,10]}
  grid:    true
  curves:  [{"id":"d", "expr":"12 - x", "domain":[0,10], "tone":"cat-1", "dashed":false, "label":{"en":"Demand","fr":"Demande"}}]
           (name every curve with its own "label", never with an extra point;
            or "samples": [[x,y], ...]; funcs: sin,cos,exp,ln,sqrt,abs,normpdf,step; pi,e)
  regions: [{"id":"dwl", "between":["d","s"], "domain":[4,6], "tone":"bad", "label":{...}}]
  points:  [{"id":"e0", "x":6, "y":6, "label":{"en":"$E_0$","fr":"$E_0$"}, "drop_lines":true}]
  lines:   [{"id":"t", "from":[4,4], "to":[4,8], "arrow":"both", "tone":"warn"}]

Example:
  {
    "version": 1, "engine": "plot",
    "spec": {
      "x": {"min": 0, "max": 10, "label": {"en": "Quantity $Q$", "fr": "Quantité $Q$"}},
      "y": {"min": 0, "max": 12, "label": {"en": "Price $P$", "fr": "Prix $P$"}},
      "grid": true,
      "curves": [
        {"id": "d", "expr": "12 - x", "domain": [0, 10], "tone": "cat-1"},
        {"id": "s", "expr": "x", "domain": [0, 10], "tone": "cat-2"}
      ],
      "points": [{"id": "eq", "x": 6, "y": 6, "label": {"en": "$E^*$", "fr": "$E^*$"}, "drop_lines": true}]
    }
  }
