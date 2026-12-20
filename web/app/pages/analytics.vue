<script setup lang="ts">
definePageMeta({ name: 'analytics' })
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { TableColumn } from '@nuxt/ui'
import { CartesianGrid, Legend, Line, LineChart, Tooltip, XAxis, YAxis } from 'vccs'
import { api } from '~/api/client'
import { ANALYTICS_CATEGORIES } from '~/api/analytics'
import type { AnalyticsBucket, AnalyticsQuery, AnalyticsReport } from '~/api/analytics'
import { applyAccent } from '~/lib/color'
import { fmtCompact, fmtNumber } from '~/lib/format'
import { reportError } from '~/stores/toasts'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'

const { t, locale } = useI18n()
applyAccent(null)

type Range = '7d' | '30d' | '90d' | 'all' | 'custom'
type Metric = 'cost' | 'time' | 'tokens'
const CATS = [...ANALYTICS_CATEGORIES, 'other'] as const
type Cat = (typeof CATS)[number]
const isCat = (c: string | undefined): c is Cat => !!c && (CATS as readonly string[]).includes(c)
const catOf = (c: string | undefined): Cat => (isCat(c) ? c : 'other')

const report = ref<AnalyticsReport | null>(null)
const loading = ref(true)
const failed = ref(false)
const todayValue = new Date().toISOString().slice(0, 10)
const daysAgo = (days: number) => {
  const d = new Date()
  d.setDate(d.getDate() - days)
  return d.toISOString().slice(0, 10)
}
const range = ref<Range>('30d')
const from = ref(daysAgo(30))
const to = ref(todayValue)
const metric = ref<Metric>('cost')

const RANGE_LABEL_KEY: Record<Range, string> = {
  '7d': 'analytics.r7',
  '30d': 'analytics.r30',
  '90d': 'analytics.r90',
  custom: 'analytics.custom',
  all: 'analytics.all',
}
const rangeItems = computed(() => (['7d', '30d', '90d', 'custom', 'all'] as Range[]).map((v) => ({
  value: v,
  label: t(RANGE_LABEL_KEY[v]),
})))
const metricItems = computed(() => (['cost', 'time', 'tokens'] as Metric[]).map((v) => ({
  value: v,
  label: t(v === 'cost' ? 'analytics.measureCost' : v === 'time' ? 'analytics.measureTime' : 'analytics.measureTokens'),
})))

const params = computed<AnalyticsQuery>(() => {
  if (range.value === 'all') return { bucket: 'week' }
  let fromDate = from.value
  let toDate = to.value
  if (fromDate && toDate && fromDate > toDate) [fromDate, toDate] = [toDate, fromDate]
  if (!fromDate || !toDate) return { bucket: 'week' }
  const days = (Date.parse(toDate) - Date.parse(fromDate)) / 86400000
  return { bucket: days <= 31 ? 'day' : 'week', from: fromDate, to: toDate }
})

function pickRange(v: Range) {
  range.value = v
  if (v === '7d' || v === '30d' || v === '90d') {
    from.value = daysAgo(v === '7d' ? 7 : v === '30d' ? 30 : 90)
    to.value = todayValue
  } else if (v === 'all') {
    from.value = ''
    to.value = ''
  } else if (!from.value || !to.value) {
    from.value = daysAgo(30)
    to.value = todayValue
  }
}

async function load() {
  loading.value = true
  failed.value = false
  try {
    report.value = await api.analytics(params.value)
  } catch (e) {
    report.value = null
    failed.value = true
    reportError(e, t('analytics.loadFailed'))
  } finally {
    loading.value = false
  }
}
onMounted(() => void load())
watch([range, from, to], () => void load())

const valueOf = (b: AnalyticsBucket) =>
  metric.value === 'cost' ? b.cost_usd : metric.value === 'time' ? b.duration_min : b.total_tokens

interface ChartRow { ts: number; [cat: string]: number | null }
const chartRows = computed<ChartRow[]>(() => {
  const byTs = new Map<number, ChartRow>()
  for (const b of report.value?.series ?? []) {
    const ts = Date.parse(b.timestamp)
    if (Number.isNaN(ts) || b.runs <= 0) continue
    let row = byTs.get(ts)
    if (!row) {
      row = { ts }
      byTs.set(ts, row)
    }
    const cat = catOf(b.category)
    row[cat] = (row[cat] ?? 0) + valueOf(b) / b.runs
  }
  const rows = [...byTs.values()].sort((a, b) => a.ts - b.ts)
  // A category with no bucket at a timestamp has no key in that row; the
  // chart treats it as a break. Fill nulls and connect them so lines only
  // break where the category never ran at all.
  for (const row of rows) {
    for (const c of CATS) if (!(c in row)) row[c] = null
  }
  return rows
})
const chartDesc = computed(() =>
  `${metric.value === 'cost' ? t('analytics.chartCost') : metric.value === 'time' ? t('analytics.chartTime') : t('analytics.chartTokens')}, ${t('analytics.perTask')}`)
const chartCats = computed(() => {
  const found = new Set((report.value?.series ?? []).map((b) => catOf(b.category)))
  return CATS.filter((c) => found.has(c))
})

const dateLocale = computed(() => (locale.value === 'fr' ? 'fr-FR' : 'en-GB'))
const numOf = (v: unknown) => (typeof v === 'number' ? v : Number(v))
const axisDate = (v: unknown) =>
  new Intl.DateTimeFormat(dateLocale.value, { day: 'numeric', month: 'short' }).format(numOf(v))
const fullDate = (v: string | number | undefined) => {
  if (v == null || v === '') return ''
  const d = new Date(v)
  return Number.isNaN(d.getTime()) ? '' : new Intl.DateTimeFormat(dateLocale.value, { dateStyle: 'medium' }).format(d)
}
const axisValue = (v: unknown) => {
  if (v == null) return ''
  const n = numOf(v)
  return metric.value === 'cost' ? '$' + fmtNumber(n, 2)
    : metric.value === 'time' ? fmtNumber(n, 1) + ' min' : fmtCompact(n)
}
const tipValue = (v: number | string | (number | string)[]) => axisValue(v)

const catLabel = (c: Cat) => t(`analytics.cat${c[0]!.toUpperCase()}${c.slice(1)}`)
const catColor = (c: Cat) => `var(--diag-cat-${CATS.indexOf(c) + 1})`

interface Row {
  task: string
  runs: number
  avgCost: number
  avgMin: number
  avgTokens: number
  totalCost: number
}
const money = (v: number, digits = 2) => '$' + fmtNumber(v, digits)
const right = { meta: { class: { th: 'text-right', td: 'text-right' } } }
const columns = computed<TableColumn<Row>[]>(() => [
  { accessorKey: 'task', header: t('analytics.name') },
  { accessorKey: 'runs', header: t('analytics.runCount'), cell: ({ row }) => fmtNumber(row.original.runs), ...right },
  { accessorKey: 'avgCost', header: t('analytics.avgCost'), cell: ({ row }) => money(row.original.avgCost, 3), ...right },
  { accessorKey: 'avgMin', header: t('analytics.avgMin'), cell: ({ row }) => fmtNumber(row.original.avgMin, 2), ...right },
  { accessorKey: 'avgTokens', header: t('analytics.avgTokens'), cell: ({ row }) => fmtCompact(row.original.avgTokens), ...right },
  { accessorKey: 'totalCost', header: t('analytics.totalCost'), cell: ({ row }) => money(row.original.totalCost), ...right },
])
const rows = computed<Row[]>(() => {
  const by = report.value?.by_category ?? {}
  return Object.entries(by)
    .filter(([c]) => isCat(c))
    .sort(([a], [b]) => CATS.indexOf(a as Cat) - CATS.indexOf(b as Cat))
    .map(([c, u]) => ({
      task: catLabel(c as Cat),
      runs: u.jobs ?? 0,
      avgCost: u.avg_cost_usd ?? 0,
      avgMin: (u.avg_duration_ms ?? 0) / 60000,
      avgTokens: u.avg_tokens ?? 0,
      totalCost: u.cost_usd ?? 0,
    }))
})
</script>

<template>
  <div class="page analytics-page">
    <header class="a-head">
      <div>
        <h1>{{ t('analytics.title') }}</h1>
        <p class="small muted">{{ t('analytics.subtitle') }}</p>
      </div>
      <UButton variant="outline" size="sm" icon="i-lucide-refresh-cw" :loading="loading" @click="load()">
        {{ t('analytics.refresh') }}
      </UButton>
    </header>

    <section class="filters">
      <div class="f-row">
        <span id="a-range" class="label">{{ t('analytics.range') }}</span>
        <CarrelSegmented
          :model-value="range"
          :items="rangeItems"
          size="xs"
          aria-labelledby="a-range"
          @update:model-value="pickRange($event as Range)"
        />
      </div>
      <div v-if="range === 'custom'" class="f-row">
        <label class="label" for="a-from">{{ t('analytics.from') }}</label>
        <UInput id="a-from" v-model="from" type="date" size="sm" class="min-w-0 flex-1 sm:flex-none sm:w-40" :max="to" />
        <label class="label" for="a-to">{{ t('analytics.to') }}</label>
        <UInput id="a-to" v-model="to" type="date" size="sm" class="min-w-0 flex-1 sm:flex-none sm:w-40" :min="from" :max="todayValue" />
      </div>
      <div class="f-row">
        <span id="a-metric" class="label">{{ t('analytics.metric') }}</span>
        <CarrelSegmented
          :model-value="metric"
          :items="metricItems"
          size="xs"
          aria-labelledby="a-metric"
          @update:model-value="metric = $event as Metric"
        />
      </div>
    </section>

    <UAlert v-if="failed" color="error" icon="i-lucide-circle-alert" class="my-3" role="alert"
      :description="t('analytics.loadFailed')" />

    <template v-if="report">
      <section class="card chart-card">
        <div class="card-head">
          <h2>{{ metric === 'cost' ? t('analytics.chartCost') : metric === 'time' ? t('analytics.chartTime') : t('analytics.chartTokens') }}</h2>
          <span class="small muted">{{ t('analytics.perTask') }}</span>
        </div>
        <UEmpty v-if="!chartRows.length" icon="i-lucide-activity" size="sm"
          :title="t('analytics.noData')" :description="t('analytics.noDataHint')" class="empty" />
        <div v-else class="cost-chart" role="img" :aria-label="chartDesc">
        <LineChart :data="chartRows" :height="340"
          :margin="{ top: 10, right: 12, bottom: 4, left: 4 }" :is-animation-active="false">
          <CartesianGrid stroke-dasharray="3 3" />
          <XAxis data-key="ts" type="number" :domain="['dataMin', 'dataMax']" :tick-formatter="axisDate"
            :min-tick-gap="24" :allow-decimals="false" />
          <YAxis :width="56" :tick-formatter="axisValue" :allow-decimals="metric !== 'tokens'" />
          <Tooltip :formatter="tipValue" :label-formatter="fullDate" />
          <Legend position="bottom" />
          <Line v-for="c in chartCats" :key="c" :data-key="c" :name="catLabel(c)" type="monotone" connect-nulls
            :stroke="catColor(c)" :stroke-width="2" :dot="false" :active-dot="{ r: 4 }" />
        </LineChart>
        </div>
      </section>

      <section class="card">
        <div class="card-head"><h2>{{ t('analytics.breakdown') }}</h2></div>
        <UEmpty v-if="!rows.length" icon="i-lucide-activity" size="sm"
          :title="t('analytics.noData')" :description="t('analytics.noDataHint')" class="empty" />
        <div v-else class="table-scroll">
          <UTable :data="rows" :columns="columns" />
        </div>
      </section>
    </template>
    <div v-else-if="!failed" class="mt-4 space-y-4" aria-busy="true">
      <USkeleton class="h-72 w-full rounded-[10px]" />
      <USkeleton class="h-44 w-full rounded-[10px]" />
    </div>
  </div>
</template>

<style scoped>
.a-head { display: flex; align-items: flex-start; justify-content: space-between; flex-wrap: wrap; gap: 12px 16px; margin: 18px 0 20px; }
.a-head h1 { margin: 0 0 2px; font-size: var(--fs-h1); font-weight: 650; }
.a-head p { margin: 0; }
.filters { display: flex; flex-wrap: wrap; gap: 10px 24px; padding: 13px 16px; margin-bottom: 18px; border: 1px solid var(--rule); border-radius: 12px; background: var(--surface); box-shadow: var(--shadow-xs); }
.f-row { display: flex; align-items: center; flex-wrap: wrap; gap: 8px 10px; min-width: 0; max-width: 100%; }
.f-row .label { margin: 0; color: var(--muted); font-size: var(--fs-sm); min-width: 58px; }
.card { min-width: 0; margin-bottom: 20px; padding: 18px 20px; border: 1px solid var(--rule); border-radius: 12px; background: var(--surface); box-shadow: var(--shadow-xs); }
.card-head { display: flex; align-items: baseline; justify-content: space-between; flex-wrap: wrap; gap: 8px; margin-bottom: 8px; }
.card-head h2 { margin: 0; font-size: var(--fs-h2); font-weight: 600; }
.cost-chart {
  --v-charts-grid: var(--rule);
  --v-charts-axis: var(--rule-strong);
  --v-charts-text: var(--ink);
  --v-charts-muted: var(--muted);
  --v-charts-tooltip-background: var(--surface);
  --v-charts-tooltip-border: var(--rule);
  --v-charts-tooltip-foreground: var(--ink);
  --v-charts-series-1: var(--diag-cat-1);
  --v-charts-series-2: var(--diag-cat-2);
  --v-charts-series-3: var(--diag-cat-3);
  --v-charts-series-4: var(--diag-cat-4);
  --v-charts-series-5: var(--diag-cat-5);
  --v-charts-series-6: var(--diag-cat-6);
  width: 100%;
  color: var(--ink);
  font-variant-numeric: tabular-nums;
}
.pad { padding: 18px 2px; }
.empty { padding: 20px 0; }
@media (max-width: 640px) { .a-head { margin: 12px 0 16px; } .f-row .label { min-width: 0; } }
</style>
