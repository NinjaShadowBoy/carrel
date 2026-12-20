<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { TableColumn } from '@nuxt/ui'
import { BarList } from 'vccs'
import type { AnalyticsEvent, AnalyticsReport, AnalyticsUsage } from '~/api/analytics'
import { ANALYTICS_CATEGORIES } from '~/api/analytics'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import { fmtNumber } from '~/lib/format'
import { fmtDurationMs, fmtPercent, fmtTokensShort, fmtUsd, shortDateLabel } from './analyticsFormat'

const props = defineProps<{
  report: AnalyticsReport
}>()

const { t, locale } = useI18n()

type CompareDim = 'model' | 'provider' | 'course'
type TableMode = 'category' | 'task' | 'tier' | 'events'

const compareDim = ref<CompareDim>('model')
const tableMode = ref<TableMode>('category')

const compareItems = computed(() =>
  (['model', 'provider', 'course'] as CompareDim[]).map((v) => ({
    value: v,
    label: t(
      v === 'model'
        ? 'analytics.dimModels'
        : v === 'provider'
          ? 'analytics.dimProviders'
          : 'analytics.dimCourses',
    ),
  })),
)

const tableModeItems = computed(() =>
  (['category', 'task', 'tier', 'events'] as TableMode[]).map((v) => ({
    value: v,
    label: t(
      v === 'category'
        ? 'analytics.tabByCategory'
        : v === 'task'
          ? 'analytics.tabByTask'
          : v === 'tier'
            ? 'analytics.tabByTier'
            : 'analytics.tabRecentRuns',
    ),
  })),
)

interface BarItem {
  name: string
  value: number
}

const compareMap = computed<Record<string, AnalyticsUsage>>(() => {
  if (compareDim.value === 'provider') return props.report.by_provider ?? {}
  if (compareDim.value === 'course') return props.report.by_course ?? {}
  return props.report.by_model ?? {}
})

const costBars = computed<BarItem[]>(() =>
  Object.entries(compareMap.value)
    .map(([name, u]) => ({ name: name || t('analytics.catOther'), value: u.cost_usd ?? 0 }))
    .filter((r) => r.value > 0)
    .sort((a, b) => b.value - a.value)
    .slice(0, 8),
)

const tokenBars = computed<BarItem[]>(() =>
  Object.entries(compareMap.value)
    .map(([name, u]) => ({ name: name || t('analytics.catOther'), value: u.total_tokens ?? 0 }))
    .filter((r) => r.value > 0)
    .sort((a, b) => b.value - a.value)
    .slice(0, 8),
)

const CAT_ORDER: string[] = [...ANALYTICS_CATEGORIES, 'other']
const catLabel = (c: string) =>
  CAT_ORDER.includes(c) ? t(`analytics.cat${c[0]!.toUpperCase()}${c.slice(1)}`) : c || t('analytics.catOther')

const categoryBars = computed<BarItem[]>(() =>
  Object.entries(props.report.by_category ?? {})
    .map(([name, u]) => ({ name: catLabel(name), value: u.cost_usd ?? 0 }))
    .filter((r) => r.value > 0)
    .sort((a, b) => b.value - a.value),
)

const tierBars = computed<BarItem[]>(() =>
  Object.entries(props.report.by_tier ?? {})
    .map(([name, u]) => ({ name: name === 'other' ? t('analytics.tierUnset') : name, value: u.jobs ?? 0 }))
    .filter((r) => r.value > 0)
    .sort((a, b) => b.value - a.value),
)

const fmtCostBar = (v: number) => fmtUsd(v, v < 1 && v > 0 ? 3 : 2)
const fmtTokBar = (v: number) => fmtTokensShort(v)
const fmtRunsBar = (v: number) => `${fmtNumber(v, 0)} ${t('analytics.runsUnit')}`

interface SummaryRow {
  label: string
  runs: number
  avgCost: number
  avgMs: number
  avgTokens: number
  cacheHit: number | null
  totalCost: number
  failRate: number
}

const rightMeta = { meta: { class: { th: 'text-right', td: 'text-right tabular-nums' } } }

const summaryColumns = computed<TableColumn<SummaryRow>[]>(() => [
  { accessorKey: 'label', header: t('analytics.name') },
  {
    accessorKey: 'runs',
    header: t('analytics.runCount'),
    cell: ({ row }) => fmtNumber(row.original.runs),
    ...rightMeta,
  },
  {
    accessorKey: 'avgCost',
    header: t('analytics.avgCost'),
    cell: ({ row }) => fmtUsd(row.original.avgCost, 3),
    ...rightMeta,
  },
  {
    accessorKey: 'avgMs',
    header: t('analytics.avgTime'),
    cell: ({ row }) => fmtDurationMs(row.original.avgMs),
    ...rightMeta,
  },
  {
    accessorKey: 'avgTokens',
    header: t('analytics.avgTokens'),
    cell: ({ row }) => fmtTokensShort(row.original.avgTokens),
    ...rightMeta,
  },
  {
    accessorKey: 'cacheHit',
    header: t('analytics.cacheHit'),
    cell: ({ row }) => fmtPercent(row.original.cacheHit, 0),
    ...rightMeta,
  },
  {
    accessorKey: 'totalCost',
    header: t('analytics.totalCost'),
    cell: ({ row }) => fmtUsd(row.original.totalCost, 2),
    ...rightMeta,
  },
  {
    accessorKey: 'failRate',
    header: t('analytics.failRate'),
    cell: ({ row }) => (row.original.failRate > 0 ? fmtPercent(row.original.failRate, 0) : '0%'),
    ...rightMeta,
  },
])

function toSummaryRows(map: Record<string, AnalyticsUsage>, labelFn: (k: string) => string): SummaryRow[] {
  return Object.entries(map)
    .map(([k, u]) => {
      const runs = u.jobs ?? 0
      const failed = u.status_counts?.failed ?? 0
      const promptTokens = (u.input ?? 0) + (u.cache_read ?? 0) + (u.cache_write ?? 0)
      const cacheHit =
        u.prompt_cache_hit_ratio !== undefined
          ? u.prompt_cache_hit_ratio
          : promptTokens > 0
            ? (u.cache_read ?? 0) / promptTokens
            : null
      return {
        label: labelFn(k),
        runs,
        avgCost: u.avg_cost_usd ?? 0,
        avgMs: u.avg_duration_ms ?? 0,
        avgTokens: u.avg_tokens ?? 0,
        cacheHit,
        totalCost: u.cost_usd ?? 0,
        failRate: runs > 0 ? failed / runs : 0,
      }
    })
    .sort((a, b) => b.totalCost - a.totalCost || b.runs - a.runs)
}

const summaryRows = computed<SummaryRow[]>(() => {
  if (tableMode.value === 'task') return toSummaryRows(props.report.by_task ?? {}, (k) => k)
  if (tableMode.value === 'tier') {
    return toSummaryRows(props.report.by_tier ?? {}, (k) =>
      k === 'other' ? t('analytics.tierUnset') : k,
    )
  }
  return toSummaryRows(props.report.by_category ?? {}, catLabel)
})

const eventRows = computed<AnalyticsEvent[]>(() =>
  [...(props.report.events ?? [])].reverse().slice(0, 60),
)

const eventColumns = computed<TableColumn<AnalyticsEvent>[]>(() => [
  {
    accessorKey: 'timestamp',
    header: t('analytics.colDate'),
    cell: ({ row }) => shortDateLabel(row.original.timestamp, locale.value),
  },
  { accessorKey: 'task', header: t('analytics.name') },
  {
    accessorKey: 'course',
    header: t('analytics.colCourse'),
    cell: ({ row }) => row.original.course || '—',
  },
  {
    accessorKey: 'model',
    header: t('analytics.colModel'),
    cell: ({ row }) => row.original.model || row.original.provider || '—',
  },
  {
    accessorKey: 'status',
    header: t('analytics.colStatus'),
    cell: ({ row }) => statusLabel(row.original.status),
  },
  {
    accessorKey: 'total_tokens',
    header: t('analytics.measureTokens'),
    cell: ({ row }) => fmtTokensShort(row.original.total_tokens),
    ...rightMeta,
  },
  {
    accessorKey: 'cost_usd',
    header: t('analytics.measureCost'),
    cell: ({ row }) => fmtUsd(row.original.cost_usd, row.original.cost_usd < 0.01 ? 4 : 3),
    ...rightMeta,
  },
  {
    accessorKey: 'duration_ms',
    header: t('analytics.colDuration'),
    cell: ({ row }) => fmtDurationMs(row.original.duration_ms),
    ...rightMeta,
  },
])

function statusLabel(s: string): string {
  if (s === 'done') return t('analytics.statusDone')
  if (s === 'failed') return t('analytics.statusFailed')
  if (s === 'cancelled' || s === 'canceled') return t('analytics.statusCancelled')
  return s || '—'
}
</script>

<template>
  <div class="usage-breakdowns">
    <section class="panel-card">
      <div class="panel-head">
        <div class="panel-title-wrap">
          <h2>{{ t('analytics.realityCheck') }}</h2>
          <span class="panel-sub">{{ t('analytics.realityCheckHint') }}</span>
        </div>
        <CarrelSegmented
          :model-value="compareDim"
          :items="compareItems"
          size="xs"
          :aria-label="t('analytics.realityCheck')"
          @update:model-value="compareDim = $event as CompareDim"
        />
      </div>

      <div class="two-col">
        <div class="sub-pane v-charts-theme">
          <h3 class="sub-label">{{ t('analytics.costShare') }}</h3>
          <UEmpty
            v-if="!costBars.length"
            icon="i-lucide-coins"
            size="xs"
            :title="t('analytics.noCostData')"
          />
          <BarList
            v-else
            :data="costBars"
            name-key="name"
            data-key="value"
            sort="descending"
            color="var(--diag-cat-1)"
            :value-formatter="fmtCostBar"
            :row-height="28"
            :gap="6"
            :is-animation-active="false"
          />
        </div>

        <div class="sub-pane v-charts-theme">
          <h3 class="sub-label">{{ t('analytics.tokenShare') }}</h3>
          <UEmpty
            v-if="!tokenBars.length"
            icon="i-lucide-cpu"
            size="xs"
            :title="t('analytics.noData')"
          />
          <BarList
            v-else
            :data="tokenBars"
            name-key="name"
            data-key="value"
            sort="descending"
            color="var(--diag-cat-2)"
            :value-formatter="fmtTokBar"
            :row-height="28"
            :gap="6"
            :is-animation-active="false"
          />
        </div>
      </div>
    </section>

    <div class="two-col">
      <section class="panel-card v-charts-theme">
        <div class="panel-head">
          <h2>{{ t('analytics.byCategoryCost') }}</h2>
        </div>
        <UEmpty
          v-if="!categoryBars.length"
          icon="i-lucide-layers"
          size="xs"
          :title="t('analytics.noData')"
        />
        <BarList
          v-else
          :data="categoryBars"
          name-key="name"
          data-key="value"
          sort="descending"
          color="var(--diag-cat-4)"
          :value-formatter="fmtCostBar"
          :row-height="28"
          :gap="6"
          :is-animation-active="false"
        />
      </section>

      <section class="panel-card v-charts-theme">
        <div class="panel-head">
          <h2>{{ t('analytics.byTierRuns') }}</h2>
        </div>
        <UEmpty
          v-if="!tierBars.length"
          icon="i-lucide-gauge"
          size="xs"
          :title="t('analytics.noData')"
        />
        <BarList
          v-else
          :data="tierBars"
          name-key="name"
          data-key="value"
          sort="descending"
          color="var(--diag-cat-3)"
          :value-formatter="fmtRunsBar"
          :row-height="28"
          :gap="6"
          :is-animation-active="false"
        />
      </section>
    </div>

    <section class="panel-card">
      <div class="panel-head">
        <h2>{{ t('analytics.breakdown') }}</h2>
        <CarrelSegmented
          :model-value="tableMode"
          :items="tableModeItems"
          size="xs"
          :aria-label="t('analytics.breakdown')"
          @update:model-value="tableMode = $event as TableMode"
        />
      </div>

      <UEmpty
        v-if="tableMode !== 'events' ? !summaryRows.length : !eventRows.length"
        icon="i-lucide-activity"
        size="sm"
        :title="t('analytics.noData')"
        :description="t('analytics.noDataHint')"
        class="py-6"
      />
      <div v-else class="table-scroll">
        <UTable v-if="tableMode !== 'events'" :data="summaryRows" :columns="summaryColumns" />
        <UTable v-else :data="eventRows" :columns="eventColumns" />
      </div>
    </section>
  </div>
</template>

<style scoped>
.usage-breakdowns {
  display: flex;
  flex-direction: column;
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
  gap: 8px 14px;
  margin-bottom: 14px;
}
.panel-title-wrap {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 4px 10px;
  min-width: 0;
}
.panel-head h2 {
  margin: 0;
  font-size: var(--fs-h3);
  font-weight: 600;
  color: var(--ink);
}
.panel-sub {
  font-size: var(--fs-xs);
  color: var(--muted);
}
.two-col {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr));
  gap: 16px;
  min-width: 0;
}
.sub-pane {
  min-width: 0;
  padding: 12px 14px;
  border: 1px solid var(--rule);
  border-radius: 10px;
  background: var(--bg);
}
.sub-label {
  margin: 0 0 10px;
  font-size: var(--fs-xs);
  font-weight: 600;
  color: var(--muted);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.table-scroll {
  width: 100%;
  overflow-x: auto;
  min-width: 0;
}
</style>
