# Carrel Visual Architecture v2 — Design & Iteration Doc

> **Status**: Draft for iteration (no code changes yet).
> **Scope**: Fixes all current diagram quality/UX regressions, unlocks the full D2 v0.7.2 engine, integrates real scientific/technical SVG libraries (Bioicons, Servier Medical Art, NIH BioArt, Terrastruct icons, `svg_schematic` patterns), introduces tree-structured visual guides, and evaluates multi-agent diagram generation.
> **Constraint**: Preserves Carrel's single-binary, zero-install guarantee (`CGO_ENABLED=0`, no mandatory Java/Python/Node/Playwright runtime).

---

## 1. Problems We Observed

Grounded in real rendered lessons (`kubernetes/0002-cluster-architecture`, biology digestive-system plate) and the 371-second `diagram.redraw` agent log:

| # | Problem | Root Cause in Current Code |
|---|---|---|
| **P1** | **Broken D2 aspect ratios & illegible tiny fonts** (e.g., Kubernetes Control Plane and Worker Node stacked into a ~1:3 vertical tower) | `internal/visual/d2.go` runs ELK with `nil` options and default `direction: down` whenever brace depth `>= 2`. `DiagramFigure.vue` caps inline SVGs at `max-height: 520px`, shrinking a 1800px-tall SVG to ~28% scale. |
| **P2** | **Harsh dark-gray containers, poor contrast, flat aesthetics** | `d2.go` uses `NeutralGrey`, whose container fills (`B2`–`B4`) are not mapped in `d2HexToVar` (or map to `--diag-rule-strong`), turning boundaries into solid gray blocks. Edge labels have no halo and clash with crossing lines. Sketch, shadows, and animations are unused. |
| **P3** | **Loss of C4 formalism, legends & colored icons** | `d2Prelude` only defines 6 generic classes (`focus`, `external`, `ok`, `warn`, `danger`, `muted`)—zero C4 classes, no `[system]`/`[container]`/`[component]` stereotype pattern, no legend support, and no colored icon pack guidance (agents pick flat black Lucide outlines). |
| **P4** | **Crude biology SVGs & clipped callout labels** | `internal/visual/atlases/digestive-system.svg` is 28 lines of hand-coded geometric shapes. `atlas.go` hardcodes `canvasW = 960` with `158px` side margins and no `<tspan>` wrapping, chopping labels off both edges. Real `bio:` (Bioicons/Servier) assets are never wired into `atlas`. |
| **P5** | **D2 diagrams vanish in `ImageLightbox`** | D2 emits an outer `<svg viewBox="...">` with no `width`/`height` wrapping an inner `<svg>`. In `ImageLightbox.vue`, `.lb-svg` is an auto-sized flex item with `.lb-svg svg { width: auto; height: auto }`, collapsing the `<svg>` to `0px × 0px` and breaking the inner `<svg>`. |
| **P6** | **Slow, noisy agent runs (371s, 30+ tool calls)** | `carrel visual guide d2` is a 20-line stub; agents load unrelated docs, run 18 sequential `asset search`/`fetch` calls, and read giant raw `.svg` files 3 times because `carrel render` outputs no layout/dimension feedback. |

---

## 2. Goals & Measurable Success Criteria

1. **Publication-grade visual craft**:
   - Diagrams fit naturally on screen (**target aspect ratio `0.75` to `2.2`**), readable without zooming, and zoom cleanly in `ImageLightbox` at any scale.
   - Clean light/dark adaptive contrast (`--diag-*` tokens), crisp shadows, optional hand-drawn `sketch` aesthetic, and smooth animations (`style.animated`, `steps`).
2. **Strict domain formalism where it matters**:
   - C4 diagrams look like real C4 (dashed boundaries, `[system]`/`[container]`/`[component]`/`[database]` stereotypes, colored official icons, mandatory Legend).
   - ER uses `sql_table`, UML uses `class`, sequences use `sequence_diagram`, circuits use clean relative-anchor schematics, biology uses real peer-reviewed scientific SVGs with zero clipped labels.
3. **Zero-pollution, tree-structured agent context**:
   - Base prompt (`agent/common.md`) carries only a ~15-line router table.
   - An agent loads **exactly one** leaf guide (`d2/c4`, `d2/steps`, `atlas`, etc.) per diagram.
4. **Fast, verifiable render loop**:
   - Single-command batch icon fetching (1 call instead of 18).
   - `carrel render` runs a **0-token deterministic quality gate** (dimensions, aspect ratio, clipped text, missing legend/icons) and prints actionable diagnostics.
   - Target redraw time: **< 60s** (down from 371s).
5. **Single-binary portability**:
   - Everything works out of the box with `CGO_ENABLED=0` and zero external runtimes. Optional external tools (e.g., `d2plugin-tala` if installed) are opportunistic enhancements, never requirements.

---

## 3. Harnessing D2 v0.7.2 to Its Full Potential

Our embedded `oss.terrastruct.com/d2 v0.7.2` already ships the following capabilities in Go—we just need to expose and tune them in `internal/visual/d2.go` and `web/src/lib/diagramSvg.ts`:

### 3.1 Directives & Render Engine (`d2.go`)
Support concise `# carrel:` header directives on `.d2` files:

| Directive | Effect |
|---|---|
| `# carrel: layout=elk \| dagre \| tala` | Default `elk` for nested containers (depth `>= 2`) with tuned `d2elklayout.ConfigurableOpts` (`NodeSpacing: 45`, `EdgeNodeSpacing: 30`, `Padding: "[top=36,left=28,bottom=28,right=28]"`). Opportunistically use `d2plugin-tala` if `layout=tala` and binary is on `PATH`, falling back cleanly to ELK. |
| `# carrel: sketch=true \| false` | Enables `d2svg.RenderOpts.Sketch` (hand-drawn editorial textbook feel). |
| `# carrel: animate=1500` | Compiles D2 `steps:` / `scenarios:` / `layers:` into a single self-contained animated SVG via `d2animate.Wrap(...)` (ideal for algorithms, 2PC, Raft, K8s scheduling, and `step_by_step` redraws). |
| `# carrel: legend=focus:Core,c4_container:Component,c4_optional:Optional` | Appends a clean, theme-adaptive Legend box in the SVG corner automatically—zero manual D2 boilerplate and guaranteed visual consistency. |

### 3.2 Theme Overrides & C4 Prelude (`d2.go`)
- Use `d2target.ThemeOverrides` (`B1..B6`, `N1..N7`) instead of relying on raw `NeutralGrey` defaults so nested containers render as subtle light-tinted / transparent surfaces with crisp dashed borders (both light & dark mode via `--diag-*`).
- Expand `d2Prelude` with semantic + C4 classes:
  - **General**: `focus`, `external`, `ok`, `warn`, `danger`, `muted`
  - **C4**: `c4_person`, `c4_system`, `c4_container`, `c4_component`, `c4_db`, `c4_boundary` (transparent/light fill, `stroke-dash: 5`), `c4_optional` (dashed border, muted)
  - **Polish**: `card` (`style.shadow: true; style.border-radius: 8`), `flow` (`style.animated: true`)
- Ensure `DOMPurify` (`web/src/lib/diagramSvg.ts`) allows `<animate>`, `<animateTransform>`, `<filter>`, `<feDropShadow>`, `<title>` (tooltips), and `<style>` keyframes while remaining XSS-safe (no `<script>`, no `on*` handlers, no `foreignObject` JS).

### 3.3 Native D2 Diagram Types We Should Actively Use
- **C4 Architecture**: `c4_boundary` + `grid-columns: 2` for sibling containers (e.g., Control Plane beside Worker Node!) + `shape: person` + `shape: cylinder` + official colored icons + `# carrel: legend=...`
- **Databases / ER**: `shape: sql_table` with `constraint: primary_key | foreign_key | unique`
- **OOP / Design**: `shape: class` with fields, methods, visibility (`+`, `-`, `#`)
- **Protocols / Distributed Systems**: `shape: sequence_diagram` with spans and notes
- **Multi-step Processes**: `steps: { 1: ...; 2: ... }` + `# carrel: animate=1500`
- **Memory / Layers / Matrices**: `grid-columns` / `grid-rows`

### 3.4 Lightbox Fix (`ImageLightbox.vue`)
- Parse the SVG's `viewBox` (`W × H`) in `ImageLightbox.vue` (or size `.lb-svg` explicitly via `width: min(92vw, calc(85vh * ratio))` / `aspect-ratio: W / H`) and style **only** `.lb-svg > svg { width: 100%; height: 100%; display: block; }` so D2's nested inner `<svg>` is never overridden and never collapses to `0×0`.
- Scope/prefix SVG `<defs>` IDs (or render the lightbox SVG in a fresh isolated container / `blob:` URL when non-interactive) so inline page `<defs>` never collide with modal `<defs>`.

---

## 4. Harnessing External Visual & Scientific Resources

| Resource | What It Offers | License & Format | How Carrel Should Integrate It |
|---|---|---|---|
| **Bioicons** (`bioicons.com` / `duerrsimon/bioicons`) | 2,000+ scientific bio/chem/lab SVGs, **including SVG conversions of Servier Medical Art (SMART)** | CC0 / CC BY 3.0–4.0 / MIT — **native SVG**, GitHub JSON index | Already wired as `bio:` in `internal/assets`. Upgrade `atlas` so any figure can use `"source": "bio:<slug>"` (or local `.svg`) as its plate, auto-displaying the CC-BY credit caption! |
| **Servier Medical Art** (`smart.servier.com`) | Gold-standard medical & anatomical illustrations | CC BY 4.0 — distributed natively as `.pptx`/`.png` (not raw SVG) | Primarily accessed as **clean SVGs via Bioicons** (`bio:` pack), plus allow `atlas` to accept high-res transparent `.png` plates with vector SVG callouts when a Servier plate isn't in Bioicons yet. |
| **NIH BioArt Source** (`bioart.niaid.nih.gov/discover`) | 2,000+ professional medical & microbiology illustrations by NIH illustrators | Mostly **Public Domain / CC0** — SVG, PNG, AI, EPS (no public REST API) | 1. **Replace** Carrel's 15 crude hand-coded embedded `atlases/*.svg` (digestive system, heart, neuron, cell, etc.) with real Public Domain / CC0 NIH BioArt & Bioicons SVGs (with attribution metadata).<br>2. Support direct `https://` SVG fetch via `carrel asset fetch` + optional curated `nih:` manifest JSON bundled in Carrel. |
| **Terrastruct Official Icons** (`icons.terrastruct.com`) + **Devicon** + **Tinted Lucide** | Crisp, colorful official architecture icons (K8s, AWS, GCP, Azure, Dev, Infra, Essentials) | Permissive / official brand icons — SVG | Add `infra:` / `k8s:` / `cloud:` search/fetch (or direct Terrastruct icon catalog) + add `--color=#2563eb` tinting to `ui:` Lucide icons so role icons look cohesive, never flat black. |
| **Batch `carrel asset fetch`** | Cuts 18 icon calls down to 1 | Built-in Go CLI | Allow `carrel asset fetch --dir diagrams/assets tech:kubernetes ui:server#2563eb tech:etcd ...` to fetch, normalize, tint, and report credits in one parallel Go call! |
| **`svg_schematic`** (`svg-schematic.readthedocs.io`) | Ken Kundert's Python library for clean circuit schematics using relative anchors (`W=r.E`, `N`/`S`/`E`/`W`, named pins `p`/`n`) and orthogonal wires | MIT — Python library | **Do not** add Python as a required runtime. Instead, adopt its exact **relative-anchor + named-pin + auto-orthogonal-wire** grammar in Carrel's pure-Go `scene` circuit engine (`internal/visual/scene.go`) so agents write clean declarative circuits without manual pixel math. |

### Fixing `atlas.go` Callout Clipping (Immediate)
- Replace hardcoded `canvasW = 960` / `158px` margins with:
  1. **Word-wrapped `<tspan>` labels** (max ~24 chars per line, up to 3 lines).
  2. **Dynamic side margins** computed from the longest wrapped label line + padding (`>= 24px` gutter from `x = 0` and `x = canvasW`), so labels can *never* clip off either edge.
  3. **Custom plate support**: `spec.plate` can be a built-in curated ID *or* a relative local `.svg` / `.png` fetched via `carrel asset fetch bio:...`, with coordinate callouts in normalized `[0..1, 0..1]` space (so agents don't have to guess raw SVG pixel bounds!).

---

## 5. Tree-Structured Context ("Skill per Diagram Type")

Instead of dumping all diagram instructions into `agent/common.md` (which pollutes context) or giving a 20-line flat stub (which causes bad diagrams), we structure visual knowledge as a **2-level decision tree**:

```text
agent/common.md  (~15 lines: router table ONLY)
  ├── Architecture / C4 / Flow / UML / ER / Sequence / Steps
  │     └── carrel visual guide d2          (Core rules: aspect ratio, sketch, classes, legend)
  │           ├── carrel visual guide d2/c4        (Boundaries, stereotypes, grid-columns, legend, icons)
  │           ├── carrel visual guide d2/sequence  (shape: sequence_diagram, spans, notes)
  │           ├── carrel visual guide d2/er        (shape: sql_table, PK/FK, cardinality)
  │           ├── carrel visual guide d2/uml       (shape: class, visibility, relations)
  │           ├── carrel visual guide d2/steps     (steps: / scenarios:, # carrel: animate=1500)
  │           └── carrel visual guide d2/grid      (grid-columns/rows, stacks, matrices)
  ├── Biology / Anatomy / Medicine
  │     └── carrel visual guide atlas       (Bioicons/NIH plates, normalized [0..1] pins, credits)
  ├── Math / Econ / Physics / Stats curves
  │     └── carrel visual guide plot
  ├── Timelines / Pyramids / Stacks / Strata
  │     └── carrel visual guide structure
  ├── Circuits / Free-body / Optics
  │     └── carrel visual guide scene       (Relative anchors + orthogonal wires)
  ├── Chemistry / Charts / Maps / Waveforms
  │     └── carrel visual guide chem | chart | geo | wave
  └── Icons & Scientific SVGs
        └── carrel visual guide assets      (Batch fetch, tinting, packs: tech/infra/bio/med/ui)
```

### Deterministic 0-Token Quality Gate in `carrel render`
Every `carrel render <file>` automatically analyzes the generated SVG and prints structured diagnostics:
```text
OK lessons/0002/diagrams/cluster--v2.svg (980x640, ratio 1.53, engine=d2/elk, sketch=true)
WARN aspect ratio 0.31 is very tall (520x1680) — use `direction: right` or `grid-columns: 2`
WARN C4 diagram has containers but no legend — add `# carrel: legend=...`
WARN text element overflows viewBox left edge by 42px
```
Agents get instant, exact feedback without ever reading thousands of lines of raw SVG.

---

## 6. Agent Execution, Context Hygiene & Cost Optimizations

To cut latency (from 371s to `< 60s`) and protect user quotas across external agent CLIs (Claude, Codex, Antigravity, OpenCode, Kilo), Carrel combines **7 high-leverage agent patterns**—explicitly **skipping** embedding-based semantic caching:

### 6.1 Prefix-Stable Prompt Caching (50–90% input discount)
Every prompt assembled in `internal/agent/prompt.go` follows a strict **Static → Volatile** byte order (verified by a unit test in `prompt_test.go`):
1. **Frozen global prefix**: Role, rules, and 15-line visual router (`agent/common.md`).
2. **Course-stable block**: Course metadata, glossary, and syllabus outline (byte-identical across jobs in a study session).
3. **Guide-stable block**: Leaf guide (e.g., `d2/c4`) — byte-identical across parallel diagram workers so workers 2..N hit ~90% prompt cache reads.
4. **Volatile suffix (strictly last)**: `{{today}}`, job ID, target file path, user redraw note, active lesson section.

### 6.2 Declarative Specs ("Code-as-Action") + Tool Call Batching
Instead of 18+ sequential micro-calls (`asset search` × 9, `asset fetch` × 9, `render`, `read svg`, `validate`):
* **Declarative `.d2` / `.fig.json` dependencies**: Agents declare required icons, legend, layout, and sketch mode right in the diagram header:
  ```d2
  # carrel: layout=elk sketch=true
  # carrel: assets=k8s:tech:kubernetes, etcd:tech:etcd, user:ui:user#2563eb, server:ui:server#2563eb
  # carrel: legend=focus:Core, c4_container:Component, c4_optional:Optional
  ```
  `carrel render` resolves, fetches (in parallel Go HTTP), tints, caches, embeds, renders, and runs the quality gate in **one step**—collapsing a 30-turn loop into **2 turns** (write → render).
* **Batch CLI verbs** when explicit lookup is needed:
  * `carrel asset resolve --dir diagrams/assets k8s=tech:kubernetes user=ui:user#2563eb ...` (1 call, parallel fetch + fallback + JSON manifest).
  * `carrel render --validate --variant v2 <file>` (render + quality gate + `variants.json` update + course validation in 1 call).
  * `carrel pages <digest.md> 4,7-9,12` (multi-range page fetch in 1 call).
* Intermediate payloads (icon SVG XML, HTTP responses, full rendered SVG) stay inside Go and **never** enter the LLM's context window.

### 6.3 Aggressive Context Hygiene (Truncation & Sliding-Window Compaction)
* **Strict tool output truncation**: Agents must **never** `Read` raw `.svg` files (50–150 KB of base64 XML). `carrel render` outputs a compact `<= 10`-line diagnostic summary; `carrel asset search` caps at 5 one-line rows (`spec | title | license`).
* **Sliding-window / episodic state compaction**: For multi-step jobs (tutor sessions, multi-diagram lessons, long digests), replace completed turns with a deterministic state summary (`Completed: X, Y. Current state: Z`, ~240 chars per item, extending `cost-and-context.md` C1) so prompt size stays bounded instead of growing linearly.

### 6.4 Cascade Routing & Deterministic Pre/Post-Checks
Pair objective Go guardrails with dynamic model tiering so cheap/free tiers handle routine work and flagship/vision models only run when needed:
* **Tier 0 (0 tokens — Deterministic Go)**: Pre-checks (JSON/D2 syntax, required fields, `fsutil.SafeJoin`) and post-checks (`carrel render` geometry/aspect-ratio/clipping/legend gate, `exam.AutoGrade`, glossary drills, local PDF text extraction).
* **Tier 1 (Fast / free model)**: First-pass simple diagrams, `thread.answer`, `materials.classify`, `lesson.translate`.
* **Tier 2 (Deep reasoning model)**: Auto-escalate only if Tier 1 fails the Go gate twice, or for high-complexity tasks (`course.plan`, dense C4, rejected redraws).
* **Tier 3 (Vision critic)**: Trigger only on `diagram.redraw` or when the Go gate flags dense crossings / borderline aesthetics.

### 6.5 Agent-as-Tool & Parallel Fan-Out
* Expose diagram generation as a stateless CLI tool (`carrel agent draw --guide d2/c4 --out ... --brief ...`) callable by parent jobs (`lesson.create`) or run in parallel by Carrel's job runner.
* **Parallel fan-out with early exit**: Multiple independent diagrams in a lesson run concurrently (sharing the same cached prefix); asset resolution fans out across packs in parallel and cancels remaining lookups as soon as a canonical match resolves.

### 6.6 Caching Policy: Exact Content-Hash Only (No Semantic Caching)
* **Use exact / content-hash caching**: `SHA-256(pdf)` for shareable digests, `(spec, color, size)` for local icon/asset cache (`~/.carrel/cache/assets/`), `SHA-256(source + assets + renderOpts)` for instant no-op renders.
* **Skip embedding-based semantic caching**: Avoids bundling an embedding runtime or requiring extra API keys, and prevents subtle tutoring/exam false positives where near-identical questions (*"2PL vs strict 2PL"* vs *"2PL vs S2PL deadlocks"*) require different explanations.

---

## 7. Weighing a Multi-Agent Architecture

Should Carrel keep diagram authoring inside the main lesson-writing agent, or split it across specialized agents?

### The Three Architectural Options

| Dimension | Option A: Single-Agent + Tree Guides + Render Gate | Option B: Full Multi-Agent (Author → Illustrator → Vision Critic) | Option C (Recommended): Hybrid — Decoupled Diagram Worker + Deterministic Gate + Selective Vision Critic |
|---|---|---|---|
| **Context cleanliness** | Medium — lesson text + course slides + diagram syntax all share one window | High — each role sees only its own task & 1 leaf guide | **High** — Lesson Author emits only compact diagram *briefs* (`id`, `kind`, `facts`, `labels`); each Diagram Worker loads only 1 leaf guide |
| **Wall-clock latency** | Slow on multi-diagram lessons (sequential) | High overhead if every trivial diagram spawns 2–3 agent turns | **Fast** — diagrams in a lesson run **in parallel**; deterministic Go gate finishes in `< 200ms` |
| **Token cost** | Low–Medium (wasteful if agent iterates blindly) | High (extra system prompt + vision tokens on every single figure) | **Low–Medium** — 0-token Go gate catches ~80% of bugs (ratio, clipping, syntax, legend); Vision Critic only triggers when gate warns or on `diagram.redraw` |
| **Visual quality** | Good for simple diagrams; can still miss subtle overlaps or awkward aesthetics | Highest — a visual critic catches subtle label collisions & layout aesthetics | **Very High** — deterministic checks + targeted visual critique where it actually matters |
| **Implementation complexity in `_carrel`** | Low (prompt + CLI changes only) | High (new orchestrator state machine, SVG→PNG rasterizer for vision, retries, cost tracking) | **Medium (incremental!)** — Phase 1–2 ship the engine/guides/gate (works immediately for single-agent & redraw); Phase 3 adds `carrel agent draw` + parallel Diagram Workers + optional Vision Critic |

### Recommendation: **Option C (Phased Hybrid)**
1. **Do NOT use multi-agent to compensate for a broken renderer or missing guides.** Fixing D2 layout/theme, `atlas` clipping, `ImageLightbox`, declarative `# carrel: assets=...`, tree guides, prefix-stable prompts, and the 0-token Go quality gate solves **~85% of the pain immediately** at zero extra token cost.
2. **Once the deterministic foundation is solid, split diagram authoring into `carrel agent draw` (Agent-as-Tool)** during `lesson.create`:
   - **Lesson Author** writes clean prose + compact diagram briefs (never touches D2/atlas/asset tools).
   - **Diagram Workers** run in parallel (1 per diagram, sharing the cached guide prefix), using declarative `# carrel: assets=...` + `carrel render` (with the Go quality gate).
   - **Selective Vision Critic** (only on `diagram.redraw`, complex multi-container diagrams, or when the Go gate flags a warning): rasterizes SVG → PNG and gives 1 concise critique if overlapping/unbalanced.

---

## 8. Proposed Phased Rollout

* **Phase 1 — Immediate Fixes, Core D2/Atlas Polish & Single-Shot Tooling** (highest impact, lowest risk)
  1. Fix `ImageLightbox.vue` D2 `0×0` collapse + `DOMPurify` allowlist for sketch/shadows/animations/tooltips.
  2. Upgrade `d2.go`: `ThemeOverrides`, tuned ELK `ConfigurableOpts`, C4 prelude classes, `# carrel: sketch`, `# carrel: animate` (`d2animate.Wrap`), `# carrel: legend`, and `# carrel: assets=...` declarative icon auto-resolution.
  3. Add the **0-token Go Render Quality Gate** (`carrel render` compact 8-line diagnostic output: dimensions, aspect ratio, clipping/overflow warnings, missing C4 legend, `--validate`, `--variant`).
  4. Fix `atlas.go` callout wrapping & dynamic margins + support `bio:` / local `.svg` / transparent `.png` plates with auto-attribution.
  5. Add batch `carrel asset resolve` + `--color` tinting on `ui:` + Terrastruct/official icon support + local content-hash cache.
  6. Enforce **prefix-stable prompt ordering** in `internal/agent/prompt.go` (with unit test).
* **Phase 2 — Tree-Structured Guides, Real Scientific Plates & Circuit Grammar**
  1. Implement 2-level `carrel visual guide` tree (`d2/c4`, `d2/sequence`, `d2/er`, `d2/uml`, `d2/steps`, `d2/grid`, `atlas`, `assets`) and slim `agent/common.md` to a ~15-line router.
  2. Replace the 15 crude embedded `atlases/*.svg` plates (starting with digestive system, heart, neuron, cell, kidney) with real Public Domain NIH BioArt / Bioicons SVGs.
  3. Upgrade `scene.go` circuits with `svg_schematic`-style relative anchor placement + orthogonal auto-wiring.
* **Phase 3 — Hybrid Multi-Agent (`Agent-as-Tool`) & Cascade Routing**
  1. Add `carrel agent draw` (Agent-as-Tool) and parallel Diagram Worker fan-out in `lesson.create`.
  2. Add dynamic cascade routing (Tier 0 Go gate → Tier 1 fast → Tier 2 deep on repeated gate failure → Tier 3 selective Vision Critic).

---

## 9. Open Decisions for Iteration

1. **Sketch mode default**: Should `sketch` (hand-drawn style) be **on by default** for conceptual/C4/flow D2 diagrams (opt-out with `sketch=false` for `sql_table`/`class`), or **opt-in** per diagram (or a course/app setting)?
2. **NIH BioArt & Servier plates**: Should we bundle a curated set of ~15–20 real Public Domain NIH BioArt / Bioicons SVGs directly in the binary (replacing the crude embedded plates, ~300–500 KB total) *in addition* to on-demand `bio:` fetching?
3. **Rollout order**: Ship **Phases 1 + 2** first and test on your Kubernetes & biology diagrams before wiring Phase 3 (`carrel agent draw` + cascade routing + Vision Critic), or design the Phase 3 contract upfront?
4. **Git hygiene**: Commit the completed P0 features (glossary drills, sprints, daily target, `code_trace`, `parsons`) first before starting Phase 1?
