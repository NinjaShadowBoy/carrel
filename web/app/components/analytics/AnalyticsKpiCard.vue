<script setup lang="ts">
import { computed } from 'vue'
import { Sparkline } from 'vccs'
import type { DeltaInfo } from './analyticsFormat'

const props = withDefaults(
  defineProps<{
    label: string
    value: string
    icon?: string
    subtext?: string
    badge?: string
    badgeTone?: 'neutral' | 'ok' | 'warn' | 'bad' | 'info'
    delta?: DeltaInfo | null
    /** 'lower' means a decrease is good (e.g. cost); 'neutral' keeps both subtle. */
    goodDirection?: 'higher' | 'lower' | 'neutral'
    sparkData?: number[]
    sparkColor?: string
  }>(),
  {
    badgeTone: 'neutral',
    goodDirection: 'neutral',
    sparkColor: 'var(--diag-cat-1)',
  },
)

const deltaTone = computed(() => {
  if (!props.delta || props.delta.direction === 'flat' || props.goodDirection === 'neutral') {
    return 'neutral'
  }
  const isGood =
    (props.goodDirection === 'higher' && props.delta.direction === 'up') ||
    (props.goodDirection === 'lower' && props.delta.direction === 'down')
  return isGood ? 'ok' : 'warn'
})

const deltaIcon = computed(() => {
  if (!props.delta) return ''
  if (props.delta.direction === 'up') return 'i-lucide-trending-up'
  if (props.delta.direction === 'down') return 'i-lucide-trending-down'
  return 'i-lucide-minus'
})

const hasSpark = computed(() => (props.sparkData?.length ?? 0) >= 2)
</script>

<template>
  <article class="kpi-card">
    <div class="kpi-top">
      <span class="kpi-label">
        <UIcon v-if="icon" :name="icon" class="kpi-ico size-3.5" aria-hidden="true" />
        {{ label }}
      </span>
      <span v-if="badge" class="kpi-badge" :class="`tone-${badgeTone}`">{{ badge }}</span>
    </div>

    <div class="kpi-main">
      <div class="kpi-value">{{ value }}</div>
      <div v-if="hasSpark" class="kpi-spark" aria-hidden="true">
        <Sparkline
          :data="sparkData!"
          type="area"
          :color="sparkColor"
          :height="36"
          :stroke-width="1.6"
          :end-dot="true"
          :min="0"
          :is-animation-active="false"
        />
      </div>
    </div>
    <div class="kpi-meta">
      <span v-if="delta" class="kpi-delta" :class="`tone-${deltaTone}`">
        <UIcon :name="deltaIcon" class="size-3" aria-hidden="true" />
        <span>{{ delta.label }}</span>
      </span>
      <span v-if="subtext" class="kpi-sub">{{ subtext }}</span>
    </div>
  </article>
</template>

<style scoped>
.kpi-card {
  display: flex;
  flex-direction: column;
  gap: 7px;
  min-width: 0;
  padding: clamp(12px, 1.8cqi, 20px);
  background: var(--surface);
  overflow-wrap: anywhere;
}
/* Let adjacent values share a baseline when translated badges wrap. */
@supports (grid-template-rows: subgrid) {
  .kpi-card {
    display: grid;
    grid-row: span 3;
    grid-template-rows: subgrid;
    grid-template-columns: minmax(0, 1fr);
    align-items: start;
  }
}
.kpi-top {
  flex-wrap: wrap;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
}
.kpi-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: var(--fs-xs);
  font-weight: 500;
  color: var(--muted);
}
.kpi-ico {
  flex: none;
  opacity: 0.85;
}
.kpi-badge {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 7px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 550;
  line-height: 1.5;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
.kpi-main {
  display: flex;
  align-items: center;
  min-height: 36px;
  justify-content: space-between;
  gap: 10px;
  min-width: 0;
}
.kpi-value {
  font-size: clamp(1.4rem, 1.25rem + 0.8cqi, 1.875rem);
  font-weight: 650;
  letter-spacing: -0.04em;
  line-height: 1.15;
  color: var(--ink);
  font-variant-numeric: tabular-nums;
}
.kpi-meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px 8px;
  min-width: 0;
}
.kpi-delta {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 1px 6px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  line-height: 1.4;
  font-variant-numeric: tabular-nums;
}
.kpi-sub {
  font-size: var(--fs-xs);
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
.kpi-spark {
  flex: 0 0 88px;
  max-width: 42%;
  min-width: 0;
}
.tone-neutral {
  background: var(--surface-2);
  color: var(--ink-2);
}
.tone-ok {
  background: var(--ok-soft);
  color: var(--ok);
}
.tone-warn {
  background: var(--warn-soft);
  color: var(--warn);
}
.tone-bad {
  background: var(--bad-soft);
  color: var(--bad);
}
.tone-info {
  background: var(--info-soft);
  color: var(--info);
}
@container analytics (max-width: 420px) {
  .kpi-spark { display: none; }
}
</style>
