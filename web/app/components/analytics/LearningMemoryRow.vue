<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  Bar,
  BarChart,
  CartesianGrid,
  ReferenceLine,
  Tooltip,
  XAxis,
  YAxis,
} from 'vccs'
import type { CalibrationBucket, HistogramBin } from '~/api/analytics'
import { fmtNumber } from '~/lib/format'

const props = defineProps<{
  stabilityBins: HistogramBin[]
  difficultyBins: HistogramBin[]
  calibration: Record<string, CalibrationBucket>
}>()

const { t } = useI18n()

const hasStability = computed(() => props.stabilityBins.some((b) => b.count > 0))
const hasDifficulty = computed(() => props.difficultyBins.some((b) => b.count > 0))

const CAL_ORDER = ['guess', 'unsure', 'sure'] as const
const calLabel = (k: string) =>
  k === 'guess'
    ? t('analytics.calGuess')
    : k === 'unsure'
      ? t('analytics.calUnsure')
      : t('analytics.calSure')

interface CalRow {
  key: string
  label: string
  pct: number
  n: number
}

const calibrationRows = computed<CalRow[]>(() =>
  CAL_ORDER.flatMap((k) => {
    const b = props.calibration[k]
    if (!b || b.n <= 0) return []
    return [{ key: k, label: calLabel(k), pct: Math.round(b.mean * 100), n: b.n }]
  }),
)

const overconfident = computed(() => {
  const sure = props.calibration.sure
  return !!sure && sure.n >= 3 && sure.mean < 0.8
})

const underconfident = computed(() => {
  const guess = props.calibration.guess
  return !!guess && guess.n >= 3 && guess.mean > 0.7
})

const barRadius: [number, number, number, number] = [3, 3, 0, 0]
const fmtCount = (v: unknown) => fmtNumber(typeof v === 'number' ? v : Number(v), 0)
const fmtCountTip = (v: number | string | (number | string)[]) =>
  `${fmtCount(Array.isArray(v) ? v[0] : v)} ${t('analytics.cardsUnit')}`
const fmtPctAxis = (v: unknown) => `${fmtCount(v)}%`
const fmtPctTip = (v: number | string | (number | string)[]) =>
  `${fmtCount(Array.isArray(v) ? v[0] : v)}%`
</script>

<template>
  <div class="memory-grid">
    <section class="panel-card v-charts-theme">
      <div class="panel-head">
        <div>
          <h2>{{ t('analytics.stabilityDist') }}</h2>
          <p class="panel-sub">{{ t('analytics.stabilityDistHint') }}</p>
        </div>
      </div>
      <UEmpty
        v-if="!hasStability"
        icon="i-lucide-layers"
        size="xs"
        :title="t('analytics.noCardsYet')"
      />
      <BarChart
        v-else
        :data="stabilityBins"
        :height="220"
        :margin="{ top: 8, right: 8, bottom: 4, left: 0 }"
        :max-bar-size="38"
        :is-animation-active="false"
      >
        <CartesianGrid :vertical="false" stroke-dasharray="3 3" />
        <XAxis data-key="label" :axis-line="false" :tick-line="false" />
        <YAxis :width="34" :allow-decimals="false" :axis-line="false" :tick-line="false" />
        <Tooltip :formatter="fmtCountTip" />
        <Bar
          data-key="count"
          :name="t('analytics.cardsUnit')"
          fill="var(--diag-cat-1)"
          :radius="barRadius"
          :is-animation-active="false"
        />
      </BarChart>
    </section>

    <section class="panel-card v-charts-theme">
      <div class="panel-head">
        <div>
          <h2>{{ t('analytics.difficultyDist') }}</h2>
          <p class="panel-sub">{{ t('analytics.difficultyDistHint') }}</p>
        </div>
      </div>
      <UEmpty
        v-if="!hasDifficulty"
        icon="i-lucide-sliders-horizontal"
        size="xs"
        :title="t('analytics.noCardsYet')"
      />
      <BarChart
        v-else
        :data="difficultyBins"
        :height="220"
        :margin="{ top: 8, right: 8, bottom: 4, left: 0 }"
        :max-bar-size="38"
        :is-animation-active="false"
      >
        <CartesianGrid :vertical="false" stroke-dasharray="3 3" />
        <XAxis data-key="label" :axis-line="false" :tick-line="false" />
        <YAxis :width="34" :allow-decimals="false" :axis-line="false" :tick-line="false" />
        <Tooltip :formatter="fmtCountTip" />
        <Bar
          data-key="count"
          :name="t('analytics.cardsUnit')"
          fill="var(--diag-cat-4)"
          :radius="barRadius"
          :is-animation-active="false"
        />
      </BarChart>
    </section>

    <section class="panel-card v-charts-theme">
      <div class="panel-head">
        <div>
          <h2>{{ t('analytics.calibrationTitle') }}</h2>
          <p class="panel-sub">{{ t('analytics.calibrationHint') }}</p>
        </div>
        <div class="cal-flags">
          <span v-if="overconfident" class="c-badge tone-warn">
            <UIcon name="i-lucide-alert-triangle" class="size-3" aria-hidden="true" />
            {{ t('analytics.overconfident') }}
          </span>
          <span v-else-if="underconfident" class="c-badge tone-info">
            <UIcon name="i-lucide-info" class="size-3" aria-hidden="true" />
            {{ t('analytics.underconfident') }}
          </span>
        </div>
      </div>
      <UEmpty
        v-if="!calibrationRows.length"
        icon="i-lucide-target"
        size="xs"
        :title="t('analytics.noCalibration')"
      />
      <template v-else>
        <BarChart
          :data="calibrationRows"
          :height="196"
          :margin="{ top: 8, right: 8, bottom: 4, left: 0 }"
          :max-bar-size="44"
          :is-animation-active="false"
        >
          <CartesianGrid :vertical="false" stroke-dasharray="3 3" />
          <XAxis data-key="label" :axis-line="false" :tick-line="false" />
          <YAxis
            :width="40"
            :domain="[0, 100]"
            :tick-formatter="fmtPctAxis"
            :allow-decimals="false"
            :axis-line="false"
            :tick-line="false"
          />
          <Tooltip :formatter="fmtPctTip" />
          <ReferenceLine
            :y="90"
            stroke="var(--ok)"
            stroke-dasharray="4 4"
            :label="{ value: '90%', position: 'right' }"
          />
          <Bar
            data-key="pct"
            :name="t('analytics.accuracyLabel')"
            fill="var(--diag-cat-2)"
            :radius="barRadius"
            :is-animation-active="false"
          />
        </BarChart>
        <div class="cal-foot">
          <span v-for="row in calibrationRows" :key="row.key" class="cal-stat">
            <strong>{{ row.label }}</strong> {{ row.pct }}% (n={{ row.n }})
          </span>
        </div>
      </template>
    </section>
  </div>
</template>

<style scoped>
.memory-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 260px), 1fr));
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
  align-items: flex-start;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px 10px;
  margin-bottom: 10px;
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
}
.cal-flags {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}
.c-badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 7px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
}
.tone-warn { background: var(--warn-soft); color: var(--warn); }
.tone-info { background: var(--info-soft); color: var(--info); }
.cal-foot {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 12px;
  margin-top: 6px;
  font-size: var(--fs-xs);
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
.cal-stat strong {
  color: var(--ink-2);
  font-weight: 600;
}
</style>
