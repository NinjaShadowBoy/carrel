<script setup lang="ts">
// Unified horizontal stepper + progress track: each segment is both a
// clickable step trigger and a live visual indicator of completion / smart defaults.
import { computed } from 'vue'

export interface StepTrackItem {
  label: string
  ok: boolean
  /** True when a future step already has a valid smart default (shown softly filled). */
  prefilled?: boolean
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

function stateOf(item: StepTrackItem, i: number): 'active' | 'done' | 'prefilled' | 'error' | 'idle' {
  if (!item.ok) return 'error'
  if (i === props.modelValue) return 'active'
  if (i < props.modelValue) return 'done'
  if (item.prefilled) return 'prefilled'
  return 'idle'
}
</script>

<template>
  <nav class="st" :aria-label="label">
    <ol class="st-list">
      <li v-for="(item, i) in items" :key="i" class="st-item">
        <button
          type="button"
          class="st-btn"
          :class="[`is-${stateOf(item, i)}`, { 'is-disabled': item.disabled }]"
          :disabled="item.disabled"
          :aria-current="i === modelValue ? 'step' : undefined"
          @click="!item.disabled && emit('update:modelValue', i)"
        >
          <span class="st-bar" aria-hidden="true" />
          <span class="st-label">
            <span class="st-num num" aria-hidden="true">{{ i + 1 }}</span>
            <span class="st-text">{{ item.label }}</span>
          </span>
        </button>
      </li>
    </ol>
    <p v-if="activeItem" class="st-mobile-label" aria-hidden="true">
      <span class="st-num num">{{ modelValue + 1 }}/{{ items.length }}</span>
      <span class="st-text">{{ activeItem.label }}</span>
    </p>
  </nav>
</template>

<style scoped>
.st { margin: 0 0 18px; }
.st-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(0, 1fr));
  gap: 8px;
}
.st-item { min-width: 0; }
.st-btn {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 8px;
  width: 100%;
  padding: 4px 0 2px;
  border: 0;
  background: transparent;
  color: var(--muted);
  text-align: left;
  cursor: pointer;
  border-radius: 6px;
  transition: color var(--t-fast) var(--ease);
}
.st-btn:focus-visible { outline: 2px solid var(--primary); outline-offset: 3px; }
.st-btn:disabled { cursor: not-allowed; opacity: 0.55; }
.st-bar {
  display: block;
  height: 4px;
  border-radius: 999px;
  background: var(--surface-3);
  transition: background-color 180ms var(--ease), transform 180ms var(--ease);
}
.st-btn.is-done .st-bar { background: var(--primary); }
.st-btn.is-prefilled .st-bar { background: color-mix(in srgb, var(--primary) 38%, var(--surface-3)); }
.st-btn.is-active .st-bar { background: var(--primary); transform: scaleY(1.25); }
.st-btn.is-error .st-bar { background: color-mix(in srgb, var(--bad) 55%, var(--surface-3)); }

.st-label {
  display: flex;
  align-items: baseline;
  gap: 5px;
  min-width: 0;
  font: 500 var(--fs-xs)/1.3 var(--sans);
}
.st-num {
  flex: none;
  font-size: 11px;
  color: var(--muted);
}
.st-text {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.st-btn.is-active { color: var(--ink); }
.st-btn.is-active .st-num { color: var(--primary); font-weight: 700; }
.st-btn.is-active .st-text { font-weight: 600; }
.st-btn.is-done { color: var(--ink-2); }
.st-btn.is-done .st-num { color: var(--primary); }
.st-btn:hover:not(:disabled):not(.is-active) { color: var(--ink); }
.st-btn:hover:not(:disabled).is-idle .st-bar { background: var(--rule-strong); }
.st-btn:hover:not(:disabled).is-prefilled .st-bar { background: color-mix(in srgb, var(--primary) 58%, var(--surface-3)); }

.st-mobile-label { display: none; }

@media (max-width: 639px) {
  .st-list { gap: 6px; }
  .st-btn { gap: 0; padding: 6px 0; min-height: 24px; justify-content: center; }
  .st-label { display: none; }
  .st-mobile-label {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin: 4px 0 0;
    font: 600 var(--fs-xs)/1.3 var(--sans);
    color: var(--ink);
  }
  .st-mobile-label .st-num { color: var(--primary); }
}

@media (prefers-reduced-motion: reduce) {
  .st-btn, .st-bar { transition: none; }
}
</style>
