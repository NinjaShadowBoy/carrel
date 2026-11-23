# Carrel

A local study app. Carrel plans a course, writes short lessons from your course
materials or from trusted sources, answers your questions inside a lesson,
draws domain-specific diagrams across sciences, engineering, medicine, law and
humanities (embedded D2, math/econ plots, timelines/pyramids/stratigraphy,
anatomical atlases, chemistry SMILES, charts, physics/circuits, maps, timing
waveforms and annotated PDF crops), and checks what you learned with timed
exams — including visual, labeling and hotspot questions — that a strict AI
examiner grades. Weak concepts come back on a spaced schedule, in a new
question format each time.

The AI work runs through an AI command-line tool on your computer. With nothing
set up, Carrel downloads OpenCode (or Kilo Code) and uses its free models: no
account and no API key. If you have Claude Code, Codex, Antigravity, Cursor,
GitHub Copilot, Cline or Kiro, Carrel can use your account instead. When one
AI runs out of usage, a task moves on to the next one that still works
([docs/provider-fallbacks.md](docs/provider-fallbacks.md)). Carrel stores no
API key and sends nothing anywhere else.
Everything you create is plain files in a folder you choose.

## Run

1. Start `carrel` (double-click on Windows). It opens your browser on
   `http://127.0.0.1:4517`.
2. If no AI tool is set up, the library page offers "Set up free models":
   Carrel downloads OpenCode (about 125 MB) into its own folder and checks that
   a free model answers. To use another AI tool instead,
   install it and sign in from Settings > AI.
3. Diagrams work out of the box with zero extra installs (D2, PDFium and all
   pure-Go renderers ship inside the `carrel` binary; PlantUML/Java is kept
   only as an optional legacy fallback for old `.puml` files).
4. Pick a library folder. Each course is a subfolder; existing course files
   stay where they are.

### On your phone

Click the phone button at the top, turn on phone access and scan the QR code
with the phone (same Wi-Fi as the PC). The phone reads lessons, takes exams
and uploads exam scans; the PC keeps running the AI jobs, so it must stay on.
Only paired devices get in, and the PC lists and revokes them. The connection
is plain HTTP: use it on a home network you trust. `carrel --lan` turns phone
access on for one run.

Away from home, click "Set up Tailscale" in the same dialog. Carrel installs
[Tailscale](https://tailscale.com/download) (free for personal use), signs the
PC in and turns on an HTTPS address; you accept the Windows prompt and the
pages it opens. Then install the Tailscale app on the phone (the dialog shows
a QR code) and sign in with the same account. The QR code for Carrel then uses
the HTTPS address, which works anywhere, and the phone can install Carrel as
an app. On a course page the phone can then "Keep on this phone" to read the
lessons, glossary and reference sheets with the PC off. Details:
[docs/api.md](docs/api.md#phone-access).

## Build

```
scripts/build.ps1            # Windows + Linux
scripts/build.ps1 -Darwin    # also macOS
scripts/build.sh             # Windows + Linux
scripts/build.sh --darwin    # also macOS
```

Both build the web UI (`web/`, Vue 3 + TypeScript) and embed the SPA into one
Windows and one Linux binary in `dist/`; macOS binaries are built only with the
Darwin flag.

Development: run `scripts/dev.ps1` for full-stack hot reload, or run
`go run ./cmd/carrel --no-browser` alongside `bun run dev` in `web/` (Vite
proxies `/api` to the Go server). Run `carrel doctor` to check local health,
embedded engines, AI CLIs and recent logs.

## Releases

Add what changed for learners to [CHANGELOG.md](CHANGELOG.md) under
"Unreleased" as you go. For a release, rename that section to the version and
date, then tag the commit (`git tag v0.2.0`): the build stamps the version
from the tag, and Carrel shows the changelog once after an update.

## Docs

| File | Content |
|---|---|
| [AGENTS.md](AGENTS.md) | Quick rules and mandatory commands for contributors and AI builders |
| [docs/design.md](docs/design.md) | Architecture, decisions, learning loop, research basis |
| [docs/engineering-guide.md](docs/engineering-guide.md) | Package layering, observability, Go/Vue best practices and antipatterns |
| [docs/visual-engine.md](docs/visual-engine.md) | Multi-domain visual engine architecture, schemas, redraws and exam diagrams |
| [docs/api.md](docs/api.md) | HTTP API and types |
| [docs/formats.md](docs/formats.md) | On-disk formats of a library |
| [docs/diagrams/](docs/diagrams/) | C4 context, container and component diagrams (PlantUML + SVG) |
| [agent/](agent/) | Instructions given to the AI for each job |

Render any diagram with Carrel itself: `carrel render <file.d2|file.fig.json|file.puml>`.
