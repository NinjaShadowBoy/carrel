# Project Agent Memory (`.memory/`)

Profile: **Software Engineering**

This directory is a unified, human-inspectable filesystem memory for AI agents, holding both **declarative memory** (facts, architectural decisions, lessons, observations) and **procedural memory** (validated reusable skills and workflows).

## Quick Commands

Run all commands from the project root (zero external dependencies; Python 3 stdlib only):

```bash
# 1. Survey the whole store once (names + one-line descriptions — lowest token cost)
python3 .memory/_tools/mem.py survey

# 2. Search by regex or ranked BM25 keywords
python3 .memory/_tools/mem.py grep "auth|token"
python3 .memory/_tools/mem.py search "database migration lock timeout"

# 3. Inspect a file's headings and read only the needed section
python3 .memory/_tools/mem.py toc .memory/project-overview.md
python3 .memory/_tools/mem.py section .memory/project-overview.md "# Overview"

# 4. Create or safely rename entries (keeps frontmatter & cross-references valid)
python3 .memory/_tools/mem.py create .memory/gotchas.md --type note --description "Non-obvious build and runtime traps; read before editing build config."
python3 .memory/_tools/mem.py rename .memory/old.md .memory/new.md

# 5. Run store health & taxonomy contract audit (B1-B4 metrics, broken links, staleness)
python3 .memory/_tools/mem.py check
```

## Entry Contract

Every memory file under `.memory/` (excluding `_tools/`, `_protocols/`, `_archive/`, and this `README.md`) MUST:

1. Use a **kebab-case** filename ending in `.md` grounded in its subject (never `session-1.md` or `notes-2.md`).
2. Start on **line 1** with YAML frontmatter:

```yaml
---
name: filename-stem-matching-file
description: "One-line summary naming salient specifics and when to use this entry."
metadata:
  type: fact          # fact | decision | note | skill | episode | index
  status: active      # active | superseded | archived
  updated: 2026-11-28 # ISO date YYYY-MM-DD
  scope: project      # optional applicability boundary
---
```

3. Use **inline source locators** beside concrete facts: `[commit:<sha>]`, `[PR#<n>]`, `[<file>:L<n>]`, `[YYYY-MM-DD]`.
4. Use **full-path cross-references** rather than duplicating content: `see .memory/path/file.md` or `see .memory/path/file.md > ## Section`.

## The 5 Taxonomy Principles

1. **Sibling distinction**: Tell siblings apart by filename + one-line description without opening bodies.
2. **Sibling relatedness**: Items under one parent naturally belong together.
3. **Parent-child coverage**: Each child is strictly more specific than its parent; everything in a folder's scope lives under it.
4. **Tree-wide proximity**: Related content sits near each other; unrelated content sits apart.
5. **Structural economy**: Grow organically — never create empty folders up front. Expected organic growth for this profile: architecture decisions, invariants & gotchas, debugging trap notes, environment quirks, and validated workflows (build, test, release, migrations).

## Non-Negotiable Safety Rules

- **Outcome-gated skills**: Only a *verified successful* workflow may create or extend a `type: skill` entry. Failed attempts contribute a `type: note` (what-to-avoid trap) or an **in-place fix** to the faulty step of an existing skill.
- **Temporal precision**: Resolve relative dates ("yesterday", "last sprint") to absolute ISO dates (`YYYY-MM-DD`). When a fact or preference changes, mark the old entry `superseded` or record a dated transition — never leave stale claims standing in present tense beside newer ones.
- **Fact-preserving consolidation**: Restructuring may tighten phrasing and merge duplicates, but must NEVER silently drop concrete identifiers, versions, constraints, commands, or source locators.

## Role Protocols

Adapted from the three-role architecture in arXiv:2607.26637 (`Search`, `Management`, `Consolidation`):

- **Retrieval & Synthesis**: [`.memory/_protocols/search.md`](./_protocols/search.md)
- **Curation & Writing**: [`.memory/_protocols/curate.md`](./_protocols/curate.md)
- **Periodic Consolidation ("Dreaming")**: [`.memory/_protocols/consolidate.md`](./_protocols/consolidate.md)
