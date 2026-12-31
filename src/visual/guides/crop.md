# Visual Guide: crop (.fig.json + .crop.png)
Best for: irreplaceable lecture figures (histology, X-rays, artwork, dense slide charts).
Step 1:   carrel crop <course-dir> <pdf-rel> <page> <out-base> [--box x,y,w,h | --auto] [--dpi 200]
Step 2:   Write <out-base>.fig.json referencing <name>.crop.png, then: carrel render <out-base>.fig.json

Coordinates:
  box:    [x, y, w, h] normalized [0,1] on the PDF page (origin top-left).
  target: [x, y] normalized [0,1] inside the cropped image.
  anchor: [x, y] normalized [0,1] label placement (may extend slightly outside [0,1]).

Example (diagrams/slide-24.fig.json):
  {
    "version": 1, "engine": "crop",
    "title": {"en": "2PC flow (Slide 24)", "fr": "Flux 2PC (Diapo 24)"},
    "spec": {
      "source": "5-DistributedTransactions.pdf",
      "page": 24,
      "box": [0.08, 0.22, 0.84, 0.62],
      "image": "slide-24.crop.png",
      "callouts": [
        {"id": "c1", "target": [0.25, 0.35], "anchor": [0.04, 0.18], "label": {"en": "Prepare", "fr": "Préparation"}, "tone": "focus"}
      ]
    }
  }
