# Visual Guide: geo (.fig.json, Tier B)
Best for: geopolitical, border, trade/transit corridor, historical & choropleth
maps (d3-geo + Natural Earth 50m/110m TopoJSON with auto-fit, graticule, north
arrow, collision-free labels and auto-legend).

IMPORTANT — Physical vs. Geopolitical geography:
  - Use `geo` for COUNTRIES, BORDERS, CORRIDORS, CITIES, and CHOROPLETHS.
  - For PHYSICAL RELIEF, TOPOGRAPHY, MOUNTAIN RANGES, RIVER BASINS, CLIMATE ZONES,
    or SUB-NATIONAL REGIONS, use `atlas` with a real Wikimedia Commons map:
      carrel asset search --pack wiki "<country> physical|topographic|relief|climate map"
    NEVER draw a D2 text-box grid as a substitute for a relief or geography map!

Validate: carrel render diagrams/<name>.fig.json  ->  validates ISO codes & schema and prints VALID
          (browser renders lazily via d3-geo 50m TopoJSON and caches <name>.svg).

Framing rules (CRITICAL for crisp regional maps):
  - For ONE country + its neighbors (e.g. Cameroon & its 6 neighbors), ALWAYS use
    "scope": "custom" (auto-zooms to your regions + markers + routes with 50m borders
    and breathing padding) OR pass explicit "bounds": [minLon, minLat, maxLon, maxLat].
  - Use "scope": "africa" | "europe" | "world" ONLY for continental/global overviews
    or single-country continent locators (add "fit": "scope" to force full continent).
  - Keep region & marker labels concise (<= 22 chars, e.g. "Nigeria (1,975 km)" or
    "Mt Cameroon (4,095 m)") so labels stay airy and readable.

Spec keys:
  scope:      custom (RECOMMENDED for country/regional maps!) | world | europe |
              africa | asia | north-america | south-america | oceania | middle-east
  bounds:     [minLon, minLat, maxLon, maxLat] (optional explicit framing box)
  fit:        auto (default) | scope (force full continent framing)
  projection: naturalEarth1 | mercator | orthographic | equirectangular (optional)
  graticule:  true (default) | false (lat/lon grid + degree ticks)
  legend:     what each tone means, in the lesson's words:
              {"focus": {"en": "Studied country"}, "cat-1": {"en": "EU member"}, "warn": {"en": "Outside the EU"}}
              (without it the key only lists country names; false hides it)
  regions:    [{"id": "CM|CMR|120", "tone": "focus|ok|warn|bad|cat-1..cat-6", "value?": 42, "label?": {...}, "term?": "..."}]
              (accepts ISO 3166-1 alpha-2, alpha-3, or numeric codes)
  markers:    [{"id": "yaounde", "lon": 11.52, "lat": 3.87, "label": {"en":"Yaoundé","fr":"Yaoundé"}, "tone?": "focus", "term?": "..."}]
  routes:     [{"id?": "r1", "from": [15.05, 12.13], "to": [9.7, 4.05], "points?": [[lon,lat],...], "label?": {...}, "dashed?": true, "tone?": "warn"}]

Example (regional border & transit map):
  {
    "version": 1, "engine": "geo",
    "title": {"en": "Cameroon & neighboring transit corridors", "fr": "Cameroun et corridors de transit"},
    "spec": {
      "scope": "custom",
      "legend": {"focus": {"en": "Transit country", "fr": "Pays de transit"}, "cat-1": {"en": "Coastal neighbor", "fr": "Voisin côtier"}, "cat-2": {"en": "Customs union partner", "fr": "Partenaire douanier"}, "warn": {"en": "Landlocked, depends on Douala", "fr": "Enclavé, dépend de Douala"}},
      "regions": [
        {"id": "CM", "tone": "focus", "label": {"en": "Cameroon", "fr": "Cameroun"}},
        {"id": "NG", "tone": "cat-1", "label": {"en": "Nigeria (1,975 km)", "fr": "Nigeria (1 975 km)"}},
        {"id": "TD", "tone": "warn", "label": {"en": "Chad (1,116 km)", "fr": "Tchad (1 116 km)"}},
        {"id": "CF", "tone": "warn", "label": {"en": "CAR (901 km)", "fr": "RCA (901 km)"}},
        {"id": "GA", "tone": "cat-2", "label": {"en": "Gabon", "fr": "Gabon"}}
      ],
      "markers": [
        {"id": "douala", "lon": 9.7, "lat": 4.05, "label": {"en": "Douala port", "fr": "Port de Douala"}, "tone": "focus"}
      ],
      "routes": [
        {"id": "chad-out", "from": [15.05, 12.13], "to": [9.7, 4.05], "label": {"en": "Chad transit", "fr": "Transit Tchad"}, "dashed": true, "tone": "warn"}
      ]
    }
  }
