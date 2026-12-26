---
name: design-system
description: "Canonical Carrel desk logo, crisp porcelain/obsidian-zinc color tokens in tokens.css, rationale vs Linear/Vercel/Stripe/shadcn, and verified WCAG AA+ contrast ratios."
metadata:
  type: decision
  status: active
  updated: 2026-12-22
---

# Design System — Logo & Surface Palette

Date: 2026-12-20. Scope: `web/app/assets/css/tokens.css`, `web/app/components/icons.ts`, `AppSidebar.vue`, `AppHeader.vue`.

## Canonical Carrel Logo

- **Canonical mark:** the minimalist study carrel desk glyph (`M8 23V11h16v12M6 23h20M12 15h8`), published in:
  - `web/public/favicon.svg` (vector source, `viewBox="0 0 32 32"`)
  - `src-tauri/icons/icon.png` (desktop app icon)
  - `web/public/icons/icon-192.png`, `icon-512.png`, `icon-maskable-512.png` (PWA icons)
- **In-app usage:** `web/app/components/icons.ts` exports `logo: CarrelLogo` (an inline Vue `h()` SVG component with `viewBox="0 1 32 32"`, `stroke="currentColor"`, `stroke-width="2.4"` directly on `<path>`, `stroke-linecap="round"`, `stroke-linejoin="miter"`).
  - Setting `stroke-width="2.4"` on `<path>` prevents `Icon.vue`'s `:stroke-width="1.75"` prop from thinning the mark.
  - Both `.sb-mark` (`AppSidebar.vue`) and `.mark` (`AppHeader.vue`) render the SVG at `26×26px` inside a `26×26px` rounded-square badge (`border-radius: 7px; background: var(--ink); color: var(--bg)`), matching `src-tauri/icons/icon.png` proportions (~69% desk span) and adapting automatically to light and dark mode with zero external network refs.
- **What was wrong:** `icons.ts` previously mapped `logo` to Lucide's generic `GraduationCap`, rendered at `15×15px` inside the `26×26px` badge.

## Surface & Neutral Palette Rationale

The previous warm-paper palette (`#faf9f6` / `#f3f1ec` / `#e5e2db` light, `#111110` / `#181816` / `#2a2926` dark) had a yellow-beige/olive undertone (R−B up to +14 on `--rule-strong`) that looked muddy on hover fills, tracks, and hairline borders.

Inspired by modern developer & study tools:
- **Stripe (`#f6f9fc` canvas) & shadcn/ui Zinc (`#f4f4f5` / `#e4e4e7`):** restrained cool-neutral porcelain canvas so pure `#ffffff` cards lift cleanly with minimal shadow weight.
- **Vercel Geist (`#fafafa` / `#ebebeb`) & Apple HIG:** crisp hairline separation instead of heavy drop shadows, high-contrast neutral ink, zero chromatic bleed in chrome.
- **Linear & Raycast dark mode (`#09090b` → `#111113` → `#18181b` → `#222226`):** obsidian-zinc depth ladder with `1px` hairlines (`#27272c`) and subtle `inset 0 1px 0 rgb(255 255 255 / 4%)` top-edge highlights.

Both dark blocks in `tokens.css` (`@media (prefers-color-scheme: dark)` and `:root[data-theme="dark"]`) must stay 100% identical.

### Light Mode Tokens (`:root`)

| Token | Before | After | Role |
|---|---|---|---|
| `--bg` | `#faf9f6` | `#f7f8fa` | Airy porcelain canvas |
| `--surface` | `#ffffff` | `#ffffff` | Pure white cards, panels, dialogs |
| `--surface-2` | `#f3f1ec` | `#f2f3f5` | Hover fills, code wells, segmented tracks |
| `--surface-3` | `#e9e6df` | `#e6e8ec` | Active/pressed controls, badges |
| `--ink` | `#181715` | `#111113` | Primary text |
| `--ink-2` | `#3e3c38` | `#3f3f46` | Secondary prose / UI text |
| `--muted` | `#62605b` | `#5c6069` | Captions, metadata |
| `--faint` | `#96938c` | `#8b909a` | Decorative glyphs / rules only |
| `--rule` | `#e5e2db` | `#e3e5ea` | Standard 1px hairline border |
| `--rule-strong` | `#d0ccc2` | `#cdd1d8` | Hover / emphasized hairline |
| `--ok` / `--ok-soft` | `#15803d` / `#ecf8f0` | `#15803d` / `#ecfdf3` | Success |
| `--warn` / `--warn-soft` | `#a15c07` / `#fdf6e3` | `#a15c07` / `#fef8e7` | Warning |
| `--bad` / `--bad-soft` | `#b91c1c` / `#fdf0f0` | `#b91c1c` / `#fef2f2` | Error / destructive |
| `--info` / `--info-soft` | `#1d4ed8` / `#eef3fe` | `#1d4ed8` / `#eff6ff` | Informational |
| `--primary-l` / `--primary-ink-l` | `#3f4c5b` / `#ffffff` | `#334155` / `#ffffff` | Default neutral accent |
| `--code-str` / `--code-num` | `#a15c07` / `#7c3aed` | `#9a5406` / `#6d28d9` | Higher-contrast syntax tokens |

Shadows use cool-neutral `rgb(9 9 11 / ...)` instead of warm `rgb(24 23 21 / ...)`.

### Dark Mode Tokens (`prefers-color-scheme: dark` & `data-theme="dark"`)

| Token | Before | After | Role |
|---|---|---|---|
| `--bg` | `#111110` | `#09090b` | Obsidian Zinc-950 floor |
| `--surface` | `#181816` | `#111113` | Elevated cards, panels |
| `--surface-2` | `#201f1d` | `#18181b` | Inset wells, hover states |
| `--surface-3` | `#2a2926` | `#222226` | Active/pressed controls, badges |
| `--ink` | `#efeeea` | `#f4f4f5` | Primary text |
| `--ink-2` | `#cbcac4` | `#c4c4cc` | Secondary prose / UI text |
| `--muted` | `#9e9c95` | `#9696a3` | Captions, metadata |
| `--faint` | `#6a6862` | `#63636e` | Decorative glyphs / rules only |
| `--rule` | `#2a2926` | `#27272c` | Crisp 1px hairline border |
| `--rule-strong` | `#3d3b36` | `#393941` | Hover / emphasized hairline |
| `--ok` / `--ok-soft` | `#5fcf86` / `#12261a` | `#5fcf86` / `#0f2217` | Success |
| `--warn` / `--warn-soft` | `#e8b64c` / `#2a2312` | `#e8b64c` / `#241d0f` | Warning |
| `--bad` / `--bad-soft` | `#f47c7c` / `#2d1515` | `#f87171` / `#2a1215` | Error / destructive |
| `--info` / `--info-soft` | `#8fb4ff` / `#141f36` | `#8ab4f8` / `#111c30` | Informational |
| `--primary-d` / `--primary-ink-d` | `#aebccc` / `#141312` | `#b4c2d4` / `#09090b` | Default neutral accent |

`@media print` explicitly resets `--bg`, `--surface`, `--surface-2`, `--surface-3`, `--ink`, `--ink-2`, `--muted`, `--rule`, `--rule-strong`, `--figure-*`, `--code-*`, and `--diag-*` so exam papers print crisp white even from dark mode.

## Verified WCAG 2.1 Contrast Ratios

All readable tokens meet **WCAG AA+ (≥ 4.5:1)** on `--bg`, `--surface`, and `--surface-2`:

- **Light mode:**
  - `--ink` `#111113`: `17.75:1` on `--bg`, `18.86:1` on `--surface`, `16.99:1` on `--surface-2`
  - `--ink-2` `#3f3f46`: `9.83:1` on `--bg`, `10.44:1` on `--surface`, `9.41:1` on `--surface-2`
  - `--muted` `#5c6069`: `5.93:1` on `--bg`, `6.30:1` on `--surface`, `5.68:1` on `--surface-2`
  - `--primary-l` `#334155`: `9.74:1` on `--bg`, `10.35:1` on `--surface`, `10.35:1` with `--primary-ink-l` `#ffffff`, `9.20:1` on `--primary-soft-l`
  - Status on soft fills: `--ok` `4.76:1`, `--warn` `4.89:1`, `--bad` `5.91:1`, `--info` `6.16:1`
  - Status on `--surface-2`: `--ok` `4.52:1`, `--warn` `4.67:1`, `--bad` `5.83:1`, `--info` `6.04:1`
  - Card separation: `--surface` vs `--bg` relative luminance delta `0.0619`
- **Dark mode:**
  - `--ink` `#f4f4f5`: `18.10:1` on `--bg`, `17.16:1` on `--surface`, `16.12:1` on `--surface-2`
  - `--ink-2` `#c4c4cc`: `11.48:1` on `--bg`, `10.88:1` on `--surface`, `10.22:1` on `--surface-2`
  - `--muted` `#9696a3`: `6.81:1` on `--bg`, `6.46:1` on `--surface`, `6.06:1` on `--surface-2`
  - `--primary-d` `#b4c2d4`: `11.00:1` on `--bg`, `10.43:1` on `--surface`, `11.00:1` with `--primary-ink-d` `#09090b`, `8.95:1` on `--primary-soft-d`
  - Status on soft fills: `--ok` `8.53:1`, `--warn` `8.93:1`, `--bad` `6.35:1`, `--info` `8.08:1`

## Synced Browser Chrome & Remaining Follow-Up

- Synced on 2026-12-20:
  - `web/app/lib/color.ts` (`THEME_BG`: `#f7f8fa`/`#ffffff`/`#111113` light, `#09090b`/`#111113`/`#f4f4f5` dark; `inkOn` dark ink `#09090b`)
  - `web/nuxt.config.ts` (`theme-color`: `#f7f8fa` light, `#09090b` dark)
  - `web/public/manifest.webmanifest` (`background_color: #f7f8fa`, `theme_color: #111113`)
  - `web/public/favicon.svg` (`#18181b` bg, `#f4f4f5` stroke)
- Minor cleanup remaining:
  - `web/app/shims/lucide-vue.d.ts` line 34: unused `GraduationCap` shim declaration.

## Concentric Border Radius, Overlays & Motion System (2026-12-20)

- **Concentric border radius:** For nested rounded containers, keep curves optically parallel with `outer = inner + padding + border`. Never invert radii (e.g. a `10px` inner box inside a `12px` card with `18px` padding pinches the corner).
  - Tokens in `web/app/assets/css/tokens.css`: `--r-item: 8px`, `--r-pop-pad: 6px`, `--r-pop: calc(var(--r-item) + var(--r-pop-pad))` (`14px`), `--r-seg-item: 7px`, `--r-seg-pad: 3px`, `--r-seg: calc(var(--r-seg-item) + var(--r-seg-pad))` (`10px`), `--radius-xl: 14px`.
  - `.carrel-seg` (`web/app/assets/css/main.css`) uses `calc(var(--r-seg) + 1px)` (`11px`) to account for its `1px` border.
  - Large cards (`UsageBreakdowns.vue`, analytics tabs, `settings.vue`) use `--radius-xl` (`14px`) outer with `--radius-m` (`8px`) inner sub-panes.
- **Dropdowns & T3 Code-inspired model picker:**
  - `web/app/app.config.ts` overrides Reka's trigger-width lock (`w-(--reka-select-trigger-width)` / `w-(--reka-combobox-trigger-width)`) with `w-auto min-w-(--reka-...-trigger-width) max-w-[min(440px..520px,calc(100vw-24px))]` so options never clip inside narrow triggers.
  - `<ProviderIcon>` is rendered in `#leading` and `#item-leading` across `settings.vue`, `FallbackChain.vue`, `ResumeJob.vue`, and `UsageAnalyticsTab.vue`.
  - `web/app/components/assistant/ModelPicker.vue` offers instant search, provider filter pills with logos, persisted pinned favorites (`carrel.model_favorites`) and recents (`carrel.model_recents`), keyboard navigation (`↑↓`, `↵`, `Esc`), and collapsible unavailable providers.
- **Scrollable toasts & Nuxt UI locale parity:**
  - `web/app/stores/ui.ts` defaults error toasts to `ms = 0` (persistent until dismissed, never yanked while scrolling/reading).
  - `web/app/app.config.ts` caps `toast.slots.description` at `max-h-[min(32vh,240px)] overflow-y-auto overscroll-contain select-text` so titles, action buttons, and close buttons stay pinned.
  - `web/app/app.vue` binds `<UApp :locale="uiLocale">` (`@nuxt/ui/locale` `en`/`fr`) to vue-i18n.
- **Curated motion & non-blocking FLIP morph (`web/app/assets/css/motion.css`):**
  - `motion.css` is imported **unlayered** in `main.css` so origin-aware Reka popper animations (`cubic-bezier(0.22, 1, 0.36, 1)`, gated on explicit `[data-side="top|bottom|left|right"]` with matching `transform-origin`) override Nuxt UI's utility defaults across Firefox, Chromium, Safari, and WebKitGTK without switching `animation-name` mid-flight.
  - Keep outgoing tabs and exam sheets out of the next render. An absolute 100%-width leave layer stretched the prior exam sheet to viewport width and showed two sets of text. Use only the incoming tab opacity rule in `web/app/assets/css/motion.css`. See [navigation motion](../docs/design.md) and `web/app/components/exam/ExamRunner.vue`.
  - Course card ↔ course header morphing (`web/app/composables/useCourseMorph.ts` + `web/app/plugins/03.view-transitions.client.ts`) uses **non-blocking Web Animations API FLIP** (`data-morph-shell`, `data-morph-icon`, `data-morph-title`) with a transparent hairline ghost (`z-index: 45`) during the `200ms` morph. Never blocks `router.beforeResolve` on `document.startViewTransition` (which froze navigation in Firefox). Respects `prefers-reduced-motion: reduce`; covered by `web/tests/course-morph.test.ts`.
- **Release build scripts (`scripts/build.sh`, `scripts/build.ps1`):**
  - Support `--tauri` / `-Tauri` (Tauri desktop shell only) and `--all` / `-All` (both `carrel-rs` and `carrel-tauri` release binaries embedding `web/dist/`).
- **i18n parity contract test (`web/tests/i18n-parity.test.ts`):** Guards identical EN/FR key sets, placeholders, plural branch counts, static `t(...)` references, `aiSetup.about.*` coverage for every provider icon + `http`, and `settings.jobType.*` task coverage.
- **Pointer-events drag-and-drop sorting (`web/app/composables/usePointerSort.ts`, 2026-12-21):**
  - Replaces button-only reordering across all four ordering surfaces with GPU-only Pointer Events drag-and-drop (no HTML5 native DnD quirks on WebKitGTK/Firefox/touch): `ParsonsInput.vue` (pool ↔ solution cross-zone drag, live insertion bar, 2D horizontal indent snapping `0..6` with vertical guide lines, click-to-add fallback), `OrderInput.vue`, `FallbackChain.vue`, and `ExamReview.vue` (2D grid thumbnail reordering).
  - Keeps 6px drag threshold (clicks never misfire as drags), grip-handle `touch-action: none` (mobile scroll stays natural outside the grip), `Alt+Arrow` keyboard reorder, accessible buttons, Escape cancel, edge auto-scroll, and body-mounted `.crl-drag-ghost` clones (standalone row class styles, no parent combinator). Pure geometry helpers covered by `web/tests/pointer-sort.test.ts`.
- **Assistant panel motion (`AssistantPanel.vue`, 2026-12-21):**
  - Wraps the right panel in `<Transition name="crl-asst-pane" appear>` (with `.asst-dock` width transition matching `AppSidebar`'s `var(--t) var(--ease)` on desktop >1200px while keeping inner `.asst-pane` at fixed `--asst-w` to prevent text reflow, and `translate3d(100%, 0, 0)` slide + backdrop fade on <=1200px). Disabled while `.is-resizing` and under `prefers-reduced-motion: reduce`.
- **Visual detail checklist (2026-12-21):**
  - **Overlay icon contrast:** controls floating over photos/scans (`.pgrip`, `.pno` in `ExamReview.vue`) must sit on solid surface backing with crisp border/ring (`--surface` + `--rule-strong` + `--shadow-xs`, or `0 0 0 1px var(--bg)` ring) so they stay legible on both bright paper and dark images.
  - **Uppercase badge tracking:** every `uppercase` label/badge (`Tx.vue`, `GlossaryDrill.vue`, `practice.vue`, `glossary.vue`, `reference/[[slug]].vue`) carries `letter-spacing: 0.06em` (`tracking-[0.06em]`) for scannability.
  - **Soft dividers:** prefer `--rule` over `--rule-strong` for content dividers and table headers (`prose.css`); reserve `--rule-strong` for interactive control borders and print fill lines.
- **Lazy `TechIcon.vue` SVGs (`web/public/tech/*.svg`, 2026-12-21):**
  - Tech/runtime icons (18 official SVGs: Devicon `-original.svg` for all languages/DBs/`docker`/`podman` + official `libracoder/kiri` mark `kiri.svg`; `sql.svg` is SQLite3, `postgresql.svg` is PostgreSQL) live in `web/public/tech/` instead of an eager `web/app/assets/tech/` Vite glob, loaded lazily via `<img src="./tech/<id>.svg">` with an alias map and `i-lucide-code-2` fallback. Eliminates eager bundle weight and avoids `v-html`/`DOMPurify` overhead.
  - `SandboxSetupGuide.vue` uses `tokens.css` variables exclusively and reuses `CarrelSegmented`, `CopyButton`, and `Disclosure` for OS-tabbed Kiri/Podman/Docker setup commands.

## Shared interface and reading styles

- `web/app/assets/css/tokens.css` loads Inter for controls and Source Serif 4 for editorial text from the Latin WOFF2 subsets in `web/public/fonts/`. Retain the licenses, system fallbacks and offline service-worker precache. The font packages are not runtime dependencies.
- In `web/app/assets/css/main.css`, rebind `--ui-primary` on `.accent-scope` so Nuxt buttons see each course's local accent. Solid buttons use `--primary-ink`; translucent hover backgrounds can break contrast.
- `AppHeader.vue` exposes the navigation menu on desktop focus routes when the sidebar is hidden. `AppSidebar.vue` and `stores/ui.ts` remember collapse and dashboard view per browser. The wizard preview and course shelf both show the labeled mastery bar.
- The study window illustration is shared by the dashboard and completion screen. Keep the Butler Canvas separate so its poses and motion preference remain independent. Butler is flat (no outlines, no gradients) with a gray fur rim and gray glove edges, because his white face and gloves would vanish on white cards.
