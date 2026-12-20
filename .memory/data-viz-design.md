---
name: data-viz-design
description: "Data viz principles, T3 Code usage patterns, FSRS-5 analytics, Carrel's real data inventory, vccs 1.1.0 components, and dashboard spec for analytics overhaul."
metadata:
  type: fact
  status: active
  updated: 2026-12-20
---

# Data Visualization & Analytics Design Reference

Consolidated reference for Carrel (`_carrel-rs`) analytics & dashboard work. Re-read before changing `/analytics`, `src/api/analytics.rs`, `src/jobs/analytics.rs`, or `src/exam/summary.rs`.

## 1. Visualization Principles (Tufte, Few, Munzner, Knaflic)

- **3-tier dashboard hierarchy (Stephen Few / F-pattern):**
  1. **KPI Strip (top):** 4–6 scannable cards with `tabular-nums`, period delta (`+12% vs prev` / `−8%`), and optional `Sparkline` micro-trend. Zero chrome clutter.
  2. **Trends & Patterns (middle):** 1–2 hero charts answering primary questions (spend/tokens/activity over time, FSRS forecast / score trajectory).
  3. **Diagnostic Breakdown (bottom):** Ranked horizontal bars (`BarList`) + sortable tables with drill-down links to exact jobs/courses/concepts.
- **Data-ink ratio & decluttering (Tufte, Knaflic):** Thin horizontal gridlines only, `1px solid var(--rule)` card frames, whitespace over boxes, muted chrome so accent color encodes meaning only (gray carries 90% of the UI).
- **Perceptual accuracy (Cleveland–McGill / Munzner):**
  - Position on common scale (`LineChart`, `ScatterChart`, dot plot) > length (`BarChart`, `BarList`) > angle/area (avoid `PieChart` for >2 slices) > saturation/color (reserve for heatmaps & highlights).
- **Strict chart-selection rules:**
  - **Time totals (cost, tokens, reviews, jobs):** Zero-baseline **stacked `BarChart`** (daily/weekly bins), NOT smoothed `connect-nulls` lines (which fabricate slopes across idle days).
  - **Time rates/averages (score `/20`, avg latency, cache hit %):** `LineChart` with explicit points (`dot` when sparse), optional rolling-average overlay or `ReferenceLine` target (e.g. `10/20` pass, `90%` desired retention).
  - **Activity cadence (daily usage / study):** `CalendarHeatmap` (GitHub/T3-style day grid).
  - **Rankings & breakdowns (provider, model, course, task, weak concepts):** Horizontal `BarList` (direct labels, sorted descending, zero truncation of names).
  - **Distributions (FSRS stability, difficulty, question latency):** Binned `BarChart` histogram with zero baseline.
  - **Two-variable correlation / calibration (confidence vs accuracy, predicted `R` vs actual recall):** `BarChart` or `ScatterChart` with `y = x` `ReferenceLine` / target markers.
  - **Avoid:** dual Y-axes (split into side-by-side small multiples instead), pie-chart soup, 3D/glow/shadows, non-zero bar baselines, smooth splines across missing days.
- **Color & accessibility:**
  - Categorical (up to 6): map to `tokens.css` `--diag-cat-1..6` (blue `#2563eb`/`#60a5fa`, teal `#0d9488`/`#2dd4bf`, amber `#d97706`/`#fbbf24`, violet `#7c3aed`/`#a78bfa`, pink `#db2777`/`#f472b6`, slate `#4b5563`/`#9ca3af`). Safe core subset for red-green CVD: blue, teal, amber, violet, slate (Okabe-Ito reference: `#0072B2`, `#56B4E9`, `#009E73`, `#E69F00`, `#D55E00`, `#CC79A7`, `#F0E442`).
  - Sequential (heatmaps): single-hue ramp via `color-mix(in oklab, <base> X%, var(--surface-2))` (viridi-style alternative: `#440154 → #3b528b → #21918c → #5ec962 → #fde725`).
  - Diverging (deltas vs target): blue (`--diag-cat-1`) ↔ neutral (`--surface-2`) ↔ amber/orange (`--diag-cat-3`), never pure red-green alone.
  - Always pair status colors (`--ok`, `--warn`, `--bad`) with icon or text label.

## 2. AI Usage Dashboard Patterns (T3 Code, Cursor, Claude Code, OpenRouter)

- **Cost vs. token reality check:** Cheap/cached volume inflates raw tokens while output tokens & heavyweight models dominate spend. Show **both** USD (noting `cost_estimated` badge for API-equivalent estimates on subscription CLIs) and token volume side-by-side — never merge them into one dual-axis chart.
- **Mandatory 4-way token split:** `input` (uncached), `cache_read` (prompt cache hit), `cache_write` (cache creation), `output` (+ `cached_output` / reasoning when non-zero). Expose **prompt cache hit rate** = `cache_read / (input + cache_read + cache_write)` separately from `cache_read / total_tokens`.
- **T3-style ergonomics:** Global filter bar (range `7d` / `30d` / `90d` / `all` / `custom`, `course`, `provider`, `model`, `task`, `category`), metric switcher (`Cost` / `Tokens` / `Time` / `Runs`), daily stacked bars by category/provider/token-type, cumulative toggle, clickable heatmap/bar cross-filtering, `tabular-nums` monospace numeric columns, and rich hover tooltips showing exact USD + split tokens + run count + primary provider/model.
- **Reliability & health strip:** Compact `Tracker` strip (daily job outcomes: done / degraded-with-failures / failed) alongside success rate & failed count.

## 3. Learning & FSRS-5 Analytics

Grounded in FSRS-5 DSR (`src/exam/fsrs.rs`: `R(t, S) = (1 + (19/81) * t / S)^(-0.5)`, `TARGET_RETENTION = 0.90`, `D ∈ [1, 10]`, `S` in days):
- **Core DSR KPIs:** Cards due today (+ overdue), mean current retrievability `R`, median stability `S` (days), mature share (`S >= 21d`), active study streak & days to next exam.
- **14–30 day review forecast:** Zero-baseline stacked `BarChart` (`overdue` + `due` + `exam_date` capped pressure) from `ConceptState.due` so learners spot spikes before exam week.
- **Stability & difficulty histograms:** Binned `BarChart`s (`S`: `<1d`, `1–3d`, `3–7d`, `7–21d`, `21–60d`, `60d+`; `D`: `1–2`, `2–4`, `4–6`, `6–8`, `8–10`).
- **True vs. desired retention:** Pass rate (`r >= 0.5` or `>= 0.8` — label threshold explicitly!) across reviewed items vs `ReferenceLine` at `90%`.
- **Confidence calibration:** Group `history[]` by normalized confidence (`guess`=1, `unsure`=2, `sure`=3) showing mean `r`, `n`, and overconfidence flag (`sure` mean `< 0.80`) / underconfidence flag (`guess` mean `> 0.70`).
- **Exam score trajectory:** `LineChart` of graded attempt `score.on20` over time with `10/20` pass `ReferenceLine`, marker dots per attempt, and duration annotation.
- **Weak-concept ranking:** Confident errors first, then lowest stability/retrievability, then highest lapses (mirrors `src/api/course_cards.rs:weak_concepts`).
- **Study consistency:** `CalendarHeatmap` combining real timestamped study events (lesson `opened`/`completed`, inline quiz `at`, exam attempts `finished`, graded review `history[].date`).

## 4. Real Data Carrel Collects (Audit `2026-12-20`)

| Source | Fields Available | Current API Exposure / Gaps |
|---|---|---|
| `<config_dir>/jobs/analytics.jsonl` (`src/analytics.rs`, `src/jobs/analytics.rs`) | `id`, `job_id`, `timestamp`, `started`, `finished`, `task`, `category`, `status`, `course`, `lesson`, `provider`, `model`, `tier`, `duration_ms`, `llm_trips`, `turns`, `tool_calls`, `input`, `output`, `cache_read`, `cache_write`, `cached_output`, `total_tokens`, `cost_usd`, `cost_estimated`, `diagrams_rendered`, `diagrams_redrawn`, `lessons_in_syllabus` | Exposed via `GET /api/analytics`. **Gaps:** (1) `total_tokens` omits `cache_write` (`src/api/analytics.rs:60`, `src/jobs/analytics.rs:96`); (2) `build_series` overwrites `model`/`provider`/`course` with `list[0]` on `day`/`week` buckets (`src/api/analytics.rs:258`); (3) no `by_status`, `by_tier`, `by_lesson`, `prev_totals`, or `group_by` param; (4) `events` truncates to last 500 (totals/series use all); (5) `Job.usage_by_provider` / `usage_by_model` (`src/jobs/store.rs:371`) are NOT saved to `AnalyticsEvent` (only `GET /api/usage` uses `usage_by_provider`). |
| `<course>/study/exam/progress.json` (`src/exam/summary.rs`, `src/exam/store.rs`) | Per concept: `box` (`0..5`), `lapses`, `seen`, `confident_error`, `due` (`YYYY-MM-DD`), `stability`, `difficulty`, `reps`, `history[]` (`date`, `attempt`, `variant`, `format`, `r`, `confidence`, `time_ms`) | **Gaps in `ExamSummary` (`GET /api/courses/{id}/exam/summary`):** `ConceptSummary` drops `stability`, `difficulty`, `reps`, and live `fsrs::retrievability()`. `calibration` ignores numeric confidence values (only reads `as_str()`). No `forecast[]` or histograms. |
| `<course>/study/exam/attempts/*.json` (`src/exam/types.rs`) | `id`, `kind`, `mode`, `status`, `created`, `started`, `finished`, `limit_min`, `lang`, `score { pts, max, on20, pending_items }`, `items[]` (`concept`, `topic`, `points`, `auto`, `exec`, `grading { status, pts, max, points[], graded_at }`, `contest`) | `AttemptSummary` exposes `created`, `kind`, `mode`, `status`, `items`, `limit_min`, `duration_min`, `score`. No cross-course trajectory or item-format accuracy aggregation. |
| `<course>/study/lessons/<lid>/progress.json` (`src/api/content/interactions.rs`) | `status` (`new`/`reading`/`done`), `opened` (ISO), `completed` (ISO), `quiz[qid] = { answer, correct, at }` | Per-lesson only; no cross-course activity/streak endpoint yet. |
| `<course>/study/syllabus.json` & `course.json` (`src/model.rs`) | `exam_date`, `restricted`, module/lesson `status`, `skipped`, `concepts[]`, `created`, `updated` | `CourseCard` exposes `stats` (`lessons_planned/ready/done`, `concepts`, `due`, `mastery`, `last_score`) and `daily_target`. Never read restricted course PDFs/content. |

**Privacy / security:** Restricted courses (`restricted: true`) must never have source PDFs/content read; analytics read only `study/` metadata & `analytics.jsonl`. Never expose exam secret fields (`SECRET_FIELDS`) in any new learning analytics endpoint.

## 5. `vccs` `^1.1.0` Capabilities & Repo Constraints

- **Standalone charts:** `AreaChart`, `BarChart` (`Bar` has `stackId`, `radius`), `BarList` (HTML ranked list, `nameKey`, `dataKey`, `sort`, `hrefKey`), `CalendarHeatmap` (`dateKey`, `dataKey`, `start`, `end`, `weekStart`, `color`, `emptyColor`, `levels`, `colors`, `max`, `gap`, `radius`), `CohortChart`, `ComposedChart`, `FunnelChart`, `Heatmap`, `JourneySankey`, `LineChart`, `PieChart`, `RadarChart`, `RadialBarChart`, `Sankey`, `ScatterChart`, `Sparkline` (`type`: `'line'|'area'|'bar'`, `min`, `max`, `endDot`), `SunburstChart`, `Tracker` (HTML/SVG status strip, `statusColors`, `statusLabels`), `Treemap`.
- **Composable primitives:** `Area`, `Bar`, `Line`, `Scatter`, `Brush`, `CartesianGrid`, `ErrorBar`, `Funnel`, `ReferenceArea`, `ReferenceDot`, `ReferenceLine`, `XAxis`, `YAxis`, `ZAxis`, `Tooltip`, `Legend`, `Label`, `LabelList`, `Cell`, `Customized`.
- **Native CSS variable support:** `CalendarHeatmap` / `Heatmap` mix via `color-mix(in oklab, ${color} X%, ${empty})` (`cellGridUtils.mjs:52`), so `var(--diag-cat-1)` + `var(--surface-2)` automatically adapt to light/dark themes.
- **Chart theme tokens (`chartThemeTokens`):** `--v-charts-{focus,background,grid,axis,text,muted,cursor,tooltip-background,tooltip-border,tooltip-foreground,inactive,label-foreground,series,series-1..8,status-up,status-degraded,status-down,status-maintenance}`. Map them once in a reusable class (replacing the page-scoped `.cost-chart` block in `web/app/pages/analytics.vue:275`).
- **Structure ratchet (`web/structure-baseline.json`, `bun run check:structure`):** max `600` lines/file, max `12` props/component, `0` new `any`, `0` deep relative imports (`../../..`), `0` `console.log`, `0` unsanitized `v-html`. Split dashboard widgets into `web/app/components/analytics/`.
- **Bundle ratchet (`web/bundle-budget.json`, `bun run check:bundle`):** `entryJsGzip <= 418000` (~408 kB), `maxChunkGzip <= 418000`, `totalGzip <= 1427726` (~1394 kB), `heavy: []`. Keep all `vccs` named imports strictly inside lazy route/components (never entry layout/sidebar/header).
- **i18n parity:** Add every new label to both `web/app/i18n/en.ts` and `web/app/i18n/fr.ts`.

## 6. Recommended Minimal Overhaul Blueprint

1. **Backend (`src/api/analytics.rs`, `src/jobs/analytics.rs`, optional `GET /api/learning-analytics`):**
   - Fix `cache_write` visibility (keep `total_tokens` backward-compatible or add `prompt_tokens` + `prompt_cache_hit_ratio` explicitly documented).
   - Add `group_by` (`category` | `provider` | `model` | `course` | `token`) on `GET /api/analytics` (avoiding the `list[0]` overwrite on day/week buckets).
   - Add `by_status`, `by_tier`, `prev_totals` (equal-length preceding window when `from`/`to` set), and `daily_activity` (total per day regardless of `bucket`) to `AnalyticsReport`.
   - Record optional `status_counts` (`done`/`failed`/`cancelled`) per bucket for the `Tracker` strip.
   - Copy `usage_by_provider` / `usage_by_model` failover splits when writing new `AnalyticsEvent`s (additive, `#[serde(default)]`).
   - Expose FSRS fields (`stability`, `difficulty`, `reps`, `retrievability`) in `ExamSummary.concepts[]`, normalize numeric confidence in `ExamSummary.calibration`.
   - Add read-only `GET /api/learning-analytics?course=&days=` returning pure, zero-secret aggregates across non-restricted `study/` metadata: `overview` (due, overdue, new, mature, median `S`, mean `R`, streak, lessons done/total), `forecast[]` (30d daily due count), `stability_bins[]`, `difficulty_bins[]`, `calibration` (normalized `guess`/`unsure`/`sure`), `attempts[]` (score `on20` trajectory), `activity[]` (daily counts of reviews + lessons opened/completed + inline quiz answers), and `weak_concepts[]` (top 12).
2. **Frontend (`web/app/pages/analytics.vue` + `web/app/components/analytics/`):**
   - Top tab switcher: **AI Usage** | **Learning & FSRS** (plus course/provider/model/range filters already backed by `facets`).
   - **AI Usage tab:** Tier 1 KPI strip (Spend + `est.` badge, Tokens + prompt cache hit %, Jobs + success rate, Total time) with deltas + `Sparkline`; Tier 2 Hero stacked `BarChart` (totals by category/provider/token-split + cumulative toggle) + `CalendarHeatmap` + `Tracker` health strip; Tier 3 `BarList`s (Cost vs Tokens by model/provider/course) + sortable task/event table.
   - **Learning & FSRS tab:** Tier 1 KPI strip (Due today / overdue, Mean `R` vs 90%, Median `S`, Streak, Lessons done); Tier 2 `BarChart` 30d Review Forecast + `LineChart` Exam Score Trajectory (`ReferenceLine` 10/20) + `CalendarHeatmap` Study Activity; Tier 3 Stability & Difficulty histograms + Calibration bar chart (`guess`/`unsure`/`sure` vs targets) + Weak Concepts ranked table with links to lessons/practice.
