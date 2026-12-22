<script setup lang="ts">
definePageMeta({ name: 'analytics' })
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import CarrelSegmented from '~/components/ui/CarrelSegmented.vue'
import LearningAnalyticsTab from '~/components/analytics/LearningAnalyticsTab.vue'
import UsageAnalyticsTab from '~/components/analytics/UsageAnalyticsTab.vue'
import { applyAccent } from '~/lib/color'

type AnalyticsTab = 'usage' | 'learning'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
applyAccent(null)

const tabFromQuery = (q: unknown): AnalyticsTab => (q === 'learning' ? 'learning' : 'usage')
const tab = ref<AnalyticsTab>(tabFromQuery(route.query.tab))

watch(
  () => route.query.tab,
  (q) => {
    const next = tabFromQuery(q)
    if (next !== tab.value) tab.value = next
  },
)

function selectTab(next: string) {
  const target: AnalyticsTab = next === 'learning' ? 'learning' : 'usage'
  tab.value = target
  const query = { ...route.query }
  if (target === 'learning') query.tab = 'learning'
  else delete query.tab
  void router.replace({ query })
}

const tabItems = computed(() => [
  { value: 'usage', label: t('analytics.tabUsage'), icon: 'i-lucide-cpu' },
  { value: 'learning', label: t('analytics.tabLearning'), icon: 'i-lucide-brain' },
])

const usageRef = ref<InstanceType<typeof UsageAnalyticsTab> | null>(null)
const learningRef = ref<InstanceType<typeof LearningAnalyticsTab> | null>(null)

const refreshing = computed(() =>
  tab.value === 'usage' ? !!usageRef.value?.loading : !!learningRef.value?.loading,
)

function refreshActive() {
  if (tab.value === 'usage') void usageRef.value?.reload()
  else void learningRef.value?.reload()
}
</script>

<template>
  <div class="page analytics-page">
    <header class="a-head">
      <div class="a-title-wrap">
        <h1>{{ t('analytics.title') }}</h1>
        <p class="small muted">
          {{ tab === 'usage' ? t('analytics.subtitle') : t('analytics.subtitleLearning') }}
        </p>
      </div>

      <div class="a-actions">
        <CarrelSegmented
          :model-value="tab"
          :items="tabItems"
          size="sm"
          :aria-label="t('analytics.title')"
          @update:model-value="selectTab"
        />
        <UButton
          variant="outline"
          size="sm"
          icon="i-lucide-refresh-cw"
          :loading="refreshing"
          @click="refreshActive"
        >
          {{ t('analytics.refresh') }}
        </UButton>
      </div>
    </header>

    <Transition name="crl-tab">
      <KeepAlive>
        <UsageAnalyticsTab v-if="tab === 'usage'" key="usage" ref="usageRef" />
        <LearningAnalyticsTab v-else key="learning" ref="learningRef" />
      </KeepAlive>
    </Transition>
  </div>
</template>

<style scoped>
.analytics-page {
  container: analytics / inline-size;
  min-width: 0;
  padding-bottom: 32px;
}
.a-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 12px 16px;
  margin: 6px 0 20px;
}
.a-title-wrap {
  min-width: 0;
}
.a-head h1 {
  margin: 0 0 2px;
}
.a-head p {
  margin: 0;
}
.a-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
  max-width: 100%;
}
.analytics-page :deep(.v-charts-theme) {
  --v-charts-grid: var(--rule);
  --v-charts-axis: var(--rule-strong);
  --v-charts-text: var(--ink);
  --v-charts-muted: var(--muted);
  --v-charts-cursor: var(--surface-3);
  --v-charts-tooltip-background: var(--surface);
  --v-charts-tooltip-border: var(--rule);
  --v-charts-tooltip-foreground: var(--ink);
  --v-charts-series-1: var(--diag-cat-1);
  --v-charts-series-2: var(--diag-cat-2);
  --v-charts-series-3: var(--diag-cat-3);
  --v-charts-series-4: var(--diag-cat-4);
  --v-charts-series-5: var(--diag-cat-5);
  --v-charts-series-6: var(--diag-cat-6);
  --v-charts-status-up: var(--ok);
  --v-charts-status-degraded: var(--warn);
  --v-charts-status-down: var(--bad);
  --v-charts-status-maintenance: var(--info);
  width: 100%;
  min-width: 0;
  color: var(--ink);
  font-variant-numeric: tabular-nums;
}
/* Shared report layout responds to the available space beside the assistant. */
.analytics-page :deep(.panel-card),
.analytics-page :deep(.kpi-grid) {
  min-width: 0;
  border: 1px solid var(--rule);
  border-radius: var(--radius-xl);
  background: var(--surface);
  box-shadow: var(--shadow-xs);
}
.analytics-page :deep(.panel-card) {
  padding: clamp(14px, 2cqi, 22px);
}
.analytics-page :deep(.filters-card) {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px 16px;
  min-width: 0;
}
.analytics-page :deep(.kpi-grid) {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  overflow: hidden;
  gap: 1px;
  background: var(--rule);
}
.analytics-page :deep(.learning-tab .kpi-grid) {
  grid-template-columns: repeat(5, minmax(0, 1fr));
}
@container analytics (max-width: 920px) {
  .analytics-page :deep(.learning-tab .kpi-grid) {
    grid-template-columns: repeat(6, minmax(0, 1fr));
  }
  .analytics-page :deep(.learning-tab .kpi-grid > *) { grid-column: span 2; }
  .analytics-page :deep(.learning-tab .kpi-grid > :nth-child(n+4)) { grid-column: span 3; }
}
@container analytics (max-width: 820px) {
  .analytics-page :deep(.usage-tab .kpi-grid) {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@container analytics (max-width: 540px) {
  .analytics-page :deep(.learning-tab .kpi-grid > *) { grid-column: span 3; }
  .analytics-page :deep(.learning-tab .kpi-grid > :last-child) { grid-column: 1 / -1; }
}
@container analytics (max-width: 640px) {
  .a-head {
    margin: 12px 0 14px;
  }
}
</style>
