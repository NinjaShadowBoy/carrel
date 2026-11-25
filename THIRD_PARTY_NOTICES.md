# Third-Party Notices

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
