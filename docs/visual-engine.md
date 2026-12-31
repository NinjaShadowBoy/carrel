# Carrel Visual Engine Specification

> **Current status (2026-12-31):** PlantUML, in Carrel's own style, draws every
> diagram type it supports. D2, in sketch mode, draws the rest. Domain engines
> (`atlas`, `plot`, `scene`, `structure`, `chem`, `chart`, `geo`, `wave`) are
> chosen by subject, and `anatomy` blocks show mechanisms step by step. `alera`
> 3D scenes are drawn when a learner asks for one. Nobody installs Java:
> on Intel Macs, which have no native PlantUML, Carrel downloads its own.
>
> Parts of the text below still name the retired Go sources (`internal/...`).
> Read them as design notes, not as file paths.

This document specifies Carrel's diagram and illustration system: active
rendering engines, semantic SVG contract,
student-driven redraws, and visual exam questions.

It extends [design.md](design.md) and [formats.md](formats.md).

---

## Interactive lesson comparisons

The [`alera` Markdown fence](formats.md#lessons) runs offline alongside the
file-based engines. It holds PlantUML or Mermaid text, which the vendored Alera
code (`web/alera/`) lays out with AleraLay (`src/aleralay.js`) and draws with three.js. No Java, Node or
server rendering is involved.

AleraLay gives every box a column along the flow, orders the columns to cross few
lines, then puts each box in the middle of its neighbours (`settle`) and makes near
rows exact (`straighten`). Groups that feed one another stand one after the other,
siblings keep the written order when it costs nothing, and every line that turns
gets a track of its own between two columns. Lines leave along the flow, never
through another side unless the diagram asks for it (`@attach`): a few more turns
are the price of a drawing that reads in one direction. It works out several
arrangements and keeps the one with the fewest crossings and turns, the smallest
size and the best balance; the caller adds how many models would sit under another
element's label. `core` tells the engine how wide a model is when its label needs a
wider place, so lines end on the model itself. The random-diagram checks for all of
this are in the Alera skill (`test/layout.mjs`).

While the scene runs, `seats`
in `src/stage.js` puts each name under, beside or above its model, wherever it
covers least. The arrangement for an upright phone is drawn only when it is shown.

`web/scripts/build-alera.ts` packs it into `public/alera/frame.html`.
`AleraFigure.vue` shows that page as the `srcdoc` of a sandboxed frame without
`allow-same-origin`, and the page's own CSP blocks all network access, so diagram
text never runs with access to Carrel. The parent sends the source by
`postMessage`. A frame loads only when the reader scrolls near it, because each
one holds a WebGL context. A diagram Alera cannot draw shows its error and
source. The page is outside the JS bundle budget (about 1.4 MB before gzip).

The [`anatomy` fence](formats.md#lessons) keeps the isometric drawing kit of the
first version (`web/app/lib/anatomy/iso.ts` and `solid.ts`, MIT Anatomy Vue) but
draws the lesson's own parts. `model.ts` checks a block and carries values from
step to step, `scene.ts` places the parts on one floor, and `AnatomyFigure.vue`
shows contents, states and active links for the current step.
`anatomy_errors` in `src/library/validate.rs` applies the same rules, so a block
that validates also draws. With states, colour means state; without them each
part has its own colour.

## 1. Goals and Non-Goals

### Goals

1. **Every university field feels first-class.** Computer science, mathematics,
   physics, economics, biology, medicine, chemistry, law, history, geography,
   and geology each get publication-grade diagrams tailored to their visual
   conventions.
2. **Zero setup out of the box.** Students never install Java, Python, R,
   LaTeX, Node.js, or Playwright. The primary engines ship inside the single
   `carrel` binary and the embedded web UI.
3. **Best of both worlds (static + interactive).** Every diagram has a portable
   `.svg` on disk (for print, paper exams, `.carrel` sharing, offline use, and
   agent inspection) **and** a declarative source (`.d2` or `.fig.json`) that
   powers live dark/light theming, instant EN/FR label switching,
   hover-to-glossary popovers, and interactive exam masking inside Carrel.
4. **One textbook visual language.** Every engine shares Carrel's flat,
   editorial typography and semantic palette (`tokens.css`) instead of mixing
   clashing third-party styles.
5. **Student control over clarity.** Cropping a professor's slide is a fast
   baseline, and learners can request a clearer, simplified, or alternative
   diagram on any figure without losing the original.
6. **Diagrams in exams.** Exam questions can include visual stimuli, solution
   diagrams, and auto-gradable visual formats (`label_diagram`, `hotspot`) on
   both screen and paper.

### Non-Goals

- Freeform WYSIWYG vector drawing editors (agents author declarative specs;
  learners steer regeneration with presets or prompts).
- Photorealistic AI image generation (academic diagrams require factual,
  verifiable geometry and exact labels).
- Photo editing or tracing: real pictures come from open collections as they are.

---

## 2. Two-Tier Rendering Architecture

Carrel replaces "PlantUML for everything" with a small set of high-leverage
**visual primitives** split into two runtime tiers:

```
                   ┌──────────────────────────────────────────┐
                   │   Agent writes <name>.d2 or .fig.json    │
                   │   (or runs `carrel crop ...`)            │
                   └────────────────────┬─────────────────────┘
                                        │
                          `carrel render <file>`
                                        │
              ┌─────────────────────────┴──────────────────────────┐
              ▼                                                    ▼
┌────────────────────────────────────┐   ┌─────────────────────────────────────┐
│ Tier A: Pure-Go Engines (in binary)│   │ Tier B: Browser JS/WASM Engines     │
│                                    │   │                                     │
│ • d2        (nodes, C4, UML, flows)│   │ • chem  (SmilesDrawer / RDKit.js)   │
│ • plot      (math/econ/phys curves)│   │ • chart (Vega-Lite / stats)         │
│ • structure (timeline/pyramid/     │   │ • geo   (d3-geo + TopoJSON)         │
│              stack/strata)         │   │ • wave  (WaveDrom timing/bitfields) │
│ • crop      (PDFium crop+callouts) │   │                                     │
│ • atlas     (annotated bio SVGs)   │   │ Go validates schema + syntax on     │
│ • scene     (2D vectors/optics/EE) │   │ `carrel render`; Vue renders live   │
│ • puml      (legacy fallback)      │   │ and caches `<name>.svg` snapshot    │
│                                    │   │ for print and `.carrel` export.     │
│ Compiles to semantic `<name>.svg`  │   └──────────────────┬──────────────────┘
│ in < 5 ms (D2: ~50-200 ms).        │                      │
└─────────────────┬──────────────────┘                      │
                  └────────────────────┬────────────────────┘
                                       ▼
             ┌──────────────────────────────────────────────────┐
             │ Shared Vue `<DiagramFigure>` Component           │
             │ • Sanitizes inline SVG (DOMPurify)               │
             │ • Hydrates CSS vars (Light/Dark), EN/FR labels,  │
             │   KaTeX `$...$`, glossary popovers, exam masks   │
             │ • Pinch-to-zoom lightbox + "Redraw clearer" UI   │
             └──────────────────────────────────────────────────┘
```

### Engine Summary

| Engine | Tier | Source File | Primary Domains | Wave |
|---|---|---|---|---|
| `d2` | A (Go, embedded) | `<name>.d2` | CS (C4, UML, ER, sequences, states), Law (multi-party cases, court/procedure flows), Bio (pathways, feedback loops), Org/Process | **Wave 1** |
| `structure` | A (Go) | `<name>.fig.json` | Law & History (timelines, Kelsen pyramids), CS (OSI/memory stacks), Geology (stratigraphic columns with USGS patterns), Ecology (trophic pyramids) | **Wave 1** |
| `plot` | A (Go) | `<name>.fig.json` | Math ($f(x)$, tangents, integrals), Economics (supply/demand, surplus/DWL shading, equilibria), Physics (cycles, waves), Physiology (action potentials), Stats (distributions) | **Wave 1** |
| `crop` | A (Go + WASM PDFium; Rust: in-process native PDFium) | `<name>.fig.json` + `<name>.crop.png` | Any course with PDF slides: histology, X-rays, artwork, complex lecturer figures + crisp vector callouts | **Wave 1** |
| `puml` | A (legacy) | `<name>.puml` | Existing courses only; no longer required or prompted in onboarding | Legacy |
| `chem` | B (Vue + Go validator) | `<name>.fig.json` | Organic/inorganic chemistry, biochemistry, pharmacology (SMILES structures + reaction schemes) | **Wave 2** |
| `chart` | B (Vue + Go validator) | `<name>.fig.json` | Empirical datasets, histograms, box plots, scatter regressions, climate graphs | **Wave 2** |
| `atlas` | A (Go + bundled SVGs) | `<name>.fig.json` | Biology, Medicine, Anatomy (cell, heart, brain, nephron, neuron, lungs, DNA) with semantic `<g id>` highlighting | **Wave 2** |
| `geo` | B (Vue + TopoJSON) | `<name>.fig.json` | Geography, History, Geopolitics, Law (jurisdiction & choropleth maps) | **Wave 3** |
| `scene` | A (Go) | `<name>.fig.json` | Physics (free-body forces, ray optics, geometry) & EE (IEC circuits) | **Wave 3** |
| `wave` | B (Vue + Go validator) | `<name>.fig.json` | Digital logic timing waveforms, register maps, packet headers | **Wave 3** |

---

## 3. The Semantic SVG + Sidecar Contract ("Best of Both Worlds")

All Tier A engines (and Tier B SVG snapshots) follow a shared SVG contract so
every file works identically as a standalone image **and** as an interactive
Carrel widget.

### 3.1 Adaptive Theme Tokens with Static Fallbacks

SVGs never hardcode bare colors for structural elements. Every fill, stroke,
and text color references a `--diag-*` custom property **with a light-mode hex
fallback**:

```xml
<rect fill="var(--diag-surface, #ffffff)" stroke="var(--diag-rule-strong, #d4d4d8)" />
<text fill="var(--diag-ink, #18181b)">Coordinator</text>
```

Carrel maps `--diag-*` to the existing tokens in `web/src/styles/tokens.css`:

| SVG Token | Light Fallback | Dark Value (`[data-theme="dark"]`) | Purpose |
|---|---|---|---|
| `--diag-bg` | `#ffffff` | `#151517` (`--surface`) | Canvas background |
| `--diag-surface` | `#fafafa` | `#1c1c1f` (`--surface-2`) | Node / container fill |
| `--diag-surface-2` | `#f4f4f5` | `#242428` (`--surface-3`) | Nested container / band |
| `--diag-ink` | `#18181b` | `#ededef` (`--ink`) | Primary labels & axes |
| `--diag-ink-2` | `#3f3f46` | `#c9c9ce` (`--ink-2`) | Secondary labels |
| `--diag-muted` | `#67676f` | `#9b9ba4` (`--muted`) | Ticks, grid labels, edge captions |
| `--diag-rule` | `#e7e7ea` | `#26262a` (`--rule`) | Grid lines, subtle dividers |
| `--diag-rule-strong` | `#d4d4d8` | `#37373c` (`--rule-strong`) | Node borders, connectors |
| `--diag-accent` | `var(--primary)` / `#2563eb` | `var(--primary)` / `#60a5fa` | Focus highlight (follows course color!) |
| `--diag-accent-soft` | `var(--primary-soft)` / `#eff6ff` | `var(--primary-soft)` / `#172554` | Focus fill / shaded highlight |
| `--diag-ok` / `-soft` | `#15803d` / `#ecf8f0` | `#5fcf86` / `#12261a` | Positive / valid / gain |
| `--diag-warn` / `-soft` | `#a15c07` / `#fdf6e3` | `#e8b64c` / `#2a2312` | Caution / intermediate |
| `--diag-bad` / `-soft` | `#b91c1c` / `#fdf0f0` | `#f47c7c` / `#2d1515` | Error / fault / loss / inhibition |
| `--diag-cat-1..6` | Distinct colorblind-safe editorial hues | Desaturated dark-mode pairs | Categorical series (curves, strata, eras, parties) |
| `--diag-font-sans` | System UI sans (`--sans`) | Same | All labels |
| `--diag-font-mono` | System monospace (`--mono`) | Same | Code, addresses, formulas |

- SVGs with `data-carrel-theme="adaptive"` render directly on `--surface` in
  both light and dark themes (no white rectangle glare in dark mode).
- Legacy `.puml` SVGs and raster PDF crops without `data-carrel-theme="adaptive"`
  keep the existing `--figure-bg` (`#ffffff`) plate so dark ink on transparent
  backgrounds remains legible.

### 3.2 Semantic `data-*` Attributes

Tier A renderers emit lightweight semantic attributes on SVG elements:

| Attribute | Placed On | Meaning / Vue Behavior |
|---|---|---|
| `data-carrel-engine="<engine>"` | `<svg>` | Identifies engine (`d2`, `plot`, `structure`, `crop`, `atlas`, ...) |
| `data-carrel-theme="adaptive"` | `<svg>` | Enables dark-mode surface integration |
| `data-label-id="<id>"` | `<text>` or `<g>` | Looks up localized text in `<name>.fig.json`'s `labels[id]` (or `<name>.labels.json` for D2) on language toggle; replaceable by numbered pin `[1]` when `id` is in an exam's `mask` list |
| `data-region="<id>"` | `<g>` / `<path>` / `<rect>` | Interactive target for focus highlighting, hover states, and `hotspot` exam clicks |
| `data-term="<glossary-id>"` | `<g>` / `<text>` | Shows a glossary definition popover on hover/click (using the course's `glossary.json`) |
| `data-math="<latex>"` | `<text>` / `<g>` | Hydrated in Vue via KaTeX (`foreignObject` or positioned overlay) so math renders crisply without needing Playwright in Go |

### 3.3 Inline SVG Sanitization

Whenever `<DiagramFigure>` renders an SVG inline (to enable CSS variables,
label swapping, glossary popovers, or exam interaction), the SVG string passes
through `DOMPurify.sanitize(svg, { USE_PROFILES: { svg: true, svgFilters: true }, ADD_ATTR: ['data-carrel-engine', 'data-carrel-theme', 'data-label-id', 'data-region', 'data-term', 'data-math'] })`.
Embedded `<script>` tags, `on*` event handlers, and external `href` URLs are
stripped. When a figure is opened in `ImageLightbox.vue`, the hydrated inline
SVG (or cached image) is shown with pinch-to-zoom and pan.

`hydrateDiagramSvg` first replaces `<use href="#id">` with a copy of that shape,
since the sanitizer removes every `<use>` and WaveDrom draws all signals with it.

### 3.4 Tier B SVG Snapshot Cache

For Tier B engines (`chem`, `chart`, `geo`, `wave`):

1. `carrel render <file.fig.json>` runs the Go schema + syntax validator
   (checking SMILES grammar, ISO codes, required fields) and prints `VALID`
   (or crisp field errors) without needing a browser.
2. When Vue renders a Tier B `.fig.json` in the browser, it serializes the
   rendered `<svg>` and asynchronously `PUT`s it to
   `/api/courses/{id}/diagrams/cache` (only for owner/study sessions; guests
   render client-side only).
3. Before exporting a `.carrel` package or printing a Paper Exam, the UI ensures
   any missing Tier B snapshots are rendered and cached so offline exports and
   printouts always contain self-contained SVGs.

---

## 4. PlantUML and D2

Both are separate programs that Carrel downloads into `<config>/tools` the first
time a diagram needs them (`src/visual/render.rs`). `CARREL_PLANTUML_BIN` and
`CARREL_D2_BIN` name other copies. `CARREL_NO_AUTO_INSTALL=1` turns downloads off.

### 4.1 What both do

- **Directives** are comment lines, `' carrel:` in PlantUML and `# carrel:` in D2
  (`src/visual/source.rs`): `legend=class:meaning,...` or `legend=none`, and
  `assets=alias:spec,...`. `legend=` and `assets=` take the rest of their line.
- **Logos and icons** named in the source are fetched in parallel into
  `diagrams/assets/` and embedded. `assets/sources.json` remembers the spec and
  credit of each. One that cannot be fetched is left out with a `WARN`; the
  diagram is still drawn.
- **Legend:** added whenever colours or symbols carry meaning and the author
  wrote none. Styles without a stated meaning get a general one and a `WARN`.
- **Errors** give the line in the author's file, without the lines Carrel adds.
- **Unchanged files** are not drawn again: the SVG ends with a `carrel:from`
  comment, a hash of everything it was made from.

### 4.2 PlantUML (`src/visual/puml.rs`)

`!include carrel.iuml` (or `carrel-c4.iuml` for C4 calls) is added when missing,
and the style's `<<focus>>` words are hidden, since the legend explains them.
`$logo("spec", size)` becomes an embedded image. The program is PlantUML's native
build, pinned in `PLANTUML_VERSION` and checked against its SHA-256. It needs no
Java or Graphviz. Platforms without one (Intel Macs) use the jar with the Java
already installed, or else with a private Java 21 runtime (Eclipse Temurin) that
Carrel downloads into `<config>/tools/java` and checks against its SHA-256. The
`/usr/bin/java` of a Mac without Java only asks to install it, so it is ignored.

PlantUML centres the label of a short vertical arrow on the line itself;
`puml::clear_labels` puts a white background behind such labels only.

### 4.3 D2 (`src/visual/d2.rs`)

- Sketch mode by default, off for `sql_table` and `class` shapes or with
  `sketch=false`. Other directives: `layout=elk|dagre` (ELK when containers are
  nested) and `animate=<ms>` for `steps`.
- A prelude defines the classes (`focus`, `ok`, `db`, `cloud`, ...). Afterwards
  its colours become `var(--diag-*)`, shapes get `data-region`, and
  `<name>.labels.json` supplies translated labels, terms and math.

### 4.4 Checks when rendering

`carrel render` draws three files at a time and reports every file, then exits
with an error if any failed. For each drawing it prints the size and `WARN`
lines (`src/visual/quality.rs`): too wide or tall, clipped or overlapping text,
too many boxes, missing legend. `src/visual/relevance.rs` also compares the words
of a lesson figure with its lesson and glossary, and warns when more than half
are absent, which marks a figure that does not explain its lesson.

`carrel visual guide <topic>` prints the syntax guides in `src/visual/guides/`.
`cargo test --test diagram_tools -- --ignored` draws every PlantUML and D2 example
in them with the real programs.

---

## 5. On-Disk Formats and Schemas

### 5.1 Directory Layout

Diagrams live in the owning lesson's or exam's `diagrams/` folder so every
lesson and exam remains self-contained for `.carrel` export:

```
study/
  lessons/<lesson-id>/
    diagrams/
      <name>.d2                  D2 source (or <name>.puml, or <name>.fig.json)
      <name>.svg                 Rendered semantic SVG (always served/exported)
      <name>.labels.json         Optional bilingual label/term map for D2
      <name>.crop.png            Cropped PDF raster (only for engine: "crop")
      <name>.variants.json       Optional student-generated alternative versions
      <name>--v2.d2              Variant 2 source (non-destructive redraw)
      <name>--v2.svg             Variant 2 rendered SVG
      assets/<pack>-<slug>.svg   Local fetched icons/symbols (normalized SVG)
  exam/
    bank.json
    diagrams/                    Exam-owned diagrams (same naming conventions)
      <name>.d2 | <name>.fig.json
      <name>.svg
      <name>.crop.png
      assets/...
```

> **Naming invariant:** Student redraw variants use `--v<N>` (`<name>--v2`,
> `<name>--v3`, ...). Tutor thread diagrams continue using `t-<thread>-<n>` so
> `.carrel` lesson sharing (`internal/share/allow.go`) continues excluding
> private thread diagrams automatically.

### 5.2 Common `.fig.json` Envelope

Every non-D2 declarative diagram uses `<name>.fig.json` with a common top-level
envelope:

```json
{
  "version": 1,
  "engine": "plot | structure | crop | chem | chart | atlas | geo | scene | wave",
  "title": { "en": "Deadweight loss of a per-unit tax", "fr": "Perte sèche d'une taxe unitaire" },
  "labels": {
    "lbl-dwl": { "en": "Deadweight loss", "fr": "Perte sèche" },
    "lbl-eq":  { "en": "Equilibrium $E^*$", "fr": "Équilibre $E^*$" }
  },
  "terms": {
    "lbl-dwl": "deadweight-loss"
  },
  "credits": [
    { "asset": "bio:mitochondria", "author": "Servier", "license": "CC-BY-3.0", "url": "https://..." }
  ],
  "spec": { }
}
```

- `labels`: Optional map of `labelId -> model.Text`. Any spec item referencing
  `"label_id": "lbl-dwl"` (or inline `label: Text` which the renderer auto-IDs
  into `labels`) gains instant EN/FR switching and exam masking.
- `terms`: Optional map of `labelId|regionId -> glossary term id` for
  hover-to-glossary popovers.
- `credits`: a list, or one plain sentence. Automatically populated by `carrel asset fetch` or `carrel crop`
  when attribution is required; shown as a subtle caption credit in the UI.

### 5.3 Wave 1 Engine Schemas

#### A. `engine: "structure"` (Timelines, Pyramids, Layered Stacks, Stratigraphy)

Unlocks Law, History, Political Science, CS Architecture/Networking, Ecology,
and Geology in a single pure-Go SVG renderer (~350 LOC).

```json
{
  "version": 1,
  "engine": "structure",
  "title": { "en": "Kelsen's Hierarchy of Norms (France)", "fr": "Hiérarchie des normes de Kelsen (France)" },
  "spec": {
    "layout": "pyramid",
    "direction": "top-down",
    "items": [
      { "id": "const", "label": { "en": "Constitutional bloc", "fr": "Bloc de constitutionnalité" }, "detail": { "en": "1958 Constitution, DDHC 1789", "fr": "Constitution 1958, DDHC 1789" }, "tone": "focus", "term": "bloc-constitutionnalite" },
      { "id": "treaty", "label": { "en": "International & EU treaties", "fr": "Traités internationaux et droit de l'UE" }, "tone": "cat-2" },
      { "id": "statute", "label": { "en": "Statutes (Lois)", "fr": "Bloc législatif (lois)" }, "tone": "cat-3" },
      { "id": "reg", "label": { "en": "Regulations & decrees", "fr": "Bloc réglementaire (décrets, arrêtés)" }, "tone": "muted" }
    ],
    "brackets": [
      { "from": "const", "to": "treaty", "side": "right", "label": { "en": "Constitutional review", "fr": "Contrôle de constitutionnalité" } }
    ]
  }
}
```

Supported `spec.layout` modes:

| Layout | Required Fields | Extras |
|---|---|---|
| `timeline` | `items[]` with `id`, `date` (display string), `pos` (optional numeric/year scale), `label`, `detail?`, `lane?` | `eras[]` (`from`, `to`, `label`, `tone`) for shaded historical/legal periods |
| `pyramid` | `items[]` (apex to base) with `id`, `label`, `detail?`, `tone?`, `term?` | `brackets[]` on left/right sides |
| `stack` | `items[]` (top to bottom horizontal bands) with `id`, `label`, `detail?`, `width?`, `tone?`, `term?` | `arrows[]` between layers (`from`, `to`, `label`, `side`) — ideal for OSI, TCP/IP, memory layouts, call stacks |
| `strata` | `items[]` (surface to bedrock) with `id`, `label`, `thickness?` (relative weight), `pattern?` (`sandstone`, `limestone`, `shale`, `granite`, `basalt`, `conglomerate`, `alluvium`, `clay`, `coal`, `metamorphic`), `age?` | Embedded USGS/DASE SVG `<pattern>` fills + optional `fault` / `unconformity` boundary line styles (`wavy`, `dashed`) |

#### B. `engine: "plot"` (Analytical Math, Economics, Physics, Physiology, Stats Curves)

A pure-Go expression evaluator + SVG coordinate plotter (~400 LOC) supporting
explicit functions `f(x)`, piecewise functions, parametric curves, shaded areas
between curves, equilibria, tangents, asymptotes, and annotated points.

```json
{
  "version": 1,
  "engine": "plot",
  "title": { "en": "Per-unit tax incidence & deadweight loss", "fr": "Incidence fiscale et perte sèche" },
  "spec": {
    "x": { "min": 0, "max": 10, "label": { "en": "Quantity $Q$", "fr": "Quantité $Q$" }, "ticks": [0, 4, 6, 10] },
    "y": { "min": 0, "max": 12, "label": { "en": "Price $P$", "fr": "Prix $P$" }, "ticks": [0, 4, 6, 8, 12] },
    "grid": true,
    "curves": [
      { "id": "demand", "expr": "12 - x", "domain": [0, 10], "label": { "en": "Demand $D$", "fr": "Demande $D$" }, "tone": "cat-1" },
      { "id": "supply", "expr": "x", "domain": [0, 10], "label": { "en": "Supply $S$", "fr": "Offre $S$" }, "tone": "cat-2" },
      { "id": "supply_tax", "expr": "x + 4", "domain": [0, 8], "label": { "en": "$S + t$", "fr": "$S + t$" }, "tone": "warn", "dashed": true }
    ],
    "regions": [
      { "id": "dwl", "between": ["demand", "supply"], "domain": [4, 6], "tone": "bad", "label": { "en": "DWL", "fr": "Perte sèche" }, "term": "deadweight-loss" }
    ],
    "points": [
      { "id": "eq0", "x": 6, "y": 6, "label": { "en": "$E_0$", "fr": "$E_0$" }, "drop_lines": true },
      { "id": "eq1", "x": 4, "y": 8, "label": { "en": "$E_1$", "fr": "$E_1$" }, "drop_lines": true, "tone": "focus" }
    ],
    "lines": [
      { "id": "tax_wedge", "from": [4, 4], "to": [4, 8], "arrow": "both", "label": { "en": "Tax $t$", "fr": "Taxe $t$" }, "tone": "warn" }
    ]
  }
}
```

Safe Go expression grammar (no `eval`, zero external runtime):
- Operators: `+`, `-`, `*`, `/`, `^`, unary `-`, parentheses.
- Constants: `pi`, `e`.
- Functions: `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `sinh`, `cosh`, `tanh`,
  `exp`, `ln`, `log10`, `sqrt`, `abs`, `floor`, `ceil`, `min`, `max`,
  `normpdf(x, mu, sigma)` (normal density — great for stats & p-value tails!),
  `step(x)` (Heaviside step — great for signals/physiology).
- Also accepts explicit `samples: [[x, y], ...]` for empirical/hand-shaped
  curves (e.g. cardiac action potential or Frank-Starling curve).

#### C. `engine: "crop"` (PDF Figure Crop + Vector Callouts)

Wraps a cropped PNG from a course PDF inside an SVG with crisp vector callout
pins, leader lines, bilingual labels, and automatic slide attribution.

```json
{
  "version": 1,
  "engine": "crop",
  "title": { "en": "2PC message flow (Lecture 5, slide 24)", "fr": "Flux 2PC (Cours 5, diapo 24)" },
  "spec": {
    "source": "5-DistributedTransactions.pdf",
    "page": 24,
    "box": [0.08, 0.22, 0.84, 0.62],
    "image": "2pc-slide.crop.png",
    "callouts": [
      { "id": "c1", "target": [0.25, 0.35], "anchor": [0.04, 0.18], "label": { "en": "Prepare phase", "fr": "Phase de préparation" }, "term": "2pc-prepare", "tone": "focus" },
      { "id": "c2", "target": [0.72, 0.68], "anchor": [0.96, 0.80], "label": { "en": "Uncertainty window", "fr": "Fenêtre d'incertitude" }, "tone": "warn" }
    ]
  }
}
```

- `box`: `[x, y, w, h]` in normalized `[0, 1]` page coordinates (origin top-left).
- `target` / `anchor`: normalized `[0, 1]` coordinates inside the cropped image
  (anchors may extend slightly outside `[0, 1]` into the SVG margin gutter so
  labels never obscure the figure).
- `carrel render` embeds `<name>.crop.png` (as an SVG `<image>` data URI or
  relative href resolved by Carrel) inside `<name>.svg` along with the vector
  callout overlay, `data-label-id`, and `data-region` markers — so **cropped
  professor figures immediately work in `label_diagram` exams too!**

### 5.4 Markdown `diagram` Block (Backward Compatible)

Existing lesson blocks require zero changes:

````markdown
```diagram
{"src": "c4-container", "caption": "Containers of a distributed DBMS", "kind": "c4-container"}
```
````

Extended fields (all optional):
- `caption`: plain string or `Text` (`{"en": "...", "fr": "..."}`).
- `kind`: expanded to include `d2`, `plot`, `timeline`, `pyramid`, `stack`,
  `strata`, `crop`, `chem`, `chart`, `atlas`, `geo`, `scene`, `wave` alongside
  the existing C4/UML kinds.
- `mask`: optional list of `label_id`s to hide initially (useful for inline
  self-check reveal figures).

---

## 6. Multi-Domain Asset Registry (`carrel asset`)

Extends [internal/icons/icons.go](../internal/icons/icons.go)'s cached-index +
SVG-sanitizer architecture to open-licensed academic packs. `carrel icon`
remains supported as an alias for `carrel asset`.

### Packs

| Prefix | Source | License | Best For |
|---|---|---|---|
| `logo:` | Iconify logo set, then `tech:`, then the logo Wikidata records for that name, on Commons | CC0 / per file | Official logo of any product, company, institution or project |
| `tech:` (alias `devicon:`, `simple:`) | Devicon + Simple Icons *(existing)* | MIT / CC0 | Databases, frameworks, cloud, languages, protocols |
| `ui:` | Lucide Icons | ISC | Law (scale, gavel, landmark), Econ, generic roles (user, shield, lock, clock) |
| `bio:` | Bioicons + NIH BioArt + PhyloPic | CC0 / MIT / CC-BY | Cells, organelles, receptors, DNA, proteins, organisms |
| `med:` | Health Icons + Servier Medical Art | CC0 / CC-BY | Organs, medical devices, clinical symbols, anatomy |
| `elec:` | ElectricalSymbolLibrary / IEC symbols | CC0 / MIT | Resistors, op-amps, transistors, logic gates, sensors |
| `geo:` | Weather Icons + Mapbox Maki | CC0 / OFL | Meteorology, cartography, infrastructure POIs |
| `infra:` | Terrastruct icons | Brand | AWS, GCP, Azure and Kubernetes services |
| `illus:` | Iconify colour sets (Fluent, Noto, Twemoji, OpenMoji) | MIT / Apache / CC-BY | Pictures of real things |
| `wiki:` | Wikimedia Commons | Open licences only | Plates, maps, photographs |
| `https://...` | Official institution / brand SVG | Caller-verified | Specific courts, standards bodies, brands |

### Behavior

1. **Search:** `carrel asset search [--pack bio] <query>` searches cached pack
   indexes (30-day TTL in Carrel's cache dir; falls back to stale cache
   offline) and returns up to 8 ranked matches with `spec`, `title`, and
   `license`. Without `--pack`, all packs are asked at once and one that fails
   is skipped. `carrel asset find <query>...` runs several searches together and
   prints the best 3 of each. Curated packs rank above Commons files.
2. **Fetch:** `carrel asset fetch <spec> <out.svg> [--size 48]` downloads,
   sanitizes (`Normalize`: strips scripts/event handlers, normalizes `viewBox`),
   writes `<out.svg>`, and prints a JSON credit line when the license requires
   attribution (`CC-BY-*`).
3. **Zero broken external URLs at view time:** All fetched assets live inside
   the lesson/exam's `diagrams/assets/` folder and are embedded into the
   compiled `.svg`.

---

## 7. Unified CLI Surface (for Agents)

All commands follow Carrel's strict single-command permission filter
(`ClaudeTools` already allows `Bash(<carrel> *)`).

| Command | Purpose |
|---|---|
| `carrel render <file>` | Dispatches by extension (`.d2`, `.fig.json`, `.puml`). Writes `<name>.svg` next to the source (or validates Tier B specs) and prints the SVG path on success or `<file>:<line>: <error>` on failure. |
| `carrel crop <course-dir> <pdf-rel> <page> <out-base> [--box x,y,w,h \| --auto] [--dpi 200]` | Renders `<page>` (1-based) via PDFium (WASM in Go; native in-process in Rust), crops either `--box` or `--auto` (Go port: tight bounding box of non-template figures from `internal/pdf/analyze.go`), writes `<out-base>.crop.png`, and prints its pixel dimensions and normalized box. Refuses `restricted` courses just like `carrel pages`. |
| `carrel asset search [--pack <p>] <query>` | Searches multi-domain SVG packs. |
| `carrel asset fetch <spec> <out.svg> [--size N]` | Downloads & normalizes an SVG asset + prints attribution metadata. |
| `carrel visual guide <engine>` | Prints a compact (~25-line) syntax & schema reference with one worked example for `d2`, `plot`, `structure`, `crop`, etc. Keeps base system prompts tiny. |

---

## 8. Student-Driven "Redraw Clearer" Workflow

Cropping a professor's slide (or accepting the agent's first diagram) is only
the baseline. Every lesson figure lets the learner ask Carrel for a clearer,
simpler, or differently structured visual.

### 8.1 UI (`DiagramFigure.vue` & `ImageLightbox.vue`)

1. **Subtle action trigger:** Alongside the existing hover zoom button, a
   compact **"Redraw"** icon button opens a small popover with:
   - **One-click presets:**
     - *Simplify* — strip secondary detail, focus strictly on the core mechanism.
     - *Redraw as clean diagram* — convert a noisy PDF crop into a native vector
       diagram (`d2`, `plot`, or `structure`).
     - *Step-by-step* — annotate numbered causal steps (`1 → 2 → 3`).
     - *Different view* — open a short text box for a custom instruction (e.g.,
       *"show this as a sequence diagram instead"*, *"split into two panels"*).
2. **Non-destructive version switcher:**
   - Original diagrams are **never overwritten** (students often still need to
     recognize the professor's original slide on an exam).
   - Once at least one alternative exists, a subtle segmented pill bar appears
     in the figure header/caption:
     `Original (slide p. 24)` · `Simplified` · `Clean diagram`
   - Learners can switch versions instantaneously, pin any version as the
     default view, or delete an alternative variant.

### 8.2 Storage (`<name>.variants.json`)

```json
{
  "active": "v2",
  "variants": [
    { "id": "original", "src": "2pc-slide", "label": { "en": "Original (p. 24)", "fr": "Original (p. 24)" } },
    { "id": "v2", "src": "2pc-slide--v2", "preset": "redraw_clean", "label": { "en": "Clean diagram", "fr": "Schéma clair" }, "note": "", "created": "2026-11-21T12:15:00+01:00" }
  ]
}
```

### 8.3 Backend API & Job

- `POST /api/courses/{id}/lessons/{lid}/diagrams/{name}/redraw` (`learn` scope):
  Body `{ "preset": "simplify|redraw_clean|step_by_step|custom", "note": "...", "lang": "en" }`.
  Queues a `diagram.redraw` job (runs `agent/diagram.redraw.md` on the `main`
  tier, reads the surrounding lesson section + original diagram source/crop +
  relevant course digest pages, writes `<name>--v<N>.{d2|fig.json}`, renders it,
  and registers it in `<name>.variants.json` as active).
- `PUT /api/courses/{id}/lessons/{lid}/diagrams/{name}/active` (`learn` scope):
  Sets `active` in `<name>.variants.json`.
- `DELETE /api/courses/{id}/lessons/{lid}/diagrams/{name}/variants/{vid}`
  (`learn` scope): Deletes a generated variant (`original` cannot be deleted).

### 8.4 Tutor Thread Integration (`internal/app/tutorpost.go`)

`thread.answer` (zero-tool inline tutor answers) is upgraded to extract and
compile:
- ```` ```d2 ```` blocks → saved as `t-<thread>-<n>.d2` and compiled via embedded D2
- ```` ```fig ```` blocks → saved as `t-<thread>-<n>.fig.json` and compiled via Go Tier A renderer
- ```` ```plantuml ```` blocks → saved as `t-<thread>-<n>.puml` and drawn with PlantUML; the preferred block

Just like today, a compile error gets one automatic repair turn before falling
back cleanly.

---

## 9. Diagrams in Exams

### 9.1 Data Model (`internal/exam/types.go` & `exam/bank.json`)

`Variant` gains two optional fields:

```go
type DiagramRef struct {
    Src       string     `json:"src"`                 // "exam/diagrams/<name>" or "lesson:<lesson-id>/<name>"
    Caption   model.Text `json:"caption,omitempty"`
    Mask      []string   `json:"mask,omitempty"`      // label IDs hidden as numbered pins 1..N
    Highlight []string   `json:"highlight,omitempty"` // region IDs emphasized in the stimulus
}

type Variant struct {
    // ... existing fields ...
    Diagram         *DiagramRef `json:"diagram,omitempty"`
    SolutionDiagram *DiagramRef `json:"solution_diagram,omitempty"`
}
```

- **`SecretFields` update:** Add `"solution_diagram"` to `exam.SecretFields` so
  it is stripped from attempt responses until the exam is submitted.
- **Reusing lesson diagrams safely:** Setting `"src": "lesson:0004-two-phase-commit/2pc-flow"`
  with `"mask": ["lbl-prepare", "lbl-abort"]` turns any existing lesson diagram
  into an exam question without duplicating files. Novel or modified scenarios
  (e.g., an intentionally buggy architecture for `spot_error`, or a new
  numerical supply/demand graph for `exercise`) live in `study/exam/diagrams/`.

### 9.2 Visual Stimulus on All Existing Formats

Any existing format (`mcq`, `multi`, `pick_false`, `justify_options`, `order`,
`short`, `open`, `exercise`, `spot_error`) can attach `diagram` (shown above the
prompt) and `solution_diagram` (shown in `ItemReview.vue` alongside
`model_answer`):

- **On-screen (`ExamRunner.vue`):** Renders `<DiagramFigure>` in `exam` mode
  (pinch-to-zoom lightbox enabled; "Redraw" and glossary popovers disabled
  during an active attempt so nothing leaks answers!).
- **Paper exam (`ExamPaper.vue`):** Renders the static `.svg` cleanly with
  print-safe light styling (`@media print` forces light `--diag-*` tokens). If
  `mask` is set, the SVG displays numbered pins `1, 2, 3...`.

### 9.3 New Auto-Gradable Visual Formats (0 AI Grading Tokens)

#### Format 1: `label_diagram` (Wave 1)

Masks chosen `data-label-id` nodes on the diagram into numbered pins
`1, 2, ..., k` and asks the learner to match each pin from a shuffled word bank
`options` (closed, auto-graded):

```json
{
  "id": "tx-2pc-v4",
  "format": "label_diagram",
  "level": 1,
  "minutes": 2,
  "diagram": {
    "src": "lesson:0004-two-phase-commit/2pc-flow",
    "mask": ["lbl-prepare", "lbl-vote-commit", "lbl-global-commit"]
  },
  "prompt": {
    "en": "Match each numbered label on the two-phase commit diagram.",
    "fr": "Associez chaque repère numéroté du schéma de validation à deux phases."
  },
  "options": [
    { "en": "PREPARE message", "fr": "Message PREPARE" },
    { "en": "VOTE_COMMIT", "fr": "VOTE_COMMIT" },
    { "en": "GLOBAL_COMMIT", "fr": "GLOBAL_COMMIT" },
    { "en": "GLOBAL_ABORT", "fr": "GLOBAL_ABORT" }
  ],
  "key": [0, 1, 2],
  "choice_points": 3,
  "model_answer": { "en": "1: PREPARE, 2: VOTE_COMMIT, 3: GLOBAL_COMMIT.", "fr": "1 : PREPARE, 2 : VOTE_COMMIT, 3 : GLOBAL_COMMIT." },
  "explanation": { "en": "...", "fr": "..." }
}
```

- `key[i]` is the index into `options` matching `diagram.mask[i]` (distractors
  in `options` are allowed and encouraged!).
- Auto-grading (`internal/exam/grade.go`): awards proportional credit
  `(correctMatches / len(key)) * choice_points`.
- Paper exam (`ExamPaper.vue`): prints the numbered diagram + lettered options
  list `A, B, C, D` + blank lines `1: ___  2: ___  3: ___`.

#### Format 2: `hotspot` (Wave 3, with Atlases & Maps)

Asks the learner to click the target semantic region (`data-region="<id>"`) on
the diagram:

```json
{
  "id": "cell-atp-v2",
  "format": "hotspot",
  "level": 1,
  "diagram": { "src": "lesson:0002-eukaryotic-cell/animal-cell", "mask": ["*"] },
  "prompt": { "en": "Click the organelle responsible for oxidative phosphorylation.", "fr": "Cliquez sur l'organite responsable de la phosphorylation oxydative." },
  "targets": ["nucleus", "mitochondria", "golgi", "er-rough", "lysosome"],
  "key": "mitochondria",
  "choice_points": 2
}
```

- On-screen: clicking a region highlights it and saves `{ "region": "mitochondria" }`.
- Paper exam fallback: renders lettered markers `A..E` over `targets` so the
  student writes the letter on paper.

### 9.4 Backend, Grading, Validation & Sharing

1. **Asset endpoint:** `GET /api/courses/{id}/exam/asset?path=diagrams/<file>`
   (`learnRead` scope, path-jailed to `study/exam/diagrams/`). Lesson-referenced
   exam diagrams reuse `GET /api/courses/{id}/lessons/{lid}/asset`.
2. **AI Grader context (`exam.grade`):** When an open/exercise/spot_error item
   has a `diagram`, the grading input includes:
   - the diagram's `.d2` or `.fig.json` source text (compact, exact), and
   - for `engine: "crop"`, the crop's callouts + the corresponding PDF digest
     `> Figure:` text (and image attachment when supported).
3. **Validation (`internal/library/validate.go` & `internal/exam/validate.go`):**
   - Accepts `.d2`, `.fig.json`, or legacy `.puml` as valid diagram sources
     (replacing the current `.puml`-only check).
   - Validates every `Variant.Diagram` and `Variant.SolutionDiagram` reference
     exists and warns if `.svg` is unrendered.
   - For `label_diagram`, verifies `len(mask) >= 2`, `len(key) == len(mask)`,
     all `key` indices are in range of `options`, and every masked id exists in
     the referenced diagram's `labels` (when `.fig.json` or `.labels.json` is
     present).
4. **`.carrel` package allowlist (`internal/share/allow.go`):**
   - `KindCourse` and `KindExam` include `exam/diagrams/**` (excluding dot files).
   - `KindLesson` already includes `lessons/<id>/diagrams/**` (excluding `t-*`),
     which automatically covers `.d2`, `.fig.json`, `.crop.png`, `.variants.json`,
     `--v<N>.*`, and `assets/*`.
   - When exporting `KindExam`, any `lesson:<lid>/<name>` referenced by a bank
     variant is either copied into `share/exam-lesson-diagrams/` or bundled
     alongside `exam/diagrams/` so standalone exam packages never break.

---

## 10. Domain-Aware Agent Prompting

Instead of embedding verbose per-engine syntax in every prompt, Carrel uses
on-demand discovery:

1. **Compact visual menu in `agent/common.md`**:
   - Lists all 10 engines (`d2`, `plot`, `structure`, `crop`, `atlas`, `scene`,
     `chem`, `chart`, `geo`, `wave`) and directs the agent to run
     `"{{carrel}}" visual guide <engine>` whenever it needs exact schema syntax
     or worked examples.
   - States the **crop vs. redraw rule**: crop from PDF when the lecture slide
     has irreplaceable visual fidelity (histology, X-rays, artwork, exact exam
     figures); author natively when clarity, bilingual labels, or clean vector
     geometry wins.
   - Uses `carrel asset search` + `carrel asset fetch` for domain icons instead
     of Font Awesome / PlantUML sprites.
2. **Exam bank guidance in `agent/bank.build.md`**:
   - For concepts with inherent visual structure (architectures, protocols,
     curves, timelines, hierarchies, anatomy, pathways, circuits, maps), at
     least one variant includes a `diagram` (reusing a lesson diagram with
     `mask` for `label_diagram` or `mask: ["*"]` + `targets` for `hotspot`, or
     authoring a fresh scenario in `study/exam/diagrams/` for `spot_error` /
     `exercise`).
3. **Dedicated redraw prompt (`agent/diagram.redraw.md`)**:
   - Lean prompt for the student "Redraw clearer" job (handles the 4 presets,
     preserves factual alignment with course sources, writes `<name>--v<N>.*`,
     renders, and updates `<name>.variants.json`).

---

## 11. Phased Implementation Plan

> **Status:** Waves 1, 2, and 3 are all **implemented**. Shipped engines:
> `d2`, `plot`, `structure`, `crop`, `atlas`, `chem`, `chart`, `scene`, `geo`,
> and `wave` (plus legacy `puml`), along with `label_diagram` / `hotspot` exam
> formats and zero-token diagram drills (`POST .../diagrams/:name/drill`).

### Wave 1 — Foundation, Easy Pure-Go Primitives, Redraw & Exam Diagrams *(Implemented)*

1. **Package `internal/visual/` + Unified `carrel render`**
   - Engine registry dispatching `.d2`, `.fig.json` (`plot`, `structure`, `crop`),
     and `.puml` (legacy).
   - Embedded **D2** (`oss.terrastruct.com/d2`) with Carrel theme token
     post-processing, `data-region` / `data-label-id` tagging, and local asset
     embedding.
   - Pure-Go **`structure`** renderer (`timeline`, `pyramid`, `stack`, `strata`
     with embedded USGS lithology `<pattern>`s).
   - Pure-Go **`plot`** renderer (safe math expression parser, curves, shaded
     regions, equilibria, drop-lines, vectors, annotations).
   - **`carrel crop`** + **`crop`** callout overlay renderer (built on
     WASM in Go's `internal/pdf`; in-process `pdf::PdfiumEngine` in Rust, with the
     external Poppler/mutool engine as fallback).
   - **`carrel visual guide <engine>`** CLI command.
2. **Multi-Domain Asset Registry (`internal/assets/` + `carrel asset`)**
   - Generalize `internal/icons/` to support `tech:`, `ui:`, `bio:`, `med:`,
     `elec:`, `geo:`, plus attribution metadata (`credits`), keeping `carrel icon`
     as a backward-compatible alias.
3. **Semantic Vue Renderer + "Redraw Clearer" UI**
   - Upgrade `DiagramFigure.vue` + `ImageLightbox.vue`: sanitized inline SVG,
     adaptive dark/light tokens, EN/FR label swap, KaTeX `$...$` math
     hydration, glossary hover popovers, attribution micro-footer.
   - Add "Redraw" popover: one optional note (`custom`; `redraw_clean` when it is
     empty; the API also takes `simplify` and `step_by_step`),
     non-destructive `<name>.variants.json` switcher, API endpoints, and
     `diagram.redraw` job.
   - Upgrade `tutorpost.go` to compile ```` ```d2 ```` and ```` ```fig ```` blocks
     in lesson threads.
4. **Exam Diagrams v1 + `label_diagram`**
   - Add `Diagram` & `SolutionDiagram` to `exam.Variant` (and `solution_diagram`
     to `SecretFields`), add `label_diagram` format + auto-grading, add
     `GET /api/courses/{id}/exam/asset`, update `ExamRunner.vue`,
     `ExamPaper.vue`, `ItemReview.vue`, `exam.grade` context, `validate.go`, and
     `share/allow.go`.
5. **Prompts & Docs**
   - Update `agent/common.md`, `agent/lesson.create.md`, `agent/bank.build.md`,
     `agent/thread.answer.md`, add `agent/diagram.redraw.md`, and update
     `docs/formats.md` + `docs/api.md`.

### Wave 2 — Chemistry, Statistical Charts & Curated Atlases *(Implemented)*

1. Tier B SVG snapshot cache endpoint (`PUT /api/courses/{id}/diagrams/cache`)
   and pre-export / pre-print snapshot pass.
2. **`chem`** engine: Go SMILES syntax validator + lazy-loaded Vue
   `SmilesDrawer` renderer + reaction scheme layout (and embeddable molecule
   SVGs inside D2 pathways).
3. **`chart`** engine: Go schema validator + lazy-loaded `Vega-Lite` renderer
   themed with Carrel tokens.
4. **`atlas`** engine: Pure-Go SVG region highlighter + auto-callout placer +
   first 15–20 curated open-licensed Biology/Medicine/Anatomy SVG templates
   (animal/plant cell, heart, brain, neuron, nephron, lungs, digestive tract,
   DNA/mitosis).

### Wave 3 — Maps, Physics/EE Schematics & `hotspot` Exams *(Implemented)*

1. **`geo`** engine: `d3-geo` + bundled Natural Earth TopoJSON (world,
   continents, Europe, France, US, historical outlines) + Go ISO-code validator.
2. **`scene`** engine: Pure-Go 2D vector/optics/geometry & IEC circuit
   micro-renderer.
3. **`wave`** engine: Lazy-loaded `WaveDrom` for digital timing & bitfields.
4. **`hotspot`** exam format (click-the-region auto-grading + paper-exam letter
   fallback) and zero-token "Drill this diagram" generator from any lesson's
   `atlas`, `geo`, `plot`, or `structure` figure.

---

## 12. Verification Criteria (All Waves)

- `go test ./...` passes with unit tests covering:
  - Embedded **D2** compilation (light/dark CSS var rewriting, ELK nested
    containers, inline math, local icon embedding, `.labels.json`, error line
    numbers).
  - Pure-Go Tier A renderers: **`structure`** (all 4 layouts + 10 USGS
    patterns), **`plot`** (math expression parser, discontinuities, shading),
    **`crop`** (PDFium bounds + callouts, restricted-course refusal),
    **`atlas`** (all 15 embedded templates + non-overlapping auto-callouts),
    and **`scene`** (`physics` + 16 IEC `circuit` components).
  - Tier B Go validators: **`chem`** (SMILES + reactions), **`chart`**
    (Vega-Lite inline data), **`geo`** (ISO lookup + scopes), and **`wave`**
    (`signal` + `reg`), plus `TestGuideExamplesRender` rendering every worked
    JSON guide example automatically.
  - **`asset`** search/fetch normalization and credit extraction.
  - **`exam`** validation, `SecretFields` stripping of `solution_diagram`,
    `label_diagram` & `hotspot` auto-grading, zero-token `BuildDiagramDrill`
    modes, Tier B `PUT /diagrams/cache`, and `.carrel` export allowlist for
    `exam/diagrams/**`.
  - **`tutorpost`** extraction and repair of ```` ```d2 ```` and ```` ```fig ````
    blocks.
- `bun run build` (`vue-tsc -b && vite build`) passes cleanly with zero type
  errors and lazy-loaded chunks for Tier B engines (`smiles-drawer`,
  `vega-lite`/`vega`, `d3-geo`/`world-atlas`, `wavedrom`).
- Single `carrel` binary builds cleanly with `CGO_ENABLED=0` and passes
  `carrel doctor` + CLI render smoke tests with zero external tools installed.
