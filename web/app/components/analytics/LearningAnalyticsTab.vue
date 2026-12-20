<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { TableColumn } from '@nuxt/ui'
import {
  Bar,
  BarChart,
  CalendarHeatmap,
  CartesianGrid,
  Legend,
  Line,
  LineChart,
  ReferenceLine,
  Tooltip,
  XAxis,
  YAxis,
} from 'vccs'
import { getLearningAnalytics } from '~/api/analytics'
import type {
  LearningAnalyticsReport,
  LearningWeakConcept,
} from '~/api/analytics'
import type { Lang } from '~/api/types'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import { fmtNumber } from '~/lib/format'
import { tx } from '~/lib/text'
import { useDataCacheStore } from '~/stores/cache'
import { reportError } from '~/stores/toasts'
import AnalyticsKpiCard from './AnalyticsKpiCard.vue'
import LearningMemoryRow from './LearningMemoryRow.vue'
import {
  daysAgoIso,
  fmtDays,
  fmtPercent,
  fullDateLabel,
  shortDateLabel,
  todayIso,
} from './analyticsFormat'

const SENTINEL_ALL = '__all__'
const WINDOW_OPTIONS = [30, 90, 180, 365] as const

const { t, locale } = useI18n()
const cache = useDataCacheStore()
const uiLang = computed<Lang>(() => (locale.value === 'fr' ? 'fr' : 'en'))
const dateLoc = computed(() => (locale.value === 'fr' ? 'fr-FR' : 'en-GB'))

const report = ref<LearningAnalyticsReport | null>(null)
const loading = ref(true)
const failed = ref(false)
const course = ref(SENTINEL_ALL)
const windowDays = ref<string>('90')
const activeHeatIdx = ref<number | null>(null)

const windowItems = computed(() =>
  WINDOW_OPTIONS.map((d) => ({ value: String(d), label: `${d}d` })),
)

const courseOptions = computed(() => [
  { label: t('analytics.allCourses'), value: SENTINEL_ALL },
  ...(report.value?.courses ?? []).map((c) => ({ label: c.title || c.id, value: c.id })),
])

function learningKey(): string {
  return `analytics:learning:${course.value}|${windowDays.value}`
}

async function load(force = false) {
  const key = learningKey()
  const c = course.value === SENTINEL_ALL ? undefined : course.value
  const d = Number(windowDays.value) || 90
  const cached = cache.peek<LearningAnalyticsReport>(key)
  if (cached) {
    report.value = cached
    loading.value = false
  } else {
    loading.value = true
  }
  failed.value = false
  try {
    report.value = await cache.swr(key, () => getLearningAnalytics({ course: c, days: d }), { ttlMs: 60_000, force }, (next) => {
      if (learningKey() === key) report.value = next
    })
  } catch (e) {
    if (!cached) {
      report.value = null
      failed.value = true
      reportError(e, t('analytics.loadLearningFailed'))
    }
  } finally {
    loading.value = false
  }
}

onMounted(() => void load(false))
watch([course, windowDays], () => void load(false))

defineExpose({ reload: () => load(true), loading })

const ov = computed(() => report.value?.overview)
const courseTitleMap = computed(
  () => new Map((report.value?.courses ?? []).map((c) => [c.id, c.title || c.id])),
)
const courseLabel = (id: string) => courseTitleMap.value.get(id) ?? id

const retentionBadge = computed(() => {
  const r = ov.value?.mean_retrievability
  if (r == null) return undefined
  return r >= 0.9 ? t('analytics.onTarget') : t('analytics.belowTarget')
})

const forecastRows = computed(() => report.value?.forecast ?? [])
const hasForecast = computed(() => forecastRows.value.some((f) => f.due > 0 || f.overdue > 0))

const attemptRows = computed(() =>
  (report.value?.attempts ?? []).map((a) => ({
    ...a,
    label: `${shortDateLabel(a.date, locale.value)}`,
    score: Number(a.score_on20.toFixed(1)),
  })),
)

const activityRows = computed(() => report.value?.activity ?? [])
const heatStart = computed(() => daysAgoIso(Number(windowDays.value) || 90))
const today = todayIso()

const activeDay = computed(() =>
  activeHeatIdx.value != null ? activityRows.value[activeHeatIdx.value] ?? null : null,
)

const formatStudyHeat = (v: number) => `${fmtNumber(v, 0)} ${t('analytics.actionsUnit')}`

const weakRows = computed<LearningWeakConcept[]>(() => report.value?.weak_concepts ?? [])

const rightMeta = { meta: { class: { th: 'text-right', td: 'text-right tabular-nums' } } }
const weakColumns = computed<TableColumn<LearningWeakConcept>[]>(() => [
  { accessorKey: 'concept', header: t('analytics.colConcept') },
  {
    accessorKey: 'course',
    header: t('analytics.colCourse'),
    cell: ({ row }) => courseLabel(row.original.course),
  },
  {
    accessorKey: 'lapses',
    header: t('analytics.colLapses'),
    cell: ({ row }) => fmtNumber(row.original.lapses),
    ...rightMeta,
  },
  { accessorKey: 'confident_error', header: t('analytics.colFlag') },
  {
    accessorKey: 'retrievability',
    header: t('analytics.colRetention'),
    cell: ({ row }) =>
      row.original.retrievability != null ? fmtPercent(row.original.retrievability, 0) : '—',
    ...rightMeta,
  },
  {
    accessorKey: 'stability',
    header: t('analytics.colStability'),
    cell: ({ row }) => fmtDays(row.original.stability),
    ...rightMeta,
  },
  {
    accessorKey: 'due',
    header: t('analytics.colDue'),
    cell: ({ row }) => (row.original.due ? shortDateLabel(row.original.due, locale.value) : '—'),
    ...rightMeta,
  },
  { accessorKey: 'action', header: '' },
])

function conceptHref(row: LearningWeakConcept): string {
  if (row.lesson_id) return `/c/${encodeURIComponent(row.course)}/lessons/${encodeURIComponent(row.lesson_id)}`
  return `/c/${encodeURIComponent(row.course)}/practice`
}

const fmtAxisDate = (v: unknown) => shortDateLabel(String(v ?? ''), locale.value)
const fmtTipDate = (v: string | number | undefined) => fullDateLabel(v, locale.value)
const fmtScoreTip = (v: number | string | (number | string)[]) => {
  const n = Number(Array.isArray(v) ? v[0] : v)
  return Number.isFinite(n) ? `${fmtNumber(n, 1)} / 20` : ''
}
const fmtDueTip = (v: number | string | (number | string)[]) =>
  `${fmtNumber(Number(Array.isArray(v) ? v[0] : v), 0)} ${t('analytics.cardsUnit')}`
const topRadius: [number, number, number, number] = [3, 3, 0, 0]
const flatRadius: [number, number, number, number] = [0, 0, 0, 0]
</script>

<template>
  <div class="learning-tab">
    <section class="filters-card">
      <div class="f-group">
        <label class="f-label" for="la-course">{{ t('analytics.colCourse') }}</label>
        <USelect
          id="la-course"
          v-model="course"
          :items="courseOptions"
          size="xs"
          class="f-select"
        />
      </div>
      <div class="f-group">
        <span id="la-window" class="f-label">{{ t('analytics.activityWindow') }}</span>
        <CarrelSegmented
          :model-value="windowDays"
          :items="windowItems"
          size="xs"
          aria-labelledby="la-window"
          @update:model-value="windowDays = $event"
        />
      </div>
    </section>

    <UAlert
      v-if="failed"
      color="error"
      icon="i-lucide-circle-alert"
      role="alert"
      :description="t('analytics.loadLearningFailed')"
    />

    <template v-if="report && ov">
      <section class="kpi-grid" :aria-label="t('analytics.kpiSummary')">
        <AnalyticsKpiCard
          :label="t('analytics.kpiDueToday')"
          :value="fmtNumber(ov.due_today)"
          icon="i-lucide-calendar-clock"
          :badge="ov.overdue > 0 ? `${ov.overdue} ${t('analytics.overdueBadge')}` : undefined"
          badge-tone="warn"
          :subtext="`${fmtNumber(ov.total_concepts)} ${t('analytics.conceptsUnit')}`"
        />
        <AnalyticsKpiCard
          :label="t('analytics.kpiMeanR')"
          :value="fmtPercent(ov.mean_retrievability, 0)"
          icon="i-lucide-brain"
          :badge="retentionBadge"
          :badge-tone="ov.mean_retrievability != null && ov.mean_retrievability >= 0.9 ? 'ok' : 'warn'"
          :subtext="t('analytics.target90')"
        />
        <AnalyticsKpiCard
          :label="t('analytics.kpiMedianS')"
          :value="fmtDays(ov.median_stability)"
          icon="i-lucide-shield-check"
          :subtext="`${ov.mature_cards} ${t('analytics.matureLabel')}, ${ov.new_cards} ${t('analytics.newLabel')}`"
        />
        <AnalyticsKpiCard
          :label="t('analytics.kpiStreak')"
          :value="`${ov.active_streak_days}d`"
          icon="i-lucide-flame"
          :subtext="`${ov.lessons_done}/${ov.lessons_total} ${t('analytics.lessonsUnit')}`"
        />
        <AnalyticsKpiCard
          :label="t('analytics.kpiMeanScore')"
          :value="ov.mean_score_on20 != null ? `${fmtNumber(ov.mean_score_on20, 1)} / 20` : '—'"
          icon="i-lucide-graduation-cap"
          :subtext="`${ov.attempts_finished} ${t('analytics.finishedUnit')}`"
        />
      </section>

      <div class="two-col">
        <section class="panel-card v-charts-theme">
          <div class="panel-head">
            <div>
              <h2>{{ t('analytics.forecastTitle') }}</h2>
              <p class="panel-sub">{{ t('analytics.forecastHint') }}</p>
            </div>
          </div>
          <UEmpty
            v-if="!hasForecast"
            icon="i-lucide-calendar-check"
            size="sm"
            :title="t('analytics.noDueCards')"
            class="py-6"
          />
          <BarChart
            v-else
            :data="forecastRows"
            :height="250"
            :margin="{ top: 8, right: 10, bottom: 4, left: 0 }"
            :max-bar-size="24"
            :is-animation-active="false"
          >
            <CartesianGrid :vertical="false" stroke-dasharray="3 3" />
            <XAxis
              data-key="date"
              :tick-formatter="fmtAxisDate"
              :min-tick-gap="24"
              :axis-line="false"
              :tick-line="false"
            />
            <YAxis :width="36" :allow-decimals="false" :axis-line="false" :tick-line="false" />
            <Tooltip :formatter="fmtDueTip" :label-formatter="fmtTipDate" />
            <Legend position="bottom" />
            <Bar
              data-key="overdue"
              :name="t('analytics.overdueBadge')"
              stack-id="f"
              fill="var(--diag-cat-3)"
              :radius="flatRadius"
              :is-animation-active="false"
            />
            <Bar
              data-key="due"
              :name="t('analytics.dueSeries')"
              stack-id="f"
              fill="var(--diag-cat-1)"
              :radius="topRadius"
              :is-animation-active="false"
            />
          </BarChart>
        </section>

        <section class="panel-card v-charts-theme">
          <div class="panel-head">
            <div>
              <h2>{{ t('analytics.trajectoryTitle') }}</h2>
              <p class="panel-sub">{{ t('analytics.trajectoryHint') }}</p>
            </div>
          </div>
          <UEmpty
            v-if="!attemptRows.length"
            icon="i-lucide-line-chart"
            size="sm"
            :title="t('analytics.noAttemptsYet')"
            class="py-6"
          />
          <LineChart
            v-else
            :data="attemptRows"
            :height="250"
            :margin="{ top: 8, right: 16, bottom: 4, left: 0 }"
            :is-animation-active="false"
          >
            <CartesianGrid :vertical="false" stroke-dasharray="3 3" />
            <XAxis data-key="label" :min-tick-gap="20" :axis-line="false" :tick-line="false" />
            <YAxis
              :width="38"
              :domain="[0, 20]"
              :allow-decimals="false"
              :axis-line="false"
              :tick-line="false"
            />
            <Tooltip :formatter="fmtScoreTip" />
            <ReferenceLine
              :y="10"
              stroke="var(--warn)"
              stroke-dasharray="4 4"
              :label="{ value: '10/20', position: 'right' }"
            />
            <Line
              data-key="score"
              :name="t('analytics.scoreLabel')"
              type="monotone"
              stroke="var(--diag-cat-2)"
              :stroke-width="2"
              :dot="{ r: 4 }"
              :active-dot="{ r: 5 }"
              :is-animation-active="false"
            />
          </LineChart>
        </section>
      </div>

      <section class="panel-card v-charts-theme">
        <div class="panel-head">
          <div>
            <h2>{{ t('analytics.studyHeatmapTitle') }}</h2>
            <p class="panel-sub">
              <template v-if="activeDay">
                <strong>{{ fullDateLabel(activeDay.date, locale) }}:</strong>
                {{ activeDay.reviews }} {{ t('analytics.reviewsUnit') }},
                {{ activeDay.lessons_opened + activeDay.lessons_completed }} {{ t('analytics.lessonsUnit') }},
                {{ activeDay.quiz_answers }} {{ t('analytics.quizzesUnit') }}
              </template>
              <template v-else>{{ t('analytics.studyHeatmapHint') }}</template>
            </p>
          </div>
        </div>
        <div class="heatmap-scroll">
          <CalendarHeatmap
            v-model:active-index="activeHeatIdx"
            :data="activityRows"
            date-key="date"
            data-key="total"
            :start="heatStart"
            :end="today"
            :week-start="1"
            color="var(--diag-cat-2)"
            empty-color="var(--surface-2)"
            :levels="4"
            :gap="3"
            :radius="2"
            :locale="dateLoc"
            :value-formatter="formatStudyHeat"
            :is-animation-active="false"
          >
            <Tooltip />
          </CalendarHeatmap>
        </div>
      </section>

      <LearningMemoryRow
        :stability-bins="report.stability_bins"
        :difficulty-bins="report.difficulty_bins"
        :calibration="report.calibration"
      />

      <section class="panel-card">
        <div class="panel-head">
          <div>
            <h2>{{ t('analytics.weakConceptsTitle') }}</h2>
            <p class="panel-sub">{{ t('analytics.weakConceptsHint') }}</p>
          </div>
        </div>
        <UEmpty
          v-if="!weakRows.length"
          icon="i-lucide-check-circle-2"
          size="sm"
          :title="t('analytics.noWeakConcepts')"
          class="py-6"
        />
        <div v-else class="table-scroll">
          <UTable :data="weakRows" :columns="weakColumns">
            <template #concept-cell="{ row }">
              <span class="concept-name">{{ tx(row.original.title, uiLang) || row.original.concept }}</span>
            </template>
            <template #confident_error-cell="{ row }">
              <span v-if="row.original.confident_error" class="flag-badge tone-bad">
                <UIcon name="i-lucide-alert-circle" class="size-3" aria-hidden="true" />
                {{ t('analytics.confidentError') }}
              </span>
              <span v-else class="muted-dash">—</span>
            </template>
            <template #action-cell="{ row }">
              <NuxtLink :to="conceptHref(row.original)" class="triage-link">
                {{ row.original.lesson_id ? t('analytics.openLesson') : t('analytics.practiceNow') }}
                <UIcon name="i-lucide-arrow-right" class="size-3" aria-hidden="true" />
              </NuxtLink>
            </template>
          </UTable>
        </div>
      </section>
    </template>

    <div v-else-if="!failed" class="skel-stack" aria-busy="true">
      <div class="kpi-grid">
        <USkeleton v-for="i in 5" :key="i" class="h-24 w-full rounded-[12px]" />
      </div>
      <USkeleton class="h-64 w-full rounded-[12px]" />
      <USkeleton class="h-44 w-full rounded-[12px]" />
    </div>
  </div>
</template>

<style scoped>
.learning-tab {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}
.filters-card {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px 16px;
  padding: 12px 14px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-xl);
  background: var(--surface);
  box-shadow: var(--shadow-xs);
}
.f-group {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  min-width: 0;
}
.f-label {
  font-size: var(--fs-xs);
  font-weight: 500;
  color: var(--muted);
}
.f-select {
  min-width: 160px;
  max-width: 260px;
}
.kpi-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 190px), 1fr));
  gap: 12px;
  min-width: 0;
}
.two-col {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 340px), 1fr));
  gap: 16px;
  min-width: 0;
}
.panel-card {
  min-width: 0;
  padding: 18px 20px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-xl);
  background: var(--surface);
  box-shadow: var(--shadow-xs);
}
.panel-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px 12px;
  margin-bottom: 12px;
}
.panel-head h2 {
  margin: 0;
  font-size: var(--fs-h3);
  font-weight: 600;
  color: var(--ink);
}
.panel-sub {
  margin: 2px 0 0;
  font-size: var(--fs-xs);
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
.panel-sub strong { color: var(--ink); font-weight: 600; }
.heatmap-scroll {
  width: 100%;
  overflow-x: auto;
}
.table-scroll {
  width: 100%;
  overflow-x: auto;
  min-width: 0;
}
.concept-name {
  font-weight: 500;
  color: var(--ink);
}
.flag-badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 7px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  white-space: nowrap;
}
.tone-bad { background: var(--bad-soft); color: var(--bad); }
.muted-dash { color: var(--muted); }
.triage-link {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: var(--fs-xs);
  font-weight: 550;
  color: var(--primary);
  text-decoration: none;
  white-space: nowrap;
}
.triage-link:hover { text-decoration: underline; }
.skel-stack { display: flex; flex-direction: column; gap: 16px; }
@media (pointer: coarse) {
  .f-select { min-height: 44px; }
}
</style>
