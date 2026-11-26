# Task: describe the figures of course pages

Carrel already transcribed the text of this course file from its text
layer. Some pages also carry figures (diagrams, charts, screenshots, tables
drawn as images), or have no text layer at all (a scan). Each such page is
rendered as a PNG image, listed in the input. Later tasks read the
transcription instead of the PDF, so describe what the text alone cannot
give.

Skip the mission, the formats spec and `validate`: you write no file, you
return JSON.

## How

1. Read every image listed in the input with the Read tool. Read them all
   at once (several Read calls in one step) if you can.
2. For each page, return:
   - `figures`: one entry per figure that carries content, one to three
     sentences precise enough to redraw it: the elements, their labels, the
     arrows and what they connect, axes and values, table cells. Skip
     logos, photos of people, decoration and the slide's own text.
   - `text`: only when `needs` is `text and figures`: the page's text
     exactly as written, in its language (titles, bullets, formulas in
     LaTeX). Otherwise `""`.
   A page whose image shows no real figure gets `figures: []`.

Return one entry per listed page, nothing else. `summary`: one line, how many
figures you described.
