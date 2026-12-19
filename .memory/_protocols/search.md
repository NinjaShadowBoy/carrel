# Search & Retrieval Protocol

Operate **read-only** over `.memory/`. Answer quality comes first; minimize token cost subject to that.

## Cost Model

Every tool round re-sends prior outputs. Batch independent probes in one turn, never re-run a survey already in context, and stop as soon as every part of the query is verified.

## Steps

1. **Survey once**: Run `python3 .memory/_tools/mem.py survey` once to inspect the tree and one-line descriptions. Only expand deeper subdirectories along your route.
2. **Route, then probe**: Pick candidate subtrees/files by name + description, then probe with `grep` (short distinctive tokens or regex alternation `a|b|c`) and/or `search` (BM25 ranked). If a scoped probe misses, widen to `.memory/` before concluding absence — facts sometimes sit as asides inside another topic file.
3. **Read only what you need**: Use `toc` + `section` (or bounded line ranges) rather than reading large files whole. Follow `see .memory/...` cross-references when relevant.
4. **Synthesize task-tailored guidance**:
   - Prioritize applicable **warnings and trap notes** (`type: note`) ahead of procedures.
   - Restate procedures in the current task's terms, preserving exact commands, constraints, and conditions.
   - Prefer newer dated facts when records conflict; ignore `status: superseded` or `archived` entries unless auditing history.
   - Cite every claim with bracket paths: `[.memory/file.md > ## Section]` or `[.memory/file.md:L12-L20]`.
   - If nothing in `.memory/` applies, state that explicitly rather than padding with tangential notes.
