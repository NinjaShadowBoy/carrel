# Visual Guide: wave (.fig.json, Tier B)
Best for: digital logic timing waveforms and register/packet header bitfields (WaveDrom).
Validate: carrel render diagrams/<name>.fig.json  ->  validates WaveDrom schema and prints VALID
          (browser renders lazily via WaveDrom and caches <name>.svg).

Two formats inside spec (pick one):
  1. Timing diagram:
     signal: [{"name": "clk", "wave": "p......"}, {"name": "data", "wave": "x.345x.", "data": ["A","B","C"]}]
             (wave chars: 0 1 p n P N l h . = 2..9 x z u d |)
             (one character per clock cycle; "." holds the last value; a one-bit signal uses 0 and 1,
              2..9 are coloured bands for bus values named in "data"; clock "p", or "P" to mark rising edges)
     To change a signal INSIDE a clock cycle, slow the clock down instead of repeating "p":
             {"name": "CLK", "wave": "p...", "period": 2}, {"name": "D", "wave": "0.1.0101"}
             (4 ticks; the other signals then have 2 characters per tick, the first one starts
             at the rising edge)
     edge:   ["a~>b t_su", "c->d hold"] (optional timing arrows between node letters)
  2. Register / packet bitfield:
     reg:    [{"bits": 4, "name": "Ver", "type": 2}, {"bits": 4, "name": "IHL"}, {"bits": 8, "name": "DSCP"}]
     config: {"lanes": 1, "bits": 16} (optional)

Example (SPI clock & data timing):
  {
    "version": 1, "engine": "wave",
    "title": {"en": "Synchronous register load", "fr": "Chargement synchrone d'un registre"},
    "spec": {
      "signal": [
        {"name": "CLK", "wave": "p....."},
        {"name": "EN",  "wave": "01..0."},
        {"name": "D",   "wave": "x3.4x.", "data": ["0xA", "0xF"]},
        {"name": "Q",   "wave": "x.3.4.", "data": ["0xA", "0xF"]}
      ]
    }
  }
