# Curation & Management Protocol

Integrate durable knowledge into `.memory/` as a living taxonomy — never dump raw transcripts.

## What Deserves Storage

Store knowledge that saves future sessions time or prevents mistakes:
- Verified architectural decisions & trade-offs (`type: decision`)
- Non-obvious codebase/environment invariants, constraints, and facts (`type: fact`)
- Failure lessons, traps, gotchas, and empirical observations (`type: note`)
- Validated multi-step procedures & playbooks (`type: skill`)
- Navigation hubs once a domain spans multiple files (`type: index`)

Skip ephemeral scratch state, trivial chatter, and anything trivially derivable from a linter or single glance at a config file.

## Steps

1. **Judge outcome first (for tasks/debugging)**:
   - **Success**: Extract the reusable preconditions, ordered parameterized steps, rationale (*why* the order/constraint matters), and exact commands.
   - **Failure**: **NEVER** write a positive `type: skill` from a failed attempt. Instead write a `type: note` (exact failure point, cause, trap, and what to do instead) OR directly fix the faulty step *in place* inside the existing skill that led to the failure.
2. **Survey & grep before writing**: Run `mem.py survey` and `mem.py grep` for related terms/synonyms so you extend an existing home instead of creating duplicates.
3. **File cleanly & reconcile temporally**:
   - Keep one coherent subject per file; update frontmatter `description` and `updated: YYYY-MM-DD` whenever scope or facts change.
   - Resolve relative dates ("yesterday", "last week") to absolute ISO dates.
   - Resolve ambiguous pronouns ("it", "that service") to explicit named entities.
   - When a fact/decision changes over time, record the new current state and mark the old claim as superseded with its date — never leave contradictory present-tense claims side by side.
   - Preserve strong constraints and exact failure signatures verbatim; never flatten critical warnings into vague bullets.
   - Attach inline source locators beside concrete facts and outcome provenance (`sources`) on skills.
4. **Maintain structure immediately**: If an edit makes a file exceed ~20KB, causes heading depth >4, or makes siblings confusable, split/merge/rename now via `mem.py rename` and verify with `python3 .memory/_tools/mem.py check`.
