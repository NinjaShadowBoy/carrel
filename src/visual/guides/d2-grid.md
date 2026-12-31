# Visual Guide: d2/grid (.d2)
Best for: layered architectures, memory layouts, side-by-side comparisons, matrices.

Rules:
  - Inside a container set 'grid-columns: N' or 'grid-rows: N' to lay children out in
    a fixed lattice; mix with 'grid-gap: 8' for breathing room.
  - Use it to FORCE a healthy aspect ratio: two sibling containers in one boundary get
    'grid-columns: 2' instead of a tall stack.
  - Memory/register maps: 'grid-columns: 8' for byte rows; label each cell with bit offsets.
  - Comparison grids: one column per option, one row per criterion; keep cell labels short.
  - Prefer direction: right for layered flows; check the ratio WARN from carrel render.

Example (diagrams/memory-layout.d2):
  direction: right
  # carrel: legend=focus:Grows down,warn:Grows up
  stack: "Process address space" {
    grid-columns: 1

    code: "0x0000 — Code / .text" { class: card }
    data: "0x1000 — Data / .data" { class: card }
    heap: "0x2000 — Heap (grows up)" { class: warn }

    mmap: "Shared libraries" {
      grid-columns: 3
      libc: libc.so
      ld: ld.so
      mmap2: anon
    }
    frame: "0xB000 — Stack (grows down)" { class: focus }
  }
