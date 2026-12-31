# Visual Guide: d2/steps (.d2)
Best for: algorithms, 2PC, Raft elections, step_by_step diagram redraws.

Rules:
  - Put the base graph at root, then declare 'steps: { 1: {...}; 2: {...} }'.
    Each step inherits the previous one; only override what changes.
  - Add '# carrel: animate=1600' (milliseconds per frame) — Carrel compiles all
    boards into ONE self-contained animated SVG. Default is already 1600.
  - 'scenarios: {...}' is the sibling form for alternative (non-cumulative) paths.
  - Draw a message as an arrow in its own step and set the previous ones to
    'null' or 'class: muted' when they no longer matter.
  - Keep a stable layout across frames: name every actor at root so nodes never jump.
  - Never read the raw .svg: render and trust the reported dimensions + WARN lines.

Example (diagrams/raft-vote.d2):
  # carrel: animate=1600 legend=focus:Candidate,muted:Follower
  direction: right
  leader: Candidate A { class: focus }
  b: Follower B { class: muted }
  c: Follower C { class: muted }

  steps: {
    1: {
      leader -> b: RequestVote
      leader -> c: RequestVote
    }
    2: {
      b -> leader: vote.granted 
      c -> leader: vote.granted 
    }
    3: {
      leader -> b: AppendEntries { class: flow }
      leader -> c: AppendEntries { class: flow }
    }
  }
