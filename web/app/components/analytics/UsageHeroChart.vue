<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  Area,
  AreaChart,
  Bar,
  BarChart,
  CartesianGrid,
  Legend,
  Tooltip,
  XAxis,
  YAxis,
} from 'vccs'
import type { AnalyticsBucket, AnalyticsGroupBy } from '~/api/analytics'
import { ANALYTICS_CATEGORIES } from '~/api/analytics'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import { fmtNumber } from '~/lib/format'
import {
  fmtDurationMin,
  fmtTokensShort,
  fmtUsd,
  fullDateLabel,
  seriesColor,
  shortDateLabel,
} from './analyticsFormat'

export type HeroMetric = 'cost' | 'tokens' | 'time' | 'runs'

const props = defineProps<{
  series: AnalyticsBucket[]
  metric: HeroMetric
  groupBy: AnalyticsGroupBy
  cumulative: boolean
}>()

const emit = defineEmits<{
  'update:metric': [value: HeroMetric]
  'update:groupBy': [value: AnalyticsGroupBy]
  'update:cumulative': [value: boolean]
}>()

const { t, locale } = useI18n()

const metricItems = computed(() =>
  (['cost', 'tokens', 'time', 'runs'] as HeroMetric[]).map((v) => ({
    value: v,
    label: t(
      v === 'cost'
        ? 'analytics.measureCost'
        : v === 'tokens'
          ? 'analytics.measureTokens'
          : v === 'time'
            ? 'analytics.measureTime'
            : 'analytics.measureRuns',
    ),
  })),
)

const groupItems = computed(() =>
  (['category', 'provider', 'model', 'course', 'token'] as AnalyticsGroupBy[]).map((v) => ({
    value: v,
    label: t(
      v === 'category'
        ? 'analytics.groupCategory'
        : v === 'provider'
          ? 'analytics.groupProvider'
          : v === 'model'
            ? 'analytics.groupModel'
            : v === 'course'
              ? 'analytics.groupCourse'
              : 'analytics.groupToken',
    ),
  })),
)

function onMetricChange(next: string) {
  const m = next as HeroMetric
  emit('update:metric', m)
  if (m !== 'tokens' && props.groupBy === 'token') {
    emit('update:groupBy', 'category')
  }
}

function onGroupChange(next: string) {
  const g = next as AnalyticsGroupBy
  emit('update:groupBy', g)
  if (g === 'token' && props.metric !== 'tokens') {
    emit('update:metric', 'tokens')
  }
}

const CAT_ORDER: string[] = [...ANALYTICS_CATEGORIES, 'other']
const TOKEN_KEYS = ['input', 'cache_read', 'cache_write', 'output', 'cached_output'] as const

const tokenLabel = (k: string) =>
  k === 'input'
    ? t('analytics.tokInput')
    : k === 'cache_read'
      ? t('analytics.tokCacheRead')
      : k === 'cache_write'
        ? t('analytics.tokCacheWrite')
        : k === 'output'
          ? t('analytics.tokOutput')
          : t('analytics.tokCachedOut')

const catLabel = (c: string) => {
  if (CAT_ORDER.includes(c)) return t(`analytics.cat${c[0]!.toUpperCase()}${c.slice(1)}`)
  return c || t('analytics.catOther')
}

function seriesLabel(key: string): string {
  if (props.groupBy === 'token') return tokenLabel(key)
  if (props.groupBy === 'category') return catLabel(key)
  if (key === '__other__' || key === 'other') return t('analytics.catOther')
  return key
}

function metricVal(b: AnalyticsBucket): number {
  if (props.metric === 'cost') return b.cost_usd
  if (props.metric === 'tokens') return b.total_tokens
  if (props.metric === 'time') return b.duration_min
  return b.runs
}

function bucketGroup(b: AnalyticsBucket): string {
  if (b.group && b.group !== 'token') return b.group
  if (props.groupBy === 'provider') return b.provider || 'other'
  if (props.groupBy === 'model') return b.model || 'other'
  if (props.groupBy === 'course') return b.course || 'other'
  return b.category || 'other'
}

interface SeriesSpec {
  key: string
  label: string
  color: string
}

const MAX_NAMED_SERIES = 5

const chartData = computed<{ rows: Record<string, string | number>[]; specs: SeriesSpec[] }>(() => {
  if (!props.series.length) return { rows: [], specs: [] }

  if (props.groupBy === 'token') {
    const byDate = new Map<string, Record<string, number>>()
    let hasCachedOut = false
    for (const b of props.series) {
      const date = b.bucket || b.timestamp.slice(0, 10)
      let acc = byDate.get(date)
      if (!acc) {
        acc = { input: 0, cache_read: 0, cache_write: 0, output: 0, cached_output: 0 }
        byDate.set(date, acc)
      }
      acc.input = (acc.input ?? 0) + (b.input ?? 0)
      acc.cache_read = (acc.cache_read ?? 0) + (b.cache_read ?? 0)
      acc.cache_write = (acc.cache_write ?? 0) + (b.cache_write ?? 0)
      acc.output = (acc.output ?? 0) + (b.output ?? 0)
      acc.cached_output = (acc.cached_output ?? 0) + (b.cached_output ?? 0)
      if (b.cached_output > 0) hasCachedOut = true
    }
    const keys = TOKEN_KEYS.filter((k) => k !== 'cached_output' || hasCachedOut)
    const dates = [...byDate.keys()].sort()
    const running: Record<string, number> = {}
    const rows = dates.map((date) => {
      const rec = byDate.get(date)!
      const row: Record<string, string | number> = { date }
      for (const k of keys) {
        const v = rec[k] ?? 0
        if (props.cumulative) {
          running[k] = (running[k] ?? 0) + v
          row[k] = running[k]!
        } else {
          row[k] = v
        }
      }
      return row
    })
    const specs: SeriesSpec[] = keys.map((k, i) => ({
      key: k,
      label: tokenLabel(k),
      color: seriesColor(i),
    }))
    return { rows, specs }
  }

  // Group by category / provider / model / course; collapse tail past MAX_NAMED_SERIES into Other.
  const totalsByKey = new Map<string, number>()
  for (const b of props.series) {
    const k = bucketGroup(b)
    totalsByKey.set(k, (totalsByKey.get(k) ?? 0) + metricVal(b))
  }

  let orderedKeys: string[]
  if (props.groupBy === 'category') {
    orderedKeys = [...totalsByKey.keys()].sort((a, b) => {
      const ia = CAT_ORDER.indexOf(a)
      const ib = CAT_ORDER.indexOf(b)
      return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib)
    })
  } else {
    orderedKeys = [...totalsByKey.entries()]
      .sort((a, b) => b[1] - a[1])
      .map(([k]) => k)
  }

  const kept = orderedKeys.slice(0, MAX_NAMED_SERIES)
  const overflow = new Set(orderedKeys.slice(MAX_NAMED_SERIES))
  const finalKeys = overflow.size > 0 ? [...kept, '__other__'] : kept

  const byDate = new Map<string, Record<string, number>>()
  for (const b of props.series) {
    const date = b.bucket || b.timestamp.slice(0, 10)
    const rawKey = bucketGroup(b)
    const k = overflow.has(rawKey) ? '__other__' : rawKey
    let acc = byDate.get(date)
    if (!acc) {
      acc = {}
      byDate.set(date, acc)
    }
    acc[k] = (acc[k] ?? 0) + metricVal(b)
  }

  const dates = [...byDate.keys()].sort()
  const running: Record<string, number> = {}
  const rows = dates.map((date) => {
    const rec = byDate.get(date)!
    const row: Record<string, string | number> = { date }
    for (const k of finalKeys) {
      const v = rec[k] ?? 0
      if (props.cumulative) {
        running[k] = (running[k] ?? 0) + v
        row[k] = running[k]!
      } else {
        row[k] = v
      }
    }
    return row
  })

  const specs: SeriesSpec[] = finalKeys.map((k, i) => ({
    key: k,
    label: seriesLabel(k),
    color: k === '__other__' ? 'var(--diag-cat-6)' : seriesColor(i),
  }))

  return { rows, specs }
})

const chartTitle = computed(() => {
  if (props.groupBy === 'token') return t('analytics.chartTokenSplit')
  if (props.metric === 'cost') return t('analytics.chartCost')
  if (props.metric === 'tokens') return t('analytics.chartTokens')
  if (props.metric === 'time') return t('analytics.chartTime')
  return t('analytics.chartRuns')
})

const chartSubtitle = computed(() =>
  props.cumulative ? t('analytics.cumulativeTotals') : t('analytics.dailyTotals'),
)

const fmtAxisDate = (v: unknown) => shortDateLabel(String(v ?? ''), locale.value)
const fmtTipLabel = (v: string | number | undefined) => fullDateLabel(v, locale.value)
const numOf = (v: unknown) => (typeof v === 'number' ? v : Number(v))

const fmtValue = (v: unknown): string => {
  if (v == null || v === '') return ''
  const n = numOf(v)
  if (!Number.isFinite(n)) return ''
  if (props.metric === 'cost') return fmtUsd(n, n < 1 && n > 0 ? 3 : 2)
  if (props.metric === 'tokens') return fmtTokensShort(n)
  if (props.metric === 'time') return fmtDurationMin(n)
  return fmtNumber(n, 0)
}
const fmtTipValue = (v: number | string | (number | string)[]) => fmtValue(Array.isArray(v) ? v[0] : v)

const topRadius: [number, number, number, number] = [3, 3, 0, 0]
const flatRadius: [number, number, number, number] = [0, 0, 0, 0]
</script>

<template>
  <section class="a-card hero-card">
    <div class="hero-head">
      <div class="hero-title-wrap">
        <h2>{{ chartTitle }}</h2>
        <span class="hero-sub">{{ chartSubtitle }}</span>
      </div>
      <div class="hero-controls">
        <CarrelSegmented
          :model-value="metric"
          :items="metricItems"
          size="xs"
          :aria-label="t('analytics.metric')"
          @update:model-value="onMetricChange"
        />
        <CarrelSegmented
          :model-value="groupBy"
          :items="groupItems"
          size="xs"
          :aria-label="t('analytics.stackBy')"
          @update:model-value="onGroupChange"
        />
        <UButton
          :variant="cumulative ? 'soft' : 'outline'"
          :color="cumulative ? 'primary' : 'neutral'"
          size="xs"
          :icon="cumulative ? 'i-lucide-trending-up' : 'i-lucide-bar-chart-3'"
          :aria-pressed="cumulative"
          @click="emit('update:cumulative', !cumulative)"
        >
          {{ t('analytics.cumulative') }}
        </UButton>
      </div>
    </div>

    <UEmpty
      v-if="!chartData.rows.length"
      icon="i-lucide-bar-chart-3"
      size="sm"
      :title="t('analytics.noData')"
      :description="t('analytics.noDataHint')"
      class="hero-empty"
    />

    <div v-else class="v-charts-theme hero-chart" role="img" :aria-label="`${chartTitle}, ${chartSubtitle}`">
      <AreaChart
        v-if="cumulative"
        :data="chartData.rows"
        :height="320"
        :margin="{ top: 10, right: 12, bottom: 4, left: 4 }"
        :is-animation-active="false"
      >
        <CartesianGrid :vertical="false" stroke-dasharray="3 3" />
        <XAxis
          data-key="date"
          :tick-formatter="fmtAxisDate"
          :min-tick-gap="28"
          :axis-line="false"
          :tick-line="false"
        />
        <YAxis
          :width="62"
          :tick-formatter="fmtValue"
          :allow-decimals="metric === 'cost' || metric === 'time'"
          :axis-line="false"
          :tick-line="false"
        />
        <Tooltip :formatter="fmtTipValue" :label-formatter="fmtTipLabel" />
        <Legend position="bottom" />
        <Area
          v-for="s in chartData.specs"
          :key="s.key"
          :data-key="s.key"
          :name="s.label"
          stack-id="a"
          type="monotone"
          :stroke="s.color"
          :fill="s.color"
          :fill-opacity="0.22"
          :stroke-width="1.8"
          :is-animation-active="false"
        />
      </AreaChart>

      <BarChart
        v-else
        :data="chartData.rows"
        :height="320"
        :margin="{ top: 10, right: 12, bottom: 4, left: 4 }"
        :max-bar-size="42"
        :is-animation-active="false"
      >
        <CartesianGrid :vertical="false" stroke-dasharray="3 3" />
        <XAxis
          data-key="date"
          :tick-formatter="fmtAxisDate"
          :min-tick-gap="28"
          :axis-line="false"
          :tick-line="false"
        />
        <YAxis
          :width="62"
          :tick-formatter="fmtValue"
          :allow-decimals="metric === 'cost' || metric === 'time'"
          :axis-line="false"
          :tick-line="false"
        />
        <Tooltip :formatter="fmtTipValue" :label-formatter="fmtTipLabel" />
        <Legend position="bottom" />
        <Bar
          v-for="(s, idx) in chartData.specs"
          :key="s.key"
          :data-key="s.key"
          :name="s.label"
          stack-id="a"
          :fill="s.color"
          :radius="idx === chartData.specs.length - 1 ? topRadius : flatRadius"
          :is-animation-active="false"
        />
      </BarChart>
    </div>
  </section>
</template>

<style scoped>
.hero-card {
  min-width: 0;
  padding: 18px 20px;
  border: 1px solid var(--rule);
  border-radius: var(--radius-xl);
  background: var(--surface);
  box-shadow: var(--shadow-xs);
}
.hero-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px 16px;
  margin-bottom: 14px;
}
.hero-title-wrap {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 4px 10px;
  min-width: 0;
}
.hero-title-wrap h2 {
  margin: 0;
  font-size: var(--fs-h3);
  font-weight: 600;
  color: var(--ink);
}
.hero-sub {
  font-size: var(--fs-xs);
  color: var(--muted);
}
.hero-controls {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  max-width: 100%;
}
.hero-chart {
  width: 100%;
  min-width: 0;
}
.hero-empty {
  padding: 28px 0;
}
</style>
