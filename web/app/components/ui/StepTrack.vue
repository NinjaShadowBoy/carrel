<script setup lang="ts">
// Unified continuous liquid progress bar + clickable numbered step circles.
// - A single horizontal rail runs behind the circles (center of step 1 to step N)
//   and fills smoothly based on the combined `fill` (0..1) of every step.
// - Each circle independently reflects its own validity/fullness:
//     * valid & full (`ok && fill >= 1`): solid accent fill + contrast number
//     * valid & partial (`ok && 0 < fill < 1`): soft accent fill + accent number
//     * empty optional (`ok && fill === 0`): neutral outline
//     * missing required / invalid (`!ok`): grayed out (or error ring when active)
import { computed } from 'vue'

export interface StepTrackItem {
  label: string
  ok: boolean
  /** 0..1 completion fraction for this section (drives continuous liquid fill). */
  fill: number
  disabled?: boolean
}

const props = defineProps<{
  modelValue: number
  items: StepTrackItem[]
  label: string
}>()
const emit = defineEmits<{
  'update:modelValue': [index: number]
}>()

const activeItem = computed(() => props.items[props.modelValue])

const totalPct = computed(() => {
  if (!props.items.length) return 0
  const sum = props.items.reduce((acc, it) => acc + Math.max(0, Math.min(1, it.fill)), 0)
  return Math.round((sum / props.items.length) * 100)
})

// Rail spans from center of circle 1 to center of circle N.
const railInset = computed(() => (props.items.length > 0 ? `${50 / props.items.length}%` : '0%'))

function nodeState(item: StepTrackItem): 'full' | 'partial' | 'empty' | 'missing' {
  if (!item.ok) return 'missing'
  if (item.fill >= 1) return 'full'
  if (item.fill > 0) return 'partial'
  return 'empty'
}
</script>

<template>
  <nav class="st" :aria-label="label">
    <div class="st-wrap">
      <div
        class="st-rail"
        :style="{ left: railInset, right: railInset }"
        role="progressbar"
        :aria-label="label"
        aria-valuemin="0"
        aria-valuemax="100"
        :aria-valuenow="totalPct"
      >
        <span class="st-liquid" :style="{ width: `${totalPct}%` }" />
      </div>

      <ol class="st-list">
        <li v-for="(item, i) in items" :key="i" class="st-item">
          <button
            type="button"
            class="st-btn"
            :class="[`is-${nodeState(item)}`, { 'is-active': i === modelValue }]"
            :disabled="item.disabled"
            :aria-current="i === modelValue ? 'step' : undefined"
            @click="!item.disabled && emit('update:modelValue', i)"
          >
            <span class="st-circle num">{{ i + 1 }}</span>
            <span class="st-text">{{ item.label }}</span>
          </button>
        </li>
      </ol>
    </div>

    <p v-if="activeItem" class="st-mobile-label" aria-hidden="true">
      <span class="st-mobile-num num">{{ modelValue + 1 }}/{{ items.length }}</span>
      <span>{{ activeItem.label }}</span>
    </p>
  </nav>
</template>

<style scoped>
.st { margin: 0 0 20px; }
.st-wrap { position: relative; }

/* Continuous rail running right through the vertical center of the 28px circles. */
.st-rail {
  position: absolute;
  top: 16px; /* 4px btn padding + 14px circle half-height - 2px rail half-height */
  height: 4px;
  border-radius: 999px;
  background: var(--surface-3);
  overflow: hidden;
  pointer-events: none;
}
.st-liquid {
  display: block;
  height: 100%;
  border-radius: 999px;
  background: var(--primary);
  transition: width 280ms var(--ease-out-quint);
}

.st-list {
  position: relative;
  z-index: 1;
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(0, 1fr));
  gap: 4px;
}
.st-item { min-width: 0; }
.st-btn {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 7px;
  width: 100%;
  padding: 4px 2px 2px;
  border: 0;
  background: transparent;
  color: var(--muted);
  text-align: center;
  cursor: pointer;
  border-radius: 8px;
  transition: color var(--t-fast) var(--ease);
}
.st-btn:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
.st-btn:disabled { cursor: not-allowed; }

.st-circle {
  display: inline-grid;
  place-items: center;
  width: 28px;
  height: 28px;
  border-radius: 999px;
  border: 1.5px solid var(--rule-strong);
  background: var(--surface);
  color: var(--muted);
  font: 600 12px/1 var(--sans);
  box-shadow: 0 0 0 3px var(--bg);
  transition: background-color 200ms var(--ease), border-color 200ms var(--ease), color 200ms var(--ease), box-shadow 200ms var(--ease);
}

/* Filled & valid */
.st-btn.is-full .st-circle {
  background: var(--primary);
  border-color: var(--primary);
  color: var(--primary-ink);
}
/* Partially filled (optional section in progress) */
.st-btn.is-partial .st-circle {
  background: var(--primary-soft);
  border-color: var(--primary-line);
  color: var(--primary);
}
/* Missing / invalid required section — stays visibly grayed out even from later steps */
.st-btn.is-missing .st-circle {
  background: var(--surface-2);
  border-color: var(--rule-strong);
  color: var(--faint);
}
/* Empty optional section */
.st-btn.is-empty .st-circle {
  background: var(--surface);
  border-color: var(--rule-strong);
  color: var(--muted);
}

/* Active step halo */
.st-btn.is-active { color: var(--ink); }
.st-btn.is-active .st-circle {
  box-shadow: 0 0 0 3px var(--bg), 0 0 0 6px var(--primary-soft);
}
.st-btn.is-active.is-missing .st-circle {
  border-color: var(--primary);
  color: var(--primary);
  background: var(--surface);
}
.st-btn.is-full:not(.is-active) { color: var(--ink-2); }
.st-btn:hover:not(:disabled):not(.is-active) { color: var(--ink); }
.st-btn:hover:not(:disabled):not(.is-full) .st-circle { border-color: var(--primary-line); }

.st-text {
  max-width: 100%;
  font: 500 var(--fs-xs)/1.3 var(--sans);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.st-btn.is-active .st-text { font-weight: 600; color: var(--ink); }

.st-mobile-label { display: none; }

@media (max-width: 639px) {
  .st-rail { top: 15px; }
  .st-circle { width: 26px; height: 26px; font-size: 11.5px; }
  .st-text { display: none; }
  .st-mobile-label {
    display: flex;
    align-items: baseline;
    justify-content: center;
    gap: 8px;
    margin: 6px 0 0;
    font: 600 var(--fs-xs)/1.3 var(--sans);
    color: var(--ink);
  }
  .st-mobile-num { color: var(--primary); }
}

@media (prefers-reduced-motion: reduce) {
  .st-liquid, .st-circle, .st-btn { transition: none; }
}
</style>
