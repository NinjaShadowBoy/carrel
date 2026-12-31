# Third-Party Notices

Carrel's own source code is MIT-licensed. Compiled Carrel binaries and installers
are distributed under GPL-3.0-only because they link the `pdfium` Rust crate
listed below. Their source is the matching `v<version>` tag of
https://github.com/NinjaShadowBoy/carrel.

This file covers components that need explanation. `THIRD_PARTY_LICENSES.txt`
(in `licenses/` in the source) lists every Rust and npm package with its license text.

Carrel includes or links against the following third-party open-source components:

## D2 (`oss.terrastruct.com/d2`)

- **License:** Mozilla Public License 2.0 (MPL-2.0)
- **Source:** https://github.com/terrastruct/d2
- **Usage:** Embedded as an unmodified Go module dependency for compiling `.d2` diagrams into SVG. Under MPL-2.0, the source code for `oss.terrastruct.com/d2` is available from the upstream repository above.

## go-pdfium (`github.com/klippa-app/go-pdfium`) & PDFium (Go reference app)

- **License:** Apache License 2.0 (`go-pdfium`), BSD-3-Clause (`PDFium` / Chromium)
- **Source:** https://github.com/klippa-app/go-pdfium
- **Usage:** Pure-Go WebAssembly PDF rendering for slide inspection and figure cropping.

## `pdfium` Rust crate & native PDFium

- **License:** GPL-3.0 (`pdfium` 0.10.5), BSD-3-Clause (native PDFium / Chromium)
- **Source:** https://github.com/newinnovations/pdfium-rs
- **Usage:** Lazily loads native PDFium for in-process text, figure and render
  reads in `pdf::PdfiumEngine`; the external Poppler/mutool path remains the
  fallback when no native library is installed.

## Inter and Source Serif 4

Carrel embeds the Latin variable WOFF2 files from Fontsource 5.3.2 for
[Inter](https://github.com/rsms/inter) (upright) and
[Source Serif 4](https://github.com/adobe-fonts/source-serif) (upright and italic).
Both use the SIL Open Font License 1.1. The files and notices ship together
in [web/public/fonts](web/public/fonts/).

## Alera 3D diagrams

`web/alera/vendor/` contains [three.js](https://threejs.org) 0.188.0 (MIT),
logos from [Simple Icons](https://simpleicons.org)
(CC0-1.0; the logos remain trademarks of their owners) and the
[Figtree](https://github.com/erikdkennedy/figtree) font (SIL OFL 1.1). Carrel
ships them as one page that runs in its own sandboxed frame.

three.js is distributed under this licence:

MIT License

Copyright (c) 2010-2026 three.js authors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Biology and anatomy plates (`atlases/`)

81 plates are from [Servier Medical Art](https://smart.servier.com/), licensed
[CC BY 3.0](https://creativecommons.org/licenses/by/3.0/). One plate is CC BY
4.0 and the others are CC0. `atlases/manifest.json` records the author and
licence of each plate.

## Anatomy Vue

Selected geometry and Vue Solid code from the local Anatomy Vue kit in `web/app/lib/anatomy/`.

MIT License

Copyright (c) 2026 Ryan

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
