<script setup lang="ts">
import { computed } from 'vue'
import { fmtPct } from '../lib/format'

const props = withDefaults(defineProps<{ value: number; size?: number; label?: string }>(), { size: 56, label: '' })
const r = 15.5
const c = 2 * Math.PI * r
const dash = computed(() => `${Math.max(0, Math.min(1, props.value)) * c} ${c}`)
</script>

<template>
  <span class="ring" :style="{ width: size + 'px', height: size + 'px' }" role="img" :aria-label="`${label} ${fmtPct(value)}`">
    <svg viewBox="0 0 36 36" aria-hidden="true">
      <circle cx="18" cy="18" :r="r" class="track" />
      <circle cx="18" cy="18" :r="r" class="val" :stroke-dasharray="dash" transform="rotate(-90 18 18)" />
    </svg>
    <span class="pct num" :style="{ fontSize: Math.max(9, Math.round(size * 0.27)) + 'px' }">{{ Math.round(value * 100) }}<small>%</small></span>
  </span>
</template>

<style scoped>
.ring { position: relative; display: inline-grid; place-items: center; flex: none; }
svg { position: absolute; inset: 0; width: 100%; height: 100%; }
circle { fill: none; stroke-width: 3.2; }
.track { stroke: var(--surface-3); }
.val { stroke: var(--primary); stroke-linecap: round; transition: stroke-dasharray 600ms var(--ease); }
.pct { font-weight: 600; line-height: 1; color: var(--ink); }
.pct small { font-size: .65em; font-weight: 500; color: var(--muted); }
</style>
