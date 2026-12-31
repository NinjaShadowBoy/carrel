# Visual Guide: chart (.fig.json, Tier B)
Best for: empirical datasets, bar/line charts, histograms, boxplots, scatter regressions.
Validate: carrel render diagrams/<name>.fig.json  ->  validates schema and prints VALID
          (browser renders lazily via Vega-Lite and caches <name>.svg).

Rules:
  - Put the Vega-Lite v5 spec inside "spec.vl".
  - Always use inline "data": {"values": [...]} — remote URLs are forbidden (offline-first).
  - Omit fixed background/colors so Carrel applies adaptive light/dark theme tokens.

Example (bar chart):
  {
    "version": 1, "engine": "chart",
    "title": {"en": "Mean latency by isolation level", "fr": "Latence moyenne par niveau d'isolation"},
    "spec": {
      "vl": {
        "data": {"values": [
          {"level": "Read Committed", "ms": 4.2},
          {"level": "Repeatable Read", "ms": 6.8},
          {"level": "Serializable", "ms": 14.5}
        ]},
        "mark": "bar",
        "encoding": {
          "x": {"field": "level", "type": "nominal", "title": "Isolation"},
          "y": {"field": "ms", "type": "quantitative", "title": "Latency (ms)"}
        }
      }
    }
  }
