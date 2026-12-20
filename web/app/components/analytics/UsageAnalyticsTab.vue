<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api } from '~/api/client'
import type {
  AnalyticsDailyActivity,
  AnalyticsGroupBy,
  AnalyticsQuery,
  AnalyticsReport,
} from '~/api/analytics'
import ProviderIcon from '~/components/ProviderIcon.vue'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import { fmtNumber } from '~/lib/format'
import { useAppStore } from '~/stores/app'
import { useDataCacheStore } from '~/stores/cache'
import { reportError } from '~/stores/toasts'
import AnalyticsKpiCard from './AnalyticsKpiCard.vue'
import UsageActivityRow from './UsageActivityRow.vue'
import UsageBreakdowns from './UsageBreakdowns.vue'
import UsageHeroChart from './UsageHeroChart.vue'
import type { HeroMetric } from './UsageHeroChart.vue'
import {
  computeDelta,
  daysAgoIso,
  fmtDurationMs,
  fmtPercent,
  fmtTokensShort,
  fmtUsd,
  humanizeCategory,
  todayIso,
} from './analyticsFormat'

type Range = '7d' | '30d' | '90d' | 'custom' | 'all'
const SENTINEL_ALL = '__all__'

const { t } = useI18n()
const appStore = useAppStore()
const cache = useDataCacheStore()

const report = ref<AnalyticsReport | null>(null)
const loading = ref(true)
const failed = ref(false)

const today = todayIso()
const range = ref<Range>('30d')
const from = ref(daysAgoIso(30))
const to = ref(today)
const course = ref(SENTINEL_ALL)
const provider = ref(SENTINEL_ALL)
const model = ref(SENTINEL_ALL)
const category = ref(SENTINEL_ALL)

const metric = ref<HeroMetric>('cost')
const groupBy = ref<AnalyticsGroupBy>('category')
const cumulative = ref(false)

const rangeItems = computed(() =>
  (['7d', '30d', '90d', 'custom', 'all'] as Range[]).map((v) => ({
    value: v,
    label: t(
      v === '7d'
        ? 'analytics.r7'
        : v === '30d'
          ? 'analytics.r30'
          : v === '90d'
            ? 'analytics.r90'
            : v === 'custom'
              ? 'analytics.custom'
              : 'analytics.all',
    ),
  })),
)

const facetOptions = (values: string[] | undefined, allLabel: string) => [
  { label: allLabel, value: SENTINEL_ALL },
  ...(values ?? []).map((v) => ({ label: v, value: v })),
]

const provLabel = (id: string) => appStore.info?.providers.find((p) => p.id === id)?.name ?? id

const courseOptions = computed(() =>
  facetOptions(report.value?.facets.courses, t('analytics.allCourses')),
)
const providerOptions = computed(() => [
  { label: t('analytics.allProviders'), value: SENTINEL_ALL },
  ...(report.value?.facets.providers ?? []).map((v) => ({ label: provLabel(v), value: v })),
])
const modelOptions = computed(() =>
  facetOptions(report.value?.facets.models, t('analytics.allModels')),
)
const categoryOptions = computed(() => [
  { label: t('analytics.allCategories'), value: SENTINEL_ALL },
  ...(report.value?.facets.categories ?? []).map((v) => ({ label: humanizeCategory(v, t), value: v })),
])

const hasActiveFilters = computed(
  () =>
    course.value !== SENTINEL_ALL ||
    provider.value !== SENTINEL_ALL ||
    model.value !== SENTINEL_ALL ||
    category.value !== SENTINEL_ALL ||
    range.value !== '30d',
)

function resetFilters() {
  range.value = '30d'
  from.value = daysAgoIso(30)
  to.value = today
  course.value = SENTINEL_ALL
  provider.value = SENTINEL_ALL
  model.value = SENTINEL_ALL
  category.value = SENTINEL_ALL
}

function pickRange(v: string) {
  const next = v as Range
  range.value = next
  if (next === '7d' || next === '30d' || next === '90d') {
    from.value = daysAgoIso(next === '7d' ? 7 : next === '30d' ? 30 : 90)
    to.value = today
  } else if (next === 'all') {
    from.value = ''
    to.value = ''
  } else if (!from.value || !to.value) {
    from.value = daysAgoIso(30)
    to.value = today
  }
}

const queryParams = computed<AnalyticsQuery>(() => {
  const q: AnalyticsQuery = { group_by: groupBy.value }
  if (course.value !== SENTINEL_ALL) q.course = course.value
  if (provider.value !== SENTINEL_ALL) q.provider = provider.value
  if (model.value !== SENTINEL_ALL) q.model = model.value
  if (category.value !== SENTINEL_ALL) q.category = category.value
  if (range.value === 'all') {
    q.bucket = 'week'
    return q
  }
  let f = from.value
  let tt = to.value
  if (f && tt && f > tt) [f, tt] = [tt, f]
  if (!f || !tt) {
    q.bucket = 'week'
    return q
  }
  const days = (Date.parse(tt) - Date.parse(f)) / 86_400_000
  q.bucket = days <= 62 ? 'day' : 'week'
  q.from = f
  q.to = tt
  return q
})

function usageKey(q: AnalyticsQuery): string {
  return `analytics:usage:${q.group_by ?? ''}|${q.course ?? ''}|${q.provider ?? ''}|${q.model ?? ''}|${q.category ?? ''}|${q.from ?? ''}|${q.to ?? ''}|${q.bucket ?? ''}`
}

async function load(force = false) {
  const q = queryParams.value
  const key = usageKey(q)
  const cached = cache.peek<AnalyticsReport>(key)
  if (cached) {
    report.value = cached
    loading.value = false
  } else {
    loading.value = true
  }
  failed.value = false
  try {
    report.value = await cache.swr(key, () => api.analytics(q), { ttlMs: 60_000, force }, (next) => {
      if (usageKey(queryParams.value) === key) report.value = next
    })
  } catch (e) {
    if (!cached) {
      report.value = null
      failed.value = true
      reportError(e, t('analytics.loadFailed'))
    }
  } finally {
    loading.value = false
  }
}

onMounted(() => void load(false))
watch(queryParams, () => void load(false))

defineExpose({ reload: () => load(true), loading })

const dailyList = computed<AnalyticsDailyActivity[]>(() => report.value?.daily_activity ?? [])
const totals = computed(() => report.value?.totals)
const prevTotals = computed(() => report.value?.prev_totals ?? null)

const promptCacheRatio = computed(() => {
  const r = report.value?.prompt_cache_hit_ratio ?? totals.value?.prompt_cache_hit_ratio
  if (r != null) return r
  const u = totals.value
  if (!u) return null
  const denom = (u.input ?? 0) + (u.cache_read ?? 0) + (u.cache_write ?? 0)
  return denom > 0 ? (u.cache_read ?? 0) / denom : null
})

const totalRuns = computed(() => totals.value?.jobs ?? 0)
const doneCount = computed(
  () => totals.value?.status_counts?.done ?? report.value?.by_status?.done?.jobs ?? 0,
)
const failedCount = computed(
  () => totals.value?.status_counts?.failed ?? report.value?.by_status?.failed?.jobs ?? 0,
)
const cancelledCount = computed(
  () => totals.value?.status_counts?.cancelled ?? report.value?.by_status?.cancelled?.jobs ?? 0,
)
const successRate = computed(() => (totalRuns.value > 0 ? doneCount.value / totalRuns.value : null))

const spendSpark = computed(() => dailyList.value.map((d) => d.cost_usd))
const tokenSpark = computed(() => dailyList.value.map((d) => d.total_tokens))
const timeSpark = computed(() => dailyList.value.map((d) => d.duration_min))

const spendDelta = computed(() => computeDelta(totals.value?.cost_usd, prevTotals.value?.cost_usd))
const tokenDelta = computed(() =>
  computeDelta(totals.value?.total_tokens, prevTotals.value?.total_tokens),
)
const runsDelta = computed(() => computeDelta(totals.value?.jobs, prevTotals.value?.jobs))
const timeDelta = computed(() =>
  computeDelta(totals.value?.duration_ms, prevTotals.value?.duration_ms),
)
</script>

<template>
  <div class="usage-tab">
    <section class="filters-card">
      <div class="f-group">
        <span id="ua-range" class="f-label">{{ t('analytics.range') }}</span>
        <CarrelSegmented
          :model-value="range"
          :items="rangeItems"
          size="xs"
          aria-labelledby="ua-range"
          @update:model-value="pickRange"
        />
      </div>

      <div v-if="range === 'custom'" class="f-group">
        <UInput
          v-model="from"
          type="date"
          size="xs"
          class="w-36"
          :max="to"
          :aria-label="t('analytics.from')"
        />
        <span class="f-sep" aria-hidden="true">–</span>
        <UInput
          v-model="to"
          type="date"
          size="xs"
          class="w-36"
          :min="from"
          :max="today"
          :aria-label="t('analytics.to')"
        />
      </div>

      <div class="f-facets">
        <USelect
          v-model="course"
          :items="courseOptions"
          size="xs"
          class="f-select"
          :aria-label="t('analytics.colCourse')"
        />
        <USelect
          v-model="provider"
          :items="providerOptions"
          size="xs"
          class="f-select"
          :aria-label="t('analytics.dimProviders')"
        >
          <template v-if="provider !== SENTINEL_ALL" #leading>
            <ProviderIcon :provider="provider" :size="13" />
          </template>
          <template #item-leading="{ item }">
            <ProviderIcon v-if="item.value !== SENTINEL_ALL" :provider="String(item.value)" :size="14" />
          </template>
        </USelect>
        <USelect
          v-model="model"
          :items="modelOptions"
          size="xs"
          class="f-select"
          :aria-label="t('analytics.dimModels')"
        />
        <USelect
          v-model="category"
          :items="categoryOptions"
          size="xs"
          class="f-select"
          :aria-label="t('analytics.groupCategory')"
        />
        <UButton
          v-if="hasActiveFilters"
          variant="ghost"
          size="xs"
          icon="i-lucide-rotate-ccw"
          @click="resetFilters"
        >
          {{ t('analytics.resetFilters') }}
        </UButton>
      </div>
    </section>

    <UAlert
      v-if="failed"
      color="error"
      icon="i-lucide-circle-alert"
      role="alert"
      :description="t('analytics.loadFailed')"
    />

    <template v-if="report">
      <section class="kpi-grid" :aria-label="t('analytics.kpiSummary')">
        <AnalyticsKpiCard
          :label="t('analytics.kpiSpend')"
          :value="fmtUsd(totals?.cost_usd ?? 0, 2)"
          icon="i-lucide-coins"
          :badge="totals?.cost_estimated ? t('analytics.estBadge') : undefined"
          badge-tone="warn"
          :delta="spendDelta"
          good-direction="lower"
          :subtext="totalRuns ? `${fmtUsd(totals?.avg_cost_usd ?? 0, 3)} / ${t('analytics.runUnit')}` : undefined"
          :spark-data="spendSpark"
          spark-color="var(--diag-cat-1)"
        />
        <AnalyticsKpiCard
          :label="t('analytics.kpiTokens')"
          :value="fmtTokensShort(totals?.total_tokens ?? 0)"
          icon="i-lucide-cpu"
          :badge="promptCacheRatio != null ? `${t('analytics.cacheBadge')} ${fmtPercent(promptCacheRatio, 0)}` : undefined"
          badge-tone="info"
          :delta="tokenDelta"
          good-direction="neutral"
          :subtext="`${t('analytics.tokOutShort')} ${fmtTokensShort(totals?.output ?? 0)}`"
          :spark-data="tokenSpark"
          spark-color="var(--diag-cat-2)"
        />
        <AnalyticsKpiCard
          :label="t('analytics.kpiRuns')"
          :value="fmtNumber(totalRuns)"
          icon="i-lucide-activity"
          :badge="successRate != null ? `${fmtPercent(successRate, 0)} ${t('analytics.okShort')}` : undefined"
          :badge-tone="failedCount > 0 ? 'warn' : 'ok'"
          :delta="runsDelta"
          good-direction="neutral"
          :subtext="failedCount || cancelledCount ? `${failedCount} ${t('analytics.statusFailed').toLowerCase()}, ${cancelledCount} ${t('analytics.statusCancelled').toLowerCase()}` : t('analytics.allHealthy')"
        />
        <AnalyticsKpiCard
          :label="t('analytics.kpiTime')"
          :value="fmtDurationMs(totals?.duration_ms ?? 0)"
          icon="i-lucide-clock"
          :delta="timeDelta"
          good-direction="lower"
          :subtext="totalRuns ? `${fmtDurationMs(totals?.avg_duration_ms ?? 0)} / ${t('analytics.runUnit')}` : undefined"
          :spark-data="timeSpark"
          spark-color="var(--diag-cat-4)"
        />
      </section>

      <UsageHeroChart
        :series="report.series"
        :metric="metric"
        :group-by="groupBy"
        :cumulative="cumulative"
        @update:metric="metric = $event"
        @update:group-by="groupBy = $event"
        @update:cumulative="cumulative = $event"
      />

      <UsageActivityRow
        :daily="dailyList"
        :range="range"
        :done-count="doneCount"
        :failed-count="failedCount"
        :cancelled-count="cancelledCount"
      />

      <UsageBreakdowns :report="report" />
    </template>

    <div v-else-if="!failed" class="skel-stack" aria-busy="true">
      <div class="kpi-grid">
        <USkeleton v-for="i in 4" :key="i" class="h-24 w-full rounded-[12px]" />
      </div>
      <USkeleton class="h-80 w-full rounded-[12px]" />
      <USkeleton class="h-48 w-full rounded-[12px]" />
    </div>
  </div>
</template>

<style scoped>
.usage-tab {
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
  gap: 10px 14px;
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
  max-width: 100%;
}
.f-label {
  font-size: var(--fs-xs);
  font-weight: 500;
  color: var(--muted);
}
.f-sep {
  color: var(--muted);
  font-size: var(--fs-xs);
}
.f-facets {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  min-width: 0;
}
.f-select {
  min-width: 132px;
  max-width: 240px;
}
.kpi-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr));
  gap: 12px;
  min-width: 0;
}
.skel-stack {
  display: flex;
  flex-direction: column;
  gap: 16px;
}
@media (max-width: 520px) {
  .f-select { flex: 1 1 130px; max-width: none; }
}
@media (pointer: coarse) {
  .f-select { min-height: 44px; }
}
</style>
