# Changelog

What changed in each version of Carrel, newest first. Carrel shows this
page once after an update, and in Settings.

## 0.3.5 (2026-12-25)

- Butler now has volume. He turns his head and body, bows from the waist, bends his elbows and knees, and his hands have fingers.
- He wears a real tailcoat and pressed trousers with turn-ups now, and a watch on a chain.
- The top of his head stays round when he turns, looks up or bows.
- He reads and writes on his own side of the page, then turns it round to show you.
- A library you have just closed no longer looks open for a moment.

## 0.3.4 (2026-12-24)

- Butler has been redrawn with simpler shapes and a face that turns, with brows, lids and a mouth that move together from one feeling to the next.
- His movements have weight: he crouches before a jump, his eyes move before his head, and his ears, bow tie and tail swing on after him.
- After a wrong answer he shares the disappointment first, then brings tea or gives you a nudge. He celebrates in three different ways.
- Click him, stroke him, or let him fall asleep and come back.
- Butler no longer appears cut in half at one particular size.

## 0.3.3 (2026-12-24)

- **Meet the new Butler.** He is now a badger in a tailcoat, redrawn from scratch with livelier movement. He searches, reads, sorts, writes, plans and marks while Carrel does, and he follows your pointer, checks his watch and nods off when you are away. Click him to say hello.
- Find Butler in more places: the assistant, the sidebar, the task bar, onboarding, empty pages and your exam results. Settings > Appearance still turns him off everywhere.
- Fixed onboarding not opening the first time you start Carrel.
- Windows: `carrel.exe` closes its own terminal window when you double-click it, and signing in to a provider opens only one terminal.

## 0.3.2 (2026-12-23)

- Keep chat messages when looking up large lessons. Approved actions resume automatically, and follow-up messages wait their turn.
- Copy or reuse a question, press Up in an empty composer to recall it, and jump back to the latest reply.
- Scan or copy a private phone link, refresh the code, and get help setting up Tailscale.
- Choose soft piano, ambient music or white, pink and brown noise. New sound effects and music are bundled for offline use.
- Scroll chat independently and use better aligned controls on small screens.

## 0.3.1 (2026-12-23)

- Carrel Assistant keeps your question visible when looking up large lessons. If a conversation grows too large to continue, it explains what happened instead of answering from dashboard data alone.

## 0.3.0 (2026-12-22)

- Switch tabs and exam questions without seeing the previous content flash or stretch. Practice questions now change in place too.
- Butler rests his hands at his sides, waves with relaxed shoulders and lands on two rounded feet.
- Set a daily goal, track your streak and practise up to five questions at a time. Butler reacts to your answers. Sound effects and focus music are optional.
- Try ordering, pairing and numerical questions. Compare changing quantities in a lesson with movable faders or stacks of individual items.
- Read formatted questions, feedback and notifications. Course transitions start on navigation, and dialogs and practice feedback animate in both directions.
- Fixed the Codex assistant response format and accidental message recall with Up. Provider detection avoids launching unmanaged OpenCode installations.
- Check reported subscription limits in Settings. Choose which optional features to include when building Carrel.

## 0.2.0 (2026-11-29)

### New

- **Multi-domain visual engine, zero setup.** Carrel now renders crisp,
  dark/light-adaptive diagrams out of the box with no Java, Python or LaTeX
  required: embedded D2 (architecture, UML, flows, pathways, legal cases),
  analytical math/econ/physics curves (`plot`), timelines/pyramids/stacks/geological
  stratigraphy (`structure`), 15 curated biology & anatomy atlases (`atlas`),
  2D physics/optics & IEC circuits (`scene`), annotated PDF figure crops (`crop`),
  chemistry SMILES & reaction schemes (`chem`), Vega-Lite statistical charts
  (`chart`), Natural Earth geopolitical maps (`geo`), and WaveDrom timing/bitfield
  diagrams (`wave`). Diagrams support instant EN/FR label switching, KaTeX math
  labels, hover-to-glossary popovers, and pinch-to-zoom lightbox viewing.
- **Redraw any diagram clearer.** Every lesson figure includes a non-destructive
  "Redraw" button (`Simplify`, `Redraw clean`, `Step-by-step`, or custom request)
  and a version switcher so you can generate clearer explanations while keeping
  the original slide or figure intact.
- **Diagrams in exams & zero-token diagram drills.** Exam questions can include
  stimulus and solution diagrams on both screen and paper, plus two auto-gradable
  visual formats: `label_diagram` (numbered pin matching) and `hotspot`
  (click-the-region, with lettered fallbacks on paper). Any labeled lesson figure
  also offers a one-click zero-token "Drill this diagram" practice session.
- **Structured diagnostics & `carrel doctor`.** Rotating JSONL logs, request
  correlation IDs (`X-Request-Id`), automatic frontend error capture, scrubbed
  recent error tails in problem reports, and a `carrel doctor` health check.
- **`carrel-rs doctor`.** Go-shaped diagnostics with config/log/tool/runtime dirs,
  AI CLI status and a scrubbed tail of recent JSONL warnings/errors. D2/PDFium
  self-checks, provider probing and the ring fallback are reported as SKIPs.
- **A butler mascot.** A quiet butler in a tailcoat keeps you company. He
  sips tea or looks around when nothing runs, hops onto the highlight bar and
  sits there while you select text in a lesson, and acts out each running
  task in the Jobs drawer: he searches the web with a magnifier, scrambles
  papers, plans under a thought bubble, writes with a quill, grades with a
  red pen, sorts files, reads, translates, serves an answer on a silver tray
  and checks his pocket watch while a task waits. He bows when a task
  finishes. He stays out of exams and exercises. Drag him anywhere on the
  screen and he stays there; double-click him to send him back to the corner.
- **A clearer Work in progress panel.** Running and waiting tasks are listed
  apart, each row shows what the AI is doing right now (or why a task waits,
  how it ended, or its error) without opening it, and finished tasks are
  grouped into today and earlier, with when they finished.
- **Share with friends.** Share a course, a lesson or the exam questions as a
  `.carrel` file, from the course or lesson menu. It holds the lessons,
  questions and transcriptions, never your progress, your questions to the
  tutor or the course PDFs. Drop a `.carrel` file on Carrel to import it, or
  copy it into your library folder: Carrel offers to import it.
- **Invite a guest.** From phone access, "Invite a guest" lets another person
  follow your courses from their own browser, with their own progress,
  questions and exams. You choose how many AI questions each guest gets per
  day, and you can remove a guest and their progress.
- **Invite links.** Under the QR code, "Copy an invite link" makes a link to
  send by message, for a computer or a phone without a camera. It works
  once, within 7 days; links not opened yet are listed, and you can cancel
  them.
- **Guests without Tailscale.** "Open the guest address" (Invite a guest)
  publishes a guest-only address through Tailscale Funnel: guests join from
  anywhere with just a browser. Your own devices keep the private address.
- **Code blocks** in lessons and answers show their language, numbered
  lines, light syntax colors and a copy button.
- **Long tasks show their time.** Setting up Tailscale, grading, sorting
  and preparing files show how long they have been running.
- **Much cheaper course preparation.** Carrel now reads the text of course
  PDFs itself; only the pages with a figure (or scanned pages) go to the AI.
  A 29-page course file went from reading every page as an image to 5 images.
- **Faster, cheaper answers.** The tutor answers in one step from the lesson
  and the course pages that match the question, and asks Carrel for more
  pages only when it needs them. Sorting new course files and grading typed
  exams also run in one step.
- **Claude tasks no longer carry your own Claude Code setup** (plugins,
  skills, MCP servers, instruction files): on a machine with a few plugins
  that was about 70,000 extra tokens per task.

- **Send quick tasks to another AI.** Settings > Models > "Run with": answers,
  grading, transcriptions and file sorting can run on a free AI (OpenCode,
  Kilo) while lessons keep your main AI and its usage.
- **See what each task uses.** Each task shows the tokens it spent, and
  Settings shows the totals by AI and by task.
- **Cheaper answers inside a lesson.** The tutor gets the lesson and the
  course pages it is built on up front instead of opening them one by one,
  and each task's instructions leave out the rules it does not need. A tutor
  conversation now restarts after 8 questions, with a short memory of the
  earlier ones, instead of growing to 25.

- **Report a problem or send an idea** from the header, or from a failed
  task. Carrel prepares an email with the technical details (your folders,
  user name and email addresses removed); you send it from your own mail app
  or Gmail.
- **Skip what you already know.** Skip a lesson or a whole part of the
  syllabus: Carrel does not write those lessons, and a test on that part,
  with questions written straight from the course files, checks what you
  know instead.
- **What's new:** this page, shown once after each update and in Settings.
- **Resume a failed task** from Work in progress, on the AI and model you
  choose. The new run is told what the failed one did and continues from
  there.
- **Finish a lesson that stopped partway.** A lesson with missing or broken
  parts (for example "this quiz block is unreadable") shows a banner with
  "Finish this lesson".
- **More AIs:** Kilo Code (free models, no account, set up in one click),
  Cursor, Cline and Kiro, next to Claude, Codex, Antigravity, GitHub Copilot
  and OpenCode.
- **Switch AI when one runs out of usage.** A task that hits its AI's limit
  starts again on the next AI that still works. Settings > Models lets you
  order the list for each task size, or turn switching off.
- **Free models rotate:** when one free OpenCode or Kilo model reaches its
  limit, Carrel moves to the next free model.
- **Phone access:** pair a phone with a QR code, use Carrel away from home
  through Tailscale, install it as an app, and keep courses on the phone to
  read offline. The phone layout has touch-sized controls, glossary cards
  and exam scans from the camera.
- **Quicker course setup:** a folder is enough to create a course; title,
  colour, icon and language get defaults, and the AI drafts your goal.
- **Welcome and library setup** that start with your language.
- **Course icons and colours,** detected from the course and editable.
- **Course files have roles** (course, exercise, notes, your work). New files
  are noticed, sorted and transcribed once.
- **Tutor sessions:** questions in one lesson continue the same conversation.
- **Model per task size:** short tasks use a fast model, lessons and plans a
  large one.
- Antigravity, OpenCode and GitHub Copilot providers; a searchable model
  picker.
- Carrel asks once whether AI tasks may run any command, so a task does not
  stop on a permission question nobody can answer.

### Fixed

- Kilo wrote into Carrel's own folder when Carrel was started from a
  terminal.
- Course files were digested again in a loop.
- Spinners no longer jump.

## 0.1.0 (2026-11-14)

First version: plan a course from its files, write short lessons with
diagrams and quizzes, answer questions inside a lesson, and check what you
learned with timed exams that a strict AI examiner grades. Weak concepts come
back on a spaced schedule.
