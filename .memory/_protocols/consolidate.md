# Consolidation & Maintenance ("Dreaming") Protocol

Run periodically (after major milestones, large refactors, or whenever `mem.py check` reports warnings/drift). Research (arXiv:2607.26637) shows taxonomy adherence naturally erodes under incremental edits unless actively maintained.

## Hard Preservation Rule (Anti-Condensation Guard)

When restructuring or merging files, **keep every concrete fact faithfully**. Tightening prose and removing exact duplicates is encouraged, but NEVER silently drop:
- Concrete identifiers, file paths, flags, commands, version numbers, dates, or thresholds
- Strong constraints, caveats, uncertainty qualifiers, or failure signatures
- Inline source locators and skill outcome records

If unsure whether a concrete detail still matters, **keep it** (or move it to `.memory/_archive/` if genuinely obsolete).

## Steps

1. **Audit first**: Run `python3 .memory/_tools/mem.py check` and `python3 .memory/_tools/mem.py survey`. Review every error, warning, broken link, stale active entry, confusable sibling (`B1`), and leaked unit (`B3`).
2. **Verify against current reality**: Spot-check active facts, commands, and file paths against the current project state (e.g. git log / codebase). Mark obsolete entries `status: superseded` (pointing to their replacement) or move retired material to `.memory/_archive/`.
3. **Deduplicate & relocate stray facts**:
   - Grep key subjects across `.memory/` to catch scattered facts hiding inside unrelated files.
   - Keep the full record in its canonical home; where also relevant elsewhere, leave a concise note plus `see .memory/path/home.md > ## Section`.
   - Lift repeated sub-procedures shared across multiple skills into one shared skill and cross-reference it.
4. **Reshape against the 5 Taxonomy Principles**:
   - Split overloaded files (>20KB or >4 heading levels) into a folder of focused sibling files.
   - Merge tiny fragmented siblings that fail P1/P5.
   - Use `python3 .memory/_tools/mem.py rename <old> <new>` so frontmatter `name` and all cross-references update atomically.
5. **Re-verify**: Run `python3 .memory/_tools/mem.py check` and confirm zero errors and clean taxonomy metrics.
