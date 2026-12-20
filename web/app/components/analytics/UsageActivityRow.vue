<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { CalendarHeatmap, Tooltip, Tracker } from 'vccs'
import type { AnalyticsDailyActivity } from '~/api/analytics'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import { fmtNumber } from '~/lib/format'
import {
  daysAgoIso,
  fmtTokensShort,
  fmtUsd,
  fullDateLabel,
  todayIso,
} from './analyticsFormat'

type HeatMetric = 'runs' | 'tokens' | 'cost'

const props = defineProps<{
  daily: AnalyticsDailyActivity[]
  range: '7d' | '30d' | '90d' | 'custom' | 'all'
  doneCount: number
  failedCount: number
  cancelledCount: number
}>()

const { t, locale } = useI18n()
const dateLoc = computed(() => (locale.value === 'fr' ? 'fr-FR' : 'en-GB'))
const today = todayIso()

const heatMetric = ref<HeatMetric>('runs')
const activeHeatIdx = ref<number | null>(null)
const activeTrackIdx = ref<number | null>(null)

const heatItems = computed(() =>
  (['runs', 'tokens', 'cost'] as HeatMetric[]).map((v) => ({
    value: v,
    label: t(
      v === 'runs'
        ? 'analytics.measureRuns'
        : v === 'tokens'
          ? 'analytics.measureTokens'
          : 'analytics.measureCost',
    ),
  })),
)

const heatData = computed(() =>
  props.daily.map((d) => ({
    date: d.date,
    value:
      heatMetric.value === 'cost'
        ? d.cost_usd
        : heatMetric.value === 'tokens'
          ? d.total_tokens
          : d.runs,
  })),
)

const heatStart = computed(() => {
  if (props.range === '7d') return daysAgoIso(27)
  if (props.range === '30d') return daysAgoIso(89)
  if (props.range === '90d') return daysAgoIso(90)
  return daysAgoIso(180)
})

const formatHeatValue = (v: number): string => {
  if (heatMetric.value === 'cost') return fmtUsd(v, v < 1 && v > 0 ? 3 : 2)
  if (heatMetric.value === 'tokens') return `${fmtTokensShort(v)} ${t('analytics.tokUnit')}`
  return `${fmtNumber(v, 0)} ${t('analytics.runsUnit')}`
}

const heatSummary = computed(() => {
  if (activeHeatIdx.value == null) return ''
  const item = heatData.value[activeHeatIdx.value]
  if (!item) return ''
  return `${fullDateLabel(item.date, locale.value)} — ${formatHeatValue(item.value)}`
})

interface TrackerPoint {
  date: string
  status: 'ok' | 'degraded' | 'failed' | 'empty'
  done: number
  failed: number
  cancelled: number
  runs: number
}

const trackerDays = computed<TrackerPoint[]>(() => {
  const byDate = new Map(props.daily.map((d) => [d.date, d]))
  const count = props.range === '7d' ? 7 : props.range === '30d' ? 30 : 45
  const out: TrackerPoint[] = []
  for (let i = count - 1; i >= 0; i--) {
    const date = daysAgoIso(i)
    const d = byDate.get(date)
    if (!d || d.runs === 0) {
      out.push({ date, status: 'empty', done: 0, failed: 0, cancelled: 0, runs: 0 })
      continue
    }
    const done = d.status_counts?.done ?? 0
    const bad = d.status_counts?.failed ?? 0
    const cancelled = d.status_counts?.cancelled ?? 0
    const status = bad > 0 ? (done === 0 ? 'failed' : 'degraded') : 'ok'
    out.push({ date, status, done, failed: bad, cancelled, runs: d.runs })
  }
  return out
})

const trackerColors = {
  ok: 'var(--ok)',
  degraded: 'var(--warn)',
  failed: 'var(--bad)',
  empty: 'var(--surface-2)',
}

const trackerLabels = computed(() => ({
  ok: t('analytics.healthOk'),
  degraded: t('analytics.healthDegraded'),
  failed: t('analytics.healthFailed'),
  empty: t('analytics.healthEmpty'),
}))

const activeTrackerDay = computed(() =>
  activeTrackIdx.value != null ? trackerDays.value[activeTrackIdx.value] ?? null : null,
)
</script>

<template>
  <div class="activity-row">
    <section class="panel-card v-charts-theme">
      <div class="panel-head">
        <div class="panel-title">
          <h2>{{ t('analytics.dailyActivity') }}</h2>
          <span v-if="heatSummary" class="panel-readout">{{ heatSummary }}</span>
        </div>
        <CarrelSegmented
          :model-value="heatMetric"
          :items="heatItems"
          size="xs"
          :aria-label="t('analytics.dailyActivity')"
          @update:model-value="heatMetric = $event as HeatMetric"
        />
      </div>
      <div class="heatmap-scroll">
        <CalendarHeatmap
          v-model:active-index="activeHeatIdx"
          :data="heatData"
          date-key="date"
          data-key="value"
          :start="heatStart"
          :end="today"
          :week-start="1"
          color="var(--diag-cat-1)"
          empty-color="var(--surface-2)"
          :levels="4"
          :gap="3"
          :radius="2"
          :locale="dateLoc"
          :value-formatter="formatHeatValue"
          :is-animation-active="false"
        >
          <Tooltip />
        </CalendarHeatmap>
      </div>
    </section>

    <section class="panel-card v-charts-theme health-card">
      <div class="panel-head">
        <h2>{{ t('analytics.jobHealth') }}</h2>
        <span class="health-chips">
          <span class="h-chip tone-ok">
            <UIcon name="i-lucide-check-circle-2" class="size-3" aria-hidden="true" />
            {{ fmtNumber(doneCount) }}
          </span>
          <span v-if="failedCount > 0" class="h-chip tone-bad">
            <UIcon name="i-lucide-x-circle" class="size-3" aria-hidden="true" />
            {{ fmtNumber(failedCount) }}
          </span>
          <span v-if="cancelledCount > 0" class="h-chip tone-neutral">
            <UIcon name="i-lucide-ban" class="size-3" aria-hidden="true" />
            {{ fmtNumber(cancelledCount) }}
          </span>
        </span>
      </div>

      <Tracker
        v-model:active-index="activeTrackIdx"
        :data="trackerDays"
        data-key="status"
        name-key="date"
        :status-colors="trackerColors"
        :status-labels="trackerLabels"
        :height="38"
        :gap="2"
        :radius="3"
        :locale="dateLoc"
        :is-animation-active="false"
      >
        <Tooltip />
      </Tracker>

      <div class="health-foot">
        <span v-if="activeTrackerDay" class="health-detail">
          <strong>{{ fullDateLabel(activeTrackerDay.date, locale) }}</strong>
          <span>{{ activeTrackerDay.done }} {{ t('analytics.statusDone').toLowerCase() }}</span>
          <span v-if="activeTrackerDay.failed">{{ activeTrackerDay.failed }} {{ t('analytics.statusFailed').toLowerCase() }}</span>
          <span v-if="activeTrackerDay.cancelled">{{ activeTrackerDay.cancelled }} {{ t('analytics.statusCancelled').toLowerCase() }}</span>
        </span>
        <span v-else class="health-legend">
          <span class="lg-item"><i class="lg-dot dot-ok" aria-hidden="true" />{{ t('analytics.healthOk') }}</span>
          <span class="lg-item"><i class="lg-dot dot-warn" aria-hidden="true" />{{ t('analytics.healthDegraded') }}</span>
          <span class="lg-item"><i class="lg-dot dot-bad" aria-hidden="true" />{{ t('analytics.healthFailed') }}</span>
        </span>
      </div>
    </section>
  </div>
</template>

<style scoped>
.activity-row {
  display: grid;
  grid-template-columns: minmax(0, 1.45fr) minmax(0, 1fr);
  gap: 16px;
  min-width: 0;
}
.panel-card {
  min-width: 0;
  padding: 18px 20px;
  border: 1px solid var(--rule);
  border-radius: 12px;
  background: var(--surface);
  box-shadow: var(--shadow-xs);
}
.panel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px 12px;
  margin-bottom: 12px;
}
.panel-title {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.panel-head h2 {
  margin: 0;
  font-size: var(--fs-h3);
  font-weight: 600;
  color: var(--ink);
}
.panel-readout {
  font-size: var(--fs-xs);
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
.heatmap-scroll {
  width: 100%;
  overflow-x: auto;
}
.health-card {
  display: flex;
  flex-direction: column;
  justify-content: space-between;
}
.health-chips {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}
.h-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 7px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.tone-ok { background: var(--ok-soft); color: var(--ok); }
.tone-bad { background: var(--bad-soft); color: var(--bad); }
.tone-neutral { background: var(--surface-2); color: var(--ink-2); }
.health-foot {
  margin-top: 12px;
  min-height: 20px;
  font-size: var(--fs-xs);
  color: var(--muted);
}
.health-detail {
  display: inline-flex;
  flex-wrap: wrap;
  gap: 4px 10px;
  font-variant-numeric: tabular-nums;
}
.health-detail strong { color: var(--ink); font-weight: 600; }
.health-legend {
  display: inline-flex;
  flex-wrap: wrap;
  gap: 6px 14px;
}
.lg-item {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.lg-dot {
  width: 8px;
  height: 8px;
  border-radius: 2px;
  display: inline-block;
}
.dot-ok { background: var(--ok); }
.dot-warn { background: var(--warn); }
.dot-bad { background: var(--bad); }
@media (max-width: 960px) {
  .activity-row { grid-template-columns: minmax(0, 1fr); }
}
</style>
