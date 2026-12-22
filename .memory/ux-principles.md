---
name: ux-principles
description: Behavioral UX psychology (UX Peak) and SOTA form design rules (NN/g, Adam Silver) applied ethically to Carrel's local-first study flows and forms.
type: decision
date: 2026-12-21
---

# Behavioral UX & Form Design Playbook

Synthesized from UX Peak's psychology breakdowns, Nielsen Norman Group (NN/g) form research, and Adam Silver's *Form Design Patterns* — adapted ethically for a local-first study tool (never manipulative SaaS dark patterns).

## Core Principles

1. **Smart Defaults (Columbia jam study: 30% vs 3%):** Pre-select the most common valid option so users *scan and adjust* rather than filling empty fields from scratch.
   - Course wizard (`new.vue`): auto-select the first valid non-restricted folder candidate; auto-suggest accent color, icon, and short acronym (`suggestShortCode`).
   - New exam form (`practice.vue`): one-tap presets for Questions (`5`/`8`/`12`/`20`) and Time (`Auto`/`10`/`20`/`45`), live estimated auto duration (`~2 min/question`), and a `Due only` topic shortcut.
2. **Goal Gradient & Endowed Progress Effect:** People accelerate as they near completion; never show a flat 0% wall when foundational setup already exists.
   - Course wizard (`new.vue`): unified `StepTrack.vue` runs one continuous liquid progress rail behind clickable numbered circles, filled proportionally from each section's real `fill` fraction (`0..1`). Each circle independently shows its state: solid accent (filled & valid), soft accent (partial optional), outline (empty optional), or grayed out (`!ok` missing required, visible even from later steps). No redundant "X of Y ready" pill.
   - Onboarding (`welcome.vue`): labeled progress bar (`Step N of 3`) showing completed steps clearly.
3. **Reciprocity (deliver value before asking for effort):** Show real previews immediately instead of gating value behind configuration.
   - Course wizard (`new.vue`): `CourseCardPreview.vue` mirrors the exact library `.course-card` geometry, icon, mastery track, 3-column stats, and footer from `pages/index.vue` on Steps 1 and 2 (no misleading mock buttons or non-existent accent stripes).
   - Exam form (`practice.vue`): show exact scope (`Start 8-question exam · ~16 min`) on the CTA and real due counts per topic.
4. **IKEA & Endowment Effects:** Effort invested in naming, styling, and tailoring increases commitment.
   - One-tap mission templates (`Pass the exam`, `Deep mastery`, `Lab / project prep`) in `new.vue` let learners personalize quickly instead of staring at blank textareas.
   - Live accent/icon preview updates immediately as learners pick colors/icons.
5. **Contrast Effect (honest framing):** Anchor effort against real study context — e.g. a 5-minute sprint pill showing `N due today` next to the full exam form.
6. **Ethical Loss Aversion (protective, never manipulative):**
   - Show exact pending change counts (`N unsaved changes`) in `courseSettings` sticky savebar and warn before leaving unsaved edits.
   - Show live exam countdowns (`In N days`) right beside the exam date field.
   - **Explicit boundary:** Never use fake countdown timers, confirmshaming ("I'll risk it"), or hidden opt-outs.

## SOTA Form Rules (NN/g + Adam Silver)

- Single-column default; top-aligned explicit `<label>` elements (never placeholders as labels).
- Inline validation on blur/submit or invalid characters — never silently disable submit buttons without explaining why (e.g. invalid folder name or 0 selected topics).
- Progressive disclosure for optional/advanced fields (e.g. optional mission templates, clearly labeled optional secondary glossary language and slug).
- Preserve user input on errors; autofocus the first actionable input when revealing inline forms.

## Study feedback (2026-12-21)

- [Study engagement evidence](../docs/study-engagement.md) informed the course recommendation in `web/app/components/StudyStart.vue` and focused practice in `web/app/components/lesson/PracticeRound.vue`. Rounds use up to five eligible inline questions and let learners retry misses. Quiz answers update lesson progress only. A successful retry is not evidence of durable mastery.
- The Phase 0 removal of the roaming Butler still stands. The replacement in `web/app/components/ui/ButlerFigure.vue` uses event-driven SVG poses, follows reduced motion and honors the original `carrel.mascot.enabled` browser preference. No pointer tracking or animation timers.
- In `web/app/components/exam/ExamRunner.vue`, read an initialized draft answer back through the reactive record. Returning an assignment expression passes a raw object to the input on first use and prevents the selected state and completion count from updating together. Completion still requires confidence.
