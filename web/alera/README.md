# Alera

A copy of the Alera skill, which draws PlantUML and Mermaid diagrams as animated
3D scenes. It runs entirely in the browser, so Carrel needs no Java or Node.

Carrel uses it for `alera` lesson blocks ([format](../../docs/formats.md#lessons)).
`scripts/build-alera.ts` packs `src/` and `vendor/` into `public/alera/frame.html`.

`src/` and `vendor/` are unchanged copies of Alera 1.1.1. Fix things in Alera itself, then copy
the files again. Licences: [THIRD-PARTY.md](THIRD-PARTY.md).
