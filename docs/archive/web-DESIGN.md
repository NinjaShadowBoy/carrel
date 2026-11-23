# Carrel UI design system

Carrel is a study app: an Operate surface (people are in a task) with Read
surfaces (lessons). Familiar, quiet, precise. The tool disappears into the
task. Vue 3 + Nuxt UI (Reka UI underneath), looks taken from coss ui and
Beautiful UI (both MIT, see THIRD_PARTY_NOTICES.md).

## Rules

- **No uppercase text** and no letter-spaced labels. Sentence case
  everywhere. Acronyms stay as written (GDGE, PDF, EN).
- **No kicker or eyebrow above a heading.** Delete it; the heading speaks.
  A short muted label for a group of controls is fine
  (`text-sm font-medium text-muted`), never above a page or card title.
- **No colored side stripes** (`border-left` thicker than 1px on cards,
  rows, alerts). Use a full 1px tinted border or a tinted background.
- **No section numbers** (01, 02) and no progress rings standing in for
  content. Say the number in text: "3 of 5 done", "Mastery 42%".
- **No big-number hero tiles** (huge number, tiny label) as page structure.
- **No cards in cards.** One container level. Cards: 10–14px radius,
  1px ring, no drop shadow at rest.
- **Accent color** (the course color, `primary`) only for primary actions,
  current selection and state. Never decoration.
  Exception: the course icon tile uses the course color as identity, not as
  action or state.
- **Motion** 150–250 ms, conveys state only. No page-load choreography.
- **Every control has its states:** hover, focus-visible, active, disabled,
  loading, error, empty.
- **Copy:** buttons name their action ("Create the exam", not "Submit").
  Keep every existing i18n key and its text; add new keys to both
  `src/i18n/en.ts` and `src/i18n/fr.ts` when needed.

## Tokens

Use Nuxt UI semantic classes; they map to Carrel tokens in
`src/styles/main.css`: `text-highlighted` (strong text), `text-default`,
`text-toned`, `text-muted`, `text-dimmed`, `bg-default` (surface),
`bg-muted`, `bg-elevated`, `bg-accented`, `border-default`, `ring-default`,
`text-primary`, `bg-primary`, `text-success`, `text-error`, `text-warning`.
Existing scoped CSS may keep using `var(--ink)`, `var(--muted)`,
`var(--rule)`, `var(--surface)`, `var(--primary)` etc.

## Where components come from

Do not hand-build a widget that one of these already provides. Look in
this order:

1. **Nuxt UI** (auto-imported `U*`), styled as **coss ui** in
   `vite.config.ts`. coss ui is React, so its class strings are copied into
   the Nuxt UI theme there, not its code. Theme overrides exist for Button,
   Input, Textarea, Select, Badge, Tabs, Checkbox, RadioGroup, Modal,
   Slideover, Toast, Table, Alert, Empty and Progress.
2. **`src/components/ui/`**: Vue ports of Beautiful UI (React, MIT) for
   AI-facing pieces, plus small wrappers on Nuxt UI:

   | Component | Source | Use for |
   |---|---|---|
   | `LoadingState` | Beautiful UI LoadingState | long-running jobs: pixel loader, shimmering label, elapsed time (`since` = job start) |
   | `ThinkingState` | Beautiful UI ThinkingState | the tutor answering, with its tool steps |
   | `TaskRow` | Beautiful UI TaskRows | job rows in the jobs drawer |
   | `PromptBar` | Beautiful UI PromptBar / ChatComposer | any question box sent to the AI |
   | `Disclosure` | coss Collapsible on `UCollapsible` | show-more sections (never `<details>`) |
   | `lesson/SelectionToolbar` | Beautiful UI SelectionActions | the pill over a text selection |
   | `butler/ButlerFigure` | Carrel's own (jelly body from the portfolio mascot) | the butler: poses in `butler/poses.ts`, one per job type; `#/dev/butler` shows them all in dev |
   | code fences in `lib/markdown.ts` | Beautiful UI CodeBlock | code in lessons and answers |

3. Only when neither has it, write markup with Nuxt UI tokens, and say
   why in a comment.

The Beautiful UI sources live on beautifului.dev (the page embeds them);
coss ui is github.com/cosscom/ui (`packages/ui/src/components/`).

## Component mapping

Nuxt UI components are auto-imported (no import line). Their looks are set
once in `vite.config.ts`; do not restyle them per use beyond layout
(width, margin). Icons: `icon="i-lucide-<name>"` on Nuxt components
(Lucide names, e.g. `i-lucide-plus`, `i-lucide-trash-2`, `i-lucide-send`);
Carrel's own `<Icon name="…" />` stays fine inside text and custom markup.

| Old markup | New |
|---|---|
| `<button class="btn primary">X</button>` | `<UButton color="primary" variant="solid">X</UButton>` |
| `<button class="btn">X</button>` | `<UButton>X</UButton>` (defaults: neutral, outline, size sm) |
| `class="btn ghost"` / `btn quiet` | `<UButton variant="ghost">` |
| `class="btn danger"` | `<UButton color="error" variant="soft">` |
| `class="btn link"` | `<UButton variant="link">` |
| `btn small` / `btn big` | `size="xs"` / `size="md"` (default is `sm`) |
| `<RouterLink class="btn" :to="x">` | `<UButton :to="x">` |
| `<Icon name="plus" />` inside a button | `icon="i-lucide-plus"` (leading) or `trailing-icon` |
| `<button class="icon-btn" :aria-label="l">` | `<UButton icon="i-lucide-x" variant="ghost" square :aria-label="l" />` |
| `:disabled` + spinner while saving | `:loading="saving"` |
| `<input class="input" v-model="v">` | `<UInput v-model="v" />` (add `class="w-full"` where it filled the row) |
| `<input class="input num" type="number">` | `<UInputNumber v-model="n" :min :max />` |
| `<textarea class="textarea">` | `<UTextarea v-model="v" autoresize :rows="3" class="w-full" />` |
| native `<select>` | `<USelect v-model="v" :items="[{ label, value }]" />` |
| `.seg` button group (one choice) | `<UTabs v-model="v" :items="[{ label, value }]" :content="false" size="xs" />` |
| `<label class="switch">` checkbox | `<USwitch v-model="v" :label="…" :description="…" />` |
| `<input type="checkbox">` in `.check` | `<UCheckbox v-model="v" :label="…" />` |
| `.radio-card` radio group | `<URadioGroup v-model="v" variant="card" :items="[{ label, description, value }]" />` |
| `<span class="tag ok|warn|bad|info|outline">` | `<UBadge color="success|warning|error|primary|neutral" :variant="outline only for .outline">` |
| `<table class="data">` | `<UTable :data="rows" :columns="cols" />` or keep the `<table>` and add classes `w-full text-sm` with header cells `text-xs font-medium text-muted` |
| `window.confirm(msg)` | `await confirmDialog({ title, description, confirmLabel, danger: true })` from `src/stores/confirm.ts` |
| `class="eyebrow"` above a heading | delete it |
| `class="eyebrow"` as a group label | `<p class="mb-2 text-sm font-medium text-muted">` |
| `.banner` (removed) | `<UAlert color="error|warning|info|success|primary" icon="i-lucide-…" :description="…" />`; buttons in `#actions` with `orientation="horizontal"` |
| `.empty` (removed) | `<UEmpty icon="i-lucide-…" :title :description>` with buttons in `#actions` |
| `.bar` progress (removed) | `<UProgress :model-value :max size="sm" />` |
| `<details><summary>` | `<Disclosure :label>` (`tone`, `block`, `:open`) or `UCollapsible` |
| native `<dialog>` | `<UModal v-model:open>` |
| spinner + text for a job | `<LoadingState :label :since="job.started" />`; keep `.spin` only inline (tabs, cards, buttons) |
| read-only value with a copy button | `<UInput readonly>` with a `#trailing` copy `UButton` (coss Input Group) |
| `.lang-tag` (removed) | `<UBadge variant="outline" size="sm" class="uppercase">` |
| step list | `<UStepper :items :model-value>` |
| `JobButton` | keep as is (already on UButton) |

Keep `v-model`, events, `aria-*`, `id`/`for` pairs, `data-*` hooks and
classes that scripts or tests query. Remove scoped CSS rules that only
styled the replaced elements. Do not change logic, stores, API calls or
routes.

## Verify

Run `bun run typecheck` in `_carrel/web` and fix errors in your own files
only. Do not run `bun run build` or a dev server (others build in
parallel).
