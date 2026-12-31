# Visual Guide: anatomy (inline block in lesson Markdown, no file, no render)
Best for: a mechanism whose parts hold, pass or lose something while time goes by.
Queues and buffers, memory and caches, votes and quorums, reservoirs and organs,
populations, budgets, stocks, energy levels. The reader steps through it and sees
the parts of the lesson fill, empty, light up and send things to each other.
Not for: a static structure (puml), a curve (plot), exact data (chart).

Write a ```anatomy fence holding JSON:
  title    what the figure answers, as a short question or statement
  unit     what is counted ("jobs", "mmol", "votes"); omit it if nothing is counted
  parts    2 to 8 objects: { "id", "label", "kind", "at"?, "max"? }
  links    optional arrows between parts: { "id", "from", "to", "label"? }
  steps    2 to 12: { "label", "detail", "values"?, "states"?, "flow"? }

kind says what the object IS, so choose the one that resembles it:
  stack     countable things piled up (jobs, packets, votes), whole numbers 0 to 12
  queue     countable things in a line, first in first out, whole numbers 0 to 12
  tank      an amount that rises and falls (memory, water, blood glucose, money)
  disk      stored data: database, log, disk          (value optional)
  server    a machine or process that works           (value optional)
  chip      CPU, core, GPU, controller, organ that regulates (value optional)
  block     anything else, a plain labelled block     (value optional)
at: [column, row], from 0. Omit it to lay the parts out in reading order. Put the
start on the left, the result on the right; give parallel parts the same column.
max: the full level of a tank. Default: the largest value in any step.

Each step:
  values   { "<part id>": number }  only the parts that change; others keep theirs
  states   { "<part id>": "focus" | "ok" | "warn" | "danger" | "off" } for this step
  flow     ["<link id>"] the arrows that act in this step
  detail   why it changes, one or two sentences of Markdown, with the lesson's terms
The legend, the change since the previous step and the text version for screen
readers are made for you. Say what the states mean with
  "legend": { "ok": "Voted yes", "danger": "Crashed" }

Rules:
  - Parts are the things the lesson names. Never "Channel 1".
  - Every step changes something the reader can see, for a reason given in detail.
  - Use the numbers of the lesson's worked example, and check that they add up.

Example (in lesson.en.md):
  ```anatomy
  {
    "title": "How work stealing empties a long queue",
    "unit": "jobs",
    "parts": [
      {"id": "qa", "label": "Queue of worker A", "kind": "queue", "at": [0, 0]},
      {"id": "a", "label": "Worker A", "kind": "chip", "at": [1, 0]},
      {"id": "qb", "label": "Queue of worker B", "kind": "queue", "at": [0, 1]},
      {"id": "b", "label": "Worker B", "kind": "chip", "at": [1, 1]}
    ],
    "links": [
      {"id": "runA", "from": "qa", "to": "a", "label": "run"},
      {"id": "steal", "from": "qa", "to": "qb", "label": "steal half"},
      {"id": "runB", "from": "qb", "to": "b", "label": "run"}
    ],
    "legend": {"ok": "Working", "off": "Idle"},
    "steps": [
      {"label": "Unbalanced", "values": {"qa": 8, "qb": 0}, "states": {"a": "ok", "b": "off"}, "flow": ["runA"],
       "detail": "All jobs were given to A, so B has nothing to run."},
      {"label": "B steals", "values": {"qa": 4, "qb": 4}, "states": {"a": "ok", "b": "off"}, "flow": ["steal"],
       "detail": "An idle worker takes half of the longest queue."},
      {"label": "Both work", "values": {"qa": 2, "qb": 2}, "states": {"a": "ok", "b": "ok"}, "flow": ["runA", "runB"],
       "detail": "The two queues now empty at the same time."}
    ]
  }
  ```
